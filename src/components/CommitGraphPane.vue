<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { api } from "../api/tauri";
import type { CommitRow, RebaseAction } from "../api/types";
import {
  clampMenuPos, compareSelectedCommits, createFixupForCommit, handleGitOpResult,
  loadMoreLog, loadMoreLogTab, openBrowseTreeTab, openInteractiveRebaseModal,
  openPushUpToCommitPreview, openResetPreviewModal, openRewordModal,
  refreshCherryPickedHighlights, reloadLog, reloadLogTab, selectCommit, setError,
  state, uncommitLatest, type OpenLogTab,
} from "../stores/appStore";
import Icons from "./Icons.vue";

const props = defineProps<{ logTab?: OpenLogTab }>();

const ROW_HEIGHT = 26;
const OVERSCAN = 10;
const LANE_WIDTH = 14;
const LANE_COLORS = ["#e06c75", "#548af7", "#6aab73", "#d5b778", "#c678dd", "#56b6c2", "#e5c07b", "#98c379"];

const searchInputRef = ref<HTMLInputElement | null>(null);
const goToRefInputRef = ref<HTMLInputElement | null>(null);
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
const datePreset = ref("");
const matchCase = ref(activeFilterObj.value.matchCase);
const useRegex = ref(Boolean(activeFilterObj.value.useRegex));
const goToRefOpen = ref(false);
const goToRefText = ref("");
const contextMenu = ref<{ x: number; y: number; commit: CommitRow } | null>(null);

watch(() => [activeFilterObj.value.text, activeFilterObj.value.matchCase, activeFilterObj.value.useRegex], ([t, mc, rx]) => {
  textFilter.value = (t as string | null) ?? "";
  matchCase.value = Boolean(mc);
  useRegex.value = Boolean(rx);
});

const isThisTabActive = () => (props.logTab ? state.activeCenterTabId === props.logTab.id : state.activeCenterTabId === "log");

watch(() => state.triggerFocusSearchTick, () => { if (isThisTabActive()) void nextTick(() => searchInputRef.value?.focus()); });
watch(() => state.triggerGoToRefTick, () => { if (isThisTabActive()) { goToRefOpen.value = true; void nextTick(() => goToRefInputRef.value?.focus()); } });

watch(() => state.logScrollRestoreTick, () => {
  if (props.logTab) return;
  scrollTop.value = state.logScrollTop;
  void nextTick(() => {
    if (scrollContainerRef.value) scrollContainerRef.value.scrollTop = state.logScrollTop;
    scheduleDraw();
  });
});

watch(() => state.activeWorktreeId, () => {
  if (props.logTab) return;
  textFilter.value = state.logFilter.text ?? "";
  branchFilter.value = state.logFilter.branch ?? "";
  authorFilter.value = state.logFilter.author ?? "";
  pathFilter.value = state.logFilter.path ?? "";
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
const graphWidth = computed(() => Math.max(36, maxVisibleLanes.value * LANE_WIDTH + 14));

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

  const { start, items } = visibleWindow.value;
  const xForCol = (col: number) => 12 + col * LANE_WIDTH;
  const halfRow = ROW_HEIGHT / 2;
  ctx.lineWidth = 1.8;
  ctx.lineCap = "round";

  for (let idx = 0; idx < items.length; idx += 1) {
    const row = items[idx];
    const absIdx = start + idx;
    const yMid = absIdx * ROW_HEIGHT - scrollTop.value + halfRow;
    const yTop = yMid - halfRow;
    const yBot = yMid + halfRow;

    for (const edge of row.graph.passThrough) {
      ctx.strokeStyle = LANE_COLORS[edge.color % LANE_COLORS.length];
      ctx.beginPath();
      ctx.moveTo(xForCol(edge.fromCol), yTop);
      ctx.lineTo(xForCol(edge.toCol), yBot);
      ctx.stroke();
    }

    ctx.strokeStyle = LANE_COLORS[row.graph.color % LANE_COLORS.length];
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
      ctx.strokeStyle = LANE_COLORS[edge.color % LANE_COLORS.length];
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
    ctx.fillStyle = LANE_COLORS[row.graph.color % LANE_COLORS.length];
    ctx.beginPath();
    ctx.arc(cx, yMid, row.parents.length > 1 ? 4.3 : 3.6, 0, Math.PI * 2);
    ctx.fill();
    if (row.oid === state.selectedCommitOid || state.selectedCommitOids.includes(row.oid)) {
      ctx.strokeStyle = "#ffffff";
      ctx.lineWidth = 1.5;
      ctx.stroke();
      ctx.lineWidth = 1.8;
    }
  }
}

watch(() => [activeCommits.value, state.selectedCommitOid, state.selectedCommitOids, graphWidth.value], () => nextTick(scheduleDraw));

let resizeObs: ResizeObserver | null = null;
const closeContextMenu = () => { contextMenu.value = null; };
onMounted(() => {
  const initialTop = props.logTab ? props.logTab.scrollTop : state.logScrollTop;
  scrollTop.value = initialTop;
  if (scrollContainerRef.value) {
    scrollContainerRef.value.scrollTop = initialTop;
    viewportHeight.value = scrollContainerRef.value.clientHeight || 600;
    resizeObs = new ResizeObserver((entries) => {
      for (const e of entries) viewportHeight.value = e.contentRect.height || 600;
      scheduleDraw();
    });
    resizeObs.observe(scrollContainerRef.value);
    void nextTick(scheduleDraw);
  }
  window.addEventListener("click", closeContextMenu);
});
onUnmounted(() => {
  if (rafId) cancelAnimationFrame(rafId);
  resizeObs?.disconnect();
  window.removeEventListener("click", closeContextMenu);
});

const SINCE_MAP: Record<string, string> = { today: "midnight", "7d": "7 days ago", "30d": "30 days ago" };
function applyFilters() {
  const nextFilter = {
    text: textFilter.value.trim() || null, branch: branchFilter.value || null,
    author: authorFilter.value.trim() || null, path: pathFilter.value.trim() || null,
    since: SINCE_MAP[datePreset.value] ?? null, until: null, matchCase: matchCase.value, useRegex: useRegex.value,
  };
  if (props.logTab) { props.logTab.filter = nextFilter; props.logTab.scrollTop = 0; }
  else state.logFilter = nextFilter;
  doReload();
}

function clearFilters() {
  textFilter.value = branchFilter.value = authorFilter.value = pathFilter.value = datePreset.value = "";
  matchCase.value = useRegex.value = false;
  applyFilters();
}

async function toggleSettingFlag(key: "compactRefs" | "alignRefLabels" | "highlightCherryPicked") {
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

async function submitGoToRef() {
  if (!state.activeWorktreeId || !goToRefText.value.trim()) return;
  try {
    const oid = await api.resolveRevision(state.activeWorktreeId, goToRefText.value.trim(), state.viewGen);
    if (!oid) { state.bannerNotice = `未找到提交或分支：${goToRefText.value}`; return; }
    const idx = activeCommits.value.findIndex((c) => c.oid === oid);
    if (idx >= 0) { scrollToRowIndex(idx); goToRefOpen.value = false; }
    else state.bannerNotice = `提交 ${oid.slice(0, 7)} 不在当前筛选结果或已加载页中`;
    await selectCommit(oid, 0);
  } catch (err) { setError(err); }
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
  return `${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

function onRowKeyDown(event: KeyboardEvent, absIdx: number) {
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

function openContextMenu(event: MouseEvent, commit: CommitRow) {
  event.preventDefault();
  if (!state.selectedCommitOids.includes(commit.oid)) void selectCommit(commit.oid, 0);
  const pos = clampMenuPos(event.clientX, event.clientY, 220, 460);
  contextMenu.value = { ...pos, commit };
}

function copyAndClose(text: string) {
  closeContextMenu();
  void navigator.clipboard.writeText(text);
}

async function runCtxOp(fn: (wtId: string) => Promise<void>) {
  closeContextMenu();
  if (!state.activeWorktreeId) return;
  try { await fn(state.activeWorktreeId); } catch (err) { setError(err); }
}

function squashSelectedFromMenu() {
  closeContextMenu();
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
  closeContextMenu();
  const targetOid = dir === "parent" ? commit.parents[0] : activeCommits.value.find((c) => c.parents.includes(commit.oid))?.oid;
  if (!targetOid) { if (dir === "child") state.bannerNotice = "当前已加载页中未找到子提交"; return; }
  const idx = activeCommits.value.findIndex((c) => c.oid === targetOid);
  if (idx >= 0) scrollToRowIndex(idx);
  await selectCommit(targetOid, 0);
}
</script>

<template>
  <section class="log-pane">
    <div class="filter-bar">
      <div class="search-wrap">
        <Icons name="search" :size="13" />
        <input ref="searchInputRef" v-model="textFilter" class="filter-input" placeholder="搜索提交说明或哈希…" @keyup.enter="applyFilters" />
        <button class="case-btn" :class="{ active: matchCase }" title="区分大小写" @click="matchCase = !matchCase; applyFilters()">Cc</button>
        <button class="case-btn mono" :class="{ active: useRegex }" title="正则表达式匹配" @click="useRegex = !useRegex; applyFilters()">.*</button>
      </div>
      <select v-model="branchFilter" class="filter-select" @change="applyFilters">
        <option value="">全部分支</option>
        <option value="HEAD">仅 HEAD</option>
        <option v-for="b in state.branches" :key="b.fullRef" :value="b.name">{{ b.name }}</option>
      </select>
      <select v-model="datePreset" class="filter-select" @change="applyFilters">
        <option value="">全部日期</option>
        <option value="today">今天</option>
        <option value="7d">近 7 天</option>
        <option value="30d">近 30 天</option>
      </select>
      <input v-model="authorFilter" class="filter-small" placeholder="作者" @keyup.enter="applyFilters" />
      <input v-model="pathFilter" class="filter-small" placeholder="路径" @keyup.enter="applyFilters" />
      <button class="btn btn-ghost" @click="applyFilters">筛选</button>
      <button v-if="textFilter || branchFilter || authorFilter || pathFilter || datePreset" class="btn btn-ghost" @click="clearFilters">清除</button>
      <button class="btn btn-ghost" title="定位提交或分支 (Ctrl+G)" @click="goToRefOpen = !goToRefOpen">定位</button>
      <button class="case-btn" :class="{ active: state.settings.compactRefs }" @click="toggleSettingFlag('compactRefs')">紧凑</button>
      <button class="case-btn" :class="{ active: state.settings.alignRefLabels }" @click="toggleSettingFlag('alignRefLabels')">对齐</button>
      <button class="case-btn" :class="{ active: state.settings.highlightCherryPicked }" @click="toggleSettingFlag('highlightCherryPicked')">已拣选</button>
      <button class="case-btn" :class="{ active: state.settings.detailLayout === 'bottom' }" @click="toggleDetailLayoutMode">{{ state.settings.detailLayout === "bottom" ? "底部详情" : "右侧详情" }}</button>
      <button class="btn btn-ghost" title="刷新日志" @click="doReload()"><Icons name="refresh" :size="14" /></button>
    </div>

    <div v-if="goToRefOpen" class="sub-banner">
      <input ref="goToRefInputRef" v-model="goToRefText" class="input" style="flex:1" placeholder="输入分支名、标签或提交哈希，按 Enter 跳转…" @keyup.enter="submitGoToRef" />
      <button class="btn btn-primary" @click="submitGoToRef">跳转</button>
      <button class="btn btn-ghost" @click="goToRefOpen = false">✕</button>
    </div>

    <div v-if="state.comparison" class="sub-banner">
      <span>比较方向：<strong class="mono">{{ state.comparison.baseLabel }}</strong> → <strong class="mono">{{ state.comparison.targetLabel }}</strong>（{{ state.comparison.commits.length }} 提交，{{ state.comparison.files.length }} 文件）</span>
      <button class="btn btn-ghost" @click="state.comparison = null; state.selectedCommitOids = []">清除比较</button>
    </div>

    <div v-if="state.status?.detached" class="sub-banner detached">
      <span>当前处于分离 HEAD ({{ state.status.branchOid?.slice(0, 7) }})</span>
      <button class="btn" @click="state.modal = { kind: 'newBranch', branchStartPoint: state.status.branchOid }">从此新建分支…</button>
    </div>

    <div class="table-header">
      <div class="col-graph" :style="{ width: `${graphWidth}px` }" />
      <div class="col-subject">提交说明</div>
      <div class="col-author">作者</div>
      <div class="col-date">日期</div>
    </div>

    <div class="scroll-wrap">
      <button v-if="!props.logTab && state.newCommitsAvailable" class="new-commits-pill" @click="jumpToTopWithLatest">有新提交 · 回到顶部</button>
      <div v-if="!activeLoading && activeCommits.length === 0" class="placeholder">
        {{ state.status?.unborn ? "尚无提交（空仓库）" : "没有匹配的提交记录" }}
      </div>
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
            :class="{ selected: row.oid === state.selectedCommitOid || state.selectedCommitOids.includes(row.oid) }"
            :style="{ top: `${(visibleWindow.start + localIdx) * ROW_HEIGHT}px`, height: `${ROW_HEIGHT}px` }"
            tabindex="0"
            @click="selectCommit(row.oid, 0, $event.ctrlKey || $event.metaKey)"
            @keydown="onRowKeyDown($event, visibleWindow.start + localIdx)"
            @contextmenu="openContextMenu($event, row)"
          >
            <div class="col-graph" :style="{ width: `${graphWidth}px` }" />
            <div class="col-subject">
              <span class="ref-group" :class="{ aligned: state.settings.alignRefLabels }">
                <span v-for="r in row.refs.filter((x) => state.settings.showTagNames || x.kind !== 'tag')" :key="`${r.kind}:${r.name}`" class="ref-pill" :class="[`ref-${r.kind}`, { compact: state.settings.compactRefs }]" :title="r.name">{{ r.name }}</span>
                <span v-if="state.settings.highlightCherryPicked && state.cherryPickedOids[row.oid]" class="ref-pill ref-cherry">✓ 已拣选</span>
              </span>
              <span class="subject-text">{{ row.subject }}</span>
            </div>
            <div class="col-author">{{ row.authorName }}</div>
            <div class="col-date mono">{{ formatTime(state.settings.preferCommitDate ? row.committerTime : row.authorTime) }}</div>
          </div>
        </div>
        <div v-if="activeHasMore" class="load-more-bar">
          <button class="btn" :disabled="activeLoading" @click="doLoadMore">{{ activeLoading ? "加载中..." : `加载更多（已显示 ${activeCommits.length} 条）` }}</button>
        </div>
        <div v-else-if="activeCapped" class="load-more-bar muted">
          已达到单页内存显示上限（{{ activeCommits.length }} 条），请使用上方筛选条件或“定位”查找更早提交
        </div>
      </div>
    </div>

    <div v-if="contextMenu" class="context-menu" :style="{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }" @click.stop>
      <button class="ctx-item" @click="copyAndClose(contextMenu.commit.oid)">复制完整哈希</button>
      <button class="ctx-item" @click="copyAndClose(contextMenu.commit.shortOid)">复制短哈希</button>
      <button class="ctx-item" @click="copyAndClose(contextMenu.commit.subject)">复制提交标题</button>
      <button class="ctx-item" @click="state.modal = { kind: 'newBranch', branchStartPoint: contextMenu.commit.oid }; closeContextMenu()">从此提交新建分支…</button>
      <button class="ctx-item" @click="state.modal = { kind: 'createTag', tagTargetOid: contextMenu.commit.oid }; closeContextMenu()">在此提交打标签…</button>
      <button class="ctx-item" @click="openBrowseTreeTab(contextMenu.commit.oid, contextMenu.commit.shortOid); closeContextMenu()">浏览此提交文件树</button>
      <button class="ctx-item" @click="runCtxOp(async (wt) => handleGitOpResult(await api.cherryPickCommit(wt, contextMenu!.commit.oid)))">拣选 (Cherry-pick)</button>
      <button class="ctx-item" @click="runCtxOp(async (wt) => handleGitOpResult(await api.revertCommit(wt, contextMenu!.commit.oid)))">回退此提交 (Revert)</button>
      <button class="ctx-item" @click="runCtxOp(async (wt) => handleGitOpResult(await api.mergeRef(wt, contextMenu!.commit.oid)))">合并到当前分支</button>
      <button class="ctx-item" @click="runCtxOp(async (wt) => handleGitOpResult(await api.rebaseOnto(wt, contextMenu!.commit.oid)))">将当前分支变基到此提交</button>
      <button class="ctx-item" @click="openRewordModal(contextMenu.commit.oid, contextMenu.commit.subject); closeContextMenu()">修改提交说明 (Reword)…</button>
      <button class="ctx-item" @click="openResetPreviewModal(contextMenu.commit.oid); closeContextMenu()">重置当前分支到此提交…</button>
      <button v-if="contextMenu.commit.oid === state.status?.branchOid" class="ctx-item" @click="closeContextMenu(); uncommitLatest()">撤销最新提交 (Uncommit)</button>
      <button class="ctx-item" @click="openInteractiveRebaseModal(contextMenu.commit.oid); closeContextMenu()">交互式变基从此提交之后…</button>
      <button class="ctx-item" @click="openInteractiveRebaseModal(contextMenu.commit.parents[0] ?? '--root', { [contextMenu.commit.oid]: 'drop' }); closeContextMenu()">丢弃此提交 (Drop)…</button>
      <button v-if="state.selectedCommitOids.length >= 2" class="ctx-item" @click="squashSelectedFromMenu">压缩所选提交 (Squash)…</button>
      <button class="ctx-item" @click="createFixupForCommit(contextMenu.commit.oid); closeContextMenu()">创建 Fixup 提交 (需已暂存)</button>
      <button class="ctx-item" @click="openPushUpToCommitPreview(contextMenu.commit.oid); closeContextMenu()">推送到此提交…</button>
      <button v-if="contextMenu.commit.parents.length > 0" class="ctx-item" @click="jumpToRelated(contextMenu.commit, 'parent')">跳到父提交</button>
      <button class="ctx-item" @click="jumpToRelated(contextMenu.commit, 'child')">跳到子提交</button>
      <button v-if="state.selectedCommitOids.length === 2" class="ctx-item" @click="closeContextMenu(); compareSelectedCommits(state.selectedCommitOids[0], state.selectedCommitOids[1])">比较所选两个提交</button>
    </div>
  </section>
</template>

<style scoped>
.log-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-canvas); min-width: 0; position: relative; }
.filter-bar { display: flex; align-items: center; gap: 5px; padding: 5px 8px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); flex-wrap: wrap; }
.search-wrap { display: flex; align-items: center; gap: 5px; background: var(--bg-input); border: 1px solid var(--border-strong); border-radius: 4px; padding: 2px 6px; flex: 1; min-width: 150px; }
.filter-input { border: none; background: transparent; outline: none; flex: 1; min-width: 80px; }
.case-btn { border: 1px solid transparent; background: transparent; border-radius: 3px; padding: 1px 4px; cursor: pointer; font-size: 11px; color: var(--text-muted); }
.case-btn.active { background: var(--bg-selected); color: var(--text-strong); border-color: var(--accent); }
.filter-select, .filter-small { background: var(--bg-input); border: 1px solid var(--border-strong); border-radius: 4px; padding: 3px 6px; font-size: 12px; }
.filter-small { width: 82px; }
.sub-banner { padding: 5px 8px; background: var(--bg-surface-alt); border-bottom: 1px solid var(--border-subtle); display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.sub-banner.detached { color: var(--status-untracked); }
.table-header { height: 24px; display: flex; align-items: center; background: var(--bg-surface-alt); border-bottom: 1px solid var(--border-subtle); font-size: 11.5px; color: var(--text-muted); padding-right: 10px; flex-shrink: 0; }
.scroll-wrap { flex: 1; position: relative; min-height: 0; display: flex; flex-direction: column; }
.log-scroll { flex: 1; overflow-y: auto; overflow-x: hidden; position: relative; }
.new-commits-pill { position: absolute; top: 8px; left: 50%; transform: translateX(-50%); z-index: 10; background: var(--accent); color: #ffffff; border: none; border-radius: 14px; padding: 4px 12px; cursor: pointer; box-shadow: 0 4px 12px rgba(0, 0, 0, 0.35); }
.canvas-sticky { position: sticky; top: 0; left: 0; height: 0; z-index: 2; pointer-events: none; }
.graph-canvas { display: block; }
.virtual-spacer { position: relative; width: 100%; }
.commit-row { position: absolute; left: 0; right: 0; display: flex; align-items: center; padding-right: 10px; cursor: pointer; }
.commit-row:hover { background: var(--bg-hover); }
.commit-row.selected { background: var(--bg-selected); color: var(--text-strong); }
.col-graph { flex-shrink: 0; }
.col-subject { flex: 1; min-width: 0; display: flex; align-items: center; gap: 5px; overflow: hidden; }
.subject-text { order: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ref-group { display: inline-flex; align-items: center; gap: 4px; flex-shrink: 0; order: 0; }
.ref-group.aligned { order: 2; margin-left: auto; }
.col-author { width: 110px; flex-shrink: 0; padding-left: 8px; color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.col-date { width: 96px; flex-shrink: 0; text-align: right; color: var(--text-muted); font-size: 11.5px; }
.ref-pill { padding: 0 5px; border-radius: 3px; font-size: 11px; flex-shrink: 0; }
.ref-pill.compact { max-width: 96px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ref-cherry { background: var(--status-added-bg); color: var(--text-strong); border: 1px solid var(--border-subtle); }
.ref-head { background: var(--badge-head-bg); color: var(--text-strong); }
.ref-localBranch { background: var(--badge-local-bg); color: var(--text-strong); }
.ref-remoteBranch { background: var(--badge-remote-bg); color: var(--text-strong); }
.ref-tag { background: var(--badge-tag-bg); color: var(--text-strong); }
.load-more-bar { padding: 10px; display: flex; justify-content: center; }
</style>
