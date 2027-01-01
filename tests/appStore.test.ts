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

const store = await import("../src/stores/appStore.ts");
const { api } = await import("../src/api/tauri.ts");
const { authPrompt, submitGitAuth, cancelGitAuth } = await import("../src/api/authPrompt.ts");
const { SHORTCUT_DEFINITIONS, handleShortcut, isMac, resolveBindings, shortcutHint, shortcutLabel } = await import("../src/composables/useShortcuts.ts");
const { canRecordCombo } = await import("../src/utils/shortcutKeys.ts");
const { vaultPrompt } = await import("../src/api/vaultPrompt.ts");
const { MAX_LOADED_LOG_COMMITS } = await import("../src/utils/workspaceState.ts");

function makeRepoOverview(worktreeId: string, isActive = false, branchHead = "main") {
  return {
    record: {
      worktreeId,
      repoId: `repo-${worktreeId}`,
      path: `/tmp/${worktreeId}`,
      displayName: worktreeId,
      trusted: true,
      isFavorite: false,
      watchLive: false,
      lastCheckedAt: 1000,
      snapshot: {
        branchHead,
        detached: false,
        unborn: false,
        upstream: null,
        ahead: 0,
        behind: 0,
        changedCount: 0,
        untrackedCount: 0,
        conflictCount: 0,
        lastCommitOid: "abc1234",
        lastCommitSubject: "init",
        lastCommitTime: 1000,
        ongoingOp: "none",
        available: true,
        unavailableReason: null,
        snapshotTruncated: false,
      },
      updatedAt: 1000,
    },
    isActive,
    watchDegraded: null,
  };
}

function makeCommit(idx: number) {
  const oid = idx.toString(16).padStart(40, "0");
  return {
    oid,
    shortOid: oid.slice(0, 7),
    parents: [],
    authorName: "Tester",
    authorEmail: "tester@example.invalid",
    authorTime: 1700000000 + idx,
    committerTime: 1700000000 + idx,
    subject: `commit ${idx}`,
    refs: [],
    graph: { column: 0, color: 0, laneCountBefore: 1, laneCountAfter: 1, passThrough: [], mergeLines: [] },
  };
}

function makeDefaultHandlers(overrides: Record<string, (args: Record<string, unknown>) => unknown> = {}) {
  let viewGen = 1;
  const savedDrafts = new Map<string, { worktreeId: string; branchName: string; message: string; amend: boolean; updatedAt: number }>();
  const repos = [makeRepoOverview("wt1", true)];
  const handlers: Record<string, (args: Record<string, unknown>) => unknown> = {
    open_workspace: () => ({ repositories: repos, settings: store.state.settings, diagnostics: makeDiag() }),
    list_repositories: () => repos,
    get_diagnostics: makeDiag,
    focus_repo: (args) => {
      viewGen += 1;
      const worktreeId = String(args.worktreeId);
      const item = repos.find((r) => r.record.worktreeId === worktreeId) ?? repos[0];
      const branch = item.record.snapshot?.branchHead ?? "main";
      return {
        identity: {
          repoId: item.record.repoId,
          worktreeId,
          commonDir: `${item.record.path}/.git`,
          gitDir: `${item.record.path}/.git`,
          worktreeRoot: item.record.path,
          displayName: item.record.displayName,
          isLinkedWorktree: false,
          isBare: false,
          ongoingOp: "none",
        },
        record: item.record,
        viewGen,
        viewState: {
          activeTab: "log",
          selectedCommitOid: null,
          logScrollTop: 0,
          filterText: null,
          filterBranch: null,
          filterAuthor: null,
          filterPath: null,
          filterMatchCase: false,
          filterUseRegex: false,
          checkedPaths: {},
          checkedLines: {},
          checkedFingerprint: null,
          commitModeOverride: null,
          paneLeftPct: 20,
          paneRightPct: 23,
        },
        draft: savedDrafts.get(`${worktreeId}:${branch}`) ?? null,
        pendingRecoveries: [],
      };
    },
    read_status: () => ({
      branchOid: "1".repeat(40),
      branchHead: "main",
      detached: false,
      unborn: false,
      upstream: null,
      ahead: 0,
      behind: 0,
      ongoingOp: "none",
      stateFingerprint: "fp-default",
      entries: [],
    }),
    list_branches: () => [],
    list_log_authors: () => [],
    list_stashes: () => [],
    list_shelves: () => [],
    list_changelists: () => [],
    list_tags: () => [],
    inspect_repo_capabilities: () => ({
      isShallow: false,
      isBare: false,
      isLinkedWorktree: false,
      sparseCheckoutEnabled: false,
      sparsePatterns: [],
      submodules: [],
      lfsDetected: false,
      lfsAvailable: false,
      lfsTrackedCount: 0,
    }),
    read_log: (args) => ({
      taskId: "t-log",
      queryId: "q-1",
      viewGen: args.viewGen,
      commits: [makeCommit(1)],
      hasMore: false,
      totalEmitted: 1,
      done: true,
    }),
    read_commit_detail: (args) => ({
      oid: String(args.oid),
      shortOid: String(args.oid).slice(0, 7),
      parents: [],
      parentIndex: 0,
      authorName: "Tester",
      authorEmail: "tester@example.invalid",
      authorTime: 1700000000,
      committerName: "Tester",
      committerTime: 1700000000,
      subject: "commit 1",
      body: "",
      branches: ["main"],
      files: [],
    }),
    list_operation_logs: () => [],
    save_view_state: () => null,
    save_draft: (args) => {
      savedDrafts.set(`${args.worktreeId}:${args.branchName}`, {
        worktreeId: String(args.worktreeId),
        branchName: String(args.branchName),
        message: String(args.message),
        amend: Boolean(args.amend),
        updatedAt: 1001,
      });
      return null;
    },
    load_draft: (args) => savedDrafts.get(`${args.worktreeId}:${args.branchName}`) ?? null,
    ...overrides,
  };
  return { handlers, savedDrafts };
}

function makeDiag() {
  return {
    openRepoCount: 1,
    liveWatchCount: 0,
    activeWatcherCount: 1,
    activeTaskCount: 0,
    logCacheBytes: 0,
    diffCacheBytes: 0,
    viewGen: 2,
    dbPath: "/tmp/state.sqlite3",
  };
}

function resetStoreState() {
  store.clearDraftDirty();
  store.state.settings.keybindings = {};
  Object.assign(store.state, {
    leftPaneOpen: true,
    leftSubTab: "changes",
    tauriAvailable: true,
    loadingWorkspace: false,
    repositories: [],
    activeWorktreeId: null,
    activeIdentity: null,
    viewMode: "single",
    viewGen: 0,
    status: null,
    expandedUntrackedDirs: {},
    branches: [],
    logCommits: [],
    logQueryId: null,
    logHasMore: false,
    logCapped: false,
    logTotalEmitted: 0,
    logLoading: false,
    logScrollTop: 0,
    selectedCommitOid: null,
    commitDetail: null,
    centerTabs: [],
    activeCenterTabId: "log",
    checkedFiles: {},
    checkedHunks: {},
    checkedLines: {},
    commitMessage: "",
    amendMode: false,
    commitNoVerify: false,
    savedNonAmendDraft: null,
    repoUserIdentity: null,
    logAuthors: [],
    logAuthorsLoading: false,
    logAuthorsWorktreeId: null,
    bannerError: null,
    bannerNotice: null,
    modal: { kind: "none" },
  });
}

test.beforeEach(() => {
  clearMocks();
  resetStoreState();
});

test("initializeWorkspace focuses active repository rather than index 0", async () => {
  const repos = [makeRepoOverview("wt-cold", false), makeRepoOverview("wt-active", true)];
  const focused: string[] = [];
  const { handlers } = makeDefaultHandlers({
    open_workspace: () => ({ repositories: repos, settings: store.state.settings, diagnostics: makeDiag() }),
    list_repositories: () => repos,
    focus_repo: (args) => {
      focused.push(String(args.worktreeId));
      return makeDefaultHandlers().handlers.focus_repo(args);
    },
  });
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null, { shouldMockEvents: true });

  await store.initializeWorkspace();
  assert.deepEqual(focused, ["wt-active"]);
  assert.equal(store.state.activeWorktreeId, "wt-active");
});

test("checkbox preview excludes recreated files even if an older view checked them", async () => {
  const { handlers } = makeDefaultHandlers();
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null, { shouldMockEvents: true });
  await store.focusRepository("wt1");
  const fresh = (path: string) => ({
    path, origPath: null, indexStatus: "untracked" as const, worktreeStatus: "untracked" as const,
    isStaged: false, isUnstaged: false, isMixed: false, isUntracked: true, isConflict: false,
  });
  const staged = { ...fresh("deleted"), isStaged: true, isUntracked: false, worktreeStatus: "unmodified" as const };
  store.state.status = { ...store.state.status!, entries: [
    { ...staged, indexStatus: "deleted" },
    { ...staged, path: "moved", origPath: "old", indexStatus: "renamed" },
    fresh("deleted"), fresh("old"), fresh("other"),
  ] };
  store.state.checkedFiles = { deleted: true, old: true, other: true };
  assert.deepEqual(store.buildCheckboxSelections(), [{ kind: "wholeFile", path: "other" }]);
});

test("changing commit mode and cancelling amend preserve the draft without Git writes", async t => {
  const { handlers, savedDrafts } = makeDefaultHandlers();
  const calls: string[] = [];
  mockIPC((cmd, args = {}) => {
    calls.push(cmd);
    return handlers[cmd]?.(args as Record<string, unknown>) ?? null;
  }, { shouldMockEvents: true });
  await store.focusRepository("wt1");
  t.after(() => { delete store.state.commitModeOverrides.wt1; });
  calls.length = 0;
  store.state.commitMessage = "unfinished";
  store.state.checkedHunks = { "a.txt": ["h1"] };
  for (const mode of ["stage", "checkbox"] as const) {
    await store.switchCommitMode(mode, "workspace");
    assert.equal(store.effectiveCommitMode.value, mode);
    assert.equal(store.state.commitMessage, "unfinished");
    assert.deepEqual(store.state.checkedHunks["a.txt"], ["h1"]);
  }
  await store.toggleAmend(true);
  store.state.commitMessage = "replacement";
  await store.toggleAmend(false);
  assert.equal(store.state.commitMessage, "unfinished");
  assert.equal(savedDrafts.get("wt1:main")?.message, "unfinished");
  assert.equal(calls.filter(cmd => cmd === "read_status").length, 2);
  const allowed = new Set([
    "read_status", "list_branches", "list_stashes", "list_shelves", "list_changelists", "list_tags",
    "inspect_repo_capabilities", "load_draft", "save_draft", "save_view_state",
  ]);
  assert.deepEqual(calls.filter(cmd => !allowed.has(cmd)), []);
});

test("default shortcut names and bindings are unique on both platforms", () => {
  for (const def of SHORTCUT_DEFINITIONS) {
    assert.ok(canRecordCombo(def.defaultWin), def.id);
    assert.ok(canRecordCombo(def.defaultMac), def.id);
    assert.ok(!shortcutLabel(def.id).startsWith("shortcuts."), def.id);
  }
  for (const key of ["id", "defaultWin", "defaultMac"] as const) {
    const entries = SHORTCUT_DEFINITIONS.map(def => def[key].trim().toLowerCase());
    assert.ok(entries.every(Boolean));
    assert.equal(new Set(entries).size, entries.length, key);
  }
});

function shortcutPress(key: string, options: Partial<KeyboardEvent> = {}, element?: string) {
  const target = element && {
    tagName: element.split(".")[0],
    classList: { contains: (name: string) => element.endsWith("." + name) },
    isContentEditable: element === "editor",
    closest: (selector: string) => selector.includes(".cm-editor") && element === "CodeMirror",
  };
  const called: string[] = [];
  const actions = Object.fromEntries(SHORTCUT_DEFINITIONS.map(({ id }) => [id, () => { called.push(id); }]));
  let prevented = false;
  const event = { key, target, preventDefault: () => { prevented = true; }, ...options } as KeyboardEvent;
  handleShortcut(event, actions as Parameters<typeof handleShortcut>[1], () => { called.push("escape"); return true; });
  return { called, prevented };
}

function singleWorkspace() {
  store.state.repositories = [makeRepoOverview("wt1", true)];
  store.state.activeWorktreeId = "wt1";
}

function activateDiff() {
  store.state.centerTabs = [{
    id: "diff-1", tabKind: "diff", title: "a", source: "changes",
    target: { kind: "worktreeVsHead", path: "a" }, loading: false, diff: null, error: null,
  }];
  store.state.activeCenterTabId = "diff-1";
}

function pressCombo(combo: string, extra: Partial<KeyboardEvent> = {}) {
  const parts = combo.split("+");
  const key = parts.pop()!;
  return shortcutPress(key.length === 1 ? key.toLowerCase() : key, {
    ctrlKey: parts.includes("Ctrl"), metaKey: parts.includes("Meta"),
    altKey: parts.includes("Alt"), shiftKey: parts.includes("Shift"), ...extra,
  });
}

for (const platform of ["defaultWin", "defaultMac"] as const) {
  test(`every ${platform} binding dispatches once, with no repeat or modal fallthrough`, t => {
    singleWorkspace();
    store.state.commitModeOverrides.wt1 = "stage";
    t.after(() => { delete store.state.commitModeOverrides.wt1; });
    activateDiff();
    store.state.settings.keybindings = Object.fromEntries(SHORTCUT_DEFINITIONS.map(d => [d.id, d[platform]]));
    for (const def of SHORTCUT_DEFINITIONS) {
      const combo = def[platform];
      assert.deepEqual(pressCombo(combo), { called: [def.id], prevented: true }, combo);
      assert.deepEqual(pressCombo(combo, { repeat: true }), { called: [], prevented: true }, combo);
      assert.deepEqual(pressCombo(combo, { isComposing: true }), { called: [], prevented: false }, combo);
      assert.deepEqual(pressCombo(combo, { defaultPrevented: true }).called, [], combo);
    }
    store.state.modal = { kind: "operationPreview" };
    for (const def of SHORTCUT_DEFINITIONS) {
      assert.deepEqual(pressCombo(def[platform]).called, [], def.id);
    }
  });
}

test("overview shortcuts only expose workspace operations and never use a hidden diff or index", t => {
  singleWorkspace();
  store.state.commitModeOverrides.wt1 = "stage";
  t.after(() => { delete store.state.commitModeOverrides.wt1; });
  activateDiff();
  store.state.viewMode = "overview";
  const allowed = new Set([
    "openRepository", "initRepo", "cloneRepo", "settings", "shortcuts", "toggleConsole", "repoPicker",
    "toggleOverview", "refresh", "fetch", "focusCommit", "pushPreview", "branchPicker",
  ]);
  for (const def of SHORTCUT_DEFINITIONS) {
    const combo = isMac ? def.defaultMac : def.defaultWin;
    assert.deepEqual(pressCombo(combo).called, allowed.has(def.id) ? [def.id] : [], def.id);
  }
});

test("rebinding Enter and hunk navigation updates hints and disables old keys until reset", () => {
  singleWorkspace();
  const composer = "TEXTAREA.commit-textarea";
  const other = isMac ? "Ctrl" : "Meta";
  store.state.settings.keybindings = { commitPushPreview: `${other}+Enter`, nextHunk: "F8" };
  assert.deepEqual(shortcutPress("Enter", { ctrlKey: isMac, metaKey: !isMac }, composer).called, ["commitPushPreview"]);
  assert.deepEqual(shortcutPress("Enter", { ctrlKey: !isMac, metaKey: isMac }, composer).called, ["commitPreview"]);
  assert.equal(shortcutHint("nextHunk"), "F8");
  assert.deepEqual(pressCombo("F8").called, []);
  activateDiff();
  assert.deepEqual(pressCombo("F8").called, ["nextHunk"]);
  assert.deepEqual(pressCombo("F7").called, []);
  store.state.settings.keybindings = {};
  assert.equal(shortcutHint("nextHunk"), "F7");
  assert.deepEqual(pressCombo("F8").called, []);
  assert.deepEqual(pressCombo("F7").called, ["nextHunk"]);
  assert.deepEqual(shortcutPress("Enter", { ctrlKey: isMac, metaKey: !isMac }, composer).called, ["commitPreview"]);
});

test("shortcut scopes do not dispatch hidden workspace, changes, index or diff actions", () => {
  const ctrl = isMac ? { metaKey: true } : { ctrlKey: true };
  assert.deepEqual(shortcutPress("F1").called, ["shortcuts"]);
  assert.deepEqual(shortcutPress("o", ctrl).called, ["openRepository"]);
  assert.deepEqual(shortcutPress("k", ctrl).called, []);
  singleWorkspace();
  assert.deepEqual(shortcutPress("t", ctrl).called, ["updateFf"]);
  store.state.viewMode = "overview";
  assert.deepEqual(shortcutPress("t", ctrl).called, []);
  assert.deepEqual(shortcutPress("F5").called, ["refresh"]);
  store.state.viewMode = "single";
  store.state.leftSubTab = "stash";
  assert.deepEqual(shortcutPress("Enter", ctrl).called, []);
  assert.deepEqual(shortcutPress("k", ctrl).called, ["focusCommit"]);
  store.state.leftSubTab = "changes";
  assert.deepEqual(shortcutPress("s", { altKey: true }).called, []);
  store.state.commitModeOverrides.wt1 = "stage";
  try {
    assert.deepEqual(shortcutPress("s", { altKey: true }).called, ["stageFile"]);
    store.state.leftPaneOpen = false;
    assert.deepEqual(shortcutPress("s", { altKey: true }).called, []);
  } finally { delete store.state.commitModeOverrides.wt1; }
  assert.deepEqual(shortcutPress("F7").called, []);
  activateDiff();
  assert.deepEqual(shortcutPress("F7", { shiftKey: true }).called, ["prevHunk"]);
  assert.deepEqual(shortcutPress("F7", ctrl).called, []);
  assert.deepEqual(shortcutPress("F3", {}, "INPUT.diff-search-input").called, ["nextMatch"]);
});

test("commit previews respect composer focus, IME, repeats and custom bindings", () => {
  singleWorkspace();
  const composer = "TEXTAREA.commit-textarea";
  for (const chord of [{ ctrlKey: true }, { metaKey: true }]) {
    assert.deepEqual(shortcutPress("Enter", chord, composer), { called: ["commitPreview"], prevented: true });
    for (const change of [{ repeat: true }, { isComposing: true }, { keyCode: 229 }, { defaultPrevented: true }]) {
      assert.deepEqual(shortcutPress("Enter", { ...chord, ...change }, composer).called, []);
    }
  }
  assert.deepEqual(shortcutPress("Enter", {}, composer), { called: [], prevented: false });
  assert.deepEqual(shortcutPress("Enter", { ctrlKey: !isMac, metaKey: isMac, shiftKey: true }, composer).called, ["commitPushPreview"]);
  assert.deepEqual(shortcutPress("Enter", { ctrlKey: true, altKey: true }, composer).called, []);
  store.state.settings.keybindings.commitPreview = "Ctrl+J";
  assert.equal(shortcutHint("commitPreview"), "Ctrl+J");
  assert.deepEqual(shortcutPress("Enter", { ctrlKey: true }, composer).called, []);
  assert.deepEqual(shortcutPress("Enter", { metaKey: true }, composer).called, []);
  assert.deepEqual(shortcutPress("j", { ctrlKey: true }, composer).called, ["commitPreview"]);
});

test("editing, menus and prompts take priority over application actions", () => {
  singleWorkspace();
  const ctrl = isMac ? { metaKey: true } : { ctrlKey: true };
  for (const element of ["INPUT", "TEXTAREA", "SELECT", "editor", "CodeMirror"]) {
    assert.deepEqual(shortcutPress("d", ctrl, element), { called: [], prevented: false });
    assert.deepEqual(shortcutPress("k", { ...ctrl, shiftKey: true }, element).called, []);
  }
  assert.deepEqual(shortcutPress("F5", { repeat: true }), { called: [], prevented: true });
  assert.deepEqual(shortcutPress("Escape", {}, "CodeMirror").called, []);
  assert.deepEqual(shortcutPress("Escape", { defaultPrevented: true }).called, []);
  assert.deepEqual(shortcutPress("Escape", { repeat: true }).called, []);
  assert.deepEqual(shortcutPress("Escape").called, ["escape"]);
  store.state.modal = { kind: "settings" };
  assert.deepEqual(shortcutPress("F1").called, []);
  assert.deepEqual(shortcutPress("Escape").called, []);
  store.state.modal = { kind: "none" };
  for (const prompt of [authPrompt, vaultPrompt]) {
    prompt.open = true;
    try { assert.deepEqual(shortcutPress("k", ctrl).called, []); }
    finally { prompt.open = false; }
  }
  const oldDocument = Object.getOwnPropertyDescriptor(globalThis, "document");
  Object.defineProperty(globalThis, "document", { value: { querySelector: () => ({}) }, configurable: true });
  try { assert.deepEqual(shortcutPress("k", ctrl).called, []); }
  finally {
    if (oldDocument) Object.defineProperty(globalThis, "document", oldDocument);
    else Reflect.deleteProperty(globalThis, "document");
  }
});

test("conflicting persisted bindings stay inactive until resolved", () => {
  singleWorkspace();
  const overrides = { search: "ctrl+D", pushPreview: "CTRL+d", openDiff: "Ctrl+D" };
  const map = resolveBindings(overrides, false);
  assert.deepEqual(map.conflicts, new Set(["search", "openDiff", "pushPreview"]));
  assert.equal(resolveBindings({}, true).byId.get("openDiff"), "Meta+D");
  store.state.settings.keybindings = overrides;
  assert.deepEqual(shortcutPress("d", { ctrlKey: true }).called, []);
  store.state.settings.keybindings = {};
  assert.deepEqual(shortcutPress("d", { ctrlKey: !isMac, metaKey: isMac }).called, ["openDiff"]);
});

test("branch switch flushes active draft to previous branch and isolates editor per branch", async () => {
  let currentBranch = "main";
  const { handlers, savedDrafts } = makeDefaultHandlers({
    read_status: () => ({
      branchOid: "1".repeat(40),
      branchHead: currentBranch,
      detached: false,
      unborn: false,
      upstream: null,
      ahead: 0,
      behind: 0,
      ongoingOp: "none",
      stateFingerprint: `fp-${currentBranch}`,
      entries: [],
    }),
  });
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null, { shouldMockEvents: true });

  await store.focusRepository("wt1");
  store.state.commitMessage = "draft on main";
  store.markDraftDirty();

  currentBranch = "feature/alpha";
  await store.refreshActiveRepo();
  assert.equal(savedDrafts.get("wt1:main")?.message, "draft on main");
  assert.equal(store.state.commitMessage, "");

  currentBranch = "main";
  await store.refreshActiveRepo();
  assert.equal(store.state.commitMessage, "draft on main");
});

test("confirmAndExecutePlan surfaces commit_done_push_failed in pushPending modal without dropping receipt", async () => {
  const { handlers } = makeDefaultHandlers({
    execute_plan: () => ({
      taskId: "task-commit",
      planId: "plan-1",
      stage: "commit_done_push_failed",
      commitOutcome: {
        newHead: "a".repeat(40),
        shortHead: "aaaaaaa",
        newTree: "b".repeat(40),
        committedPaths: ["a.txt"],
        mode: "checkbox",
        recoveryId: "rec-1",
        syncedIndex: true,
        warning: null,
      },
      pushOutcome: null,
      updateOutcome: null,
      batchItems: [],
      pushPendingAfterCommit: null,
      error: "Validation error: No remotes configured for push",
      finished: true,
    }),
  });
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null, { shouldMockEvents: true });

  await store.focusRepository("wt1");
  store.state.commitMessage = "local commit";
  store.state.modal = { kind: "operationPreview" };
  await store.confirmAndExecutePlan("plan-1");

  assert.equal(store.state.commitMessage, "");
  assert.ok(store.state.bannerNotice?.includes("aaaaaaa"));
  assert.ok(store.state.bannerError?.includes("No remotes"));
  assert.equal(store.state.modal.kind, "pushPending");
  assert.equal(store.state.modal.pushPending?.preview, null);
  assert.ok(store.state.modal.pushPending?.pushError?.includes("No remotes"));
});

test("focusRepository warns when restored checked paths have a changed stateFingerprint", async () => {
  const base = makeDefaultHandlers();
  const handlers = {
    ...base.handlers,
    focus_repo: (args: Record<string, unknown>) => {
      const res = base.handlers.focus_repo(args) as Record<string, unknown>;
      (res.viewState as Record<string, unknown>).checkedPaths = { "a.txt": [] };
      (res.viewState as Record<string, unknown>).checkedFingerprint = "fp-old";
      return res;
    },
    read_status: () => ({
      branchOid: "1".repeat(40),
      branchHead: "main",
      detached: false,
      unborn: false,
      upstream: null,
      ahead: 0,
      behind: 0,
      ongoingOp: "none",
      stateFingerprint: "fp-new",
      entries: [],
    }),
  };
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null, { shouldMockEvents: true });

  await store.focusRepository("wt1");
  assert.equal(store.state.checkedFiles["a.txt"], true);
  assert.ok(store.state.bannerNotice?.includes("已变化"));
});

test("focusRepository restores deep scroll position and loadMoreLog caps at MAX_LOADED_LOG_COMMITS", async () => {
  const base = makeDefaultHandlers();
  const page1 = Array.from({ length: 40 }, (_, i) => makeCommit(i + 1));
  const page2 = Array.from({ length: 40 }, (_, i) => makeCommit(i + 41));
  const handlers = {
    ...base.handlers,
    focus_repo: (args: Record<string, unknown>) => {
      const res = base.handlers.focus_repo(args) as Record<string, unknown>;
      (res.viewState as Record<string, unknown>).logScrollTop = 1400;
      (res.viewState as Record<string, unknown>).selectedCommitOid = makeCommit(60).oid;
      return res;
    },
    read_log: (args: Record<string, unknown>) => ({
      taskId: "t1",
      queryId: "q-deep",
      viewGen: args.viewGen,
      commits: page1,
      hasMore: true,
      totalEmitted: 40,
      done: true,
    }),
    read_log_next_page: (args: Record<string, unknown>) => ({
      taskId: "t2",
      queryId: String(args.queryId),
      viewGen: args.viewGen,
      commits: page2,
      hasMore: false,
      totalEmitted: 80,
      done: true,
    }),
  };
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null, { shouldMockEvents: true });

  const prevTick = store.state.logScrollRestoreTick;
  await store.focusRepository("wt1");
  assert.equal(store.state.logCommits.length, 80);
  assert.equal(store.state.logScrollTop, 1400);
  assert.equal(store.state.selectedCommitOid, makeCommit(60).oid);
  assert.equal(store.state.commitDetail?.oid, makeCommit(60).oid);
  assert.equal(store.state.logScrollRestoreTick, prevTick + 1);

  // Verify MAX_LOADED_LOG_COMMITS cap on further paging
  store.state.logCommits = Array.from({ length: MAX_LOADED_LOG_COMMITS - 10 }, (_, i) => makeCommit(i + 1));
  store.state.logQueryId = "q-cap";
  store.state.logHasMore = true;
  store.state.logCapped = false;
  handlers.read_log_next_page = (args: Record<string, unknown>) => ({
    taskId: "t3",
    queryId: String(args.queryId),
    viewGen: args.viewGen,
    commits: Array.from({ length: 20 }, (_, i) => makeCommit(i + 5000)),
    hasMore: true,
    totalEmitted: MAX_LOADED_LOG_COMMITS + 10,
    done: true,
  });

  await store.loadMoreLog();
  assert.equal(store.state.logCommits.length, MAX_LOADED_LOG_COMMITS);
  assert.equal(store.state.logCapped, true);
  assert.equal(store.state.logHasMore, false);
});

test("toggleLiveWatchWithPrompt opens watchLimit modal with candidates and openCombinedDiffTab tracks truncation", async () => {
  const watchA = makeRepoOverview("wt-a").record;
  const watchB = makeRepoOverview("wt-b").record;
  const { handlers } = makeDefaultHandlers({
    set_live_watch: () => ({ kind: "limitReached", limit: 2, currentWatched: [watchA, watchB] }),
    read_combined_diffs: () => Array.from({ length: 100 }, (_, i) => ({
      path: `file-${i}.txt`,
      target: { kind: "worktreeVsHead", path: `file-${i}.txt` },
      readOnly: false,
      isBinary: false,
      isTruncated: false,
      truncateReason: null,
      fileSizeBytes: 10,
      lineCount: 1,
      isNewFile: false,
      isDeletedFile: false,
      fileHeader: "",
      hunks: [],
    })),
  });
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null, { shouldMockEvents: true });

  await store.focusRepository("wt1");
  await store.toggleLiveWatchWithPrompt("wt-c", true);
  assert.equal(store.state.modal.kind, "watchLimit");
  assert.equal(store.state.modal.watchTargetId, "wt-c");
  assert.equal(store.state.modal.watchCandidates?.length, 2);

  const targets = Array.from({ length: 105 }, (_, i) => ({ kind: "worktreeVsHead" as const, path: `file-${i}.txt` }));
  await store.openCombinedDiffTab("工作区组合差异", targets);
  const tab = store.activeCenterTab.value;
  assert.ok(tab && tab.tabKind === "combinedDiff");
  assert.equal(tab.diffs.length, 100);
  assert.equal(tab.truncatedTargetCount, 5);
});

test("a late commit result does not clear a different worktree's saved draft", async () => {
  let finish!: (value: unknown) => void;
  const pending = new Promise((resolve) => { finish = resolve; });
  const { handlers, savedDrafts } = makeDefaultHandlers({ execute_plan: () => pending });
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null, { shouldMockEvents: true });
  await store.focusRepository("wt1");
  store.state.commitMessage = "commit in A";
  store.state.modal = { kind: "operationPreview" };

  const executing = store.confirmAndExecutePlan("plan-A");
  store.state.modal = { kind: "none" };
  await store.focusRepository("wt2");
  store.state.commitMessage = "draft in B";
  store.state.checkedFiles = { "keep.txt": true };
  store.markDraftDirty();
  await store.persistDraftNow();
  finish({ stage: "commit_done_push_failed", commitOutcome: { shortHead: "abc1234" }, batchItems: [] });
  await executing;

  assert.equal(store.state.activeWorktreeId, "wt2");
  assert.equal(store.state.commitMessage, "draft in B");
  assert.equal(savedDrafts.get("wt2:main")?.message, "draft in B");
  assert.deepEqual(store.state.checkedFiles, { "keep.txt": true });
  assert.equal(store.state.modal.kind, "none");
});

test("a late commit result does not clear drafts after a branch change", async () => {
  let finish!: (value: unknown) => void;
  const pending = new Promise((resolve) => { finish = resolve; });
  const { handlers, savedDrafts } = makeDefaultHandlers({ execute_plan: () => pending });
  const readStatus = handlers.read_status;
  let branch = "main";
  handlers.read_status = (args) => ({ ...(readStatus(args) as object), branchHead: branch });
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null, { shouldMockEvents: true });
  await store.focusRepository("wt1");
  store.state.commitMessage = "commit in main";
  store.state.modal = { kind: "operationPreview" };
  const executing = store.confirmAndExecutePlan("plan-main");
  branch = "feature";
  await store.refreshActiveRepo();
  store.state.commitMessage = "draft in feature";
  await store.persistDraftNow();
  finish({ stage: "commit_done", commitOutcome: { shortHead: "abc1234" }, batchItems: [] });
  await executing;

  assert.equal(store.state.commitMessage, "draft in feature");
  assert.equal(savedDrafts.get("wt1:feature")?.message, "draft in feature");
});

test("completing an older plan keeps the newer plan's running status", async () => {
  const resolve = new Map<string, (value: unknown) => void>();
  const { handlers } = makeDefaultHandlers({
    execute_plan: (args) => new Promise((done) => resolve.set(String(args.planId), done)),
  });
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null, { shouldMockEvents: true });
  await store.focusRepository("wt-a");
  store.state.modal = { kind: "operationPreview" };
  const a = store.confirmAndExecutePlan("plan-a");
  store.state.modal = { kind: "none" };
  await store.focusRepository("wt-b");
  store.state.modal = { kind: "operationPreview" };
  const b = store.confirmAndExecutePlan("plan-b");

  let labelWhileBRunning;
  try {
    resolve.get("plan-a")!({ stage: "commit_done", commitOutcome: { shortHead: "a123456" }, batchItems: [] });
    await a;
    labelWhileBRunning = store.state.activeTaskLabel;
  } finally {
    resolve.get("plan-b")!({ stage: "commit_done", commitOutcome: { shortHead: "b123456" }, batchItems: [] });
    await b;
  }
  assert.ok(labelWhileBRunning);
  assert.equal(store.state.activeTaskLabel, null);
});

test("a late failure does not replace another worktree's error", async () => {
  let fail!: (error: Error) => void;
  const { handlers } = makeDefaultHandlers({
    execute_plan: () => new Promise((_resolve, reject) => { fail = reject; }),
  });
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null, { shouldMockEvents: true });
  await store.focusRepository("wt-a");
  store.state.modal = { kind: "operationPreview" };
  const a = store.confirmAndExecutePlan("plan-a");
  store.state.modal = { kind: "none" };
  await store.focusRepository("wt-b");
  store.state.bannerError = "B's existing error";
  fail(new Error("A's delayed failure"));
  await a;
  assert.equal(store.state.activeWorktreeId, "wt-b");
  assert.equal(store.state.bannerError, "B's existing error");
});


test("a second diff read owns the tab even if the first response arrives last", async () => {
  const pending: Array<(chunk: unknown) => void> = [];
  const { handlers } = makeDefaultHandlers({ read_diff: () => new Promise(resolve => pending.push(resolve)) });
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null);
  await store.focusRepository("wt1");
  const target = { kind: "worktreeVsHead" as const, path: "shared.txt" };
  const first = store.openDiffTab("shared", target, "changes");
  const second = store.openDiffTab("shared", target, "changes");
  pending[1]({ viewGen: store.state.viewGen, result: { path: target.path, lineCount: 8 } });
  await second;
  pending[0]({ viewGen: store.state.viewGen, result: { path: target.path, lineCount: 1 } });
  await first;
  assert.equal(store.activeDiffTab.value?.diff?.lineCount, 8);
  assert.equal(store.activeDiffTab.value?.loading, false);
});

const challenge = { host: "example.invalid", protocol: "https", method: "https" };
async function completeAuth() {
  await new Promise(resolve => setTimeout(resolve, 0));
  assert.ok(authPrompt.open);
  authPrompt.username = "synthetic";
  await submitGitAuth("offline-placeholder");
}

test("changing the push source and lease during login requires another explicit confirmation", async () => {
  const executed: string[] = [];
  let revision = 1;
  const { handlers } = makeDefaultHandlers({
    plan_operation: () => ({
      planId: "p" + revision, worktreeId: "wt1", kind: "push", trusted: true, warnings: [],
      pushPreview: { headOid: "source" + revision, expectedRemoteOid: "lease" + revision },
    }),
    execute_plan: ({ planId }) => {
      executed.push(String(planId));
      if (planId === "p1") throw { code: "AUTH_REQUIRED", auth: challenge };
      return { pushOutcome: { summary: "sent" } };
    },
  });
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null);
  await store.focusRepository("wt1");
  await store.openPushPreview(null, true);
  const pending = store.confirmAndExecutePlan("p1");
  revision = 2;
  await completeAuth();
  await pending;
  assert.deepEqual(executed, ["p1"]);
  assert.equal(store.state.modal.kind, "operationPreview");
  assert.equal(store.state.modal.plan?.pushPreview?.expectedRemoteOid, "lease2");
  await store.confirmAndExecutePlan("p2");
  assert.deepEqual(executed, ["p1", "p2"]);
});

test("batch login does not replay unknown outcomes and a retry keeps the other receipts", async () => {
  const selections: string[][] = [];
  let executes = 0;
  const { handlers } = makeDefaultHandlers({
    plan_operation: ({ request }) => {
      const ids = (request as {worktreeIds: string[]}).worktreeIds;
      selections.push([...ids]);
      return { planId: String(selections.length), kind: "batchPush", batchPreflight: ids.map(worktreeId => ({worktreeId,status:"ready"})) };
    },
    execute_plan: () => ({ batchItems: ++executes === 1 ? [
      {worktreeId:"a",status:"succeeded",canRetry:false},
      {worktreeId:"b",status:"failed",auth:challenge,canRetry:true},
      {worktreeId:"c",status:"unknown",canRetry:true},
    ] : [{worktreeId:"b",status:"succeeded",canRetry:false}] }),
  });
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null);
  await store.focusRepository("wt1");
  await store.openBatchWritePreview("push", ["a","b","c"], {});
  const pending = store.confirmAndExecutePlan("1");
  await completeAuth();
  await pending;
  assert.equal(executes,1);
  await store.retryFailedBatch();
  assert.deepEqual(selections,[["a","b","c"],["b"]]);
  assert.equal(executes,1);
  await store.confirmAndExecutePlan("2");
  assert.deepEqual(Object.fromEntries(store.state.modal.batchOutcomes!.map(r => [r.worktreeId,r.status])),
    { a:"succeeded", b:"succeeded", c:"unknown" });
});

test("AUTH_REQUIRED opens the Git login prompt, stores credentials, and retries the command", async () => {
  let fetchCalls = 0;
  const stored: Array<Record<string, unknown>> = [];
  mockIPC((cmd, args = {}) => {
    if (cmd === "fetch_single_repo") {
      fetchCalls += 1;
      if (fetchCalls === 1) {
        throw {
          code: "AUTH_REQUIRED",
          message: "需要登录远程仓库 github.com",
          auth: { host: "github.com", protocol: "https", method: "https" },
        };
      }
      return { remote: "origin", summary: "已从 origin 获取最新引用" };
    }
    if (cmd === "set_git_credentials") {
      stored.push(args as Record<string, unknown>);
      return null;
    }
    return null;
  }, { shouldMockEvents: true });

  const pending = api.fetchSingleRepo("wt1");
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(authPrompt.open, true);
  assert.equal(authPrompt.host, "github.com");
  assert.equal(authPrompt.method, "https");

  authPrompt.username = "alice";
  authPrompt.remember = true;
  await submitGitAuth("secret-token");

  const result = await pending;
  assert.equal(fetchCalls, 2);
  assert.equal(authPrompt.open, false);
  assert.equal(stored.length, 1);
  assert.deepEqual(stored[0], {
    host: "github.com",
    protocol: "https",
    username: "alice",
    password: "secret-token",
    remember: true,
    worktreeId: "wt1",
  });
  assert.equal(result.summary, "已从 origin 获取最新引用");
});

test("AUTH_REQUIRED prompt rejects with the original error when cancelled", async () => {
  mockIPC((cmd) => {
    if (cmd === "fetch_single_repo") {
      throw {
        code: "AUTH_REQUIRED",
        message: "需要登录远程仓库 gitlab.com",
        auth: { host: "gitlab.com", protocol: "https", method: "https" },
      };
    }
    return null;
  }, { shouldMockEvents: true });

  const pending = api.fetchSingleRepo("wt1");
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(authPrompt.open, true);
  assert.equal(authPrompt.host, "gitlab.com");
  cancelGitAuth();
  await assert.rejects(pending, (err: { code?: string }) => err.code === "AUTH_REQUIRED");
  assert.equal(authPrompt.open, false);
});

test("noVerify flags flow into commit and push plans and reset after commit", async () => {
  const planRequests: Array<Record<string, unknown>> = [];
  const { handlers } = makeDefaultHandlers({
    read_repo_user_identity: () => ({
      localName: "Local Dev",
      localEmail: "local@example.invalid",
      globalName: "Global Dev",
      globalEmail: "global@example.invalid",
      effectiveName: "Local Dev",
      effectiveEmail: "local@example.invalid",
      nameSource: "local",
      emailSource: "local",
    }),
    read_status: () => ({
      branchOid: "1".repeat(40),
      branchHead: "main",
      detached: false,
      unborn: false,
      upstream: "origin/main",
      ahead: 1,
      behind: 0,
      ongoingOp: "none",
      stateFingerprint: "fp-nv",
      entries: [
        {
          path: "a.txt",
          origPath: null,
          indexStatus: "unmodified",
          worktreeStatus: "modified",
          isStaged: false,
          isUnstaged: true,
          isMixed: false,
          isUntracked: false,
          isConflict: false,
        },
      ],
    }),
    plan_operation: ({ request }) => {
      const req = request as Record<string, unknown>;
      planRequests.push(req);
      return {
        planId: "plan-nv",
        kind: req.kind,
        worktreeId: "wt1",
        trusted: true,
        warnings: [],
        batchPreflight: [],
        commitPreview: req.kind === "commit" ? { mode: "checkbox", repoId: "r", worktreeId: "wt1", message: "msg", amend: false, noVerify: Boolean(req.noVerify), selections: [], previewFiles: [] } : null,
        andPush: false,
        pushPreview: req.kind === "push" ? { headOid: "1".repeat(40), endpointId: "ep", remote: "origin", localBranch: "main", remoteBranch: "main", outgoingCommits: [], outgoingCount: 0, hasUpstream: true, expectedRemoteOid: null, canForceWithLease: false, targetCommitOid: null } : null,
      };
    },
    execute_plan: () => ({
      taskId: "t-nv",
      planId: "plan-nv",
      stage: "commit_done",
      commitOutcome: {
        newHead: "2".repeat(40),
        shortHead: "2222222",
        newTree: "3".repeat(40),
        committedPaths: ["a.txt"],
        mode: "checkbox",
        recoveryId: "rec-nv",
        syncedIndex: true,
        warning: null,
      },
      pushOutcome: null,
      updateOutcome: null,
      batchItems: [],
      pushPendingAfterCommit: null,
      error: null,
      finished: true,
    }),
  });
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null, { shouldMockEvents: true });

  await store.focusRepository("wt1");
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(store.state.repoUserIdentity?.effectiveName, "Local Dev");
  assert.equal(store.state.commitNoVerify, false);

  store.state.checkedFiles = { "a.txt": true };
  store.state.commitMessage = "bypass hook";
  store.state.commitNoVerify = true;
  await store.openCommitPreview(false);
  assert.equal(planRequests[0]?.kind, "commit");
  assert.equal(planRequests[0]?.noVerify, true);

  await store.confirmAndExecutePlan("plan-nv");
  assert.equal(store.state.commitNoVerify, false);

  await store.openPushPreview(null, false, true);
  assert.equal(planRequests[1]?.kind, "push");
  assert.equal(planRequests[1]?.noVerify, true);
});

test("loadLogAuthors populates cache and handleGitOpResult opens left pane on empty-pick pause", async () => {
  const { handlers } = makeDefaultHandlers({
    list_log_authors: ({ worktreeId }) => [
      { name: "Alice", email: "alice@example.com", commitCount: 5 },
      { name: worktreeId === "wt1" ? "Bob" : "Cara", email: "dev@example.com", commitCount: 2 },
    ],
  });
  mockIPC((cmd, args = {}) => handlers[cmd]?.(args as Record<string, unknown>) ?? null, { shouldMockEvents: true });

  await store.focusRepository("wt1");
  const first = await store.loadLogAuthors("wt1");
  assert.equal(first.length, 2);
  assert.equal(store.state.logAuthors[0]?.name, "Alice");
  assert.equal(store.state.logAuthorsWorktreeId, "wt1");

  await store.focusRepository("wt2");
  assert.equal(store.state.logAuthors.length, 0);
  assert.equal(store.state.logAuthorsWorktreeId, null);

  store.state.leftPaneOpen = false;
  await store.handleGitOpResult({
    status: "conflict",
    ongoingOp: "cherryPick",
    conflictedFiles: [],
    summary: "该提交的改动已存在（空 Cherry-Pick），请点击「跳过」或「中止」完成操作",
  });
  assert.equal(store.state.leftPaneOpen, true);
  assert.equal(store.state.leftSubTab, "changes");
  assert.equal(store.state.bannerNotice, "该提交的改动已存在（空 Cherry-Pick），请点击「跳过」或「中止」完成操作");
  assert.equal(store.state.bannerError, null);
});
