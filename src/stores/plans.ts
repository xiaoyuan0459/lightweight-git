import { computed, markRaw } from "vue";
import { api } from "../api/tauri";
import { isAuthRequired, promptForGitAuth } from "../api/authPrompt";
import { isVaultLocked, promptForVaultUnlock } from "../api/vaultPrompt";
import type { BatchItemOutcome, BatchCommitTarget, PathSelection, RebaseAction } from "../api/types";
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

export const stagedPaths = computed(() => {
  const paths = new Set<string>();
  for (const entry of state.status?.entries ?? []) {
    if (!entry.isStaged) continue;
    paths.add(entry.path);
    if (entry.indexStatus === "renamed" && entry.origPath) paths.add(entry.origPath);
  }
  return paths;
});

export function buildCheckboxSelections(): PathSelection[] {
  const out: PathSelection[] = [];
  const entries = [...(state.status?.entries ?? []), ...Object.values(state.expandedUntrackedDirs).flat()];
  const selectable = new Set(entries.filter((e) => !stagedPaths.value.has(e.path) && !e.isConflict && !e.isIgnored).map((e) => e.path));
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
  const origin = state.modal, gen = state.viewGen;
  const current = () => seq === modalSeq && state.activeWorktreeId === wtId && gen === state.viewGen && origin === state.modal;
  try {
    const next = await build(wtId);
    if (next && current()) state.modal = next;
  } catch (err) { if (current()) setError(err); }
}

export const openCommitPreview = (andPush: boolean) => {
  state.bannerError = null;
  return openGuardedModal(async (wtId) => {
    const mode = effectiveCommitMode.value;
    const request = { kind: "commit", worktreeId: wtId, mode, selections: mode === "checkbox" ? buildCheckboxSelections() : [], message: state.commitMessage, amend: state.amendMode, andPush, noVerify: state.commitNoVerify };
    const plan = await api.planRaw(request);
    return { kind: "operationPreview", plan, planRequest: request, errorText: null, errorCode: null };
  });
};

export const openUpdateFfPreview = () => openGuardedModal(async (wtId) => {
  const request = { kind: "updateFf", worktreeId: wtId };
  return { kind: "operationPreview", plan: await api.planRaw(request), planRequest: request, errorText: null };
});

export const openPushPreview = (targetCommitOid?: string | null, forceWithLease = false, noVerify = false) => {
  const st = state.status;
  if (!st) return Promise.resolve();
  return openGuardedModal(async (wtId) => {
    const request = {
      kind: "push",
      worktreeId: wtId,
      remote: "",
      localBranch: st.branchHead,
      setUpstream: !st.upstream,
      forceWithLease,
      noVerify,
      targetCommitOid: targetCommitOid ?? null,
    };
    return { kind: "operationPreview", errorText: null, planRequest: request, plan: await api.planRaw(request) };
  });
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
  return `已撤销提交 ${out.previousShortOid}，改动保留在索引区`;
});

export const createFixupForCommit = (targetOid: string) => runNoticeAction(async (wtId) => `已创建 Fixup 提交 ${await api.createFixupCommit(wtId, targetOid)}`);
export const quickStashSilently = (paths: string[]) => runNoticeAction(async (wtId) => (await api.stashSave(wtId, "", true, paths)) || "已静默暂存改动 (Stash)");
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
  try {
    const request = { kind: "batchFetch", worktreeIds };
    state.modal = { kind: "batchFetch", plan: await api.planRaw(request), planRequest: request, batchOutcomes: [], batchRunning: false, errorText: null };
  } catch (err) { setError(err); }
}

export async function openBatchWritePreview(mode: "checkout" | "commit" | "push", worktreeIds: string[], params: { branchName?: string; createIfMissing?: boolean; items?: BatchCommitTarget[] }) {
  if (worktreeIds.length === 0 && mode !== "commit") return;
  try {
    const request = mode === "checkout"
      ? { kind: "batchCheckout", worktreeIds, branchName: params.branchName ?? "", createIfMissing: params.createIfMissing ?? true }
      : mode === "commit"
        ? { kind: "batchCommit", items: params.items ?? [] }
        : { kind: "batchPush", worktreeIds };
    const plan = await api.planRaw(request);
    state.modal = { kind: "batchFetch", plan, planRequest: request, batchOutcomes: [], batchRunning: false, batchWriteMode: mode, errorText: null };
  } catch (err) { setError(err); }
}

function mergeReceipts(previous: BatchItemOutcome[], items: BatchItemOutcome[]) {
  const receipts = new Map(previous.map(item => [item.worktreeId, item]));
  for (const item of items) receipts.set(item.worktreeId, item);
  return Array.from(receipts.values());
}

export async function retryFailedBatch() {
  const modal = state.modal;
  const request = modal.planRequest;
  if (modal.kind !== "batchFetch" || !request || !modal.plan || modal.batchRunning || !modal.batchExecuted) return;
  const failed = new Set(modal.batchOutcomes?.filter(o => o.status === "failed" && o.canRetry).map(o => o.worktreeId));
  if (!failed.size) return;
  const retry = Array.isArray(request.items)
    ? { ...request, items: request.items.filter((item: BatchCommitTarget) => failed.has(item.worktreeId)) }
    : { ...request, worktreeIds: [...failed] };
  modal.batchRunning = true;
  try {
    const fresh = await api.planRaw(retry);
    if (state.modal !== modal) return;
    const rows = new Map((modal.batchRows ?? modal.plan.batchPreflight).map(row => [row.worktreeId, row]));
    for (const item of fresh.batchPreflight) rows.set(item.worktreeId, item);
    const planned = new Set(fresh.batchPreflight.map(row => row.worktreeId));
    state.modal = {
      ...modal, plan: fresh, planRequest: retry, batchRows: [...rows.values()],
      batchRunning: false, batchExecuted: false,
      batchOutcomes: modal.batchOutcomes?.filter(o => !planned.has(o.worktreeId)),
      reviewNote: "仅重新预检失败的仓库。请核对本轮目标，其他仓库保留原结果。",
    };
  } catch (err) { if (state.modal === modal) setError(err); }
  finally { modal.batchRunning = false; }
}

export async function confirmAndExecutePlan(planId: string) {
  if (state.modal.executing || state.modal.batchExecuted || (state.modal.plan && state.modal.plan.planId !== planId)) return;
  const execution = ++executionSeq;
  const isLatest = () => execution === executionSeq;
  const originModal = state.modal;
  const worktreeId = originModal.plan?.worktreeId ?? originModal.pushPending?.worktreeId ?? state.activeWorktreeId;
  const viewGen = state.viewGen;
  const branch = state.status?.branchHead ?? null;
  const sameView = () => state.activeWorktreeId === worktreeId && state.viewGen === viewGen
    && (state.status?.branchHead ?? null) === branch;
  const sameModal = () => isLatest() && state.modal === originModal && (originModal.kind === "batchFetch" || sameView());
  const previous = originModal.batchOutcomes ?? [];
  originModal.executing = true;
  state.activeTaskId = null;
  state.activeTaskLabel = "正在执行操作...";

  const reportPlanError = (err: unknown) => {
    if (!isLatest() || !sameView()) return;
    if (sameModal() && state.modal.kind === "batchFetch") state.modal.batchRunning = false;
    if (sameModal() && state.modal.kind === "operationPreview") {
      state.modal.errorText = extractMessage(err);
      state.modal.errorCode = err && typeof err === "object" && "code" in err ? String((err as { code?: string }).code ?? "") : null;
    } else if (sameModal() && state.modal.kind === "pushPending" && state.modal.pushPending) {
      state.modal.pushPending.pushError = extractMessage(err);
    } else {
      setError(err);
    }
  };

  try {
    if (state.modal.kind === "batchFetch") state.modal.batchRunning = true;
    const res = await api.executePlan(planId, (evt) => {
      if (!isLatest() || !originModal.executing) return;
      state.activeTaskId = evt.taskId;
      if (sameModal() && !originModal.batchExecuted && state.modal.kind === "batchFetch" && evt.batchItems.length > 0) {
        state.modal.batchOutcomes = mergeReceipts(previous, evt.batchItems);
      }
    });
    if (!isLatest()) return;
    if (res.commitOutcome) {
      if (!sameModal() || !worktreeId) {
        state.bannerNotice = `原工作区的本地提交 ${res.commitOutcome.shortHead} 已完成；未推送`;
        return;
      }
      Object.assign(state, { commitMessage: "", amendMode: false, commitNoVerify: false, savedNonAmendDraft: null, checkedFiles: {}, checkedHunks: {}, checkedLines: {} });
      clearDraftDirty();
      await persistCurrentViewState();
      if (sameModal()) await refreshActiveRepo();
      if (!sameModal()) return;
      if (res.stage === "commit_done_ready_push" && res.pushPendingAfterCommit) {
        state.modal = { kind: "pushPending", pushPending: { worktreeId, viewGen, branch, preview: res.pushPendingAfterCommit, newCommitOid: res.commitOutcome.shortHead, setUpstream: !res.pushPendingAfterCommit.hasUpstream, noVerify: false, pushError: null } };
      } else if (res.stage === "commit_done_push_failed") {
        const msg = res.error ?? "推送准备失败，请检查远端配置后单独重试推送";
        state.bannerNotice = `本地提交 ${res.commitOutcome.shortHead} 已完成（不会重复提交）`;
        state.bannerError = msg;
        state.modal = { kind: "pushPending", pushPending: { worktreeId, viewGen, branch, preview: null, newCommitOid: res.commitOutcome.shortHead, setUpstream: true, noVerify: false, pushError: msg } };
      } else { state.bannerNotice = `已提交 ${res.commitOutcome.shortHead}`; state.modal = { kind: "none" }; }
      return;
    }
    if (res.pushOutcome || res.updateOutcome) {
      if (!sameView()) return;
      state.bannerNotice = res.pushOutcome?.summary ?? res.updateOutcome?.summary ?? "";
      if (sameModal()) { state.modal = { kind: "none" }; await refreshActiveRepo(); }
      return;
    }
    if (!sameModal() || originModal.kind !== "batchFetch") return;
    originModal.batchExecuted = true;
    originModal.batchOutcomes = mergeReceipts(previous, res.batchItems);
    const challenge = res.batchItems.find(item => item.status === "failed" && item.auth);
    if (challenge?.auth) {
      try {
        await promptForGitAuth(
          { code: "AUTH_REQUIRED", message: challenge.message, auth: challenge.auth }, 0,
          { worktreeId: challenge.worktreeId, repoPath: challenge.auth.repoPath },
        );
        originModal.reviewNote = "已更新登录信息。请选择仅重试失败项并重新确认。结果未知的仓库需单独核对。";
      } catch { /* Keep every receipt when login is cancelled. */ }
    }
    for (const item of res.batchItems) {
      if (!isLatest()) return;
      if (item.status !== "succeeded" && item.status !== "needsReview") continue;
      try {
        await api.refreshSnapshot(item.worktreeId, false);
        if (item.worktreeId === state.activeWorktreeId && isLatest()) await refreshActiveRepo();
      } catch (err) {
        if (sameModal()) originModal.reviewNote = "操作已完成，刷新仓库快照失败：" + extractMessage(err);
      }
    }
    const repos = await api.listRepositories();
    if (isLatest()) state.repositories = repos;
  } catch (err) {
    const request = originModal.planRequest;
    const authErr = isAuthRequired(err) ? err : null;
    const vaultErr = isVaultLocked(err) ? err : null;
    if ((!authErr && !vaultErr) || !request || !sameModal()) {
      reportPlanError(err);
      return;
    }
    try {
      if (vaultErr) {
        await promptForVaultUnlock(vaultErr);
      } else if (authErr) {
        await promptForGitAuth(authErr, 0, { worktreeId, repoPath: authErr.auth?.repoPath });
      }
      if (!sameModal()) return;
      // Credentials can change while the branch, endpoint or lease moves. Never execute a replacement plan here.
      const fresh = await api.planRaw(request);
      if (!sameModal()) return;
      const original = originModal.plan?.pushPreview;
      if (original && original.endpointId !== fresh.pushPreview?.endpointId) {
        throw new Error("认证期间推送地址发生变化，请核对远端配置后重新预览。");
      }
      if (originModal.kind === "batchFetch") {
        state.modal = {
          kind: "batchFetch",
          plan: fresh,
          planRequest: request,
          batchWriteMode: originModal.batchWriteMode,
          batchOutcomes: [],
          batchRunning: false,
          batchExecuted: false,
          errorText: null,
          reviewNote: vaultErr
            ? "保险库已解锁并重新生成批量预览，尚未执行。请再次核对各仓库状态。"
            : "登录后已重新生成批量预览，尚未执行。请再次核对各仓库状态。",
        };
      } else {
        state.modal = {
          kind: "operationPreview", plan: fresh, planRequest: request,
          reviewNote: vaultErr
            ? "保险库已解锁并重新生成预览，尚未执行。请再次核对来源、目标及远端提交。"
            : "登录后已重新生成预览，尚未执行。请再次核对来源、目标及远端提交。",
        };
      }
    } catch (error) {
      reportPlanError(error);
    }
  } finally {
    originModal.executing = false;
    originModal.batchRunning = false;
    if (isLatest()) { state.activeTaskId = null; state.activeTaskLabel = null; }
  }
}
