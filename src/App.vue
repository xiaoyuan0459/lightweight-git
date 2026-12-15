<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, onUnmounted, ref, watch } from "vue";
import ChangesPane from "./components/ChangesPane.vue";
import CommitDetailPane from "./components/CommitDetailPane.vue";
import CommitGraphPane from "./components/CommitGraphPane.vue";
import EmptyWorkspace from "./components/EmptyWorkspace.vue";
import StatusBar from "./components/StatusBar.vue";
import TopToolbar from "./components/TopToolbar.vue";
import { useShortcuts } from "./composables/useShortcuts";
import { useSplitter } from "./composables/useSplitter";
import {
  activeCenterTab, closeDiffTab, initializeWorkspace, openAdditionalLogTab, persistCurrentViewState, state,
} from "./stores/appStore";

const BlameTabPane = defineAsyncComponent(() => import("./components/BlameTabPane.vue"));
const BlankDiffTabPane = defineAsyncComponent(() => import("./components/BlankDiffTabPane.vue"));
const BrowseRevTabPane = defineAsyncComponent(() => import("./components/BrowseRevTabPane.vue"));
const CombinedDiffTabPane = defineAsyncComponent(() => import("./components/CombinedDiffTabPane.vue"));
const CommitHistoryTabPane = defineAsyncComponent(() => import("./components/CommitHistoryTabPane.vue"));
const ConflictEditorPane = defineAsyncComponent(() => import("./components/ConflictEditorPane.vue"));
const ConsoleDrawer = defineAsyncComponent(() => import("./components/ConsoleDrawer.vue"));
const DiffTabPane = defineAsyncComponent(() => import("./components/DiffTabPane.vue"));
const InteractiveRebaseModal = defineAsyncComponent(() => import("./components/InteractiveRebaseModal.vue"));
const MultiRepoOverview = defineAsyncComponent(() => import("./components/MultiRepoOverview.vue"));
const OperationPreviewModal = defineAsyncComponent(() => import("./components/OperationPreviewModal.vue"));
const SettingsModal = defineAsyncComponent(() => import("./components/SettingsModal.vue"));
const WorktreesModal = defineAsyncComponent(() => import("./components/WorktreesModal.vue"));

useShortcuts();
const { leftPct, rightPct, bottomPx, startDrag, resetPane } = useSplitter(
  state.paneLeftPct, state.paneRightPct, 250,
  { onCommit: (l, r) => { state.paneLeftPct = l; state.paneRightPct = r; void persistCurrentViewState(); } },
);
watch(() => [state.paneLeftPct, state.paneRightPct] as const, ([l, r]) => { leftPct.value = l; rightPct.value = r; });

const mainAreaRef = ref<HTMLElement | null>(null);
const windowWidth = ref(typeof window !== "undefined" ? window.innerWidth : 1360);
const collapseRight = computed(() => windowWidth.value < 920);
const collapseLeft = computed(() => windowWidth.value < 700);
const isBottomLayout = computed(() => state.settings.detailLayout === "bottom");
const narrowDrawer = ref<"none" | "left" | "right">("none");

const showOperationModal = computed(() =>
  state.modal.kind !== "none" && !["settings", "interactiveRebase", "worktrees"].includes(state.modal.kind),
);

watch([collapseLeft, collapseRight], ([lc, rc]) => {
  if (!lc && narrowDrawer.value === "left") narrowDrawer.value = "none";
  if (!rc && narrowDrawer.value === "right") narrowDrawer.value = "none";
});

const gridLayoutStyle = computed(() => {
  if (collapseLeft.value) return { gridTemplateColumns: "1fr", gridTemplateRows: "1fr", gridTemplateAreas: '"center"' };
  if (collapseRight.value) return { gridTemplateColumns: `${leftPct.value}% 4px 1fr`, gridTemplateRows: "1fr", gridTemplateAreas: '"changes splitL center"' };
  if (isBottomLayout.value) {
    return {
      gridTemplateColumns: `${leftPct.value}% 4px 1fr`,
      gridTemplateRows: `minmax(180px, 1fr) 4px ${bottomPx.value}px`,
      gridTemplateAreas: '"changes splitL center" "changes splitL splitB" "changes splitL detail"',
    };
  }
  return { gridTemplateColumns: `${leftPct.value}% 4px 1fr 4px ${rightPct.value}%`, gridTemplateRows: "1fr", gridTemplateAreas: '"changes splitL center splitR detail"' };
});

const onResize = () => { windowWidth.value = window.innerWidth; };
onMounted(() => { window.addEventListener("resize", onResize); void initializeWorkspace(); });
onUnmounted(() => { window.removeEventListener("resize", onResize); });

function beginDrag(side: "left" | "right" | "bottom", event: PointerEvent) {
  const span = side === "bottom" ? (mainAreaRef.value?.clientHeight ?? window.innerHeight) : (mainAreaRef.value?.clientWidth ?? window.innerWidth);
  startDrag(side, span, event);
}
</script>

<template>
  <div class="app-root">
    <TopToolbar />
    <div v-if="state.bannerError" class="banner banner-error">
      <span>{{ state.bannerError }}</span>
      <button class="btn btn-ghost" @click="state.bannerError = null">✕</button>
    </div>
    <div v-else-if="state.bannerNotice" class="banner banner-notice">
      <span>{{ state.bannerNotice }}</span>
      <button class="btn btn-ghost" @click="state.bannerNotice = null">✕</button>
    </div>

    <EmptyWorkspace v-if="state.repositories.length === 0" />
    <MultiRepoOverview v-else-if="state.viewMode === 'overview' || !state.activeWorktreeId" />

    <main v-else ref="mainAreaRef" class="three-pane" :style="gridLayoutStyle">
      <ChangesPane v-if="!collapseLeft" style="grid-area: changes;" />
      <div v-if="!collapseLeft" class="splitter" style="grid-area: splitL;" @pointerdown="beginDrag('left', $event)" @dblclick="resetPane('left')" />

      <section class="center-pane" style="grid-area: center;">
        <div class="center-tabs">
          <button v-if="collapseLeft" class="tab-btn drawer-trigger" :class="{ active: narrowDrawer === 'left' }" @click="narrowDrawer = narrowDrawer === 'left' ? 'none' : 'left'">变更</button>
          <button class="tab-btn" :class="{ active: state.activeCenterTabId === 'log' }" @click="state.activeCenterTabId = 'log'">
            日志: {{ state.status?.branchHead ?? "HEAD" }}
          </button>
          <div v-for="tab in state.centerTabs" :key="tab.id" class="tab-btn" :class="{ active: state.activeCenterTabId === tab.id }" @click="state.activeCenterTabId = tab.id">
            <span>{{ tab.title }}</span>
            <button class="tab-close" title="关闭标签" @click.stop="closeDiffTab(tab.id)">✕</button>
          </div>
          <button class="tab-add" title="新建独立日志标签" aria-label="新建日志标签" @click="openAdditionalLogTab()">+</button>
          <button v-if="collapseRight" class="tab-btn drawer-trigger drawer-right-trigger" :class="{ active: narrowDrawer === 'right' }" @click="narrowDrawer = narrowDrawer === 'right' ? 'none' : 'right'">详情</button>
        </div>

        <div class="center-content">
          <CommitGraphPane v-show="state.activeCenterTabId === 'log'" />
          <CommitGraphPane v-if="activeCenterTab?.tabKind === 'log'" :key="activeCenterTab.id" :log-tab="activeCenterTab" />
          <DiffTabPane v-else-if="activeCenterTab?.tabKind === 'diff'" :key="activeCenterTab.id" :tab="activeCenterTab" />
          <ConflictEditorPane v-else-if="activeCenterTab?.tabKind === 'conflict'" :key="activeCenterTab.id" :tab="activeCenterTab" />
          <CommitHistoryTabPane v-else-if="activeCenterTab?.tabKind === 'history' || activeCenterTab?.tabKind === 'blockHistory'" :key="activeCenterTab.id" :tab="activeCenterTab" />
          <BlameTabPane v-else-if="activeCenterTab?.tabKind === 'blame'" :key="activeCenterTab.id" :tab="activeCenterTab" />
          <CombinedDiffTabPane v-else-if="activeCenterTab?.tabKind === 'combinedDiff'" :key="activeCenterTab.id" :tab="activeCenterTab" />
          <BrowseRevTabPane v-else-if="activeCenterTab?.tabKind === 'tree'" :key="activeCenterTab.id" :tab="activeCenterTab" />
          <BlankDiffTabPane v-else-if="activeCenterTab?.tabKind === 'blankDiff'" :key="activeCenterTab.id" :tab="activeCenterTab" />
        </div>
      </section>

      <div v-if="!collapseRight && !isBottomLayout" class="splitter" style="grid-area: splitR;" @pointerdown="beginDrag('right', $event)" @dblclick="resetPane('right')" />
      <div v-if="!collapseRight && isBottomLayout" class="splitter-h" style="grid-area: splitB;" @pointerdown="beginDrag('bottom', $event)" @dblclick="resetPane('bottom')" />
      <CommitDetailPane v-if="!collapseRight" style="grid-area: detail;" :class="{ 'bottom-detail': isBottomLayout }" />

      <div v-if="(collapseLeft && narrowDrawer === 'left') || (collapseRight && narrowDrawer === 'right')" class="drawer-backdrop" @click.self="narrowDrawer = 'none'">
        <div class="pane-drawer" :class="narrowDrawer === 'left' ? 'drawer-left' : 'drawer-right'">
          <ChangesPane v-if="narrowDrawer === 'left'" />
          <CommitDetailPane v-else />
        </div>
      </div>
    </main>

    <ConsoleDrawer v-if="state.consoleOpen" />
    <StatusBar />
    <OperationPreviewModal v-if="showOperationModal" />
    <InteractiveRebaseModal v-if="state.modal.kind === 'interactiveRebase'" />
    <WorktreesModal v-if="state.modal.kind === 'worktrees'" />
    <SettingsModal v-if="state.modal.kind === 'settings'" />
  </div>
</template>

<style scoped>
.app-root { display: flex; flex-direction: column; width: 100%; height: 100%; overflow: hidden; }
.banner { padding: 5px 12px; display: flex; align-items: center; justify-content: space-between; font-size: 12px; flex-shrink: 0; }
.banner-error { background: var(--status-deleted-bg); color: var(--status-deleted); border-bottom: 1px solid var(--status-deleted); }
.banner-notice { background: var(--bg-selected-muted); color: var(--text-strong); border-bottom: 1px solid var(--accent); }
.three-pane { flex: 1; display: grid; min-height: 0; overflow: hidden; position: relative; }
.splitter { background: var(--border-subtle); cursor: col-resize; transition: background 0.15s; }
.splitter-h { background: var(--border-subtle); cursor: row-resize; transition: background 0.15s; }
.splitter:hover, .splitter-h:hover { background: var(--accent); }
.center-pane { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
.center-tabs { height: 32px; display: flex; align-items: stretch; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); overflow-x: auto; flex-shrink: 0; }
.tab-btn { display: inline-flex; align-items: center; gap: 8px; padding: 0 12px; border: none; border-right: 1px solid var(--border-subtle); background: transparent; color: var(--text-muted); cursor: pointer; white-space: nowrap; }
.tab-btn:hover { background: var(--bg-hover); }
.tab-btn.active { background: var(--bg-canvas); color: var(--text-strong); border-bottom: 2px solid var(--accent); }
.tab-close { border: none; background: transparent; color: var(--text-muted); cursor: pointer; padding: 0 2px; font-size: 11px; }
.tab-close:hover { color: var(--text-strong); }
.center-content { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.bottom-detail { border-top: 2px solid var(--border-strong); }
.tab-add { border: none; border-right: 1px solid var(--border-subtle); background: transparent; color: var(--text-muted); cursor: pointer; padding: 0 10px; font-size: 14px; font-weight: 600; }
.tab-add:hover { background: var(--bg-hover); color: var(--text-strong); }
.drawer-trigger { color: var(--accent); font-weight: 500; }
.drawer-right-trigger { margin-left: auto; border-left: 1px solid var(--border-subtle); border-right: none; }
.drawer-backdrop { position: absolute; inset: 0; background: rgba(0, 0, 0, 0.38); z-index: 30; display: flex; }
.pane-drawer { width: min(360px, 86vw); height: 100%; background: var(--bg-canvas); box-shadow: var(--shadow-modal); display: flex; flex-direction: column; }
.drawer-left { border-right: 1px solid var(--border-strong); }
.drawer-right { margin-left: auto; border-left: 1px solid var(--border-strong); }
</style>
