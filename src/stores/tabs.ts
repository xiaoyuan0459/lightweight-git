import { markRaw, reactive } from "vue";
import { api } from "../api/tauri";
import type { DiffTarget, LogFilter } from "../api/types";
import { appendCappedCommits, MAX_LOADED_LOG_COMMITS } from "../utils/workspaceState";
import {
  activeDiffTab, baseNameOf, extractMessage, isStaleError, setError, state,
  type AsyncTab, type CenterTab, type OpenBlameTab, type OpenBlankDiffTab, type OpenBlockHistoryTab,
  type OpenCombinedDiffTab, type OpenConflictTab, type OpenDiffTab, type OpenHistoryTab, type OpenLogTab, type OpenTreeTab,
} from "./state";

let extraLogTabSeq = 1;
const tabSeqs = new Map<string, number>();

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
  openAsyncTab<OpenCombinedDiffTab>(
    `combined:${title}`,
    () => ({ id: `combined:${title}`, tabKind: "combinedDiff", title, targets, diffs: [], truncatedTargetCount: Math.max(0, targets.length - 100), loading: true, error: null }),
    async (wtId, gen, tab) => {
      tab.targets = targets;
      tab.truncatedTargetCount = Math.max(0, targets.length - 100);
      const d = await api.readCombinedDiffs(wtId, targets, gen);
      if (state.viewGen === gen && state.activeWorktreeId === wtId) tab.diffs = markRaw(d);
    },
  );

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
