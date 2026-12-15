<script setup lang="ts">
import { computed } from "vue";
import type { TreeEntry } from "../api/types";
import { closeDiffTab, loadTreeDirectory, openBlameTab, openFileHistoryTab, selectTreeBlob, type OpenTreeTab } from "../stores/appStore";

const props = defineProps<{ tab: OpenTreeTab }>();
const dirSegments = computed(() => props.tab.currentDir.split("/").map((s) => s.trim()).filter(Boolean));
const jumpToSegment = (idx: number) => void loadTreeDirectory(props.tab.id, idx < 0 ? "" : dirSegments.value.slice(0, idx + 1).join("/"));
const onEntryClick = (e: TreeEntry) => void (e.kind === "tree" ? loadTreeDirectory(props.tab.id, e.path) : selectTreeBlob(props.tab.id, e.path));
</script>

<template>
  <section class="tree-pane">
    <div class="tree-head">
      <div class="breadcrumbs">
        <span class="badge mono">{{ tab.label }}</span>
        <button class="crumb-btn mono" @click="jumpToSegment(-1)">根目录</button>
        <template v-for="(seg, i) in dirSegments" :key="`${i}:${seg}`">
          <span class="muted">/</span><button class="crumb-btn mono" @click="jumpToSegment(i)">{{ seg }}</button>
        </template>
      </div>
      <button class="btn btn-ghost" @click="closeDiffTab(tab.id)">关闭</button>
    </div>

    <div class="tree-body">
      <div class="tree-sidebar">
        <div v-if="tab.loading" class="placeholder">加载目录中…</div>
        <div v-else-if="tab.error" class="placeholder error">{{ tab.error }}</div>
        <template v-else>
          <div v-if="tab.currentDir" class="entry-row" @click="jumpToSegment(dirSegments.length - 2)">
            <span>..</span><span class="mono">返回上级</span>
          </div>
          <div v-for="entry in tab.entries" :key="entry.path" class="entry-row" :class="{ active: tab.selectedBlob?.path === entry.path }" @click="onEntryClick(entry)">
            <span>{{ entry.kind === "tree" ? "📁" : entry.kind === "commit" ? "📦" : "📄" }}</span>
            <span class="entry-name mono">{{ entry.name }}</span>
            <span v-if="entry.size !== null" class="muted mono">{{ entry.size }} B</span>
          </div>
          <div v-if="tab.entries.length === 0" class="placeholder">此目录为空</div>
        </template>
      </div>

      <div class="blob-viewer">
        <div v-if="tab.blobLoading" class="placeholder">读取文件内容中…</div>
        <template v-else-if="tab.selectedBlob">
          <div class="blob-head">
            <span class="mono strong">{{ tab.selectedBlob.path }}</span>
            <div class="blob-tools">
              <span class="muted">{{ (tab.selectedBlob.sizeBytes / 1024).toFixed(1) }} KiB</span>
              <button class="btn btn-ghost" @click="openFileHistoryTab(tab.selectedBlob.path)">文件历史</button>
              <button class="btn btn-ghost" @click="openBlameTab(tab.selectedBlob.path, tab.rev)">Blame</button>
            </div>
          </div>
          <div v-if="tab.selectedBlob.isBinary" class="placeholder">二进制文件，暂不内嵌文本预览</div>
          <div v-else-if="tab.selectedBlob.isTruncated" class="placeholder">
            文件过大或超过安全展示上限（已拦截整文件加载，体积 {{ (tab.selectedBlob.sizeBytes / 1024).toFixed(1) }} KiB）
          </div>
          <pre v-else class="blob-code mono">{{ tab.selectedBlob.content }}</pre>
        </template>
        <div v-else class="placeholder">点击左侧任意文件以查看该提交时刻的只读快照</div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.tree-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-canvas); min-width: 0; }
.tree-head, .blob-head { padding: 6px 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.breadcrumbs { display: flex; align-items: center; gap: 4px; flex-wrap: wrap; }
.crumb-btn { border: none; background: transparent; color: var(--accent); cursor: pointer; padding: 2px 4px; }
.crumb-btn:hover { text-decoration: underline; }
.tree-body { flex: 1; display: grid; grid-template-columns: 280px 1fr; min-height: 0; }
.tree-sidebar { border-right: 1px solid var(--border-subtle); overflow-y: auto; background: var(--bg-surface-alt); }
.entry-row { padding: 5px 10px; display: flex; align-items: center; gap: 6px; cursor: pointer; border-bottom: 1px solid var(--border-subtle); }
.entry-row:hover { background: var(--bg-hover); }
.entry-row.active { background: var(--bg-selected); color: var(--text-strong); }
.entry-name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.blob-viewer { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
.blob-tools { display: flex; align-items: center; gap: 6px; }
.blob-code { flex: 1; margin: 0; padding: 10px 12px; overflow: auto; font-size: 12px; line-height: 1.45; white-space: pre; user-select: text; }
</style>
