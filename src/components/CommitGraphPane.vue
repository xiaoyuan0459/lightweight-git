<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import {
  ContextMenuContent, ContextMenuItem, ContextMenuPortal, ContextMenuRoot,
  ContextMenuSeparator, ContextMenuTrigger,
} from "reka-ui";
import { api } from "../api/tauri";
import type { CommitRow, LogAuthor, RebaseAction } from "../api/types";
import {
  compareSelectedCommits, createFixupForCommit, handleGitOpResult,
  DEFAULT_FILTER, loadLogAuthors, loadMoreLog, loadMoreLogTab, openAdditionalLogTab, openBrowseTreeTab,
  openInteractiveRebaseModal, openPushUpToCommitPreview, openResetPreviewModal, openRewordModal,
  refreshCherryPickedHighlights, reloadLog, reloadLogTab, selectCommit, setError,
  state, uncommitLatest, type OpenLogTab,
} from "../stores/appStore";
import { shortcutHint } from "../composables/useShortcuts";
import { isPlainKey } from "../utils/shortcutKeys";
import { markOverlayDismissed } from "../utils/overlayGuard";
import { LOG_ROW_HEIGHT as ROW_HEIGHT } from "../utils/workspaceState";
import BranchContextMenu, { type BranchContextTarget } from "./BranchContextMenu.vue";
import Icons from "./Icons.vue";
import UiPopover from "./ui/UiPopover.vue";
import UiTooltip from "./ui/UiTooltip.vue";

const props = defineProps<{ logTab?: OpenLogTab }>();

const OVERSCAN = 12;
const LANE_WIDTH = 15;
const DARK_LANES = ["#c24b89", "#b8964a", "#5688c7", "#539c82", "#c76b58", "#9572c7", "#879c4d", "#4f9eb3"];
const LIGHT_LANES = ["#b03a7a", "#9e7823", "#2e69b8", "#2b8063", "#b8523e", "#7a52b8", "#65802b", "#267f96"];

const searchInputRef = ref<HTMLInputElement | null>(null);
const authorInputRef = ref<HTMLInputElement | null>(null);
const goToRefInputRef = ref<HTMLInputElement | null>(null);
const authorListRef = ref<HTMLDivElement | null>(null);
const scrollContainerRef = ref<HTMLDivElement | null>(null);
const canvasRef = ref<HTMLCanvasElement | null>(null);
const viewportHeight = ref(600);
const scrollTop = ref(0);

const activeFilterObj = computed(() => (props.logTab ? props.logTab.filter : state.logFilter));
const activeCommits = computed(() => (props.logTab ? props.logTab.commits : state.logCommits));
const activeLoading = computed(() => (props.logTab ? props.logTab.loading : state.logLoading));
const activeHasMore = computed(() => (props.logTab ? props.logTab.hasMore : state.logHasMore));
const activeCapped = computed(() => (props.logTab ? Boolean(props.logTab.capped) : state.logCapped));

const textFilter = ref(activeFilterObj.value.text ?? "");
const branchFilter = ref(activeFilterObj.value.branch ?? "");
const authorFilter = ref(activeFilterObj.value.author ?? "");
const pathFilter = ref(activeFilterObj.value.path ?? "");
const SINCE_MAP: Record<string, string> = { today: "midnight", "7d": "7 days ago", "30d": "30 days ago" };
const savedDate = () => Object.keys(SINCE_MAP).find(k => SINCE_MAP[k] === activeFilterObj.value.since) ?? "";
const datePreset = ref(savedDate());
const matchCase = ref(activeFilterObj.value.matchCase);
const useRegex = ref(Boolean(activeFilterObj.value.useRegex));
const goToRefOpen = ref(false);
const goToRefText = ref("");
const branchPopOpen = ref(false);
const authorPopOpen = ref(false);
const datePopOpen = ref(false);
const pathPopOpen = ref(false);
const viewPopOpen = ref(false);
const authorHighlightIdx = ref(-1);
const ctxCommit = ref<CommitRow | null>(null);
const ctxCommitMap = computed(() => new Map(visibleWindow.value.items.map((c) => [c.oid, c])));
const branchCtx = ref<{ open: boolean; x: number; y: number; target: BranchContextTarget | null }>({
  open: false,
  x: 0,
  y: 0,
  target: null,
});

function openSidebarBranchCtx(event: MouseEvent, target: BranchContextTarget) {
  branchCtx.value = { open: true, x: event.clientX, y: event.clientY, target };
}

watch(() => state.branchesSidebarOpen, (open) => {
  if (!open) branchCtx.value.open = false;
});
watch(() => activeFilterObj.value.branch, (b) => {
  branchFilter.value = b ?? "";
});
watch(() => activeFilterObj.value.author, (a) => {
  authorFilter.value = a ?? "";
});
watch(authorPopOpen, (open) => {
  authorHighlightIdx.value = -1;
  if (open) void loadLogAuthors();
});
watch(authorFilter, () => {
  authorHighlightIdx.value = -1;
});

const localBranches = computed(() => state.branches.filter((b) => !b.isRemote));
const remoteBranches = computed(() => state.branches.filter((b) => b.isRemote));

watch(() => [activeFilterObj.value.text, activeFilterObj.value.matchCase, activeFilterObj.value.useRegex], ([t, mc, rx]) => {
  textFilter.value = (t as string | null) ?? "";
  matchCase.value = Boolean(mc);
  useRegex.value = Boolean(rx);
});

const isThisTabActive = () => (props.logTab ? state.activeCenterTabId === props.logTab.id : state.activeCenterTabId === "log");

function focusSearch(locate = false) {
  if (locate) goToRefOpen.value = true;
  void nextTick(() => (locate ? goToRefInputRef : searchInputRef).value?.focus());
}

function dismissLocator() {
  if (!goToRefOpen.value) return false;
  goToRefOpen.value = false;
  return true;
}

function focusRow() {
  const list = scrollContainerRef.value;
  const row = list?.querySelector<HTMLElement>(".commit-row.selected") ?? list?.querySelector<HTMLElement>(".commit-row");
  (row ?? searchInputRef.value)?.focus();
}

defineExpose({ focusSearch, dismissLocator, focusRow });

watch(() => state.logScrollRestoreTick, () => {
  if (props.logTab) return;
  scrollTop.value = state.logScrollTop;
  void nextTick(() => {
    if (scrollContainerRef.value) scrollContainerRef.value.scrollTop = state.logScrollTop;
    scheduleDraw();
  });
});

watch(() => state.activeWorktreeId, () => {
  branchCtx.value.open = false;
  if (props.logTab) return;
  textFilter.value = state.logFilter.text ?? "";
  branchFilter.value = state.logFilter.branch ?? "";
  authorFilter.value = state.logFilter.author ?? "";
  pathFilter.value = state.logFilter.path ?? "";
  datePreset.value = savedDate();
  matchCase.value = state.logFilter.matchCase;
  useRegex.value = Boolean(state.logFilter.useRegex);
  scrollTop.value = state.logScrollTop;
  void nextTick(() => {
    if (scrollContainerRef.value) scrollContainerRef.value.scrollTop = state.logScrollTop;
    scheduleDraw();
  });
});

const totalHeight = computed(() => activeCommits.value.length * ROW_HEIGHT);
const visibleWindow = computed(() => {
  const start = Math.max(0, Math.floor(scrollTop.value / ROW_HEIGHT) - OVERSCAN);
  const count = Math.ceil(viewportHeight.value / ROW_HEIGHT) + OVERSCAN * 2;
  const end = Math.min(activeCommits.value.length, start + count);
  return { start, end, items: activeCommits.value.slice(start, end) };
});

const maxVisibleLanes = computed(() => {
  let max = 1;
  for (const row of visibleWindow.value.items) {
    max = Math.max(max, row.graph.laneCountBefore, row.graph.laneCountAfter, row.graph.column + 1);
  }
  return Math.min(max, 12);
});
const graphWidth = computed(() => Math.max(38, maxVisibleLanes.value * LANE_WIDTH + 18));

const doReload = () => void (props.logTab ? reloadLogTab(props.logTab) : reloadLog());
const doLoadMore = () => void (props.logTab ? loadMoreLogTab(props.logTab) : loadMoreLog());

let rafId = 0;
function scheduleDraw() {
  if (rafId) return;
  rafId = requestAnimationFrame(() => { rafId = 0; drawGraphCanvas(); });
}

function onScroll() {
  const el = scrollContainerRef.value;
  if (!el) return;
  scrollTop.value = el.scrollTop;
  if (props.logTab) props.logTab.scrollTop = el.scrollTop;
  else state.logScrollTop = el.scrollTop;
  if (el.scrollTop + el.clientHeight >= el.scrollHeight - ROW_HEIGHT * 8) doLoadMore();
  scheduleDraw();
}

function scrollToRowIndex(idx: number) {
  if (!scrollContainerRef.value || idx < 0) return;
  scrollContainerRef.value.scrollTop = Math.max(0, idx * ROW_HEIGHT - viewportHeight.value / 3);
}

function drawGraphCanvas() {
  const canvas = canvasRef.value;
  if (!canvas) return;
  const dpr = window.devicePixelRatio || 1;
  const w = graphWidth.value;
  const h = viewportHeight.value;
  const pw = Math.floor(w * dpr);
  const ph = Math.floor(h * dpr);
  if (canvas.width !== pw || canvas.height !== ph) { canvas.width = pw; canvas.height = ph; }
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);

  const palette = state.settings.theme === "light" ? LIGHT_LANES : DARK_LANES;
  const ringColor = state.settings.theme === "light" ? "#ffffff" : "#191a1c";
  const headAccent = state.settings.theme === "light" ? "#e69a00" : "#f5d273";
  const { start, items } = visibleWindow.value;
  const xForCol = (col: number) => 16 + col * LANE_WIDTH;
  const halfRow = ROW_HEIGHT / 2;
  ctx.lineWidth = 1.6;
  ctx.lineCap = "round";

  for (let idx = 0; idx < items.length; idx += 1) {
    const row = items[idx];
    const absIdx = start + idx;
    const yMid = absIdx * ROW_HEIGHT - scrollTop.value + halfRow;
    const yTop = yMid - halfRow;
    const yBot = yMid + halfRow;

    for (const edge of row.graph.passThrough) {
      ctx.strokeStyle = palette[edge.color % palette.length];
      ctx.beginPath();
      ctx.moveTo(xForCol(edge.fromCol), yTop);
      ctx.lineTo(xForCol(edge.toCol), yBot);
      ctx.stroke();
    }

    ctx.strokeStyle = palette[row.graph.color % palette.length];
    if (row.graph.hasIncoming ?? absIdx > 0) {
      ctx.beginPath();
      ctx.moveTo(xForCol(row.graph.column), yTop);
      ctx.lineTo(xForCol(row.graph.column), yMid);
      ctx.stroke();
    }
    if (row.parents.length > 0) {
      ctx.beginPath();
      ctx.moveTo(xForCol(row.graph.column), yMid);
      ctx.lineTo(xForCol(row.graph.column), yBot);
      ctx.stroke();
    }

    for (const edge of row.graph.mergeLines) {
      ctx.strokeStyle = palette[edge.color % palette.length];
      const x1 = xForCol(edge.fromCol);
      const x2 = xForCol(edge.toCol);
      ctx.beginPath();
      if (edge.fromCol !== row.graph.column && edge.toCol === row.graph.column) {
        ctx.moveTo(x1, yTop);
        ctx.bezierCurveTo(x1, yMid, x2, yTop, x2, yMid);
      } else {
        ctx.moveTo(x1, yMid);
        ctx.bezierCurveTo(x1, yBot, x2, yMid, x2, yBot);
      }
      ctx.stroke();
    }

    const cx = xForCol(row.graph.column);
    const colColor = palette[row.graph.color % palette.length];
    const isHead = row.refs.some((r) => r.kind === "head");
    const isSelected = row.oid === state.selectedCommitOid || state.selectedCommitOids.includes(row.oid);
    const radius = row.parents.length > 1 ? 4.0 : 3.4;

    if (isHead) {
      const selectedRing = state.settings.theme === "light" ? "#d0dffe" : "#2a4371";
      ctx.fillStyle = isSelected ? selectedRing : ringColor;
      ctx.beginPath();
      ctx.arc(cx, yMid, radius + 2.1, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = headAccent;
      ctx.lineWidth = 1.4;
      ctx.stroke();
      ctx.lineWidth = 1.6;
    }

    ctx.fillStyle = colColor;
    ctx.beginPath();
    ctx.arc(cx, yMid, radius, 0, Math.PI * 2);
    ctx.fill();

    if (isSelected) {
      ctx.strokeStyle = "#ffffff";
      ctx.lineWidth = 1.5;
      ctx.stroke();
      ctx.lineWidth = 1.6;
    }
  }
}

watch(
  () => [state.settings.theme, activeCommits.value, state.selectedCommitOid, state.selectedCommitOids, graphWidth.value, state.branchesSidebarOpen],
  () => nextTick(scheduleDraw),
);

let resizeObs: ResizeObserver | null = null;
let resizeRafId = 0;
onMounted(() => {
  const initialTop = props.logTab ? props.logTab.scrollTop : state.logScrollTop;
  scrollTop.value = initialTop;
  if (scrollContainerRef.value) {
    scrollContainerRef.value.scrollTop = initialTop;
    viewportHeight.value = scrollContainerRef.value.clientHeight || 600;
    resizeObs = new ResizeObserver((entries) => {
      const nextH = entries[0]?.contentRect.height || 600;
      if (resizeRafId) cancelAnimationFrame(resizeRafId);
      resizeRafId = requestAnimationFrame(() => {
        resizeRafId = 0;
        viewportHeight.value = nextH;
        scheduleDraw();
      });
    });
    resizeObs.observe(scrollContainerRef.value);
    void nextTick(scheduleDraw);
  }
});
onUnmounted(() => {
  if (rafId) cancelAnimationFrame(rafId);
  if (resizeRafId) cancelAnimationFrame(resizeRafId);
  resizeObs?.disconnect();
});

const DATE_LABELS: Record<string, string> = { today: "今天", "7d": "近 7 天", "30d": "近 30 天" };

function closeAllPopovers() {
  branchPopOpen.value = false;
  authorPopOpen.value = false;
  datePopOpen.value = false;
  pathPopOpen.value = false;
  viewPopOpen.value = false;
}

function applyFilters() {
  closeAllPopovers();
  const nextFilter = {
    text: textFilter.value.trim() || null, branch: branchFilter.value || null,
    author: authorFilter.value.trim() || null, path: pathFilter.value.trim() || null,
    since: SINCE_MAP[datePreset.value] ?? null, until: null, matchCase: matchCase.value, useRegex: useRegex.value,
  };
  if (props.logTab) { props.logTab.filter = nextFilter; props.logTab.scrollTop = 0; }
  else { state.logFilter = nextFilter; state.logScrollTop = 0; }
  if (scrollContainerRef.value) scrollContainerRef.value.scrollTop = 0;
  doReload();
}

function selectBranchFilter(branch: string) {
  branchFilter.value = branch;
  applyFilters();
}

function clearFilters() {
  textFilter.value = branchFilter.value = authorFilter.value = pathFilter.value = datePreset.value = "";
  matchCase.value = useRegex.value = false;
  applyFilters();
}

const hasActiveFilters = computed(() => Boolean(textFilter.value || branchFilter.value || authorFilter.value || pathFilter.value || datePreset.value));

interface AuthorCandidate extends LogAuthor {
  key: string;
  filterValue: string;
  isMe: boolean;
}

const mergedAuthors = computed<AuthorCandidate[]>(() => {
  const byKey = new Map<string, LogAuthor>();
  const addAuthor = (name: string, email: string, commitCount: number) => {
    const cleanName = name.trim();
    const cleanEmail = email.trim();
    if (!cleanName && !cleanEmail) return;
    const key = `${cleanName.toLowerCase()}\0${cleanEmail.toLowerCase()}`;
    const existing = byKey.get(key);
    if (!existing) {
      byKey.set(key, { name: cleanName, email: cleanEmail, commitCount });
    } else if (commitCount > existing.commitCount) {
      existing.commitCount = commitCount;
    }
  };
  for (const a of state.logAuthors) addAuthor(a.name, a.email, a.commitCount);
  for (const c of activeCommits.value) addAuthor(c.authorName, c.authorEmail, 1);

  const meEmail = state.repoUserIdentity?.effectiveEmail?.trim().toLowerCase() || "";
  const meName = state.repoUserIdentity?.effectiveName?.trim().toLowerCase() || "";
  const isCurrentUser = (a: LogAuthor) => {
    if (meEmail && a.email.trim().toLowerCase() === meEmail) return true;
    if (!meEmail && meName && a.name.trim().toLowerCase() === meName) return true;
    return false;
  };
  if ((meName || meEmail) && !Array.from(byKey.values()).some(isCurrentUser)) {
    addAuthor(state.repoUserIdentity?.effectiveName ?? "", state.repoUserIdentity?.effectiveEmail ?? "", 0);
  }

  const all = Array.from(byKey.values());
  const nameCounts = new Map<string, number>();
  for (const a of all) {
    const lowName = a.name.toLowerCase();
    if (lowName) nameCounts.set(lowName, (nameCounts.get(lowName) ?? 0) + 1);
  }

  const enriched: AuthorCandidate[] = all.map((a) => {
    const dupName = a.name ? (nameCounts.get(a.name.toLowerCase()) ?? 0) > 1 : false;
    const filterValue = a.name && a.email && dupName ? `${a.name} <${a.email}>` : (a.name || a.email);
    return {
      ...a,
      key: `${a.name.toLowerCase()}\0${a.email.toLowerCase()}`,
      filterValue,
      isMe: isCurrentUser(a),
    };
  });

  enriched.sort((a, b) => {
    if (a.isMe !== b.isMe) return a.isMe ? -1 : 1;
    if (b.commitCount !== a.commitCount) return b.commitCount - a.commitCount;
    return a.name.localeCompare(b.name) || a.email.localeCompare(b.email);
  });
  return enriched;
});

const filteredAuthors = computed(() => {
  const q = authorFilter.value.trim().toLowerCase();
  if (!q) return mergedAuthors.value.slice(0, 60);
  return mergedAuthors.value
    .filter((a) => a.name.toLowerCase().includes(q) || a.email.toLowerCase().includes(q) || (a.isMe && (q === "我" || q === "me")))
    .slice(0, 60);
});

function focusAuthorInput(event: Event) {
  event.preventDefault();
  void nextTick(() => authorInputRef.value?.focus());
}

function selectAuthorCandidate(item: AuthorCandidate) {
  authorFilter.value = item.filterValue;
  applyFilters();
}

function onAuthorKeyDown(event: KeyboardEvent) {
  const list = filteredAuthors.value;
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    if (list.length === 0) return;
    event.preventDefault();
    const delta = event.key === "ArrowDown" ? 1 : -1;
    authorHighlightIdx.value =
      authorHighlightIdx.value === -1
        ? (delta > 0 ? 0 : list.length - 1)
        : (authorHighlightIdx.value + delta + list.length) % list.length;
    void nextTick(() => {
      authorListRef.value?.querySelector<HTMLElement>(".author-opt.highlighted")?.scrollIntoView({ block: "nearest" });
    });
    return;
  }
  if (event.key === "Enter") {
    event.preventDefault();
    const chosen = authorHighlightIdx.value >= 0 ? list[authorHighlightIdx.value] : undefined;
    if (chosen) selectAuthorCandidate(chosen);
    else applyFilters();
  }
}

async function toggleSettingFlag(key: "compactRefs" | "alignRefLabels" | "showTagNames" | "preferCommitDate" | "highlightCherryPicked") {
  state.settings[key] = !state.settings[key];
  if (state.tauriAvailable) await api.updateSettings(state.settings);
  if (key === "highlightCherryPicked") {
    if (state.settings.highlightCherryPicked) await refreshCherryPickedHighlights();
    else state.cherryPickedOids = {};
  }
}

async function toggleDetailLayoutMode() {
  state.settings.detailLayout = state.settings.detailLayout === "bottom" ? "right" : "bottom";
  if (state.tauriAvailable) await api.updateSettings(state.settings);
}

let jumpSeq = 0;
async function submitGoToRef() {
  if (!state.activeWorktreeId || !goToRefText.value.trim()) return;
  const seq = ++jumpSeq, gen = state.viewGen;
  try {
    const oid = await api.resolveRevision(state.activeWorktreeId, goToRefText.value.trim(), state.viewGen);
    if (state.viewGen !== gen || seq !== jumpSeq || !isThisTabActive()) return;
    if (!oid) { state.bannerNotice = `未找到提交或分支：${goToRefText.value}`; return; }
    const idx = activeCommits.value.findIndex((c) => c.oid === oid);
    if (idx >= 0) { scrollToRowIndex(idx); goToRefOpen.value = false; }
    else {
      goToRefOpen.value = false;
      const opened = openAdditionalLogTab({ ...DEFAULT_FILTER(), branch: oid });
      const tabId = state.activeCenterTabId;
      await opened;
      if (gen !== state.viewGen || seq !== jumpSeq || state.activeCenterTabId !== tabId) return;
    }
    await selectCommit(oid, 0);
  } catch (err) { if (state.viewGen === gen && seq === jumpSeq) setError(err); }
}

function jumpToTopWithLatest() {
  state.newCommitsAvailable = false;
  if (scrollContainerRef.value) scrollContainerRef.value.scrollTop = 0;
  doReload();
}

function formatTime(ts: number): string {
  if (!ts) return "";
  const d = new Date(ts * 1000);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${String(d.getFullYear()).slice(-2)}/${d.getMonth() + 1}/${d.getDate()} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

function onRowKeyDown(event: KeyboardEvent, absIdx: number) {
  if (!isPlainKey(event)) return;
  if (event.key === "Enter") {
    event.preventDefault();
    if (!event.repeat) void selectCommit(activeCommits.value[absIdx].oid, 0);
    return;
  }
  const nextIdx = event.key === "ArrowDown" ? absIdx + 1 : event.key === "ArrowUp" ? absIdx - 1 : -1;
  if (nextIdx < 0 || nextIdx >= activeCommits.value.length) return;
  event.preventDefault();
  const el = scrollContainerRef.value;
  if (el) {
    const rowTop = nextIdx * ROW_HEIGHT;
    if (rowTop < el.scrollTop) el.scrollTop = rowTop;
    else if (rowTop + ROW_HEIGHT > el.scrollTop + el.clientHeight) el.scrollTop = Math.max(0, rowTop + ROW_HEIGHT - el.clientHeight);
  }
  const nextOid = activeCommits.value[nextIdx].oid;
  void selectCommit(nextOid, 0);
  void nextTick(() => scrollContainerRef.value?.querySelector<HTMLElement>(`.commit-row[data-oid="${nextOid}"]`)?.focus());
}

function onLogContextCapture(event: MouseEvent) {
  const rowEl = (event.target as HTMLElement | null)?.closest<HTMLElement>(".commit-row[data-oid]");
  const oid = rowEl?.dataset.oid;
  const commit = oid ? ctxCommitMap.value.get(oid) ?? null : null;
  if (!commit) {
    ctxCommit.value = null;
    event.preventDefault();
    event.stopPropagation();
    return;
  }
  ctxCommit.value = commit;
  if (!state.selectedCommitOids.includes(commit.oid)) void selectCommit(commit.oid, 0);
}

function copyText(text: string) {
  void navigator.clipboard.writeText(text);
}

async function runCtxOp(fn: (wtId: string) => Promise<void>) {
  if (!state.activeWorktreeId) return;
  try { await fn(state.activeWorktreeId); } catch (err) { setError(err); }
}

function squashSelectedFromMenu() {
  if (state.selectedCommitOids.length < 2) return;
  const sel = new Set(state.selectedCommitOids);
  const ordered = activeCommits.value.filter((c) => sel.has(c.oid));
  const oldest = ordered[ordered.length - 1];
  if (!oldest) return;
  const overrides: Record<string, RebaseAction> = {};
  for (const c of ordered) if (c.oid !== oldest.oid) overrides[c.oid] = "squash";
  void openInteractiveRebaseModal(oldest.parents[0] ?? "--root", overrides);
}

async function jumpToRelated(commit: CommitRow, dir: "parent" | "child") {
  const targetOid = dir === "parent" ? commit.parents[0] : activeCommits.value.find((c) => c.parents.includes(commit.oid))?.oid;
  if (!targetOid) { if (dir === "child") state.bannerNotice = "当前已加载页中未找到子提交"; return; }
  const idx = activeCommits.value.findIndex((c) => c.oid === targetOid);
  if (idx >= 0) scrollToRowIndex(idx);
  await selectCommit(targetOid, 0);
}
</script>

<template>
  <section class="log-pane">
    <div class="log-body">
      <!-- Collapsible Branches Strip / Sidebar -->
      <UiTooltip v-if="!state.branchesSidebarOpen" text="展开分支侧栏" :shortcut="shortcutHint('toggleBranches')" side="right">
        <div class="branches-collapsed" aria-label="展开分支侧栏" @click="state.branchesSidebarOpen = true">
          <Icons name="chevron-right" :size="12" class="branches-chev" />
          <span class="branches-vertical">分支</span>
        </div>
      </UiTooltip>
      <aside v-else class="branches-sidebar">
        <div class="branches-head">
          <span class="strong">分支</span>
          <UiTooltip text="收起分支侧栏" :shortcut="shortcutHint('toggleBranches')" side="bottom">
            <button class="icon-btn sm" aria-label="收起分支侧栏" @click="state.branchesSidebarOpen = false">
              <Icons name="close" :size="12" />
            </button>
          </UiTooltip>
        </div>
        <div class="branches-list">
          <button class="br-item" :class="{ active: branchFilter === '' }" @click="selectBranchFilter('')">
            <Icons name="branch" :size="13" /><span>全部分支</span>
          </button>
          <button class="br-item" :class="{ active: branchFilter === 'HEAD' }" @click="selectBranchFilter('HEAD')">
            <Icons name="locate" :size="12" style="color:var(--ref-head-icon)" /><span>HEAD</span>
          </button>
          <div class="br-group">本地分支</div>
          <button
            v-for="b in localBranches"
            :key="b.fullRef"
            class="br-item"
            :class="{ active: branchFilter === b.name }"
            @click="selectBranchFilter(b.name)"
            @contextmenu.prevent.stop="openSidebarBranchCtx($event, { kind: 'branch', branch: b })"
          >
            <Icons name="branch" :size="12" style="color:var(--ref-local-icon)" />
            <span class="br-name">{{ b.name }}</span>
          </button>
          <div class="br-group">远程分支</div>
          <button
            v-for="b in remoteBranches"
            :key="b.fullRef"
            class="br-item"
            :class="{ active: branchFilter === b.name }"
            @click="selectBranchFilter(b.name)"
            @contextmenu.prevent.stop="openSidebarBranchCtx($event, { kind: 'branch', branch: b })"
          >
            <Icons name="branch" :size="12" style="color:var(--ref-remote-icon)" />
            <span class="br-name">{{ b.name }}</span>
          </button>
          <template v-if="state.tags.length > 0">
            <div class="br-group">标签</div>
            <button
              v-for="t in state.tags.slice(0, 20)"
              :key="t.name"
              class="br-item"
              :class="{ active: branchFilter === t.name }"
              @click="selectBranchFilter(t.name)"
              @contextmenu.prevent.stop="openSidebarBranchCtx($event, { kind: 'tag', tag: t })"
            >
              <Icons name="tag" :size="12" style="color:var(--ref-tag-icon)" />
              <span class="br-name">{{ t.name }}</span>
            </button>
          </template>
        </div>
        <BranchContextMenu
          :open="branchCtx.open"
          :x="branchCtx.x"
          :y="branchCtx.y"
          :target="branchCtx.target"
          @close="branchCtx.open = false"
        />
      </aside>

      <!-- Main Log Column -->
      <div class="log-main">
        <!-- Single-Row Sleek Filter Bar -->
        <div class="filter-bar">
          <div class="search-wrap">
            <Icons name="search" :size="13" class="search-ico" />
            <input ref="searchInputRef" v-model="textFilter" class="filter-input" placeholder="搜索文本或哈希" :title="shortcutHint('search')" @keyup.enter="applyFilters" />
            <UiTooltip v-if="textFilter" text="清空搜索" side="bottom">
              <button class="inline-x" aria-label="清空" @click="textFilter = ''; applyFilters()">
                <Icons name="close" :size="11" />
              </button>
            </UiTooltip>
            <UiTooltip text="正则表达式" side="bottom">
              <button class="case-btn mono" :class="{ active: useRegex }" aria-label="正则表达式" @click="useRegex = !useRegex; applyFilters()">.*</button>
            </UiTooltip>
            <UiTooltip text="区分大小写" side="bottom">
              <button class="case-btn" :class="{ active: matchCase }" aria-label="区分大小写" @click="matchCase = !matchCase; applyFilters()">Cc</button>
            </UiTooltip>
          </div>

          <div class="filter-chips-scroll">
            <!-- Branch Filter Chip -->
            <UiPopover v-model:open="branchPopOpen" align="start" :width="240">
              <template #trigger>
                <button class="filter-chip" :class="{ active: Boolean(branchFilter) }">
                  <span class="filter-chip-text">分支{{ branchFilter ? `: ${branchFilter}` : "" }}</span>
                  <span v-if="branchFilter" class="chip-clear" title="清除分支筛选" @click.stop="branchFilter = ''; applyFilters()">×</span>
                  <Icons v-else name="chevron-down" :size="12" class="chip-chev" />
                </button>
              </template>
              <div class="pop-scroll">
                <button class="ctx-item" :class="{ active: branchFilter === '' }" @click="selectBranchFilter('')">全部分支</button>
                <button class="ctx-item" :class="{ active: branchFilter === 'HEAD' }" @click="selectBranchFilter('HEAD')">仅 HEAD</button>
                <div class="ctx-sep" />
                <button v-for="b in state.branches" :key="b.fullRef" class="ctx-item" :class="{ active: branchFilter === b.name }" @click="selectBranchFilter(b.name)">
                  <span class="mono">{{ b.name }}</span>
                </button>
              </div>
            </UiPopover>

            <!-- Author Filter Chip -->
            <UiPopover v-model:open="authorPopOpen" align="start" :width="288" @open-auto-focus="focusAuthorInput">
              <template #trigger>
                <button class="filter-chip" :class="{ active: Boolean(authorFilter) }">
                  <span class="filter-chip-text">作者{{ authorFilter ? `: ${authorFilter}` : "" }}</span>
                  <span v-if="authorFilter" class="chip-clear" title="清除作者筛选" @click.stop="authorFilter = ''; applyFilters()">×</span>
                  <Icons v-else name="chevron-down" :size="12" class="chip-chev" />
                </button>
              </template>
              <div class="pop-form">
                <input
                  ref="authorInputRef"
                  v-model="authorFilter"
                  class="input"
                  placeholder="搜索作者姓名或邮箱，回车应用…"
                  @keydown="onAuthorKeyDown"
                />
                <div ref="authorListRef" class="author-list" role="listbox" aria-label="作者联想列表">
                  <div v-if="state.logAuthorsLoading && filteredAuthors.length === 0" class="author-empty">正在加载作者列表…</div>
                  <div v-else-if="filteredAuthors.length === 0" class="author-empty">未匹配到作者，按回车直接按输入筛选</div>
                  <button
                    v-for="(item, idx) in filteredAuthors"
                    :key="item.key"
                    type="button"
                    class="author-opt"
                    :class="{
                      active: authorFilter.trim() === item.filterValue || authorFilter.trim() === item.name,
                      highlighted: idx === authorHighlightIdx,
                    }"
                    role="option"
                    :aria-selected="idx === authorHighlightIdx"
                    @click="selectAuthorCandidate(item)"
                  >
                    <span class="author-avatar">{{ (item.name || item.email || "?").charAt(0).toUpperCase() }}</span>
                    <span class="author-meta">
                      <span class="author-name-line">
                        <span class="author-name">{{ item.name || item.email }}</span>
                        <span v-if="item.isMe" class="me-badge">我</span>
                      </span>
                      <span v-if="item.email" class="author-email mono">{{ item.email }}</span>
                    </span>
                    <span v-if="item.commitCount > 0" class="author-count mono">{{ item.commitCount }}</span>
                  </button>
                </div>
                <div class="pop-foot">
                  <button v-if="authorFilter.trim()" type="button" class="btn" @click="authorFilter = ''; applyFilters()">清除</button>
                  <button type="button" class="btn btn-primary" @click="applyFilters">应用</button>
                </div>
              </div>
            </UiPopover>

            <!-- Date Filter Chip -->
            <UiPopover v-model:open="datePopOpen" align="start" :width="180">
              <template #trigger>
                <button class="filter-chip" :class="{ active: Boolean(datePreset) }">
                  <span class="filter-chip-text">日期{{ datePreset ? `: ${DATE_LABELS[datePreset]}` : "" }}</span>
                  <span v-if="datePreset" class="chip-clear" title="清除日期筛选" @click.stop="datePreset = ''; applyFilters()">×</span>
                  <Icons v-else name="chevron-down" :size="12" class="chip-chev" />
                </button>
              </template>
              <div class="pop-scroll">
                <button class="ctx-item" @click="datePreset = ''; applyFilters()">全部日期</button>
                <button class="ctx-item" @click="datePreset = 'today'; applyFilters()">今天</button>
                <button class="ctx-item" @click="datePreset = '7d'; applyFilters()">近 7 天</button>
                <button class="ctx-item" @click="datePreset = '30d'; applyFilters()">近 30 天</button>
              </div>
            </UiPopover>

            <!-- Path Filter Chip -->
            <UiPopover v-model:open="pathPopOpen" align="start" :width="236">
              <template #trigger>
                <button class="filter-chip" :class="{ active: Boolean(pathFilter) }">
                  <span class="filter-chip-text">路径{{ pathFilter ? `: ${pathFilter}` : "" }}</span>
                  <span v-if="pathFilter" class="chip-clear" title="清除路径筛选" @click.stop="pathFilter = ''; applyFilters()">×</span>
                  <Icons v-else name="chevron-down" :size="12" class="chip-chev" />
                </button>
              </template>
              <div class="pop-form">
                <input v-model="pathFilter" class="input mono" placeholder="文件路径或目录…" @keyup.enter="applyFilters" />
                <div class="pop-foot"><button class="btn btn-primary" @click="applyFilters">应用</button></div>
              </div>
            </UiPopover>

            <button v-if="hasActiveFilters" class="mini-action" @click="clearFilters">重置</button>
          </div>

          <div class="filter-tools-right">
            <UiTooltip text="定位提交或分支" :shortcut="shortcutHint('goToRef')" side="bottom">
              <button class="icon-btn sm" :class="{ active: goToRefOpen }" aria-label="定位提交或分支" @click="goToRefOpen ? dismissLocator() : focusSearch(true)">
                <Icons name="locate" :size="14" />
              </button>
            </UiTooltip>
            <UiTooltip text="刷新日志" :shortcut="shortcutHint('refresh')" side="bottom">
              <button class="icon-btn sm" aria-label="刷新日志" @click="doReload()">
                <Icons name="refresh" :size="14" />
              </button>
            </UiTooltip>
            <UiPopover v-model:open="viewPopOpen" align="end" :width="210" tooltip="日志显示选项" tooltip-side="bottom">
              <template #trigger>
                <button class="icon-btn sm" :class="{ active: viewPopOpen }" aria-label="日志显示选项">
                  <Icons name="eye" :size="14" />
                </button>
              </template>
              <div class="pop-options">
                <label class="pop-check"><input type="checkbox" :checked="state.settings.compactRefs" @change="toggleSettingFlag('compactRefs')" /><span>紧凑分支标签</span></label>
                <label class="pop-check"><input type="checkbox" :checked="state.settings.alignRefLabels" @change="toggleSettingFlag('alignRefLabels')" /><span>分支标签右对齐</span></label>
                <label class="pop-check"><input type="checkbox" :checked="state.settings.showTagNames" @change="toggleSettingFlag('showTagNames')" /><span>显示标签名称</span></label>
                <label class="pop-check"><input type="checkbox" :checked="state.settings.highlightCherryPicked" @change="toggleSettingFlag('highlightCherryPicked')" /><span>高亮已 Cherry-Pick 提交</span></label>
                <label class="pop-check"><input type="checkbox" :checked="state.settings.preferCommitDate" @change="toggleSettingFlag('preferCommitDate')" /><span>显示提交时间</span></label>
                <div class="ctx-sep" />
                <label class="pop-check"><input type="checkbox" :checked="state.settings.detailLayout === 'bottom'" @change="toggleDetailLayoutMode" /><span>详情面板置于底部</span></label>
              </div>
            </UiPopover>
          </div>
        </div>

        <div v-if="goToRefOpen" class="sub-banner">
          <input ref="goToRefInputRef" v-model="goToRefText" class="input" style="flex:1" placeholder="输入分支名、标签或提交哈希，按 Enter 跳转…" @keyup.enter="submitGoToRef" />
          <button class="btn btn-primary" @click="submitGoToRef">跳转</button>
          <button class="icon-btn sm" @click="goToRefOpen = false"><Icons name="close" :size="12" /></button>
        </div>

        <div v-if="state.comparison" class="sub-banner">
          <span>比较：<strong class="mono">{{ state.comparison.baseLabel }}</strong> → <strong class="mono">{{ state.comparison.targetLabel }}</strong>（{{ state.comparison.commits.length }} 提交，{{ state.comparison.files.length }} 文件）</span>
          <button class="mini-action" @click="state.comparison = null; state.selectedCommitOids = []">清除比较</button>
        </div>

        <div v-if="state.status?.detached" class="sub-banner detached">
          <span>当前处于分离 HEAD ({{ state.status.branchOid?.slice(0, 7) }})</span>
          <button class="mini-action" @click="state.modal = { kind: 'newBranch', branchStartPoint: state.status.branchOid }">从此新建分支…</button>
        </div>

        <div class="scroll-wrap">
          <button v-if="!props.logTab && state.newCommitsAvailable" class="new-commits-pill" @click="jumpToTopWithLatest">有新提交 · 回到顶部</button>
          <div v-if="!activeLoading && activeCommits.length === 0" class="placeholder">
            {{ state.status?.unborn ? "尚无提交（空仓库）" : "没有匹配的提交记录" }}
          </div>
          <div class="ctx-guard" @contextmenu.capture="onLogContextCapture">
            <ContextMenuRoot>
              <ContextMenuTrigger as-child>
                <div v-show="activeLoading || activeCommits.length > 0" ref="scrollContainerRef" class="log-scroll" @scroll="onScroll">
                  <div class="canvas-sticky">
                    <canvas ref="canvasRef" class="graph-canvas" :style="{ width: `${graphWidth}px`, height: `${viewportHeight}px` }" />
                  </div>
                  <div class="virtual-spacer" :style="{ height: `${totalHeight}px` }">
                    <div
                      v-for="(row, localIdx) in visibleWindow.items"
                      :key="row.oid"
                      :data-oid="row.oid"
                      class="commit-row"
                      :class="{
                        selected: row.oid === state.selectedCommitOid || state.selectedCommitOids.includes(row.oid),
                        'is-merge': row.parents.length > 1,
                      }"
                      :style="{ top: `${(visibleWindow.start + localIdx) * ROW_HEIGHT}px`, height: `${ROW_HEIGHT}px` }"
                      tabindex="0"
                      @click="selectCommit(row.oid, 0, $event.ctrlKey || $event.metaKey)"
                      @keydown="onRowKeyDown($event, visibleWindow.start + localIdx)"
                    >
                      <div class="col-graph" :style="{ width: `${graphWidth}px` }" />
                      <div class="col-subject">
                        <span v-if="row.refs.length > 0 || (state.settings.highlightCherryPicked && state.cherryPickedOids[row.oid])" class="ref-group" :class="{ aligned: state.settings.alignRefLabels }">
                          <span
                            v-for="r in row.refs.filter((x) => state.settings.showTagNames || x.kind !== 'tag')"
                            :key="`${r.kind}:${r.name}`"
                            class="ref-chip"
                            :class="{ compact: state.settings.compactRefs }"
                            :title="r.name"
                          >
                            <Icons :name="r.kind === 'tag' ? 'tag' : r.kind === 'head' ? 'locate' : 'branch'" :size="11" :class="['ref-ico', `ico-${r.kind}`]" />
                            <span class="ref-name">{{ r.name }}</span>
                          </span>
                          <span v-if="state.settings.highlightCherryPicked && state.cherryPickedOids[row.oid]" class="ref-chip ref-cherry">✓ 已 Cherry-Pick</span>
                        </span>
                        <span class="subject-text">{{ row.subject }}</span>
                      </div>
                      <div class="col-author">{{ row.authorName }}</div>
                      <div class="col-date">{{ formatTime(state.settings.preferCommitDate ? row.committerTime : row.authorTime) }}</div>
                    </div>
                  </div>
                  <div v-if="activeHasMore" class="load-more-bar">
                    <button class="btn" :disabled="activeLoading" @click="doLoadMore">{{ activeLoading ? "加载中..." : `加载更多（已显示 ${activeCommits.length} 条）` }}</button>
                  </div>
                  <div v-else-if="activeCapped" class="load-more-bar muted">
                    已达到单页内存显示上限（{{ activeCommits.length }} 条），请使用上方筛选条件或“定位”查找更早提交
                  </div>
                </div>
              </ContextMenuTrigger>

              <ContextMenuPortal>
                <ContextMenuContent
                  v-if="ctxCommit"
                  class="ui-menu"
                  :collision-padding="8"
                  loop
                  @escape-key-down="markOverlayDismissed()"
                >
                  <ContextMenuItem class="ui-menu-item" @select="copyText(ctxCommit.oid)">复制完整哈希</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item" @select="copyText(ctxCommit.shortOid)">复制短哈希</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item" @select="copyText(ctxCommit.subject)">复制提交标题</ContextMenuItem>
                  <ContextMenuSeparator class="ui-menu-sep" />
                  <ContextMenuItem class="ui-menu-item" @select="state.modal = { kind: 'newBranch', branchStartPoint: ctxCommit.oid }">从此提交新建分支…</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item" @select="state.modal = { kind: 'createTag', tagTargetOid: ctxCommit.oid }">在此提交打标签…</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item" @select="openBrowseTreeTab(ctxCommit.oid, ctxCommit.shortOid)">浏览此提交文件树</ContextMenuItem>
                  <ContextMenuSeparator class="ui-menu-sep" />
                  <ContextMenuItem class="ui-menu-item" @select="runCtxOp(async (wt) => handleGitOpResult(await api.cherryPickCommit(wt, ctxCommit!.oid)))">Cherry-Pick 此提交</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item" @select="runCtxOp(async (wt) => handleGitOpResult(await api.revertCommit(wt, ctxCommit!.oid)))">还原此提交 (Revert)</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item" @select="runCtxOp(async (wt) => handleGitOpResult(await api.mergeRef(wt, ctxCommit!.oid)))">合并到当前分支</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item" @select="runCtxOp(async (wt) => handleGitOpResult(await api.rebaseOnto(wt, ctxCommit!.oid)))">将当前分支变基到此提交</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item" @select="openRewordModal(ctxCommit.oid, ctxCommit.subject)">修改提交说明 (Reword)…</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item" @select="openResetPreviewModal(ctxCommit.oid)">重置当前分支到此提交…</ContextMenuItem>
                  <ContextMenuItem v-if="ctxCommit.oid === state.status?.branchOid" class="ui-menu-item" @select="uncommitLatest()">撤销最新提交 (Uncommit)</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item" @select="openInteractiveRebaseModal(ctxCommit.oid)">交互式变基从此提交之后…</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item danger" @select="openInteractiveRebaseModal(ctxCommit.parents[0] ?? '--root', { [ctxCommit.oid]: 'drop' })">丢弃此提交 (Drop)…</ContextMenuItem>
                  <ContextMenuItem v-if="state.selectedCommitOids.length >= 2" class="ui-menu-item" @select="squashSelectedFromMenu">压缩所选提交 (Squash)…</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item" @select="createFixupForCommit(ctxCommit.oid)">创建 Fixup 提交（需先加入索引）</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item" @select="openPushUpToCommitPreview(ctxCommit.oid)">推送到此提交…</ContextMenuItem>
                  <ContextMenuSeparator class="ui-menu-sep" />
                  <ContextMenuItem v-if="ctxCommit.parents.length > 0" class="ui-menu-item" @select="jumpToRelated(ctxCommit, 'parent')">跳到父提交</ContextMenuItem>
                  <ContextMenuItem class="ui-menu-item" @select="jumpToRelated(ctxCommit, 'child')">跳到子提交</ContextMenuItem>
                  <ContextMenuItem v-if="state.selectedCommitOids.length === 2" class="ui-menu-item" @select="compareSelectedCommits(state.selectedCommitOids[0], state.selectedCommitOids[1])">比较所选两个提交</ContextMenuItem>
                </ContextMenuContent>
              </ContextMenuPortal>
            </ContextMenuRoot>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.log-pane {
  display: flex;
  flex-direction: column;
  height: 100%;
  background: var(--bg-island);
  min-width: 0;
  position: relative;
}

.log-body {
  flex: 1;
  min-height: 0;
  display: flex;
}

.branches-collapsed {
  width: 24px;
  flex-shrink: 0;
  border-right: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  align-items: center;
  padding-top: 8px;
  gap: 8px;
  cursor: pointer;
  color: var(--text-muted);
  transition: background-color 0.12s ease, color 0.12s ease;
}

.branches-collapsed:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}

.branches-chev {
  color: var(--icon-muted);
}

.branches-vertical {
  writing-mode: vertical-rl;
  font-size: 11.5px;
  letter-spacing: 0.08em;
}

.branches-sidebar {
  width: 192px;
  flex-shrink: 0;
  border-right: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--bg-island);
}

.branches-head {
  height: 34px;
  padding: 0 8px 0 10px;
  border-bottom: 1px solid var(--border-subtle);
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12px;
  flex-shrink: 0;
}

.branches-list {
  flex: 1;
  overflow-y: auto;
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.br-group {
  padding: 7px 8px 2px;
  font-size: 11px;
  font-weight: 600;
  color: var(--text-secondary);
}

.br-item {
  height: 24px;
  padding: 0 8px;
  border: none;
  border-radius: 5px;
  background: transparent;
  color: var(--text-primary);
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  cursor: pointer;
  text-align: left;
  min-width: 0;
}

.br-item:hover {
  background: var(--bg-hover);
}

.br-item.active {
  background: var(--bg-selected);
  color: var(--text-strong);
}

.br-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.log-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  container-type: inline-size;
}

.filter-bar {
  height: 34px;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 0 8px;
  background: var(--bg-island);
  border-bottom: 1px solid var(--border-subtle);
  min-width: 0;
  overflow: hidden;
  flex-shrink: 0;
}

.search-wrap {
  height: 24px;
  display: flex;
  align-items: center;
  gap: 5px;
  background: var(--bg-surface);
  border: 1px solid var(--border-control);
  border-radius: 5px;
  padding: 0 5px 0 7px;
  flex: 1 1 180px;
  min-width: 110px;
  max-width: 240px;
  transition: border-color 0.12s ease;
}

.search-wrap:focus-within {
  border-color: var(--accent);
}

.search-ico {
  color: var(--icon-muted);
  flex-shrink: 0;
}

.filter-input {
  border: none;
  background: transparent;
  outline: none;
  flex: 1;
  min-width: 60px;
  font-size: 12px;
  color: var(--text-strong);
}

.filter-input::placeholder {
  color: var(--text-secondary);
}

.inline-x {
  width: 16px;
  height: 16px;
  padding: 0;
  border: none;
  border-radius: 3px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}

.case-btn {
  height: 18px;
  padding: 0 4px;
  border: 1px solid transparent;
  background: transparent;
  border-radius: 3px;
  cursor: pointer;
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  flex-shrink: 0;
}

.case-btn:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}

.case-btn.active {
  background: var(--tab-active-bg);
  color: var(--accent-text);
  border-color: var(--tab-active-border);
}

.filter-chips-scroll {
  display: flex;
  align-items: center;
  gap: 3px;
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: none;
  flex: 0 1 auto;
}

.filter-chips-scroll::-webkit-scrollbar {
  display: none;
}

.filter-chip {
  height: 24px;
  padding: 0 7px;
  border: 1px solid transparent;
  border-radius: 5px;
  background: transparent;
  color: var(--text-muted);
  font-size: 12px;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  cursor: pointer;
  white-space: nowrap;
  flex-shrink: 0;
  max-width: 145px;
}

.filter-chip-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}

.filter-chip:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}

.filter-chip.active {
  background: var(--tab-active-bg);
  border-color: var(--tab-active-border);
  color: var(--text-strong);
}

.chip-chev {
  color: var(--icon-muted);
  flex-shrink: 0;
}

.chip-clear {
  margin-left: 2px;
  font-size: 13px;
  line-height: 1;
  opacity: 0.75;
  flex-shrink: 0;
}

.chip-clear:hover {
  opacity: 1;
}

.pop-scroll {
  max-height: 280px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.pop-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 2px;
}

.pop-options {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 2px;
}

.pop-foot {
  display: flex;
  justify-content: flex-end;
  gap: 6px;
}

.author-list {
  max-height: 224px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.author-empty {
  padding: 10px 8px;
  font-size: 12px;
  color: var(--text-muted);
  text-align: center;
}

.author-opt {
  width: 100%;
  border: none;
  background: transparent;
  border-radius: 6px;
  padding: 5px 7px;
  display: flex;
  align-items: center;
  gap: 8px;
  text-align: left;
  cursor: pointer;
  color: var(--text-primary);
}

.author-opt:hover,
.author-opt.highlighted {
  background: var(--bg-hover);
  color: var(--text-strong);
}

.author-opt.active {
  background: var(--bg-selected-muted);
  color: var(--text-strong);
}

.author-avatar {
  width: 22px;
  height: 22px;
  border-radius: 999px;
  background: var(--tab-active-bg);
  border: 1px solid var(--tab-active-border);
  color: var(--accent-text);
  font-size: 11px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}

.author-meta {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.author-name-line {
  display: flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
}

.author-name {
  font-size: 12.5px;
  font-weight: 500;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.me-badge {
  padding: 0 4px;
  border-radius: 4px;
  background: var(--tab-active-bg);
  border: 1px solid var(--tab-active-border);
  color: var(--accent-text);
  font-size: 10px;
  line-height: 15px;
  flex-shrink: 0;
}

.author-email {
  font-size: 11px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.author-count {
  font-size: 11px;
  color: var(--text-muted);
  padding: 1px 5px;
  border-radius: 999px;
  background: var(--bg-surface);
  flex-shrink: 0;
}

.pop-check {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 4px 6px;
  border-radius: 5px;
  font-size: 12.5px;
  cursor: pointer;
}

.pop-check:hover {
  background: var(--bg-hover);
}

.filter-tools-right {
  margin-left: auto;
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

.sub-banner {
  padding: 5px 10px;
  background: var(--bg-surface);
  border-bottom: 1px solid var(--border-subtle);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 12px;
}

.sub-banner.detached {
  color: var(--status-warning);
}

.scroll-wrap {
  flex: 1;
  position: relative;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.ctx-guard {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.log-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  position: relative;
}

.new-commits-pill {
  position: absolute;
  top: 8px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 10;
  background: var(--accent);
  color: #ffffff;
  border: none;
  border-radius: 999px;
  padding: 4px 12px;
  font-size: 12px;
  font-weight: 500;
  white-space: nowrap;
  flex-shrink: 0;
  cursor: pointer;
  box-shadow: var(--shadow-popover);
}

.canvas-sticky {
  position: sticky;
  top: 0;
  left: 0;
  height: 0;
  z-index: 2;
  pointer-events: none;
}

.graph-canvas {
  display: block;
}

.virtual-spacer {
  position: relative;
  width: 100%;
}

.commit-row {
  position: absolute;
  left: 6px;
  right: 6px;
  display: flex;
  align-items: center;
  padding-right: 8px;
  border-radius: var(--row-radius);
  cursor: pointer;
  font-size: 12.5px;
}

.commit-row:hover {
  background: var(--bg-hover);
}

.commit-row.selected {
  background: var(--bg-selected);
  color: var(--text-strong);
}

.commit-row.is-merge:not(.selected) .subject-text {
  color: var(--text-secondary);
}

.col-graph {
  flex-shrink: 0;
  margin-left: -6px;
}

.col-subject {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 6px;
  overflow: hidden;
}

.subject-text {
  order: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ref-group {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
  order: 0;
}

.ref-group.aligned {
  order: 2;
  margin-left: auto;
}

.ref-chip {
  height: 18px;
  padding: 0 5px;
  border-radius: 4px;
  background: var(--ref-chip-bg);
  border: 1px solid var(--ref-chip-border);
  color: var(--text-primary);
  font-size: 11px;
  font-weight: 500;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
  flex-shrink: 0;
}

.ref-chip.compact .ref-name {
  max-width: 78px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ref-ico {
  flex-shrink: 0;
}

.ico-head { color: var(--ref-head-icon); }
.ico-localBranch { color: var(--ref-local-icon); }
.ico-remoteBranch { color: var(--ref-remote-icon); }
.ico-tag { color: var(--ref-tag-icon); }

.ref-cherry {
  background: var(--status-added-bg);
  color: var(--status-added);
  border-color: rgba(115, 189, 121, 0.35);
}

.col-author {
  width: 124px;
  flex-shrink: 0;
  padding-left: 10px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
}

.col-date {
  width: 104px;
  flex-shrink: 0;
  text-align: right;
  color: var(--text-muted);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.commit-row.selected .col-author,
.commit-row.selected .col-date {
  color: var(--text-primary);
}

.load-more-bar {
  padding: 10px;
  display: flex;
  justify-content: center;
}

@container (max-width: 520px) {
  .col-author {
    width: 88px;
  }
  .col-date {
    width: 92px;
  }
}

@container (max-width: 390px) {
  .col-author {
    display: none;
  }
}
</style>
