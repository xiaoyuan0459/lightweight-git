<script setup lang="ts">
import { api } from "../api/tauri";
import { activeRepoItem, effectiveCommitMode, state, switchCommitMode } from "../stores/appStore";

const cancelActive = () => state.activeTaskId && void api.cancelTask(state.activeTaskId);
</script>

<template>
  <footer class="statusbar">
    <div class="status-group">
      <span class="mono path-text" :title="activeRepoItem?.record.path">{{ activeRepoItem ? activeRepoItem.record.path : "未打开仓库" }}</span>
      <span v-if="state.activeTaskLabel" class="task-pill">
        {{ state.activeTaskLabel }}
        <button v-if="state.activeTaskId" class="cancel-link" @click="cancelActive">取消</button>
      </span>
      <span v-if="state.staleActiveSummary" class="stale-pill">工作区文件已变更，刷新中…</span>
    </div>

    <div class="status-group">
      <span v-if="state.diagnostics" class="muted">仓库 {{ state.diagnostics.openRepoCount }} · 监听 {{ state.diagnostics.activeWatcherCount }}</span>
      <button v-if="state.activeWorktreeId" class="mode-pill" title="点击切换当前仓库提交模式（勾选 / 暂存区）" @click="switchCommitMode(effectiveCommitMode === 'checkbox' ? 'stage' : 'checkbox', 'workspace')">
        模式: {{ effectiveCommitMode === "checkbox" ? "勾选" : "暂存区" }}
      </button>
      <span class="muted">刷新: {{ state.lastRefreshLabel }}</span>
      <span v-if="state.status" class="mono strong">
        {{ state.status.branchHead }}<template v-if="state.status.upstream"> → {{ state.status.upstream }}</template>
      </span>
    </div>
  </footer>
</template>

<style scoped>
.statusbar { height: 24px; padding: 0 10px; background: var(--bg-surface); border-top: 1px solid var(--border-subtle); display: flex; align-items: center; justify-content: space-between; font-size: 11.5px; flex-shrink: 0; }
.status-group { display: flex; align-items: center; gap: 12px; min-width: 0; }
.path-text { color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 420px; }
.task-pill { color: var(--accent); display: inline-flex; align-items: center; gap: 6px; }
.cancel-link { border: none; background: transparent; color: var(--status-deleted); cursor: pointer; padding: 0; text-decoration: underline; }
.stale-pill { color: var(--status-untracked); }
.mode-pill { border: 1px solid var(--border-subtle); background: var(--bg-surface-alt); color: var(--text-strong); border-radius: 4px; padding: 1px 7px; font-size: 11px; cursor: pointer; }
.mode-pill:hover { background: var(--bg-hover); border-color: var(--border-strong); }
</style>
