import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { createInterface } from "node:readline";
import { execFileSync } from "node:child_process";
import { pathToFileURL } from "node:url";
import { mockIPC } from "@tauri-apps/api/mocks";
import { api } from "../src/api/tauri.ts";

const root = process.argv[2];
assert.ok(root && path.basename(root).startsWith("lightweight-git-api-"));
const io = createInterface({ input: process.stdin });
const pending = [];
io.on("line", line => pending.shift()(JSON.parse(line)));
globalThis.window = { crypto: globalThis.crypto };
mockIPC(async (cmd, args = {}) => {
  const response = new Promise(resolve => pending.push(resolve));
  console.log(JSON.stringify({ cmd, args }));
  const reply = await response;
  if ("err" in reply) throw Object.assign(new Error(reply.err.message ?? reply.err), { code: reply.err.code });
  return reply.ok;
});

const gitAt = (cwd, ...args) => execFileSync("git", args, { cwd, encoding: "utf8", stdio: ["ignore","pipe","pipe"] }).trim();
const execute = plan => api.executePlan(plan.planId, () => {});
const whole = path => ({ kind: "wholeFile", path });
const initial = Array.from({length: 30}, (_, i) => "line " + (i + 1)).join("\n") + "\n";
const partial = initial.replace("line 3\n", "first edit\n");
const both = partial.replace("line 23\n", "second edit\n");
let count = 0;
async function repo() {
  const dir = fs.mkdtempSync(path.join(root,"repo-"));
  const git = (...args) => gitAt(dir, ...args);
  const write = (name, content) => fs.writeFileSync(path.join(dir, name), content);
  const read = name => fs.readFileSync(path.join(dir,name),"utf8");
  git("init","-b","main");
  write("a", initial);
  write("b", "old\n");
  git("add",".");
  git("commit","-m","first");
  const {worktreeId:id} = await api.addRepository(dir,true);
  const {viewGen:gen} = await api.focusRepo(id);
  const head = () => git("rev-parse","HEAD");
  const commit = (selections, extra={}) => api.planCommit({worktreeId:id, mode:"checkbox", selections, message:"next", amend:false, andPush:false, ...extra});
  return {dir,git,write,read,id,gen,head,commit};
}
async function scenario(name, run) {
  try {
    await run(await repo());
    console.error("ok",name);
  } catch (error) {
    console.error("FAIL",name,error);
    count++;
  }
}

await scenario("selected hunk, staged isolation, amend and historical diff", async ({id,gen,git,head,write,read,commit}) => {
  const parent = head();
  write("b","staged\n");
  git("add","b");
  write("a",both);
  const {result} = await api.readDiff(id,{kind:"worktreeVsHead",path:"a"},gen);
  const plan = await commit([{kind:"hunks",path:"a",hunkIds:[result.hunks[0].id]}]);
  const done = await execute(plan);
  assert.equal(done.commitOutcome.newHead, head());
  assert.equal(git("show","HEAD:a"),partial.trim());
  assert.equal(read("a"),both);
  assert.equal(git("show","HEAD:b"),"old");
  assert.equal(git("show",":b"),"staged");
  await assert.rejects(execute(plan),{code:"PLAN_NOT_FOUND"});
  const target = {kind:"commitVsParent",commitOid:head(),parentOid:parent,path:"a"};
  assert.equal((await api.readDiff(id,target,gen)).result.readOnly,true);
  const range = {kind:"revisionRange",baseOid:parent,targetOid:head(),path:"a"};
  assert.equal((await api.readCombinedDiffs(id,[range],gen))[0].hunks.length,1);
  await execute(await commit([],{amend:true,message:"amended"}));
  assert.equal(git("log","-1","--format=%s"),"amended");
  assert.equal(git("rev-parse","HEAD^"),parent);
});

await scenario("stage one block, reject stale plan, commit the index",async ({id,gen,git,write,read,commit})=>{
  write("a",both);
  const {result} = await api.readDiff(id,{kind:"worktreeVsIndex",path:"a"},gen);
  await api.stageHunk(id,"a",result.hunks[0].id);
  const stale = await commit([],{mode:"stage"});
  write("b","external\n");
  git("add","b");
  await assert.rejects(execute(stale),{code:"STALE_PLAN"});
  await execute(await commit([],{mode:"stage"}));
  assert.equal(git("show","HEAD:a"),partial.trim());
  assert.equal(git("show","HEAD:b"),"external");
  assert.equal(read("a"),both);
});

await scenario("line selection, local success survives missing remote", async ({id,gen,git,write,commit})=>{
  write("a",both);
  const {result} = await api.readDiff(id,{kind:"worktreeVsHead",path:"a"},gen);
  const h = result.hunks[0];
  const selected = h.lines.flatMap((line,i) => line.kind==="context" ? [] : [i]);
  const plan=await commit([{kind:"lines",path:"a",lineSelections:{[h.id]:selected}}],{andPush:true});
  const reply=await execute(plan);
  assert.equal(reply.stage,"commit_done_push_failed");
  assert.equal(reply.pushPendingAfterCommit,null);
  assert.equal(reply.commitOutcome.newHead,git("rev-parse","HEAD"));
  assert.ok(reply.error);
  assert.equal(git("show","HEAD:a"),partial.trim());
  assert.equal(git("rev-list","--count","HEAD"),"2");
});

await scenario("literal file names in index and commits",async ({id,write,git,commit})=>{
  write("a[12].txt","chosen");
  write("a1.txt","sibling");
  await api.stagePaths(id,["a[12].txt"]);
  assert.equal(git("diff","--cached","--name-only"),"a[12].txt");
  await api.unstagePaths(id,["a[12].txt"]);
  await execute(await commit([whole("a[12].txt")]));
  assert.equal(git("diff","--name-only","HEAD^","HEAD"),"a[12].txt");
  assert.equal(git("status","--short"),"?? a1.txt");
});

await scenario("same-tip external switch invalidates batch write", async ({id,git,write,head})=>{
  const before=head();
  git("branch","other");
  write("b","changed");
  const plan=await api.planBatchCommit([{worktreeId:id,mode:"checkbox",message:"first branch only"}]);
  assert.equal(plan.batchPreflight[0].status,"ready");
  git("switch","other");
  const result=await execute(plan);
  assert.equal(result.batchItems[0].status,"failed");
  assert.equal(head(),before);
  assert.equal(git("rev-parse","main"),before);
});

await scenario("shelf and draft survive removal, mixed state round trips",async ({id,dir,git,write,read})=>{
  write("a",partial);
  git("add","a");
  write("a",both);
  await api.saveDraft(id,"main","draft",false);
  const shelf=await api.shelveChanges(id,"mixed",["a"]);
  assert.equal(read("a"),initial);
  await api.removeRepository(id);
  assert.equal((await api.addRepository(dir,true)).worktreeId,id);
  assert.equal((await api.listShelves(id))[0]?.id,shelf.id);
  assert.equal((await api.loadDraft(id,"main")).message,"draft");
  await api.unshelve(id,shelf.id,true);
  assert.equal(git("show",":a"),partial.trim());
  assert.equal(read("a"),both);
});

await scenario("reset and interactive rebase refuse stale previews",async ({id,git,write,read,head})=>{
  const parent=head();
  write("a",partial);
  git("commit","-am","second");
  const reset=await api.previewReset(id,parent);
  write("a",both);
  await assert.rejects(api.resetToCommit(id,reset.planId,"hard"),{code:"STALE_PLAN"});
  assert.equal(read("a"),both);
  git("commit","-am","third");
  const rebase=await api.planInteractiveRebase(id,parent);
  write("b","new\n");
  git("commit","-am","fourth");
  const tip=head();
  await assert.rejects(api.executeInteractiveRebase(id,rebase.planId,rebase.items),{code:"STALE_PLAN"});
  assert.equal(head(),tip);
});

await scenario("push uses the reviewed branch and source, batch fetch and checkout",async ({dir,id,git,write,head})=>{
  const bare=dir+".git";
  git("init","--bare",bare);
  git("remote","add","origin",bare);
  git("push","-u","origin","main:release");
  const push=()=>api.planPush({worktreeId:id,remote:"origin",localBranch:"main",setUpstream:false});
  const stale=await push();
  write("b","local\n"); git("commit","-am","local");
  await assert.rejects(execute(stale),{code:"STALE_PLAN"});
  const plan=await push();
  assert.equal(plan.pushPreview.remoteBranch,"release");
  await execute(plan);
  assert.equal(gitAt(bare,"rev-parse","refs/heads/release"),head());
  assert.equal(gitAt(bare,"branch","--list","main"),"");
  const fetch=await execute(await api.planBatchFetch([id]));
  assert.equal(fetch.batchItems[0].status,"succeeded");
  assert.equal((await execute(await api.planBatchPush([id]))).batchItems[0].status,"succeeded");
  await execute(await api.planUpdateFf(id));
  await execute(await api.planBatchCheckout([id],"topic",true));
  assert.equal(git("branch","--show-current"),"topic");
});

await scenario("watch replacement includes the two candidates",async ({id})=>{
  const b=await repo(), c=await repo(), d=await repo();
  await api.setLiveWatch(id,true);
  await api.setLiveWatch(b.id,true);
  const result=await api.setLiveWatch(c.id,true);
  assert.deepEqual(new Set(result.currentWatched.map(x=>x.worktreeId)),new Set([id,b.id]));
  const changed=await api.setLiveWatch(c.id,true,b.id);
  assert.ok(changed.watchedIds.includes(c.id));
  assert.equal((await api.getDiagnostics()).activeWatcherCount,3);
  assert.equal((await api.listRepositories()).find(x=>x.isActive).record.worktreeId,d.id);
});

await scenario("shelving a newly staged file with worktree edit round trips cleanly", async ({dir,id,git,write,read})=>{
  write("new_staged.txt","version A\n");
  git("add","new_staged.txt");
  write("new_staged.txt","version B\n");
  const shelf = await api.shelveChanges(id,"new-file",["new_staged.txt"]);
  assert.equal(git("status","--short"),"");
  assert.equal(fs.existsSync(path.join(dir,"new_staged.txt")),false);
  await api.unshelve(id,shelf.id,true);
  assert.equal(git("show",":new_staged.txt"),"version A");
  assert.equal(read("new_staged.txt"),"version B\n");
});

await scenario("push with empty remote resolves non-origin remote and pushes", async ({dir,id,git,write,head})=>{
  const bare = dir + "-upstream.git";
  git("init","--bare",bare);
  git("remote","add","upstream",bare);
  git("push","-u","upstream","main:trunk");
  write("b","non-origin\n");
  git("commit","-am","non-origin commit");
  const plan = await api.planPush({worktreeId:id,remote:"",localBranch:"main",setUpstream:false});
  assert.equal(plan.pushPreview.remote,"upstream");
  assert.equal(plan.pushPreview.remoteBranch,"trunk");
  await execute(plan);
  assert.equal(gitAt(bare,"rev-parse","refs/heads/trunk"),head());
});

await scenario("readStatus stateFingerprint changes on second same-length edit", async ({id,gen,write})=>{
  write("b","111\n");
  const s1 = await api.readStatus(id,gen);
  write("b","222\n");
  const s2 = await api.readStatus(id,gen);
  assert.ok(s1.stateFingerprint && s2.stateFingerprint);
  assert.notEqual(s1.stateFingerprint,s2.stateFingerprint);
});

await scenario("focusing repo #1 after snapshot refreshes keeps isActive on repo #1", async ({id})=>{
  const b = await repo();
  const c = await repo();
  await api.focusRepo(id);
  await api.refreshSnapshot(b.id,false);
  await api.refreshSnapshot(c.id,false);
  await api.refreshSnapshot(id,false);
  assert.equal((await api.listRepositories()).find(x=>x.isActive)?.record.worktreeId,id);
});

await scenario("protected force-with-lease push rejects stale remote and succeeds after fetch", async ({dir,id,git,write,head}) => {
  const bare = dir + "-lease.git";
  git("init","--bare",bare);
  gitAt(bare,"symbolic-ref","HEAD","refs/heads/main");
  const bareUrl = pathToFileURL(bare).href;
  git("remote","add","origin",bareUrl);
  git("push","-u","origin","main");
  const staleOid = head();

  const cloneDir = dir + "-clone";
  const cloned = await api.cloneRepository(bareUrl,cloneDir);
  await api.trustRepository(cloned.worktreeId,true);
  fs.writeFileSync(path.join(cloneDir,"b"),"from-clone\n");
  gitAt(cloneDir,"commit","-am","remote update");
  gitAt(cloneDir,"push","origin","main");
  const remoteHead = gitAt(cloneDir,"rev-parse","HEAD");

  write("a","diverged\n");
  git("commit","-am","local diverge");

  const stalePlan = await api.planPush({
    worktreeId:id,
    remote:"origin",
    localBranch:"main",
    setUpstream:false,
    forceWithLease:true,
    expectedRemoteOid:staleOid,
  });
  await assert.rejects(execute(stalePlan));
  assert.equal(gitAt(bare,"rev-parse","refs/heads/main"),remoteHead);

  await api.fetchSingleRepo(id,"origin");
  const freshOid = git("rev-parse","origin/main");
  assert.equal(freshOid,remoteHead);

  await assert.rejects(api.planPush({
    worktreeId:id,
    remote:"origin",
    localBranch:"main",
    setUpstream:false,
    forceWithLease:true,
    expectedRemoteOid:staleOid,
  }), {code:"STALE_PLAN"});

  const freshPlan = await api.planPush({
    worktreeId:id,
    remote:"origin",
    localBranch:"main",
    setUpstream:false,
    forceWithLease:true,
    expectedRemoteOid:freshOid,
  });
  await execute(freshPlan);
  assert.equal(gitAt(bare,"rev-parse","refs/heads/main"),head());
});

await scenario("BatchCheckout rejects worktree dirtied after preflight snapshot", async ({id,git,write,read}) => {
  git("branch","feature");
  const plan = await api.planBatchCheckout([id],"feature",false);
  assert.equal(plan.batchPreflight.length,1);
  assert.equal(plan.batchPreflight[0].status,"ready");

  write("b","unsaved edit\n");
  const done = await execute(plan);
  assert.equal(done.batchItems.length,1);
  assert.equal(done.batchItems[0].status,"failed");
  assert.equal(git("branch","--show-current"),"main");
  assert.equal(read("b"),"unsaved edit\n");
});

await scenario("BatchCommit discloses every path, including paths beyond the first twenty", async ({id,git,write}) => {
  write("b","changed in batch\n");
  for(let i=0;i<21;i++) write(`extra-${i}.txt`,"new batch file\n");
  const plan = await api.planBatchCommit([{worktreeId:id,mode:"checkbox",message:"batch msg"}]);
  assert.equal(plan.batchPreflight.length,1);
  assert.equal(plan.batchPreflight[0].status,"ready");
  assert.equal(plan.batchPreflight[0].totalFiles,22);

  const done = await execute(plan);
  assert.equal(done.batchItems[0].status,"succeeded");
  assert.equal(git("log","-1","--format=%s"),"batch msg");
  assert.deepEqual([...plan.batchPreflight[0].previewFiles].sort(),git("diff","--name-only","HEAD^","HEAD").split("\n").sort());
});

await scenario("interactive rebase supports reorder, reword, squash, and drop", async ({dir,id,git,write,read,head}) => {
  const base = head();
  for (const n of [1,2,3,4]) {
    write(`f${n}`,`v${n}\n`);
    git("add",`f${n}`);
    git("commit","-m",`c${n}`);
  }
  const plan = await api.planInteractiveRebase(id,base);
  assert.equal(plan.items.length,4);
  const bySubject = s => plan.items.find(x => x.subject === s);
  const [c1,c2,c3,c4] = [bySubject("c1"),bySubject("c2"),bySubject("c3"),bySubject("c4")];
  assert.ok(c1 && c2 && c3 && c4);

  const rewritten = [
    {...c2,action:"pick",newMessage:null},
    {...c1,action:"reword",newMessage:"reworded c1"},
    {...c3,action:"squash",newMessage:"combined c1+c3"},
    {...c4,action:"drop",newMessage:null},
  ];
  const res = await api.executeInteractiveRebase(id,plan.planId,rewritten);
  assert.equal(res.status,"succeeded");
  assert.equal(res.ongoingOp,"none");
  assert.equal(git("rev-list","--count",`${base}..HEAD`),"2");
  assert.equal(fs.existsSync(path.join(dir,"f4")),false);
  assert.equal(read("f1"),"v1\n");
  assert.equal(read("f2"),"v2\n");
  assert.equal(read("f3"),"v3\n");
  assert.deepEqual(git("log","--format=%s",`${base}..HEAD`).split("\n"),["combined c1+c3","c2"]);
});

await scenario("mutable diffs are current even before watcher invalidation and untrusted previews do not write", async ({id,gen,git,write,commit})=>{
  write("b","before\n");
  const target={kind:"worktreeVsHead",path:"b"};
  const first=await api.readDiff(id,target,gen);
  write("b","after!\n");
  const next=await api.readDiff(id,target,gen);
  assert.notEqual(first.result.hunks[0].id,next.result.hunks[0].id);
  await api.trustRepository(id,false);
  const objects=git("count-objects","-v");
  await assert.rejects(commit([whole("b")]),{code:"UNTRUSTED_REPO"});
  assert.equal(git("count-objects","-v"),objects);
});

await scenario("reset counts every commit and exposes remaining history by plan", async ({dir,id,git,head}) => {
  const base=head();
  const stream=Array.from({length:310},(_,i)=>
    `commit refs/heads/main\ncommitter Tester <test@example.invalid> ${1700000000+i} +0000\ndata 4\ntest\n`+
    (i===0?`from ${base}\n`:"")+"\n").join("");
  execFileSync("git",["fast-import","--quiet"],{cwd:dir,input:stream});
  const plan=await api.previewReset(id,base);
  const expected=git("rev-list",base+"..HEAD").split("\n");
  assert.equal(expected.length,310);
  assert.equal(plan.totalCommits,expected.length);
  const page=await api.readResetPage(id,plan.planId,plan.commitsToMove.length);
  assert.deepEqual([...plan.commitsToMove,...page].map(c=>c.oid),expected);
  await assert.rejects(api.readResetPage(id,"unknown",0),{code:"PLAN_NOT_FOUND"});
  const bare = dir + "-remote.git";
  git("init","--bare",bare);
  git("remote","add","origin",pathToFileURL(bare).href);
  const push=await api.planPush({worktreeId:id,remote:"origin",localBranch:"main",setUpstream:true});
  assert.equal(push.pushPreview.outgoingCount,311);
  assert.equal(push.pushPreview.outgoingCommits.length,20);
  git("remote","set-url","--push","origin",pathToFileURL(dir+"-different.git").href);
  await assert.rejects(execute(push),{code:"STALE_PLAN"});
});

await scenario("external resolution invalidates both taking a side and manual save", async ({id,git,write,read}) => {
  git("switch","-c","side");
  write("b","side\n"); git("commit","-am","side change");
  git("switch","main");
  write("b","main\n"); git("commit","-am","main change");
  assert.equal((await api.mergeRef(id,"side")).status,"conflict");
  const old=await api.readConflictSides(id,"b");
  write("b","resolved externally\n");git("add","b");
  for(const action of [{kind:"acceptOurs"},{kind:"acceptTheirs"},{kind:"saveContent",content:"stale"}]){
    await assert.rejects(api.resolveConflict(id,"b",action,old.version),{code:"STALE_PLAN"});
    assert.equal(read("b"),"resolved externally\n");
    assert.equal(git("show",":b"),"resolved externally");
  }
});

await scenario("modify/delete requires a current conflict before accepting deletion",async ({id,git,write,read,dir})=>{
  git("switch","-c","side");git("rm","b");git("commit","-m","side removed b");
  git("switch","main");write("b","main\n");git("commit","-am","main change");
  assert.equal((await api.mergeRef(id,"side")).status,"conflict");
  const old=await api.readConflictSides(id,"b");
  assert.equal(old.theirsContent,null);
  write("b","local edit\n");
  await assert.rejects(api.resolveConflict(id,"b",{kind:"acceptTheirs"},old.version),{code:"STALE_PLAN"});
  assert.equal(read("b"),"local edit\n");
  const current=await api.readConflictSides(id,"b");
  await api.resolveConflict(id,"b",{kind:"acceptTheirs"},current.version);
  assert.equal(fs.existsSync(path.join(dir,"b")),false);
  assert.equal(git("diff","--cached","--name-status"),"D\tb");
});

await scenario("three-way merge conflict resolves cleanly and second conflict aborts", async ({id,git,write,read}) => {
  git("checkout","-b","side");
  write("b","from-side\n");
  git("commit","-am","side change");
  git("checkout","main");
  write("b","from-main\n");
  git("commit","-am","main change");

  const m1 = await api.mergeRef(id,"side");
  assert.equal(m1.status,"conflict");
  assert.equal(m1.ongoingOp,"merge");
  assert.ok(m1.conflictedFiles.includes("b"));

  const sides = await api.readConflictSides(id,"b");
  assert.equal(sides.baseContent?.trim(),"old");
  assert.equal(sides.oursContent?.trim(),"from-main");
  assert.equal(sides.theirsContent?.trim(),"from-side");

  await api.resolveConflict(id,"b",{kind:"saveContent",content:"merged-both\n"},sides.version);
  const cont = await api.continueOngoingOp(id);
  assert.equal(cont.status,"succeeded");
  assert.equal(cont.ongoingOp,"none");
  assert.equal(read("b"),"merged-both\n");
  assert.equal(git("rev-list","--parents","-n","1","HEAD").split(" ").length,3);

  git("checkout","-b","side2","HEAD^");
  write("b","side2\n");
  git("commit","-am","side2 change");
  git("checkout","main");
  const m2 = await api.mergeRef(id,"side2");
  assert.equal(m2.status,"conflict");
  const ab = await api.abortOngoingOp(id);
  assert.equal(ab.status,"succeeded");
  assert.equal(ab.ongoingOp,"none");
  assert.equal(read("b"),"merged-both\n");
});

await scenario("literal bracket filenames stay isolated in stashSave, stashPop, and revertWorkingPaths", async ({id,git,write,read}) => {
  write("a[12].txt","orig-bracket\n");
  write("a1.txt","orig-one\n");
  git("add","a[12].txt","a1.txt");
  git("commit","-m","add bracket files");

  write("a[12].txt","dirty-bracket\n");
  write("a1.txt","dirty-one\n");
  await api.stashSave(id,"bracket-only",false,["a[12].txt"]);
  assert.equal(read("a[12].txt"),"orig-bracket\n");
  assert.equal(read("a1.txt"),"dirty-one\n");

  const [entry] = await api.listStashes(id);
  const popped = await api.stashPop(id,entry.reference,entry.oid);
  assert.equal(popped.hadConflicts,false);
  assert.equal((await api.listStashes(id)).length,0);
  assert.equal(read("a[12].txt"),"dirty-bracket\n");
  assert.equal(read("a1.txt"),"dirty-one\n");

  await api.revertWorkingPaths(id,["a[12].txt"]);
  assert.equal(read("a[12].txt"),"orig-bracket\n");
  assert.equal(read("a1.txt"),"dirty-one\n");
});

await scenario("rewordCommit, createFixupCommit, and uncommitHead update history consistently", async ({id,git,write,head}) => {
  write("b","c1\n");
  git("commit","-am","c1");
  const oid1 = head();
  write("a","c2\n");
  git("commit","-am","c2");

  const rw = await api.rewordCommit(id,oid1,"reworded ancestor");
  assert.equal(rw.status,"succeeded");
  assert.deepEqual(git("log","--format=%s","-n","2").split("\n"),["c2","reworded ancestor"]);

  write("b","for-fixup\n");
  await api.stagePaths(id,["b"]);
  const target = git("rev-parse","HEAD~1");
  const fxShort = await api.createFixupCommit(id,target);
  assert.ok(fxShort.length >= 7);
  assert.equal(git("log","-1","--format=%s"),"fixup! reworded ancestor");

  const parentBeforeUncommit = git("rev-parse","HEAD^");
  const unc = await api.uncommitHead(id);
  assert.equal(unc.newHead,parentBeforeUncommit);
  assert.ok(unc.previousMessage.includes("fixup! reworded ancestor"));
  assert.equal(head(),parentBeforeUncommit);
});

await scenario("review reads return file history, blame, block history, tree, blob, and revision comparison", async ({dir,id,gen,git,write}) => {
  fs.mkdirSync(path.join(dir,"sub"),{recursive:true});
  write("a",partial);
  write("sub/doc.txt","hello doc\n");
  git("add","a","sub/doc.txt");
  git("commit","-m","touch a and sub/doc");

  const fh = await api.readFileHistory(id,"a",gen,20);
  assert.ok(fh.length >= 2);

  const blame = await api.readFileBlame(id,"a",gen,null);
  assert.equal(blame.length,30);
  assert.ok(blame.every(l => l.oid && l.author && typeof l.text === "string"));

  const bh = await api.readBlockHistory(id,"a",1,5,null,gen);
  assert.ok(bh.length >= 2);

  const tree = await api.listTreeAtRevision(id,"HEAD",null,gen);
  assert.ok(tree.some(e => e.name === "a"));
  assert.ok(tree.some(e => e.name === "sub"));

  const blob = await api.readBlobAtRevision(id,"HEAD","sub/doc.txt",gen);
  assert.equal(blob.isBinary,false);
  assert.equal(blob.content,"hello doc\n");

  const cmp = await api.compareRevisions(id,"HEAD~1","HEAD",gen);
  assert.equal(cmp.commits.length,1);
  assert.ok(cmp.files.some(f => f.path === "a"));
  assert.ok(cmp.files.some(f => f.path === "sub/doc.txt"));
});

await scenario("worktrees, sparse checkout, unshallow, submodules, exclude file, and clearCaches work via IPC", async ({dir,id,git,write}) => {
  const wtPath = dir + "-wt";
  await api.addWorktree(id,wtPath,"wt-branch",true,null,false);
  assert.equal((await api.listWorktrees(id)).length,2);
  await api.setWorktreeLock(id,wtPath,true,"busy");
  const lockedWt = (await api.listWorktrees(id)).find(w => w.branch === "wt-branch");
  assert.equal(lockedWt?.isLocked,true);
  assert.equal(lockedWt?.lockReason,"busy");
  await api.setWorktreeLock(id,wtPath,false,null);
  await api.removeWorktree(id,wtPath,false);
  assert.equal((await api.listWorktrees(id)).length,1);

  fs.mkdirSync(path.join(dir,"dirA"),{recursive:true});
  fs.mkdirSync(path.join(dir,"dirB"),{recursive:true});
  write("dirA/x.txt","x\n");
  write("dirB/y.txt","y\n");
  git("add","dirA/x.txt","dirB/y.txt");
  git("commit","-m","sparse dirs");
  await api.setSparseCheckout(id,["dirA"]);
  assert.equal(fs.existsSync(path.join(dir,"dirA","x.txt")),true);
  assert.equal(fs.existsSync(path.join(dir,"dirB","y.txt")),false);
  assert.equal((await api.inspectRepoCapabilities(id)).sparseCheckoutEnabled,true);
  await api.setSparseCheckout(id,[]);
  assert.equal(fs.existsSync(path.join(dir,"dirB","y.txt")),true);
  assert.equal((await api.inspectRepoCapabilities(id)).sparseCheckoutEnabled,false);

  const bareShallow = dir + "-shallow-bare.git";
  git("init","--bare",bareShallow);
  gitAt(bareShallow,"symbolic-ref","HEAD","refs/heads/main");
  git("remote","add","origin",pathToFileURL(bareShallow).href);
  git("push","-u","origin","main");
  const shallowDir = dir + "-shallow";
  gitAt(root,"clone","--depth=1",pathToFileURL(bareShallow).href,shallowDir);
  const shallowRec = await api.addRepository(shallowDir,true);
  assert.equal((await api.inspectRepoCapabilities(shallowRec.worktreeId)).isShallow,true);
  await api.unshallowRepo(shallowRec.worktreeId);
  assert.equal((await api.inspectRepoCapabilities(shallowRec.worktreeId)).isShallow,false);
  assert.equal(gitAt(shallowDir,"rev-list","--count","HEAD"),git("rev-list","--count","HEAD"));

  const subDir = fs.mkdtempSync(path.join(root,"submod-"));
  gitAt(subDir,"init","-b","main");
  fs.writeFileSync(path.join(subDir,"hello.txt"),"sub\n");
  gitAt(subDir,"add",".");
  gitAt(subDir,"commit","-m","sub init");
  const parentDir = fs.mkdtempSync(path.join(root,"subparent-"));
  gitAt(parentDir,"init","-b","main");
  fs.writeFileSync(path.join(parentDir,"root.txt"),"root\n");
  gitAt(parentDir,"add",".");
  gitAt(parentDir,"commit","-m","parent init");
  gitAt(parentDir,"-c","protocol.file.allow=always","submodule","add",pathToFileURL(subDir).href,"libs/sub");
  gitAt(parentDir,"commit","-m","add submodule");
  const clonedParent = parentDir + "-cloned";
  gitAt(root,"clone",pathToFileURL(parentDir).href,clonedParent);
  const clonedParentRec = await api.addRepository(clonedParent,true);
  assert.equal((await api.inspectRepoCapabilities(clonedParentRec.worktreeId)).submodules[0]?.status,"uninitialized");
  await api.updateSubmodules(clonedParentRec.worktreeId,true,true);
  assert.equal((await api.inspectRepoCapabilities(clonedParentRec.worktreeId)).submodules[0]?.status,"clean");
  assert.equal(fs.existsSync(path.join(clonedParent,"libs","sub","hello.txt")),true);

  await api.writeExcludeFile(id,"*.local-ignore\n");
  assert.ok((await api.readExcludeFile(id)).includes("*.local-ignore"));

  await api.saveDraft(id,"main","draft-survives",false);
  write("b","for-shelf\n");
  await api.shelveChanges(id,"shelf-survives",["b"]);
  await api.clearCaches();
  const diag = await api.getDiagnostics();
  assert.equal(diag.logCacheBytes,0);
  assert.equal(diag.diffCacheBytes,0);
  assert.equal((await api.loadDraft(id,"main"))?.message,"draft-survives");
  assert.ok((await api.listShelves(id)).some(s => s.name === "shelf-survives"));
});

await scenario("Git LFS inspect, list, fetch, pull, prune, and untrusted guard", async ({dir,id,git,write}) => {
  const bare = dir + "-lfs.git";
  git("init","--bare",bare);
  gitAt(bare,"symbolic-ref","HEAD","refs/heads/main");
  git("remote","add","origin",pathToFileURL(bare).href);

  git("lfs","install","--local");
  git("lfs","track","*.bin");
  write("payload.bin",Buffer.from([0,1,2,3,255,42,99,100]));
  git("add",".gitattributes","payload.bin");
  git("commit","-m","add lfs payload");
  git("push","-u","origin","main");

  const caps = await api.inspectRepoCapabilities(id);
  assert.equal(caps.lfsDetected,true);
  assert.equal(caps.lfsAvailable,true);
  assert.ok(caps.lfsTrackedCount >= 1);

  const files = await api.listLfsFiles(id);
  assert.ok(files.some(f => f.path === "payload.bin" && f.downloaded === true && f.oid.length > 0));

  const fetched = await api.lfsFetch(id);
  const pulled = await api.lfsPull(id);
  const pruned = await api.lfsPrune(id);
  assert.ok(typeof fetched === "string" && fetched.length > 0);
  assert.ok(typeof pulled === "string" && pulled.length > 0);
  assert.ok(typeof pruned === "string" && pruned.length > 0);

  await api.trustRepository(id,false);
  await assert.rejects(() => api.lfsPull(id));
});

await scenario("stale stash slots cannot apply, pop or drop a newer stash", async ({id,git,write,read}) => {
  write("b","first\n");
  await api.stashSave(id,"first",false,[]);
  const [selected] = await api.listStashes(id);
  write("b","second\n");
  git("stash","push","-m","second");
  const before = git("stash","list","--format=%H");
  for (const op of [api.stashApply,api.stashPop,api.stashDrop]) {
    await assert.rejects(op(id,selected.reference,selected.oid),{code:"STALE_PLAN"});
    assert.equal(read("b"),"old\n");
    assert.equal(git("stash","list","--format=%H"),before);
  }
  const [,moved] = await api.listStashes(id);
  await api.stashApply(id,moved.reference,selected.oid);
  assert.equal(read("b"),"first\n");
  await api.stashDrop(id,moved.reference,selected.oid);
  assert.equal(git("stash","list","--format=%H"),before.split("\n")[0]);
});

await scenario("branch checkout cannot restore a like-named path", async ({id,git,write,read}) => {
  git("branch","b");
  write("b","unsaved\n");
  git("branch","-d","b");
  await assert.rejects(api.checkoutBranch(id,"b"));
  assert.equal(read("b"),"unsaved\n");
  assert.equal(git("branch","--show-current"),"main");
  write("b","old\n");
  for (const create of [false,true]) {
    const {batchItems:[item]} = await execute(await api.planBatchCheckout([id],"b",create));
    assert.equal(item.status,create ? "succeeded" : "failed");
    assert.equal(git("branch","--show-current"),create ? "b" : "main");
  }
});

for (const rename of [false,true]) {
  await scenario("recreated " + (rename ? "rename source" : "deleted file") + " is protected from shelve and checkbox commit", async ({id,git,write,read,commit,head}) => {
    if (rename) git("mv","b","new-name");
    else git("rm","b");
    write("b","replacement\n");
    const original = head(), index = git("write-tree");
    await assert.rejects(api.shelveChanges(id,"save",[rename ? "new-name" : "b"]),{code:"VALIDATION"});
    assert.equal((await api.listShelves(id)).length,0);
    await assert.rejects(commit([whole("b")]),{code:"MIXED_STAGED_CONFLICT"});
    const batch = await api.planBatchCommit([{worktreeId:id,mode:"checkbox",message:"bulk"}]);
    assert.equal(batch.batchPreflight[0].status,"skipped");
    assert.equal(head(),original);
    assert.equal(git("write-tree"),index);
    assert.equal(read("b"),"replacement\n");
    if (rename) assert.equal(read("new-name"),"old\n");
  });
}

await scenario("revert and hard reset protect untracked and ignored children of a replaced file", async ({id,dir,git,write,read,head}) => {
  const first = head();
  write("b","second\n");
  git("commit","-am","second");
  const original = head(), index = git("write-tree");
  fs.appendFileSync(path.join(dir,".git/info/exclude"),"\nignored-local.txt\n");
  fs.unlinkSync(path.join(dir,"b"));
  fs.mkdirSync(path.join(dir,"b"));
  write("b/child","untracked\n");
  write("b/ignored-local.txt","ignored\n");
  write("a","keep me\n");
  await assert.rejects(api.revertWorkingPaths(id,["a","b"]),{code:"VALIDATION"});
  for (const target of [first,original]) {
    const preview = await api.previewReset(id,target);
    await assert.rejects(api.resetToCommit(id,preview.planId,"hard"));
    assert.equal(head(),original);
    assert.equal(git("write-tree"),index);
    assert.equal(read("a"),"keep me\n");
    assert.equal(read("b/child"),"untracked\n");
    assert.equal(read("b/ignored-local.txt"),"ignored\n");
  }
});

for (const mode of ["stage","checkbox"]) {
  await scenario("batch " + mode + " distinguishes rejected commits from committed hook rewrites", async ({id,git,write,head}) => {
    write("b","unformatted\n");
    if (mode === "stage") git("add","b");
    const submit = async () => (await execute(await api.planBatchCommit([{worktreeId:id,mode,message:"format"}]))).batchItems[0];
    const before = head();
    await api.writeRepoHook(id,"pre-commit","#!/bin/sh\nexit 1\n",true);
    const aborted = await submit();
    assert.equal(head(),before);
    assert.equal(aborted.status,"failed");
    assert.equal(aborted.canRetry,true);
    await api.writeRepoHook(id,"pre-commit","#!/bin/sh\necho formatted > b\ngit add b\n",true);
    const committed = await submit();
    assert.equal(git("rev-parse","HEAD^"),before);
    assert.equal(git("show","HEAD:b"),"formatted");
    assert.equal(committed.canRetry,false);
    assert.equal(committed.status,"needsReview");
    assert.ok(committed.message.includes(head().slice(0,7)));
    assert.equal((await api.checkRecovery(id))[0][0].newHead,head());
    const retry = await api.planBatchCommit([{worktreeId:id,mode,message:"format"}]);
    assert.equal(retry.batchPreflight[0].status,"skipped");
  });
}

await scenario("shelving a replaced tracked file rejects before touching descendants", async ({id,dir,git,write,read})=>{
  fs.appendFileSync(path.join(dir,".git/info/exclude"),"\nignored-local.txt\n");
  git("rm","b");
  fs.mkdirSync(path.join(dir,"b"));
  write("b/child","untracked content\n");
  write("b/ignored-local.txt","ignored content\n");
  assert.equal(git("check-ignore","b/ignored-local.txt"),"b/ignored-local.txt");
  const status=git("status","--porcelain");
  for (const paths of [["b"],["b","b/"]]) {
    await assert.rejects(api.shelveChanges(id,"must not consume descendants",paths),/文件与目录路径冲突/);
    assert.equal(read("b/child"),"untracked content\n");
    assert.equal(read("b/ignored-local.txt"),"ignored content\n");
    assert.equal(git("status","--porcelain"),status);
    assert.equal((await api.listShelves(id)).length,0);
  }
});

await scenario("shelving a replaced directory rejects without touching the replacement file", async ({id,dir,git,write,read})=>{
  fs.mkdirSync(path.join(dir,"nested"));
  write("nested/old.txt","tracked child\n");
  git("add","nested/old.txt");
  git("commit","-m","directory fixture");
  git("rm","nested/old.txt");
  write("nested","replacement file\n");
  const status=git("status","--porcelain");
  await assert.rejects(api.shelveChanges(id,"must not consume the replacement",["nested/old.txt","nested"]),/文件与目录路径冲突/);
  assert.equal(read("nested"),"replacement file\n");
  assert.equal(git("status","--porcelain"),status);
  assert.equal((await api.listShelves(id)).length,0);
});

await scenario("shelving only an untracked child leaves the directory's other contents alone", async ({id,dir,git,write,read})=>{
  fs.appendFileSync(path.join(dir,".git/info/exclude"),"\nignored-local.txt\n");
  git("rm","b");
  fs.mkdirSync(path.join(dir,"b"));
  write("b/child","selected child\n");
  write("b/ignored-local.txt","ignored sibling\n");
  const shelf=await api.shelveChanges(id,"selected child only",["b/child"]);
  assert.equal(fs.existsSync(path.join(dir,"b/child")),false);
  assert.equal(read("b/ignored-local.txt"),"ignored sibling\n");
  assert.equal(git("diff","--cached","--name-status"),"D\tb");
  await api.unshelve(id,shelf.id,true);
  assert.equal(read("b/child"),"selected child\n");
  assert.equal(read("b/ignored-local.txt"),"ignored sibling\n");
  assert.equal(git("diff","--cached","--name-status"),"D\tb");
});

await scenario("nested GitLab projects are detected locally and stale or untrusted requests stop before HTTP", async ({id,git}) => {
  git("remote","add","origin","git@gitlab.com:example/team/fixture.git");
  const status=await api.getForkWorkflowStatus(id);
  assert.equal(status.targetRepo.host,"gitlab.com");
  assert.equal(status.targetRepo.owner,"example/team");
  assert.equal(status.targetRepo.repo,"fixture");
  const input={title:"test: scope",body:"offline",head:"topic",base:"main",draft:true};
  await assert.rejects(api.createGitLabMergeRequest(id,"gitlab.com/other/project",input),{code:"STALE_PLAN"});
  await api.trustRepository(id,false);
  await assert.rejects(api.listGitLabMergeRequests(id,"open",2),{code:"UNTRUSTED_REPO"});
});

await scenario("diagnostic preview and issue fields omit repository data, IPC inputs and error text", async ({id,dir,write,head})=>{
  const marker = "sensitive-fixture-394";
  const name = marker + ".txt";
  write(name, marker + "@example.invalid");
  await api.saveDraft(id,"main",marker,false);
  await api.createBranch(id,marker,null,false);
  await assert.rejects(api.createBranch(id,marker,null,false));
  await api.recordUiFault("promise");
  await assert.rejects(api.recordUiFault(marker));
  const report=await api.feedbackReport();
  assert.ok(report.log.includes("create_branch COMMAND_FAILED"));
  assert.ok(report.log.includes("frontend UNHANDLED_REJECTION"));
  assert.ok(report.count>0 && report.count<=512);
  const base=new URL(report.issueUrl);
  const attached=new URL(report.issueWithLogUrl);
  for(const url of [base,attached]){
    assert.equal(url.origin+url.pathname,"https://github.com/xiaoyuan0459/lightweight-git/issues/new");
    assert.equal(url.searchParams.get("template"),"bug_report.yml");
    assert.ok(url.searchParams.get("version"));
    assert.ok(url.searchParams.get("os"));
    assert.ok(url.href.length<=1900);
  }
  assert.equal(base.searchParams.get("logs"),report.environment);
  assert.ok(attached.searchParams.get("logs").includes("UNHANDLED_REJECTION"));
  const text=[JSON.stringify(report),attached.searchParams.get("logs")].join(" ");
  for(const secret of [marker,id,path.basename(dir),head(),"tester@example.invalid"]){
    assert.ok(!text.includes(secret),"private data reached the report");
  }
  await api.recordUiFault("vue");
  const frozen=await api.feedbackReport(report.through);
  assert.equal(frozen.count,report.count);
  assert.ok(!frozen.log.includes("frontend VUE_ERROR"));
  const folder=path.join(root,"diagnostics");
  assert.equal(fs.existsSync(folder),false);
  const filename=await api.saveFeedbackLog(report.through);
  assert.match(filename,/^Lightweight-Git-diagnostics-\d+\.txt$/);
  const saved=fs.readFileSync(path.join(folder,filename),"utf8");
  assert.ok(saved.includes("frontend UNHANDLED_REJECTION"));
  assert.ok(!saved.includes("frontend VUE_ERROR") && !saved.includes(marker) && !saved.includes(id));
});

await scenario("project commit identity, Git hooks management, and --no-verify end to end", async ({id,dir,git,write,commit})=>{
  const initialIdentity = await api.readRepoUserIdentity(id);
  assert.equal(initialIdentity.localName, null);
  assert.equal(initialIdentity.localEmail, null);

  const savedIdentity = await api.writeRepoUserIdentity(id, {
    name: "Project Author",
    email: "author@project.invalid",
  });
  assert.equal(savedIdentity.localName, "Project Author");
  assert.equal(savedIdentity.localEmail, "author@project.invalid");
  assert.equal(savedIdentity.nameSource, "local");
  assert.equal(savedIdentity.emailSource, "local");
  assert.equal(git("config", "--local", "--get", "user.name"), "Project Author");
  assert.equal(git("config", "--local", "--get", "user.email"), "author@project.invalid");

  const clearedIdentity = await api.writeRepoUserIdentity(id, { name: "", email: "" });
  assert.equal(clearedIdentity.localName, null);
  assert.equal(clearedIdentity.localEmail, null);

  const bareDir = fs.mkdtempSync(path.join(root, "bare-hooks-"));
  gitAt(bareDir, "init", "--bare", "-b", "main");
  git("remote", "add", "origin", bareDir);

  const overview = await api.listRepoHooks(id);
  assert.equal(overview.hooksPathSource, "default");
  assert.ok(overview.hooks.some(h => h.name === "pre-commit" && !h.exists));

  const writtenPre = await api.writeRepoHook(id, "pre-commit", "#!/bin/sh\r\necho blocked >&2\r\nexit 1\r\n", true);
  assert.equal(writtenPre.enabled, true);
  assert.equal(writtenPre.content, "#!/bin/sh\necho blocked >&2\nexit 1\n");

  const readPre = await api.readRepoHook(id, "pre-commit");
  assert.equal(readPre.enabled, true);
  assert.equal(readPre.content, "#!/bin/sh\necho blocked >&2\nexit 1\n");

  write("hook-check.txt", "v1\n");
  await assert.rejects(execute(await commit([whole("hook-check.txt")], { noVerify: false })));
  await execute(await commit([whole("hook-check.txt")], { noVerify: true }));

  const disabledSummary = await api.setRepoHookEnabled(id, "pre-commit", false);
  assert.equal(disabledSummary.enabled, false);
  write("hook-check.txt", "v2\n");
  await execute(await commit([whole("hook-check.txt")], { noVerify: false }));

  await api.writeRepoHook(id, "pre-push", "#!/bin/sh\r\necho push-blocked >&2\r\nexit 1\r\n", true);
  await assert.rejects(execute(await api.planPush({
    worktreeId: id, remote: "origin", localBranch: "main", setUpstream: true, noVerify: false,
  })));
  await execute(await api.planPush({
    worktreeId: id, remote: "origin", localBranch: "main", setUpstream: true, noVerify: true,
  }));

  const customPathOv = await api.setRepoHooksPath(id, ".githooks");
  assert.equal(customPathOv.localHooksPath, ".githooks");
  assert.equal(customPathOv.insideWorktree, true);
  const resetPathOv = await api.setRepoHooksPath(id, "");
  assert.equal(resetPathOv.localHooksPath, null);
  assert.equal(resetPathOv.hooksPathSource, "default");

  await api.deleteRepoHook(id, "pre-commit");
  const afterDelete = await api.listRepoHooks(id);
  assert.equal(afterDelete.hooks.find(h => h.name === "pre-commit")?.exists, false);
});

await scenario("merge summary compacts diffstat and listLogAuthors supports plus-sign author filter", async ({id,gen,git,write}) => {
  git("checkout","-b","ff-topic");
  write("author-feat.txt","alpha\nbeta\n");
  git("add","author-feat.txt");
  git("commit","--author=Alice+Dev <alice+dev@example.com>","-m","author feature commit");
  git("checkout","main");

  const merged = await api.mergeRef(id,"ff-topic");
  assert.equal(merged.status,"succeeded");
  assert.ok(merged.summary.includes("已快进合并 ff-topic"), merged.summary);
  assert.ok(merged.summary.includes("1 个文件变更"), merged.summary);
  assert.ok(!merged.summary.includes("create mode"), merged.summary);

  const authors = await api.listLogAuthors(id);
  assert.ok(authors.some(a => a.name === "Alice+Dev" && a.email === "alice+dev@example.com" && a.commitCount >= 1));

  const filtered = await api.readLog(id, {
    text: null,
    branch: null,
    author: "Alice+Dev <alice+dev@example.com>",
    path: null,
    since: null,
    until: null,
    matchCase: false,
    useRegex: false,
  }, gen, 50);
  assert.equal(filtered.commits.length, 1);
  assert.equal(filtered.commits[0]?.authorName, "Alice+Dev");
});

io.close();
process.stdin.unref();
assert.equal(count,0,"failed scenarios");
