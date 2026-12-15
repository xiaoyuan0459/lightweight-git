<script setup lang="ts">
import { focusRepository, openRepositoryDialog, state } from "../stores/appStore";
import Icons from "./Icons.vue";
</script>

<template>
  <div class="empty-root">
    <div class="empty-card">
      <div class="empty-header">
        <Icons name="branch" :size="28" />
        <div>
          <h2>Rebased Lite</h2>
          <p class="subtitle">轻量独立 Git 客户端 · 保留 Rebased 工作流与双模式安全提交</p>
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
            <span class="strong">{{ item.record.displayName }}</span>
            <span class="mono muted path-cut">{{ item.record.path }}</span>
          </button>
        </div>
      </div>

      <div class="shortcut-hints">
        <span class="hint-chip"><kbd>Ctrl+K</kbd> 提交</span>
        <span class="hint-chip"><kbd>Ctrl+F</kbd> 搜索日志</span>
        <span class="hint-chip"><kbd>Ctrl+T</kbd> 更新</span>
        <span class="hint-chip"><kbd>Ctrl+Shift+K</kbd> 推送</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.empty-root { flex: 1; display: flex; align-items: center; justify-content: center; padding: 24px; }
.empty-card { width: 560px; max-width: 100%; background: var(--bg-surface); border: 1px solid var(--border-subtle); border-radius: 8px; padding: 24px; display: flex; flex-direction: column; gap: 18px; }
.empty-header { display: flex; align-items: center; gap: 14px; color: var(--text-strong); }
.empty-header h2 { margin: 0; font-size: 18px; }
.subtitle { margin: 4px 0 0; color: var(--text-muted); }
.actions-row { display: flex; flex-wrap: wrap; gap: 10px; }
.recent-list { display: flex; flex-direction: column; gap: 4px; }
.recent-item { display: flex; justify-content: space-between; gap: 12px; padding: 7px 10px; border-radius: 4px; border: 1px solid var(--border-subtle); background: var(--bg-surface-alt); cursor: pointer; text-align: left; }
.recent-item:hover { background: var(--bg-hover); }
.path-cut { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.shortcut-hints { display: flex; flex-wrap: wrap; gap: 8px; padding-top: 6px; border-top: 1px solid var(--border-subtle); }
.hint-chip { display: inline-flex; align-items: center; gap: 5px; font-size: 11.5px; color: var(--text-muted); }
.hint-chip kbd { padding: 1px 5px; border-radius: 3px; border: 1px solid var(--border-strong); background: var(--bg-surface-alt); color: var(--text-strong); font-family: var(--font-mono); font-size: 11px; }
</style>
