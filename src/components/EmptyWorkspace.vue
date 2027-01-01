<script setup lang="ts">
import { focusRepository, openRepositoryDialog, state } from "../stores/appStore";
import { shortcutHint, shortcutLabel } from "../composables/useShortcuts";
import Icons from "./Icons.vue";

function initialOf(name: string): string {
  return name.trim().charAt(0).toUpperCase() || "R";
}
</script>

<template>
  <div class="empty-root">
    <div class="empty-card island">
      <div class="empty-header">
        <Icons name="brand" :size="44" />
        <div>
          <h2>Lightweight Git</h2>
          <p class="subtitle">轻量 Git 客户端</p>
        </div>
      </div>

      <div v-if="!state.tauriAvailable" class="warn-box">
        当前在普通浏览器预览界面。请通过 <code>pnpm tauri dev</code> 启动完整桌面环境以访问本地 Git 仓库。
      </div>

      <div class="actions-row">
        <button class="btn btn-primary" :disabled="!state.tauriAvailable" @click="openRepositoryDialog">打开已有仓库…</button>
        <button class="btn" :disabled="!state.tauriAvailable" @click="state.modal = { kind: 'cloneRepo' }">克隆远程仓库…</button>
        <button class="btn" :disabled="!state.tauriAvailable" @click="state.modal = { kind: 'initRepo' }">初始化新仓库…</button>
      </div>

      <div v-if="state.repositories.length > 0">
        <div class="muted" style="margin-bottom: 6px;">最近打开的仓库</div>
        <div class="recent-list">
          <button v-for="item in state.repositories" :key="item.record.worktreeId" class="recent-item" @click="focusRepository(item.record.worktreeId)">
            <span class="recent-left">
              <span class="recent-avatar">{{ initialOf(item.record.displayName) }}</span>
              <span class="strong">{{ item.record.displayName }}</span>
            </span>
            <span class="mono muted path-cut">{{ item.record.path }}</span>
          </button>
        </div>
      </div>

      <div class="shortcut-hints">
        <span v-for="id in (['openRepository', 'cloneRepo', 'initRepo', 'shortcuts'] as const)" :key="id" class="hint-chip">
          <kbd>{{ shortcutHint(id) }}</kbd> {{ shortcutLabel(id) }}
        </span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.empty-root {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
}

.empty-card {
  width: 560px;
  max-width: 100%;
  padding: 28px;
  display: flex;
  flex-direction: column;
  gap: 20px;
}

.empty-header {
  display: flex;
  align-items: center;
  gap: 16px;
  color: var(--text-strong);
}

.empty-header h2 {
  margin: 0;
  font-size: 20px;
  font-weight: 600;
}

.subtitle {
  margin: 4px 0 0;
  color: var(--text-muted);
  font-size: 13px;
}

.actions-row {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.recent-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.recent-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 7px 10px;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--bg-surface);
  cursor: pointer;
  text-align: left;
}

.recent-item:hover {
  background: var(--bg-hover);
  border-color: var(--border-control);
}

.recent-left {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.recent-avatar {
  width: 20px;
  height: 20px;
  border-radius: 5px;
  background: var(--accent);
  color: #ffffff;
  font-size: 11px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}

.path-cut {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.shortcut-hints {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  padding-top: 10px;
  border-top: 1px solid var(--border-subtle);
}

.hint-chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 12px;
  color: var(--text-muted);
}

.hint-chip kbd {
  padding: 2px 6px;
  border-radius: 5px;
  border: 1px solid var(--border-control);
  background: var(--bg-surface);
  color: var(--text-strong);
  font-family: var(--font-mono);
  font-size: 11px;
}
</style>
