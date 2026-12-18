<script setup lang="ts">
import { closeDiffTab, selectCommit, state, type OpenBlameTab } from "../stores/appStore";
import FileIcon from "./FileIcon.vue";
import Icons from "./Icons.vue";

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
      <div class="head-left">
        <FileIcon :path="tab.path" :size="15" style="flex-shrink: 0" />
        <span class="mono strong path-cut" :title="tab.path">{{ tab.path }}</span>
      </div>
      <div class="head-right">
        <span class="muted">逐行追溯 (Blame) · 共 {{ tab.lines.length }} 行</span>
        <button class="icon-btn sm" title="关闭" @click="closeDiffTab(tab.id)"><Icons name="close" :size="14" /></button>
      </div>
    </div>
    <div v-if="tab.loading" class="placeholder">正在加载逐行追溯 (Blame)…</div>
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
.blame-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-island); min-width: 0; }
.blame-head { height: 36px; padding: 0 10px; background: var(--bg-island); border-bottom: 1px solid var(--border-subtle); display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-shrink: 0; }
.head-left { display: flex; align-items: center; gap: 7px; min-width: 0; flex: 1; overflow: hidden; }
.head-right { display: flex; align-items: center; gap: 7px; flex-shrink: 0; white-space: nowrap; }
.path-cut { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
.icon-btn.sm { width: 24px; height: 24px; border-radius: 5px; }
.blame-scroll { flex: 1; overflow: auto; user-select: text; }
.blame-table { width: 100%; border-collapse: collapse; font-size: 12px; line-height: 1.48; }
.blame-table tbody tr:hover { background: var(--bg-hover); }
.b-meta { width: 250px; padding: 0 8px; background: var(--bg-surface); border-right: 1px solid var(--border-subtle); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.hash-link { border: none; background: transparent; color: var(--accent-text); cursor: pointer; padding: 0 6px 0 0; }
.hash-link:hover { text-decoration: underline; }
.b-author { color: var(--text-primary); margin-right: 8px; }
.b-code { padding: 0 8px; white-space: pre; }
</style>
