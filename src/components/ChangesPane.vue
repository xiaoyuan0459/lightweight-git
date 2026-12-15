<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { api } from "../api/tauri";
import type { DiffTarget, FileChangeEntry } from "../api/types";
import {
  activeRepoItem, clampMenuPos, copyPatchToClipboard, effectiveCommitMode, expandUntrackedDirectory,
  handleGitOpResult, loadCommitMessageHistory, openBlameTab, openCombinedDiffTab, openCommitPreview,
  openConflictTab, openDiffTab, openFileHistoryTab, persistDraftNow, quickShelveSilently,
  quickStashSilently, refreshActiveRepo, schedulePersistDraft, setError, state, switchCommitMode,
  toggleAmend,
} from "../stores/appStore";
import { reformatCommitMessage } from "../utils/commitFormat";
import Icons from "./Icons.vue";

type SectionKind = "changes" | "staged" | "unstaged" | "untracked";
interface FolderNode { folder: string; entries: FileChangeEntry[]; }
interface TreeSection { key: string; title: string; section: SectionKind; groups: FolderNode[]; entries: FileChangeEntry[]; emptyText: string; collapsible?: boolean; checkbox?: boolean; bulkLabel?: string; rowAction?: "stage" | "unstage"; }

const messageInputRef = ref<HTMLTextAreaElement | null>(null);
const isComposing = ref(false);
const collapsedSections = ref<Record<string, boolean>>({});
const collapsedFolders = ref<Record<string, boolean>>({});
const historyMenuOpen = ref(false);
const activeChangelistId = ref("all");
const contextMenu = ref<{ x: number; y: number; entry: FileChangeEntry; section: SectionKind } | null>(null);

watch(() => state.activeWorktreeId, () => { activeChangelistId.value = "all"; });
watch(() => state.triggerFocusMessageTick, () => { void nextTick(() => messageInputRef.value?.focus()); });

const onDocClick = () => { contextMenu.value = null; historyMenuOpen.value = false; };
onMounted(() => window.addEventListener("click", onDocClick));
onUnmounted(() => window.removeEventListener("click", onDocClick));

// Unresolved conflicts are ALWAYS global (never hidden by changelist filters).
const conflictChanges = computed(() => (state.status?.entries ?? []).filter((e) => e.isConflict));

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

function groupEntries(entries: FileChangeEntry[]): FolderNode[] {
  if (!state.groupChangesByTree) return [{ folder: "", entries }];
  const map = new Map<string, FileChangeEntry[]>();
  for (const e of entries) {
    const clean = e.path.endsWith("/") ? e.path.slice(0, -1) : e.path;
    const slash = clean.lastIndexOf("/");
    const folder = slash > 0 ? clean.slice(0, slash) : "";
    (map.get(folder) ?? map.set(folder, []).get(folder)!).push(e);
  }
  return Array.from(map.entries()).sort(([a], [b]) => a.localeCompare(b)).map(([folder, items]) => ({ folder, entries: items }));
}

const treeSections = computed<TreeSection[]>(() => effectiveCommitMode.value === "checkbox"
  ? [
      { key: "changes", title: "变更", section: "changes", entries: trackedChanges.value, groups: groupEntries(trackedChanges.value), emptyText: "无已跟踪改动", collapsible: true, checkbox: true },
      { key: "untracked", title: "未跟踪", section: "untracked", entries: untrackedChanges.value, groups: groupEntries(untrackedChanges.value), emptyText: "无未跟踪文件", collapsible: true, checkbox: true },
    ]
  : [
      { key: "staged", title: "已暂存", section: "staged", entries: stagedEntries.value, groups: groupEntries(stagedEntries.value), emptyText: "", bulkLabel: "全部取消暂存", rowAction: "unstage" },
      { key: "unstaged", title: "未暂存", section: "unstaged", entries: unstagedEntries.value, groups: groupEntries(unstagedEntries.value), emptyText: "", bulkLabel: "全部暂存", rowAction: "stage" },
      { key: "untracked", title: "未跟踪", section: "untracked", entries: untrackedChanges.value, groups: [{ folder: "", entries: untrackedChanges.value }], emptyText: "", rowAction: "stage" },
    ],
);

const hasLineSelection = (p: string) => Boolean(state.checkedLines[p] && Object.values(state.checkedLines[p]).some((a) => a.length > 0));
const isChecked = (p: string) => Boolean(state.checkedFiles[p] || (state.checkedHunks[p]?.length ?? 0) > 0 || hasLineSelection(p));
const isIndeterminate = (p: string) => !state.checkedFiles[p] && ((state.checkedHunks[p]?.length ?? 0) > 0 || hasLineSelection(p));

function folderCheckState(entries: FileChangeEntry[]): "all" | "partial" | "none" {
  const selectable = entries.filter((e) => !e.isStaged);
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
  for (const e of entries) if (!e.isStaged) setFileChecked(e.path, nextVal);
}

function toggleFileCheck(entry: FileChangeEntry) {
  if (!entry.isStaged) setFileChecked(entry.path, !isChecked(entry.path));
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

function statusBadgeLabel(e: FileChangeEntry, section: SectionKind): string {
  if (e.isConflict) return "U";
  if (e.isUntracked) return "?";
  if (e.isIgnored) return "!";
  const k = section === "staged" ? e.indexStatus : e.worktreeStatus !== "unmodified" ? e.worktreeStatus : e.indexStatus;
  return ({ added: "A", deleted: "D", renamed: "R", copied: "C" } as Record<string, string>)[k] ?? "M";
}

const BADGE_CLS: Record<string, string> = { A: "st-added", D: "st-deleted", "?": "st-untracked", "!": "st-ignored", U: "st-conflict" };
const statusBadgeClass = (e: FileChangeEntry, s: SectionKind) => BADGE_CLS[statusBadgeLabel(e, s)] ?? "st-modified";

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

function handleRowKeyDown(event: KeyboardEvent, entry: FileChangeEntry, section: SectionKind) {
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    const cur = event.currentTarget as HTMLElement | null;
    const rows = Array.from(cur?.closest(".changes-tree")?.querySelectorAll<HTMLElement>(".file-row[tabindex='0']") ?? []);
    const next = rows[rows.indexOf(cur!) + (event.key === "ArrowDown" ? 1 : -1)];
    if (next) { event.preventDefault(); next.focus(); next.click(); }
  } else if (event.key === " " && effectiveCommitMode.value === "checkbox") {
    event.preventDefault(); toggleFileCheck(entry);
  } else if (event.key === "Enter") {
    event.preventDefault(); void openEntryDiff(entry, section);
  }
}

function openRowContext(event: MouseEvent, entry: FileChangeEntry, section: SectionKind) {
  event.preventDefault();
  event.stopPropagation();
  state.selectedChangePath = entry.path;
  state.selectedChangeSection = section;
  contextMenu.value = { ...clampMenuPos(event.clientX, event.clientY, 200, 320), entry, section };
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

async function runStashApply(refName: string, pop: boolean) {
  if (!state.activeWorktreeId) return;
  try {
    const out = pop ? await api.stashPop(state.activeWorktreeId, refName) : await api.stashApply(state.activeWorktreeId, refName);
    await refreshActiveRepo();
    if (out.hadConflicts) {
      state.bannerError = out.summary;
      if (out.conflictedFiles.length > 0) await openConflictTab(out.conflictedFiles[0]);
    } else state.bannerNotice = out.summary;
  } catch (err) { setError(err); }
}

async function runChangelistOp(fn: (wtId: string) => Promise<void>) {
  if (!state.activeWorktreeId) return;
  try { await fn(state.activeWorktreeId); state.changelists = await api.listChangelists(state.activeWorktreeId); } catch (err) { setError(err); }
}

function copyCtxPath(path: string) {
  contextMenu.value = null;
  void navigator.clipboard.writeText(path);
  state.bannerNotice = `已复制路径 ${path}`;
}

function intentAddCtx(path: string) {
  contextMenu.value = null;
  void runWithRefresh(async (wt) => { await api.stageIntentToAdd(wt, [path]); state.bannerNotice = `已标记意图跟踪: ${path}`; });
}

function moveCtxToChangelist(clId: string, path: string) {
  contextMenu.value = null;
  void runChangelistOp((wt) => api.assignPathsToChangelist(wt, clId, [path]));
}

const validationReason = computed<string | null>(() => {
  if (!state.activeWorktreeId) return "未打开仓库";
  if (conflictChanges.value.length > 0) return "存在未解决的冲突文件（双击可三方合并）";
  if (!state.commitMessage.trim()) return "请输入提交说明";
  if (effectiveCommitMode.value === "checkbox") {
    const selectable = new Set(expandedAll.value.filter((e) => !e.isStaged && !e.isConflict && !e.isIgnored).map((e) => e.path));
    const hasSel =
      Object.entries(state.checkedFiles).some(([p, on]) => on && selectable.has(p)) ||
      Object.entries(state.checkedHunks).some(([p, h]) => h.length > 0 && selectable.has(p)) ||
      Object.keys(state.checkedLines).some((p) => hasLineSelection(p) && selectable.has(p));
    if (!hasSel && !state.amendMode) return "请勾选至少一个文件、代码块或代码行";
  } else if (stagedEntries.value.length === 0 && !state.amendMode) {
    return "暂存区为空，请先暂存文件、代码块或行";
  }
  return null;
});

function onMessageKeyDown(event: KeyboardEvent) {
  if (isComposing.value || event.isComposing || event.keyCode === 229) return;
  if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
    event.preventDefault();
    if (!validationReason.value) void openCommitPreview(false);
  }
}
</script>

<template>
  <aside class="changes-pane">
    <div class="subtab-bar">
      <button class="subtab" :class="{ active: state.leftSubTab === 'changes' }" @click="state.leftSubTab = 'changes'">提交</button>
      <button class="subtab" :class="{ active: state.leftSubTab === 'stash' }" @click="state.leftSubTab = 'stash'">储藏 ({{ state.stashes.length }})</button>
      <button class="subtab" :class="{ active: state.leftSubTab === 'shelf' }" @click="state.leftSubTab = 'shelf'">搁置 ({{ state.shelves.length }})</button>
    </div>

    <template v-if="state.leftSubTab === 'changes'">
      <div class="pane-header">
        <span class="badge">{{ effectiveCommitMode === "checkbox" ? "勾选模式" : "暂存区模式" }}</span>
        <div class="row-gap">
          <button class="btn btn-ghost" title="刷新变更" @click="refreshActiveRepo"><Icons name="refresh" :size="13" /></button>
          <button class="btn btn-ghost" :title="state.groupChangesByTree ? '切换平铺' : '按目录分组'" @click="state.groupChangesByTree = !state.groupChangesByTree"><Icons name="tree" :size="13" /></button>
          <button class="mini-action" @click="openWorkingCombinedDiff">组合Diff</button>
          <button class="mini-action" @click="state.modal = { kind: 'shelve', targetPaths: selectedOrActivePaths() }">搁置</button>
          <button class="mini-action" @click="state.modal = { kind: 'stashSave', targetPaths: selectedOrActivePaths() }">储藏</button>
          <button class="mini-action" @click="state.modal = { kind: 'confirmRevert', targetPaths: selectedOrActivePaths() }">回滚</button>
          <button class="mini-action" @click="switchCommitMode(effectiveCommitMode === 'checkbox' ? 'stage' : 'checkbox', 'workspace')">切模式</button>
        </div>
      </div>

      <div class="bar-strip">
        <select v-model="activeChangelistId" class="cl-select">
          <option value="all">全部变更列表</option>
          <option v-for="cl in state.changelists" :key="cl.id" :value="cl.id">{{ cl.name }}{{ cl.isDefault ? " (默认)" : "" }}</option>
        </select>
        <button class="mini-action" @click="state.modal = { kind: 'changelistModal', changelistAction: 'create', changelistName: '' }">+ 列表</button>
        <button v-if="activeChangelist && !activeChangelist.isDefault" class="mini-action" @click="runChangelistOp((wt) => api.setDefaultChangelist(wt, activeChangelist!.id))">设为默认</button>
        <button v-if="activeChangelist" class="mini-action" @click="state.modal = { kind: 'changelistModal', changelistAction: 'rename', changelistId: activeChangelist.id, changelistName: activeChangelist.name }">重命名</button>
        <button v-if="activeChangelist && !activeChangelist.isDefault" class="mini-action danger-mini" @click="runChangelistOp(async (wt) => { await api.deleteChangelist(wt, activeChangelist!.id); activeChangelistId = 'all'; })">删除</button>
      </div>

      <div v-if="activeRepoItem && !activeRepoItem.record.trusted" class="warn-strip">
        <span>当前仓库尚未标记为信任（钩子与远端写入需确认）</span>
        <button class="link-btn" @click="api.trustRepository(activeRepoItem.record.worktreeId, true).then(refreshActiveRepo)">设为信任</button>
      </div>

      <div v-if="state.status?.ongoingOp && state.status.ongoingOp !== 'none'" class="warn-strip">
        <span>正在进行：<strong>{{ state.status.ongoingOp }}</strong></span>
        <div class="row-gap">
          <button class="mini-action primary-mini" :disabled="conflictChanges.length > 0" @click="state.activeWorktreeId && api.continueOngoingOp(state.activeWorktreeId).then(handleGitOpResult).catch(setError)">继续</button>
          <button v-if="['rebase', 'rebase-interactive', 'cherry-pick'].includes(state.status.ongoingOp)" class="mini-action" @click="state.activeWorktreeId && api.skipOngoingOp(state.activeWorktreeId).then(handleGitOpResult).catch(setError)">跳过</button>
          <button class="mini-action danger-mini" @click="state.activeWorktreeId && api.abortOngoingOp(state.activeWorktreeId).then(handleGitOpResult).catch(setError)">中止</button>
        </div>
      </div>

      <div class="changes-tree" role="tree">
        <template v-if="conflictChanges.length > 0">
          <div class="section-header conflict"><span>冲突 ({{ conflictChanges.length }}) — 双击三方解决</span></div>
          <div v-for="entry in conflictChanges" :key="`conflict:${entry.path}`" class="file-row" tabindex="0" :class="{ selected: state.selectedChangePath === entry.path }" @click="handleRowSelect(entry, 'unstaged')" @dblclick="openConflictTab(entry.path)" @contextmenu="openRowContext($event, entry, 'unstaged')">
            <span class="st-badge st-conflict">U</span>
            <span class="file-name">{{ entry.path }}</span>
            <button class="mini-action" @click.stop="openConflictTab(entry.path)">解决…</button>
          </div>
        </template>

        <div v-if="effectiveCommitMode === 'stage'" class="bar-strip">
          <button class="mini-action" @click="runWithRefresh((wt) => api.stageTrackedOnly(wt))">暂存已跟踪</button>
          <button class="mini-action" @click="runWithRefresh((wt) => api.stageAll(wt))">全部暂存</button>
          <button class="mini-action" @click="state.includeIgnored = !state.includeIgnored; refreshActiveRepo()">{{ state.includeIgnored ? "隐藏忽略" : "显示忽略" }}</button>
        </div>

        <template v-for="sec in treeSections" :key="sec.key">
          <div class="section-header" @click="sec.collapsible && (collapsedSections[sec.key] = !collapsedSections[sec.key])">
            <span>{{ sec.collapsible && collapsedSections[sec.key] ? "▸" : "▾" }} {{ sec.title }} ({{ sec.entries.length }})</span>
            <button v-if="sec.bulkLabel && sec.entries.length > 0" class="mini-action" @click.stop="runWithRefresh((wt) => sec.rowAction === 'unstage' ? api.unstagePaths(wt, sec.entries.map((e) => e.path)) : api.stagePaths(wt, sec.entries.map((e) => e.path)))">{{ sec.bulkLabel }}</button>
          </div>
          <template v-if="!sec.collapsible || !collapsedSections[sec.key]">
            <template v-for="group in sec.groups" :key="`${sec.key}:${group.folder}`">
              <div v-if="group.folder" class="folder-row">
                <input v-if="sec.checkbox" type="checkbox" :checked="folderCheckState(group.entries) === 'all'" :indeterminate="folderCheckState(group.entries) === 'partial'" @change="toggleFolderCheck(group.entries)" />
                <span class="folder-toggle" @click="collapsedFolders[`${sec.key}:${group.folder}`] = !collapsedFolders[`${sec.key}:${group.folder}`]">
                  <Icons name="folder" :size="13" /><span>{{ group.folder }}</span>
                </span>
              </div>
              <template v-if="!collapsedFolders[`${sec.key}:${group.folder}`]">
                <div v-for="entry in group.entries" :key="`${sec.key}:${entry.path}`" class="file-row" :class="{ selected: state.selectedChangePath === entry.path && state.selectedChangeSection === sec.section, indent: Boolean(group.folder) }" tabindex="0" @click="handleRowSelect(entry, sec.section)" @dblclick="openEntryDiff(entry, sec.section)" @keydown="handleRowKeyDown($event, entry, sec.section)" @contextmenu="openRowContext($event, entry, sec.section)">
                  <input v-if="sec.checkbox" type="checkbox" :disabled="entry.isStaged" :checked="isChecked(entry.path)" :indeterminate="isIndeterminate(entry.path)" @click.stop @change="toggleFileCheck(entry)" />
                  <span class="st-badge" :class="statusBadgeClass(entry, sec.section)">{{ statusBadgeLabel(entry, sec.section) }}</span>
                  <span class="file-name" :title="entry.path">{{ fileDisplayName(entry.path) }}</span>
                  <template v-if="sec.checkbox">
                    <span v-if="entry.isStaged" class="tag-pill">已有暂存</span>
                    <span v-else-if="hasLineSelection(entry.path)" class="tag-pill">逐行</span>
                    <span v-else-if="isIndeterminate(entry.path)" class="tag-pill">部分块</span>
                  </template>
                  <button v-if="entry.isUntracked && entry.path.endsWith('/')" class="mini-action" @click.stop="expandUntrackedDirectory(entry.path)">展开</button>
                  <button v-if="sec.rowAction === 'stage'" class="mini-action" @click.stop="runWithRefresh((wt) => api.stagePaths(wt, [entry.path]))">暂存</button>
                  <button v-else-if="sec.rowAction === 'unstage'" class="mini-action" @click.stop="runWithRefresh((wt) => api.unstagePaths(wt, [entry.path]))">取消暂存</button>
                </div>
              </template>
            </template>
            <div v-if="sec.emptyText && sec.entries.length === 0" class="empty-section">{{ sec.emptyText }}</div>
          </template>
        </template>

        <div v-if="effectiveCommitMode === 'checkbox' && trackedChanges.some((e) => e.isStaged)" class="warn-strip">
          <span>检测到已有暂存路径，已禁用其勾选以防混入提交。</span>
          <button class="link-btn" @click="switchCommitMode('stage', 'workspace')">切到暂存区模式</button>
        </div>

        <template v-if="effectiveCommitMode === 'stage' && state.includeIgnored">
          <div class="section-header"><span>▾ 已忽略 ({{ ignoredChanges.length }})</span></div>
          <div v-for="entry in ignoredChanges" :key="`ign:${entry.path}`" class="file-row muted">
            <span class="st-badge st-ignored">!</span><span class="file-name" :title="entry.path">{{ entry.path }}</span>
          </div>
        </template>
      </div>

      <div class="commit-box">
        <div class="amend-row">
          <label class="inline-check">
            <input type="checkbox" :checked="state.amendMode" :disabled="Boolean(state.status?.unborn)" @change="toggleAmend(($event.target as HTMLInputElement).checked)" />
            <span>修订上次提交 (Amend)</span>
          </label>
          <div class="row-gap">
            <button class="mini-action" :disabled="!state.commitMessage.trim()" @click="state.commitMessage = reformatCommitMessage(state.commitMessage); persistDraftNow()">格式化</button>
            <div class="history-wrap">
              <button class="mini-action" @click.stop="historyMenuOpen = !historyMenuOpen; historyMenuOpen && loadCommitMessageHistory()">历史说明 ▾</button>
              <div v-if="historyMenuOpen" class="history-popover" @click.stop>
                <div v-for="item in state.commitMessageHistory" :key="item.id" class="history-item" @click="state.commitMessage = item.message; historyMenuOpen = false; persistDraftNow()">{{ item.message }}</div>
                <div v-if="state.commitMessageHistory.length === 0" class="muted empty-hist">暂无历史提交说明</div>
              </div>
            </div>
          </div>
        </div>
        <textarea ref="messageInputRef" v-model="state.commitMessage" class="commit-textarea" placeholder="输入提交说明（双击上方文件可逐块或逐行选择）" @input="schedulePersistDraft" @compositionstart="isComposing = true" @compositionend="isComposing = false" @keydown="onMessageKeyDown" />
        <div v-if="validationReason" class="muted">{{ validationReason }}</div>
        <div class="row-gap">
          <button class="btn btn-primary" :disabled="Boolean(validationReason)" @click="openCommitPreview(false)">提交</button>
          <button class="btn" :disabled="Boolean(validationReason)" @click="openCommitPreview(true)">提交并推送…</button>
        </div>
      </div>
    </template>

    <template v-else-if="state.leftSubTab === 'stash'">
      <div class="pane-header">
        <span class="strong">Git 储藏 (refs/stash)</span>
        <div class="row-gap">
          <button class="mini-action" @click="quickStashSilently(selectedOrActivePaths())">静默储藏</button>
          <button v-if="state.stashes.length > 0" class="mini-action danger-mini" @click="state.modal = { kind: 'confirmClearStash' }">清空全部</button>
          <button class="btn btn-primary" @click="state.modal = { kind: 'stashSave', targetPaths: selectedOrActivePaths() }">+ 储藏</button>
        </div>
      </div>
      <div class="list-body">
        <div v-for="st in state.stashes" :key="st.reference" class="card-row">
          <div class="strong mono">{{ st.reference }}</div>
          <div class="card-sub">{{ st.message }}</div>
          <div class="row-gap">
            <button class="mini-action" @click="runStashApply(st.reference, false)">应用</button>
            <button class="mini-action" @click="runStashApply(st.reference, true)">弹出</button>
            <button class="mini-action danger-mini" @click="runWithRefresh((wt) => api.stashDrop(wt, st.reference))">删除</button>
          </div>
        </div>
        <div v-if="state.stashes.length === 0" class="empty-section">当前仓库没有 Git Stash 记录</div>
      </div>
    </template>

    <template v-else>
      <div class="pane-header">
        <span class="strong">搁置区 (Shelf · 独立按仓存储)</span>
        <div class="row-gap">
          <button class="mini-action" @click="quickShelveSilently(selectedOrActivePaths())">静默搁置</button>
          <button class="mini-action" @click="state.modal = { kind: 'importPatchShelf' }">导入补丁…</button>
          <button class="btn btn-primary" @click="state.modal = { kind: 'shelve', targetPaths: selectedOrActivePaths() }">+ 搁置</button>
        </div>
      </div>
      <div class="list-body">
        <div v-for="sh in state.shelves" :key="sh.id" class="card-row">
          <div class="strong">{{ sh.name }}</div>
          <div class="card-sub muted">{{ sh.filePaths.length }} 个文件：{{ sh.filePaths.slice(0, 3).join(", ") }}</div>
          <div class="row-gap" style="flex-wrap:wrap">
            <button class="mini-action" @click="state.activeWorktreeId && api.previewShelf(state.activeWorktreeId, sh.id).then((e) => state.modal = { kind: 'shelfPreview', shelfEntry: e }).catch(setError)">预览</button>
            <button class="mini-action" @click="state.modal = { kind: 'renameShelf', targetShelfId: sh.id, targetShelfName: sh.name }">重命名</button>
            <button class="mini-action" @click="runWithRefresh(async (wt) => { state.bannerNotice = await api.unshelve(wt, sh.id, false); })">恢复保留</button>
            <button class="mini-action primary-mini" @click="runWithRefresh(async (wt) => { state.bannerNotice = await api.unshelve(wt, sh.id, true); })">恢复并删除</button>
            <button class="mini-action danger-mini" @click="runWithRefresh((wt) => api.deleteShelf(wt, sh.id))">删除</button>
          </div>
        </div>
        <div v-if="state.shelves.length === 0" class="empty-section">当前工作树没有搁置记录（与 Git Stash 互不混用）</div>
      </div>
    </template>

    <div v-if="contextMenu" class="context-menu" :style="{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }" @click.stop>
      <button class="ctx-item" @click="openEntryDiff(contextMenu.entry, contextMenu.section); contextMenu = null">打开 Diff</button>
      <button class="ctx-item" @click="openFileHistoryTab(contextMenu.entry.path); contextMenu = null">查看文件历史</button>
      <button class="ctx-item" @click="openBlameTab(contextMenu.entry.path); contextMenu = null">查看 Blame</button>
      <button class="ctx-item" @click="copyCtxPath(contextMenu.entry.path)">复制相对路径</button>
      <button class="ctx-item" @click="state.activeWorktreeId && api.revealInFileManager(state.activeWorktreeId, contextMenu.entry.path).catch(setError); contextMenu = null">在文件管理器中显示</button>
      <button class="ctx-item" @click="copyPatchToClipboard([contextMenu.entry.path]); contextMenu = null">复制补丁</button>
      <button class="ctx-item" @click="state.modal = { kind: 'applyPatch' }; contextMenu = null">应用补丁…</button>
      <button v-if="contextMenu.entry.isUntracked && !contextMenu.entry.path.endsWith('/')" class="ctx-item" @click="intentAddCtx(contextMenu.entry.path)">意图跟踪 (add -N)</button>
      <button v-if="!contextMenu.entry.isUntracked && !contextMenu.entry.isConflict" class="ctx-item danger-text" @click="state.modal = { kind: 'confirmRevert', targetPaths: [contextMenu.entry.path] }; contextMenu = null">回滚本地改动…</button>
      <div v-if="state.changelists.length > 0" class="ctx-sep" />
      <button v-for="cl in state.changelists" :key="cl.id" class="ctx-item" @click="moveCtxToChangelist(cl.id, contextMenu.entry.path)">移至列表: {{ cl.name }}</button>
    </div>
  </aside>
</template>

<style scoped>
.changes-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-canvas); min-width: 0; position: relative; }
.subtab-bar { display: flex; background: var(--bg-surface-alt); border-bottom: 1px solid var(--border-subtle); flex-shrink: 0; }
.subtab { flex: 1; padding: 5px 6px; border: none; background: transparent; color: var(--text-muted); cursor: pointer; font-size: 12px; }
.subtab.active { background: var(--bg-surface); color: var(--text-strong); border-bottom: 2px solid var(--accent); }
.pane-header { height: 32px; padding: 0 8px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); display: flex; align-items: center; justify-content: space-between; flex-shrink: 0; gap: 4px; }
.row-gap { display: flex; align-items: center; gap: 5px; }
.bar-strip { padding: 4px 8px; display: flex; align-items: center; flex-wrap: wrap; gap: 6px; border-bottom: 1px solid var(--border-subtle); background: var(--bg-surface-alt); }
.cl-select { flex: 1; min-width: 90px; background: var(--bg-input); border: 1px solid var(--border-strong); border-radius: 3px; padding: 2px 6px; font-size: 12px; }
.warn-strip { padding: 6px 8px; font-size: 11.5px; background: var(--bg-surface-alt); border-bottom: 1px solid var(--border-subtle); color: var(--status-untracked); display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.changes-tree, .list-body { flex: 1; overflow-y: auto; padding: 4px 0; }
.card-row { padding: 8px 10px; border-bottom: 1px solid var(--border-subtle); display: flex; flex-direction: column; gap: 4px; }
.card-sub { font-size: 12px; word-break: break-word; }
.section-header { display: flex; align-items: center; justify-content: space-between; padding: 4px 8px; font-weight: 600; color: var(--text-strong); cursor: pointer; }
.section-header.conflict { color: var(--status-conflict); }
.folder-row { display: flex; align-items: center; gap: 6px; padding: 3px 8px 3px 16px; color: var(--text-muted); }
.folder-toggle { display: inline-flex; align-items: center; gap: 5px; cursor: pointer; }
.file-row { display: flex; align-items: center; gap: 6px; padding: 3px 8px 3px 16px; cursor: pointer; }
.file-row.indent { padding-left: 28px; }
.file-row:hover { background: var(--bg-hover); }
.file-row.selected { background: var(--bg-selected); color: var(--text-strong); }
.file-name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.st-badge { width: 14px; text-align: center; font-weight: 700; font-size: 11px; flex-shrink: 0; }
.st-added { color: var(--status-added); }
.st-deleted { color: var(--status-deleted); }
.st-modified { color: var(--status-modified); }
.st-untracked { color: var(--status-untracked); }
.st-ignored { color: var(--text-muted); }
.st-conflict { color: var(--status-conflict); }
.tag-pill { font-size: 10.5px; padding: 0 5px; border-radius: 3px; background: var(--bg-surface-alt); color: var(--status-untracked); border: 1px solid var(--border-subtle); }
.empty-section { padding: 8px 16px; color: var(--text-muted); font-size: 11.5px; }
.commit-box { border-top: 1px solid var(--border-subtle); padding: 8px; background: var(--bg-surface); display: flex; flex-direction: column; gap: 6px; flex-shrink: 0; }
.amend-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.history-wrap { position: relative; }
.history-popover { position: absolute; bottom: calc(100% + 4px); right: 0; width: 260px; max-height: 200px; overflow-y: auto; background: var(--bg-surface); border: 1px solid var(--border-strong); border-radius: 5px; box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35); z-index: 45; padding: 4px; }
.history-item { padding: 5px 8px; border-radius: 4px; cursor: pointer; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.history-item:hover { background: var(--bg-hover); }
.empty-hist { padding: 8px; text-align: center; }
.commit-textarea { width: 100%; min-height: 86px; resize: vertical; background: var(--bg-input); border: 1px solid var(--border-strong); border-radius: 4px; padding: 6px 8px; color: var(--text-strong); font-family: var(--font-sans); user-select: text; }
.commit-textarea:focus { outline: none; border-color: var(--accent); }
</style>
