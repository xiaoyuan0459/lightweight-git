import { markRaw } from "vue";
import { api, pickFolder } from "../api/tauri";
import type { CommitMode, GitOpResult, ViewStateRecord } from "../api/types";
import {
  appendCappedCommits, computeStatusSignature, MAX_LOADED_LOG_COMMITS, LOG_ROW_HEIGHT,
  resolveDraftOnStatusRefresh, resolveInitialRepoId, shouldFlushDraftBeforeBranchChange,
} from "../utils/workspaceState";
import { applyTheme, isStaleError, setError, state } from "./state";
import { normalizeLocale, setLocale } from "../i18n/index";
import { accountsState, loadAccountProfiles, loadRepoCredentialState, loadVaultStatus } from "./accounts";
import { openConflictTab } from "./tabs";

let focusSeq = 0, logSeq = 0, detailSeq = 0, compareSeq = 0, statusSeq = 0, identitySeq = 0, authorsSeq = 0;
let focusQueue = Promise.resolve();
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
    state.leftPaneOpen = true;
    state.leftSubTab = "changes";
    if (res.conflictedFiles.length > 0) {
      state.bannerError = res.summary;
      await openConflictTab(res.conflictedFiles[0]);
    } else {
      state.bannerNotice = res.summary;
    }
  } else {
    state.bannerError = null;
    state.bannerNotice = res.summary;
  }
}

export async function initializeWorkspace() {
  if (!state.tauriAvailable) {
    applyTheme(state.settings.theme);
    setLocale(state.settings.locale);
    return;
  }
  state.loadingWorkspace = true;
  try {
    const res = await api.openWorkspace();
    const normalizedLocale = normalizeLocale(res.settings?.locale);
    Object.assign(state, {
      repositories: res.repositories,
      settings: { ...res.settings, locale: normalizedLocale },
      diagnostics: res.diagnostics,
    });
    applyTheme(state.settings.theme);
    setLocale(normalizedLocale);
    void loadVaultStatus();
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

export async function loadLogAuthors(worktreeId = state.activeWorktreeId, force = false) {
  const seq = ++authorsSeq;
  if (!worktreeId || !state.tauriAvailable) {
    state.logAuthors = [];
    state.logAuthorsLoading = false;
    state.logAuthorsWorktreeId = null;
    return [];
  }
  if (!force && state.logAuthorsWorktreeId === worktreeId && state.logAuthors.length > 0) {
    return state.logAuthors;
  }
  state.logAuthorsLoading = true;
  try {
    const list = await api.listLogAuthors(worktreeId);
    if (seq === authorsSeq && state.activeWorktreeId === worktreeId) {
      state.logAuthors = markRaw(list);
      state.logAuthorsWorktreeId = worktreeId;
    }
    return list;
  } catch {
    return state.logAuthors;
  } finally {
    if (seq === authorsSeq) state.logAuthorsLoading = false;
  }
}

export async function loadRepoUserIdentity(worktreeId = state.activeWorktreeId) {
  const seq = ++identitySeq;
  if (!worktreeId || !state.tauriAvailable) {
    state.repoUserIdentity = null;
    return null;
  }
  try {
    const res = await api.readRepoUserIdentity(worktreeId);
    if (seq === identitySeq && state.activeWorktreeId === worktreeId) {
      state.repoUserIdentity = res ?? null;
    }
    return res ?? null;
  } catch {
    return null;
  }
}

export async function focusRepository(worktreeId: string) {
  const seq = ++focusSeq;
  state.bannerError = null;
  state.staleActiveSummary = false;
  try {
    await persistCurrentViewState();
    if (seq !== focusSeq) return;
    // Keep the backend focus in the same order as user selections.
    const focus = focusQueue.then(() => seq === focusSeq ? api.focusRepo(worktreeId) : null);
    focusQueue = focus.then(() => {}, () => {});
    const res = await focus;
    if (!res || seq !== focusSeq) return;
    const vs = res.viewState;
    const restoredFiles: Record<string, boolean> = {};
    const restoredHunks: Record<string, string[]> = {};
    for (const [p, hunks] of Object.entries(vs.checkedPaths ?? {})) {
      if (hunks.length === 0) restoredFiles[p] = true; else restoredHunks[p] = hunks;
    }
    if (vs.commitModeOverride) state.commitModeOverrides[worktreeId] = vs.commitModeOverride;
    activeDraftBranch = res.draft?.branchName ?? res.record.snapshot?.branchHead ?? null;
    draftDirty = false;
    Object.assign(state, {
      activeWorktreeId: worktreeId, activeIdentity: res.identity, viewGen: res.viewGen, viewMode: "single",
      centerTabs: [], activeCenterTabId: "log", logCommits: [], logQueryId: null, logHasMore: false, logCapped: false,
      commitDetail: null, commitDetailLoading: false, status: null, expandedUntrackedDirs: {}, comparison: null, selectedCommitOids: [],
      selectedChangePath: null, selectedChangeSection: "changes", branches: [], stashes: [], shelves: [], tags: [], changelists: [],
      modal: { kind: "none" }, operationLogs: [],
      newCommitsAvailable: false, commitMessageHistory: [], cherryPickedOids: {}, repoCapabilities: null, worktrees: [],
      logFilter: { text: vs.filterText ?? null, branch: vs.filterBranch ?? null, author: vs.filterAuthor ?? null, path: vs.filterPath ?? null, since: vs.filterSince ?? null, until: vs.filterUntil ?? null, matchCase: vs.filterMatchCase ?? false, useRegex: vs.filterUseRegex ?? false },
      selectedCommitOid: vs.selectedCommitOid ?? null, selectedParentIndex: vs.selectedParentIndex ?? 0, logScrollTop: vs.logScrollTop ?? 0,
      paneLeftPct: vs.paneLeftPct ?? 20, paneRightPct: vs.paneRightPct ?? 23,
      checkedFiles: restoredFiles, checkedHunks: restoredHunks, checkedLines: vs.checkedLines ? structuredClone(vs.checkedLines) : {},
      commitMessage: res.draft?.message ?? "", amendMode: res.draft?.amend ?? false, commitNoVerify: false, savedNonAmendDraft: null,
      repoUserIdentity: null, logAuthors: [], logAuthorsLoading: false, logAuthorsWorktreeId: null,
    });
    if (res.pendingRecoveries.length > 0) {
      const checked = await api.checkRecovery(worktreeId);
      if (seq !== focusSeq) return;
      state.modal = { kind: "recovery", recoveries: checked };
    }
    const gen = state.viewGen;
    await Promise.all([refreshActiveStatusAndBranches(gen), reloadLog(gen, vs), loadOperationLogs()]);
    if (seq !== focusSeq) return;
    const hasChecks = Object.keys(restoredFiles).length > 0 || Object.keys(restoredHunks).length > 0 || Object.keys(state.checkedLines).length > 0;
    if (vs.checkedFingerprint && hasChecks && state.status && computeStatusSignature(state.status) !== vs.checkedFingerprint) {
      state.bannerNotice = "工作区文件自上次查看后已变化，请复核勾选范围";
    }
    const [repos, diagnostics] = await Promise.all([api.listRepositories(), api.getDiagnostics()]);
    if (seq !== focusSeq || gen !== state.viewGen) return;
    state.repositories = repos;
    state.diagnostics = diagnostics;
    if (seq === focusSeq && state.tauriAvailable) {
      void loadRepoCredentialState(worktreeId);
      void loadRepoUserIdentity(worktreeId);
      if (!accountsState.profilesLoaded) void loadAccountProfiles();
    }
  } catch (err) { if (seq === focusSeq) setError(err); }
}

export async function refreshActiveRepo() {
  if (!state.activeWorktreeId) return;
  const gen = state.viewGen;
  const prevHead = state.status?.branchOid ?? null;
  await refreshActiveStatusAndBranches(gen);
  if (state.viewGen !== gen) return;
  const newHead = state.status?.branchOid ?? null;
  if (prevHead && newHead && prevHead !== newHead) state.logAuthorsWorktreeId = null;
  if (state.logScrollTop > 80 && prevHead && newHead && prevHead !== newHead) state.newCommitsAvailable = true;
  else await reloadLog(gen);
  if (state.viewGen !== gen) return;
  const [repos, diagnostics] = await Promise.all([api.listRepositories(), api.getDiagnostics(), loadOperationLogs()]);
  if (state.viewGen !== gen) return;
  state.repositories = repos;
  state.diagnostics = diagnostics;
  void loadRepoUserIdentity(state.activeWorktreeId);
}

export async function refreshActiveStatusAndBranches(expectedGen: number) {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  const read = ++statusSeq;
  const current = () => read === statusSeq && state.viewGen === expectedGen && state.activeWorktreeId === wtId;
  const [status, branches, stashes, shelves, changelists, tags] = await Promise.all([
    api.readStatus(wtId, expectedGen, state.includeIgnored), api.listBranches(wtId), api.listStashes(wtId),
    api.listShelves(wtId), api.listChangelists(wtId), api.listTags(wtId),
  ]);
  if (!current()) return;
  const prevBranch = activeDraftBranch ?? state.status?.branchHead ?? null;
  if (shouldFlushDraftBeforeBranchChange(prevBranch, status.branchHead, draftDirty)) {
    if (draftTimer) { clearTimeout(draftTimer); draftTimer = null; }
    draftDirty = false;
    try { await api.saveDraft(wtId, prevBranch!, state.commitMessage, state.amendMode); } catch { /* best-effort */ }
    if (!current()) return;
  }
  activeDraftBranch = status.branchHead;
  Object.assign(state, {
    status: markRaw(status), expandedUntrackedDirs: {}, branches: markRaw(branches), stashes: markRaw(stashes),
    shelves: markRaw(shelves), changelists, tags: markRaw(tags), lastRefreshLabel: new Date().toLocaleTimeString(), staleActiveSummary: false,
  });
  const draft = await api.loadDraft(wtId, status.branchHead);
  if (current() && activeDraftBranch === status.branchHead) {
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
  void api.inspectRepoCapabilities(wtId).then((caps) => { if (current()) state.repoCapabilities = markRaw(caps); }).catch(() => {});
  if (state.settings.highlightCherryPicked) void refreshCherryPickedHighlights();
}

export async function expandUntrackedDirectory(dirPrefix: string) {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  const gen = state.viewGen;
  const files = await api.expandUntrackedDir(wtId, dirPrefix, gen);
  if (state.viewGen === gen && state.activeWorktreeId === wtId) state.expandedUntrackedDirs[dirPrefix] = markRaw(files);
}

export async function reloadLog(expectedGen = state.viewGen, restore?: ViewStateRecord) {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  const seq = ++logSeq;
  const previousSelection = detailSeq;
  const targetOid = restore?.selectedCommitOid ?? state.selectedCommitOid;
  const parent = restore?.selectedParentIndex ?? state.selectedParentIndex;
  const targetRow = restore?.selectedCommitRow ?? state.logCommits.findIndex(c => c.oid === targetOid);
  const scroll = restore?.logScrollTop ?? state.logScrollTop;
  const visibleRows = scroll > 0 ? Math.ceil((scroll + 600) / LOG_ROW_HEIGHT) : 0;
  const current = () => seq === logSeq && expectedGen === state.viewGen && state.activeWorktreeId === wtId;
  state.logLoading = true;
  try {
    let chunk = await api.readLog(wtId, state.logFilter, expectedGen, state.settings.logPageSize);
    if (!current() || chunk.viewGen !== expectedGen) return;
    const queryId = chunk.queryId;
    let page = appendCappedCommits([], chunk.commits, chunk.hasMore, MAX_LOADED_LOG_COMMITS);
    while (page.hasMore && page.commits.length < Math.max(visibleRows, targetRow + 1)) {
      chunk = await api.readLogNextPage(queryId, expectedGen, state.settings.logPageSize);
      if (!current() || chunk.viewGen !== expectedGen || chunk.queryId !== queryId) return;
      if (!chunk.commits.length) break;
      page = appendCappedCommits(page.commits, chunk.commits, chunk.hasMore);
    }
    Object.assign(state, { logCommits: markRaw(page.commits), logQueryId: queryId, logHasMore: page.hasMore, logCapped: page.capped, logTotalEmitted: chunk.totalEmitted });
    if (previousSelection !== detailSeq) return;
    if (scroll > 0) {
      state.logScrollTop = Math.min(scroll, Math.max(0, page.commits.length - 1) * LOG_ROW_HEIGHT);
      state.logScrollRestoreTick += 1;
    }
    const saved = page.commits.find(c => c.oid === targetOid);
    if (saved) await selectCommit(saved.oid, parent >= 0 && parent < saved.parents.length ? parent : 0);
    else if (page.commits.length) {
      if (targetOid && restore) state.bannerNotice = "上次选中的提交不在当前历史范围内，已定位到首条提交";
      await selectCommit(page.commits[0].oid);
    } else {
      state.selectedCommitOid = null; state.selectedCommitOids = []; state.commitDetail = null;
      state.comparison = null; state.selectedParentIndex = 0;
    }
  } catch (err) { if (current() && !isStaleError(err)) setError(err); }
  finally { if (current()) state.logLoading = false; }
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
  ++compareSeq;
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
  const gen = state.viewGen;
  try {
    const history = await api.listCommitMessageHistory(state.activeWorktreeId);
    if (gen === state.viewGen) state.commitMessageHistory = history;
  } catch { /* non-fatal */ }
}

export async function loadOperationLogs() {
  const wt = state.activeWorktreeId, gen = state.viewGen;
  try {
    const rows = await api.listOperationLogs(wt ?? undefined, 100);
    if (wt === state.activeWorktreeId && gen === state.viewGen) state.operationLogs = rows;
  } catch { /* non-fatal */ }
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
  const row = state.logCommits.findIndex(c => c.oid === state.selectedCommitOid);
  const vs: ViewStateRecord = {
    selectedParentIndex: state.selectedParentIndex, selectedCommitRow: row >= 0 ? row : null,
    filterSince: state.logFilter.since, filterUntil: state.logFilter.until,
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
