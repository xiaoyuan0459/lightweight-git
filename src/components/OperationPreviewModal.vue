<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { api, pickFolder } from "../api/tauri";
import type { BatchCommitTarget, BatchStatus, ResetMode } from "../api/types";
import {
  confirmAndExecutePlan, extractMessage, focusRepository, handleGitOpResult,
  openBatchWritePreview, openCommitPreview, openPushPreview, persistDraftNow, refreshActiveRepo,
  retryFailedBatch, state, switchCommitMode, t,
} from "../stores/appStore";
import Icons from "./Icons.vue";
import UiDialog from "./ui/UiDialog.vue";
import UiTooltip from "./ui/UiTooltip.vue";

const newBranchName = ref(""), newBranchCheckout = ref(true), renameNewName = ref(""), localTrackName = ref("");
const targetDir = ref(""), cloneUrl = ref(""), remoteName = ref(""), remoteUrl = ref("");
const batchBranchName = ref(""), batchCreateIfMissing = ref(true), batchCommitSharedMsg = ref("");
const batchPerRepoMessages = ref<Record<string, string>>({});
const stashMessage = ref(""), stashIncludeUntracked = ref(true), stashSelectedOnly = ref(true);
const shelfName = ref(""), tagName = ref(""), tagMessage = ref(""), deleteBranchForce = ref(false);
const resetMode = ref<ResetMode>("mixed"), rewordText = ref(""), localModalError = ref<string | null>(null);
const editingRemoteName = ref<string | null>(null), editingRemoteUrl = ref("");
const patchInputText = ref(""), patchThreeWay = ref(true), importShelfName = ref(""), changelistInput = ref(""), renameShelfInput = ref("");

watch(
  () => [state.modal.kind, state.modal.targetBranchName, state.modal.batchWriteMode, state.modal.changelistName, state.modal.targetShelfName],
  ([kind, branch, batchMode, clName, shName]) => {
    localModalError.value = null; editingRemoteName.value = null; editingRemoteUrl.value = "";
    if (kind === "renameBranch" && branch) renameNewName.value = branch;
    else if (kind === "checkoutRemote" && branch) localTrackName.value = branch.includes("/") ? branch.slice(branch.indexOf("/") + 1) : branch;
    else if (kind === "batchWrite") {
      if (batchMode === "checkout") { batchBranchName.value = ""; batchCreateIfMissing.value = true; }
      else if (batchMode === "commit") { batchCommitSharedMsg.value = ""; batchPerRepoMessages.value = Object.fromEntries((state.modal.batchTargetIds ?? []).map((id) => [id, ""])); }
    } else if (kind === "stashSave") { stashMessage.value = ""; stashIncludeUntracked.value = true; stashSelectedOnly.value = (state.modal.targetPaths?.length ?? 0) > 0; }
    else if (kind === "shelve") shelfName.value = "";
    else if (kind === "createTag") { tagName.value = ""; tagMessage.value = ""; }
    else if (kind === "deleteBranch") deleteBranchForce.value = false;
    else if (kind === "resetPreview") resetMode.value = "mixed";
    else if (kind === "rewordCommit") rewordText.value = state.modal.rewordTarget?.subject ?? "";
    else if (kind === "applyPatch") { patchInputText.value = ""; patchThreeWay.value = true; }
    else if (kind === "importPatchShelf") { importShelfName.value = ""; patchInputText.value = ""; }
    else if (kind === "changelistModal") changelistInput.value = typeof clName === "string" ? clName : "";
    else if (kind === "renameShelf") renameShelfInput.value = typeof shName === "string" ? shName : "";
  },
  { immediate: true },
);

const closeModal = () => { state.modal = { kind: "none" }; };
async function runModalAction(fn: () => Promise<void>) {
  localModalError.value = null;
  try { await fn(); } catch (err) { localModalError.value = extractMessage(err); }
}

const batchTargetRepos = computed(() => { const ids = new Set(state.modal.batchTargetIds ?? []); return state.repositories.filter((r) => ids.has(r.record.worktreeId)); });
const batchOutcomeMap = computed(() => new Map((state.modal.batchOutcomes ?? []).map((o) => [o.worktreeId, o])));
const STATUS_LABELS: Record<BatchStatus, string> = { ready: "就绪", succeeded: "成功", needsReview: "已提交，待核对", failed: "失败", skipped: "已跳过", cancelled: "已取消", unknown: "状态未知" };
const BATCH_META: Record<string, [string, string]> = { batchCheckout: ["批量切换分支", "开始切换"], batchCommit: ["批量提交", "开始提交"], batchPush: ["批量推送", "开始推送"] };
const batchTitle = computed(() => BATCH_META[state.modal.plan?.kind ?? ""]?.[0] ?? "批量获取");
const batchConfirmLabel = computed(() => BATCH_META[state.modal.plan?.kind ?? ""]?.[1] ?? "开始获取");

const modalTitle = computed(() => {
  const m = state.modal;
  switch (m.kind) {
    case "operationPreview": return m.plan?.kind === "commit" ? "确认提交范围" : m.plan?.kind === "push" ? "推送预览" : "更新当前分支（仅快进）";
    case "pushPending": return m.pushPending?.preview ? `本地提交 ${m.pushPending.newCommitOid} 已创建 — 确认推送` : `本地提交 ${m.pushPending?.newCommitOid ?? ""} 已创建 — 推送未完成`;
    case "batchFetch": return batchTitle.value;
    case "batchWrite": return m.batchWriteMode === "checkout" ? "批量切换分支" : "批量提交";
    case "watchLimit": return "实时关注已达上限 (2 个)";
    case "recovery": return "检测到未完成的提交恢复记录";
    case "newBranch": return "新建分支";
    case "renameBranch": return "重命名分支";
    case "checkoutRemote": return "检出远程分支";
    case "remotes": return "配置远程仓库";
    case "initRepo": return "初始化新 Git 仓库";
    case "cloneRepo": return "克隆远程仓库";
    case "stashSave": return "暂存改动 (Stash)";
    case "shelve": return "搁置改动 (Shelve)";
    case "shelfPreview": return `搁置详情：${m.shelfEntry?.name ?? ""}`;
    case "createTag": return "新建标签";
    case "deleteBranch": return "删除本地分支";
    case "confirmRevert": return "回滚工作区改动";
    case "resetPreview": return `重置当前分支 (${m.resetPreview?.branchName ?? ""} → ${m.resetPreview?.targetShortOid ?? ""})`;
    case "rewordCommit": return `修改提交说明 (${m.rewordTarget?.oid.slice(0, 7) ?? ""})`;
    case "confirmClearStash": return "清空全部暂存 (Stash)";
    case "applyPatch": return "应用补丁到工作区";
    case "importPatchShelf": return "导入补丁到搁置区";
    case "changelistModal": return m.changelistAction === "rename" ? "重命名变更列表" : "新建变更列表";
    case "renameShelf": return "重命名搁置项";
    default: return "";
  }
});

const effectiveRepoMode = (id: string) => state.commitModeOverrides[id] ?? state.settings.defaultCommitMode;
const syncBatchSharedMessage = () => { for (const id of state.modal.batchTargetIds ?? []) batchPerRepoMessages.value[id] = batchCommitSharedMsg.value; };
const trustAndContinue = (wtId: string | null) => wtId && runModalAction(async () => {
  await api.trustRepository(wtId, true); state.repositories = await api.listRepositories();
  if (state.modal.plan) state.modal.plan.trusted = true;
});
const pendingPushIsCurrent = (p: NonNullable<typeof state.modal.pushPending>) =>
  p === state.modal.pushPending && state.activeWorktreeId === p.worktreeId && state.viewGen === p.viewGen
  && (state.status?.branchHead ?? null) === p.branch;

const executePendingPush = () => runModalAction(async () => {
  const p = state.modal.pushPending;
  if (!p?.preview || !pendingPushIsCurrent(p)) throw new Error("工作区已切换，请重新打开推送预览");
  const preview = p.preview;
  const request = {
    kind: "push",
    worktreeId: p.worktreeId,
    remote: preview.remote,
    localBranch: preview.localBranch,
    setUpstream: p.setUpstream,
    forceWithLease: false,
    noVerify: Boolean(p.noVerify),
    expectedRemoteOid: preview.expectedRemoteOid,
    targetCommitOid: null,
  };
  const plan = await api.planRaw(request);
  if (!pendingPushIsCurrent(p) || plan.pushPreview?.headOid !== preview.headOid ||
      plan.pushPreview.remoteBranch !== preview.remoteBranch || plan.pushPreview.expectedRemoteOid !== preview.expectedRemoteOid ||
      plan.pushPreview.endpointId !== preview.endpointId) {
    throw new Error("推送来源或目标已变化，请重新打开推送预览后再推送");
  }
  state.modal.plan = plan;
  state.modal.planRequest = request;
  await confirmAndExecutePlan(plan.planId);
});
const retryPendingPushPreview = () => runModalAction(async () => {
  const p = state.modal.pushPending;
  if (!p || !pendingPushIsCurrent(p)) throw new Error("工作区已切换，请重新打开推送预览");
  await openPushPreview();
});

const loadingResetPage = ref(false);
const loadMoreReset = () => runModalAction(async () => {
  const preview = state.modal.resetPreview;
  const wt = state.activeWorktreeId;
  if (!wt || !preview || loadingResetPage.value) return;
  loadingResetPage.value = true;
  try {
    const page = await api.readResetPage(wt, preview.planId, preview.commitsToMove.length);
    if (state.modal.resetPreview !== preview || state.activeWorktreeId !== wt) return;
    if (page.length === 0) throw new Error("重置范围已变化，请重新预览");
    preview.commitsToMove.push(...page);
  } finally { loadingResetPage.value = false; }
});

const incompleteBatch = computed(() => state.modal.plan?.kind === "batchCommit" &&
  state.modal.plan.batchPreflight.some(item => item.status === "ready" && item.totalFiles !== item.previewFiles?.length));
const pendingPushLoading = ref(false);
const updatingPush = ref(false);
async function toggleForce(enabled: boolean) {
  if (updatingPush.value || state.modal.executing) return;
  const modal = state.modal;
  updatingPush.value = true;
  try {
    await openPushPreview(modal.plan?.pushPreview?.targetCommitOid ?? null, enabled, Boolean(modal.planRequest?.noVerify));
    if (state.modal === modal) modal.errorText = state.bannerError || "推送预览已失效，请关闭后重新预览。";
  }
  finally { updatingPush.value = false; }
}
async function togglePushNoVerify(enabled: boolean) {
  if (updatingPush.value || state.modal.executing) return;
  const modal = state.modal;
  updatingPush.value = true;
  try {
    await openPushPreview(modal.plan?.pushPreview?.targetCommitOid ?? null, Boolean(modal.planRequest?.forceWithLease), enabled);
    if (state.modal === modal) modal.errorText = state.bannerError || "推送预览已失效，请关闭后重新预览。";
  }
  finally { updatingPush.value = false; }
}
const confirmPendingPush = async () => {
  if (pendingPushLoading.value) return;
  pendingPushLoading.value = true;
  try { await executePendingPush(); }
  finally { pendingPushLoading.value = false; }
};

async function submitBatchWritePreview() {
  const ids = state.modal.batchTargetIds ?? [];
  if (ids.length === 0) return;
  if (state.modal.batchWriteMode === "checkout") {
    const branchName = batchBranchName.value.trim();
    if (!branchName) return;
    await openBatchWritePreview("checkout", ids, { branchName, createIfMissing: batchCreateIfMissing.value });
  } else if (state.modal.batchWriteMode === "commit") {
    const items: BatchCommitTarget[] = ids.map((id) => ({ worktreeId: id, mode: effectiveRepoMode(id), message: (batchPerRepoMessages.value[id] ?? batchCommitSharedMsg.value).trim() }));
    if (items.some((i) => !i.message)) { localModalError.value = "请为每个选中的仓库填写提交说明"; return; }
    await openBatchWritePreview("commit", ids, { items });
  }
}

async function refreshRemainingRecoveries() {
  if (!state.activeWorktreeId) return;
  const rem = await api.checkRecovery(state.activeWorktreeId);
  if (rem.length === 0) closeModal(); else state.modal.recoveries = rem;
}
const applyRecoveryRecord = (id: string) => runModalAction(async () => {
  if (!state.activeWorktreeId) return;
  state.bannerNotice = (await api.applyRecovery(state.activeWorktreeId, id)).reason;
  await refreshRemainingRecoveries(); await refreshActiveRepo();
});
const dismissRecoveryRecord = (id: string) => runModalAction(async () => { await api.dismissRecovery(id); await refreshRemainingRecoveries(); });
const reloadRemotes = async () => { if (state.activeWorktreeId) state.modal.remoteList = await api.listRemotes(state.activeWorktreeId); };
const submitActiveOp = (fn: (wtId: string) => Promise<void>, refresh = true) => runModalAction(async () => {
  if (!state.activeWorktreeId) return;
  await fn(state.activeWorktreeId); closeModal(); if (refresh) await refreshActiveRepo();
});
const submitInitOrClone = (isClone: boolean) => runModalAction(async () => {
  const rec = isClone ? await api.cloneRepository(cloneUrl.value.trim(), targetDir.value.trim()) : await api.initRepository(targetDir.value.trim());
  cloneUrl.value = targetDir.value = ""; closeModal();
  state.repositories = await api.listRepositories(); await focusRepository(rec.worktreeId);
});
const pastePatch = () => runModalAction(async () => { patchInputText.value = await navigator.clipboard.readText(); });
const pickTargetFolder = async () => { const p = await pickFolder("选择目标目录"); if (p) targetDir.value = p; };
</script>

<template>
  <UiDialog :title="modalTitle" :width="560" @close="closeModal">
    <div v-if="state.modal.reviewNote" class="warn-box" role="status">{{ state.modal.reviewNote }}</div>
    <div v-if="localModalError" class="err-box">{{ localModalError }}</div>

        <template v-if="state.modal.kind === 'operationPreview' && state.modal.plan">
          <div v-for="(w, i) in state.modal.plan.warnings" :key="i" class="warn-box">{{ w }}</div>
          <div v-if="!state.modal.plan.trusted" class="trust-box">
            <span class="note-row">
              <span>仓库尚未信任</span>
              <UiTooltip text="需要先信任仓库，才能执行写入或远端操作" side="top">
                <span class="info-dot" tabindex="0" aria-label="信任说明"><Icons name="info" :size="13" /></span>
              </UiTooltip>
            </span>
            <button class="btn btn-primary" @click="trustAndContinue(state.modal.plan.worktreeId)">信任此仓库</button>
          </div>
          <template v-if="state.modal.plan.commitPreview">
            <div class="row-wrap">
              <span>提交模式：<strong>{{ state.modal.plan.commitPreview.mode === "checkbox" ? "勾选模式（临时索引）" : "Git 索引区模式" }}</strong></span>
              <span v-if="state.modal.plan.commitPreview.amend" class="badge">{{ t("commit.amend") }}</span>
              <span v-if="state.modal.plan.commitPreview.noVerify" class="badge warn-badge">--no-verify</span>
            </div>
            <div v-if="state.repoUserIdentity && (state.repoUserIdentity.effectiveName || state.repoUserIdentity.effectiveEmail)" class="muted mono">
              提交作者：{{ state.repoUserIdentity.effectiveName || "?" }} &lt;{{ state.repoUserIdentity.effectiveEmail || "?" }}&gt;
            </div>
            <div class="preview-msg">{{ state.modal.plan.commitPreview.message }}</div>
            <div class="preview-list"><div v-for="file in state.modal.plan.commitPreview.previewFiles" :key="file.path" class="preview-row"><span class="mono">{{ file.path }}</span><span class="muted">{{ file.scope }}</span></div></div>
          </template>
          <template v-else-if="state.modal.plan.pushPreview">
            <div>远端：<span class="mono">{{ state.modal.plan.pushPreview.remote }}</span> · 分支：<span class="mono">{{ state.modal.plan.pushPreview.localBranch }} → {{ state.modal.plan.pushPreview.remoteBranch }}</span></div>
            <div class="mono">推送至 {{ (state.modal.plan.pushPreview.targetCommitOid ?? state.modal.plan.pushPreview.headOid).slice(0, 12) }} · 共 {{ state.modal.plan.pushPreview.outgoingCount }} 条
              <span v-if="state.modal.plan.pushPreview.outgoingCount > state.modal.plan.pushPreview.outgoingCommits.length">（仅列出最近 {{ state.modal.plan.pushPreview.outgoingCommits.length }} 条）</span>
            </div>
            <div v-if="state.modal.plan.pushPreview.expectedRemoteOid" class="muted mono">
              当前跟踪远端提交：{{ state.modal.plan.pushPreview.expectedRemoteOid.slice(0, 7) }}
              <template v-if="state.modal.plan.pushPreview.targetCommitOid"> · 本次推送上限：{{ state.modal.plan.pushPreview.targetCommitOid.slice(0, 7) }}</template>
            </div>
            <label v-if="state.modal.plan.pushPreview.canForceWithLease" class="inline-check">
              <input type="checkbox" :disabled="state.modal.executing || updatingPush" :checked="Boolean(state.modal.planRequest?.forceWithLease)" @change="toggleForce(($event.target as HTMLInputElement).checked)" />
              <span class="note-row">
                <span>受保护强制推送 (--force-with-lease)</span>
                <UiTooltip text="远端分支被他人推进时拒绝覆盖，避免丢失远端提交" side="top">
                  <span class="info-dot" tabindex="0" aria-label="受保护强制推送说明"><Icons name="info" :size="13" /></span>
                </UiTooltip>
              </span>
            </label>
            <label class="inline-check">
              <input type="checkbox" :disabled="state.modal.executing || updatingPush" :checked="Boolean(state.modal.planRequest?.noVerify)" @change="togglePushNoVerify(($event.target as HTMLInputElement).checked)" />
              <span class="note-row">
                <span>{{ t("push.noVerify") }}</span>
                <UiTooltip :text="t('push.noVerifyTooltip')" side="top">
                  <span class="info-dot" tabindex="0" :aria-label="t('push.noVerifyTooltip')"><Icons name="info" :size="13" /></span>
                </UiTooltip>
              </span>
            </label>
            <div class="preview-list">
              <div v-for="c in state.modal.plan.pushPreview.outgoingCommits" :key="c" class="preview-row mono">{{ c }}</div>
              <div v-if="state.modal.plan.pushPreview.outgoingCommits.length === 0" class="muted" style="padding:8px">没有检测到待推送提交，或将创建远端分支。</div>
            </div>
          </template>
          <p v-else-if="state.modal.plan.kind === 'updateFf'" class="note-row">
            <span>从上游获取更新并仅执行快进合并（<code>--ff-only</code>）</span>
            <UiTooltip text="若存在分叉或冲突，将保留现场并中止更新" side="top">
              <span class="info-dot" tabindex="0" aria-label="拉取更新说明"><Icons name="info" :size="13" /></span>
            </UiTooltip>
          </p>
          <div v-if="state.modal.errorText" class="err-box">
            <div>{{ state.modal.errorText }}</div>
            <div class="flex-row">
              <button v-if="state.modal.errorCode === 'MIXED_STAGED_CONFLICT'" class="btn" @click="closeModal(); switchCommitMode('stage', 'workspace')">切到索引区模式</button>
              <button v-if="state.modal.plan.kind === 'commit'" class="btn" @click="openCommitPreview(state.modal.plan.andPush)">重新读取并预览</button>
            </div>
          </div>
        </template>

        <template v-else-if="state.modal.kind === 'pushPending' && state.modal.pushPending">
          <div class="note-row">
            <span>本地提交已完成，可随时重试推送</span>
            <UiTooltip text="取消或推送失败都不会重复生成提交，稍后只会重试推送" side="top">
              <span class="info-dot" tabindex="0" aria-label="推送说明"><Icons name="info" :size="13" /></span>
            </UiTooltip>
          </div>
          <div v-if="state.modal.pushPending.pushError" class="err-box">{{ state.modal.pushPending.pushError }}</div>
          <template v-if="state.modal.pushPending.preview">
            <div>目标：<span class="mono">{{ state.modal.pushPending.preview.remote }} / {{ state.modal.pushPending.preview.remoteBranch }}</span></div>
            <label class="inline-check"><input v-model="state.modal.pushPending.setUpstream" type="checkbox" /><span>设置上游跟踪分支</span></label>
            <label class="inline-check"><input v-model="state.modal.pushPending.noVerify" type="checkbox" /><span>{{ t("push.noVerify") }}</span></label>
            <div>待推送共 {{ state.modal.pushPending.preview.outgoingCount }} 条，显示 {{ state.modal.pushPending.preview.outgoingCommits.length }} 条</div>
            <div class="preview-list"><div v-for="c in state.modal.pushPending.preview.outgoingCommits" :key="c" class="preview-row mono">{{ c }}</div></div>
          </template>
        </template>

        <template v-else-if="state.modal.kind === 'batchFetch' && state.modal.plan">
          <div v-for="(w, i) in state.modal.plan.warnings" :key="i" class="warn-box">{{ w }}</div>
          <div class="preview-list">
            <div v-if="incompleteBatch" class="err-box">文件清单不完整，请重新生成批量预览。</div>
            <div v-for="item in state.modal.batchRows ?? state.modal.plan.batchPreflight" :key="item.worktreeId" class="preview-row batch-pf-row">
              <div class="between-row">
                <div><strong>{{ item.displayName }}</strong><span class="mono muted"> ({{ item.branch }})</span></div>
                <div class="muted">
                  <template v-if="batchOutcomeMap.get(item.worktreeId)">{{ STATUS_LABELS[batchOutcomeMap.get(item.worktreeId)!.status] }} · {{ batchOutcomeMap.get(item.worktreeId)!.message }}</template>
                  <template v-else>{{ item.status === "ready" ? (item.remote ? `就绪 (${item.remote})` : "就绪") : `已跳过: ${item.reason ?? ""}` }}</template>
                  <button v-if="state.modal.plan.kind === 'batchCommit' && ['needsReview', 'unknown'].includes(batchOutcomeMap.get(item.worktreeId)?.status ?? '')"
                    class="btn" :disabled="state.modal.batchRunning" @click="focusRepository(item.worktreeId)">打开仓库核对</button>
                </div>
              </div>
              <div v-if="item.previewFiles?.length" class="batch-files">
                <span class="muted">提交范围 · 共 {{ item.totalFiles }} 个文件</span>
                <div v-for="path in item.previewFiles" :key="path" class="mono batch-path">{{ path }}</div>
              </div>
            </div>
          </div>
        </template>

        <template v-else-if="state.modal.kind === 'batchWrite'">
          <template v-if="state.modal.batchWriteMode === 'checkout'">
            <div class="muted">目标仓库：{{ batchTargetRepos.length }} 个</div>
            <label class="field"><span>目标分支名</span><input v-model="batchBranchName" class="input" placeholder="例如 main 或 release/0.2" @keyup.enter="submitBatchWritePreview" /></label>
            <label class="inline-check"><input v-model="batchCreateIfMissing" type="checkbox" /><span>若本地不存在则基于当前分支创建</span></label>
          </template>
          <template v-else>
            <label class="field"><span>统一提交说明</span><input v-model="batchCommitSharedMsg" class="input" placeholder="输入批量提交说明…" @input="syncBatchSharedMessage" /></label>
            <div class="preview-list">
              <div v-for="item in batchTargetRepos" :key="item.record.worktreeId" class="batch-commit-row">
                <div class="between-row"><strong>{{ item.record.displayName }}</strong><span class="badge">{{ effectiveRepoMode(item.record.worktreeId) === "checkbox" ? "勾选模式（整仓）" : "索引区模式" }}</span></div>
                <input v-model="batchPerRepoMessages[item.record.worktreeId]" class="input" placeholder="此仓库的提交说明…" />
              </div>
            </div>
          </template>
        </template>

        <template v-else-if="state.modal.kind === 'watchLimit'">
          <p>最多同时额外实时关注 2 个仓库。请选择要替换为快照的仓库：</p>
          <div class="preview-list">
            <div v-for="c in state.modal.watchCandidates" :key="c.worktreeId" class="preview-row">
              <span>{{ c.displayName }}</span>
              <button class="btn" @click="runModalAction(async () => { await api.setLiveWatch(state.modal.watchTargetId!, true, c.worktreeId); state.repositories = await api.listRepositories(); state.diagnostics = await api.getDiagnostics(); closeModal(); })">替换此仓库</button>
            </div>
          </div>
        </template>

        <template v-else-if="state.modal.kind === 'recovery'">
          <div v-for="[rec, diag] in state.modal.recoveries" :key="rec.id" class="recovery-item">
            <div><strong>新提交：</strong><span class="mono">{{ rec.newHead?.slice(0, 7) ?? "未生成" }}</span> · 路径：{{ rec.selectedPaths.join(", ") }}</div>
            <div class="muted">{{ diag.reason }}</div>
            <div class="flex-row">
              <button v-if="diag.canSyncIndex" class="btn btn-primary" @click="applyRecoveryRecord(rec.id)">安全补齐索引区同步</button>
              <button class="btn" @click="dismissRecoveryRecord(rec.id)">标记已复核</button>
            </div>
          </div>
        </template>

        <template v-else-if="state.modal.kind === 'newBranch'">
          <label class="field"><span>分支名称</span><input v-model="newBranchName" class="input" placeholder="例如 feature/fix-graph" @keyup.enter="newBranchName.trim() && submitActiveOp(async (wt) => { await persistDraftNow(); await api.createBranch(wt, newBranchName.trim(), state.modal.branchStartPoint ?? null, newBranchCheckout); newBranchName = ''; })" /></label>
          <div v-if="state.modal.branchStartPoint" class="muted mono">起点提交：{{ state.modal.branchStartPoint.slice(0, 7) }}</div>
          <label class="inline-check"><input v-model="newBranchCheckout" type="checkbox" /><span>创建后立即切换</span></label>
        </template>

        <template v-else-if="state.modal.kind === 'renameBranch'">
          <div class="muted mono">原分支：{{ state.modal.targetBranchName }}</div>
          <label class="field"><span>新分支名称</span><input v-model="renameNewName" class="input" /></label>
        </template>

        <template v-else-if="state.modal.kind === 'checkoutRemote'">
          <div class="muted mono">远程分支：{{ state.modal.targetBranchName }}</div>
          <label class="field"><span>新建本地跟踪分支名称</span><input v-model="localTrackName" class="input" /></label>
        </template>

        <template v-else-if="state.modal.kind === 'remotes'">
          <div class="preview-list">
            <div v-for="r in state.modal.remoteList" :key="r.name" class="preview-row">
              <div style="flex:1;min-width:0">
                <strong class="mono">{{ r.name }}</strong>
                <div v-if="editingRemoteName === r.name" class="flex-row" style="margin-top:6px">
                  <input v-model="editingRemoteUrl" class="input mono" style="flex:1" placeholder="输入新远端 URL…" />
                  <button class="btn btn-primary" :disabled="!editingRemoteUrl.trim()" @click="runModalAction(async () => { await api.setRemoteUrl(state.activeWorktreeId!, editingRemoteName!, editingRemoteUrl.trim()); editingRemoteName = null; await reloadRemotes(); })">保存</button>
                  <button class="btn" @click="editingRemoteName = null">取消</button>
                </div>
                <div v-else class="muted mono">{{ r.fetchUrl ?? r.pushUrl ?? "" }}</div>
              </div>
              <div v-if="editingRemoteName !== r.name" class="flex-row">
                <button class="btn" @click="editingRemoteName = r.name; editingRemoteUrl = r.fetchUrl ?? r.pushUrl ?? ''">修改 URL</button>
                <button class="btn btn-danger" @click="runModalAction(async () => { await api.removeRemote(state.activeWorktreeId!, r.name); await reloadRemotes(); })">移除</button>
              </div>
            </div>
            <div v-if="(state.modal.remoteList?.length ?? 0) === 0" class="muted" style="padding:10px">当前仓库尚未配置远端。</div>
          </div>
          <div class="flex-row">
            <input v-model="remoteName" class="input" placeholder="名称 (origin)" style="width:120px" />
            <input v-model="remoteUrl" class="input" placeholder="URL (https:// 或 ssh://)" style="flex:1" />
            <button class="btn btn-primary" :disabled="!remoteName.trim() || !remoteUrl.trim()" @click="runModalAction(async () => { await api.addRemote(state.activeWorktreeId!, remoteName.trim(), remoteUrl.trim()); remoteName = remoteUrl = ''; await reloadRemotes(); })">添加</button>
          </div>
        </template>

        <template v-else-if="state.modal.kind === 'initRepo' || state.modal.kind === 'cloneRepo'">
          <label v-if="state.modal.kind === 'cloneRepo'" class="field"><span>仓库 URL</span><input v-model="cloneUrl" class="input" placeholder="https:// 或 ssh:// 或本地路径" /></label>
          <label class="field"><span>目标目录</span><div class="flex-row"><input v-model="targetDir" class="input" style="flex:1" placeholder="选择本地目录…" /><button class="btn" @click="pickTargetFolder">浏览…</button></div></label>
        </template>

        <template v-else-if="state.modal.kind === 'stashSave'">
          <label class="field"><span>暂存说明（可选）</span><input v-model="stashMessage" class="input" placeholder="例如：WIP 重构前临时保存" /></label>
          <label class="inline-check"><input v-model="stashIncludeUntracked" type="checkbox" /><span>包含未跟踪文件 (-u)</span></label>
          <label v-if="(state.modal.targetPaths?.length ?? 0) > 0" class="inline-check"><input v-model="stashSelectedOnly" type="checkbox" /><span>仅暂存选中的 {{ state.modal.targetPaths?.length }} 个路径</span></label>
        </template>

        <template v-else-if="state.modal.kind === 'shelve'">
          <div class="muted note-row">
            <span>保存到应用内置搁置区（不写入 Git Stash）</span>
            <UiTooltip text="搁置后将恢复选中文件的工作区更改；数据保存在应用 SQLite 中" side="top">
              <span class="info-dot" tabindex="0" aria-label="搁置说明"><Icons name="info" :size="13" /></span>
            </UiTooltip>
          </div>
          <label class="field"><span>搁置名称</span><input v-model="shelfName" class="input" placeholder="例如 auth-cleanup" /></label>
          <div class="preview-list">
            <div v-for="p in state.modal.targetPaths ?? []" :key="p" class="preview-row mono">{{ p }}</div>
            <div v-if="(state.modal.targetPaths?.length ?? 0) === 0" class="muted" style="padding:8px">未选择任何路径</div>
          </div>
        </template>

        <template v-else-if="state.modal.kind === 'shelfPreview' && state.modal.shelfEntry">
          <div class="muted">涉及文件 ({{ state.modal.shelfEntry.filePaths.length }})：<span class="mono">{{ state.modal.shelfEntry.filePaths.join(", ") }}</span></div>
          <div v-if="state.modal.shelfEntry.untrackedFiles.length > 0" class="muted">包含 {{ state.modal.shelfEntry.untrackedFiles.length }} 个未跟踪文件快照</div>
          <template v-if="state.modal.shelfEntry.indexPatch"><strong>索引区</strong><pre class="mono preview-patch">{{ state.modal.shelfEntry.indexPatch }}</pre></template>
          <template v-if="state.modal.shelfEntry.patchText"><strong>工作区</strong><pre class="mono preview-patch">{{ state.modal.shelfEntry.patchText }}</pre></template>
        </template>

        <template v-else-if="state.modal.kind === 'createTag'">
          <div class="muted mono">目标提交：{{ state.modal.tagTargetOid ? state.modal.tagTargetOid.slice(0, 7) : "HEAD" }}</div>
          <label class="field"><span>标签名称</span><input v-model="tagName" class="input" placeholder="例如 v0.2.0" /></label>
          <label class="field"><span>附注说明（留空则创建轻量标签）</span><input v-model="tagMessage" class="input" placeholder="可选附注信息" /></label>
        </template>

        <template v-else-if="state.modal.kind === 'deleteBranch'">
          <div>确认删除本地分支 <strong class="mono">{{ state.modal.targetBranchName }}</strong>？</div>
          <label class="inline-check"><input v-model="deleteBranchForce" type="checkbox" /><span>强制删除未完全合并的分支 (-D)</span></label>
        </template>

        <template v-else-if="state.modal.kind === 'confirmRevert'">
          <div class="warn-box">警告：此操作将丢弃以下文件的工作区未提交修改（仅适用于已跟踪文件）。</div>
          <div class="preview-list"><div v-for="p in state.modal.targetPaths ?? []" :key="p" class="preview-row mono">{{ p }}</div></div>
        </template>

        <template v-else-if="state.modal.kind === 'resetPreview' && state.modal.resetPreview">
          <div>目标提交：<strong class="mono">{{ state.modal.resetPreview.targetShortOid }}</strong> · {{ state.modal.resetPreview.targetSubject }}</div>
          <div class="field">
            <span class="note-row">
              <span>重置模式</span>
              <UiTooltip text="Soft 保留索引区与工作区；Mixed 重置索引区并保留工作区；Hard 会覆盖已跟踪文件的未提交修改" side="top">
                <span class="info-dot" tabindex="0" aria-label="重置模式说明"><Icons name="info" :size="13" /></span>
              </UiTooltip>
            </span>
            <label v-for="[m, desc] in ([['soft', 'Soft · 仅移动分支指针'], ['mixed', 'Mixed（默认）· 重置索引区'], ['hard', 'Hard（危险）· 覆盖工作区修改']] as const)" :key="m" class="inline-check">
              <input v-model="resetMode" type="radio" :value="m" /><span>{{ desc }}</span>
            </label>
          </div>
          <div v-if="resetMode === 'hard' && state.modal.resetPreview.dirtyFileCount > 0" class="warn-box">警告：当前工作区有 {{ state.modal.resetPreview.dirtyFileCount }} 个已跟踪变更，将被硬重置 (Hard Reset) 永久覆盖！</div>
          <div class="muted">当前分支将移出 {{ state.modal.resetPreview.totalCommits }} 条提交，已显示 {{ state.modal.resetPreview.commitsToMove.length }} 条</div>
          <div class="preview-list">
            <div v-for="c in state.modal.resetPreview.commitsToMove" :key="c.oid" class="preview-row"><span class="mono">{{ c.shortOid }}</span><span>{{ c.subject }}</span></div>
            <button v-if="state.modal.resetPreview.commitsToMove.length < state.modal.resetPreview.totalCommits" class="btn" :disabled="loadingResetPage" @click="loadMoreReset">{{ loadingResetPage ? "正在加载…" : "加载更多提交" }}</button>
            <div v-if="state.modal.resetPreview.totalCommits === 0" class="muted" style="padding:8px">目标即为当前位置或跨分支指针移动</div>
          </div>
        </template>

        <template v-else-if="state.modal.kind === 'rewordCommit' && state.modal.rewordTarget">
          <label class="field"><span>新的提交说明</span><textarea v-model="rewordText" class="input" rows="4" /></label>
        </template>

        <template v-else-if="state.modal.kind === 'confirmClearStash'">
          <div class="warn-box">警告：此操作将执行 git stash clear，永久清除当前仓库全部 {{ state.stashes.length }} 条暂存记录。</div>
        </template>

        <template v-else-if="state.modal.kind === 'applyPatch' || state.modal.kind === 'importPatchShelf'">
          <label v-if="state.modal.kind === 'importPatchShelf'" class="field"><span>搁置名称</span><input v-model="importShelfName" class="input" placeholder="例如：评审建议补丁" /></label>
          <div class="between-row"><span>统一差异格式（Unified Diff）补丁内容</span><button class="btn" @click="pastePatch">从剪贴板粘贴</button></div>
          <textarea v-model="patchInputText" class="input mono" rows="9" placeholder="粘贴 unified diff (diff --git ...)" />
          <label v-if="state.modal.kind === 'applyPatch'" class="inline-check"><input v-model="patchThreeWay" type="checkbox" /><span>冲突时启用三路合并 (--3way)</span></label>
        </template>

        <template v-else-if="state.modal.kind === 'changelistModal'">
          <label class="field"><span>变更列表名称</span><input v-model="changelistInput" class="input" placeholder="例如：WIP / Refactor" /></label>
        </template>

        <template v-else-if="state.modal.kind === 'renameShelf'">
          <label class="field"><span>新的搁置名称</span><input v-model="renameShelfInput" class="input" placeholder="输入新名称…" /></label>
        </template>

      <template v-if="!['watchLimit', 'recovery'].includes(state.modal.kind)" #footer>
        <button class="btn" @click="closeModal">{{ state.modal.kind === "pushPending" ? "暂不推送" : ["batchFetch", "shelfPreview", "remotes"].includes(state.modal.kind) ? "关闭" : "取消" }}</button>

        <button v-if="state.modal.kind === 'operationPreview' && state.modal.plan" class="btn btn-primary" :disabled="updatingPush || state.modal.executing || !state.modal.plan.trusted || Boolean(state.modal.errorText)" @click="confirmAndExecutePlan(state.modal.plan.planId)">{{ state.modal.plan.kind === "commit" ? (state.modal.plan.andPush ? t("commit.action.confirmAndPush") : t("commit.action.confirm")) : "确认执行" }}</button>
        <template v-else-if="state.modal.kind === 'pushPending'">
          <button v-if="state.modal.pushPending?.preview" class="btn btn-primary" :disabled="pendingPushLoading || state.modal.executing" @click="confirmPendingPush">立即推送</button>
          <button v-else class="btn btn-primary" @click="retryPendingPushPreview">仅重试推送</button>
        </template>
        <template v-else-if="state.modal.kind === 'batchFetch' && state.modal.plan">
          <button v-if="state.modal.batchExecuted && state.modal.batchOutcomes?.some((o) => o.canRetry && o.status === 'failed')" class="btn" :disabled="state.modal.batchRunning" @click="retryFailedBatch">仅重试失败项</button>
          <button v-if="!state.modal.batchExecuted" class="btn btn-primary" :disabled="state.modal.batchRunning || incompleteBatch || !state.modal.plan.batchPreflight.some((i) => i.status === 'ready')" @click="confirmAndExecutePlan(state.modal.plan.planId)">{{ state.modal.batchRunning ? "执行中..." : batchConfirmLabel }}</button>
        </template>
        <button v-else-if="state.modal.kind === 'batchWrite'" class="btn btn-primary" :disabled="state.modal.batchWriteMode === 'checkout' && !batchBranchName.trim()" @click="submitBatchWritePreview">下一步：预检并预览</button>
        <button v-else-if="state.modal.kind === 'newBranch'" class="btn btn-primary" :disabled="!newBranchName.trim()" @click="submitActiveOp(async (wt) => { await persistDraftNow(); await api.createBranch(wt, newBranchName.trim(), state.modal.branchStartPoint ?? null, newBranchCheckout); newBranchName = ''; })">创建</button>
        <button v-else-if="state.modal.kind === 'renameBranch'" class="btn btn-primary" :disabled="!renameNewName.trim()" @click="submitActiveOp(async (wt) => { await persistDraftNow(); await api.renameBranch(wt, state.modal.targetBranchName!, renameNewName.trim()); })">确认重命名</button>
        <button v-else-if="state.modal.kind === 'checkoutRemote'" class="btn btn-primary" :disabled="!localTrackName.trim()" @click="submitActiveOp(async (wt) => { await persistDraftNow(); await api.checkoutRemoteBranch(wt, state.modal.targetBranchName!, localTrackName.trim()); })">检出并跟踪</button>
        <button v-else-if="state.modal.kind === 'initRepo' || state.modal.kind === 'cloneRepo'" class="btn btn-primary" :disabled="!targetDir.trim() || (state.modal.kind === 'cloneRepo' && !cloneUrl.trim())" @click="submitInitOrClone(state.modal.kind === 'cloneRepo')">{{ state.modal.kind === "cloneRepo" ? "克隆" : "初始化" }}</button>
        <button v-else-if="state.modal.kind === 'stashSave'" class="btn btn-primary" @click="submitActiveOp(async (wt) => { state.bannerNotice = await api.stashSave(wt, stashMessage.trim(), stashIncludeUntracked, stashSelectedOnly ? (state.modal.targetPaths ?? []) : []); state.leftSubTab = 'stash'; })">确认暂存</button>
        <button v-else-if="state.modal.kind === 'shelve'" class="btn btn-primary" :disabled="!shelfName.trim() || (state.modal.targetPaths?.length ?? 0) === 0" @click="submitActiveOp(async (wt) => { const e = await api.shelveChanges(wt, shelfName.trim(), state.modal.targetPaths ?? []); state.leftSubTab = 'shelf'; state.bannerNotice = `已搁置到 ${e.name}`; })">确认搁置</button>
        <template v-else-if="state.modal.kind === 'shelfPreview' && state.modal.shelfEntry">
          <button class="btn" @click="submitActiveOp(async (wt) => { state.bannerNotice = await api.unshelve(wt, state.modal.shelfEntry!.id, false); })">恢复并保留</button>
          <button class="btn btn-primary" @click="submitActiveOp(async (wt) => { state.bannerNotice = await api.unshelve(wt, state.modal.shelfEntry!.id, true); })">恢复并删除</button>
        </template>
        <button v-else-if="state.modal.kind === 'createTag'" class="btn btn-primary" :disabled="!tagName.trim()" @click="submitActiveOp(async (wt) => { const n = tagName.trim(); await api.createTag(wt, n, state.modal.tagTargetOid ?? null, tagMessage.trim() || null); state.bannerNotice = `已创建标签 ${n}`; })">创建标签</button>
        <button v-else-if="state.modal.kind === 'deleteBranch'" class="btn btn-danger" @click="submitActiveOp(async (wt) => { const b = state.modal.targetBranchName!; await api.deleteLocalBranch(wt, b, deleteBranchForce); state.bannerNotice = `已删除本地分支 ${b}`; })">确认删除</button>
        <button v-else-if="state.modal.kind === 'confirmRevert'" class="btn btn-danger" :disabled="(state.modal.targetPaths?.length ?? 0) === 0" @click="submitActiveOp(async (wt) => { const ps = [...(state.modal.targetPaths ?? [])]; await api.revertWorkingPaths(wt, ps); for (const p of ps) { delete state.checkedFiles[p]; delete state.checkedHunks[p]; delete state.checkedLines[p]; } state.bannerNotice = `已回滚 ${ps.length} 个文件的工作区改动`; })">确认回滚</button>
        <button v-else-if="state.modal.kind === 'resetPreview' && state.modal.resetPreview" class="btn btn-danger" @click="submitActiveOp(async (wt) => { state.bannerNotice = await api.resetToCommit(wt, state.modal.resetPreview!.planId, resetMode); })">执行重置 ({{ resetMode }})</button>
        <button v-else-if="state.modal.kind === 'rewordCommit' && state.modal.rewordTarget" class="btn btn-primary" :disabled="!rewordText.trim()" @click="submitActiveOp(async (wt) => { await handleGitOpResult(await api.rewordCommit(wt, state.modal.rewordTarget!.oid, rewordText.trim())); }, false)">保存提交说明</button>
        <button v-else-if="state.modal.kind === 'confirmClearStash'" class="btn btn-danger" @click="submitActiveOp(async (wt) => { await api.stashClear(wt); state.bannerNotice = '已清空全部暂存 (Stash)'; })">确认清空全部</button>
        <button v-else-if="state.modal.kind === 'applyPatch'" class="btn btn-primary" :disabled="!patchInputText.trim()" @click="submitActiveOp(async (wt) => { state.bannerNotice = (await api.applyPatchText(wt, patchInputText, patchThreeWay)) || '已应用补丁到工作区'; })">应用补丁</button>
        <button v-else-if="state.modal.kind === 'importPatchShelf'" class="btn btn-primary" :disabled="!patchInputText.trim()" @click="submitActiveOp(async (wt) => { const n = importShelfName.trim() || '导入补丁'; await api.importPatchToShelf(wt, n, patchInputText); state.shelves = await api.listShelves(wt); state.leftSubTab = 'shelf'; state.bannerNotice = `已导入补丁到搁置区: ${n}`; }, false)">导入到搁置区</button>
        <button v-else-if="state.modal.kind === 'changelistModal'" class="btn btn-primary" :disabled="!changelistInput.trim()" @click="submitActiveOp(async (wt) => { const n = changelistInput.trim(); const ren = state.modal.changelistAction === 'rename' && state.modal.changelistId; if (ren) await api.renameChangelist(wt, ren, n); else await api.createChangelist(wt, n); state.changelists = await api.listChangelists(wt); state.bannerNotice = ren ? `已重命名变更列表为 ${n}` : `已新建变更列表 ${n}`; }, false)">{{ state.modal.changelistAction === "rename" ? "保存名称" : "创建列表" }}</button>
        <button v-else-if="state.modal.kind === 'renameShelf'" class="btn btn-primary" :disabled="!renameShelfInput.trim()" @click="submitActiveOp(async (wt) => { const n = renameShelfInput.trim(); await api.renameShelf(wt, state.modal.targetShelfId!, n); state.shelves = await api.listShelves(wt); state.bannerNotice = `已重命名搁置项为 ${n}`; }, false)">保存</button>
      </template>
  </UiDialog>
</template>

<style scoped>
.preview-msg { padding: 8px; background: var(--bg-input); border: 1px solid var(--border-subtle); border-radius: 4px; white-space: pre-wrap; }
.recovery-item, .batch-commit-row { padding: 8px 10px; border-bottom: 1px solid var(--border-subtle); display: flex; flex-direction: column; gap: 6px; }
.recovery-item { border: 1px solid var(--border-strong); border-radius: 5px; }
.flex-row { display: flex; gap: 8px; align-items: center; }
.between-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.preview-patch { max-height: 280px; overflow: auto; margin: 0; padding: 8px; background: var(--bg-canvas); border: 1px solid var(--border-subtle); border-radius: 4px; font-size: 11.5px; white-space: pre; }
.batch-pf-row { flex-direction: column; align-items: stretch; gap: 4px; }
.batch-files { font-size: 12px; min-width: 0; }
.batch-path { white-space: pre-wrap; overflow-wrap: anywhere; padding: 2px 0; }
.row-wrap { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
.warn-badge { background: rgba(228, 173, 95, 0.14); border-color: rgba(228, 173, 95, 0.45); color: var(--status-warning); }
</style>
