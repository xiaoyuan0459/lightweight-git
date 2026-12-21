<script setup lang="ts">
import { loadOperationLogs, state, t } from "../stores/appStore";
import Icons from "./Icons.vue";

const formatTs = (ts: number) => (ts ? new Date(ts * 1000).toLocaleTimeString() : "");
</script>

<template>
  <section class="console-drawer">
    <div class="console-head">
      <div class="head-title">
        <Icons name="console" :size="14" style="flex-shrink: 0" />
        <span class="strong" style="white-space: nowrap">操作日志控制台</span>
        <span class="muted subtitle-cut">{{ t("feedback.history") }}</span>
      </div>
      <div class="console-actions">
        <button class="mini-action" @click="state.modal = { kind: 'feedback' }">{{ t("feedback.title") }}</button>
        <button class="icon-btn sm" title="刷新日志" @click="loadOperationLogs"><Icons name="refresh" :size="13" /></button>
        <button class="icon-btn sm" title="关闭控制台" @click="state.consoleOpen = false"><Icons name="close" :size="13" /></button>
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
.console-drawer {
  height: 156px;
  background: var(--bg-island);
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
}

.console-head {
  height: 32px;
  padding: 0 10px;
  border-bottom: 1px solid var(--border-subtle);
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.head-title {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  flex: 1;
  overflow: hidden;
  white-space: nowrap;
}

.subtitle-cut {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}

.console-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.icon-btn.sm {
  width: 24px;
  height: 24px;
}

.console-body {
  flex: 1;
  overflow-y: auto;
  padding: 6px 12px;
  font-size: 11.5px;
  user-select: text;
}

.log-line {
  display: flex;
  gap: 10px;
  padding: 2px 0;
}

.action {
  color: var(--accent-text);
  min-width: 130px;
}

.ok {
  color: var(--status-added);
  min-width: 45px;
}

.fail {
  color: var(--status-danger);
  min-width: 45px;
}

.summary {
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
