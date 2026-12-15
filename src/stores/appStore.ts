import { computed, markRaw, reactive } from "vue";
import { api, hasTauriRuntime, pickFolder } from "../api/tauri";
import {
  appendCappedCommits, computeStatusSignature, MAX_LOADED_LOG_COMMITS,
  resolveDraftOnStatusRefresh, resolveInitialRepoId, shouldFlushDraftBeforeBranchChange,
} from "../utils/workspaceState";
import type {
  AppSettings, BatchCommitTarget, BatchItemOutcome, BlameLine, BlobPreview, BranchInfo,
  ChangelistRecord, CommitDetail, CommitMessageHistoryEntry, CommitMode, CommitRow,
  ConflictSides, DiagnosticsSnapshot, DiffResult, DiffTarget, FileChangeEntry, GitOpResult,
  InteractiveRebasePlan, LogFilter, OperationLogRecord, OperationPlanSummary, PathSelection,
  PushPreview, RebaseAction, RecoveryDiagnosis, RecoveryRecord, RemoteInfo, RepoCapabilities,
  RepoIdentity, RepoOverviewItem, RepoStatus, ResetPreview, RevisionComparison, ShelfEntry,
  ShelfSummary, SnapshotDetail, StashEntry, TagInfo, TreeEntry, ViewStateRecord, WorktreeInfo,
} from "../api/types";

interface BaseTab { id: string; title: string; }
interface AsyncTab extends BaseTab { loading: boolean; error: string | null; }
export interface OpenDiffTab extends AsyncTab { tabKind: "diff"; target: DiffTarget; diff: DiffResult | null; source: "changes" | "commitDetail"; }
export interface OpenConflictTab extends AsyncTab { tabKind: "conflict"; path: string; sides: ConflictSides | null; }
export interface OpenHistoryTab extends AsyncTab { tabKind: "history"; path: string; commits: CommitRow[]; }
export interface OpenBlameTab extends AsyncTab { tabKind: "blame"; path: string; rev: string | null; lines: BlameLine[]; }
export interface OpenCombinedDiffTab extends AsyncTab { tabKind: "combinedDiff"; targets: DiffTarget[]; diffs: DiffResult[]; }
export interface OpenTreeTab extends AsyncTab { tabKind: "tree"; rev: string; label: string; currentDir: string; entries: TreeEntry[]; selectedBlob: BlobPreview | null; blobLoading: boolean; }
export interface OpenBlockHistoryTab extends AsyncTab { tabKind: "blockHistory"; path: string; startLine: number; endLine: number; rev: string | null; commits: CommitRow[]; }
export interface OpenBlankDiffTab extends BaseTab { tabKind: "blankDiff"; }
export interface OpenLogTab extends BaseTab { tabKind: "log"; filter: LogFilter; commits: CommitRow[]; queryId: string | null; hasMore: boolean; capped?: boolean; totalEmitted: number; loading: boolean; scrollTop: number; }
export type CenterTab = OpenDiffTab | OpenConflictTab | OpenHistoryTab | OpenBlameTab | OpenCombinedDiffTab | OpenTreeTab | OpenBlockHistoryTab | OpenBlankDiffTab | OpenLogTab;

export interface ModalState {
  kind:
    | "none" | "operationPreview" | "pushPending" | "batchFetch" | "batchWrite" | "watchLimit"
    | "recovery" | "settings" | "initRepo" | "cloneRepo" | "newBranch" | "renameBranch"
    | "deleteBranch" | "checkoutRemote" | "remotes" | "stashSave" | "shelve" | "shelfPreview"
    | "createTag" | "confirmRevert" | "resetPreview" | "interactiveRebase" | "rewordCommit"
    | "worktrees" | "confirmClearStash" | "applyPatch" | "importPatchShelf" | "changelistModal"
    | "renameShelf";
  plan?: OperationPlanSummary | null;
  pushPending?: { preview: PushPreview | null; newCommitOid: string; setUpstream: boolean; pushError?: string | null } | null;
  batchOutcomes?: BatchItemOutcome[];
  batchRunning?: boolean;
  batchWriteMode?: "checkout" | "commit" | "push";
  batchTargetIds?: string[];
  watchTargetId?: string;
  watchCandidates?: RepoOverviewItem["record"][];
  recoveries?: [RecoveryRecord, RecoveryDiagnosis][];
  branchStartPoint?: string | null;
  targetBranchName?: string | null;
  remoteList?: RemoteInfo[];
  targetPaths?: string[];
  shelfEntry?: ShelfEntry | null;
  tagTargetOid?: string | null;
  resetPreview?: ResetPreview | null;
  interactiveRebasePlan?: InteractiveRebasePlan | null;
  rebasePresetOverrides?: Record<string, RebaseAction> | null;
  rewordTarget?: { oid: string; subject: string } | null;
  worktreesTab?: "worktrees" | "special";
  changelistAction?: "create" | "rename";
  changelistId?: string;
  changelistName?: string;
  targetShelfId?: string;
  targetShelfName?: string;
  errorText?: string | null;
  errorCode?: string | null;
}

const DEFAULT_FILTER = (): LogFilter => ({
  text: null, branch: null, author: null, path: null, since: null, until: null, matchCase: false, useRegex: false,
});

export const state = reactive({
  tauriAvailable: hasTauriRuntime(), loadingWorkspace: false, repositories: [] as RepoOverviewItem[],
  activeWorktreeId: null as string | null, activeIdentity: null as RepoIdentity | null,
  viewMode: "single" as "single" | "overview", viewGen: 0, status: null as RepoStatus | null,
  expandedUntrackedDirs: {} as Record<string, FileChangeEntry[]>, branches: [] as BranchInfo[],
  logCommits: [] as CommitRow[], logQueryId: null as string | null, logHasMore: false, logCapped: false, logTotalEmitted: 0,
  logLoading: false, logScrollTop: 0, logScrollRestoreTick: 0, logFilter: DEFAULT_FILTER(),
  selectedCommitOid: null as string | null, selectedParentIndex: 0, commitDetail: null as CommitDetail | null,
  commitDetailLoading: false, centerTabs: [] as CenterTab[], activeCenterTabId: "log",
  selectedChangePath: null as string | null, selectedChangeSection: "changes" as "changes" | "staged" | "unstaged" | "untracked",
  groupChangesByTree: true, checkedFiles: {} as Record<string, boolean>, checkedHunks: {} as Record<string, string[]>,
  checkedLines: {} as Record<string, Record<string, number[]>>, stashes: [] as StashEntry[], shelves: [] as ShelfSummary[],
  changelists: [] as ChangelistRecord[], tags: [] as TagInfo[], cherryPickedOids: {} as Record<string, boolean>,
  repoCapabilities: null as RepoCapabilities | null, worktrees: [] as WorktreeInfo[],
  leftSubTab: "changes" as "changes" | "stash" | "shelf", commitMessage: "", amendMode: false,
  savedNonAmendDraft: null as string | null, commitModeOverrides: {} as Record<string, CommitMode>,
  batchSelectedIds: {} as Record<string, boolean>, expandedOverviewIds: {} as Record<string, boolean>,
  activeTaskId: null as string | null, activeTaskLabel: null as string | null, lastRefreshLabel: "尚未刷新",
  bannerError: null as string | null, bannerNotice: null as string | null, staleActiveSummary: false,
  settings: {
    theme: "dark", defaultCommitMode: "checkbox", singleClickPreview: false, logPageSize: 200,
    showTagNames: true, compactRefs: false, alignRefLabels: false, preferCommitDate: false,
    detailLayout: "right", highlightCherryPicked: false, syntaxHighlighting: true,
    showWhitespace: false, externalDiffTool: "", keybindings: {},
  } as AppSettings,
  paneLeftPct: 20, paneRightPct: 23, includeIgnored: false, commitMessageHistory: [] as CommitMessageHistoryEntry[],
  operationLogs: [] as OperationLogRecord[], consoleOpen: false, comparison: null as RevisionComparison | null,
  selectedCommitOids: [] as string[], newCommitsAvailable: false, expandedOverviewDetails: {} as Record<string, SnapshotDetail>,
  diagnostics: null as DiagnosticsSnapshot | null, modal: { kind: "none" } as ModalState,
  triggerFocusMessageTick: 0, triggerFocusSearchTick: 0, triggerGoToRefTick: 0, triggerDiffSearchTick: 0,
});

export const activeRepoItem = computed(() => state.repositories.find((r) => r.record.worktreeId === state.activeWorktreeId) ?? null);
export const effectiveCommitMode = computed<CommitMode>(() => (state.activeWorktreeId && state.commitModeOverrides[state.activeWorktreeId]) || state.settings.defaultCommitMode);
export const activeCenterTab = computed<CenterTab | null>(() => state.activeCenterTabId === "log" ? null : (state.centerTabs.find((t) => t.id === state.activeCenterTabId) ?? null));
export const activeDiffTab = computed<OpenDiffTab | null>(() => { const t = activeCenterTab.value; return t && t.tabKind === "diff" ? t : null; });

let focusSeq = 0, logSeq = 0, detailSeq = 0, compareSeq = 0, modalSeq = 0, extraLogTabSeq = 1;
const tabSeqs = new Map<string, number>();
let unlistenStale: (() => void) | null = null;
let draftTimer: ReturnType<typeof setTimeout> | null = null;
let activeDraftBranch: string | null = null;
let draftDirty = false;
const staleTimers = new Map<string, ReturnType<typeof setTimeout>>();

const baseNameOf = (p: string) => p.split("/").pop() ?? p;
const isStaleError = (err: unknown) => Boolean(err && typeof err === "object" && (err as { code?: string }).code === "STALE_VIEW_GEN");

export const applyTheme = (theme: "dark" | "light") => document.documentElement.setAttribute("data-theme", theme);
export function extractMessage(err: unknown): string {
  if (typeof err === "string") return err;
  if (err && typeof err === "object" && "message" in err && typeof (err as { message?: unknown }).message === "string") return (err as { message: string }).message;
  return String(err);
}
export const setError = (err: unknown) => { state.bannerError = extractMessage(err); };
export function clampMenuPos(x: number, y: number, w = 210, h = 340) {
  return typeof window === "undefined" ? { x, y } : { x: Math.max(8, Math.min(x, window.innerWidth - w)), y: Math.max(8, Math.min(y, window.innerHeight - h)) };
}
export async function handleGitOpResult(res: GitOpResult) {
  await refreshActiveRepo();
  if (res.status === "conflict") {
    state.bannerError = res.summary;
    if (res.conflictedFiles.length > 0) await openConflictTab(res.conflictedFiles[0]);
  } else state.bannerNotice = res.summary;
}

async function runNoticeAction(fn: (wtId: string) => Promise<string | null>, refresh = true) {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  try {
    const notice = await fn(wtId);
    if (notice) state.bannerNotice = notice;
    if (refresh) await refreshActiveRepo();
  } catch (err) { setError(err); }
}

export async function initializeWorkspace() {
  if (!state.tauriAvailable) { applyTheme(state.settings.theme); return; }
  state.loadingWorkspace = true;
  try {
    const res = await api.openWorkspace();
    Object.assign(state, { repositories: res.repositories, settings: res.settings, diagnostics: res.diagnostics });
    applyTheme(state.settings.theme);
    unlistenStale?.();
    unlistenStale = await api.onRepoSummaryStale(({ worktreeId }) => {
      if (worktreeId === state.activeWorktreeId) state.staleActiveSummary = true;
      const prev = staleTimers.get(worktreeId);
      if (prev) clearTimeout(prev);
      staleTimers.set(worktreeId, setTimeout(() => { staleTimers.delete(worktreeId); void refreshRepoSummaryFromEvent(worktreeId); }, 180));
    });
    const initId = resolveInitialRepoId(state.repositories);
    if (initId) await focusRepository(initId);
  } catch (err) { setError(err); }
  finally { state.loadingWorkspace = false; }
}

async function refreshRepoSummaryFromEvent(worktreeId: string) {
  try {
    const item = state.repositories.find((r) => r.record.worktreeId === worktreeId);
    if (!item) return;
    if (worktreeId === state.activeWorktreeId) await refreshActiveRepo();
    else if (item.record.watchLive) { await api.refreshSnapshot(worktreeId, false); state.repositories = await api.listRepositories(); }
  } catch { /* surfaced in overview */ }
}

export async function focusRepository(worktreeId: string) {
  const seq = ++focusSeq;
  state.bannerError = null;
  state.staleActiveSummary = false;
  try {
    await persistCurrentViewState();
    const res = await api.focusRepo(worktreeId);
    if (seq !== focusSeq) return;
    const vs = res.viewState;
    const restoredFiles: Record<string, boolean> = {};
    const restoredHunks: Record<string, string[]> = {};
    for (const [p, hunks] of Object.entries(vs.checkedPaths ?? {})) {
      if (hunks.length === 0) restoredFiles[p] = true; else restoredHunks[p] = hunks;
    }
    if (vs.commitModeOverride) state.commitModeOverrides[worktreeId] = vs.commitModeOverride;
    const savedScrollTop = vs.logScrollTop ?? 0;
    activeDraftBranch = res.draft?.branchName ?? res.record.snapshot?.branchHead ?? null;
    draftDirty = false;
    Object.assign(state, {
      activeWorktreeId: worktreeId, activeIdentity: res.identity, viewGen: res.viewGen, viewMode: "single",
      centerTabs: [], activeCenterTabId: "log", logCommits: [], logQueryId: null, logHasMore: false, logCapped: false,
      commitDetail: null, status: null, expandedUntrackedDirs: {}, comparison: null, selectedCommitOids: [],
      newCommitsAvailable: false, commitMessageHistory: [], cherryPickedOids: {}, repoCapabilities: null, worktrees: [],
      logFilter: { text: vs.filterText ?? null, branch: vs.filterBranch ?? null, author: vs.filterAuthor ?? null, path: vs.filterPath ?? null, since: null, until: null, matchCase: vs.filterMatchCase ?? false, useRegex: vs.filterUseRegex ?? false },
      selectedCommitOid: vs.selectedCommitOid ?? null, logScrollTop: savedScrollTop,
      paneLeftPct: vs.paneLeftPct ?? 20, paneRightPct: vs.paneRightPct ?? 23,
      checkedFiles: restoredFiles, checkedHunks: restoredHunks, checkedLines: vs.checkedLines ? structuredClone(vs.checkedLines) : {},
      commitMessage: res.draft?.message ?? "", amendMode: res.draft?.amend ?? false, savedNonAmendDraft: null,
    });
    if (res.pendingRecoveries.length > 0) {
      const checked = await api.checkRecovery(worktreeId);
      if (seq !== focusSeq) return;
      state.modal = { kind: "recovery", recoveries: checked };
    }
    const gen = state.viewGen;
    await Promise.all([refreshActiveStatusAndBranches(gen), reloadLog(gen), loadOperationLogs()]);
    if (seq !== focusSeq) return;
    while (
      seq === focusSeq &&
      state.viewGen === gen &&
      state.logHasMore &&
      !state.logCapped &&
      savedScrollTop > 0 &&
      state.logCommits.length * 26 < savedScrollTop + 600
    ) {
      const prevLen = state.logCommits.length;
      await loadMoreLog();
      if (state.logCommits.length <= prevLen) break;
    }
    if (savedScrollTop > 0 && seq === focusSeq && state.viewGen === gen) {
      state.logScrollTop = savedScrollTop;
      state.logScrollRestoreTick += 1;
    }
    const hasChecks = Object.keys(restoredFiles).length > 0 || Object.keys(restoredHunks).length > 0 || Object.keys(state.checkedLines).length > 0;
    if (vs.checkedFingerprint && hasChecks && state.status && computeStatusSignature(state.status) !== vs.checkedFingerprint) {
      state.bannerNotice = "工作区文件自上次查看后已变化，请复核勾选范围";
    }
    state.repositories = await api.listRepositories();
    state.diagnostics = await api.getDiagnostics();
  } catch (err) { if (seq === focusSeq) setError(err); }
}

export async function refreshActiveRepo() {
  if (!state.activeWorktreeId) return;
  const gen = state.viewGen;
  const prevHead = state.status?.branchOid ?? null;
  await refreshActiveStatusAndBranches(gen);
  if (state.viewGen !== gen) return;
  const newHead = state.status?.branchOid ?? null;
  if (state.logScrollTop > 80 && prevHead && newHead && prevHead !== newHead) state.newCommitsAvailable = true;
  else await reloadLog(gen);
  await loadOperationLogs();
  state.repositories = await api.listRepositories();
  state.diagnostics = await api.getDiagnostics();
}

async function refreshActiveStatusAndBranches(expectedGen: number) {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  const [status, branches, stashes, shelves, changelists, tags] = await Promise.all([
    api.readStatus(wtId, expectedGen, state.includeIgnored), api.listBranches(wtId), api.listStashes(wtId),
    api.listShelves(wtId), api.listChangelists(wtId), api.listTags(wtId),
  ]);
  if (state.viewGen !== expectedGen || state.activeWorktreeId !== wtId) return;
  const prevBranch = activeDraftBranch ?? state.status?.branchHead ?? null;
  if (shouldFlushDraftBeforeBranchChange(prevBranch, status.branchHead, draftDirty)) {
    if (draftTimer) { clearTimeout(draftTimer); draftTimer = null; }
    draftDirty = false;
    try { await api.saveDraft(wtId, prevBranch!, state.commitMessage, state.amendMode); } catch { /* best-effort */ }
    if (state.viewGen !== expectedGen || state.activeWorktreeId !== wtId) return;
  }
  activeDraftBranch = status.branchHead;
  Object.assign(state, {
    status: markRaw(status), expandedUntrackedDirs: {}, branches: markRaw(branches), stashes: markRaw(stashes),
    shelves: markRaw(shelves), changelists, tags: markRaw(tags), lastRefreshLabel: new Date().toLocaleTimeString(), staleActiveSummary: false,
  });
  const draft = await api.loadDraft(wtId, status.branchHead);
  if (state.viewGen === expectedGen && state.activeWorktreeId === wtId && activeDraftBranch === status.branchHead) {
    const resolved = resolveDraftOnStatusRefresh({
      prevBranch,
      nextBranch: status.branchHead,
      currentMessage: state.commitMessage,
      currentAmend: state.amendMode,
      draftDirty,
      loadedDraft: draft,
    });
    if (resolved.shouldUpdateEditor) {
      state.commitMessage = resolved.nextMessage;
      state.amendMode = resolved.nextAmend;
    }
    if (resolved.clearSavedNonAmend) state.savedNonAmendDraft = null;
    draftDirty = resolved.nextDraftDirty;
  }
  void api.inspectRepoCapabilities(wtId).then((caps) => { if (state.viewGen === expectedGen && state.activeWorktreeId === wtId) state.repoCapabilities = markRaw(caps); }).catch(() => {});
  if (state.settings.highlightCherryPicked) void refreshCherryPickedHighlights();
}

export async function expandUntrackedDirectory(dirPrefix: string) {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  const gen = state.viewGen;
  const files = await api.expandUntrackedDir(wtId, dirPrefix, gen);
  if (state.viewGen === gen && state.activeWorktreeId === wtId) state.expandedUntrackedDirs[dirPrefix] = markRaw(files);
}

export async function reloadLog(expectedGen = state.viewGen) {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  const seq = ++logSeq;
  state.logLoading = true;
  try {
    const chunk = await api.readLog(wtId, state.logFilter, expectedGen, state.settings.logPageSize);
    if (seq !== logSeq || chunk.viewGen !== state.viewGen || state.activeWorktreeId !== wtId) return;
    const page = appendCappedCommits([], chunk.commits, chunk.hasMore, MAX_LOADED_LOG_COMMITS);
    Object.assign(state, { logCommits: markRaw(page.commits), logQueryId: chunk.queryId, logHasMore: page.hasMore, logCapped: page.capped, logTotalEmitted: chunk.totalEmitted });
    if (chunk.commits.length > 0) await selectCommit((chunk.commits.find((c) => c.oid === state.selectedCommitOid) ?? chunk.commits[0]).oid, 0);
    else { state.selectedCommitOid = null; state.commitDetail = null; }
  } catch (err) { if (seq === logSeq && !isStaleError(err)) setError(err); }
  finally { if (seq === logSeq && state.viewGen === expectedGen) state.logLoading = false; }
}

export async function loadMoreLog() {
  const qid = state.logQueryId;
  if (!qid || !state.logHasMore || state.logLoading) return;
  if (state.logCapped || state.logCommits.length >= MAX_LOADED_LOG_COMMITS) {
    state.logCapped = true;
    state.logHasMore = false;
    return;
  }
  const gen = state.viewGen, seq = logSeq;
  state.logLoading = true;
  try {
    const msg = await api.readLogNextPage(qid, gen, state.settings.logPageSize);
    if (seq !== logSeq || msg.viewGen !== state.viewGen || msg.queryId !== state.logQueryId) return;
    const next = appendCappedCommits(state.logCommits, msg.commits, msg.hasMore, MAX_LOADED_LOG_COMMITS);
    Object.assign(state, { logCommits: markRaw(next.commits), logHasMore: next.hasMore, logCapped: next.capped, logTotalEmitted: msg.totalEmitted });
  } catch (err) { if (!isStaleError(err)) setError(err); }
  finally { if (seq === logSeq) state.logLoading = false; }
}

export async function selectCommit(oid: string, parentIndex = 0, multiToggle = false) {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  const gen = state.viewGen;
  if (multiToggle) {
    const set = new Set(state.selectedCommitOids);
    if (set.has(oid)) set.delete(oid);
    else { if (set.size >= 2) { const f = set.values().next().value; if (f) set.delete(f); } set.add(oid); }
    state.selectedCommitOids = Array.from(set);
    if (state.selectedCommitOids.length === 2) { await compareSelectedCommits(state.selectedCommitOids[0], state.selectedCommitOids[1]); return; }
    state.comparison = null;
  } else { state.selectedCommitOids = [oid]; state.comparison = null; }

  const seq = ++detailSeq;
  state.selectedCommitOid = oid; state.selectedParentIndex = parentIndex; state.commitDetailLoading = true;
  try {
    const detail = await api.readCommitDetail(wtId, oid, parentIndex, gen);
    if (seq === detailSeq && state.viewGen === gen && state.activeWorktreeId === wtId) state.commitDetail = markRaw(detail);
  } catch (err) { if (seq === detailSeq && !isStaleError(err)) setError(err); }
  finally { if (seq === detailSeq) state.commitDetailLoading = false; }
}

export async function compareSelectedCommits(baseRev: string, targetRev: string) {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  const gen = state.viewGen, seq = ++compareSeq;
  try {
    const cmp = await api.compareRevisions(wtId, baseRev, targetRev, gen);
    if (seq === compareSeq && state.viewGen === gen && state.activeWorktreeId === wtId) state.comparison = markRaw(cmp);
  } catch (err) { if (seq === compareSeq && !isStaleError(err)) setError(err); }
}

export async function loadCommitMessageHistory() {
  if (!state.activeWorktreeId) return;
  try { state.commitMessageHistory = await api.listCommitMessageHistory(state.activeWorktreeId); } catch { /* non-fatal */ }
}
export async function loadOperationLogs() {
  try { state.operationLogs = await api.listOperationLogs(state.activeWorktreeId ?? undefined, 100); } catch { /* non-fatal */ }
}

export async function stepDiffFile(delta: -1 | 1) {
  const cur = activeDiffTab.value;
  if (!cur) return;
  const step = <T extends { path: string }>(arr: T[]) => arr[(arr.findIndex((x) => x.path === cur.target.path) + delta + arr.length) % arr.length];
  if (cur.target.kind === "commitVsParent" && state.commitDetail?.files.length) {
    const f = step(state.commitDetail.files);
    const parentOid = state.commitDetail.parents[state.commitDetail.parentIndex] ?? state.commitDetail.parents[0] ?? null;
    await openDiffTab(`${baseNameOf(f.path)} (${state.commitDetail.shortOid})`, { kind: "commitVsParent", commitOid: state.commitDetail.oid, parentOid, path: f.path }, "commitDetail");
  } else if (cur.target.kind === "revisionRange" && state.comparison?.files.length) {
    const f = step(state.comparison.files);
    await openDiffTab(`${baseNameOf(f.path)} (对比)`, { kind: "revisionRange", baseOid: state.comparison.baseOid, targetOid: state.comparison.targetOid, path: f.path }, "commitDetail");
  } else if (state.status?.entries.length) {
    const e = step(state.status.entries);
    const kind = e.isUntracked ? "untracked" : (cur.target.kind === "indexVsHead" || cur.target.kind === "worktreeVsIndex" ? cur.target.kind : "worktreeVsHead");
    await openDiffTab(baseNameOf(e.path), { kind, path: e.path }, "changes");
  }
}

async function openAsyncTab<T extends Extract<CenterTab, AsyncTab>>(tabId: string, create: () => T, load: (wtId: string, gen: number, tab: T) => Promise<void>) {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  const gen = state.viewGen;
  let tab = state.centerTabs.find((t): t is T => t.id === tabId);
  if (!tab) { tab = reactive(create()) as T; state.centerTabs.push(tab); }
  else { tab.loading = true; tab.error = null; }
  state.activeCenterTabId = tabId;
  const seq = (tabSeqs.get(tabId) ?? 0) + 1;
  tabSeqs.set(tabId, seq);
  try {
    await load(wtId, gen, tab);
    if (tabSeqs.get(tabId) === seq && state.viewGen === gen && state.activeWorktreeId === wtId) tab.loading = false;
  } catch (err) {
    if (tabSeqs.get(tabId) === seq && !isStaleError(err)) { tab.error = extractMessage(err); tab.loading = false; }
  }
}

export const openDiffTab = (title: string, target: DiffTarget, source: "changes" | "commitDetail") =>
  openAsyncTab<OpenDiffTab>(`diff:${JSON.stringify(target)}`, () => ({ id: `diff:${JSON.stringify(target)}`, tabKind: "diff", title, target, loading: true, diff: null, error: null, source }),
    async (wtId, gen, tab) => { const c = await api.readDiff(wtId, target, gen); if (c.viewGen === state.viewGen && state.activeWorktreeId === wtId) tab.diff = markRaw(c.result); });

export const openConflictTab = (path: string) =>
  openAsyncTab<OpenConflictTab>(`conflict:${path}`, () => ({ id: `conflict:${path}`, tabKind: "conflict", title: `冲突: ${baseNameOf(path)}`, path, loading: true, sides: null, error: null }),
    async (wtId, gen, tab) => { const s = await api.readConflictSides(wtId, path); if (state.viewGen === gen && state.activeWorktreeId === wtId) tab.sides = markRaw(s); });

export const openFileHistoryTab = (path: string) =>
  openAsyncTab<OpenHistoryTab>(`history:${path}`, () => ({ id: `history:${path}`, tabKind: "history", title: `历史: ${baseNameOf(path)}`, path, loading: true, commits: [], error: null }),
    async (wtId, gen, tab) => { const c = await api.readFileHistory(wtId, path, gen, 200); if (state.viewGen === gen && state.activeWorktreeId === wtId) tab.commits = markRaw(c); });

export const openBlameTab = (path: string, rev: string | null = null) => {
  const id = `blame:${path}:${rev ?? "HEAD"}`;
  return openAsyncTab<OpenBlameTab>(id, () => ({ id, tabKind: "blame", title: `Blame: ${baseNameOf(path)}`, path, rev, loading: true, lines: [], error: null }),
    async (wtId, gen, tab) => { const l = await api.readFileBlame(wtId, path, gen, rev); if (state.viewGen === gen && state.activeWorktreeId === wtId) tab.lines = markRaw(l); });
};

export const openCombinedDiffTab = (title: string, targets: DiffTarget[]) => targets.length === 0 ? Promise.resolve() :
  openAsyncTab<OpenCombinedDiffTab>(`combined:${title}`, () => ({ id: `combined:${title}`, tabKind: "combinedDiff", title, targets, loading: true, diffs: [], error: null }),
    async (wtId, gen, tab) => { tab.targets = targets; const d = await api.readCombinedDiffs(wtId, targets, gen); if (state.viewGen === gen && state.activeWorktreeId === wtId) tab.diffs = markRaw(d); });

export const openBlockHistoryTab = (path: string, startLine: number, endLine: number, rev: string | null = null) => {
  const id = `block:${path}:${startLine}-${endLine}:${rev ?? "HEAD"}`;
  return openAsyncTab<OpenBlockHistoryTab>(id, () => ({ id, tabKind: "blockHistory", title: `行历史: ${baseNameOf(path)}:${startLine}-${endLine}`, path, startLine, endLine, rev, loading: true, commits: [], error: null }),
    async (wtId, gen, tab) => { const c = await api.readBlockHistory(wtId, path, startLine, endLine, rev, gen); if (state.viewGen === gen && state.activeWorktreeId === wtId) tab.commits = markRaw(c); });
};

export async function openBrowseTreeTab(rev: string, label: string) {
  if (!state.activeWorktreeId) return;
  const tabId = `tree:${rev}`;
  let tab = state.centerTabs.find((t): t is OpenTreeTab => t.id === tabId && t.tabKind === "tree");
  if (!tab) {
    tab = reactive({ id: tabId, tabKind: "tree", title: `文件树: ${label}`, rev, label, currentDir: "", loading: true, entries: [], selectedBlob: null, blobLoading: false, error: null }) as OpenTreeTab;
    state.centerTabs.push(tab);
  }
  state.activeCenterTabId = tabId;
  await loadTreeDirectory(tabId, tab.currentDir);
}

export async function loadTreeDirectory(tabId: string, dirPath: string) {
  const wtId = state.activeWorktreeId, tab = state.centerTabs.find((t): t is OpenTreeTab => t.id === tabId && t.tabKind === "tree");
  if (!wtId || !tab) return;
  const gen = state.viewGen, key = `${tabId}:dir`, seq = (tabSeqs.get(key) ?? 0) + 1;
  tabSeqs.set(key, seq); tab.currentDir = dirPath; tab.loading = true; tab.error = null;
  try {
    const entries = await api.listTreeAtRevision(wtId, tab.rev, dirPath || null, gen);
    if (tabSeqs.get(key) === seq && state.viewGen === gen && state.activeWorktreeId === wtId) { tab.entries = markRaw(entries); tab.loading = false; }
  } catch (err) { if (tabSeqs.get(key) === seq && !isStaleError(err)) { tab.error = extractMessage(err); tab.loading = false; } }
}

export async function selectTreeBlob(tabId: string, relPath: string) {
  const wtId = state.activeWorktreeId, tab = state.centerTabs.find((t): t is OpenTreeTab => t.id === tabId && t.tabKind === "tree");
  if (!wtId || !tab) return;
  const gen = state.viewGen, key = `${tabId}:blob`, seq = (tabSeqs.get(key) ?? 0) + 1;
  tabSeqs.set(key, seq); tab.blobLoading = true;
  try {
    const blob = await api.readBlobAtRevision(wtId, tab.rev, relPath, gen);
    if (tabSeqs.get(key) === seq && state.viewGen === gen && state.activeWorktreeId === wtId) { tab.selectedBlob = markRaw(blob); tab.blobLoading = false; }
  } catch (err) { if (tabSeqs.get(key) === seq && !isStaleError(err)) { tab.error = extractMessage(err); tab.blobLoading = false; } }
}

export function closeDiffTab(tabId: string) {
  const idx = state.centerTabs.findIndex((t) => t.id === tabId);
  if (idx === -1) return;
  state.centerTabs.splice(idx, 1);
  if (state.activeCenterTabId === tabId) state.activeCenterTabId = state.centerTabs.at(-1)?.id ?? "log";
}

export async function switchCommitMode(mode: CommitMode, scope: "workspace" | "global") {
  if (scope === "workspace" && state.activeWorktreeId) { state.commitModeOverrides[state.activeWorktreeId] = mode; await persistCurrentViewState(); }
  else { state.settings.defaultCommitMode = mode; await api.updateSettings(state.settings); }
  if (state.activeWorktreeId) await refreshActiveStatusAndBranches(state.viewGen);
}

export async function toggleAmend(enabled: boolean) {
  if (enabled && !state.amendMode) {
    state.savedNonAmendDraft = state.commitMessage; state.amendMode = true;
    if (!state.commitMessage.trim() && state.activeWorktreeId && state.status?.branchOid) {
      try {
        const d = await api.readCommitDetail(state.activeWorktreeId, state.status.branchOid, 0, state.viewGen);
        if (state.amendMode && !state.commitMessage.trim()) state.commitMessage = d.body ? `${d.subject}\n\n${d.body}` : d.subject;
      } catch { if (state.logCommits.length > 0) state.commitMessage = state.logCommits[0].subject; }
    }
  } else if (!enabled && state.amendMode) {
    state.amendMode = false;
    if (state.savedNonAmendDraft !== null) { state.commitMessage = state.savedNonAmendDraft; state.savedNonAmendDraft = null; }
  }
  draftDirty = true;
  await persistDraftNow();
}

export function schedulePersistDraft() {
  draftDirty = true;
  if (draftTimer) clearTimeout(draftTimer);
  draftTimer = setTimeout(() => { draftTimer = null; void persistDraftNow(); }, 250);
}
export async function persistDraftNow() {
  if (draftTimer) { clearTimeout(draftTimer); draftTimer = null; }
  const branch = activeDraftBranch ?? state.status?.branchHead;
  if (state.activeWorktreeId && branch) {
    await api.saveDraft(state.activeWorktreeId, branch, state.commitMessage, state.amendMode);
    draftDirty = false;
  }
}

export async function persistCurrentViewState() {
  if (!state.activeWorktreeId) return;
  const checkedPaths: Record<string, string[]> = {};
  for (const [p, on] of Object.entries(state.checkedFiles)) if (on) checkedPaths[p] = [];
  for (const [p, h] of Object.entries(state.checkedHunks)) if (h.length > 0) checkedPaths[p] = h;
  const vs: ViewStateRecord = {
    activeTab: state.activeCenterTabId, selectedCommitOid: state.selectedCommitOid, logScrollTop: state.logScrollTop,
    filterText: state.logFilter.text, filterBranch: state.logFilter.branch, filterAuthor: state.logFilter.author,
    filterPath: state.logFilter.path, filterMatchCase: state.logFilter.matchCase, filterUseRegex: Boolean(state.logFilter.useRegex),
    checkedPaths, checkedLines: state.checkedLines, checkedFingerprint: state.status ? computeStatusSignature(state.status) : null,
    commitModeOverride: state.commitModeOverrides[state.activeWorktreeId] ?? null, paneLeftPct: state.paneLeftPct, paneRightPct: state.paneRightPct,
  };
  try { await api.saveViewState(state.activeWorktreeId, vs); await persistDraftNow(); } catch { /* best-effort */ }
}

export function buildCheckboxSelections(): PathSelection[] {
  const out: PathSelection[] = [];
  const entries = [...(state.status?.entries ?? []), ...Object.values(state.expandedUntrackedDirs).flat()];
  const selectable = new Set(entries.filter((e) => !e.isStaged && !e.isConflict && !e.isIgnored).map((e) => e.path));
  for (const [p, on] of Object.entries(state.checkedFiles)) if (on && selectable.has(p)) out.push({ kind: "wholeFile", path: p });
  for (const [p, h] of Object.entries(state.checkedHunks)) {
    const ls = state.checkedLines[p];
    if (!state.checkedFiles[p] && h.length > 0 && (!ls || Object.keys(ls).length === 0) && selectable.has(p)) out.push({ kind: "hunks", path: p, hunkIds: h });
  }
  for (const [p, ls] of Object.entries(state.checkedLines)) {
    if (!state.checkedFiles[p] && selectable.has(p)) {
      const nonEmpty = Object.fromEntries(Object.entries(ls).filter(([, idxs]) => idxs.length > 0));
      if (Object.keys(nonEmpty).length > 0) out.push({ kind: "lines", path: p, lineSelections: nonEmpty });
    }
  }
  return out;
}

async function openGuardedModal(build: (wtId: string) => Promise<ModalState | null>) {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  const seq = ++modalSeq;
  try {
    const next = await build(wtId);
    if (next && seq === modalSeq && state.activeWorktreeId === wtId) state.modal = next;
  } catch (err) { if (seq === modalSeq) setError(err); }
}

export const openCommitPreview = (andPush: boolean) => {
  state.bannerError = null;
  return openGuardedModal(async (wtId) => {
    const mode = effectiveCommitMode.value;
    const plan = await api.planCommit({ worktreeId: wtId, mode, selections: mode === "checkbox" ? buildCheckboxSelections() : [], message: state.commitMessage, amend: state.amendMode, andPush });
    return { kind: "operationPreview", plan, errorText: null, errorCode: null };
  });
};
export const openUpdateFfPreview = () => openGuardedModal(async (wtId) => ({ kind: "operationPreview", plan: await api.planUpdateFf(wtId), errorText: null }));
export const openPushPreview = (targetCommitOid?: string | null, forceWithLease = false) => {
  const st = state.status;
  if (!st) return Promise.resolve();
  return openGuardedModal(async (wtId) => ({
    kind: "operationPreview", errorText: null,
    plan: await api.planPush({ worktreeId: wtId, remote: "", localBranch: st.branchHead, setUpstream: !st.upstream, forceWithLease, targetCommitOid: targetCommitOid ?? null }),
  }));
};
export const openPushUpToCommitPreview = (oid: string) => openPushPreview(oid, false);
export const openResetPreviewModal = (targetOid: string) => openGuardedModal(async (wtId) => ({ kind: "resetPreview", resetPreview: await api.previewReset(wtId, targetOid) }));
export const openInteractiveRebaseModal = (baseOid: string, presetOverrides?: Record<string, RebaseAction>) =>
  openGuardedModal(async (wtId) => ({ kind: "interactiveRebase", interactiveRebasePlan: await api.planInteractiveRebase(wtId, baseOid), rebasePresetOverrides: presetOverrides ?? null }));
export const openRewordModal = (oid: string, subject: string) => { state.modal = { kind: "rewordCommit", rewordTarget: { oid, subject } }; };
export const openWorktreesModal = (tab: "worktrees" | "special" = "worktrees") =>
  openGuardedModal(async (wtId) => {
    const [wts, caps] = await Promise.all([api.listWorktrees(wtId), api.inspectRepoCapabilities(wtId)]);
    state.worktrees = wts; state.repoCapabilities = markRaw(caps);
    return { kind: "worktrees", worktreesTab: tab };
  });

export const uncommitLatest = () => runNoticeAction(async (wtId) => {
  const out = await api.uncommitHead(wtId);
  if (!state.commitMessage.trim() && out.previousMessage.trim()) { state.commitMessage = out.previousMessage; draftDirty = true; await persistDraftNow(); }
  return `已撤销提交 ${out.previousShortOid}，改动保留在暂存区`;
});
export const createFixupForCommit = (targetOid: string) => runNoticeAction(async (wtId) => `已创建 fixup 提交 ${await api.createFixupCommit(wtId, targetOid)}`);
export const quickStashSilently = (paths: string[]) => runNoticeAction(async (wtId) => (await api.stashSave(wtId, "", true, paths)) || "已静默保存到 Git Stash");
export const quickShelveSilently = (paths: string[]) => paths.length === 0 ? Promise.resolve() : runNoticeAction(async (wtId) => `已静默搁置到 ${(await api.shelveChanges(wtId, "", paths)).name}`);
export const copyPatchToClipboard = (paths: string[]) => runNoticeAction(async (wtId) => { await navigator.clipboard.writeText(await api.createPatch(wtId, paths)); return "已将当前变更补丁复制到剪贴板"; }, false);
export const openRemoteReviewInBrowser = () => runNoticeAction(async (wtId) => {
  const info = await api.getRemoteReviewUrl(wtId);
  if (!info) return "未检测到配置远程 URL 或无法识别的仓库地址";
  await api.openExternalUrl(info.compareUrl);
  return `已在浏览器打开 ${info.provider} 比较页`;
}, false);

export async function refreshCherryPickedHighlights() {
  const wtId = state.activeWorktreeId, targetRef = state.logFilter.branch || state.status?.upstream;
  if (!wtId || !targetRef) { state.cherryPickedOids = {}; return; }
  const gen = state.viewGen;
  try {
    const oids = await api.findCherryPickedOids(wtId, targetRef, "HEAD");
    if (state.viewGen === gen && state.activeWorktreeId === wtId) state.cherryPickedOids = Object.fromEntries(oids.map((o) => [o, true]));
  } catch { state.cherryPickedOids = {}; }
}

export async function openBatchFetchPreview(worktreeIds: string[]) {
  if (worktreeIds.length === 0) return;
  try { state.modal = { kind: "batchFetch", plan: await api.planBatchFetch(worktreeIds), batchOutcomes: [], batchRunning: false, errorText: null }; }
  catch (err) { setError(err); }
}

export async function openBatchWritePreview(mode: "checkout" | "commit" | "push", worktreeIds: string[], params: { branchName?: string; createIfMissing?: boolean; items?: BatchCommitTarget[] }) {
  if (worktreeIds.length === 0 && mode !== "commit") return;
  try {
    const plan = mode === "checkout" ? await api.planBatchCheckout(worktreeIds, params.branchName ?? "", params.createIfMissing ?? true)
      : mode === "commit" ? await api.planBatchCommit(params.items ?? []) : await api.planBatchPush(worktreeIds);
    state.modal = { kind: "batchFetch", plan, batchOutcomes: [], batchRunning: false, batchWriteMode: mode, errorText: null };
  } catch (err) { setError(err); }
}

export async function confirmAndExecutePlan(planId: string) {
  state.activeTaskLabel = "正在执行操作...";
  try {
    if (state.modal.kind === "batchFetch") state.modal.batchRunning = true;
    const res = await api.executePlan(planId, (evt) => {
      state.activeTaskId = evt.taskId;
      if (state.modal.kind === "batchFetch" && evt.batchItems.length > 0) state.modal.batchOutcomes = evt.batchItems;
    });
    if (res.commitOutcome) {
      Object.assign(state, { commitMessage: "", amendMode: false, savedNonAmendDraft: null, checkedFiles: {}, checkedHunks: {}, checkedLines: {} });
      draftDirty = false;
      await persistCurrentViewState(); await refreshActiveRepo();
      if (res.stage === "commit_done_ready_push" && res.pushPendingAfterCommit) {
        state.modal = { kind: "pushPending", pushPending: { preview: res.pushPendingAfterCommit, newCommitOid: res.commitOutcome.shortHead, setUpstream: !res.pushPendingAfterCommit.hasUpstream, pushError: null } };
      } else if (res.stage === "commit_done_push_failed") {
        const msg = res.error ?? "推送准备失败，请检查远端配置后单独重试推送";
        state.bannerNotice = `本地提交 ${res.commitOutcome.shortHead} 已完成（不会重复提交）`;
        state.bannerError = msg;
        state.modal = { kind: "pushPending", pushPending: { preview: null, newCommitOid: res.commitOutcome.shortHead, setUpstream: true, pushError: msg } };
      } else { state.bannerNotice = `已提交 ${res.commitOutcome.shortHead}`; state.modal = { kind: "none" }; }
      return;
    }
    if (res.pushOutcome || res.updateOutcome) {
      state.bannerNotice = res.pushOutcome?.summary ?? res.updateOutcome?.summary ?? "";
      state.modal = { kind: "none" }; await refreshActiveRepo(); return;
    }
    if (state.modal.kind === "batchFetch") {
      state.modal.batchRunning = false; state.modal.batchOutcomes = res.batchItems;
      for (const it of res.batchItems) if (it.status === "succeeded") {
        await api.refreshSnapshot(it.worktreeId, false);
        if (it.worktreeId === state.activeWorktreeId) await refreshActiveRepo();
      }
      state.repositories = await api.listRepositories();
    }
  } catch (err) {
    if (state.modal.kind === "batchFetch") state.modal.batchRunning = false;
    if (state.modal.kind === "operationPreview") {
      state.modal.errorText = extractMessage(err);
      state.modal.errorCode = err && typeof err === "object" && "code" in err ? String((err as { code?: string }).code ?? "") : null;
    } else setError(err);
  } finally { state.activeTaskId = null; state.activeTaskLabel = null; }
}

export function openBlankDiffTab() {
  const id = "blankDiff:scratch";
  if (!state.centerTabs.some((t) => t.id === id)) state.centerTabs.push(reactive({ id, tabKind: "blankDiff", title: "文本 / 剪贴板对比" }) as OpenBlankDiffTab);
  state.activeCenterTabId = id;
}

const labelForLogTab = (f: LogFilter, seq: number) => f.branch?.trim() ? `日志: ${f.branch.trim()}` : f.text?.trim() ? `日志: ${f.text.trim().slice(0, 14)}` : f.path?.trim() ? `日志: ${f.path.trim().slice(0, 14)}` : `日志 #${seq}`;

export async function openAdditionalLogTab(seedFilter?: LogFilter) {
  if (!state.activeWorktreeId) return;
  if (state.centerTabs.filter((t) => t.tabKind === "log").length >= 3) { state.bannerNotice = "最多同时打开 4 个日志标签（含主日志页）"; return; }
  const seq = ++extraLogTabSeq, filter: LogFilter = { ...(seedFilter ?? state.logFilter) };
  const tab = reactive({ id: `logTab:${Date.now()}:${seq}`, tabKind: "log", title: labelForLogTab(filter, seq), filter, commits: [], queryId: null, hasMore: false, capped: false, totalEmitted: 0, loading: false, scrollTop: 0 }) as OpenLogTab;
  state.centerTabs.push(tab); state.activeCenterTabId = tab.id;
  await reloadLogTab(tab);
}

export async function reloadLogTab(tab: OpenLogTab, expectedGen = state.viewGen) {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  const seq = (tabSeqs.get(tab.id) ?? 0) + 1;
  tabSeqs.set(tab.id, seq); tab.loading = true;
  const m = tab.id.match(/:(\d+)$/);
  tab.title = labelForLogTab(tab.filter, m ? Number(m[1]) : extraLogTabSeq);
  try {
    const c = await api.readLog(wtId, tab.filter, expectedGen, state.settings.logPageSize);
    if (tabSeqs.get(tab.id) === seq && c.viewGen === state.viewGen && state.activeWorktreeId === wtId) {
      const next = appendCappedCommits([], c.commits, c.hasMore, MAX_LOADED_LOG_COMMITS);
      Object.assign(tab, { commits: markRaw(next.commits), queryId: c.queryId, hasMore: next.hasMore, capped: next.capped, totalEmitted: c.totalEmitted });
    }
  } catch (err) { if (tabSeqs.get(tab.id) === seq && !isStaleError(err)) setError(err); }
  finally { if (tabSeqs.get(tab.id) === seq) tab.loading = false; }
}

export async function loadMoreLogTab(tab: OpenLogTab) {
  if (!tab.queryId || !tab.hasMore || tab.loading) return;
  if (tab.capped || tab.commits.length >= MAX_LOADED_LOG_COMMITS) {
    tab.capped = true;
    tab.hasMore = false;
    return;
  }
  const gen = state.viewGen, qid = tab.queryId;
  tab.loading = true;
  try {
    const msg = await api.readLogNextPage(qid, gen, state.settings.logPageSize);
    if (msg.viewGen === state.viewGen && msg.queryId === tab.queryId) {
      const next = appendCappedCommits(tab.commits, msg.commits, msg.hasMore, MAX_LOADED_LOG_COMMITS);
      Object.assign(tab, { commits: markRaw(next.commits), hasMore: next.hasMore, capped: next.capped, totalEmitted: msg.totalEmitted });
    }
  } catch (err) { if (!isStaleError(err)) setError(err); }
  finally { tab.loading = false; }
}

export async function openRepositoryDialog() {
  const folder = await pickFolder("选择 Git 仓库目录");
  if (!folder) return;
  try {
    const rec = await api.addRepository(folder, false);
    state.repositories = await api.listRepositories();
    await focusRepository(rec.worktreeId);
  } catch (err) { setError(err); }
}

export async function toggleLiveWatchWithPrompt(worktreeId: string, enable: boolean) {
  try {
    const res = await api.setLiveWatch(worktreeId, enable);
    if (res.kind === "limitReached") { state.modal = { kind: "watchLimit", watchTargetId: worktreeId, watchCandidates: res.currentWatched }; return; }
    state.repositories = await api.listRepositories();
    state.diagnostics = await api.getDiagnostics();
  } catch (err) { setError(err); }
}
