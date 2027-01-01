<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { useVirtualizer } from "@tanstack/vue-virtual";
import {
  ContextMenuContent, ContextMenuItem, ContextMenuPortal, ContextMenuRoot,
  ContextMenuSeparator, ContextMenuTrigger,
} from "reka-ui";
import { api } from "../api/tauri";
import type { DiffTarget, ShelfSummary, StashDetail, StashEntry } from "../api/types";
import {
  openCombinedDiffTab, openConflictTab, openDiffTab, quickShelveSilently,
  quickStashSilently, refreshActiveRepo, setError, state,
} from "../stores/appStore";
import { buildCompactFileTree, collectFolderKeys, flattenFileTree } from "../utils/fileTree";
import { isPlainKey } from "../utils/shortcutKeys";
import { markOverlayDismissed } from "../utils/overlayGuard";
import { formatStashDisplay } from "../utils/stashFormat";
import FileIcon from "./FileIcon.vue";
import Icons from "./Icons.vue";
import UiTooltip from "./ui/UiTooltip.vue";

interface PatchTreeFile {
  path: string;
  oldPath: string | null;
  status: string;
  isUntracked: boolean;
}

const props = defineProps<{
  mode: "stash" | "shelf";
  selectedOrActivePaths: () => string[];
}>();

const selectedStashOid = ref<string | null>(null);
const selectedShelfId = ref<string | null>(null);
const stashDetail = ref<StashDetail | null>(null);
const detailLoading = ref(false);
const detailError = ref<string | null>(null);
let detailSeq = 0;

const busy = ref(false);
const selectedFilePath = ref<string | null>(null);
const groupByFolder = ref(true);
const collapsedFolders = ref<Record<string, boolean>>({});
const patchTreeRef = ref<HTMLDivElement | null>(null);
const patchListRef = ref<HTMLDivElement | null>(null);

const ctxStash = ref<StashEntry | null>(null);
const ctxShelf = ref<ShelfSummary | null>(null);

const selectedStash = computed(() =>
  state.stashes.find((s) => s.oid === selectedStashOid.value) ?? null,
);
const selectedShelf = computed(() =>
  state.shelves.find((s) => s.id === selectedShelfId.value) ?? null,
);

watch(() => state.activeWorktreeId, () => {
  selectedStashOid.value = null;
  selectedShelfId.value = null;
  ctxStash.value = null;
  ctxShelf.value = null;
  stashDetail.value = null;
  detailError.value = null;
  selectedFilePath.value = null;
  collapsedFolders.value = {};
});

watch(
  [() => state.stashes, () => props.mode, () => state.activeWorktreeId],
  ([stashes]) => {
    if (stashes.length === 0) {
      selectedStashOid.value = null;
      stashDetail.value = null;
      return;
    }
    if (!selectedStashOid.value) {
      selectedStashOid.value = stashes[0].oid;
    }
  },
  { immediate: true },
);

watch(
  [() => state.shelves, () => props.mode, () => state.activeWorktreeId],
  ([shelves]) => {
    if (shelves.length === 0) {
      selectedShelfId.value = null;
      return;
    }
    if (!selectedShelfId.value || !shelves.some((s) => s.id === selectedShelfId.value)) {
      selectedShelfId.value = shelves[0].id;
    }
  },
  { immediate: true },
);

watch([selectedStashOid, selectedShelfId], () => {
  selectedFilePath.value = null;
});

watch(
  [() => props.mode, selectedStash, () => state.activeWorktreeId],
  async ([mode, entry, wtId]) => {
    detailSeq += 1;
    const seq = detailSeq;
    if (mode !== "stash" || !entry || !wtId) {
      detailLoading.value = false;
      detailError.value = null;
      stashDetail.value = null;
      return;
    }
    detailLoading.value = true;
    detailError.value = null;
    try {
      stashDetail.value = null;
      const detail = await api.readStashDetail(wtId, entry.reference);
      if (detail.oid !== entry.oid) throw new Error("暂存记录已变化，请刷新列表后重试");
      if (seq !== detailSeq || wtId !== state.activeWorktreeId) return;
      stashDetail.value = detail;
    } catch (err) {
      if (seq !== detailSeq || wtId !== state.activeWorktreeId) return;
      stashDetail.value = null;
      detailError.value = err instanceof Error ? err.message : String(err);
    } finally {
      if (seq === detailSeq) detailLoading.value = false;
    }
  },
  { immediate: true },
);

const displayedFiles = computed<PatchTreeFile[]>(() => {
  if (props.mode === "stash") {
    return stashDetail.value?.files ?? [];
  }
  return (selectedShelf.value?.filePaths ?? []).map((p) => ({
    path: p,
    oldPath: null,
    status: "M",
    isUntracked: false,
  }));
});

const treeNodes = computed(() =>
  buildCompactFileTree(displayedFiles.value, (f) => f.path, {
    compactMiddle: true,
    groupByFolder: groupByFolder.value,
  }),
);
const flatRows = computed(() => flattenFileTree(treeNodes.value, collapsedFolders.value, props.mode));

const treeVirtualizer = useVirtualizer(computed(() => ({
  count: flatRows.value.length,
  getScrollElement: () => patchTreeRef.value,
  estimateSize: () => 24,
  overscan: 12,
  getItemKey: (i: number) => flatRows.value[i]?.key ?? i,
})));

watch(flatRows, () => {
  void nextTick(() => treeVirtualizer.value.measure());
});

function expandAllFolders() {
  collapsedFolders.value = {};
}

function collapseAllFolders() {
  const next: Record<string, boolean> = {};
  for (const k of collectFolderKeys(treeNodes.value, props.mode)) next[k] = true;
  collapsedFolders.value = next;
}

function fileStatusClass(file: PatchTreeFile): string {
  if (file.isUntracked) return "st-untracked";
  const s = file.status[0] ?? "M";
  if (s === "A" || s === "C") return "st-added";
  if (s === "D") return "st-deleted";
  return "st-modified";
}

function stashFileTarget(detail: StashDetail, file: PatchTreeFile): DiffTarget {
  if (file.isUntracked && detail.untrackedOid) {
    return { kind: "commitVsParent", commitOid: detail.untrackedOid, parentOid: null, path: file.path };
  }
  return { kind: "commitVsParent", commitOid: detail.oid, parentOid: detail.baseOid, path: file.path };
}

async function openShelfPreview(shelfId: string) {
  if (!state.activeWorktreeId) return;
  try {
    const entry = await api.previewShelf(state.activeWorktreeId, shelfId);
    state.modal = { kind: "shelfPreview", shelfEntry: entry };
  } catch (err) {
    setError(err);
  }
}

async function openPatchFileDiff(file?: PatchTreeFile) {
  if (props.mode === "stash") {
    const detail = stashDetail.value;
    if (!detail) return;
    const chosen = file ?? displayedFiles.value.find((f) => f.path === selectedFilePath.value) ?? displayedFiles.value[0];
    if (!chosen) return;
    selectedFilePath.value = chosen.path;
    const base = chosen.path.split("/").pop() ?? chosen.path;
    await openDiffTab(`${base} (暂存)`, stashFileTarget(detail, chosen), "commitDetail");
  } else if (selectedShelf.value) {
    await openShelfPreview(selectedShelf.value.id);
  }
}

async function openStashCombinedDiffFor(entry?: StashEntry | null) {
  const wtId = state.activeWorktreeId;
  const targetEntry = entry ?? selectedStash.value;
  if (!wtId || !targetEntry) return;
  try {
    const detail =
      stashDetail.value?.oid === targetEntry.oid
        ? stashDetail.value
        : await api.readStashDetail(wtId, targetEntry.reference);
    if (detail.oid !== targetEntry.oid || wtId !== state.activeWorktreeId) throw new Error("暂存记录已变化，请刷新列表后重试");
    const display = formatStashDisplay(targetEntry);
    const targets = detail.files.map((f) => stashFileTarget(detail, f));
    await openCombinedDiffTab(`暂存 · ${display.title}`, targets);
  } catch (err) {
    setError(err);
  }
}

async function runStashApply(entry: StashEntry, pop: boolean) {
  const wtId = state.activeWorktreeId;
  if (!wtId || busy.value) return;
  busy.value = true;
  try {
    const apply = pop ? api.stashPop : api.stashApply;
    const out = await apply(wtId, entry.reference, entry.oid);
    if (wtId !== state.activeWorktreeId) return;
    if (!out.stashPreserved) selectedStashOid.value = null;
    await refreshActiveRepo();
    if (out.hadConflicts) {
      state.bannerError = out.summary;
      if (out.conflictedFiles.length > 0) await openConflictTab(out.conflictedFiles[0]);
    } else {
      state.bannerNotice = out.summary;
    }
  } catch (err) {
    setError(err);
  } finally {
    busy.value = false;
  }
}

async function dropStash(entry: StashEntry) {
  const wtId = state.activeWorktreeId;
  if (!wtId || busy.value) return;
  busy.value = true;
  try {
    await api.stashDrop(wtId, entry.reference, entry.oid);
    if (wtId !== state.activeWorktreeId) return;
    selectedStashOid.value = null;
    await refreshActiveRepo();
  } catch (err) {
    setError(err);
  } finally {
    busy.value = false;
  }
}

async function runUnshelve(shelfId: string, deleteAfter: boolean) {
  const wtId = state.activeWorktreeId;
  if (!wtId || busy.value) return;
  busy.value = true;
  try {
    state.bannerNotice = await api.unshelve(wtId, shelfId, deleteAfter);
    await refreshActiveRepo();
  } catch (err) {
    setError(err);
  } finally {
    busy.value = false;
  }
}

async function dropShelf(shelfId: string) {
  const wtId = state.activeWorktreeId;
  if (!wtId || busy.value) return;
  busy.value = true;
  try {
    await api.deleteShelf(wtId, shelfId);
    await refreshActiveRepo();
  } catch (err) {
    setError(err);
  } finally {
    busy.value = false;
  }
}

function onPatchContextCapture(event: MouseEvent) {
  if (props.mode === "stash") {
    const rowEl = (event.target as HTMLElement | null)?.closest<HTMLElement>("[data-patch-ref]");
    const refName = rowEl?.dataset.patchRef;
    const hit = refName ? state.stashes.find((s) => s.reference === refName) ?? null : null;
    ctxShelf.value = null;
    if (!hit) {
      ctxStash.value = null;
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    ctxStash.value = hit;
    selectedStashOid.value = hit.oid;
  } else {
    const rowEl = (event.target as HTMLElement | null)?.closest<HTMLElement>("[data-shelf-id]");
    const shelfId = rowEl?.dataset.shelfId;
    const hit = shelfId ? state.shelves.find((s) => s.id === shelfId) ?? null : null;
    ctxStash.value = null;
    if (!hit) {
      ctxShelf.value = null;
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    ctxShelf.value = hit;
    selectedShelfId.value = hit.id;
  }
}

function handlePatchKeyDown(event: KeyboardEvent, idx: number) {
  if (!isPlainKey(event)) return;
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    const delta = event.key === "ArrowDown" ? 1 : -1;
    if (props.mode === "stash") {
      const next = state.stashes[idx + delta];
      if (!next) return;
      event.preventDefault();
      selectedStashOid.value = next.oid;
      void nextTick(() => patchListRef.value?.querySelector<HTMLElement>(`[data-patch-idx="${idx + delta}"]`)?.focus());
    } else {
      const next = state.shelves[idx + delta];
      if (!next) return;
      event.preventDefault();
      selectedShelfId.value = next.id;
      void nextTick(() => patchListRef.value?.querySelector<HTMLElement>(`[data-patch-idx="${idx + delta}"]`)?.focus());
    }
  } else if (event.key === "Enter") {
    event.preventDefault();
    if (props.mode === "stash" && selectedStash.value) void openStashCombinedDiffFor(selectedStash.value);
    else if (props.mode === "shelf" && selectedShelf.value) void openShelfPreview(selectedShelf.value.id);
  }
}

function handleFileKeyDown(event: KeyboardEvent, file: PatchTreeFile, rowIndex: number) {
  if (!isPlainKey(event)) return;
  if (event.key === "Enter") {
    event.preventDefault();
    void openPatchFileDiff(file);
    return;
  }
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    const delta = event.key === "ArrowDown" ? 1 : -1;
    const rows = flatRows.value;
    let nextIdx = -1;
    for (let i = rowIndex + delta; i >= 0 && i < rows.length; i += delta) {
      if (rows[i].kind === "file" && rows[i].item) {
        nextIdx = i;
        break;
      }
    }
    if (nextIdx >= 0) {
      event.preventDefault();
      const target = rows[nextIdx].item!;
      selectedFilePath.value = target.path;
      treeVirtualizer.value.scrollToIndex(nextIdx, { align: "auto" });
      void nextTick(() => patchTreeRef.value?.querySelector<HTMLElement>(`[data-ptree-idx="${nextIdx}"]`)?.focus());
    }
  }
}
</script>

<template>
  <div class="saved-patches-pane">
    <div v-if="mode === 'stash'" class="changes-toolbar">
      <span class="muted toolbar-caption" title="Git 暂存 (refs/stash)">暂存 (Stash)</span>
      <div class="tool-group">
        <button class="mini-action" title="不填写说明，直接暂存所选改动" @click="quickStashSilently(selectedOrActivePaths())">快速暂存</button>
        <button class="mini-action primary-mini" @click="state.modal = { kind: 'stashSave', targetPaths: selectedOrActivePaths() }">+ 暂存</button>
        <button v-if="state.stashes.length > 0" class="mini-action danger-mini" @click="state.modal = { kind: 'confirmClearStash' }">清空</button>
      </div>
    </div>

    <div v-else class="changes-toolbar">
      <span class="muted toolbar-caption" title="内置搁置区 (Shelf)">搁置 (Shelf)</span>
      <div class="tool-group">
        <button class="mini-action" title="不填写名称，直接搁置所选改动" @click="quickShelveSilently(selectedOrActivePaths())">快速搁置</button>
        <button class="mini-action" @click="state.modal = { kind: 'importPatchShelf' }">导入…</button>
        <button class="mini-action primary-mini" @click="state.modal = { kind: 'shelve', targetPaths: selectedOrActivePaths() }">+ 搁置</button>
      </div>
    </div>

    <div v-if="mode === 'stash' && state.stashes.length === 0" class="empty-section">
      当前仓库没有暂存 (Stash) 记录
    </div>
    <div v-else-if="mode === 'shelf' && state.shelves.length === 0" class="empty-section">
      当前 Worktree 工作区没有搁置记录
    </div>

    <template v-else>
      <div class="ctx-guard patch-list-guard" @contextmenu.capture="onPatchContextCapture">
        <ContextMenuRoot>
          <ContextMenuTrigger as-child>
            <div ref="patchListRef" class="patch-list" role="listbox">
              <template v-if="mode === 'stash'">
                <div
                  v-for="(st, idx) in state.stashes"
                  :key="st.reference"
                  :data-patch-ref="st.reference"
                  :data-patch-idx="idx"
                  class="patch-row"
                  :class="{ selected: selectedStashOid === st.oid }"
                  role="option"
                  :aria-selected="selectedStashOid === st.oid"
                  tabindex="0"
                  :title="`${st.reference} · ${st.message}`"
                  @click="selectedStashOid = st.oid"
                  @dblclick="openStashCombinedDiffFor(st)"
                  @keydown="handlePatchKeyDown($event, idx)"
                >
                  <template v-for="disp in [formatStashDisplay(st)]" :key="st.reference">
                    <span class="patch-title" :class="{ unnamed: disp.isUnnamed }">{{ disp.title }}</span>
                    <span v-if="disp.branch" class="patch-branch-chip">
                      <Icons name="branch" :size="11" class="branch-ico" />
                      <span class="branch-name">{{ disp.branch }}</span>
                    </span>
                  </template>
                </div>
              </template>

              <template v-else>
                <div
                  v-for="(sh, idx) in state.shelves"
                  :key="sh.id"
                  :data-shelf-id="sh.id"
                  :data-patch-idx="idx"
                  class="patch-row"
                  :class="{ selected: selectedShelfId === sh.id }"
                  role="option"
                  :aria-selected="selectedShelfId === sh.id"
                  tabindex="0"
                  :title="`${sh.name} (${sh.filePaths.length} 个文件)`"
                  @click="selectedShelfId = sh.id"
                  @dblclick="openShelfPreview(sh.id)"
                  @keydown="handlePatchKeyDown($event, idx)"
                >
                  <span class="patch-title">{{ sh.name }}</span>
                  <span class="shelf-count">{{ sh.filePaths.length }} 个文件</span>
                </div>
              </template>
            </div>
          </ContextMenuTrigger>

          <ContextMenuPortal>
            <ContextMenuContent
              v-if="ctxStash || ctxShelf"
              class="ui-menu"
              :collision-padding="8"
              loop
              @escape-key-down="markOverlayDismissed()"
            >
              <template v-if="ctxStash">
                <ContextMenuItem class="ui-menu-item" @select="runStashApply(ctxStash, false)">应用（保留记录）</ContextMenuItem>
                <ContextMenuItem class="ui-menu-item" @select="runStashApply(ctxStash, true)">应用并删除</ContextMenuItem>
                <ContextMenuItem class="ui-menu-item" @select="openStashCombinedDiffFor(ctxStash)">查看组合差异</ContextMenuItem>
                <ContextMenuSeparator class="ui-menu-sep" />
                <ContextMenuItem class="ui-menu-item danger" @select="dropStash(ctxStash)">删除此暂存</ContextMenuItem>
              </template>
              <template v-else-if="ctxShelf">
                <ContextMenuItem class="ui-menu-item" @select="runUnshelve(ctxShelf.id, false)">恢复（保留记录）</ContextMenuItem>
                <ContextMenuItem class="ui-menu-item" @select="runUnshelve(ctxShelf.id, true)">恢复并删除</ContextMenuItem>
                <ContextMenuItem class="ui-menu-item" @select="openShelfPreview(ctxShelf.id)">预览补丁</ContextMenuItem>
                <ContextMenuItem class="ui-menu-item" @select="state.modal = { kind: 'renameShelf', targetShelfId: ctxShelf.id, targetShelfName: ctxShelf.name }">重命名</ContextMenuItem>
                <ContextMenuSeparator class="ui-menu-sep" />
                <ContextMenuItem class="ui-menu-item danger" @select="dropShelf(ctxShelf.id)">删除此搁置</ContextMenuItem>
              </template>
            </ContextMenuContent>
          </ContextMenuPortal>
        </ContextMenuRoot>
      </div>

      <div class="patch-files-pane">
        <div class="sub-toolbar">
          <div class="tool-group">
            <UiTooltip :text="mode === 'stash' ? '查看差异' : '预览补丁'" side="bottom">
              <button class="icon-btn sm" :disabled="displayedFiles.length === 0" :aria-label="mode === 'stash' ? '查看差异' : '预览补丁'" @click="openPatchFileDiff()">
                <Icons name="diff" :size="14" />
              </button>
            </UiTooltip>
            <UiTooltip v-if="mode === 'stash'" text="组合差异" side="bottom">
              <button class="icon-btn sm" :disabled="displayedFiles.length === 0" aria-label="组合差异" @click="openStashCombinedDiffFor()">
                <Icons name="side-by-side" :size="14" />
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

        <div ref="patchTreeRef" class="patch-tree" role="tree">
          <div v-if="mode === 'stash' && detailLoading && !stashDetail" class="empty-section">正在加载暂存文件列表…</div>
          <div v-else-if="mode === 'stash' && detailError" class="empty-section danger-text">{{ detailError }}</div>
          <div v-else-if="displayedFiles.length === 0" class="empty-section">无文件改动</div>
          <div v-else class="ptree-vlist" :style="{ height: `${treeVirtualizer.getTotalSize()}px` }">
            <div
              v-for="vItem in treeVirtualizer.getVirtualItems()"
              :key="String(vItem.key)"
              class="ptree-vrow"
              :style="{ transform: `translateY(${vItem.start}px)` }"
            >
              <template v-for="row in [flatRows[vItem.index]]" :key="vItem.key">
                <div
                  v-if="row.kind === 'folder'"
                  class="tree-row folder-row"
                  @click="collapsedFolders[row.key] = !collapsedFolders[row.key]"
                >
                  <span v-for="lvl in row.depth + 1" :key="lvl" class="indent-guide" />
                  <Icons :name="collapsedFolders[row.key] ? 'chevron-right' : 'chevron-down'" :size="12" class="chev-ico" />
                  <Icons name="folder" :size="15" class="folder-ico" />
                  <span class="folder-name">{{ row.name }}</span>
                  <span class="sec-count">{{ row.fileCount }}</span>
                </div>

                <div
                  v-else-if="row.item"
                  :data-ptree-idx="vItem.index"
                  class="tree-row file-row"
                  :class="{ selected: selectedFilePath === row.item.path }"
                  tabindex="0"
                  @click="selectedFilePath = row.item.path"
                  @dblclick="openPatchFileDiff(row.item)"
                  @keydown="handleFileKeyDown($event, row.item, vItem.index)"
                >
                  <span v-for="lvl in row.depth + 1" :key="lvl" class="indent-guide" />
                  <FileIcon :path="row.item.path" :size="15" class="file-ico" />
                  <span class="file-name" :class="fileStatusClass(row.item)" :title="row.item.path">{{ row.name }}</span>
                  <span v-if="!groupByFolder && row.parentFolder" class="file-dir">{{ row.parentFolder }}</span>
                </div>
              </template>
            </div>
          </div>
        </div>
      </div>

      <div class="patch-footer">
        <template v-if="mode === 'stash'">
          <button
            class="btn btn-primary"
            :disabled="!selectedStash || busy"
            title="应用选中暂存并保留原记录 (git stash apply)"
            @click="selectedStash && runStashApply(selectedStash, false)"
          >
            应用
          </button>
          <button
            class="btn"
            :disabled="!selectedStash || busy"
            title="应用选中暂存并从列表删除 (git stash pop)"
            @click="selectedStash && runStashApply(selectedStash, true)"
          >
            应用并删除
          </button>
          <button
            class="mini-action danger-mini footer-end"
            :disabled="!selectedStash || busy"
            @click="selectedStash && dropStash(selectedStash)"
          >
            删除
          </button>
        </template>
        <template v-else>
          <button
            class="btn btn-primary"
            :disabled="!selectedShelf || busy"
            @click="selectedShelf && runUnshelve(selectedShelf.id, false)"
          >
            恢复
          </button>
          <button
            class="btn"
            :disabled="!selectedShelf || busy"
            @click="selectedShelf && runUnshelve(selectedShelf.id, true)"
          >
            恢复并删除
          </button>
          <div class="tool-group footer-end">
            <button
              class="mini-action"
              :disabled="!selectedShelf || busy"
              @click="selectedShelf && (state.modal = { kind: 'renameShelf', targetShelfId: selectedShelf.id, targetShelfName: selectedShelf.name })"
            >
              重命名
            </button>
            <button
              class="mini-action danger-mini"
              :disabled="!selectedShelf || busy"
              @click="selectedShelf && dropShelf(selectedShelf.id)"
            >
              删除
            </button>
          </div>
        </template>
      </div>
    </template>
  </div>
</template>

<style scoped>
.saved-patches-pane {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.changes-toolbar,
.sub-toolbar {
  height: 30px;
  padding: 0 6px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 4px;
  overflow-x: auto;
  scrollbar-width: none;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.sub-toolbar {
  height: 28px;
}

.changes-toolbar::-webkit-scrollbar,
.sub-toolbar::-webkit-scrollbar {
  display: none;
}

.toolbar-caption {
  padding-left: 4px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
}

.tool-group {
  display: flex;
  align-items: center;
  gap: 2px;
  flex-shrink: 0;
}

.icon-btn.sm {
  width: 24px;
  height: 24px;
  border-radius: 5px;
}

.patch-list-guard {
  flex: 0 0 42%;
  min-height: 92px;
  border-bottom: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
}

.patch-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 3px 0;
}

.patch-row {
  height: 26px;
  margin: 1px 6px;
  padding: 0 8px;
  border-radius: var(--row-radius);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  cursor: pointer;
  min-width: 0;
}

.patch-row:hover {
  background: var(--bg-hover);
}

.patch-row.selected {
  background: var(--bg-selected);
  color: var(--text-strong);
}

.patch-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12.5px;
}

.patch-title.unnamed {
  color: var(--text-muted);
  font-style: italic;
}

.patch-row.selected .patch-title.unnamed {
  color: var(--text-strong);
}

.patch-branch-chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--ref-chip-bg);
  border: 1px solid var(--ref-chip-border);
  font-size: 11px;
  color: var(--text-primary);
  white-space: nowrap;
  flex-shrink: 0;
  max-width: 48%;
}

.patch-row.selected .patch-branch-chip {
  background: rgba(255, 255, 255, 0.14);
  border-color: rgba(255, 255, 255, 0.22);
  color: var(--text-strong);
}

.branch-ico {
  color: var(--ref-head-icon);
  flex-shrink: 0;
}

.branch-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.shelf-count {
  font-size: 11px;
  color: var(--text-secondary);
  white-space: nowrap;
  flex-shrink: 0;
}

.patch-row.selected .shelf-count {
  color: var(--text-strong);
}

.patch-files-pane {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.patch-tree {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 4px 0;
  position: relative;
}

.ptree-vlist {
  position: relative;
  width: 100%;
}

.ptree-vrow {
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

.folder-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-primary);
  font-size: 12.5px;
}

.sec-count {
  color: var(--text-secondary);
  font-size: 11.5px;
  white-space: nowrap;
  flex-shrink: 0;
}

.file-ico {
  flex-shrink: 0;
}

.file-name {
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
  flex-shrink: 1;
}

.tree-row.selected .file-name,
.tree-row.selected .file-dir {
  color: var(--text-strong);
}

.st-added { color: var(--status-added); }
.st-deleted { color: var(--status-deleted); }
.st-modified { color: var(--status-modified); }
.st-untracked { color: var(--status-untracked); }

.empty-section {
  padding: 18px 16px;
  text-align: center;
  color: var(--text-secondary);
  font-size: 12px;
}

.patch-footer {
  height: 40px;
  padding: 0 10px;
  border-top: 1px solid var(--border-subtle);
  background: var(--bg-island);
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}

.footer-end {
  margin-left: auto;
}
</style>
