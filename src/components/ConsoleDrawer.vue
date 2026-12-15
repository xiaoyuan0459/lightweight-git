<script setup lang="ts">
import { loadOperationLogs, state } from "../stores/appStore";

const formatTs = (ts: number) => (ts ? new Date(ts * 1000).toLocaleTimeString() : "");
</script>

<template>
  <section class="console-drawer">
    <div class="console-head">
      <span class="strong">操作日志控制台（已脱敏，不含正文或凭据）</span>
      <div class="console-actions">
        <button class="btn btn-ghost" @click="loadOperationLogs">刷新</button>
        <button class="btn btn-ghost" @click="state.consoleOpen = false">✕</button>
      </div>
    </div>
    <div class="console-body mono">
      <div v-for="log in state.operationLogs" :key="log.id" class="log-line">
        <span class="muted">[{{ formatTs(log.createdAt) }}]</span>
        <span class="action">{{ log.action }}</span>
        <span :class="log.status === 'ok' ? 'ok' : 'fail'">{{ log.status }}</span>
        <span class="summary">{{ log.summary }}</span>
      </div>
      <div v-if="state.operationLogs.length === 0" class="placeholder">暂无操作记录</div>
    </div>
  </section>
</template>

<style scoped>
.console-drawer { height: 150px; border-top: 1px solid var(--border-strong); background: var(--bg-surface); display: flex; flex-direction: column; flex-shrink: 0; }
.console-head { height: 28px; padding: 0 10px; border-bottom: 1px solid var(--border-subtle); display: flex; align-items: center; justify-content: space-between; }
.console-actions { display: flex; gap: 4px; }
.console-body { flex: 1; overflow-y: auto; padding: 6px 10px; font-size: 11.5px; user-select: text; }
.log-line { display: flex; gap: 10px; padding: 2px 0; }
.action { color: var(--accent); min-width: 130px; }
.ok { color: var(--status-added); min-width: 45px; }
.fail { color: var(--status-deleted); min-width: 45px; }
.summary { color: var(--text-primary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
