<script setup lang="ts">
import { t } from "../i18n/index";
import { dismissToast, pauseToastTimer, resumeToastTimer, toastState, type ToastKind } from "../stores/toast";
import Icons, { type IconName } from "./Icons.vue";

function iconFor(kind: ToastKind): IconName {
  if (kind === "success") return "check";
  if (kind === "warning" || kind === "error") return "alert";
  return "info";
}
</script>

<template>
  <div class="toast-host" aria-live="polite" aria-atomic="false">
    <div
      v-for="item in toastState.items"
      :key="item.id"
      class="toast-card"
      :class="`toast-${item.kind}`"
      :role="item.kind === 'error' || item.kind === 'warning' ? 'alert' : 'status'"
      @mouseenter="pauseToastTimer(item.id)"
      @mouseleave="resumeToastTimer(item.id)"
    >
      <span class="toast-icon">
        <Icons :name="iconFor(item.kind)" :size="14" />
      </span>
      <div class="toast-body">
        <div class="toast-title">{{ item.title }}</div>
        <div v-if="item.detail" class="toast-detail">{{ item.detail }}</div>
      </div>
      <button
        type="button"
        class="icon-btn toast-close"
        :aria-label="t('toast.closeLabel')"
        @click="dismissToast(item.id)"
      >
        <Icons name="close" :size="12" />
      </button>
    </div>
  </div>
</template>

<style scoped>
.toast-host {
  position: fixed;
  right: 16px;
  bottom: 34px;
  z-index: 160;
  display: flex;
  flex-direction: column;
  gap: 8px;
  width: min(360px, calc(100vw - 32px));
  pointer-events: none;
}

.toast-card {
  pointer-events: auto;
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: start;
  gap: 10px;
  padding: 10px 10px 10px 12px;
  border-radius: 9px;
  background: var(--bg-popup);
  border: 1px solid var(--border-popup);
  box-shadow: var(--shadow-popover);
  color: var(--text-primary);
}

.toast-icon {
  margin-top: 1px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}

.toast-info .toast-icon { color: var(--accent-text); }
.toast-success { border-color: color-mix(in srgb, var(--status-added) 45%, var(--border-popup)); }
.toast-success .toast-icon { color: var(--status-added); }
.toast-warning { border-color: color-mix(in srgb, var(--status-warning) 50%, var(--border-popup)); }
.toast-warning .toast-icon { color: var(--status-warning); }
.toast-error { border-color: color-mix(in srgb, var(--status-danger) 55%, var(--border-popup)); }
.toast-error .toast-icon { color: var(--status-danger); }

.toast-body {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.toast-title {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--text-strong);
  line-height: 1.35;
}

.toast-detail {
  font-size: 11.5px;
  color: var(--text-muted);
  line-height: 1.4;
  word-break: break-word;
}

.toast-close {
  width: 22px;
  height: 22px;
}
</style>
