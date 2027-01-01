<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { useVirtualizer } from "@tanstack/vue-virtual";
import { ContextMenuContent, ContextMenuItem, ContextMenuPortal, ContextMenuRoot, ContextMenuTrigger } from "reka-ui";
import type { AffectedFile, DiffTarget } from "../api/types";
import {
  openBlameTab, openCombinedDiffTab, openDiffTab, openFileHistoryTab, selectCommit, state,
} from "../stores/appStore";
import { buildCompactFileTree, collectFolderKeys, type FlatTreeRow, flattenFileTree } from "../utils/fileTree";
import { shortcutHint } from "../composables/useShortcuts";
import { isPlainKey } from "../utils/shortcutKeys";
import { markOverlayDismissed } from "../utils/overlayGuard";
import FileIcon from "./FileIcon.vue";
import Icons from "./Icons.vue";
import UiTooltip from "./ui/UiTooltip.vue";

type DetailVirtualRow =
  | { kind: "root"; key: string; count: number }
  | { kind: "folder"; key: string; treeRow: FlatTreeRow<AffectedFile> }
  | { kind: "file"; key: string; treeRow: FlatTreeRow<AffectedFile>; item: AffectedFile };

const filesListRef = ref<HTMLDivElement | null>(null);
const selectedFilePath = ref<string | null>(null);
const groupByFolder = ref(true);
const collapsedFolders = ref<Record<string, boolean>>({});
const rootCollapsed = ref(false);
const showAllBranches = ref(false);
const ctxFile = ref<AffectedFile | null>(null);

const detail = computed(() => state.commitDetail);
const comparison = computed(() => state.comparison);
const displayedFiles = computed<AffectedFile[]>(() => comparison.value ? comparison.value.files : (detail.value?.files ?? []));
const ctxFileMap = computed(() => new Map(displayedFiles.value.map((f) => [f.path, f])));

watch(() => detail.value?.oid, () => {
  showAllBranches.value = false;
  selectedFilePath.value = null;
});

const treeNodes = computed(() =>
  buildCompactFileTree(displayedFiles.value, (f) => f.path, { compactMiddle: true, groupByFolder: groupByFolder.value }),
);
const flatRows = computed(() => flattenFileTree(treeNodes.value, collapsedFolders.value, "detail"));

const detailVirtualRows = computed<DetailVirtualRow[]>(() => {
  if (displayedFiles.value.length === 0) return [];
  const rows: DetailVirtualRow[] = [{ kind: "root", key: "detail:root", count: displayedFiles.value.length }];
  if (!rootCollapsed.value) {
    for (const row of flatRows.value) {
      if (row.kind === "folder") rows.push({ kind: "folder", key: `fld:${row.key}`, treeRow: row });
      else if (row.item) rows.push({ kind: "file", key: `file:${row.key}`, treeRow: row, item: row.item });
    }
  }
  return rows;
});

const detailVirtualizer = useVirtualizer(computed(() => ({
  count: detailVirtualRows.value.length,
  getScrollElement: () => filesListRef.value,
  estimateSize: () => 24,
  overscan: 12,
  getItemKey: (i: number) => detailVirtualRows.value[i]?.key ?? i,
})));

watch(() => [detail.value?.oid, comparison.value?.targetOid, comparison.value?.baseOid], () => {
  void nextTick(() => {
    if (filesListRef.value) filesListRef.value.scrollTop = 0;
    detailVirtualizer.value.measure();
  });
});

watch(detailVirtualRows, () => {
  void nextTick(() => detailVirtualizer.value.measure());
});

function expandAllFolders() {
  rootCollapsed.value = false;
  collapsedFolders.value = {};
}

function collapseAllFolders() {
  const next: Record<string, boolean> = {};
  for (const k of collectFolderKeys(treeNodes.value, "detail")) next[k] = true;
  collapsedFolders.value = next;
}

const activeParentOid = () => detail.value ? (detail.value.parents[detail.value.parentIndex] ?? detail.value.parents[0] ?? null) : null;

async function openSelectedOrFirstDiff() {
  const target = displayedFiles.value.find((f) => f.path === selectedFilePath.value) ?? displayedFiles.value[0];
  if (target) await openHistoricalDiff(target);
}

async function openSelectedOrFirstHistory() {
  const target = displayedFiles.value.find((f) => f.path === selectedFilePath.value) ?? displayedFiles.value[0];
  if (target) await openFileHistoryTab(target.path);
}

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

const fileBaseName = (p: string) => { const s = p.lastIndexOf("/"); return s >= 0 ? p.slice(s + 1) : p; };

function fileStatusClass(status: string): string {
  const s = status[0] ?? "M";
  if (s === "A" || s === "C") return "st-A";
  if (s === "D") return "st-D";
  return "st-M";
}

function openSelection(action: "openDiff" | "combinedDiff" | "fileHistory" | "blame") {
  if (action === "openDiff") return openSelectedOrFirstDiff();
  if (action === "combinedDiff") return openCommitCombinedDiff();
  if (action === "fileHistory") return openSelectedOrFirstHistory();
  const file = ctxFileMap.value.get(selectedFilePath.value ?? "") ?? displayedFiles.value[0];
  if (file) return openBlameTab(file.path, comparison.value?.targetOid ?? detail.value?.oid ?? null);
}

defineExpose({ openSelection });

function handleFileKeyDown(event: KeyboardEvent, file: AffectedFile, rowIndex: number) {
  if (!isPlainKey(event)) return;
  if (event.key === "Enter") { event.preventDefault(); void openHistoricalDiff(file); return; }
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    const delta = event.key === "ArrowDown" ? 1 : -1;
    const rows = detailVirtualRows.value;
    let nextIdx = -1;
    for (let i = rowIndex + delta; i >= 0 && i < rows.length; i += delta) {
      if (rows[i].kind === "file") { nextIdx = i; break; }
    }
    if (nextIdx >= 0) {
      event.preventDefault();
      const target = rows[nextIdx] as Extract<DetailVirtualRow, { kind: "file" }>;
      selectedFilePath.value = target.item.path;
      detailVirtualizer.value.scrollToIndex(nextIdx, { align: "auto" });
      void nextTick(() => {
        filesListRef.value?.querySelector<HTMLElement>(`[data-detail-idx="${nextIdx}"]`)?.focus();
      });
    }
  }
}

function onDetailContextCapture(event: MouseEvent) {
  const rowEl = (event.target as HTMLElement | null)?.closest<HTMLElement>(".file-item[data-ctx-path]");
  const path = rowEl?.dataset.ctxPath;
  const hit = path ? ctxFileMap.value.get(path) ?? null : null;
  if (!hit) {
    ctxFile.value = null;
    event.preventDefault();
    event.stopPropagation();
    return;
  }
  ctxFile.value = hit;
  selectedFilePath.value = hit.path;
}

async function copyText(text: string, notice: string) {
  await navigator.clipboard.writeText(text);
  state.bannerNotice = notice;
}

function formatMetaTime(ts: number): string {
  if (!ts) return "";
  const d = new Date(ts * 1000);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}/${d.getMonth() + 1}/${d.getDate()} ${p(d.getHours())}:${p(d.getMinutes())}`;
}
</script>

<template>
  <aside class="detail-pane">
    <!-- 38px Islands Header matching Center & Left headers -->
    <div class="island-header">
      <div class="tool-group">
        <UiTooltip text="查看差异" :shortcut="shortcutHint('openDiff')" side="bottom">
          <button class="icon-btn sm" :disabled="displayedFiles.length === 0" aria-label="查看差异" @click="openSelectedOrFirstDiff">
            <Icons name="diff" :size="14" />
          </button>
        </UiTooltip>
        <UiTooltip text="组合差异" :shortcut="shortcutHint('combinedDiff')" side="bottom">
          <button class="icon-btn sm" :disabled="displayedFiles.length === 0" aria-label="组合差异" @click="openCommitCombinedDiff">
            <Icons name="side-by-side" :size="14" />
          </button>
        </UiTooltip>
        <UiTooltip text="查看文件历史" :shortcut="shortcutHint('fileHistory')" side="bottom">
          <button class="icon-btn sm" :disabled="displayedFiles.length === 0" aria-label="查看文件历史" @click="openSelectedOrFirstHistory">
            <Icons name="history" :size="14" />
          </button>
        </UiTooltip>
        <UiTooltip :text="groupByFolder ? '切换平铺列表' : '按目录树分组'" side="bottom">
          <button class="icon-btn sm" :class="{ active: groupByFolder }" :aria-label="groupByFolder ? '切换平铺列表' : '按目录树分组'" @click="groupByFolder = !groupByFolder">
            <Icons name="tree" :size="14" />
          </button>
        </UiTooltip>
      </div>
      <div class="tool-group">
        <UiTooltip text="全部展开" side="bottom">
          <button class="icon-btn sm" :disabled="displayedFiles.length === 0" aria-label="全部展开" @click="expandAllFolders">
            <Icons name="expand-all" :size="14" />
          </button>
        </UiTooltip>
        <UiTooltip text="全部折叠" side="bottom">
          <button class="icon-btn sm" :disabled="displayedFiles.length === 0" aria-label="全部折叠" @click="collapseAllFolders">
            <Icons name="collapse-all" :size="14" />
          </button>
        </UiTooltip>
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

      <div class="ctx-guard" @contextmenu.capture="onDetailContextCapture">
        <ContextMenuRoot>
          <ContextMenuTrigger as-child>
            <div ref="filesListRef" class="files-list" role="tree">
              <div v-if="displayedFiles.length === 0" class="empty-files">无文件变化</div>
              <div v-else class="detail-vlist" :style="{ height: `${detailVirtualizer.getTotalSize()}px` }">
                <div
                  v-for="vItem in detailVirtualizer.getVirtualItems()"
                  :key="String(vItem.key)"
                  class="detail-vrow"
                  :style="{ transform: `translateY(${vItem.start}px)` }"
                >
                  <template v-if="detailVirtualRows[vItem.index]?.kind === 'root'">
                    <div
                      v-for="vrow in [detailVirtualRows[vItem.index] as Extract<DetailVirtualRow, { kind: 'root' }>]"
                      :key="vrow.key"
                      class="tree-row root-row"
                      @click="rootCollapsed = !rootCollapsed"
                    >
                      <Icons :name="rootCollapsed ? 'chevron-right' : 'chevron-down'" :size="12" class="chev-ico" />
                      <Icons name="folder" :size="15" class="folder-ico" />
                      <span class="root-label">{{ vrow.count }} 个文件</span>
                    </div>
                  </template>

                  <template v-else-if="detailVirtualRows[vItem.index]?.kind === 'folder'">
                    <div
                      v-for="vrow in [detailVirtualRows[vItem.index] as Extract<DetailVirtualRow, { kind: 'folder' }>]"
                      :key="vrow.key"
                      class="tree-row folder-row"
                      @click="collapsedFolders[vrow.treeRow.key] = !collapsedFolders[vrow.treeRow.key]"
                    >
                      <span v-for="lvl in vrow.treeRow.depth + 1" :key="lvl" class="indent-guide" />
                      <Icons :name="collapsedFolders[vrow.treeRow.key] ? 'chevron-right' : 'chevron-down'" :size="12" class="chev-ico" />
                      <Icons name="folder" :size="15" class="folder-ico" />
                      <span class="folder-name">{{ vrow.treeRow.name }}</span>
                      <span class="file-count">{{ vrow.treeRow.fileCount }} 个文件</span>
                    </div>
                  </template>

                  <template v-else-if="detailVirtualRows[vItem.index]?.kind === 'file'">
                    <div
                      v-for="vrow in [detailVirtualRows[vItem.index] as Extract<DetailVirtualRow, { kind: 'file' }>]"
                      :key="vrow.key"
                      :data-ctx-path="vrow.item.path"
                      :data-detail-idx="vItem.index"
                      class="tree-row file-item"
                      :class="{ selected: selectedFilePath === vrow.item.path }"
                      role="listitem"
                      tabindex="0"
                      @focus="selectedFilePath = vrow.item.path"
                      @click="selectedFilePath = vrow.item.path"
                      @dblclick="openHistoricalDiff(vrow.item)"
                      @keydown="handleFileKeyDown($event, vrow.item, vItem.index)"
                    >
                      <span v-for="lvl in vrow.treeRow.depth + 1" :key="lvl" class="indent-guide" />
                      <FileIcon :path="vrow.item.path" :size="15" class="file-ico" />
                      <span class="file-path" :class="fileStatusClass(vrow.item.status)" :title="vrow.item.path">{{ vrow.treeRow.name }}</span>
                      <span v-if="!groupByFolder && vrow.treeRow.parentFolder" class="file-dir">{{ vrow.treeRow.parentFolder }}</span>
                    </div>
                  </template>
                </div>
              </div>
            </div>
          </ContextMenuTrigger>

          <ContextMenuPortal>
            <ContextMenuContent
              v-if="ctxFile"
              class="ui-menu"
              :collision-padding="8"
              loop
              @escape-key-down="markOverlayDismissed()"
            >
              <ContextMenuItem class="ui-menu-item" @select="openHistoricalDiff(ctxFile)">查看差异<span class="ui-menu-shortcut">{{ shortcutHint('openDiff') }}</span></ContextMenuItem>
              <ContextMenuItem class="ui-menu-item" @select="openFileHistoryTab(ctxFile.path)">查看文件历史<span class="ui-menu-shortcut">{{ shortcutHint('fileHistory') }}</span></ContextMenuItem>
              <ContextMenuItem class="ui-menu-item" @select="openBlameTab(ctxFile.path, detail?.oid ?? null)">代码追溯 (Blame)<span class="ui-menu-shortcut">{{ shortcutHint('blame') }}</span></ContextMenuItem>
              <ContextMenuItem class="ui-menu-item" @select="copyText(ctxFile.path, `已复制路径 ${ctxFile.path}`)">复制相对路径</ContextMenuItem>
            </ContextMenuContent>
          </ContextMenuPortal>
        </ContextMenuRoot>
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
          <UiTooltip text="点击复制完整哈希" side="top">
            <button class="hash-btn mono" aria-label="复制完整哈希" @click="copyText(detail.oid, `已复制提交哈希 ${detail.oid.slice(0, 7)}`)">{{ detail.shortOid }}</button>
          </UiTooltip>
          <span class="meta-author">{{ detail.authorName }}</span>
          <span class="author-email">&lt;{{ detail.authorEmail }}&gt;</span>
          <span class="muted">于 {{ formatMetaTime(detail.authorTime || detail.committerTime) }}</span>
        </div>
        <div v-if="detail.committerTime && detail.committerTime !== detail.authorTime" class="meta-line muted">
          提交于 {{ formatMetaTime(detail.committerTime) }}
        </div>
        <div v-if="detail.parents.length > 0" class="meta-line muted">
          父提交：
          <UiTooltip v-for="p in detail.parents" :key="p" text="跳转到此父提交" side="top">
            <button class="hash-btn mono" @click="selectCommit(p, 0)">{{ p.slice(0, 7) }}</button>
          </UiTooltip>
        </div>
        <div v-if="detail.branches.length > 0" class="meta-line branches-line">
          <span class="muted">
            包含在 {{ detail.branches.length }} 个分支中：{{ (showAllBranches ? detail.branches : detail.branches.slice(0, 4)).join(", ") }}
          </span>
          <button v-if="detail.branches.length > 4" class="link-btn show-all-btn" @click="showAllBranches = !showAllBranches">
            {{ showAllBranches ? "收起" : "显示全部" }}
          </button>
        </div>
        <pre v-if="detail.body" class="meta-body">{{ detail.body }}</pre>
      </div>
    </template>

    <div v-else class="empty-files">选择一条提交以查看受影响文件和详情</div>
  </aside>
</template>

<style scoped>
.detail-pane {
  display: flex;
  flex-direction: column;
  height: 100%;
  background: var(--bg-island);
  min-width: 0;
  position: relative;
}

.island-header {
  height: 38px;
  padding: 0 8px;
  background: var(--bg-island);
  border-bottom: 1px solid var(--border-subtle);
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-shrink: 0;
}

.tool-group {
  display: flex;
  align-items: center;
  gap: 2px;
}

.icon-btn.sm {
  width: 24px;
  height: 24px;
  border-radius: 5px;
}

.parent-bar {
  padding: 5px 10px;
  background: var(--bg-surface);
  border-bottom: 1px solid var(--border-subtle);
  display: flex;
  align-items: center;
  gap: 6px;
}

.parent-select {
  flex: 1;
  height: 24px;
  padding: 1px 6px;
  font-size: 12px;
}

.ctx-guard {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.files-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 6px 0;
  position: relative;
}

.detail-vlist {
  position: relative;
  width: 100%;
}

.detail-vrow {
  position: absolute;
  top: 0;
  left: 0;
  width: 100%;
}

.tree-row {
  height: 24px;
  margin: 0 6px;
  padding: 0 6px;
  border-radius: var(--row-radius);
  display: flex;
  align-items: center;
  gap: 6px;
  cursor: pointer;
  min-width: 0;
}

.tree-row:hover {
  background: var(--bg-hover);
}

.tree-row.selected {
  background: var(--bg-selected);
  color: var(--text-strong);
}

.indent-guide {
  width: 12px;
  height: 24px;
  flex-shrink: 0;
  border-left: 1px solid var(--tree-guide);
  margin-left: 4px;
}

.chev-ico {
  color: var(--icon-muted);
  flex-shrink: 0;
}

.folder-ico {
  color: var(--icon-default);
  flex-shrink: 0;
}

.root-label {
  color: var(--text-muted);
  font-size: 12.5px;
  white-space: nowrap;
}

.folder-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-primary);
  font-size: 12.5px;
}

.file-count {
  color: var(--text-secondary);
  font-size: 11.5px;
  white-space: nowrap;
  flex-shrink: 0;
}

.file-ico {
  flex-shrink: 0;
}

.file-path {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12.5px;
}

.file-dir {
  color: var(--text-secondary);
  font-size: 11.5px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tree-row.selected .file-path,
.tree-row.selected .file-dir {
  color: var(--text-strong);
}

.st-A { color: var(--status-added); }
.st-D { color: var(--status-deleted); }
.st-M { color: var(--status-modified); }

.meta-box {
  border-top: 1px solid var(--border-subtle);
  background: var(--bg-island);
  padding: 12px 14px;
  max-height: 46%;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 5px;
  user-select: text;
}

.meta-subject {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-strong);
  word-break: break-word;
  margin-bottom: 2px;
}

.meta-line {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 5px;
  font-size: 12px;
  line-height: 1.45;
}

.meta-author {
  color: var(--text-primary);
}

.author-email {
  color: var(--accent-text);
}

.hash-btn {
  border: 1px solid var(--border-subtle);
  background: var(--bg-surface);
  border-radius: 4px;
  padding: 0 5px;
  font-size: 11.5px;
  cursor: pointer;
  color: var(--text-muted);
  white-space: nowrap;
  flex-shrink: 0;
}

.hash-btn:hover {
  border-color: var(--border-strong);
  color: var(--text-strong);
}

.branches-line {
  margin-top: 4px;
}

.show-all-btn {
  font-size: 12px;
}

.meta-body {
  margin: 6px 0 0;
  padding: 8px 10px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
  border-radius: 6px;
  white-space: pre-wrap;
  word-break: break-word;
  font-family: var(--font-sans);
  font-size: 12px;
  line-height: 1.48;
  color: var(--text-primary);
}

.empty-files {
  padding: 28px 16px;
  text-align: center;
  color: var(--text-muted);
  font-size: 12.5px;
}
</style>
