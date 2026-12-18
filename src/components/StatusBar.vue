<script setup lang="ts">
import { api } from "../api/tauri";
import { activeRepoItem, effectiveCommitMode, state, switchCommitMode } from "../stores/appStore";
import Icons from "./Icons.vue";
import UiTooltip from "./ui/UiTooltip.vue";

const cancelActive = () => state.activeTaskId && void api.cancelTask(state.activeTaskId);

async function copyRepoPath() {
  const repoPath = activeRepoItem.value?.record.path;
  if (!repoPath) return;
  try {
    await navigator.clipboard.writeText(repoPath);
    state.bannerNotice = "已复制仓库路径";
  } catch { /* clipboard unavailable */ }
}
</script>

<template>
  <footer class="statusbar">
    <div class="status-group status-left">
      <button
        v-if="activeRepoItem"
        type="button"
        class="status-widget mono path-text path-btn"
        :title="`${activeRepoItem.record.path}（点击复制）`"
        @click="copyRepoPath"
      >
        {{ activeRepoItem.record.path }}
      </button>
      <span v-else class="status-widget mono path-text">未打开仓库</span>
      <span v-if="state.activeTaskLabel" class="task-pill">
        <span class="pulse-dot" />
        <span>{{ state.activeTaskLabel }}</span>
        <button v-if="state.activeTaskId" class="cancel-link" @click="cancelActive">取消</button>
      </span>
      <span v-if="state.staleActiveSummary" class="stale-pill">工作区已变更，刷新中…</span>
    </div>

    <div class="status-group status-right">
      <span v-if="state.diagnostics" class="status-widget muted">
        仓库 {{ state.diagnostics.openRepoCount }} · 监听 {{ state.diagnostics.activeWatcherCount }}
      </span>
      <UiTooltip v-if="state.activeWorktreeId" text="点击切换当前仓库提交模式（勾选 / 暂存区）" side="top">
        <button
          class="status-widget widget-btn"
          aria-label="切换提交模式"
          @click="switchCommitMode(effectiveCommitMode === 'checkbox' ? 'stage' : 'checkbox', 'workspace')"
        >
          <span>提交模式：{{ effectiveCommitMode === "checkbox" ? "勾选" : "暂存区" }}</span>
        </button>
      </UiTooltip>
      <span class="status-widget muted">上次刷新：{{ state.lastRefreshLabel }}</span>
      <span v-if="state.status" class="status-widget branch-widget mono" :title="state.status.upstream ? `${state.status.branchHead} → ${state.status.upstream}` : state.status.branchHead">
        <Icons name="branch" :size="12" style="flex-shrink: 0" />
        <span class="branch-text">{{ state.status.branchHead }}<template v-if="state.status.upstream"> → {{ state.status.upstream }}</template></span>
      </span>
    </div>
  </footer>
</template>

<style scoped>
.statusbar {
  height: 26px;
  padding: 0 10px;
  background: var(--bg-window);
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
  flex-shrink: 0;
}

.status-group {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.status-left {
  flex: 1;
  min-width: 0;
  overflow: hidden;
}

.status-right {
  flex-shrink: 0;
}

.status-widget {
  height: 20px;
  padding: 0 6px;
  border-radius: 5px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--text-muted);
  white-space: nowrap;
  flex-shrink: 0;
}

.widget-btn {
  border: none;
  background: transparent;
  color: var(--text-primary);
  font-size: 11.5px;
  cursor: pointer;
  white-space: nowrap;
  flex-shrink: 0;
}

.widget-btn:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}

.path-text {
  min-width: 0;
  flex: 0 1 auto;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 420px;
}

.path-btn {
  border: none;
  background: transparent;
  cursor: pointer;
  text-align: left;
}

.path-btn:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}

.branch-widget {
  color: var(--text-primary);
  font-weight: 500;
  max-width: 240px;
  overflow: hidden;
}

.branch-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}

.task-pill {
  color: var(--accent-text);
  display: inline-flex;
  align-items: center;
  gap: 6px;
  white-space: nowrap;
  flex-shrink: 0;
}

.pulse-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--accent-text);
}

.cancel-link {
  border: none;
  background: transparent;
  color: var(--status-danger);
  cursor: pointer;
  padding: 0;
  text-decoration: underline;
  white-space: nowrap;
}

.stale-pill {
  color: var(--status-warning);
  white-space: nowrap;
  flex-shrink: 0;
}
</style>
