<script setup lang="ts">
import { computed, ref } from "vue";
import { api, pickFolder } from "../api/tauri";
import type { RepoOverviewItem } from "../api/types";
import {
  focusRepository, openBatchFetchPreview, openBatchWritePreview, setError, state, toggleLiveWatchWithPrompt,
} from "../stores/appStore";
import { shortcutHint } from "../composables/useShortcuts";
import { t } from "../i18n";
import Icons from "./Icons.vue";
import UiTooltip from "./ui/UiTooltip.vue";

const previewWorktreeId = ref<string | null>(
  state.repositories.find((r) => r.isActive)?.record.worktreeId ?? state.repositories[0]?.record.worktreeId ?? null,
);
const previewItem = computed<RepoOverviewItem | null>(
  () => state.repositories.find((r) => r.record.worktreeId === previewWorktreeId.value) ?? state.repositories[0] ?? null,
);
const selectedBatchIds = computed(() =>
  state.repositories.map(r => r.record.worktreeId).filter(id => state.batchSelectedIds[id]),
);

const AVATAR_PALETTE = [
  ["#e08855", "#cf6352"],
  ["#c7952c", "#b87419"],
  ["#8ea352", "#6c9248"],
  ["#3b92b8", "#4d78d8"],
  ["#6183ec", "#7565d6"],
  ["#a871d1", "#8c57bf"],
  ["#389e8c", "#2d8391"],
];

function repoAvatarStyle(name: string) {
  let hash = 0;
  for (let i = 0; i < name.length; i += 1) hash = (hash * 31 + name.charCodeAt(i)) >>> 0;
  const [c1, c2] = AVATAR_PALETTE[hash % AVATAR_PALETTE.length];
  return { background: `linear-gradient(135deg, ${c1}, ${c2})` };
}

function selectAllBatch(checked: boolean) {
  for (const item of state.repositories) state.batchSelectedIds[item.record.worktreeId] = checked;
}

async function toggleFavorite(item: RepoOverviewItem) {
  try {
    await api.toggleFavorite(item.record.worktreeId, !item.record.isFavorite);
    state.repositories = await api.listRepositories();
  } catch (err) { setError(err); }
}

async function refreshSnapshot(item: RepoOverviewItem) {
  try {
    await api.refreshSnapshot(item.record.worktreeId, item.isActive);
    state.repositories = await api.listRepositories();
  } catch (err) { setError(err); }
}

const detailReads = new Map<string, symbol>();
async function toggleExpandOverview(item: RepoOverviewItem) {
  const id = item.record.worktreeId;
  if (state.expandedOverviewIds[id]) {
    state.expandedOverviewIds[id] = false;
    detailReads.delete(id);
    delete state.expandedOverviewDetails[id];
    return;
  }
  state.expandedOverviewIds[id] = true;
  const token = Symbol(id);
  detailReads.set(id, token);
  try {
    const result = await api.readSnapshotDetail(id);
    if (detailReads.get(id) === token && state.expandedOverviewIds[id]) state.expandedOverviewDetails[id] = result;
  } catch (err) {
    if (detailReads.get(id) === token) { state.expandedOverviewIds[id] = false; setError(err); }
  } finally {
    if (detailReads.get(id) === token) detailReads.delete(id);
  }
}

async function relocateMissingRepo(item: RepoOverviewItem) {
  const newPath = await pickFolder(`重新定位仓库：${item.record.displayName}`);
  if (!newPath) return;
  try {
    const relocated = await api.relocateRepository(item.record.worktreeId, newPath);
    previewWorktreeId.value = relocated.worktreeId;
    await api.refreshSnapshot(relocated.worktreeId, false);
    state.repositories = await api.listRepositories();
  } catch (err) { setError(err); }
}

const batchRefreshing = ref(false);
const batchRefreshProgress = ref("");

async function batchLocalRefresh() {
  if (batchRefreshing.value) return;
  const targets = selectedBatchIds.value.length > 0 ? selectedBatchIds.value : state.repositories.map((r) => r.record.worktreeId);
  if (targets.length === 0) return;
  batchRefreshing.value = true;
  let cursor = 0;
  let done = 0;
  const failed: string[] = [];
  batchRefreshProgress.value = `刷新中 0/${targets.length}...`;
  try {
    const worker = async () => {
      while (cursor < targets.length) {
        const id = targets[cursor++];
        try {
          const snapshot = await api.refreshSnapshot(id, false);
          if (!snapshot.available) failed.push(id);
        } catch { failed.push(id); }
        done += 1;
        batchRefreshProgress.value = `刷新中 ${done}/${targets.length}...`;
      }
    };
    await Promise.all([worker(), worker()]);
    if (failed.length) {
      state.batchSelectedIds = Object.fromEntries(failed.map(id => [id, true]));
      state.bannerError = `本地刷新失败 ${failed.length}/${targets.length}，已选中失败仓库，可单独重试`;
    } else state.bannerNotice = `已刷新 ${done} 个仓库`;
    state.repositories = await api.listRepositories();
  } catch (err) {
    setError(err);
  } finally {
    batchRefreshing.value = false;
    batchRefreshProgress.value = "";
  }
}

function reviewBatch(action: "checkout" | "commit" | "fetch" | "push") {
  const ids = selectedBatchIds.value;
  if (!ids.length) {
    state.bannerNotice = t("shortcuts.selectRepos");
    return;
  }
  if (action === "fetch") return openBatchFetchPreview(ids);
  if (action === "push") return openBatchWritePreview("push", ids, {});
  state.modal = { kind: "batchWrite", batchWriteMode: action, batchTargetIds: ids };
}

defineExpose({ batchLocalRefresh, reviewBatch });

function statusPillLabel(item: RepoOverviewItem): string {
  if (item.record.snapshot && !item.record.snapshot.available) return "不可用";
  if (item.isActive) return "当前";
  if (item.record.watchLive) return "实时关注";
  const ts = item.record.lastCheckedAt;
  return `快照 · ${ts ? new Date(ts * 1000).toLocaleTimeString() : "未知"}`;
}
</script>

<template>
  <div class="overview-shell">
    <aside class="ov-left island">
      <div class="ov-header"><span>工作区仓库 ({{ state.repositories.length }})</span></div>
      <div class="ov-left-list">
        <div
          v-for="item in state.repositories"
          :key="item.record.worktreeId"
          class="ov-left-row"
          :class="{ selected: previewItem?.record.worktreeId === item.record.worktreeId }"
          @click="previewWorktreeId = item.record.worktreeId"
        >
          <div class="ov-row-top">
            <span class="repo-cell">
              <span class="repo-avatar" :style="repoAvatarStyle(item.record.displayName)">{{ item.record.displayName.charAt(0).toUpperCase() }}</span>
              <span class="strong repo-name-cut">{{ item.record.displayName }}</span>
            </span>
            <span class="muted row-summary">{{ item.record.snapshot ? `修改 ${item.record.snapshot.changedCount} · 新增 ${item.record.snapshot.untrackedCount}` : "未检查" }}</span>
          </div>
          <div class="muted mono" style="padding-left:24px">{{ item.record.snapshot?.branchHead ?? "未知" }}</div>
        </div>
      </div>
    </aside>

    <section class="ov-center island">
      <div class="ov-toolbar">
        <div class="ov-tools-left">
          <span class="muted selected-count">已选 {{ selectedBatchIds.length }}</span>
          <UiTooltip text="批量本地刷新" :shortcut="shortcutHint('refresh')" side="bottom">
            <button class="icon-btn toolbar-icon" :disabled="batchRefreshing" aria-label="批量本地刷新" @click="batchLocalRefresh">
              <Icons name="refresh" :size="15" />
            </button>
          </UiTooltip>
          <UiTooltip :shortcut="shortcutHint('fetch')" :text="selectedBatchIds.length > 0 ? `批量获取所选 ${selectedBatchIds.length} 个仓库` : '批量获取（请先勾选仓库）'" side="bottom">
            <button class="icon-btn toolbar-icon primary" :disabled="selectedBatchIds.length === 0" aria-label="批量获取" @click="reviewBatch('fetch')">
              <Icons name="fetch" :size="15" />
            </button>
          </UiTooltip>
          <UiTooltip text="批量切换分支" :shortcut="shortcutHint('branchPicker')" side="bottom">
            <button class="icon-btn toolbar-icon" :disabled="selectedBatchIds.length === 0" aria-label="批量切换分支" @click="reviewBatch('checkout')">
              <Icons name="branch" :size="15" />
            </button>
          </UiTooltip>
          <UiTooltip text="批量提交" :shortcut="shortcutHint('focusCommit')" side="bottom">
            <button class="icon-btn toolbar-icon" :disabled="selectedBatchIds.length === 0" aria-label="批量提交" @click="reviewBatch('commit')">
              <Icons name="commit" :size="15" />
            </button>
          </UiTooltip>
          <UiTooltip text="批量推送" :shortcut="shortcutHint('pushPreview')" side="bottom">
            <button class="icon-btn toolbar-icon" :disabled="selectedBatchIds.length === 0" aria-label="批量推送" @click="reviewBatch('push')">
              <Icons name="push" :size="15" />
            </button>
          </UiTooltip>
          <span v-if="batchRefreshing" class="muted">{{ batchRefreshProgress || "刷新中…" }}</span>
        </div>
        <button v-if="state.activeWorktreeId" class="btn" @click="state.viewMode = 'single'">返回当前仓库</button>
      </div>

      <div class="ov-table-wrap">
        <table class="ov-table">
          <thead>
            <tr>
              <th style="width: 32px">
                <input
                  type="checkbox"
                  aria-label="全选仓库"
                  :checked="selectedBatchIds.length === state.repositories.length && state.repositories.length > 0"
                  :indeterminate="selectedBatchIds.length > 0 && selectedBatchIds.length < state.repositories.length"
                  @change="selectAllBatch(($event.target as HTMLInputElement).checked)"
                />
              </th>
              <th>仓库</th><th>状态</th><th>分支 / 上游</th><th>变更</th><th>最近提交</th><th>操作</th>
            </tr>
          </thead>
          <tbody>
            <template v-for="item in state.repositories" :key="item.record.worktreeId">
              <tr :class="{ activeRow: previewItem?.record.worktreeId === item.record.worktreeId }" @click="previewWorktreeId = item.record.worktreeId">
                <td><input v-model="state.batchSelectedIds[item.record.worktreeId]" type="checkbox" @click.stop /></td>
                <td>
                  <div class="repo-cell">
                    <button class="expand-btn" @click.stop="toggleExpandOverview(item)">
                      <Icons :name="state.expandedOverviewIds[item.record.worktreeId] ? 'chevron-down' : 'chevron-right'" :size="12" />
                    </button>
                    <span class="repo-avatar" :style="repoAvatarStyle(item.record.displayName)">{{ item.record.displayName.charAt(0).toUpperCase() }}</span>
                    <button class="repo-link" @click.stop="focusRepository(item.record.worktreeId)">{{ item.record.displayName }}</button>
                  </div>
                </td>
                <td>
                  <span class="badge" :class="{ 'pill-active': item.isActive, 'pill-live': !item.isActive && item.record.watchLive, 'pill-error': item.record.snapshot && !item.record.snapshot.available }">
                    {{ statusPillLabel(item) }}
                  </span>
                </td>
                <td class="mono">
                  {{ item.record.snapshot?.branchHead ?? "未知" }}
                  <span v-if="item.record.snapshot && (item.record.snapshot.ahead > 0 || item.record.snapshot.behind > 0)" class="ab">
                    ↑{{ item.record.snapshot.ahead }} ↓{{ item.record.snapshot.behind }}
                  </span>
                </td>
                <td>
                  <template v-if="item.record.snapshot">修改 {{ item.record.snapshot.changedCount }} · 新增 {{ item.record.snapshot.untrackedCount }}</template>
                  <span v-else class="muted">未知</span>
                </td>
                <td class="subject-cell">
                  <span v-if="item.record.snapshot?.lastCommitOid" class="mono muted">{{ item.record.snapshot.lastCommitOid.slice(0, 7) }}</span>
                  {{ item.record.snapshot?.lastCommitSubject ?? "" }}
                </td>
                <td @click.stop>
                  <div class="ops-row">
                    <button class="icon-btn sm hover-op" :class="{ pinned: item.record.isFavorite }" :title="item.record.isFavorite ? '取消收藏' : '收藏'" :aria-label="item.record.isFavorite ? '取消收藏' : '收藏'" @click="toggleFavorite(item)">
                      <Icons :name="item.record.isFavorite ? 'star-filled' : 'star'" :size="14" />
                    </button>
                    <button class="icon-btn sm hover-op" :class="{ watching: item.record.watchLive }" title="实时刷新（最多额外关注 2 个仓库）" aria-label="切换实时刷新" @click="toggleLiveWatchWithPrompt(item.record.worktreeId, !item.record.watchLive)">
                      <Icons name="eye" :size="14" />
                    </button>
                    <button class="icon-btn sm hover-op" title="刷新快照" aria-label="刷新快照" @click="refreshSnapshot(item)">
                      <Icons name="refresh" :size="14" />
                    </button>
                    <button v-if="item.record.snapshot && !item.record.snapshot.available" class="mini-action" @click="relocateMissingRepo(item)">重新定位…</button>
                  </div>
                </td>
              </tr>
              <tr v-if="state.expandedOverviewIds[item.record.worktreeId]" class="detail-expand-row">
                <td colspan="7">
                  <div v-if="state.expandedOverviewDetails[item.record.worktreeId]" class="expand-box">
                    <div class="expand-col">
                      <strong>变更清单 ({{ state.expandedOverviewDetails[item.record.worktreeId].status.entries.length }})</strong>
                      <div v-for="e in state.expandedOverviewDetails[item.record.worktreeId].status.entries.slice(0, 8)" :key="e.path" class="mono muted">{{ e.path }}</div>
                    </div>
                    <div class="expand-col">
                      <strong>最近提交</strong>
                      <div v-for="c in state.expandedOverviewDetails[item.record.worktreeId].recentCommits" :key="c.oid" class="muted">
                        <span class="mono">{{ c.shortOid }}</span> {{ c.subject }}
                      </div>
                    </div>
                  </div>
                  <div v-else class="muted">正在加载摘要详情…</div>
                </td>
              </tr>
            </template>
          </tbody>
        </table>
      </div>
    </section>

    <aside class="ov-right island">
      <div class="ov-header">仓库详情预览</div>
      <div v-if="previewItem" class="ov-detail-body">
        <div class="detail-head">
          <span class="repo-avatar lg" :style="repoAvatarStyle(previewItem.record.displayName)">{{ previewItem.record.displayName.charAt(0).toUpperCase() }}</span>
          <div class="detail-title">{{ previewItem.record.displayName }}</div>
        </div>
        <div class="mono muted path-wrap">{{ previewItem.record.path }}</div>
        <div class="detail-kv"><span class="muted">状态</span><span>{{ statusPillLabel(previewItem) }}</span></div>
        <div class="detail-kv"><span class="muted">信任</span><span>{{ previewItem.record.trusted ? "已信任" : "未信任（执行远端操作前需确认）" }}</span></div>
        <div v-if="previewItem.watchDegraded" class="degraded-msg">{{ previewItem.watchDegraded }}</div>
        <div v-if="previewItem.record.snapshot?.unavailableReason" class="degraded-msg">
          {{ previewItem.record.snapshot.unavailableReason }}
          <div><button class="btn" @click="relocateMissingRepo(previewItem)">重新定位仓库路径…</button></div>
        </div>
        <button class="btn btn-primary" @click="focusRepository(previewItem.record.worktreeId)">打开此仓库</button>
      </div>
    </aside>
  </div>
</template>

<style scoped>
.overview-shell {
  flex: 1;
  display: grid;
  grid-template-columns: minmax(220px, 22%) 1fr minmax(240px, 24%);
  gap: 6px;
  min-height: 0;
}

.ov-left,
.ov-right,
.ov-center {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}

.ov-header,
.ov-toolbar {
  height: 38px;
  padding: 0 12px;
  background: var(--bg-island);
  border-bottom: 1px solid var(--border-subtle);
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-weight: 600;
  flex-shrink: 0;
}

.ov-toolbar {
  height: auto;
  min-height: 38px;
  padding: 5px 12px;
  gap: 8px;
  flex-wrap: wrap;
}

.ov-tools-left {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-wrap: wrap;
  min-width: 0;
}

.selected-count { margin-right: 4px; white-space: nowrap; }

.toolbar-icon {
  width: 28px;
  height: 28px;
  border: 1px solid var(--border-control);
  border-radius: var(--control-radius);
}

.toolbar-icon.primary {
  background: var(--accent);
  border-color: var(--accent);
  color: #ffffff;
}

.toolbar-icon.primary:hover:not(:disabled) {
  background: var(--accent-hover);
  border-color: var(--accent-hover);
  color: #ffffff;
}

.ov-left-list {
  flex: 1;
  overflow-y: auto;
  padding: 4px;
}

.ov-left-row {
  padding: 7px 8px;
  border-radius: 6px;
  cursor: pointer;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.ov-left-row:hover {
  background: var(--bg-hover);
}

.ov-left-row.selected {
  background: var(--bg-selected);
  color: var(--text-strong);
}

.ov-row-top {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
}

.repo-cell {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
  overflow: hidden;
}

.repo-name-cut {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.row-summary {
  white-space: nowrap;
  flex-shrink: 0;
}

.repo-avatar {
  width: 18px;
  height: 18px;
  border-radius: 5px;
  color: #ffffff;
  font-size: 11px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}

.repo-avatar.lg {
  width: 28px;
  height: 28px;
  border-radius: 7px;
  font-size: 14px;
}

.ov-table-wrap {
  flex: 1;
  overflow: auto;
}

.ov-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12.5px;
}

.ov-table th,
.ov-table td {
  padding: 7px 10px;
  border-bottom: 1px solid var(--border-subtle);
  text-align: left;
  white-space: nowrap;
}

.ov-table th {
  background: var(--bg-surface);
  color: var(--text-muted);
  font-weight: 500;
  position: sticky;
  top: 0;
  z-index: 1;
}

.ov-table tbody tr:hover {
  background: var(--bg-hover);
}

.ov-table tr.activeRow {
  background: var(--bg-selected-muted);
}

.expand-btn {
  border: none;
  background: transparent;
  cursor: pointer;
  color: var(--icon-muted);
  padding: 2px;
  display: inline-flex;
  align-items: center;
}

.detail-expand-row td {
  background: var(--bg-surface);
  white-space: normal;
}

.expand-box {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
  padding: 6px 10px;
}

.expand-col {
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.repo-link {
  border: none;
  background: transparent;
  color: var(--accent-text);
  font-weight: 600;
  cursor: pointer;
  padding: 0;
}

.repo-link:hover {
  text-decoration: underline;
}

.pill-active {
  background: var(--tab-active-bg);
  border-color: var(--tab-active-border);
  color: var(--text-strong);
}

.pill-live {
  background: var(--badge-local-bg);
  color: var(--text-strong);
}

.pill-error {
  background: var(--status-danger-bg);
  border-color: var(--status-danger);
  color: var(--status-danger);
}

.ab {
  color: var(--accent-text);
  margin-left: 4px;
}

.subject-cell {
  max-width: 240px;
  overflow: hidden;
  text-overflow: ellipsis;
}

.ops-row {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 2px;
}

.icon-btn.sm {
  width: 24px;
  height: 24px;
  border-radius: 5px;
}

.hover-op {
  opacity: 0.45;
  transition: opacity 0.12s ease;
}

tr:hover .hover-op,
.hover-op.pinned,
.hover-op.watching {
  opacity: 1;
}

.watching {
  color: var(--status-added);
}

.ov-detail-body {
  padding: 14px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.detail-head {
  display: flex;
  align-items: center;
  gap: 10px;
}

.detail-title {
  font-size: 15px;
  font-weight: 600;
  color: var(--text-strong);
}

.detail-kv {
  display: flex;
  justify-content: space-between;
  font-size: 12.5px;
  padding: 4px 0;
  border-bottom: 1px solid var(--border-subtle);
}

.path-wrap {
  word-break: break-all;
}

.degraded-msg {
  padding: 8px 10px;
  border-radius: 6px;
  background: var(--status-danger-bg);
  border: 1px solid var(--status-danger);
  color: var(--status-danger);
  display: flex;
  flex-direction: column;
  gap: 6px;
}
</style>
