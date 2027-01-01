<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { useVirtualizer } from "@tanstack/vue-virtual";
import { DropdownMenuItem, DropdownMenuSeparator } from "reka-ui";
import { api } from "../api/tauri";
import type { DiffHunk, DiffLine } from "../api/types";
import {
  buildDiffVirtualRows, type DiffVirtualHunkRow, type DiffVirtualSplitRow, type DiffVirtualUnifiedRow,
  findDiffSearchMatches,
} from "../utils/diffVirtual";
import { applyHighlightRanges, computeIntralineDiff, type HighlightRange, type StyledSegment } from "../utils/intralineDiff";
import { tokenizeLine } from "../utils/syntaxHighlight";
import {
  closeDiffTab, effectiveCommitMode, openBlameTab, openBlockHistoryTab, openDiffTab,
  openFileHistoryTab, refreshActiveRepo, setError, stagedPaths, state, stepDiffFile, type OpenDiffTab,
} from "../stores/appStore";
import { shortcutHint } from "../composables/useShortcuts";
import FileIcon from "./FileIcon.vue";
import Icons from "./Icons.vue";
import UiDropdown from "./ui/UiDropdown.vue";
import UiTooltip from "./ui/UiTooltip.vue";

const props = defineProps<{ tab: OpenDiffTab }>();

const viewMode = ref<"split" | "unified">("split");
const swapSides = ref(false);
const blockHistOpen = ref(false);
const blockStartLine = ref(1);
const blockEndLine = ref(20);
const activeHunkIdx = ref(0);
const diffScrollRef = ref<HTMLDivElement | null>(null);
const searchOpen = ref(false);
const searchInputRef = ref<HTMLInputElement | null>(null);
const searchQuery = ref("");
const activeMatchIdx = ref(0);
const stageLineSelection = ref<Record<string, number[]>>({});

const MAX_SEG_CACHE = 2500;
let cachedDiffIdentity: unknown = null;
const splitSegCache = new Map<string, { firstSegs: StyledSegment[]; secondSegs: StyledSegment[] }>();
const unifiedSegCache = new Map<string, StyledSegment[]>();

function ensureSegCacheForCurrentDiff() {
  if (cachedDiffIdentity !== props.tab.diff) {
    cachedDiffIdentity = props.tab.diff;
    splitSegCache.clear();
    unifiedSegCache.clear();
  }
}

watch(searchQuery, () => { activeMatchIdx.value = 0; });
function focusSearch() {
  searchOpen.value = true;
  void nextTick(() => searchInputRef.value?.focus());
}

function closeSearch() {
  if (!searchOpen.value) return false;
  searchOpen.value = false;
  searchQuery.value = "";
  return true;
}

const targetBadge = computed(() => ({
  worktreeVsHead: "HEAD ↔ 工作区",
  indexVsHead: "HEAD ↔ 索引区",
  worktreeVsIndex: "索引区 ↔ 工作区",
  untracked: "未跟踪新文件",
  commitVsParent: "历史提交（只读）",
  revisionRange: "版本比较（只读）",
}[props.tab.target.kind]));

const fileAlreadyStagedInCheckboxMode = computed(() => {
  if (effectiveCommitMode.value !== "checkbox" || !props.tab.diff) return false;
  return stagedPaths.value.has(props.tab.diff.path);
});

const canEditCheckboxLines = computed(() =>
  Boolean(props.tab.diff) && !props.tab.diff?.readOnly && effectiveCommitMode.value === "checkbox" &&
  !fileAlreadyStagedInCheckboxMode.value && props.tab.target.kind === "worktreeVsHead",
);
const canEditStageLines = computed(() =>
  Boolean(props.tab.diff) && !props.tab.diff?.readOnly && effectiveCommitMode.value === "stage" &&
  (props.tab.target.kind === "worktreeVsIndex" || props.tab.target.kind === "indexVsHead"),
);
const canSelectLines = computed(() => canEditCheckboxLines.value || canEditStageLines.value);

const changedIndicesByHunk = computed(() => {
  const map: Record<string, number[]> = {};
  for (const hunk of props.tab.diff?.hunks ?? []) {
    const arr: number[] = [];
    for (let i = 0; i < hunk.lines.length; i += 1) {
      if (hunk.lines[i].kind === "add" || hunk.lines[i].kind === "delete") arr.push(i);
    }
    map[hunk.id] = arr;
  }
  return map;
});

const selectedLineSets = computed<Record<string, Set<number>>>(() => {
  const diff = props.tab.diff;
  if (!diff) return {};
  const sets: Record<string, Set<number>> = {};
  if (canEditCheckboxLines.value) {
    const path = diff.path;
    const allFile = Boolean(state.checkedFiles[path]);
    const fullHunks = new Set(state.checkedHunks[path] ?? []);
    for (const hunk of diff.hunks) {
      sets[hunk.id] = allFile || fullHunks.has(hunk.id)
        ? new Set(changedIndicesByHunk.value[hunk.id] ?? [])
        : new Set(state.checkedLines[path]?.[hunk.id] ?? []);
    }
  } else if (canEditStageLines.value) {
    for (const hunk of diff.hunks) sets[hunk.id] = new Set(stageLineSelection.value[hunk.id] ?? []);
  }
  return sets;
});

function commitCheckboxLineMap(diff: NonNullable<OpenDiffTab["diff"]>, map: Record<string, Set<number>>) {
  const path = diff.path;
  const fullHunks: string[] = [];
  let hasPartial = false;
  let totalSelected = 0;

  for (const hunk of diff.hunks) {
    const allChanged = changedIndicesByHunk.value[hunk.id] ?? [];
    const chosen = map[hunk.id] ?? new Set<number>();
    totalSelected += chosen.size;
    if (allChanged.length > 0 && chosen.size === allChanged.length) fullHunks.push(hunk.id);
    else if (chosen.size > 0) hasPartial = true;
  }

  delete state.checkedFiles[path];
  delete state.checkedHunks[path];
  delete state.checkedLines[path];
  if (totalSelected === 0) return;
  if (!hasPartial && fullHunks.length === diff.hunks.length && diff.hunks.length > 0) {
    state.checkedFiles[path] = true;
    return;
  }
  if (!hasPartial) {
    state.checkedHunks[path] = fullHunks;
    return;
  }
  const nextLines: Record<string, number[]> = {};
  for (const hunk of diff.hunks) {
    const chosen = Array.from(map[hunk.id] ?? []).sort((a, b) => a - b);
    if (chosen.length > 0) nextLines[hunk.id] = chosen;
  }
  state.checkedLines[path] = nextLines;
}

const isHunkChecked = (hunk: DiffHunk) => {
  const all = changedIndicesByHunk.value[hunk.id] ?? [];
  return all.length > 0 && (selectedLineSets.value[hunk.id]?.size ?? 0) === all.length;
};
const isHunkIndeterminate = (hunk: DiffHunk) => {
  const sz = selectedLineSets.value[hunk.id]?.size ?? 0;
  return sz > 0 && sz < (changedIndicesByHunk.value[hunk.id]?.length ?? 0);
};
const isLineChecked = (hunkId: string, lineIdx: number | null) =>
  lineIdx !== null && Boolean(selectedLineSets.value[hunkId]?.has(lineIdx));

function toggleHunkCheckbox(hunk: DiffHunk) {
  const diff = props.tab.diff;
  if (!diff || !canEditCheckboxLines.value) return;
  const map: Record<string, Set<number>> = {};
  for (const h of diff.hunks) map[h.id] = new Set(selectedLineSets.value[h.id] ?? []);
  const all = changedIndicesByHunk.value[hunk.id] ?? [];
  map[hunk.id] = isHunkChecked(hunk) ? new Set() : new Set(all);
  commitCheckboxLineMap(diff, map);
}

function toggleLineCheckbox(hunk: DiffHunk, lineIdx: number | null) {
  const diff = props.tab.diff;
  if (lineIdx === null || !diff) return;
  if (canEditCheckboxLines.value) {
    const map: Record<string, Set<number>> = {};
    for (const h of diff.hunks) map[h.id] = new Set(selectedLineSets.value[h.id] ?? []);
    const set = map[hunk.id] ?? new Set<number>();
    if (set.has(lineIdx)) set.delete(lineIdx);
    else set.add(lineIdx);
    map[hunk.id] = set;
    commitCheckboxLineMap(diff, map);
  } else if (canEditStageLines.value) {
    const next = { ...stageLineSelection.value };
    const set = new Set(next[hunk.id] ?? []);
    if (set.has(lineIdx)) set.delete(lineIdx);
    else set.add(lineIdx);
    if (set.size === 0) delete next[hunk.id];
    else next[hunk.id] = Array.from(set).sort((a, b) => a - b);
    stageLineSelection.value = next;
  }
}

const totalSelectedStageLines = computed(() => Object.values(stageLineSelection.value).reduce((s, a) => s + a.length, 0));

async function runDiffMutation(fn: () => Promise<void>) {
  const gen = state.viewGen, tab = props.tab;
  try {
    await fn();
    if (gen !== state.viewGen) return;
    stageLineSelection.value = {};
    await refreshActiveRepo();
    if (gen === state.viewGen && state.activeCenterTabId === tab.id && state.centerTabs.includes(tab)) {
      await openDiffTab(tab.title, tab.target, tab.source);
    }
  } catch (err) { if (gen === state.viewGen) setError(err); }
}

function applyStageLinesSelection(hunkId?: string) {
  const wtId = state.activeWorktreeId;
  const diff = props.tab.diff;
  if (!wtId || !diff) return;
  const subset = hunkId ? (stageLineSelection.value[hunkId]?.length ? { [hunkId]: stageLineSelection.value[hunkId] } : {}) : stageLineSelection.value;
  if (Object.keys(subset).length === 0) return;
  if (props.tab.target.kind === "worktreeVsIndex") void runDiffMutation(() => api.stageLines(wtId, diff.path, subset));
  else if (props.tab.target.kind === "indexVsHead") void runDiffMutation(() => api.unstageLines(wtId, diff.path, subset));
}

const stageSingleHunk = (hunkId: string) =>
  state.activeWorktreeId && props.tab.diff && runDiffMutation(() => api.stageHunk(state.activeWorktreeId!, props.tab.diff!.path, hunkId));
const unstageSingleHunk = (hunkId: string) =>
  state.activeWorktreeId && props.tab.diff && runDiffMutation(() => api.unstageHunk(state.activeWorktreeId!, props.tab.diff!.path, hunkId));
const switchPair = (kind: "worktreeVsHead" | "indexVsHead" | "worktreeVsIndex") =>
  openDiffTab(props.tab.title, { kind, path: props.tab.target.path }, props.tab.source);

async function toggleDiffDisplayOption(key: "syntaxHighlighting" | "showWhitespace") {
  state.settings[key] = key === "syntaxHighlighting" ? state.settings.syntaxHighlighting === false : !state.settings.showWhitespace;
  try { await api.updateSettings(state.settings); } catch (err) { setError(err); }
}

function buildSegments(text: string | undefined, filePath: string, useSyntax: boolean, showWs: boolean, ranges?: HighlightRange[], wordCls?: string): StyledSegment[] {
  if (!text) return [];
  let tokens: StyledSegment[] = useSyntax ? tokenizeLine(text, filePath) : [{ text, cls: null }];
  if (ranges && ranges.length > 0 && wordCls) tokens = applyHighlightRanges(tokens, ranges, wordCls);
  if (!showWs) return tokens;
  const out: StyledSegment[] = [];
  for (const tok of tokens) {
    let buf = "";
    let ws = "";
    const flushB = () => { if (buf) { out.push({ text: buf, cls: tok.cls }); buf = ""; } };
    const flushW = () => { if (ws) { out.push({ text: ws, cls: tok.cls ? `${tok.cls} ws-mark` : "ws-mark" }); ws = ""; } };
    for (let i = 0; i < tok.text.length; i += 1) {
      const ch = tok.text[i];
      if (ch === " ") { flushB(); ws += "·"; }
      else if (ch === "\t") { flushB(); ws += "→   "; }
      else { flushW(); buf += ch; }
    }
    flushW();
    flushB();
  }
  return out;
}

const flatDiffData = computed(() => {
  const diff = props.tab.diff;
  if (!diff || diff.isBinary || diff.isTruncated || diff.hunks.length === 0) {
    return { rows: [], hunkRowIndices: [] };
  }
  return buildDiffVirtualRows(diff.hunks, viewMode.value, swapSides.value);
});

const flatDiffRows = computed(() => flatDiffData.value.rows);
const hunkRowIndices = computed(() => flatDiffData.value.hunkRowIndices);

const diffVirtualizer = useVirtualizer(computed(() => ({
  count: flatDiffRows.value.length,
  getScrollElement: () => diffScrollRef.value,
  estimateSize: (i: number) => flatDiffRows.value[i]?.kind === "hunk" ? 30 : 19,
  overscan: 18,
  getItemKey: (i: number) => flatDiffRows.value[i]?.key ?? i,
})));

const measureDiffRow = (el: unknown) => {
  if (el instanceof HTMLElement) {
    diffVirtualizer.value.measureElement(el);
  }
};

watch(() => props.tab.diff, (nextDiff, prevDiff) => {
  cachedDiffIdentity = nextDiff;
  splitSegCache.clear();
  unifiedSegCache.clear();
  stageLineSelection.value = {};
  activeHunkIdx.value = 0;
  activeMatchIdx.value = 0;
  const targetChanged = nextDiff?.path !== prevDiff?.path || nextDiff?.target.kind !== prevDiff?.target.kind;
  void nextTick(() => {
    if (targetChanged && diffScrollRef.value) diffScrollRef.value.scrollTop = 0;
    diffVirtualizer.value.measure();
  });
});

watch([viewMode, swapSides], () => {
  activeMatchIdx.value = 0;
  void nextTick(() => diffVirtualizer.value.measure());
});

function segmentsForLine(
  line: DiffLine | null,
  pairedOld: DiffLine | null,
  pairedNew: DiffLine | null,
  path: string,
  useSyntax: boolean,
  showWs: boolean,
): StyledSegment[] {
  if (!line) return [];
  if (pairedOld && pairedNew) {
    const intra = computeIntralineDiff(pairedOld.text, pairedNew.text);
    const isDelete = line.kind === "delete";
    return buildSegments(
      line.text,
      path,
      useSyntax,
      showWs,
      isDelete ? intra.oldRanges : intra.newRanges,
      isDelete ? "word-del" : "word-add",
    );
  }
  return buildSegments(line.text, path, useSyntax, showWs);
}

function getSplitSegments(row: DiffVirtualSplitRow): { firstSegs: StyledSegment[]; secondSegs: StyledSegment[] } {
  ensureSegCacheForCurrentDiff();
  const useSyntax = state.settings.syntaxHighlighting !== false;
  const showWs = Boolean(state.settings.showWhitespace);
  const path = props.tab.target.path;
  const cacheKey = `${useSyntax ? 1 : 0}:${showWs ? 1 : 0}:${path}:${row.key}`;
  const hit = splitSegCache.get(cacheKey);
  if (hit) return hit;

  if (row.first && row.first === row.second) {
    const segs = buildSegments(row.first.text, path, useSyntax, showWs);
    const entry = { firstSegs: segs, secondSegs: segs };
    if (splitSegCache.size >= MAX_SEG_CACHE) splitSegCache.clear();
    splitSegCache.set(cacheKey, entry);
    return entry;
  }

  const intra = row.pairedOld && row.pairedNew ? computeIntralineDiff(row.pairedOld.text, row.pairedNew.text) : null;
  const segsForSide = (line: DiffLine | null) => {
    if (!line) return [];
    if (!intra) return buildSegments(line.text, path, useSyntax, showWs);
    const isDel = line.kind === "delete";
    return buildSegments(
      line.text,
      path,
      useSyntax,
      showWs,
      isDel ? intra.oldRanges : intra.newRanges,
      isDel ? "word-del" : "word-add",
    );
  };

  const entry = { firstSegs: segsForSide(row.first), secondSegs: segsForSide(row.second) };
  if (splitSegCache.size >= MAX_SEG_CACHE) splitSegCache.clear();
  splitSegCache.set(cacheKey, entry);
  return entry;
}

function getUnifiedSegments(row: DiffVirtualUnifiedRow): StyledSegment[] {
  ensureSegCacheForCurrentDiff();
  const useSyntax = state.settings.syntaxHighlighting !== false;
  const showWs = Boolean(state.settings.showWhitespace);
  const path = props.tab.target.path;
  const cacheKey = `${useSyntax ? 1 : 0}:${showWs ? 1 : 0}:${path}:${row.key}`;
  const hit = unifiedSegCache.get(cacheKey);
  if (hit) return hit;

  const segs = segmentsForLine(row.line, row.pairedOld, row.pairedNew, path, useSyntax, showWs);
  if (unifiedSegCache.size >= MAX_SEG_CACHE) unifiedSegCache.clear();
  unifiedSegCache.set(cacheKey, segs);
  return segs;
}

const normSearch = computed(() => searchQuery.value.trim().toLowerCase());
const matchesSearch = (text: string | undefined) => Boolean(normSearch.value && text && text.toLowerCase().includes(normSearch.value));

const searchHits = computed(() => findDiffSearchMatches(flatDiffRows.value, searchQuery.value));
const totalMatches = computed(() => searchHits.value.length);
const activeHit = computed(() => searchHits.value[activeMatchIdx.value] ?? null);

function isActiveHit(rowIndex: number, side: "first" | "second" | "unified"): boolean {
  const hit = activeHit.value;
  return Boolean(hit && hit.rowIndex === rowIndex && hit.side === side);
}

function onSearchEnter(event: KeyboardEvent) {
  if (event.isComposing || event.keyCode === 229 || event.ctrlKey || event.metaKey || event.altKey) return;
  event.preventDefault();
  jumpSearchMatch(event.shiftKey ? -1 : 1);
}

function jumpSearchMatch(delta: number) {
  if (!searchOpen.value) return focusSearch();
  const hits = searchHits.value;
  if (hits.length === 0) return;
  activeMatchIdx.value = (activeMatchIdx.value + delta + hits.length) % hits.length;
  const target = hits[activeMatchIdx.value];
  if (target) diffVirtualizer.value.scrollToIndex(target.rowIndex, { align: "center" });
}

function jumpHunk(delta: number) {
  const total = hunkRowIndices.value.length;
  if (total === 0) return;
  activeHunkIdx.value = Math.max(0, Math.min(total - 1, activeHunkIdx.value + delta));
  const rowIndex = hunkRowIndices.value[activeHunkIdx.value];
  if (rowIndex !== undefined) diffVirtualizer.value.scrollToIndex(rowIndex, { align: "start" });
}

function openSelectedBlockHistory() {
  const start = Math.max(1, Math.floor(blockStartLine.value || 1));
  const end = Math.max(start, Math.floor(blockEndLine.value || start));
  const rev = props.tab.target.kind === "commitVsParent" ? props.tab.target.commitOid : null;
  blockHistOpen.value = false;
  void openBlockHistoryTab(props.tab.target.path, start, end, rev);
}

function toggleView() {
  viewMode.value = viewMode.value === "split" ? "unified" : "split";
}

defineExpose({ focusSearch, closeSearch, jumpHunk, jumpSearchMatch, toggleView });
</script>

<template>
  <section class="diff-pane">
    <div class="diff-header">
      <div class="diff-title-wrap">
        <FileIcon :path="tab.target.path" :size="15" />
        <span class="mono diff-path" :title="tab.target.path">{{ tab.target.path }}</span>
        <span class="badge">{{ targetBadge }}</span>
        <div v-if="!tab.diff?.readOnly && tab.target.kind !== 'untracked'" class="pair-switcher">
          <button
            v-for="[k, lbl] in ([['indexVsHead', 'HEAD ↔ 索引区'], ['worktreeVsIndex', '索引区 ↔ 工作区'], ['worktreeVsHead', 'HEAD ↔ 工作区']] as const)"
            :key="k"
            class="seg-btn"
            :class="{ active: tab.target.kind === k }"
            @click="switchPair(k)"
          >
            {{ lbl }}
          </button>
        </div>
      </div>

      <div class="diff-tools">
        <button v-if="canEditStageLines && totalSelectedStageLines > 0" class="mini-action primary-mini" @click="applyStageLinesSelection()">
          {{ tab.target.kind === "worktreeVsIndex" ? `+ 加入所选行 (${totalSelectedStageLines})` : `− 移出所选行 (${totalSelectedStageLines})` }}
        </button>
        <UiTooltip text="上一个文件" :shortcut="shortcutHint('prevDiffFile')" side="bottom">
          <button class="icon-btn sm" aria-label="上一个文件" @click="stepDiffFile(-1)"><Icons name="arrow-left" :size="14" /></button>
        </UiTooltip>
        <UiTooltip text="下一个文件" :shortcut="shortcutHint('nextDiffFile')" side="bottom">
          <button class="icon-btn sm" aria-label="下一个文件" @click="stepDiffFile(1)"><Icons name="arrow-right" :size="14" /></button>
        </UiTooltip>
        <span class="tool-sep" />
        <UiTooltip text="上一个代码块" :shortcut="shortcutHint('prevHunk')" side="bottom">
          <button class="icon-btn sm" aria-label="上一个代码块" @click="jumpHunk(-1)"><Icons name="arrow-up" :size="14" /></button>
        </UiTooltip>
        <UiTooltip text="下一个代码块" :shortcut="shortcutHint('nextHunk')" side="bottom">
          <button class="icon-btn sm" aria-label="下一个代码块" @click="jumpHunk(1)"><Icons name="arrow-down" :size="14" /></button>
        </UiTooltip>
        <span class="tool-sep" />
        <UiTooltip text="在差异中搜索" :shortcut="shortcutHint('search')" side="bottom">
          <button class="icon-btn sm" :class="{ active: searchOpen }" aria-label="在差异中搜索" @click="searchOpen ? closeSearch() : focusSearch()"><Icons name="search" :size="14" /></button>
        </UiTooltip>
        <UiTooltip :shortcut="shortcutHint('toggleDiffView')" :text="viewMode === 'split' ? '切换到统一视图' : '切换到双栏对比'" side="bottom">
          <button class="icon-btn sm" :class="{ active: viewMode === 'unified' }" :aria-label="viewMode === 'split' ? '切换到统一视图' : '切换到双栏对比'" @click="toggleView">
            <Icons :name="viewMode === 'split' ? 'side-by-side' : 'unified'" :size="14" />
          </button>
        </UiTooltip>
        <UiTooltip v-if="viewMode === 'split'" text="交换左右侧" side="bottom">
          <button class="icon-btn sm" :class="{ active: swapSides }" aria-label="交换左右侧" @click="swapSides = !swapSides">
            <Icons name="swap" :size="14" />
          </button>
        </UiTooltip>

        <UiDropdown align="end" :width="290" tooltip="更多差异工具" tooltip-side="bottom">
          <template #trigger>
            <button class="icon-btn sm" aria-label="更多差异工具"><Icons name="more-v" :size="14" /></button>
          </template>
          <DropdownMenuItem class="ui-menu-item" @select="openFileHistoryTab(tab.target.path)">查看文件历史<span class="ui-menu-shortcut">{{ shortcutHint('fileHistory') }}</span></DropdownMenuItem>
          <DropdownMenuItem class="ui-menu-item" @select="blockHistOpen = !blockHistOpen">查看选区行历史 (-L)…</DropdownMenuItem>
          <DropdownMenuItem class="ui-menu-item" @select="openBlameTab(tab.target.path, tab.target.kind === 'commitVsParent' ? tab.target.commitOid : null)">查看代码追溯 (Blame)<span class="ui-menu-shortcut">{{ shortcutHint('blame') }}</span></DropdownMenuItem>
          <template v-if="!tab.diff?.readOnly">
            <DropdownMenuSeparator class="ui-menu-sep" />
            <DropdownMenuItem class="ui-menu-item" @select="state.activeWorktreeId && api.revealInFileManager(state.activeWorktreeId, tab.target.path).catch(setError)">在文件管理器中显示</DropdownMenuItem>
            <DropdownMenuItem class="ui-menu-item" @select="state.activeWorktreeId && api.launchExternalDiff(state.activeWorktreeId, tab.target.path).catch(setError)">在外部工具中打开</DropdownMenuItem>
          </template>
          <DropdownMenuSeparator class="ui-menu-sep" />
          <DropdownMenuItem class="ui-menu-item" @select="toggleDiffDisplayOption('syntaxHighlighting')">
            <span>语法高亮</span>
            <Icons v-if="state.settings.syntaxHighlighting !== false" name="check" :size="12" />
          </DropdownMenuItem>
          <DropdownMenuItem class="ui-menu-item" @select="toggleDiffDisplayOption('showWhitespace')">
            <span>显示空白字符</span>
            <Icons v-if="state.settings.showWhitespace" name="check" :size="12" />
          </DropdownMenuItem>
        </UiDropdown>

        <UiTooltip text="关闭差异标签" :shortcut="shortcutHint('closeTab')" side="bottom">
          <button class="icon-btn sm" aria-label="关闭差异标签" @click="closeDiffTab(tab.id)"><Icons name="close" :size="14" /></button>
        </UiTooltip>
      </div>
    </div>

    <div v-if="searchOpen" class="diff-search-bar">
      <input ref="searchInputRef" v-model="searchQuery" class="input diff-search-input" placeholder="在当前差异中搜索…" @keydown.enter="onSearchEnter" />
      <span class="muted">{{ normSearch ? `${totalMatches > 0 ? activeMatchIdx + 1 : 0} / ${totalMatches}` : "输入关键词" }}</span>
      <UiTooltip text="上一个" :shortcut="shortcutHint('prevMatch')" side="bottom">
        <button class="icon-btn sm" aria-label="上一个" @click="jumpSearchMatch(-1)"><Icons name="arrow-up" :size="13" /></button>
      </UiTooltip>
      <UiTooltip text="下一个" :shortcut="shortcutHint('nextMatch')" side="bottom">
        <button class="icon-btn sm" aria-label="下一个" @click="jumpSearchMatch(1)"><Icons name="arrow-down" :size="13" /></button>
      </UiTooltip>
      <UiTooltip text="关闭搜索" shortcut="Esc" side="bottom">
        <button class="icon-btn sm" aria-label="关闭搜索" @click="closeSearch"><Icons name="close" :size="13" /></button>
      </UiTooltip>
    </div>

    <div v-if="blockHistOpen" class="diff-search-bar">
      <span class="muted">行号范围：</span>
      <input v-model.number="blockStartLine" type="number" min="1" class="input line-num-in" />
      <span class="muted">–</span>
      <input v-model.number="blockEndLine" type="number" min="1" class="input line-num-in" />
      <button class="btn btn-primary" @click="openSelectedBlockHistory">查看选区历史 (-L)</button>
      <button class="icon-btn sm" @click="blockHistOpen = false"><Icons name="close" :size="13" /></button>
    </div>

    <div v-if="tab.loading" class="placeholder">正在读取差异内容…</div>
    <div v-else-if="tab.error" class="placeholder error">{{ tab.error }}</div>
    <div v-else-if="tab.diff" ref="diffScrollRef" class="diff-scroll">
      <div v-if="tab.diff.isBinary || tab.diff.isTruncated" class="guard-card">
        <div class="strong">{{ tab.diff.isBinary ? "二进制文件" : "超大文件安全截断保护" }}</div>
        <div class="muted">体积：{{ (tab.diff.fileSizeBytes / 1024).toFixed(1) }} KiB · 行数：{{ tab.diff.lineCount }}</div>
        <div class="guard-reason">{{ tab.diff.truncateReason }}</div>
        <div class="muted">已禁止从截断预览生成补丁；请使用外部比较工具处理或按整文件提交。</div>
        <div v-if="!tab.diff.readOnly">
          <button class="btn btn-primary" @click="state.activeWorktreeId && api.launchExternalDiff(state.activeWorktreeId, tab.target.path).catch(setError)">启动外部对比工具</button>
        </div>
      </div>

      <div v-else-if="tab.diff.hunks.length === 0" class="placeholder">文件内容无差异（仅模式变化或空文件）</div>

      <div v-else class="diff-vlist" :style="{ height: `${diffVirtualizer.getTotalSize()}px` }">
        <div
          v-for="vItem in diffVirtualizer.getVirtualItems()"
          :key="String(vItem.key)"
          :ref="measureDiffRow"
          :data-index="vItem.index"
          class="diff-vrow"
          :style="{ transform: `translateY(${vItem.start}px)` }"
        >
          <template v-if="flatDiffRows[vItem.index]?.kind === 'hunk'">
            <div
              v-for="row in [flatDiffRows[vItem.index] as DiffVirtualHunkRow]"
              :key="row.key"
              class="hunk-header"
              :class="{ 'has-top': row.hunkIdx > 0 }"
            >
              <div class="hunk-meta">
                <label v-if="canEditCheckboxLines" class="inline-check strong">
                  <input
                    type="checkbox"
                    :checked="isHunkChecked(row.hunk)"
                    :indeterminate="isHunkIndeterminate(row.hunk)"
                    @change="toggleHunkCheckbox(row.hunk)"
                  />
                  <span>选入本次提交</span>
                </label>
                <button
                  v-if="!tab.diff.readOnly && effectiveCommitMode === 'stage' && tab.target.kind === 'worktreeVsIndex'"
                  class="mini-action"
                  @click="stageSingleHunk(row.hunk.id)"
                >+ 将此块加入索引</button>
                <button
                  v-if="canEditStageLines && tab.target.kind === 'worktreeVsIndex' && (stageLineSelection[row.hunk.id]?.length ?? 0) > 0"
                  class="mini-action primary-mini"
                  @click="applyStageLinesSelection(row.hunk.id)"
                >+ 加入所选行 ({{ stageLineSelection[row.hunk.id]?.length ?? 0 }})</button>
                <button
                  v-if="!tab.diff.readOnly && effectiveCommitMode === 'stage' && tab.target.kind === 'indexVsHead'"
                  class="mini-action"
                  @click="unstageSingleHunk(row.hunk.id)"
                >− 将此块移出索引</button>
                <button
                  v-if="canEditStageLines && tab.target.kind === 'indexVsHead' && (stageLineSelection[row.hunk.id]?.length ?? 0) > 0"
                  class="mini-action primary-mini"
                  @click="applyStageLinesSelection(row.hunk.id)"
                >− 移出所选行 ({{ stageLineSelection[row.hunk.id]?.length ?? 0 }})</button>
                <span class="mono muted">{{ row.hunk.header }}</span>
              </div>
            </div>
          </template>

          <template v-else-if="flatDiffRows[vItem.index]?.kind === 'split'">
            <div
              v-for="row in [flatDiffRows[vItem.index] as DiffVirtualSplitRow]"
              :key="row.key"
              class="diff-split-row mono"
              :class="{ 'has-chk': canSelectLines }"
            >
              <div v-if="canSelectLines" class="line-chk">
                <input
                  v-if="row.first && row.first.kind === row.firstSelectKind"
                  type="checkbox"
                  :checked="isLineChecked(row.hunk.id, row.firstIdx)"
                  @change="toggleLineCheckbox(row.hunk, row.firstIdx)"
                />
              </div>
              <div class="ln" :class="row.first ? `ln-${row.first.kind}` : 'ln-empty'">{{ row.firstLn ?? "" }}</div>
              <div
                class="code"
                :class="[
                  row.first ? `code-${row.first.kind}` : 'code-empty',
                  matchesSearch(row.first?.text) ? 'code-match' : '',
                  isActiveHit(vItem.index, 'first') ? 'code-match-active' : '',
                ]"
              >
                <template v-for="(seg, sIdx) in getSplitSegments(row).firstSegs" :key="sIdx">
                  <span v-if="seg.cls" :class="seg.cls">{{ seg.text }}</span>
                  <template v-else>{{ seg.text }}</template>
                </template>
              </div>
              <div v-if="canSelectLines" class="line-chk">
                <input
                  v-if="row.second && row.second.kind === row.secondSelectKind"
                  type="checkbox"
                  :checked="isLineChecked(row.hunk.id, row.secondIdx)"
                  @change="toggleLineCheckbox(row.hunk, row.secondIdx)"
                />
              </div>
              <div class="ln" :class="row.second ? `ln-${row.second.kind}` : 'ln-empty'">{{ row.secondLn ?? "" }}</div>
              <div
                class="code"
                :class="[
                  row.second ? `code-${row.second.kind}` : 'code-empty',
                  row.second !== row.first && matchesSearch(row.second?.text) ? 'code-match' : '',
                  isActiveHit(vItem.index, 'second') ? 'code-match-active' : '',
                ]"
              >
                <template v-for="(seg, sIdx) in getSplitSegments(row).secondSegs" :key="sIdx">
                  <span v-if="seg.cls" :class="seg.cls">{{ seg.text }}</span>
                  <template v-else>{{ seg.text }}</template>
                </template>
              </div>
            </div>
          </template>

          <template v-else-if="flatDiffRows[vItem.index]?.kind === 'unified'">
            <div
              v-for="row in [flatDiffRows[vItem.index] as DiffVirtualUnifiedRow]"
              :key="row.key"
              class="diff-unified-row mono"
              :class="{ 'has-chk': canSelectLines }"
            >
              <div v-if="canSelectLines" class="line-chk">
                <input
                  v-if="row.line.kind === 'add' || row.line.kind === 'delete'"
                  type="checkbox"
                  :checked="isLineChecked(row.hunk.id, row.lineIdx)"
                  @change="toggleLineCheckbox(row.hunk, row.lineIdx)"
                />
              </div>
              <div class="ln">{{ row.line.oldLine ?? "" }}</div>
              <div class="ln">{{ row.line.newLine ?? "" }}</div>
              <div class="prefix">{{ row.line.kind === "add" ? "+" : row.line.kind === "delete" ? "-" : " " }}</div>
              <div
                class="code unified"
                :class="[
                  `code-${row.line.kind}`,
                  matchesSearch(row.line.text) ? 'code-match' : '',
                  isActiveHit(vItem.index, 'unified') ? 'code-match-active' : '',
                ]"
              >
                <template v-for="(seg, sIdx) in getUnifiedSegments(row)" :key="sIdx">
                  <span v-if="seg.cls" :class="seg.cls">{{ seg.text }}</span>
                  <template v-else>{{ seg.text }}</template>
                </template>
              </div>
            </div>
          </template>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.diff-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-island); min-width: 0; }
.diff-header { height: 36px; display: flex; align-items: center; justify-content: space-between; padding: 0 10px; background: var(--bg-island); border-bottom: 1px solid var(--border-subtle); gap: 8px; flex-shrink: 0; }
.diff-title-wrap { display: flex; align-items: center; gap: 7px; min-width: 0; flex: 1; overflow: hidden; }
.diff-path { color: var(--text-strong); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12.5px; min-width: 60px; }
.pair-switcher { display: inline-flex; padding: 2px; border-radius: 6px; background: var(--bg-surface); border: 1px solid var(--border-subtle); gap: 2px; white-space: nowrap; flex-shrink: 0; }
.seg-btn { border: none; background: transparent; border-radius: 4px; padding: 1px 7px; font-size: 11px; color: var(--text-muted); cursor: pointer; white-space: nowrap; flex-shrink: 0; }
.seg-btn:hover { color: var(--text-strong); }
.seg-btn.active { background: var(--tab-active-bg); color: var(--text-strong); }
.diff-tools { display: flex; align-items: center; gap: 2px; flex-shrink: 0; }
.icon-btn.sm { width: 24px; height: 24px; border-radius: 5px; }
.tool-sep { width: 1px; height: 14px; background: var(--border-subtle); margin: 0 3px; flex-shrink: 0; }
.diff-search-bar { display: flex; align-items: center; gap: 6px; padding: 5px 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); }
.diff-search-input { width: 240px; height: 24px; }
.diff-scroll { flex: 1; overflow: auto; user-select: text; position: relative; }
.diff-vlist { position: relative; width: 100%; }
.diff-vrow { position: absolute; top: 0; left: 0; width: 100%; }
.guard-card { margin: 28px auto; max-width: 520px; padding: 18px; background: var(--bg-surface); border: 1px solid var(--border-control); border-radius: 10px; display: flex; flex-direction: column; gap: 8px; }
.guard-reason { color: var(--status-warning); }
.hunk-header { padding: 5px 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); }
.hunk-header.has-top { border-top: 1px solid var(--border-subtle); }
.hunk-meta { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.diff-split-row {
  display: grid;
  grid-template-columns: 46px minmax(0, 1fr) 46px minmax(0, 1fr);
  font-size: 12px;
  line-height: 1.48;
}
.diff-split-row.has-chk {
  grid-template-columns: 24px 46px minmax(0, 1fr) 24px 46px minmax(0, 1fr);
}
.diff-unified-row {
  display: grid;
  grid-template-columns: 46px 46px 18px minmax(0, 1fr);
  font-size: 12px;
  line-height: 1.48;
}
.diff-unified-row.has-chk {
  grid-template-columns: 24px 46px 46px 18px minmax(0, 1fr);
}
.line-chk { display: flex; align-items: center; justify-content: center; user-select: none; }
.code { min-width: 0; }
.code-match { outline: 1px solid rgba(228, 173, 95, 0.55); background: rgba(228, 173, 95, 0.2); }
.code-match-active { outline: 1px solid var(--status-warning); background: rgba(228, 173, 95, 0.38); }
.line-num-in { width: 72px; height: 24px; }
</style>
