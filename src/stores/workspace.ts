import { markRaw } from "vue";
import { api, pickFolder } from "../api/tauri";
import type { CommitMode, GitOpResult, ViewStateRecord } from "../api/types";
import {
  appendCappedCommits, computeStatusSignature, MAX_LOADED_LOG_COMMITS,
  resolveDraftOnStatusRefresh, resolveInitialRepoId, shouldFlushDraftBeforeBranchChange,
} from "../utils/workspaceState";
import { applyTheme, isStaleError, setError, state } from "./state";
import { openConflictTab } from "./tabs";

let focusSeq = 0, logSeq = 0, detailSeq = 0, compareSeq = 0;
let unlistenStale: (() => void) | null = null;
let draftTimer: ReturnType<typeof setTimeout> | null = null;
let activeDraftBranch: string | null = null;
let draftDirty = false;
const staleTimers = new Map<string, ReturnType<typeof setTimeout>>();

export function markDraftDirty() { draftDirty = true; }
export function clearDraftDirty() { draftDirty = false; }

export async function handleGitOpResult(res: GitOpResult) {
  await refreshActiveRepo();
  if (res.status === "conflict") {
    state.bannerError = res.summary;
    if (res.conflictedFiles.length > 0) await openConflictTab(res.conflictedFiles[0]);
  } else state.bannerNotice = res.summary;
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

export async function refreshActiveStatusAndBranches(expectedGen: number) {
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
  const worktreeId = state.activeWorktreeId;
  const viewGen = state.viewGen;
  const { commitMessage, amendMode } = state;
  if (worktreeId && branch) {
    await api.saveDraft(worktreeId, branch, commitMessage, amendMode);
    if (state.activeWorktreeId === worktreeId && state.viewGen === viewGen
      && (activeDraftBranch ?? state.status?.branchHead) === branch
      && state.commitMessage === commitMessage && state.amendMode === amendMode) {
      draftDirty = false;
    }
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
  try { await Promise.all([api.saveViewState(state.activeWorktreeId, vs), persistDraftNow()]); } catch { /* best-effort */ }
}

export async function refreshCherryPickedHighlights() {
  const wtId = state.activeWorktreeId, targetRef = state.logFilter.branch || state.status?.upstream;
  if (!wtId || !targetRef) { state.cherryPickedOids = {}; return; }
  const gen = state.viewGen;
  try {
    const oids = await api.findCherryPickedOids(wtId, targetRef, "HEAD");
    if (state.viewGen === gen && state.activeWorktreeId === wtId) state.cherryPickedOids = Object.fromEntries(oids.map((o) => [o, true]));
  } catch { state.cherryPickedOids = {}; }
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
