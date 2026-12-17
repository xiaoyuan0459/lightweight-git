import { markRaw } from "vue";
import { api } from "../api/tauri";
import type { BatchCommitTarget, PathSelection, RebaseAction } from "../api/types";
import { effectiveCommitMode, extractMessage, setError, state, type ModalState } from "./state";
import { clearDraftDirty, markDraftDirty, persistCurrentViewState, persistDraftNow, refreshActiveRepo } from "./workspace";

let modalSeq = 0;
let executionSeq = 0;

async function runNoticeAction(fn: (wtId: string) => Promise<string | null>, refresh = true) {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  try {
    const notice = await fn(wtId);
    if (notice) state.bannerNotice = notice;
    if (refresh) await refreshActiveRepo();
  } catch (err) { setError(err); }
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
  if (!state.commitMessage.trim() && out.previousMessage.trim()) { state.commitMessage = out.previousMessage; markDraftDirty(); await persistDraftNow(); }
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
  const execution = ++executionSeq;
  const isLatest = () => execution === executionSeq;
  const originModal = state.modal;
  const worktreeId = originModal.plan?.worktreeId ?? state.activeWorktreeId;
  const viewGen = state.viewGen;
  const branch = state.status?.branchHead ?? null;
  const sameView = () => state.activeWorktreeId === worktreeId && state.viewGen === viewGen
    && (state.status?.branchHead ?? null) === branch;
  const sameModal = () => isLatest() && sameView() && state.modal === originModal;
  state.activeTaskId = null;
  state.activeTaskLabel = "正在执行操作...";
  try {
    if (state.modal.kind === "batchFetch") state.modal.batchRunning = true;
    const res = await api.executePlan(planId, (evt) => {
      if (!isLatest()) return;
      state.activeTaskId = evt.taskId;
      if (sameModal() && state.modal.kind === "batchFetch" && evt.batchItems.length > 0) state.modal.batchOutcomes = evt.batchItems;
    });
    if (!isLatest()) return;
    if (res.commitOutcome) {
      if (!sameModal() || !worktreeId) {
        state.bannerNotice = `原工作区的本地提交 ${res.commitOutcome.shortHead} 已完成；未推送`;
        return;
      }
      Object.assign(state, { commitMessage: "", amendMode: false, savedNonAmendDraft: null, checkedFiles: {}, checkedHunks: {}, checkedLines: {} });
      clearDraftDirty();
      await persistCurrentViewState();
      if (sameModal()) await refreshActiveRepo();
      if (!sameModal()) return;
      if (res.stage === "commit_done_ready_push" && res.pushPendingAfterCommit) {
        state.modal = { kind: "pushPending", pushPending: { worktreeId, viewGen, branch, preview: res.pushPendingAfterCommit, newCommitOid: res.commitOutcome.shortHead, setUpstream: !res.pushPendingAfterCommit.hasUpstream, pushError: null } };
      } else if (res.stage === "commit_done_push_failed") {
        const msg = res.error ?? "推送准备失败，请检查远端配置后单独重试推送";
        state.bannerNotice = `本地提交 ${res.commitOutcome.shortHead} 已完成（不会重复提交）`;
        state.bannerError = msg;
        state.modal = { kind: "pushPending", pushPending: { worktreeId, viewGen, branch, preview: null, newCommitOid: res.commitOutcome.shortHead, setUpstream: true, pushError: msg } };
      } else { state.bannerNotice = `已提交 ${res.commitOutcome.shortHead}`; state.modal = { kind: "none" }; }
      return;
    }
    if (res.pushOutcome || res.updateOutcome) {
      if (!sameView()) return;
      state.bannerNotice = res.pushOutcome?.summary ?? res.updateOutcome?.summary ?? "";
      if (sameModal()) { state.modal = { kind: "none" }; await refreshActiveRepo(); }
      return;
    }
    if (sameModal() && state.modal.kind === "batchFetch") {
      state.modal.batchRunning = false; state.modal.batchOutcomes = res.batchItems;
      for (const it of res.batchItems) if (it.status === "succeeded") {
        await api.refreshSnapshot(it.worktreeId, false);
        if (!isLatest()) return;
        if (it.worktreeId === state.activeWorktreeId) await refreshActiveRepo();
      }
      const repos = await api.listRepositories();
      if (isLatest()) state.repositories = repos;
    }
  } catch (err) {
    if (!isLatest() || !sameView()) return;
    if (sameModal() && state.modal.kind === "batchFetch") state.modal.batchRunning = false;
    if (sameModal() && state.modal.kind === "operationPreview") {
      state.modal.errorText = extractMessage(err);
      state.modal.errorCode = err && typeof err === "object" && "code" in err ? String((err as { code?: string }).code ?? "") : null;
    } else setError(err);
  } finally {
    if (isLatest()) { state.activeTaskId = null; state.activeTaskLabel = null; }
  }
}
