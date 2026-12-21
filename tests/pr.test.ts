import assert from "node:assert/strict";
import fs from "node:fs";
import { registerHooks } from "node:module";
import path from "node:path";
import test from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

registerHooks({
  resolve(specifier, context, nextResolve) {
    if ((specifier.startsWith("./") || specifier.startsWith("../")) && !path.extname(specifier) && context.parentURL) {
      const parentPath = fileURLToPath(context.parentURL);
      const candidate = path.resolve(path.dirname(parentPath), `${specifier}.ts`);
      if (fs.existsSync(candidate)) {
        return { shortCircuit: true, url: pathToFileURL(candidate).href };
      }
    }
    return nextResolve(specifier, context);
  },
});

globalThis.window = { crypto: globalThis.crypto } as unknown as Window & typeof globalThis;
const { clearMocks, mockIPC } = await import("@tauri-apps/api/mocks");
mockIPC(() => null, { shouldMockEvents: true });

const { state } = await import("../src/stores/state.ts");
const { clearToasts, toastState } = await import("../src/stores/toast.ts");
const { setLocale, t } = await import("../src/i18n/index.ts");
const prStore = await import("../src/stores/pr.ts");
const {
  buildStructuredPrBody, composeConventionalTitle, draftPrFromCommits, validateConventionalTitle,
} = await import("../src/utils/prFormat.ts");

test.beforeEach(() => {
  clearMocks();
  clearToasts();
  prStore.resetPrState();
  setLocale("zh-CN");
  state.tauriAvailable = true;
  state.activeWorktreeId = "wt-fork";
  state.modal = { kind: "none" };
});

test("prFormat validates Conventional Commits, composes titles, formats structured bodies, and drafts from commits", () => {
  const ok = validateConventionalTitle("feat(auth)!: isolate repo credentials");
  assert.equal(ok.valid, true);
  if (ok.valid) {
    assert.equal(ok.type, "feat");
    assert.equal(ok.scope, "auth");
    assert.equal(ok.breaking, true);
    assert.equal(ok.subject, "isolate repo credentials");
  }
  assert.equal(validateConventionalTitle("add login").valid, false);
  assert.equal(validateConventionalTitle("unknown: bad").valid, false);

  assert.equal(composeConventionalTitle("fix", "pr/ui", "handle 422", false), "fix(pr/ui): handle 422");

  const body = buildStructuredPrBody(
    { why: "Fix auth leak", what: "- Scope per repo", impact: "git-core", testing: "cargo test" },
    t("pr.templateBody"),
  );
  assert.match(body, /## 背景 \(Why\)\nFix auth leak/);
  assert.match(body, /## 测试建议 \(Testing\)\ncargo test/);

  const drafted = draftPrFromCommits(
    [{ shortOid: "abc1234", subject: "fix(sync): rebase onto upstream/main" }],
    "fix/upstream-sync",
  );
  assert.equal(drafted.type, "fix");
  assert.equal(drafted.scope, "sync");
  assert.equal(drafted.subject, "rebase onto upstream/main");
  assert.match(drafted.what, /abc1234/);
});

test("pr store loads Fork status, PR list, syncs with upstream, and creates PR with toast feedback", async () => {
  const prItems = [
    {
      number: 12,
      title: "feat: initial pr",
      state: "open",
      draft: false,
      merged: false,
      htmlUrl: "https://github.com/org/app/pull/12",
      author: "alice",
      headLabel: "me:feat/a",
      headRef: "feat/a",
      baseRef: "main",
      labels: ["enhancement"],
      createdAt: "2026-12-18T00:00:00Z",
      updatedAt: "2026-12-18T01:00:00Z",
      body: "",
    },
  ];
  let createdInput: Record<string, unknown> | null = null;

  mockIPC((cmd, args = {}) => {
    if (cmd === "get_fork_workflow_status") {
      return {
        targetRepo: { host: "github.com", owner: "org", repo: "app", remoteName: "upstream" },
        forkRepo: { host: "github.com", owner: "me", repo: "app", remoteName: "origin" },
        isForkWorkflow: true,
        currentBranch: "feat/pr-ui",
        detached: false,
        isDefaultBranch: false,
        upstreamRemote: "upstream",
        defaultBaseBranch: "main",
        baseRef: "upstream/main",
        aheadOfBase: 2,
        behindBase: 1,
        headPushedToOrigin: true,
        workingTreeDirty: false,
        branchCommits: [{ shortOid: "1112223", subject: "feat: add pr dialog" }],
      };
    }
    if (cmd === "list_github_pull_requests") {
      return {
        repoFullName: "org/app",
        items: prItems,
        authenticatedAs: "me",
      };
    }
    if (cmd === "sync_with_upstream") {
      return "已基于最新 upstream/main 完成变基同步";
    }
    if (cmd === "create_github_pull_request") {
      createdInput = args.input as Record<string, unknown>;
      return {
        number: 13,
        title: String(createdInput.title),
        htmlUrl: "https://github.com/org/app/pull/13",
        state: "open",
        draft: Boolean(createdInput.draft),
      };
    }
    return null;
  }, { shouldMockEvents: true });

  const fork = await prStore.loadForkWorkflowStatus("wt-fork");
  assert.equal(fork?.isForkWorkflow, true);
  assert.equal(fork?.behindBase, 1);

  const items = await prStore.loadPullRequests("wt-fork", "open");
  assert.equal(items.length, 1);
  assert.equal(prStore.prState.repoFullName, "org/app");
  assert.equal(prStore.prState.authenticatedAs, "me");

  const syncSummary = await prStore.syncWithUpstream("wt-fork", "rebase");
  assert.match(syncSummary ?? "", /upstream\/main/);
  assert.equal(toastState.items.at(-1)?.kind, "success");

  // Invalid Conventional Commits title is rejected upfront without calling IPC.
  const rejected = await prStore.createPullRequest("wt-fork", {
    title: "bad title without prefix",
    body: "## Why\nx",
    base: "main",
    draft: false,
  });
  assert.equal(rejected, null);
  assert.equal(createdInput, null);
  assert.equal(toastState.items.at(-1)?.kind, "error");

  const created = await prStore.createPullRequest("wt-fork", {
    title: "feat(pr): add workflow modal",
    body: "## Why\nSupport PRs",
    base: "main",
    draft: false,
  });
  assert.equal(created?.number, 13);
  assert.equal(prStore.prState.lastCreated?.number, 13);
  assert.equal(toastState.items.at(-1)?.kind, "success");

  prStore.openGitHubPrModal("create");
  assert.deepEqual(state.modal, { kind: "githubPr", prTab: "create" });
});

test("GitLab selects the active project, pages MRs and pins the branch for draft creation", async () => {
  let created = null;
  mockIPC((cmd, args = {}) => {
    if (cmd === "get_fork_workflow_status") return {
      targetRepo: {host:"gitlab.com",owner:"org/group",repo:"app"}, currentBranch:"feature",
    };
    if (cmd === "list_gitlab_merge_requests") return {
      repoFullName:"org/group/app", items:[{number:args.page === 2 ? 7 : 10}], hasMore:args.page === 1,
    };
    if (cmd === "create_gitlab_merge_request") {
      created=args;
      return {number:11,title:"Draft: fix: validate",draft:true};
    }
    throw new Error("unexpected API command");
  });
  await prStore.loadForkWorkflowStatus();
  await prStore.loadPullRequests();
  assert.equal(prStore.prState.hasMore,true);
  const items=await prStore.loadPullRequests("wt-fork","open",2);
  assert.deepEqual(items.map(it => it.number),[7]);
  assert.equal(prStore.prState.hasMore,false);
  const input={title:"fix: validate",base:"main",body:"test",draft:true};
  const receipt=await prStore.createPullRequest("wt-fork",input);
  assert.equal(receipt?.number,11);
  assert.deepEqual(created,{worktreeId:"wt-fork",project:"gitlab.com/org/group/app",input:{...input,head:"feature"}});
});

test("failed switch to another repository cannot expose the previous PR list or fork", async () => {
  mockIPC((cmd) => {
    if (state.activeWorktreeId === "other") throw { message: "offline" };
    if (cmd === "get_fork_workflow_status") return { currentBranch: "previous" };
    return { repoFullName: "prev/team", items: [{ number: 1 }], authenticatedAs: "prev" };
  });
  await Promise.all([prStore.loadForkWorkflowStatus(), prStore.loadPullRequests()]);
  assert.equal(prStore.prState.items.length, 1);
  state.activeWorktreeId = "other";
  await Promise.all([prStore.loadForkWorkflowStatus(), prStore.loadPullRequests()]);
  assert.equal(prStore.prState.forkStatus, null);
  assert.equal(prStore.prState.repoFullName, "");
  assert.equal(prStore.prState.authenticatedAs, null);
  assert.deepEqual(prStore.prState.items, []);
});

test("pr store surfaces error toast when listGitHubPullRequests fails", async () => {
  mockIPC((cmd) => {
    if (cmd === "list_github_pull_requests") {
      throw { code: "VALIDATION", message: "HTTP 403 rate limit exceeded" };
    }
    return null;
  }, { shouldMockEvents: true });

  const out = await prStore.loadPullRequests("wt-fork", "open");
  assert.deepEqual(out, []);
  assert.match(prStore.prState.listError ?? "", /403/);
  assert.equal(toastState.items.at(-1)?.kind, "error");
});
