<script setup lang="ts">
import { computed, ref } from "vue";
import { api, pickFolder } from "../api/tauri";
import type { RepoOverviewItem } from "../api/types";
import {
  focusRepository, openBatchFetchPreview, openBatchWritePreview, setError, state, toggleLiveWatchWithPrompt,
} from "../stores/appStore";
import Icons from "./Icons.vue";

const previewWorktreeId = ref<string | null>(
  state.repositories.find((r) => r.isActive)?.record.worktreeId ?? state.repositories[0]?.record.worktreeId ?? null,
);
const previewItem = computed<RepoOverviewItem | null>(
  () => state.repositories.find((r) => r.record.worktreeId === previewWorktreeId.value) ?? state.repositories[0] ?? null,
);
const selectedBatchIds = computed(() =>
  Object.entries(state.batchSelectedIds).filter(([, checked]) => checked).map(([id]) => id),
);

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

async function toggleExpandOverview(item: RepoOverviewItem) {
  const id = item.record.worktreeId;
  if (state.expandedOverviewIds[id]) {
    state.expandedOverviewIds[id] = false;
    delete state.expandedOverviewDetails[id];
    return;
  }
  state.expandedOverviewIds[id] = true;
  try { state.expandedOverviewDetails[id] = await api.readSnapshotDetail(id); } catch (err) { setError(err); }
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
  batchRefreshProgress.value = `刷新中 0/${targets.length}...`;
  try {
    const worker = async () => {
      while (cursor < targets.length) {
        const id = targets[cursor++];
        try { await api.refreshSnapshot(id, false); } catch { /* surfaced in snapshot status */ }
        done += 1;
        batchRefreshProgress.value = `刷新中 ${done}/${targets.length}...`;
      }
    };
    await Promise.all([worker(), worker()]);
    state.repositories = await api.listRepositories();
  } finally {
    batchRefreshing.value = false;
    batchRefreshProgress.value = "";
  }
}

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
    <aside class="ov-left">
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
            <span class="strong">{{ item.record.displayName }}</span>
            <span class="muted">{{ item.record.snapshot ? `${item.record.snapshot.changedCount} 改 / ${item.record.snapshot.untrackedCount} 新` : "未检查" }}</span>
          </div>
          <div class="muted mono">{{ item.record.snapshot?.branchHead ?? "未知" }}</div>
        </div>
      </div>
    </aside>

    <section class="ov-center">
      <div class="ov-toolbar">
        <div class="ov-tools-left">
          <button class="btn" @click="selectAllBatch(selectedBatchIds.length < state.repositories.length)">
            {{ selectedBatchIds.length === state.repositories.length ? "取消全选" : "全选" }}
          </button>
          <button class="btn" :disabled="batchRefreshing" @click="batchLocalRefresh">
            {{ batchRefreshing ? (batchRefreshProgress || "刷新中...") : "批量本地刷新" }}
          </button>
          <button class="btn btn-primary" :disabled="selectedBatchIds.length === 0" @click="openBatchFetchPreview(selectedBatchIds)">
            批量获取 (Fetch {{ selectedBatchIds.length }})
          </button>
          <button class="btn" :disabled="selectedBatchIds.length === 0" @click="state.modal = { kind: 'batchWrite', batchWriteMode: 'checkout', batchTargetIds: selectedBatchIds }">批量切分支</button>
          <button class="btn" :disabled="selectedBatchIds.length === 0" @click="state.modal = { kind: 'batchWrite', batchWriteMode: 'commit', batchTargetIds: selectedBatchIds }">批量提交</button>
          <button class="btn" :disabled="selectedBatchIds.length === 0" @click="openBatchWritePreview('push', selectedBatchIds, {})">批量推送</button>
        </div>
        <button v-if="state.activeWorktreeId" class="btn" @click="state.viewMode = 'single'">返回当前仓库</button>
      </div>

      <div class="ov-table-wrap">
        <table class="ov-table">
          <thead>
            <tr><th style="width: 30px" /><th>仓库</th><th>状态</th><th>分支 / 上游</th><th>变更</th><th>最近提交</th><th>操作</th></tr>
          </thead>
          <tbody>
            <template v-for="item in state.repositories" :key="item.record.worktreeId">
              <tr :class="{ activeRow: previewItem?.record.worktreeId === item.record.worktreeId }" @click="previewWorktreeId = item.record.worktreeId">
                <td><input v-model="state.batchSelectedIds[item.record.worktreeId]" type="checkbox" @click.stop /></td>
                <td>
                  <button class="expand-btn" @click.stop="toggleExpandOverview(item)">{{ state.expandedOverviewIds[item.record.worktreeId] ? "▾" : "▸" }}</button>
                  <button class="repo-link" @click.stop="focusRepository(item.record.worktreeId)">{{ item.record.displayName }}</button>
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
                  <template v-if="item.record.snapshot">{{ item.record.snapshot.changedCount }} 改 / {{ item.record.snapshot.untrackedCount }} 新</template>
                  <span v-else class="muted">未知</span>
                </td>
                <td class="subject-cell">
                  <span v-if="item.record.snapshot?.lastCommitOid" class="mono muted">{{ item.record.snapshot.lastCommitOid }}</span>
                  {{ item.record.snapshot?.lastCommitSubject ?? "" }}
                </td>
                <td class="ops-cell" @click.stop>
                  <button class="btn btn-ghost" :title="item.record.isFavorite ? '取消收藏' : '收藏'" @click="toggleFavorite(item)"><Icons name="star" :size="13" /></button>
                  <button class="btn btn-ghost" :class="{ watching: item.record.watchLive }" title="实时刷新（最多额外关注 2 个仓库）" @click="toggleLiveWatchWithPrompt(item.record.worktreeId, !item.record.watchLive)"><Icons name="eye" :size="13" /></button>
                  <button class="btn btn-ghost" title="读取当前快照" @click="refreshSnapshot(item)"><Icons name="refresh" :size="13" /></button>
                  <button v-if="item.record.snapshot && !item.record.snapshot.available" class="btn btn-ghost" @click="relocateMissingRepo(item)">重新定位…</button>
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
                  <div v-else class="muted">加载摘要详情中…</div>
                </td>
              </tr>
            </template>
          </tbody>
        </table>
      </div>
    </section>

    <aside class="ov-right">
      <div class="ov-header">仓库详情预览</div>
      <div v-if="previewItem" class="ov-detail-body">
        <div class="detail-title">{{ previewItem.record.displayName }}</div>
        <div class="mono muted path-wrap">{{ previewItem.record.path }}</div>
        <div>状态：{{ statusPillLabel(previewItem) }}</div>
        <div>信任：{{ previewItem.record.trusted ? "已信任" : "未信任（远端需确认）" }}</div>
        <div v-if="previewItem.watchDegraded" class="degraded-msg">{{ previewItem.watchDegraded }}</div>
        <div v-if="previewItem.record.snapshot?.unavailableReason" class="degraded-msg">
          {{ previewItem.record.snapshot.unavailableReason }}
          <div><button class="btn" @click="relocateMissingRepo(previewItem)">重新定位仓库路径…</button></div>
        </div>
        <button class="btn btn-primary" @click="focusRepository(previewItem.record.worktreeId)">聚焦并打开日志</button>
      </div>
    </aside>
  </div>
</template>

<style scoped>
.overview-shell { flex: 1; display: grid; grid-template-columns: 22% 55% 23%; min-height: 0; }
.ov-left, .ov-right { background: var(--bg-canvas); display: flex; flex-direction: column; min-width: 0; }
.ov-left { border-right: 1px solid var(--border-subtle); }
.ov-right { border-left: 1px solid var(--border-subtle); }
.ov-center { display: flex; flex-direction: column; min-width: 0; }
.ov-header, .ov-toolbar { height: 36px; padding: 0 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); display: flex; align-items: center; justify-content: space-between; font-weight: 600; }
.ov-tools-left { display: flex; align-items: center; gap: 8px; }
.ov-left-list { flex: 1; overflow-y: auto; }
.ov-left-row { padding: 7px 10px; border-bottom: 1px solid var(--border-subtle); cursor: pointer; }
.ov-left-row:hover { background: var(--bg-hover); }
.ov-left-row.selected { background: var(--bg-selected); }
.ov-row-top { display: flex; justify-content: space-between; }
.ov-table-wrap { flex: 1; overflow: auto; }
.ov-table { width: 100%; border-collapse: collapse; }
.ov-table th, .ov-table td { padding: 6px 8px; border-bottom: 1px solid var(--border-subtle); text-align: left; white-space: nowrap; }
.ov-table th { background: var(--bg-surface-alt); color: var(--text-muted); font-weight: 500; }
.ov-table tr:hover { background: var(--bg-hover); }
.ov-table tr.activeRow { background: var(--bg-selected-muted); }
.expand-btn { border: none; background: transparent; cursor: pointer; color: var(--text-muted); margin-right: 4px; }
.detail-expand-row td { background: var(--bg-surface-alt); white-space: normal; }
.expand-box { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; padding: 6px 10px; }
.expand-col { display: flex; flex-direction: column; gap: 3px; }
.repo-link { border: none; background: transparent; color: var(--accent); font-weight: 600; cursor: pointer; padding: 0; }
.repo-link:hover { text-decoration: underline; }
.pill-active { background: var(--badge-head-bg); color: var(--text-strong); }
.pill-live { background: var(--badge-local-bg); color: var(--text-strong); }
.pill-error { background: var(--status-deleted-bg); color: var(--status-deleted); }
.ab { color: var(--accent); margin-left: 4px; }
.subject-cell { max-width: 240px; overflow: hidden; text-overflow: ellipsis; }
.ops-cell { display: flex; gap: 4px; }
.watching { color: var(--status-added); }
.ov-detail-body { padding: 12px; display: flex; flex-direction: column; gap: 10px; }
.detail-title { font-size: 14px; font-weight: 600; color: var(--text-strong); }
.path-wrap { word-break: break-all; }
.degraded-msg { padding: 8px; border-radius: 4px; background: var(--status-deleted-bg); color: var(--status-deleted); display: flex; flex-direction: column; gap: 6px; }
</style>
