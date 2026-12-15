<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import type { AffectedFile, DiffTarget } from "../api/types";
import {
  clampMenuPos, openBlameTab, openCombinedDiffTab, openDiffTab, openFileHistoryTab, selectCommit, state,
} from "../stores/appStore";
import Icons from "./Icons.vue";

const selectedFilePath = ref<string | null>(null);
const groupByFolder = ref(true);
const collapsedFolders = ref<Record<string, boolean>>({});
const contextMenu = ref<{ x: number; y: number; file: AffectedFile } | null>(null);

const onDocClick = () => { contextMenu.value = null; };
onMounted(() => window.addEventListener("click", onDocClick));
onUnmounted(() => window.removeEventListener("click", onDocClick));

const detail = computed(() => state.commitDetail);
const comparison = computed(() => state.comparison);
const displayedFiles = computed<AffectedFile[]>(() => comparison.value ? comparison.value.files : (detail.value?.files ?? []));

const groupedFiles = computed(() => {
  const list = displayedFiles.value;
  if (!groupByFolder.value) return [{ folder: "", files: list }];
  const map = new Map<string, AffectedFile[]>();
  for (const f of list) {
    const slash = f.path.lastIndexOf("/");
    const folder = slash > 0 ? f.path.slice(0, slash) : "";
    const arr = map.get(folder);
    if (arr) arr.push(f); else map.set(folder, [f]);
  }
  return Array.from(map.entries()).sort(([a], [b]) => a.localeCompare(b)).map(([folder, files]) => ({ folder, files }));
});

const fileBaseName = (p: string) => { const s = p.lastIndexOf("/"); return s >= 0 ? p.slice(s + 1) : p; };
const activeParentOid = () => detail.value ? (detail.value.parents[detail.value.parentIndex] ?? detail.value.parents[0] ?? null) : null;

async function openCommitCombinedDiff() {
  if (comparison.value) {
    const { baseOid, targetOid, baseLabel, targetLabel, files } = comparison.value;
    await openCombinedDiffTab(`${baseLabel}→${targetLabel}`, files.map((f): DiffTarget => ({ kind: "revisionRange", baseOid, targetOid, path: f.path })));
    return;
  }
  if (detail.value) {
    const parentOid = activeParentOid();
    await openCombinedDiffTab(`提交 ${detail.value.shortOid} 组合差异`, detail.value.files.map((f): DiffTarget => ({ kind: "commitVsParent", commitOid: detail.value!.oid, parentOid, path: f.path })));
  }
}

async function openHistoricalDiff(file: AffectedFile) {
  selectedFilePath.value = file.path;
  if (comparison.value) {
    await openDiffTab(`${fileBaseName(file.path)} (对比)`, { kind: "revisionRange", baseOid: comparison.value.baseOid, targetOid: comparison.value.targetOid, path: file.path }, "commitDetail");
    return;
  }
  if (!detail.value) return;
  await openDiffTab(`${fileBaseName(file.path)} (${detail.value.shortOid})`, { kind: "commitVsParent", commitOid: detail.value.oid, parentOid: activeParentOid(), path: file.path }, "commitDetail");
}

function handleFileKeyDown(event: KeyboardEvent, file: AffectedFile) {
  if (event.key === "Enter") { event.preventDefault(); void openHistoricalDiff(file); return; }
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    const cur = event.currentTarget as HTMLElement | null;
    const container = cur?.closest(".files-list");
    if (!cur || !container) return;
    const items = Array.from(container.querySelectorAll<HTMLElement>(".file-item[tabindex='0']"));
    const next = items[items.indexOf(cur) + (event.key === "ArrowDown" ? 1 : -1)];
    if (next) { event.preventDefault(); next.focus(); next.click(); }
  }
}

function openFileContext(event: MouseEvent, file: AffectedFile) {
  event.preventDefault();
  event.stopPropagation();
  selectedFilePath.value = file.path;
  contextMenu.value = { ...clampMenuPos(event.clientX, event.clientY, 175, 160), file };
}

async function copyText(text: string, notice: string) {
  await navigator.clipboard.writeText(text);
  state.bannerNotice = notice;
  contextMenu.value = null;
}
</script>

<template>
  <aside class="detail-pane">
    <div class="pane-header">
      <span class="strong">{{ comparison ? "版本比较文件" : "所选提交" }}</span>
      <div class="head-right">
        <button v-if="displayedFiles.length > 0" class="btn btn-ghost" title="组合查看所有受影响文件差异" @click="openCommitCombinedDiff">组合Diff</button>
        <button class="btn btn-ghost" :title="groupByFolder ? '切换平铺列表' : '按目录树分组'" @click="groupByFolder = !groupByFolder"><Icons name="tree" :size="13" /></button>
        <span class="muted mono">{{ displayedFiles.length }} 个文件</span>
      </div>
    </div>

    <div v-if="state.commitDetailLoading && !comparison" class="empty-files">加载提交详情中…</div>

    <template v-else-if="comparison || detail">
      <div v-if="!comparison && detail && detail.parents.length > 1" class="parent-bar">
        <span class="muted">对比基线：</span>
        <select :value="detail.parentIndex" class="input parent-select" @change="selectCommit(detail.oid, Number(($event.target as HTMLSelectElement).value))">
          <option v-for="(p, idx) in detail.parents" :key="p" :value="idx">父提交 #{{ idx + 1 }} ({{ p.slice(0, 7) }})</option>
        </select>
      </div>

      <div class="files-list" role="tree">
        <template v-for="grp in groupedFiles" :key="grp.folder">
          <div v-if="grp.folder" class="folder-row" @click="collapsedFolders[grp.folder] = !collapsedFolders[grp.folder]">
            <span>{{ collapsedFolders[grp.folder] ? "▸" : "▾" }}</span><Icons name="folder" :size="13" />
            <span>{{ grp.folder }}</span><span class="muted">({{ grp.files.length }})</span>
          </div>
          <template v-if="!collapsedFolders[grp.folder]">
            <div
              v-for="file in grp.files"
              :key="file.path"
              class="file-item"
              :class="{ selected: selectedFilePath === file.path, indent: Boolean(grp.folder) }"
              role="listitem"
              tabindex="0"
              @click="selectedFilePath = file.path"
              @dblclick="openHistoricalDiff(file)"
              @keydown="handleFileKeyDown($event, file)"
              @contextmenu="openFileContext($event, file)"
            >
              <span class="file-st" :class="`st-${file.status[0] ?? 'M'}`">{{ file.status }}</span>
              <Icons name="file" :size="13" />
              <span class="file-path" :title="file.path">{{ grp.folder ? fileBaseName(file.path) : file.path }}</span>
            </div>
          </template>
        </template>
        <div v-if="displayedFiles.length === 0" class="empty-files">无文件变化</div>
      </div>

      <div v-if="comparison" class="meta-box">
        <div class="meta-subject">{{ comparison.baseLabel }} → {{ comparison.targetLabel }}</div>
        <div class="meta-line muted">提交差异：{{ comparison.commits.length }} 个提交</div>
        <div class="meta-line muted">
          基线 <span class="mono">{{ comparison.baseOid.slice(0, 7) }}</span> · 目标 <span class="mono">{{ comparison.targetOid.slice(0, 7) }}</span>
        </div>
      </div>

      <div v-else-if="detail" class="meta-box">
        <div class="meta-subject">{{ detail.subject }}</div>
        <div class="meta-line">
          <button class="hash-btn mono" title="点击复制完整哈希" @click="copyText(detail.oid, `已复制提交哈希 ${detail.oid.slice(0, 7)}`)">{{ detail.shortOid }}</button>
          <span>{{ detail.authorName }} &lt;{{ detail.authorEmail }}&gt;</span>
        </div>
        <div class="meta-line muted">提交时间：{{ detail.committerTime ? new Date(detail.committerTime * 1000).toLocaleString() : "" }}</div>
        <div v-if="detail.parents.length > 0" class="meta-line muted">
          父提交：
          <button v-for="p in detail.parents" :key="p" class="hash-btn mono" title="跳转到此父提交" @click="selectCommit(p, 0)">{{ p.slice(0, 7) }}</button>
        </div>
        <div v-if="detail.branches.length > 0" class="meta-line muted">
          包含分支：{{ detail.branches.slice(0, 8).join(", ") }}<span v-if="detail.branches.length > 8">等 {{ detail.branches.length }} 个</span>
        </div>
        <pre v-if="detail.body" class="meta-body">{{ detail.body }}</pre>
      </div>
    </template>

    <div v-else class="empty-files">选择一条提交以查看受影响文件和详情</div>

    <div v-if="contextMenu" class="context-menu" :style="{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }" @click.stop>
      <button class="ctx-item" @click="openHistoricalDiff(contextMenu.file); contextMenu = null">打开 Diff</button>
      <button class="ctx-item" @click="openFileHistoryTab(contextMenu.file.path); contextMenu = null">查看文件历史</button>
      <button class="ctx-item" @click="openBlameTab(contextMenu.file.path, detail?.oid ?? null); contextMenu = null">查看 Blame</button>
      <button class="ctx-item" @click="copyText(contextMenu.file.path, `已复制路径 ${contextMenu.file.path}`)">复制相对路径</button>
    </div>
  </aside>
</template>

<style scoped>
.detail-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-canvas); min-width: 0; position: relative; }
.pane-header { height: 32px; padding: 0 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); display: flex; align-items: center; justify-content: space-between; flex-shrink: 0; }
.head-right { display: flex; align-items: center; gap: 6px; }
.parent-bar { padding: 5px 8px; background: var(--bg-surface-alt); border-bottom: 1px solid var(--border-subtle); display: flex; align-items: center; gap: 6px; }
.parent-select { flex: 1; padding: 2px 6px; }
.files-list { flex: 1; overflow-y: auto; padding: 4px 0; }
.folder-row { display: flex; align-items: center; gap: 5px; padding: 3px 10px; color: var(--text-muted); cursor: pointer; }
.folder-row:hover, .file-item:hover { background: var(--bg-hover); }
.file-item { display: flex; align-items: center; gap: 6px; padding: 3px 10px; cursor: pointer; }
.file-item.indent { padding-left: 24px; }
.file-item.selected { background: var(--bg-selected); color: var(--text-strong); }
.file-st { width: 18px; font-size: 11px; font-weight: 700; flex-shrink: 0; }
.st-A { color: var(--status-added); }
.st-D { color: var(--status-deleted); }
.st-M, .st-R { color: var(--status-modified); }
.file-path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.meta-box { border-top: 1px solid var(--border-subtle); background: var(--bg-surface); padding: 10px; max-height: 44%; overflow-y: auto; display: flex; flex-direction: column; gap: 4px; user-select: text; }
.meta-subject { font-weight: 600; color: var(--text-strong); word-break: break-word; }
.meta-line { display: flex; flex-wrap: wrap; gap: 6px; font-size: 11.5px; }
.hash-btn { border: 1px solid var(--border-subtle); background: var(--bg-surface-alt); border-radius: 3px; padding: 0 5px; cursor: pointer; color: var(--accent); }
.meta-body { margin: 6px 0 0; padding: 6px 8px; background: var(--bg-input); border: 1px solid var(--border-subtle); border-radius: 4px; white-space: pre-wrap; word-break: break-word; font-family: var(--font-sans); font-size: 12px; }
.empty-files { padding: 20px; text-align: center; color: var(--text-muted); }
</style>
