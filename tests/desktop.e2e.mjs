import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { createInterface } from "node:readline";
import { execFileSync } from "node:child_process";
import { mockIPC } from "@tauri-apps/api/mocks";
import { api } from "../src/api/tauri.ts";

const root = process.argv[2];
assert.ok(root && path.basename(root).startsWith("rebased-api-"));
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

io.close();
process.stdin.unref();
assert.equal(count,0,"failed scenarios");
