<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { useVirtualizer } from "@tanstack/vue-virtual";
import {
  ContextMenuContent, ContextMenuItem, ContextMenuPortal, ContextMenuRoot,
  ContextMenuSeparator, ContextMenuTrigger, DropdownMenuItem, DropdownMenuSeparator,
} from "reka-ui";
import { api } from "../api/tauri";
import type { DiffTarget, FileChangeEntry } from "../api/types";
import {
  activeRepoItem, copyPatchToClipboard, effectiveCommitMode, expandUntrackedDirectory,
  handleGitOpResult, loadCommitMessageHistory, openBlameTab, openCombinedDiffTab, openCommitPreview,
  openConflictTab, openDiffTab, openFileHistoryTab, persistDraftNow, refreshActiveRepo,
  schedulePersistDraft, setError, stagedPaths, state, switchCommitMode, t, toggleAmend,
} from "../stores/appStore";
import { reformatCommitMessage } from "../utils/commitFormat";
import { shortcutHint } from "../composables/useShortcuts";
import { isPlainKey } from "../utils/shortcutKeys";
import { buildCompactFileTree, collectFolderKeys, flattenFileTree, type FlatTreeRow } from "../utils/fileTree";
import { canContinueOrAbortOngoingOp, canSkipOngoingOp, formatOngoingOpLabel, normalizeOngoingOp } from "../utils/gitStates";
import { markOverlayDismissed } from "../utils/overlayGuard";
import FileIcon from "./FileIcon.vue";
import Icons from "./Icons.vue";
import SavedPatchesPane from "./SavedPatchesPane.vue";
import UiDropdown from "./ui/UiDropdown.vue";
import UiPopover from "./ui/UiPopover.vue";
import UiTooltip from "./ui/UiTooltip.vue";

type SectionKind = "changes" | "staged" | "unstaged" | "untracked";
interface TreeSection {
  key: string;
  title: string;
  section: SectionKind;
  entries: FileChangeEntry[];
  rows: FlatTreeRow<FileChangeEntry>[];
  folderKeys: string[];
  emptyText: string;
  collapsible?: boolean;
  checkbox?: boolean;
  bulkLabel?: string;
  rowAction?: "stage" | "unstage";
}

type ChangeVirtualRow =
  | { kind: "conflictHeader"; key: string; count: number }
  | { kind: "conflict"; key: string; entry: FileChangeEntry; section: SectionKind }
  | { kind: "stageBar"; key: string }
  | { kind: "sectionHeader"; key: string; sec: TreeSection }
  | { kind: "folder"; key: string; folderKey: string; sec: TreeSection; treeRow: FlatTreeRow<FileChangeEntry> }
  | { kind: "file"; key: string; sec: TreeSection; treeRow: FlatTreeRow<FileChangeEntry>; entry: FileChangeEntry }
  | { kind: "empty"; key: string; text: string }
  | { kind: "ignoredHeader"; key: string; count: number }
  | { kind: "ignoredFile"; key: string; entry: FileChangeEntry };

const changesTreeRef = ref<HTMLDivElement | null>(null);
const messageInputRef = ref<HTMLTextAreaElement | null>(null);
const isComposing = ref(false);
const collapsedSections = ref<Record<string, boolean>>({});
const collapsedFolders = ref<Record<string, boolean>>({});
const historyMenuOpen = ref(false);
const showChangelistBar = ref(false);
const activeChangelistId = ref("all");
const ctxTarget = ref<{ entry: FileChangeEntry; section: SectionKind } | null>(null);

watch(() => state.activeWorktreeId, () => { activeChangelistId.value = "all"; });
watch(historyMenuOpen, (open) => { if (open) void loadCommitMessageHistory(); });

// Unresolved conflicts are ALWAYS global (never hidden by changelist filters).
const conflictChanges = computed(() => (state.status?.entries ?? []).filter((e) => e.isConflict));
const ongoingOpNormalized = computed(() => normalizeOngoingOp(state.status?.ongoingOp));
const ongoingOpLabel = computed(() => formatOngoingOpLabel(state.status?.ongoingOp));
const allowContinueOrAbort = computed(() => canContinueOrAbortOngoingOp(state.status?.ongoingOp));
const allowSkipOngoing = computed(() => canSkipOngoingOp(state.status?.ongoingOp));

const expandedAll = computed<FileChangeEntry[]>(() => {
  const out: FileChangeEntry[] = [];
  for (const e of state.status?.entries ?? []) {
    if (e.isUntracked && e.path.endsWith("/") && state.expandedUntrackedDirs[e.path]) out.push(...state.expandedUntrackedDirs[e.path]);
    else out.push(e);
  }
  return out;
});

const allEntries = computed<FileChangeEntry[]>(() => {
  if (activeChangelistId.value === "all") return expandedAll.value;
  const cl = state.changelists.find((c) => c.id === activeChangelistId.value);
  if (!cl) return expandedAll.value;
  if (cl.isDefault) {
    const assigned = new Set(state.changelists.filter((c) => !c.isDefault).flatMap((c) => c.files));
    return expandedAll.value.filter((e) => !assigned.has(e.path));
  }
  const allowed = new Set(cl.files);
  return expandedAll.value.filter((e) => allowed.has(e.path));
});

const trackedChanges = computed(() => allEntries.value.filter((e) => !e.isUntracked && !e.isConflict && !e.isIgnored));
const untrackedChanges = computed(() => allEntries.value.filter((e) => e.isUntracked));
const ignoredChanges = computed(() => allEntries.value.filter((e) => e.isIgnored));
const stagedEntries = computed(() => allEntries.value.filter((e) => e.isStaged));
const unstagedEntries = computed(() => allEntries.value.filter((e) => e.isUnstaged && !e.isConflict && !e.isIgnored));
const activeChangelist = computed(() => state.changelists.find((c) => c.id === activeChangelistId.value) ?? null);
const showChangelistStrip = computed(() => showChangelistBar.value || state.changelists.length > 1 || activeChangelistId.value !== "all");

function buildSection(
  key: string,
  title: string,
  section: SectionKind,
  entries: FileChangeEntry[],
  opts: { emptyText: string; collapsible?: boolean; checkbox?: boolean; bulkLabel?: string; rowAction?: "stage" | "unstage"; flat?: boolean },
): TreeSection {
  const tree = buildCompactFileTree(entries, (e) => e.path, {
    compactMiddle: true,
    groupByFolder: opts.flat ? false : state.groupChangesByTree,
  });
  return {
    key,
    title,
    section,
    entries,
    rows: flattenFileTree(tree, collapsedFolders.value, key),
    folderKeys: collectFolderKeys(tree, key),
    ...opts,
  };
}

const treeSections = computed<TreeSection[]>(() => effectiveCommitMode.value === "checkbox"
  ? [
      buildSection("changes", "变更", "changes", trackedChanges.value, { emptyText: "无已跟踪改动", collapsible: true, checkbox: true }),
      buildSection("untracked", "未跟踪文件", "untracked", untrackedChanges.value, { emptyText: "无未跟踪文件", collapsible: true, checkbox: true }),
    ]
  : [
      buildSection("staged", "已加入索引", "staged", stagedEntries.value, { emptyText: "", collapsible: true, bulkLabel: "全部移出索引", rowAction: "unstage" }),
      buildSection("unstaged", "未加入索引", "unstaged", unstagedEntries.value, { emptyText: "", collapsible: true, bulkLabel: "全部加入索引", rowAction: "stage" }),
      buildSection("untracked", "未跟踪文件", "untracked", untrackedChanges.value, { emptyText: "", collapsible: true, rowAction: "stage" }),
    ],
);

function expandAllFolders() {
  collapsedSections.value = {};
  collapsedFolders.value = {};
}

const flatChangeRows = computed<ChangeVirtualRow[]>(() => {
  const rows: ChangeVirtualRow[] = [];
  if (conflictChanges.value.length > 0) {
    rows.push({ kind: "conflictHeader", key: "sec:conflict", count: conflictChanges.value.length });
    for (const entry of conflictChanges.value) {
      rows.push({ kind: "conflict", key: `conflict:${entry.path}`, entry, section: "unstaged" });
    }
  }
  if (effectiveCommitMode.value === "stage") {
    rows.push({ kind: "stageBar", key: "bar:stage" });
  }
  for (const sec of treeSections.value) {
    rows.push({ kind: "sectionHeader", key: `sechdr:${sec.key}`, sec });
    if (!sec.collapsible || !collapsedSections.value[sec.key]) {
      for (const treeRow of sec.rows) {
        if (treeRow.kind === "folder") {
          rows.push({ kind: "folder", key: `fld:${treeRow.key}`, folderKey: treeRow.key, sec, treeRow });
        } else if (treeRow.item) {
          rows.push({ kind: "file", key: `file:${treeRow.key}`, sec, treeRow, entry: treeRow.item });
        }
      }
      if (sec.emptyText && sec.entries.length === 0) {
        rows.push({ kind: "empty", key: `empty:${sec.key}`, text: sec.emptyText });
      }
    }
  }
  if (effectiveCommitMode.value === "stage" && state.includeIgnored) {
    rows.push({ kind: "ignoredHeader", key: "sec:ignored", count: ignoredChanges.value.length });
    for (const entry of ignoredChanges.value) {
      rows.push({ kind: "ignoredFile", key: `ign:${entry.path}`, entry });
    }
  }
  return rows;
});

const changesVirtualizer = useVirtualizer(computed(() => ({
  count: flatChangeRows.value.length,
  getScrollElement: () => changesTreeRef.value,
  estimateSize: (i: number) => {
    const k = flatChangeRows.value[i]?.kind;
    if (k === "stageBar") return 34;
    if (k === "empty") return 36;
    if (k === "sectionHeader" || k === "conflictHeader" || k === "ignoredHeader") return 26;
    return 24;
  },
  overscan: 12,
  getItemKey: (i: number) => flatChangeRows.value[i]?.key ?? i,
})));

const measureChangeRow = (el: unknown) => {
  if (el instanceof HTMLElement) {
    changesVirtualizer.value.measureElement(el);
  }
};

watch([flatChangeRows, effectiveCommitMode], () => {
  void nextTick(() => changesVirtualizer.value.measure());
});

function collapseAllFolders() {
  const next: Record<string, boolean> = {};
  for (const sec of treeSections.value) {
    for (const k of sec.folderKeys) next[k] = true;
  }
  collapsedFolders.value = next;
}

const hasLineSelection = (p: string) => Boolean(state.checkedLines[p] && Object.values(state.checkedLines[p]).some((a) => a.length > 0));
const isChecked = (p: string) => Boolean(state.checkedFiles[p] || (state.checkedHunks[p]?.length ?? 0) > 0 || hasLineSelection(p));
const isIndeterminate = (p: string) => !state.checkedFiles[p] && ((state.checkedHunks[p]?.length ?? 0) > 0 || hasLineSelection(p));

function folderCheckState(entries: FileChangeEntry[]): "all" | "partial" | "none" {
  const selectable = entries.filter((e) => !stagedPaths.value.has(e.path));
  if (selectable.length === 0) return "none";
  let full = 0;
  let partial = 0;
  for (const e of selectable) {
    if (state.checkedFiles[e.path]) full += 1;
    else if (isIndeterminate(e.path)) partial += 1;
  }
  return full === selectable.length ? "all" : full > 0 || partial > 0 ? "partial" : "none";
}

function setFileChecked(path: string, checked: boolean) {
  if (checked) state.checkedFiles[path] = true;
  else delete state.checkedFiles[path];
  delete state.checkedHunks[path];
  delete state.checkedLines[path];
}

function toggleFolderCheck(entries: FileChangeEntry[]) {
  const nextVal = folderCheckState(entries) !== "all";
  for (const e of entries) if (!stagedPaths.value.has(e.path)) setFileChecked(e.path, nextVal);
}

function toggleFileCheck(entry: FileChangeEntry) {
  if (!stagedPaths.value.has(entry.path)) setFileChecked(entry.path, !isChecked(entry.path));
}

function selectedOrActivePaths(): string[] {
  const known = new Set(expandedAll.value.filter((e) => !e.isIgnored && !e.isConflict).map((e) => e.path));
  const picked = new Set<string>();
  for (const [p, on] of Object.entries(state.checkedFiles)) if (on && known.has(p)) picked.add(p);
  for (const [p, h] of Object.entries(state.checkedHunks)) if (h.length > 0 && known.has(p)) picked.add(p);
  for (const p of Object.keys(state.checkedLines)) if (hasLineSelection(p) && known.has(p)) picked.add(p);
  if (picked.size > 0) return Array.from(picked);
  if (state.selectedChangePath && known.has(state.selectedChangePath)) return [state.selectedChangePath];
  return allEntries.value.filter((e) => !e.isIgnored && !e.isConflict).map((e) => e.path);
}

function fileDisplayName(p: string): string {
  const t = p.endsWith("/") ? p.slice(0, -1) : p;
  const base = t.slice(t.lastIndexOf("/") + 1);
  return p.endsWith("/") ? `${base}/` : base;
}

function fileStatusClass(e: FileChangeEntry, section: SectionKind): string {
  if (e.isConflict) return "st-conflict";
  if (e.isUntracked) return "st-untracked";
  if (e.isIgnored) return "st-ignored";
  const k = section === "staged" ? e.indexStatus : e.worktreeStatus !== "unmodified" ? e.worktreeStatus : e.indexStatus;
  if (k === "added" || k === "copied") return "st-added";
  if (k === "deleted") return "st-deleted";
  return "st-modified";
}

async function openEntryDiff(entry: FileChangeEntry, section: SectionKind) {
  if (entry.isConflict) return void openConflictTab(entry.path);
  if (entry.isUntracked && entry.path.endsWith("/")) return void expandUntrackedDirectory(entry.path);
  const kind = entry.isUntracked ? "untracked" : section === "staged" ? "indexVsHead" : section === "unstaged" ? "worktreeVsIndex" : "worktreeVsHead";
  await openDiffTab(fileDisplayName(entry.path), { kind, path: entry.path }, "changes");
}

function handleRowSelect(entry: FileChangeEntry, section: SectionKind) {
  state.selectedChangePath = entry.path;
  state.selectedChangeSection = section;
  if (state.settings.singleClickPreview) void openEntryDiff(entry, section);
}

function handleRowKeyDown(event: KeyboardEvent, entry: FileChangeEntry, section: SectionKind, rowIndex: number) {
  if (!isPlainKey(event) || event.target !== event.currentTarget) return;
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    const delta = event.key === "ArrowDown" ? 1 : -1;
    const rows = flatChangeRows.value;
    let nextIdx = -1;
    for (let i = rowIndex + delta; i >= 0 && i < rows.length; i += delta) {
      const k = rows[i].kind;
      if (k === "conflict" || k === "file") { nextIdx = i; break; }
    }
    if (nextIdx >= 0) {
      event.preventDefault();
      const target = rows[nextIdx] as Extract<ChangeVirtualRow, { kind: "conflict" | "file" }>;
      const targetSection = target.kind === "conflict" ? target.section : target.sec.section;
      handleRowSelect(target.entry, targetSection);
      changesVirtualizer.value.scrollToIndex(nextIdx, { align: "auto" });
      void nextTick(() => {
        changesTreeRef.value?.querySelector<HTMLElement>(`[data-vrow-idx="${nextIdx}"]`)?.focus();
      });
    }
  } else if (event.key === " " && effectiveCommitMode.value === "checkbox") {
    event.preventDefault();
    if (!event.repeat && !entry.isConflict) toggleFileCheck(entry);
  } else if (event.key === "Enter") {
    event.preventDefault(); void openEntryDiff(entry, section);
  }
}

const ctxLookup = computed(() => {
  const map = new Map<string, { entry: FileChangeEntry; section: SectionKind }>();
  for (const entry of conflictChanges.value) map.set(`conflict:${entry.path}`, { entry, section: "unstaged" });
  for (const sec of treeSections.value) {
    for (const entry of sec.entries) map.set(`${sec.section}:${entry.path}`, { entry, section: sec.section });
  }
  return map;
});

function onTreeContextCapture(event: MouseEvent) {
  const rowEl = (event.target as HTMLElement | null)?.closest<HTMLElement>(".file-row[data-ctx-key]");
  const hit = rowEl?.dataset.ctxKey ? ctxLookup.value.get(rowEl.dataset.ctxKey) ?? null : null;
  if (!hit) {
    ctxTarget.value = null;
    event.preventDefault();
    event.stopPropagation();
    return;
  }
  ctxTarget.value = hit;
  state.selectedChangePath = hit.entry.path;
  state.selectedChangeSection = hit.section;
}

async function openWorkingCombinedDiff() {
  const mode = effectiveCommitMode.value;
  const targets: DiffTarget[] = allEntries.value
    .filter((e) => !e.isConflict && !e.isIgnored && !(e.isUntracked && e.path.endsWith("/")))
    .map((e): DiffTarget => e.isUntracked ? { kind: "untracked", path: e.path } : { kind: mode === "stage" ? (e.isUnstaged ? "worktreeVsIndex" : "indexVsHead") : "worktreeVsHead", path: e.path });
  await openCombinedDiffTab("工作区组合差异", targets);
}

async function runWithRefresh(fn: (wtId: string) => Promise<void>) {
  if (!state.activeWorktreeId) return;
  try { await fn(state.activeWorktreeId); await refreshActiveRepo(); } catch (err) { setError(err); }
}

async function runChangelistOp(fn: (wtId: string) => Promise<void>) {
  if (!state.activeWorktreeId) return;
  try { await fn(state.activeWorktreeId); state.changelists = await api.listChangelists(state.activeWorktreeId); } catch (err) { setError(err); }
}

function copyCtxPath(path: string) {
  void navigator.clipboard.writeText(path);
  state.bannerNotice = `已复制路径 ${path}`;
}

function intentAddCtx(path: string) {
  void runWithRefresh(async (wt) => { await api.stageIntentToAdd(wt, [path]); state.bannerNotice = `已标记为待跟踪: ${path}`; });
}

function moveCtxToChangelist(clId: string, path: string) {
  void runChangelistOp((wt) => api.assignPathsToChangelist(wt, clId, [path]));
}

const validationReason = computed<string | null>(() => {
  if (!state.activeWorktreeId) return "未打开仓库";
  if (conflictChanges.value.length > 0) return "存在未解决的冲突文件（双击可三方合并）";
  if (!state.commitMessage.trim()) return "请输入提交说明";
  if (effectiveCommitMode.value === "checkbox") {
    const selectable = new Set(expandedAll.value.filter((e) => !stagedPaths.value.has(e.path) && !e.isConflict && !e.isIgnored).map((e) => e.path));
    const hasSel =
      Object.entries(state.checkedFiles).some(([p, on]) => on && selectable.has(p)) ||
      Object.entries(state.checkedHunks).some(([p, h]) => h.length > 0 && selectable.has(p)) ||
      Object.keys(state.checkedLines).some((p) => hasLineSelection(p) && selectable.has(p));
    if (!hasSel && !state.amendMode) return "请勾选至少一个文件、代码块或代码行";
  } else if (stagedEntries.value.length === 0 && !state.amendMode) {
    return "索引区为空，请先将文件、代码块或行加入索引";
  }
  return null;
});

const effectiveAuthorText = computed(() => {
  const id = state.repoUserIdentity;
  if (!id || (!id.effectiveName && !id.effectiveEmail)) return null;
  return `${id.effectiveName || "?"} <${id.effectiveEmail || "?"}>`;
});

const authorSourceLabel = computed(() => {
  const id = state.repoUserIdentity;
  if (!id) return "";
  if (id.nameSource === "local" || id.emailSource === "local") return t("identity.sourceLocal");
  if (id.nameSource === "global" || id.emailSource === "global") return t("identity.sourceGlobal");
  if (id.nameSource === "inherited" || id.emailSource === "inherited") return t("identity.sourceInherited");
  return "";
});

function focusChanges(message: boolean) {
  if (message) {
    messageInputRef.value?.focus();
    return;
  }
  const list = changesTreeRef.value;
  const row = list?.querySelector<HTMLElement>(".file-row.selected") ?? list?.querySelector<HTMLElement>(".file-row[tabindex]");
  (row ?? list)?.focus();
}

function openSelection(action: "openDiff" | "combinedDiff" | "fileHistory" | "blame") {
  if (state.leftSubTab !== "changes") return;
  if (action === "combinedDiff") return openWorkingCombinedDiff();
  const path = state.selectedChangePath;
  if (!path) return;
  const hit = ctxLookup.value.get(`conflict:${path}`) ?? ctxLookup.value.get(`${state.selectedChangeSection}:${path}`);
  if (!hit) return;
  if (action === "openDiff") return openEntryDiff(hit.entry, hit.section);
  if (!path.endsWith("/")) return action === "blame" ? openBlameTab(path) : openFileHistoryTab(path);
}

function previewCommit(andPush: boolean) {
  if (!isComposing.value && !validationReason.value) return openCommitPreview(andPush);
}

function changeIndex(event: KeyboardEvent, action: "stage" | "unstage") {
  const row = event.target as HTMLElement | null;
  if (!row || !changesTreeRef.value?.contains(row) || !row.dataset.ctxKey) return;
  const hit = ctxLookup.value.get(row.dataset.ctxKey);
  if (!hit || hit.entry.isConflict || hit.entry.isIgnored || hit.entry.path.endsWith("/")) return;
  if (action === "stage" && (hit.section === "unstaged" || hit.section === "untracked")) {
    return runWithRefresh(wt => api.stagePaths(wt, [hit.entry.path]));
  }
  if (action === "unstage" && hit.section === "staged") {
    return runWithRefresh(wt => api.unstagePaths(wt, [hit.entry.path]));
  }
}

function reviewChanges(kind: "stashSave" | "shelve" | "confirmRevert") {
  const targetPaths = selectedOrActivePaths();
  if (targetPaths.length) state.modal = { kind, targetPaths };
}

defineExpose({
  focusChanges, openSelection, previewCommit, reviewChanges, changeIndex,
  openHistory: () => { historyMenuOpen.value = true; },
});
</script>

<template>
  <aside class="changes-pane">
    <!-- 38px Islands Tool Window Header -->
    <div class="island-header">
      <div class="subtabs">
        <button class="subtab-pill" :title="shortcutHint('focusCommitPanel')" :class="{ active: state.leftSubTab === 'changes' }" @click="state.leftSubTab = 'changes'">
          <span>{{ t("commit.noun") }}</span>
        </button>
        <button class="subtab-pill" :title="shortcutHint('showShelf')" :class="{ active: state.leftSubTab === 'shelf' }" @click="state.leftSubTab = 'shelf'">
          <span>{{ t("commit.shelfTab") }}</span>
          <span v-if="state.shelves.length > 0" class="subtab-count">{{ state.shelves.length }}</span>
        </button>
        <button class="subtab-pill" :title="shortcutHint('showStash')" :class="{ active: state.leftSubTab === 'stash' }" @click="state.leftSubTab = 'stash'">
          <span>{{ t("commit.stashTab") }}</span>
          <span v-if="state.stashes.length > 0" class="subtab-count">{{ state.stashes.length }}</span>
        </button>
      </div>

      <div class="header-right">
        <UiTooltip :text="t('commit.modeTooltip')" side="bottom">
          <button
            class="mode-chip"
            :aria-label="t('commit.modeAria')"
            @click="switchCommitMode(effectiveCommitMode === 'checkbox' ? 'stage' : 'checkbox', 'workspace')"
          >
            {{ effectiveCommitMode === "checkbox" ? t("commit.modeCheckboxShort") : t("commit.modeStageShort") }}
          </button>
        </UiTooltip>
        <UiTooltip
          v-if="effectiveCommitMode === 'checkbox' && trackedChanges.some((e) => e.isStaged)"
          text="已有加入索引的路径不可勾选，以防混入提交；点击切换到索引区模式"
          side="bottom"
        >
          <button
            class="icon-btn sm warn-ico"
            aria-label="已有加入索引的路径不可勾选，点击切换到索引区模式"
            @click="switchCommitMode('stage', 'workspace')"
          >
            <Icons name="alert" :size="14" />
          </button>
        </UiTooltip>
        <UiDropdown align="end" :width="294" tooltip="更多操作" tooltip-side="bottom">
          <template #trigger>
            <button class="icon-btn sm" aria-label="更多操作">
              <Icons name="more-v" :size="14" />
            </button>
          </template>
          <DropdownMenuItem class="ui-menu-item" @select="refreshActiveRepo()">刷新变更<span class="ui-menu-shortcut">{{ shortcutHint('refresh') }}</span></DropdownMenuItem>
          <DropdownMenuItem class="ui-menu-item" @select="state.groupChangesByTree = !state.groupChangesByTree">
            <span>{{ state.groupChangesByTree ? "平铺展示路径" : "按目录树分组" }}</span>
          </DropdownMenuItem>
          <DropdownMenuItem class="ui-menu-item" @select="openWorkingCombinedDiff()">打开工作区组合差异<span class="ui-menu-shortcut">{{ shortcutHint('combinedDiff') }}</span></DropdownMenuItem>
          <DropdownMenuSeparator class="ui-menu-sep" />
          <DropdownMenuItem class="ui-menu-item" @select="state.modal = { kind: 'shelve', targetPaths: selectedOrActivePaths() }">搁置所选改动…<span class="ui-menu-shortcut">{{ shortcutHint('shelve') }}</span></DropdownMenuItem>
          <DropdownMenuItem class="ui-menu-item" @select="state.modal = { kind: 'stashSave', targetPaths: selectedOrActivePaths() }">暂存所选改动…<span class="ui-menu-shortcut">{{ shortcutHint('stashSave') }}</span></DropdownMenuItem>
          <DropdownMenuItem class="ui-menu-item danger" @select="state.modal = { kind: 'confirmRevert', targetPaths: selectedOrActivePaths() }">回滚所选改动…<span class="ui-menu-shortcut">{{ shortcutHint('revert') }}</span></DropdownMenuItem>
          <DropdownMenuSeparator class="ui-menu-sep" />
          <DropdownMenuItem class="ui-menu-item" @select="switchCommitMode(effectiveCommitMode === 'checkbox' ? 'stage' : 'checkbox', 'workspace')">
            切换到{{ effectiveCommitMode === "checkbox" ? "索引区模式" : "勾选模式" }}
          </DropdownMenuItem>
          <DropdownMenuItem class="ui-menu-item" @select="state.modal = { kind: 'settings', settingsSection: 'git' }">
            {{ t("commit.manageIdentity") }}
          </DropdownMenuItem>
          <DropdownMenuItem class="ui-menu-item" @select="state.modal = { kind: 'settings', settingsSection: 'hooks' }">
            {{ t("commit.manageHooks") }}
          </DropdownMenuItem>
        </UiDropdown>
      </div>
    </div>

    <template v-if="state.leftSubTab === 'changes'">
      <!-- Compact Icon Toolbar -->
      <div class="changes-toolbar">
        <div class="tool-group">
          <UiTooltip text="刷新变更" :shortcut="shortcutHint('refresh')" side="bottom">
            <button class="icon-btn sm" aria-label="刷新变更" @click="refreshActiveRepo"><Icons name="refresh" :size="14" /></button>
          </UiTooltip>
          <UiTooltip text="回滚所选改动" :shortcut="shortcutHint('revert')" side="bottom">
            <button class="icon-btn sm" aria-label="回滚所选改动" @click="state.modal = { kind: 'confirmRevert', targetPaths: selectedOrActivePaths() }"><Icons name="revert" :size="14" /></button>
          </UiTooltip>
          <UiTooltip text="组合差异" :shortcut="shortcutHint('combinedDiff')" side="bottom">
            <button class="icon-btn sm" aria-label="组合差异" @click="openWorkingCombinedDiff"><Icons name="diff" :size="14" /></button>
          </UiTooltip>
          <UiTooltip text="搁置改动 (Shelve)" :shortcut="shortcutHint('shelve')" side="bottom">
            <button class="icon-btn sm" aria-label="搁置改动" @click="state.modal = { kind: 'shelve', targetPaths: selectedOrActivePaths() }"><Icons name="shelve" :size="14" /></button>
          </UiTooltip>
          <UiTooltip text="暂存改动 (Stash)" :shortcut="shortcutHint('stashSave')" side="bottom">
            <button class="icon-btn sm" aria-label="暂存改动" @click="state.modal = { kind: 'stashSave', targetPaths: selectedOrActivePaths() }"><Icons name="stash" :size="14" /></button>
          </UiTooltip>
          <span class="tool-sep" />
          <UiTooltip text="变更列表管理" side="bottom">
            <button class="icon-btn sm" :class="{ active: showChangelistStrip }" aria-label="变更列表管理" @click="showChangelistBar = !showChangelistBar"><Icons name="changelist" :size="14" /></button>
          </UiTooltip>
          <UiTooltip :text="state.groupChangesByTree ? '当前按目录树分组，点击切换为平铺列表' : '当前平铺显示，点击切换为按目录树分组'" side="bottom">
            <button class="icon-btn sm" :class="{ active: state.groupChangesByTree }" :aria-label="state.groupChangesByTree ? '切换为平铺列表' : '切换为按目录树分组'" @click="state.groupChangesByTree = !state.groupChangesByTree"><Icons name="tree" :size="14" /></button>
          </UiTooltip>
        </div>
        <div class="tool-group">
          <UiTooltip text="全部展开" side="bottom">
            <button class="icon-btn sm" aria-label="全部展开" @click="expandAllFolders"><Icons name="expand-all" :size="14" /></button>
          </UiTooltip>
          <UiTooltip text="全部折叠" side="bottom">
            <button class="icon-btn sm" aria-label="全部折叠" @click="collapseAllFolders"><Icons name="collapse-all" :size="14" /></button>
          </UiTooltip>
        </div>
      </div>

      <div v-if="showChangelistStrip" class="bar-strip">
        <select v-model="activeChangelistId" class="cl-select">
          <option value="all">全部变更列表</option>
          <option v-for="cl in state.changelists" :key="cl.id" :value="cl.id">{{ cl.name }}{{ cl.isDefault ? " (默认)" : "" }}</option>
        </select>
        <button class="mini-action" @click="state.modal = { kind: 'changelistModal', changelistAction: 'create', changelistName: '' }">+ 新建列表</button>
        <button v-if="activeChangelist && !activeChangelist.isDefault" class="mini-action" @click="runChangelistOp((wt) => api.setDefaultChangelist(wt, activeChangelist!.id))">设为默认</button>
        <button v-if="activeChangelist" class="mini-action" @click="state.modal = { kind: 'changelistModal', changelistAction: 'rename', changelistId: activeChangelist.id, changelistName: activeChangelist.name }">重命名</button>
        <button v-if="activeChangelist && !activeChangelist.isDefault" class="mini-action danger-mini" @click="runChangelistOp(async (wt) => { await api.deleteChangelist(wt, activeChangelist!.id); activeChangelistId = 'all'; })">删除</button>
      </div>

      <div v-if="activeRepoItem && !activeRepoItem.record.trusted" class="warn-strip compact">
        <span class="note-row">
          <span>未信任仓库</span>
          <UiTooltip text="执行远端写入或钩子操作前需要先确认信任该仓库" side="bottom">
            <span class="info-dot" tabindex="0" aria-label="未信任仓库说明"><Icons name="info" :size="13" /></span>
          </UiTooltip>
        </span>
        <button class="link-btn" @click="api.trustRepository(activeRepoItem.record.worktreeId, true).then(refreshActiveRepo)">设为信任</button>
      </div>

      <div v-if="ongoingOpNormalized !== 'none'" class="warn-strip">
        <span>进行中：<strong>{{ ongoingOpLabel }}</strong></span>
        <div v-if="allowContinueOrAbort" class="row-gap">
          <button class="mini-action primary-mini" :disabled="conflictChanges.length > 0" @click="state.activeWorktreeId && api.continueOngoingOp(state.activeWorktreeId).then(handleGitOpResult).catch(setError)">继续</button>
          <button v-if="allowSkipOngoing" class="mini-action" @click="state.activeWorktreeId && api.skipOngoingOp(state.activeWorktreeId).then(handleGitOpResult).catch(setError)">跳过</button>
          <button class="mini-action danger-mini" @click="state.activeWorktreeId && api.abortOngoingOp(state.activeWorktreeId).then(handleGitOpResult).catch(setError)">中止</button>
        </div>
        <span v-else-if="ongoingOpNormalized === 'bisect'" class="muted">请完成 bisect 排查并执行 git bisect reset</span>
      </div>

      <div class="ctx-guard" @contextmenu.capture="onTreeContextCapture">
        <ContextMenuRoot>
          <ContextMenuTrigger as-child>
            <div ref="changesTreeRef" class="changes-tree" role="tree" tabindex="-1">
              <div class="changes-vlist" :style="{ height: `${changesVirtualizer.getTotalSize()}px` }">
                <div
                  v-for="vItem in changesVirtualizer.getVirtualItems()"
                  :key="String(vItem.key)"
                  :ref="measureChangeRow"
                  :data-index="vItem.index"
                  class="changes-vrow"
                  :style="{ transform: `translateY(${vItem.start}px)` }"
                >
                  <template v-if="flatChangeRows[vItem.index]?.kind === 'conflictHeader'">
                    <div
                      v-for="vrow in [flatChangeRows[vItem.index] as Extract<ChangeVirtualRow, { kind: 'conflictHeader' }>]"
                      :key="vrow.key"
                      class="section-row conflict"
                    >
                      <span>冲突 ({{ vrow.count }}) · 双击三方合并</span>
                    </div>
                  </template>

                  <template v-else-if="flatChangeRows[vItem.index]?.kind === 'conflict'">
                    <div
                      v-for="vrow in [flatChangeRows[vItem.index] as Extract<ChangeVirtualRow, { kind: 'conflict' }>]"
                      :key="vrow.key"
                      :data-ctx-key="`conflict:${vrow.entry.path}`"
                      :data-vrow-idx="vItem.index"
                      class="tree-row file-row"
                      tabindex="0"
                      :class="{ selected: state.selectedChangePath === vrow.entry.path }"
                      @focus="state.selectedChangePath = vrow.entry.path; state.selectedChangeSection = 'unstaged'"
                      @click="handleRowSelect(vrow.entry, 'unstaged')"
                      @dblclick="openConflictTab(vrow.entry.path)"
                      @keydown="handleRowKeyDown($event, vrow.entry, 'unstaged', vItem.index)"
                    >
                      <FileIcon :path="vrow.entry.path" :size="15" />
                      <span class="file-name st-conflict">{{ vrow.entry.path }}</span>
                      <button class="mini-action" @click.stop="openConflictTab(vrow.entry.path)">解决…</button>
                    </div>
                  </template>

                  <template v-else-if="flatChangeRows[vItem.index]?.kind === 'stageBar'">
                    <div class="bar-strip">
                      <button class="mini-action" @click="runWithRefresh((wt) => api.stageTrackedOnly(wt))">已跟踪加入索引</button>
                      <button class="mini-action" @click="runWithRefresh((wt) => api.stageAll(wt))">全部加入索引</button>
                      <button class="mini-action" @click="state.includeIgnored = !state.includeIgnored; refreshActiveRepo()">{{ state.includeIgnored ? "隐藏忽略" : "显示忽略" }}</button>
                    </div>
                  </template>

                  <template v-else-if="flatChangeRows[vItem.index]?.kind === 'sectionHeader'">
                    <div
                      v-for="vrow in [flatChangeRows[vItem.index] as Extract<ChangeVirtualRow, { kind: 'sectionHeader' }>]"
                      :key="vrow.key"
                      class="section-row"
                      @click="vrow.sec.collapsible && (collapsedSections[vrow.sec.key] = !collapsedSections[vrow.sec.key])"
                    >
                      <Icons :name="vrow.sec.collapsible && collapsedSections[vrow.sec.key] ? 'chevron-right' : 'chevron-down'" :size="12" class="chev-ico" />
                      <input
                        v-if="vrow.sec.checkbox"
                        type="checkbox"
                        :disabled="!vrow.sec.entries.some((e) => !stagedPaths.has(e.path))"
                        :checked="folderCheckState(vrow.sec.entries) === 'all'"
                        :indeterminate="folderCheckState(vrow.sec.entries) === 'partial'"
                        @click.stop
                        @change="toggleFolderCheck(vrow.sec.entries)"
                      />
                      <span class="sec-title">{{ vrow.sec.title }}</span>
                      <span class="sec-count">{{ vrow.sec.entries.length }} 个文件</span>
                      <button
                        v-if="vrow.sec.bulkLabel && vrow.sec.entries.length > 0"
                        class="mini-action row-end-btn"
                        @click.stop="runWithRefresh((wt) => vrow.sec.rowAction === 'unstage' ? api.unstagePaths(wt, vrow.sec.entries.map((e) => e.path)) : api.stagePaths(wt, vrow.sec.entries.map((e) => e.path)))"
                      >
                        {{ vrow.sec.bulkLabel }}
                      </button>
                    </div>
                  </template>

                  <template v-else-if="flatChangeRows[vItem.index]?.kind === 'folder'">
                    <div
                      v-for="vrow in [flatChangeRows[vItem.index] as Extract<ChangeVirtualRow, { kind: 'folder' }>]"
                      :key="vrow.key"
                      class="tree-row folder-row"
                      @click="collapsedFolders[vrow.folderKey] = !collapsedFolders[vrow.folderKey]"
                    >
                      <span v-for="lvl in vrow.treeRow.depth + 1" :key="lvl" class="indent-guide" />
                      <Icons :name="collapsedFolders[vrow.folderKey] ? 'chevron-right' : 'chevron-down'" :size="12" class="chev-ico" />
                      <input
                        v-if="vrow.sec.checkbox && vrow.treeRow.allItems"
                        type="checkbox"
                        :checked="folderCheckState(vrow.treeRow.allItems) === 'all'"
                        :indeterminate="folderCheckState(vrow.treeRow.allItems) === 'partial'"
                        @click.stop
                        @change="toggleFolderCheck(vrow.treeRow.allItems)"
                      />
                      <Icons name="folder" :size="15" class="folder-ico" />
                      <span class="folder-name">{{ vrow.treeRow.name }}</span>
                      <span class="sec-count">{{ vrow.treeRow.fileCount }}</span>
                    </div>
                  </template>

                  <template v-else-if="flatChangeRows[vItem.index]?.kind === 'file'">
                    <div
                      v-for="vrow in [flatChangeRows[vItem.index] as Extract<ChangeVirtualRow, { kind: 'file' }>]"
                      :key="vrow.key"
                      :data-ctx-key="`${vrow.sec.section}:${vrow.entry.path}`"
                      :data-vrow-idx="vItem.index"
                      class="tree-row file-row"
                      :class="{ selected: state.selectedChangePath === vrow.entry.path && state.selectedChangeSection === vrow.sec.section }"
                      tabindex="0"
                      @focus="state.selectedChangePath = vrow.entry.path; state.selectedChangeSection = vrow.sec.section"
                      @click="handleRowSelect(vrow.entry, vrow.sec.section)"
                      @dblclick="openEntryDiff(vrow.entry, vrow.sec.section)"
                      @keydown="handleRowKeyDown($event, vrow.entry, vrow.sec.section, vItem.index)"
                    >
                      <span v-for="lvl in vrow.treeRow.depth + 1" :key="lvl" class="indent-guide" />
                      <input
                        v-if="vrow.sec.checkbox"
                        type="checkbox"
                        :disabled="stagedPaths.has(vrow.entry.path)"
                        :checked="!stagedPaths.has(vrow.entry.path) && isChecked(vrow.entry.path)"
                        :indeterminate="!stagedPaths.has(vrow.entry.path) && isIndeterminate(vrow.entry.path)"
                        @click.stop
                        @change="toggleFileCheck(vrow.entry)"
                      />
                      <FileIcon :path="vrow.entry.path" :size="15" class="file-ico" />
                      <span class="file-name" :class="fileStatusClass(vrow.entry, vrow.sec.section)" :title="vrow.entry.path">{{ vrow.treeRow.name }}</span>
                      <span v-if="!state.groupChangesByTree && vrow.treeRow.parentFolder" class="file-dir">{{ vrow.treeRow.parentFolder }}</span>
                      <template v-if="vrow.sec.checkbox">
                        <span v-if="stagedPaths.has(vrow.entry.path)" class="tag-pill">已在索引</span>
                        <span v-else-if="hasLineSelection(vrow.entry.path)" class="tag-pill">逐行</span>
                        <span v-else-if="isIndeterminate(vrow.entry.path)" class="tag-pill">部分块</span>
                      </template>
                      <button v-if="vrow.entry.isUntracked && vrow.entry.path.endsWith('/')" class="mini-action row-hover-action" @click.stop="expandUntrackedDirectory(vrow.entry.path)">展开</button>
                      <button v-if="vrow.sec.rowAction === 'stage'" :title="vrow.entry.path.endsWith('/') ? undefined : shortcutHint('stageFile')" class="mini-action row-hover-action" @click.stop="runWithRefresh((wt) => api.stagePaths(wt, [vrow.entry.path]))">加入索引</button>
                      <button v-else-if="vrow.sec.rowAction === 'unstage'" :title="shortcutHint('unstageFile')" class="mini-action row-hover-action" @click.stop="runWithRefresh((wt) => api.unstagePaths(wt, [vrow.entry.path]))">移出索引</button>
                    </div>
                  </template>

                  <template v-else-if="flatChangeRows[vItem.index]?.kind === 'empty'">
                    <div
                      v-for="vrow in [flatChangeRows[vItem.index] as Extract<ChangeVirtualRow, { kind: 'empty' }>]"
                      :key="vrow.key"
                      class="empty-section"
                    >
                      {{ vrow.text }}
                    </div>
                  </template>

                  <template v-else-if="flatChangeRows[vItem.index]?.kind === 'ignoredHeader'">
                    <div
                      v-for="vrow in [flatChangeRows[vItem.index] as Extract<ChangeVirtualRow, { kind: 'ignoredHeader' }>]"
                      :key="vrow.key"
                      class="section-row"
                    >
                      <span>已忽略</span>
                      <span class="sec-count">{{ vrow.count }}</span>
                    </div>
                  </template>

                  <template v-else-if="flatChangeRows[vItem.index]?.kind === 'ignoredFile'">
                    <div
                      v-for="vrow in [flatChangeRows[vItem.index] as Extract<ChangeVirtualRow, { kind: 'ignoredFile' }>]"
                      :key="vrow.key"
                      class="tree-row file-row"
                    >
                      <span class="indent-guide" />
                      <FileIcon :path="vrow.entry.path" :size="15" />
                      <span class="file-name st-ignored" :title="vrow.entry.path">{{ vrow.entry.path }}</span>
                    </div>
                  </template>
                </div>
              </div>
            </div>
          </ContextMenuTrigger>

          <ContextMenuPortal>
            <ContextMenuContent
              v-if="ctxTarget"
              class="ui-menu"
              :collision-padding="8"
              loop
              @escape-key-down="markOverlayDismissed()"
            >
              <ContextMenuItem class="ui-menu-item" @select="openEntryDiff(ctxTarget.entry, ctxTarget.section)">查看差异<span class="ui-menu-shortcut">{{ shortcutHint('openDiff') }}</span></ContextMenuItem>
              <ContextMenuItem class="ui-menu-item" @select="openFileHistoryTab(ctxTarget.entry.path)">查看文件历史<span class="ui-menu-shortcut">{{ shortcutHint('fileHistory') }}</span></ContextMenuItem>
              <ContextMenuItem class="ui-menu-item" @select="openBlameTab(ctxTarget.entry.path)">代码追溯 (Blame)<span class="ui-menu-shortcut">{{ shortcutHint('blame') }}</span></ContextMenuItem>
              <ContextMenuItem class="ui-menu-item" @select="copyCtxPath(ctxTarget.entry.path)">复制相对路径</ContextMenuItem>
              <ContextMenuItem class="ui-menu-item" @select="state.activeWorktreeId && api.revealInFileManager(state.activeWorktreeId, ctxTarget.entry.path).catch(setError)">在文件管理器中显示</ContextMenuItem>
              <ContextMenuItem class="ui-menu-item" @select="copyPatchToClipboard([ctxTarget.entry.path])">复制补丁</ContextMenuItem>
              <ContextMenuItem class="ui-menu-item" @select="state.modal = { kind: 'applyPatch' }">应用补丁…<span class="ui-menu-shortcut">{{ shortcutHint('applyPatch') }}</span></ContextMenuItem>
              <ContextMenuItem v-if="ctxTarget.entry.isUntracked && !ctxTarget.entry.path.endsWith('/')" class="ui-menu-item" @select="intentAddCtx(ctxTarget.entry.path)">标记为待跟踪 (add -N)</ContextMenuItem>
              <ContextMenuItem v-if="!ctxTarget.entry.isUntracked && !ctxTarget.entry.isConflict" class="ui-menu-item danger" @select="state.modal = { kind: 'confirmRevert', targetPaths: [ctxTarget.entry.path] }">回滚本地改动…</ContextMenuItem>
              <ContextMenuSeparator v-if="state.changelists.length > 0" class="ui-menu-sep" />
              <ContextMenuItem v-for="cl in state.changelists" :key="cl.id" class="ui-menu-item" @select="moveCtxToChangelist(cl.id, ctxTarget.entry.path)">移至列表: {{ cl.name }}</ContextMenuItem>
            </ContextMenuContent>
          </ContextMenuPortal>
        </ContextMenuRoot>
      </div>

      <!-- Commit Message Composer -->
      <div class="commit-box">
        <button
          v-if="state.activeWorktreeId"
          type="button"
          class="author-strip"
          :class="{ unset: !effectiveAuthorText }"
          :title="t('commit.authorTooltip')"
          @click="state.modal = { kind: 'settings', settingsSection: 'git' }"
        >
          <Icons name="user" :size="12" />
          <span v-if="effectiveAuthorText" class="author-text mono">{{ effectiveAuthorText }}</span>
          <span v-else class="author-text">{{ t("commit.authorMissing") }}</span>
          <span v-if="authorSourceLabel" class="author-src">{{ authorSourceLabel }}</span>
        </button>

        <div class="amend-row">
          <div class="commit-flags">
            <UiTooltip :text="t('commit.amendTooltip')" :shortcut="shortcutHint('toggleAmend')" side="top">
              <label class="inline-check">
                <input type="checkbox" :checked="state.amendMode" :disabled="Boolean(state.status?.unborn)" @change="toggleAmend(($event.target as HTMLInputElement).checked)" />
                <span class="amend-label">{{ t("commit.amend") }}</span>
              </label>
            </UiTooltip>
            <UiTooltip :text="t('commit.noVerifyTooltip')" side="top">
              <label class="inline-check">
                <input v-model="state.commitNoVerify" type="checkbox" />
                <span class="amend-label">{{ t("commit.noVerify") }}</span>
              </label>
            </UiTooltip>
          </div>
          <div class="row-gap">
            <UiPopover v-model:open="historyMenuOpen" side="top" align="end" :width="270" :tooltip="t('commit.history')" :tooltip-shortcut="shortcutHint('commitHistory')" tooltip-side="top">
              <template #trigger>
                <button class="icon-btn sm" :aria-label="t('commit.history')">
                  <Icons name="history" :size="14" />
                </button>
              </template>
              <div class="history-list">
                <button
                  v-for="item in state.commitMessageHistory"
                  :key="item.id"
                  class="history-item"
                  @click="state.commitMessage = item.message; historyMenuOpen = false; persistDraftNow()"
                >
                  {{ item.message }}
                </button>
                <div v-if="state.commitMessageHistory.length === 0" class="muted empty-hist">{{ t("commit.historyEmpty") }}</div>
              </div>
            </UiPopover>
            <UiTooltip :text="t('commit.reformat')" side="top">
              <button class="icon-btn sm" :disabled="!state.commitMessage.trim()" :aria-label="t('commit.reformat')" @click="state.commitMessage = reformatCommitMessage(state.commitMessage); persistDraftNow()">
                <Icons name="reformat" :size="14" />
              </button>
            </UiTooltip>
          </div>
        </div>

        <textarea
          ref="messageInputRef"
          v-model="state.commitMessage"
          class="commit-textarea"
          :title="t('commit.composerTip', { shortcut: shortcutHint('commitPreview') })"
          :aria-label="t('shortcuts.focusCommit')"
          :placeholder="t('commit.placeholder', { shortcut: shortcutHint('commitPreview') })"
          @input="schedulePersistDraft"
          @compositionstart="isComposing = true"
          @compositionend="isComposing = false"
        />

        <div v-if="validationReason" class="validation-hint">{{ validationReason }}</div>

        <div class="commit-actions">
          <UiTooltip :text="t('shortcuts.commitPreview')" :shortcut="shortcutHint('commitPreview')">
            <button class="btn btn-primary" :disabled="Boolean(validationReason)" @click="previewCommit(false)">{{ t("commit.action.openPreview") }}</button>
          </UiTooltip>
          <UiTooltip :text="t('shortcuts.commitPushPreview')" :shortcut="shortcutHint('commitPushPreview')">
            <button class="btn" :disabled="Boolean(validationReason)" @click="previewCommit(true)">{{ t("commit.action.submitAndPush") }}</button>
          </UiTooltip>
          <UiTooltip :text="t('commit.settings')" :shortcut="shortcutHint('settings')" side="top">
            <button class="icon-btn sm commit-settings-btn" :aria-label="t('commit.settings')" @click="state.modal = { kind: 'settings' }">
              <Icons name="settings" :size="14" />
            </button>
          </UiTooltip>
        </div>
      </div>
    </template>

    <SavedPatchesPane
      v-else
      :mode="state.leftSubTab === 'stash' ? 'stash' : 'shelf'"
      :selected-or-active-paths="selectedOrActivePaths"
    />
  </aside>
</template>

<style scoped>
.changes-pane {
  display: flex;
  flex-direction: column;
  height: 100%;
  background: var(--bg-island);
  min-width: 0;
  position: relative;
  container-type: inline-size;
}

.island-header {
  height: 38px;
  padding: 0 6px 0 8px;
  background: var(--bg-island);
  border-bottom: 1px solid var(--border-subtle);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 4px;
  min-width: 0;
  flex-shrink: 0;
}

.subtabs {
  display: flex;
  align-items: center;
  gap: 2px;
  min-width: 0;
  flex: 1 1 auto;
  overflow-x: auto;
  scrollbar-width: none;
}

.subtabs::-webkit-scrollbar {
  display: none;
}

.subtab-pill {
  height: 26px;
  padding: 0 8px;
  border: none;
  border-radius: 7px;
  background: transparent;
  color: var(--text-muted);
  font-size: 12.5px;
  font-weight: 500;
  line-height: 1;
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  white-space: nowrap;
  flex-shrink: 0;
  transition: background-color 0.12s ease, color 0.12s ease;
}

.subtab-pill:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}

.subtab-pill.active {
  background: var(--bg-hover-strong);
  color: var(--text-strong);
}

.subtab-count {
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  flex-shrink: 0;
}

.header-right {
  display: flex;
  align-items: center;
  gap: 3px;
  flex-shrink: 0;
}

.mode-chip {
  height: 20px;
  padding: 0 7px;
  border-radius: 999px;
  border: 1px solid var(--border-control);
  background: var(--bg-surface);
  color: var(--text-muted);
  font-size: 11px;
  line-height: 1;
  white-space: nowrap;
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
}

.mode-chip:hover {
  color: var(--text-strong);
  border-color: var(--border-strong);
}

@container (max-width: 244px) {
  .mode-chip {
    display: none;
  }
  .subtab-pill {
    padding: 0 6px;
    font-size: 12px;
  }
}

.changes-toolbar {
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

.changes-toolbar::-webkit-scrollbar {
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
  gap: 1px;
  flex-shrink: 0;
}

.icon-btn.sm {
  width: 24px;
  height: 24px;
  border-radius: 5px;
}

.tool-sep {
  width: 1px;
  height: 14px;
  background: var(--border-subtle);
  margin: 0 2px;
  flex-shrink: 0;
}

.row-gap {
  display: flex;
  align-items: center;
  gap: 5px;
}

.bar-strip {
  padding: 4px 8px;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 5px;
  border-bottom: 1px solid var(--border-subtle);
  background: var(--bg-surface);
}

.cl-select {
  flex: 1;
  min-width: 80px;
  height: 24px;
  background: var(--bg-input);
  border: 1px solid var(--border-control);
  border-radius: 5px;
  padding: 1px 6px;
  font-size: 12px;
}

.warn-strip {
  padding: 6px 10px;
  font-size: 12px;
  line-height: 1.45;
  background: rgba(228, 173, 95, 0.09);
  border-bottom: 1px solid var(--border-subtle);
  color: var(--status-warning);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.warn-strip.compact { padding: 4px 10px; }
.warn-ico { color: var(--status-warning); }
.warn-ico:hover:not(:disabled) { color: var(--status-warning); background: rgba(228, 173, 95, 0.14); }

.ctx-guard {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.changes-tree,
.list-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 4px 0;
  position: relative;
}

.changes-vlist {
  position: relative;
  width: 100%;
}

.changes-vrow {
  position: absolute;
  top: 0;
  left: 0;
  width: 100%;
}

.section-row {
  height: 25px;
  margin: 0 6px;
  padding: 0 6px;
  border-radius: var(--row-radius);
  display: flex;
  align-items: center;
  gap: 6px;
  cursor: pointer;
  color: var(--text-strong);
  font-size: 12.5px;
  min-width: 0;
}

.section-row:hover {
  background: var(--bg-hover);
}

.section-row.conflict {
  color: var(--status-conflict);
  font-weight: 600;
}

.sec-title {
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
}

.sec-count {
  color: var(--text-secondary);
  font-size: 11.5px;
  white-space: nowrap;
  flex-shrink: 0;
}

.row-end-btn {
  margin-left: auto;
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
.st-ignored { color: var(--status-ignored); }
.st-conflict { color: var(--status-conflict); }

.tag-pill {
  margin-left: auto;
  font-size: 10.5px;
  padding: 0 5px;
  border-radius: 4px;
  background: var(--bg-surface);
  color: var(--status-warning);
  border: 1px solid var(--border-subtle);
  white-space: nowrap;
  flex-shrink: 0;
}

.row-hover-action {
  margin-left: auto;
  opacity: 0;
  transition: opacity 0.1s ease;
}

.tree-row:hover .row-hover-action,
.tree-row:focus-within .row-hover-action {
  opacity: 1;
}

.empty-section {
  padding: 10px 26px;
  color: var(--text-secondary);
  font-size: 12px;
}

.card-row {
  margin: 4px 8px;
  padding: 8px 10px;
  border: 1px solid var(--border-subtle);
  border-radius: 7px;
  background: var(--bg-surface);
  display: flex;
  flex-direction: column;
  gap: 5px;
}

.card-sub {
  font-size: 12px;
  word-break: break-word;
}

.commit-box {
  border-top: 1px solid var(--border-subtle);
  padding: 8px 10px 10px;
  background: var(--bg-island);
  display: flex;
  flex-direction: column;
  gap: 7px;
  flex-shrink: 0;
}

.amend-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px 8px;
}

.commit-flags {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.author-strip {
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 3px 6px;
  border: 1px solid var(--border-subtle);
  border-radius: 5px;
  background: var(--bg-surface);
  color: var(--text-muted);
  font-size: 11.5px;
  cursor: pointer;
  text-align: left;
  min-width: 0;
}

.author-strip:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
  border-color: var(--border-control);
}

.author-strip.unset {
  color: var(--status-warning);
  border-color: rgba(228, 173, 95, 0.35);
}

.author-text {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.author-src {
  font-size: 10.5px;
  padding: 0 5px;
  border-radius: 4px;
  background: var(--bg-window);
  border: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.amend-label {
  color: var(--text-primary);
  font-size: 12.5px;
  white-space: nowrap;
}

.history-list {
  max-height: 210px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.history-item {
  width: 100%;
  border: none;
  background: transparent;
  color: var(--text-primary);
  text-align: left;
  padding: 5px 8px;
  border-radius: 5px;
  cursor: pointer;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  font-size: 12.5px;
}

.history-item:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}

.empty-hist {
  padding: 10px;
  text-align: center;
}

.commit-textarea {
  width: 100%;
  min-height: 94px;
  resize: vertical;
  background: var(--bg-input);
  border: 1px solid var(--border-control);
  border-radius: 6px;
  padding: 7px 9px;
  color: var(--text-strong);
  font-family: var(--font-sans);
  font-size: 12.5px;
  line-height: 1.45;
  user-select: text;
  transition: border-color 0.12s ease, box-shadow 0.12s ease;
}

.commit-textarea::placeholder {
  color: var(--text-secondary);
}

.commit-textarea:focus {
  outline: none;
  border-color: var(--accent);
  box-shadow: 0 0 0 1px var(--accent);
}

.validation-hint {
  font-size: 11.5px;
  color: var(--text-muted);
}

.commit-actions {
  display: flex;
  align-items: center;
  gap: 6px;
}

.commit-settings-btn {
  margin-left: auto;
}
</style>
