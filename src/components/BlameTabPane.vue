<script setup lang="ts">
import { selectCommit, state, type OpenBlameTab } from "../stores/appStore";

defineProps<{ tab: OpenBlameTab }>();

function formatDate(ts: number): string {
  if (!ts) return "";
  const d = new Date(ts * 1000);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

async function jumpToCommit(oid: string) {
  state.activeCenterTabId = "log";
  await selectCommit(oid, 0);
}
</script>

<template>
  <section class="blame-pane">
    <div class="blame-head">
      <span class="mono strong">{{ tab.path }}</span>
      <span class="muted">逐行追溯 (Blame) · 共 {{ tab.lines.length }} 行</span>
    </div>
    <div v-if="tab.loading" class="placeholder">加载 Blame 信息中…</div>
    <div v-else-if="tab.error" class="placeholder error">{{ tab.error }}</div>
    <div v-else class="blame-scroll">
      <table class="blame-table mono">
        <tbody>
          <tr v-for="line in tab.lines" :key="line.lineNo">
            <td class="b-meta" :title="line.summary">
              <button class="hash-link mono" @click="jumpToCommit(line.oid)">{{ line.shortOid }}</button>
              <span class="b-author">{{ line.author }}</span>
              <span class="muted">{{ formatDate(line.authorTime) }}</span>
            </td>
            <td class="ln">{{ line.lineNo }}</td>
            <td class="b-code">{{ line.text }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>

<style scoped>
.blame-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-canvas); }
.blame-head { padding: 6px 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); display: flex; justify-content: space-between; align-items: center; }
.blame-scroll { flex: 1; overflow: auto; user-select: text; }
.blame-table { width: 100%; border-collapse: collapse; font-size: 12px; line-height: 1.45; }
.b-meta { width: 250px; padding: 0 8px; background: var(--bg-surface-alt); border-right: 1px solid var(--border-subtle); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.hash-link { border: none; background: transparent; color: var(--accent); cursor: pointer; padding: 0 6px 0 0; }
.hash-link:hover { text-decoration: underline; }
.b-author { color: var(--text-primary); margin-right: 8px; }
.b-code { padding: 0 8px; white-space: pre; }
</style>
