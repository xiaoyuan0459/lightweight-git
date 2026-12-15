<script setup lang="ts">
import type { CommitRow } from "../api/types";
import { closeDiffTab, openDiffTab, selectCommit, type OpenBlockHistoryTab, type OpenHistoryTab } from "../stores/appStore";

const props = defineProps<{ tab: OpenHistoryTab | OpenBlockHistoryTab }>();

const formatTime = (ts: number) => (ts ? new Date(ts * 1000).toLocaleString() : "");

async function openCommitFileDiff(commit: CommitRow) {
  const baseName = props.tab.path.split("/").pop() ?? props.tab.path;
  await openDiffTab(
    `${baseName} (${commit.shortOid})`,
    { kind: "commitVsParent", commitOid: commit.oid, parentOid: commit.parents[0] ?? null, path: props.tab.path },
    "commitDetail",
  );
}
</script>

<template>
  <section class="history-pane">
    <div class="hist-head">
      <div class="hist-left">
        <span class="mono strong">{{ tab.path }}</span>
        <span v-if="tab.tabKind === 'blockHistory'" class="badge mono">L{{ tab.startLine }}–L{{ tab.endLine }}</span>
      </div>
      <div class="hist-right">
        <span class="muted">
          {{ tab.tabKind === "blockHistory" ? "选区历史 (-L)" : "文件历史 (--follow)" }} · 共 {{ tab.commits.length }} 条
        </span>
        <button class="btn btn-ghost" @click="closeDiffTab(tab.id)">关闭</button>
      </div>
    </div>

    <div v-if="tab.loading" class="placeholder">
      {{ tab.tabKind === "blockHistory" ? "加载选区行范围历史中…" : "加载文件历史中…" }}
    </div>
    <div v-else-if="tab.error" class="placeholder error">{{ tab.error }}</div>
    <div v-else-if="tab.commits.length === 0" class="placeholder">
      {{ tab.tabKind === "blockHistory" ? "此行范围没有匹配到演进提交" : "暂无文件历史提交" }}
    </div>
    <div v-else class="hist-table-wrap">
      <table class="hist-table">
        <thead>
          <tr><th>提交</th><th>说明</th><th>作者</th><th>时间</th></tr>
        </thead>
        <tbody>
          <tr v-for="c in tab.commits" :key="c.oid" @click="selectCommit(c.oid, 0)" @dblclick="openCommitFileDiff(c)">
            <td class="mono hash">{{ c.shortOid }}</td>
            <td>{{ c.subject }}</td>
            <td class="muted">{{ c.authorName }}</td>
            <td class="muted mono">{{ formatTime(c.committerTime) }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>

<style scoped>
.history-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-canvas); }
.hist-head { padding: 6px 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); display: flex; justify-content: space-between; align-items: center; gap: 8px; }
.hist-left, .hist-right { display: flex; align-items: center; gap: 8px; }
.hist-table-wrap { flex: 1; overflow: auto; }
.hist-table { width: 100%; border-collapse: collapse; }
.hist-table th, .hist-table td { padding: 5px 10px; border-bottom: 1px solid var(--border-subtle); text-align: left; }
.hist-table th { background: var(--bg-surface-alt); color: var(--text-muted); }
.hist-table tbody tr { cursor: pointer; }
.hist-table tbody tr:hover { background: var(--bg-hover); }
.hash { color: var(--accent); }
</style>
