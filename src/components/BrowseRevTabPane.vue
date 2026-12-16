<script setup lang="ts">
import { computed } from "vue";
import type { TreeEntry } from "../api/types";
import { closeDiffTab, loadTreeDirectory, openBlameTab, openFileHistoryTab, selectTreeBlob, type OpenTreeTab } from "../stores/appStore";
import FileIcon from "./FileIcon.vue";
import Icons from "./Icons.vue";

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
      <button class="icon-btn sm" title="关闭" @click="closeDiffTab(tab.id)"><Icons name="close" :size="14" /></button>
    </div>

    <div class="tree-body">
      <div class="tree-sidebar">
        <div v-if="tab.loading" class="placeholder">加载目录中…</div>
        <div v-else-if="tab.error" class="placeholder error">{{ tab.error }}</div>
        <template v-else>
          <div v-if="tab.currentDir" class="entry-row" @click="jumpToSegment(dirSegments.length - 2)">
            <Icons name="arrow-left" :size="13" /><span class="mono">返回上级</span>
          </div>
          <div v-for="entry in tab.entries" :key="entry.path" class="entry-row" :class="{ active: tab.selectedBlob?.path === entry.path }" @click="onEntryClick(entry)">
            <Icons v-if="entry.kind === 'tree'" name="folder" :size="15" />
            <Icons v-else-if="entry.kind === 'commit'" name="repo" :size="15" />
            <FileIcon v-else :path="entry.path" :size="15" />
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
            <div class="blob-title">
              <FileIcon :path="tab.selectedBlob.path" :size="15" style="flex-shrink: 0" />
              <span class="mono strong path-cut" :title="tab.selectedBlob.path">{{ tab.selectedBlob.path }}</span>
            </div>
            <div class="blob-tools">
              <span class="muted">{{ (tab.selectedBlob.sizeBytes / 1024).toFixed(1) }} KiB</span>
              <button class="mini-action" @click="openFileHistoryTab(tab.selectedBlob.path)">文件历史</button>
              <button class="mini-action" @click="openBlameTab(tab.selectedBlob.path, tab.rev)">Blame</button>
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
.tree-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-island); min-width: 0; }
.tree-head, .blob-head { height: 36px; padding: 0 10px; background: var(--bg-island); border-bottom: 1px solid var(--border-subtle); display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-shrink: 0; }
.icon-btn.sm { width: 24px; height: 24px; border-radius: 5px; }
.breadcrumbs { display: flex; align-items: center; gap: 5px; flex: 1; min-width: 0; overflow-x: auto; scrollbar-width: none; white-space: nowrap; }
.breadcrumbs::-webkit-scrollbar { display: none; }
.blob-title { display: flex; align-items: center; gap: 5px; flex: 1; min-width: 0; overflow: hidden; }
.path-cut { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
.crumb-btn { border: none; background: transparent; color: var(--accent-text); cursor: pointer; padding: 2px 4px; border-radius: 4px; white-space: nowrap; flex-shrink: 0; }
.crumb-btn:hover { background: var(--bg-hover); }
.tree-body { flex: 1; display: grid; grid-template-columns: minmax(180px, 280px) 1fr; min-height: 0; }
.tree-sidebar { border-right: 1px solid var(--border-subtle); overflow-y: auto; padding: 4px; background: var(--bg-surface); }
.entry-row { height: 24px; padding: 0 8px; border-radius: 5px; display: flex; align-items: center; gap: 6px; cursor: pointer; }
.entry-row:hover { background: var(--bg-hover); }
.entry-row.active { background: var(--bg-selected); color: var(--text-strong); }
.entry-name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12px; }
.blob-viewer { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
.blob-tools { display: flex; align-items: center; gap: 6px; flex-shrink: 0; white-space: nowrap; }
.blob-code { flex: 1; margin: 0; padding: 10px 12px; overflow: auto; font-size: 12px; line-height: 1.48; white-space: pre; user-select: text; }
</style>
