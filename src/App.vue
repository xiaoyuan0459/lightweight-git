<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { TooltipProvider } from "reka-ui";
import { api } from "./api/tauri";
import ChangesPane from "./components/ChangesPane.vue";
import CommitDetailPane from "./components/CommitDetailPane.vue";
import CommitGraphPane from "./components/CommitGraphPane.vue";
import EmptyWorkspace from "./components/EmptyWorkspace.vue";
import FileIcon from "./components/FileIcon.vue";
import GitAuthModal from "./components/GitAuthModal.vue";
import Icons from "./components/Icons.vue";
import StatusBar from "./components/StatusBar.vue";
import ToastHost from "./components/ToastHost.vue";
import TopToolbar from "./components/TopToolbar.vue";
import VaultUnlockModal from "./components/VaultUnlockModal.vue";
import UiTooltip from "./components/ui/UiTooltip.vue";
import { shortcutHint, useShortcuts } from "./composables/useShortcuts";
import { useSplitter } from "./composables/useSplitter";
import { shouldAllowNativeContextMenu } from "./utils/overlayGuard";
import {
  activeCenterTab, activeDiffTab, closeDiffTab, initializeWorkspace, loadOperationLogs, openAdditionalLogTab,
  openBlameTab, openBlankDiffTab, openFileHistoryTab, openGitHubPrModal, openPushPreview, openRepositoryDialog,
  openUpdateFfPreview, openWorktreesModal, persistCurrentViewState, refreshActiveRepo, reloadLogTab, state,
  stepDiffFile, t, toggleAmend,
} from "./stores/appStore";

const BlameTabPane = defineAsyncComponent(() => import("./components/BlameTabPane.vue"));
const BlankDiffTabPane = defineAsyncComponent(() => import("./components/BlankDiffTabPane.vue"));
const BrowseRevTabPane = defineAsyncComponent(() => import("./components/BrowseRevTabPane.vue"));
const CombinedDiffTabPane = defineAsyncComponent(() => import("./components/CombinedDiffTabPane.vue"));
const CommitHistoryTabPane = defineAsyncComponent(() => import("./components/CommitHistoryTabPane.vue"));
const ConflictEditorPane = defineAsyncComponent(() => import("./components/ConflictEditorPane.vue"));
const ConsoleDrawer = defineAsyncComponent(() => import("./components/ConsoleDrawer.vue"));
const DiffTabPane = defineAsyncComponent(() => import("./components/DiffTabPane.vue"));
const FeedbackModal = defineAsyncComponent(() => import("./components/FeedbackModal.vue"));
const GitHubPrModal = defineAsyncComponent(() => import("./components/GitHubPrModal.vue"));
const InteractiveRebaseModal = defineAsyncComponent(() => import("./components/InteractiveRebaseModal.vue"));
const MultiRepoOverview = defineAsyncComponent(() => import("./components/MultiRepoOverview.vue"));
const OperationPreviewModal = defineAsyncComponent(() => import("./components/OperationPreviewModal.vue"));
const SettingsModal = defineAsyncComponent(() => import("./components/SettingsModal.vue"));
const WorktreesModal = defineAsyncComponent(() => import("./components/WorktreesModal.vue"));

const toolbar = ref<InstanceType<typeof TopToolbar> | null>(null);
const overview = ref<InstanceType<typeof MultiRepoOverview> | null>(null);
const changesPane = ref<InstanceType<typeof ChangesPane> | null>(null);
const detailPane = ref<InstanceType<typeof CommitDetailPane> | null>(null);
const mainLog = ref<InstanceType<typeof CommitGraphPane> | null>(null);
const extraLog = ref<InstanceType<typeof CommitGraphPane> | null>(null);
const diffPane = ref<InstanceType<typeof DiffTabPane> | null>(null);
const conflictPane = ref<InstanceType<typeof ConflictEditorPane> | null>(null);
const blankDiffPane = ref<InstanceType<typeof BlankDiffTabPane> | null>(null);

const { leftPct, rightPct, bottomPx, startDrag, resetPane } = useSplitter(
  state.paneLeftPct, state.paneRightPct, 250,
  { onCommit: (l, r) => { state.paneLeftPct = l; state.paneRightPct = r; void persistCurrentViewState(); } },
);
watch(() => [state.paneLeftPct, state.paneRightPct] as const, ([l, r]) => { leftPct.value = l; rightPct.value = r; });

const mainAreaRef = ref<HTMLElement | null>(null);
const windowWidth = ref(typeof window !== "undefined" ? window.innerWidth : 1360);
const collapseRight = computed(() => windowWidth.value < 1040);
const collapseLeft = computed(() => windowWidth.value < 780);
const isBottomLayout = computed(() => state.settings.detailLayout === "bottom");
const narrowDrawer = ref<"none" | "left" | "right">("none");

const showLeftColumn = computed(() => !collapseLeft.value && state.leftPaneOpen);
const showRightColumn = computed(() => !collapseRight.value && state.rightPaneOpen);

const showOperationModal = computed(() =>
  state.modal.kind !== "none" && !["settings", "interactiveRebase", "worktrees", "githubPr", "feedback"].includes(state.modal.kind),
);

watch([collapseLeft, collapseRight], ([lc, rc]) => {
  if (!lc && narrowDrawer.value === "left") narrowDrawer.value = "none";
  if (!rc && narrowDrawer.value === "right") narrowDrawer.value = "none";
});

const gridLayoutStyle = computed(() => {
  const hasLeft = showLeftColumn.value;
  const hasRight = showRightColumn.value;
  const leftCol = `clamp(256px, ${leftPct.value}%, 460px)`;
  const rightCol = `clamp(240px, ${rightPct.value}%, 480px)`;

  if (!hasLeft && !hasRight) {
    return { gridTemplateColumns: "1fr", gridTemplateRows: "1fr", gridTemplateAreas: '"center"' };
  }
  if (!hasLeft && hasRight) {
    if (isBottomLayout.value) {
      return {
        gridTemplateColumns: "1fr",
        gridTemplateRows: `minmax(180px, 1fr) 6px ${bottomPx.value}px`,
        gridTemplateAreas: '"center" "splitB" "detail"',
      };
    }
    return {
      gridTemplateColumns: `minmax(320px, 1fr) 6px ${rightCol}`,
      gridTemplateRows: "1fr",
      gridTemplateAreas: '"center splitR detail"',
    };
  }
  if (hasLeft && !hasRight) {
    return {
      gridTemplateColumns: `${leftCol} 6px minmax(320px, 1fr)`,
      gridTemplateRows: "1fr",
      gridTemplateAreas: '"changes splitL center"',
    };
  }
  if (isBottomLayout.value) {
    return {
      gridTemplateColumns: `${leftCol} 6px minmax(320px, 1fr)`,
      gridTemplateRows: `minmax(180px, 1fr) 6px ${bottomPx.value}px`,
      gridTemplateAreas: '"changes splitL center" "changes splitL splitB" "changes splitL detail"',
    };
  }
  return {
    gridTemplateColumns: `${leftCol} 6px minmax(320px, 1fr) 6px ${rightCol}`,
    gridTemplateRows: "1fr",
    gridTemplateAreas: '"changes splitL center splitR detail"',
  };
});

const onResize = () => { windowWidth.value = window.innerWidth; };
const onGlobalContextMenu = (event: MouseEvent) => {
  if (!shouldAllowNativeContextMenu(event)) {
    event.preventDefault();
  }
};
onMounted(() => {
  window.addEventListener("resize", onResize);
  window.addEventListener("contextmenu", onGlobalContextMenu);
  void initializeWorkspace();
});
onUnmounted(() => {
  window.removeEventListener("resize", onResize);
  window.removeEventListener("contextmenu", onGlobalContextMenu);
});

function beginDrag(side: "left" | "right" | "bottom", event: PointerEvent) {
  const span = side === "bottom" ? (mainAreaRef.value?.clientHeight ?? window.innerHeight) : (mainAreaRef.value?.clientWidth ?? window.innerWidth);
  startDrag(side, span, event);
}

function toggleCommitStripe() {
  if (state.viewMode === "overview" && state.activeWorktreeId) {
    state.viewMode = "single";
    state.leftPaneOpen = true;
    return;
  }
  if (collapseLeft.value) narrowDrawer.value = narrowDrawer.value === "left" ? "none" : "left";
  else state.leftPaneOpen = !state.leftPaneOpen;
}

function focusLogStripe() {
  if (state.activeWorktreeId) {
    state.viewMode = "single";
    state.activeCenterTabId = "log";
  }
}

function toggleOverviewStripe() {
  if (state.repositories.length === 0) return;
  if (state.viewMode === "overview" && state.activeWorktreeId) state.viewMode = "single";
  else state.viewMode = "overview";
}

function toggleDetailStripe() {
  if (state.viewMode === "overview" && state.activeWorktreeId) {
    state.viewMode = "single";
    state.rightPaneOpen = true;
    return;
  }
  if (collapseRight.value) narrowDrawer.value = narrowDrawer.value === "right" ? "none" : "right";
  else state.rightPaneOpen = !state.rightPaneOpen;
}

async function toggleConsoleStripe() {
  state.consoleOpen = !state.consoleOpen;
  if (state.consoleOpen) await loadOperationLogs();
}

async function openBannerConsole() {
  state.consoleOpen = true;
  await loadOperationLogs();
}

async function toggleDetailLayout() {
  state.settings.detailLayout = state.settings.detailLayout === "bottom" ? "right" : "bottom";
  if (state.tauriAvailable) await api.updateSettings(state.settings);
}

function openMoreTools() {
  if (state.activeWorktreeId) openWorktreesModal("worktrees");
  else void openRepositoryDialog();
}

const inOverview = computed(() => state.viewMode === "overview" || !state.activeWorktreeId);
const currentLog = computed(() => activeCenterTab.value?.tabKind === "log" ? extraLog.value : mainLog.value);

function canLeaveTab() {
  if (!conflictPane.value?.hasEdits() && !blankDiffPane.value?.hasEdits()) return true;
  state.bannerNotice = t("shortcuts.keepEdits");
  return false;
}

function showChanges(tab: typeof state.leftSubTab, message = false) {
  state.leftPaneOpen = true;
  state.leftSubTab = tab;
  if (collapseLeft.value) narrowDrawer.value = "left";
  if (tab === "changes") void nextTick(() => changesPane.value?.focusChanges(message));
}

function switchTab(delta: -1 | 1) {
  if (!state.centerTabs.length || !canLeaveTab()) return;
  const ids = ["log", ...state.centerTabs.map(tab => tab.id)];
  state.activeCenterTabId = ids[(ids.indexOf(state.activeCenterTabId) + delta + ids.length) % ids.length];
}

watch(() => state.activeCenterTabId, () => {
  void nextTick(() => mainAreaRef.value?.querySelector(".pill-tab.active[data-center-tab]")?.scrollIntoView({ block: "nearest", inline: "nearest" }));
});

function closeCurrentTab() {
  if (activeCenterTab.value && canLeaveTab()) closeDiffTab(activeCenterTab.value.id);
}

function focusSearch(locate = false) {
  if (!locate && diffPane.value) return diffPane.value.focusSearch();
  if (!locate && conflictPane.value) return conflictPane.value.focusSearch();
  if (!canLeaveTab()) return;
  if (activeCenterTab.value?.tabKind !== "log") state.activeCenterTabId = "log";
  currentLog.value?.focusSearch(locate);
}

function fileAction(action: "openDiff" | "combinedDiff" | "fileHistory" | "blame", event: KeyboardEvent) {
  if (!canLeaveTab()) return;
  const target = event.target as HTMLElement | null;
  if (target?.closest(".detail-pane, .commit-row")) return detailPane.value?.openSelection(action);
  const diff = activeDiffTab.value?.target;
  if (diff && !target?.closest(".changes-pane")) {
    if (action === "fileHistory") return openFileHistoryTab(diff.path);
    if (action === "blame") return openBlameTab(diff.path, diff.kind === "commitVsParent" ? diff.commitOid : null);
  }
  return changesPane.value?.openSelection(action);
}

function dismissCurrent() {
  if (narrowDrawer.value !== "none") {
    narrowDrawer.value = "none";
    return true;
  }
  if (!inOverview.value) {
    if (diffPane.value?.closeSearch()) return true;
    if ((!activeCenterTab.value || activeCenterTab.value.tabKind === "log") && currentLog.value?.dismissLocator()) return true;
  }
  const focused = document.activeElement;
  if (focused instanceof HTMLInputElement || focused instanceof HTMLTextAreaElement || focused instanceof HTMLSelectElement) {
    focused.blur();
    return true;
  }
  if (!inOverview.value && activeCenterTab.value) {
    closeCurrentTab();
    return true;
  }
  if (state.bannerError || state.bannerNotice) {
    state.bannerError = state.bannerNotice = null;
    return true;
  }
  if (state.consoleOpen) {
    state.consoleOpen = false;
    return true;
  }
  return false;
}

useShortcuts({
  openRepository: () => { if (canLeaveTab()) return openRepositoryDialog(); },
  initRepo: () => { if (canLeaveTab()) state.modal = { kind: "initRepo" }; },
  cloneRepo: () => { if (canLeaveTab()) state.modal = { kind: "cloneRepo" }; },
  settings: () => { state.modal = { kind: "settings" }; },
  shortcuts: () => { state.modal = { kind: "settings", settingsSection: "shortcuts" }; },
  toggleConsole: toggleConsoleStripe,
  repoPicker: () => { if (canLeaveTab()) toolbar.value?.openRepoPicker(); },
  toggleOverview: () => { if (canLeaveTab()) toggleOverviewStripe(); },
  refresh: async () => {
    if (inOverview.value) return overview.value?.batchLocalRefresh();
    const tab = activeCenterTab.value;
    await refreshActiveRepo();
    if (tab?.tabKind === "log" && tab === activeCenterTab.value) await reloadLogTab(tab);
  },
  fetch: () => inOverview.value ? overview.value?.reviewBatch("fetch") : toolbar.value?.fetchCurrent(),
  focusCommit: () => inOverview.value ? overview.value?.reviewBatch("commit") : showChanges("changes", true),
  pushPreview: () => inOverview.value ? overview.value?.reviewBatch("push") : openPushPreview(),
  branchPicker: () => inOverview.value ? overview.value?.reviewBatch("checkout") : toolbar.value?.openBranchPicker(),
  newBranch: () => { state.modal = { kind: "newBranch", branchStartPoint: null }; },
  updateFf: openUpdateFfPreview,
  worktrees: () => openWorktreesModal(),
  pullRequests: () => openGitHubPrModal(),
  applyPatch: () => { state.modal = { kind: "applyPatch" }; },
  focusCommitPanel: () => showChanges("changes"),
  toggleChanges: toggleCommitStripe,
  toggleDetail: toggleDetailStripe,
  showShelf: () => showChanges("shelf"),
  showStash: () => showChanges("stash"),
  focusLog: () => {
    if (!canLeaveTab()) return;
    focusLogStripe();
    void nextTick(() => mainLog.value?.focusRow());
  },
  newLogTab: () => { if (canLeaveTab()) return openAdditionalLogTab(); },
  prevTab: () => switchTab(-1),
  nextTab: () => switchTab(1),
  closeTab: closeCurrentTab,
  search: () => focusSearch(),
  goToRef: () => focusSearch(true),
  toggleBranches: () => {
    if (!canLeaveTab()) return;
    if (activeCenterTab.value?.tabKind !== "log") focusLogStripe();
    state.branchesSidebarOpen = !state.branchesSidebarOpen;
  },
  commitPreview: () => changesPane.value?.previewCommit(false),
  commitPushPreview: () => changesPane.value?.previewCommit(true),
  toggleAmend: () => { if (changesPane.value && state.status && !state.status.unborn) return toggleAmend(!state.amendMode); },
  commitHistory: () => changesPane.value?.openHistory(),
  stashSave: () => changesPane.value?.reviewChanges("stashSave"),
  shelve: () => changesPane.value?.reviewChanges("shelve"),
  revert: () => changesPane.value?.reviewChanges("confirmRevert"),
  stageFile: event => changesPane.value?.changeIndex(event, "stage"),
  unstageFile: event => changesPane.value?.changeIndex(event, "unstage"),
  openDiff: event => fileAction("openDiff", event),
  combinedDiff: event => fileAction("combinedDiff", event),
  fileHistory: event => fileAction("fileHistory", event),
  blame: event => fileAction("blame", event),
  blankDiff: () => { if (canLeaveTab()) openBlankDiffTab(); },
  prevDiffFile: () => stepDiffFile(-1),
  nextDiffFile: () => stepDiffFile(1),
  prevHunk: () => diffPane.value?.jumpHunk(-1),
  nextHunk: () => diffPane.value?.jumpHunk(1),
  prevMatch: () => diffPane.value?.jumpSearchMatch(-1),
  nextMatch: () => diffPane.value?.jumpSearchMatch(1),
  toggleDiffView: () => diffPane.value?.toggleView(),
}, dismissCurrent);
</script>

<template>
  <TooltipProvider :delay-duration="350" :skip-delay-duration="150" ignore-non-keyboard-focus>
    <div class="app-root" :class="{ 'frameless-edge': state.tauriAvailable }">
      <TopToolbar ref="toolbar" @search="focusSearch()" />

      <div v-if="state.bannerError" class="banner banner-error">
        <div class="banner-text">
          <Icons name="alert" :size="14" style="flex-shrink: 0" />
          <span class="banner-msg" :title="state.bannerError">{{ state.bannerError }}</span>
        </div>
        <div class="banner-actions">
          <button class="banner-link" type="button" @click="openBannerConsole">控制台</button>
          <UiTooltip text="关闭提示" side="bottom">
            <button class="icon-btn" aria-label="关闭提示" @click="state.bannerError = null">
              <Icons name="close" :size="13" />
            </button>
          </UiTooltip>
        </div>
      </div>
      <div v-else-if="state.bannerNotice" class="banner banner-notice">
        <div class="banner-text">
          <Icons name="check" :size="14" style="flex-shrink: 0" />
          <span class="banner-msg" :title="state.bannerNotice">{{ state.bannerNotice }}</span>
        </div>
        <div class="banner-actions">
          <button class="banner-link" type="button" @click="openBannerConsole">控制台</button>
          <UiTooltip text="关闭提示" side="bottom">
            <button class="icon-btn" aria-label="关闭提示" @click="state.bannerNotice = null">
              <Icons name="close" :size="13" />
            </button>
          </UiTooltip>
        </div>
      </div>

      <div class="workspace-shell">
        <!-- Left Tool Window Stripe -->
        <nav class="tool-stripe left" aria-label="左侧工具栏">
          <div class="stripe-group">
            <UiTooltip text="提交与变更面板" :shortcut="shortcutHint('toggleChanges')" side="right">
              <button
                class="stripe-btn"
                :class="{ active: state.repositories.length > 0 && state.viewMode === 'single' && (collapseLeft ? narrowDrawer === 'left' : state.leftPaneOpen) }"
                :disabled="!state.activeWorktreeId"
                aria-label="提交与变更"
                @click="toggleCommitStripe"
              >
                <Icons name="commit" :size="16" />
              </button>
            </UiTooltip>
            <UiTooltip text="Git 提交日志" :shortcut="shortcutHint('focusLog')" side="right">
              <button
                class="stripe-btn"
                :class="{
                  active: state.repositories.length > 0 && state.viewMode === 'single' && !state.leftPaneOpen && state.activeCenterTabId === 'log',
                  'subtle-active': state.repositories.length > 0 && state.viewMode === 'single' && state.leftPaneOpen && state.activeCenterTabId === 'log',
                }"
                :disabled="!state.activeWorktreeId"
                aria-label="Git 提交日志"
                @click="focusLogStripe"
              >
                <Icons name="branch" :size="16" />
              </button>
            </UiTooltip>
            <UiTooltip text="多仓库总览" :shortcut="shortcutHint('toggleOverview')" side="right">
              <button
                class="stripe-btn"
                :class="{ active: state.repositories.length > 0 && state.viewMode === 'overview' }"
                :disabled="state.repositories.length === 0"
                aria-label="多仓库总览"
                @click="toggleOverviewStripe"
              >
                <Icons name="repo" :size="16" />
              </button>
            </UiTooltip>
            <UiTooltip text="Worktree 与特殊仓库管理" :shortcut="shortcutHint(state.activeWorktreeId ? 'worktrees' : 'openRepository')" side="right">
              <button
                class="stripe-btn"
                aria-label="Worktree 与特殊仓库管理"
                @click="openMoreTools"
              >
                <Icons name="more-h" :size="16" />
              </button>
            </UiTooltip>
          </div>

          <div class="stripe-group stripe-bottom">
            <UiTooltip text="操作日志控制台" :shortcut="shortcutHint('toggleConsole')" side="right">
              <button
                class="stripe-btn"
                :class="{ active: state.consoleOpen }"
                aria-label="操作日志控制台"
                @click="toggleConsoleStripe"
              >
                <Icons name="console" :size="16" />
              </button>
            </UiTooltip>
            <UiTooltip text="设置" :shortcut="shortcutHint('settings')" side="right">
              <button
                class="stripe-btn"
                :class="{ active: state.modal.kind === 'settings' }"
                aria-label="设置"
                @click="state.modal = { kind: 'settings' }"
              >
                <Icons name="settings" :size="16" />
              </button>
            </UiTooltip>
          </div>
        </nav>

        <!-- Workspace Islands Area -->
        <div class="islands-stage">
          <EmptyWorkspace v-if="state.repositories.length === 0" />
          <MultiRepoOverview v-else-if="inOverview" ref="overview" />

          <main v-else ref="mainAreaRef" class="three-pane" :style="gridLayoutStyle">
            <ChangesPane ref="changesPane" v-if="showLeftColumn" class="island" style="grid-area: changes;" />
            <div
              v-if="showLeftColumn"
              class="splitter"
              style="grid-area: splitL;"
              @pointerdown="beginDrag('left', $event)"
              @dblclick="resetPane('left')"
            />

            <section class="center-pane island" style="grid-area: center;">
              <div class="center-tabs">
                <button
                  v-if="collapseLeft"
                  class="pill-tab"
                  :class="{ active: narrowDrawer === 'left' }"
                  @click="narrowDrawer = narrowDrawer === 'left' ? 'none' : 'left'"
                >
                  <Icons name="commit" :size="13" /><span>变更</span>
                </button>

                <button
                  class="pill-tab"
                  data-center-tab
                  :class="{ active: state.activeCenterTabId === 'log' }"
                  @click="state.activeCenterTabId = 'log'"
                >
                  <Icons name="branch" :size="13" class="tab-ico" />
                  <span>日志: {{ state.status?.branchHead ?? "HEAD" }}</span>
                </button>

                <div
                  v-for="tab in state.centerTabs"
                  :key="tab.id"
                  class="pill-tab"
                  data-center-tab
                  :class="{ active: state.activeCenterTabId === tab.id }"
                  @click="state.activeCenterTabId = tab.id"
                >
                  <Icons v-if="tab.tabKind === 'log'" name="branch" :size="13" class="tab-ico" />
                  <Icons v-else-if="tab.tabKind === 'conflict'" name="alert" :size="13" class="tab-ico conflict-ico" />
                  <Icons v-else-if="tab.tabKind === 'history' || tab.tabKind === 'blockHistory'" name="history" :size="13" class="tab-ico" />
                  <Icons v-else-if="tab.tabKind === 'combinedDiff'" name="side-by-side" :size="13" class="tab-ico" />
                  <Icons v-else-if="tab.tabKind === 'tree'" name="folder" :size="13" class="tab-ico" />
                  <Icons v-else-if="tab.tabKind === 'blankDiff'" name="diff" :size="13" class="tab-ico" />
                  <FileIcon v-else :path="tab.tabKind === 'diff' ? tab.target.path : tab.path" :size="13" />
                  <span class="tab-title">{{ tab.title }}</span>
                  <UiTooltip text="关闭标签" :shortcut="state.activeCenterTabId === tab.id ? shortcutHint('closeTab') : undefined" side="bottom">
                    <button class="tab-close" aria-label="关闭标签" @click.stop="closeDiffTab(tab.id)">
                      <Icons name="close" :size="11" />
                    </button>
                  </UiTooltip>
                </div>

                <UiTooltip text="新建独立日志标签" :shortcut="shortcutHint('newLogTab')" side="bottom">
                  <button class="icon-btn tab-add-btn" aria-label="新建日志标签" @click="openAdditionalLogTab()">
                    <Icons name="add" :size="14" />
                  </button>
                </UiTooltip>

                <div class="tab-bar-right">
                  <UiTooltip :text="isBottomLayout ? '将提交详情切换到右侧' : '将提交详情切换到底部'" side="bottom">
                    <button
                      class="icon-btn"
                      :aria-label="isBottomLayout ? '将提交详情切换到右侧' : '将提交详情切换到底部'"
                      @click="toggleDetailLayout"
                    >
                      <Icons :name="isBottomLayout ? 'panel-right' : 'panel-bottom'" :size="14" />
                    </button>
                  </UiTooltip>
                  <button
                    v-if="collapseRight"
                    class="pill-tab"
                    :class="{ active: narrowDrawer === 'right' }"
                    @click="narrowDrawer = narrowDrawer === 'right' ? 'none' : 'right'"
                  >
                    <span>详情</span>
                  </button>
                </div>
              </div>

              <div class="center-content">
                <CommitGraphPane ref="mainLog" v-show="state.activeCenterTabId === 'log'" />
                <CommitGraphPane ref="extraLog" v-if="activeCenterTab?.tabKind === 'log'" :key="activeCenterTab.id" :log-tab="activeCenterTab" />
                <DiffTabPane ref="diffPane" v-else-if="activeCenterTab?.tabKind === 'diff'" :key="activeCenterTab.id" :tab="activeCenterTab" />
                <ConflictEditorPane ref="conflictPane" v-else-if="activeCenterTab?.tabKind === 'conflict'" :key="activeCenterTab.id" :tab="activeCenterTab" />
                <CommitHistoryTabPane v-else-if="activeCenterTab?.tabKind === 'history' || activeCenterTab?.tabKind === 'blockHistory'" :key="activeCenterTab.id" :tab="activeCenterTab" />
                <BlameTabPane v-else-if="activeCenterTab?.tabKind === 'blame'" :key="activeCenterTab.id" :tab="activeCenterTab" />
                <CombinedDiffTabPane v-else-if="activeCenterTab?.tabKind === 'combinedDiff'" :key="activeCenterTab.id" :tab="activeCenterTab" />
                <BrowseRevTabPane v-else-if="activeCenterTab?.tabKind === 'tree'" :key="activeCenterTab.id" :tab="activeCenterTab" />
                <BlankDiffTabPane ref="blankDiffPane" v-else-if="activeCenterTab?.tabKind === 'blankDiff'" :key="activeCenterTab.id" :tab="activeCenterTab" />
              </div>
            </section>

            <div
              v-if="showRightColumn && !isBottomLayout"
              class="splitter"
              style="grid-area: splitR;"
              @pointerdown="beginDrag('right', $event)"
              @dblclick="resetPane('right')"
            />
            <div
              v-if="showRightColumn && isBottomLayout"
              class="splitter-h"
              style="grid-area: splitB;"
              @pointerdown="beginDrag('bottom', $event)"
              @dblclick="resetPane('bottom')"
            />
            <CommitDetailPane ref="detailPane" v-if="showRightColumn" class="island" style="grid-area: detail;" />

            <div v-if="(collapseLeft && narrowDrawer === 'left') || (collapseRight && narrowDrawer === 'right')" class="drawer-backdrop" @click.self="narrowDrawer = 'none'">
              <div class="pane-drawer island" :class="narrowDrawer === 'left' ? 'drawer-left' : 'drawer-right'">
                <ChangesPane ref="changesPane" v-if="narrowDrawer === 'left'" />
                <CommitDetailPane ref="detailPane" v-else />
              </div>
            </div>
          </main>

          <ConsoleDrawer v-if="state.consoleOpen" class="island console-island" />
        </div>

        <!-- Right Tool Window Stripe -->
        <nav class="tool-stripe right" aria-label="右侧工具栏">
          <div class="stripe-group">
            <UiTooltip text="提交详情面板" :shortcut="shortcutHint('toggleDetail')" side="left">
              <button
                class="stripe-btn"
                :class="{ 'subtle-active': state.repositories.length > 0 && state.viewMode === 'single' && (collapseRight ? narrowDrawer === 'right' : state.rightPaneOpen) }"
                :disabled="!state.activeWorktreeId"
                aria-label="提交详情面板"
                @click="toggleDetailStripe"
              >
                <Icons name="panel-right" :size="16" />
              </button>
            </UiTooltip>
            <UiTooltip text="通知与操作日志" :shortcut="shortcutHint('toggleConsole')" side="left">
              <button
                class="stripe-btn has-badge-wrap"
                :class="{ active: state.consoleOpen }"
                aria-label="通知与操作日志"
                @click="toggleConsoleStripe"
              >
                <Icons name="notifications" :size="16" />
                <span v-if="state.bannerError || state.bannerNotice" class="notif-dot" :class="{ err: Boolean(state.bannerError) }" />
              </button>
            </UiTooltip>
          </div>
        </nav>
      </div>

      <StatusBar />
      <OperationPreviewModal v-if="showOperationModal" />
      <InteractiveRebaseModal v-if="state.modal.kind === 'interactiveRebase'" />
      <WorktreesModal v-if="state.modal.kind === 'worktrees'" />
      <SettingsModal v-if="state.modal.kind === 'settings'" />
      <GitHubPrModal v-if="state.modal.kind === 'githubPr'" />
      <FeedbackModal v-if="state.modal.kind === 'feedback'" />
      <GitAuthModal />
      <VaultUnlockModal />
      <ToastHost />
    </div>
  </TooltipProvider>
</template>

<style scoped>
.app-root {
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  overflow: hidden;
  background: var(--bg-window);
}

.app-root.frameless-edge {
  box-shadow: inset 0 0 0 1px var(--border-island);
}

.banner {
  margin: 0 38px 6px;
  padding: 6px 10px 6px 12px;
  border-radius: 8px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 12.5px;
  flex-shrink: 0;
}

.banner-text {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  flex: 1;
}

.banner-msg {
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  word-break: break-word;
  line-height: 1.4;
}

.banner-actions {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.banner-link {
  border: none;
  background: transparent;
  color: inherit;
  opacity: 0.8;
  font-size: 11.5px;
  padding: 2px 6px;
  border-radius: 4px;
  cursor: pointer;
  text-decoration: underline;
  white-space: nowrap;
}

.banner-link:hover {
  opacity: 1;
  background: var(--bg-hover);
}

.banner-error {
  background: var(--status-danger-bg);
  color: var(--status-danger);
  border: 1px solid var(--status-danger);
}

.banner-notice {
  background: var(--bg-selected-muted);
  color: var(--text-strong);
  border: 1px solid var(--tab-active-border);
}

.workspace-shell {
  flex: 1;
  min-height: 0;
  display: flex;
  align-items: stretch;
  overflow: hidden;
}

.tool-stripe {
  width: 38px;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: space-between;
  padding: 4px 0 6px;
  background: var(--bg-window);
}

.stripe-group {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
}

.stripe-btn {
  position: relative;
  width: 30px;
  height: 30px;
  border: none;
  border-radius: 7px;
  background: transparent;
  color: var(--icon-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: background-color 0.12s ease, color 0.12s ease;
}

.stripe-btn:hover:not(:disabled) {
  background: var(--bg-hover);
  color: var(--text-strong);
}

.stripe-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.stripe-btn.active {
  background: var(--accent);
  color: #ffffff;
}

.stripe-btn.active:hover:not(:disabled) {
  background: var(--accent-hover);
  color: #ffffff;
}

.stripe-btn.subtle-active {
  background: var(--bg-hover-strong);
  color: var(--text-strong);
}

.notif-dot {
  position: absolute;
  top: 5px;
  right: 5px;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--accent-text);
}

.notif-dot.err {
  background: var(--status-danger);
}

.islands-stage {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.three-pane {
  flex: 1;
  display: grid;
  min-height: 0;
  overflow: hidden;
  position: relative;
}

.splitter,
.splitter-h {
  background: transparent;
  position: relative;
}

.splitter { cursor: col-resize; }
.splitter-h { cursor: row-resize; }

.splitter::after,
.splitter-h::after {
  content: "";
  position: absolute;
  border-radius: 999px;
  background: var(--accent);
  opacity: 0;
  transition: opacity 0.15s ease;
}

.splitter::after {
  top: 12px;
  bottom: 12px;
  left: 2px;
  width: 2px;
}

.splitter-h::after {
  left: 12px;
  right: 12px;
  top: 2px;
  height: 2px;
}

.splitter:hover::after,
.splitter-h:hover::after {
  opacity: 0.85;
}

.center-pane {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}

.center-tabs {
  height: 38px;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 0 8px;
  background: var(--bg-island);
  border-bottom: 1px solid var(--border-subtle);
  overflow-x: auto;
  flex-shrink: 0;
}

.center-tabs::-webkit-scrollbar {
  height: 0;
}

.pill-tab {
  height: 26px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 0 9px;
  border-radius: 7px;
  border: 1px solid transparent;
  background: transparent;
  color: var(--text-muted);
  font-size: 12.5px;
  font-weight: 500;
  cursor: pointer;
  white-space: nowrap;
  flex-shrink: 0;
  transition: background-color 0.12s ease, color 0.12s ease, border-color 0.12s ease;
}

.pill-tab:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}

.pill-tab.active {
  background: var(--tab-active-bg);
  border-color: var(--tab-active-border);
  color: var(--text-strong);
}

.tab-ico {
  color: var(--icon-muted);
  flex-shrink: 0;
}

.pill-tab.active .tab-ico {
  color: var(--tab-active-icon);
}

.tab-ico.conflict-ico {
  color: var(--status-conflict);
}

.tab-title {
  max-width: 170px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tab-close {
  width: 16px;
  height: 16px;
  padding: 0;
  border: none;
  border-radius: 4px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  opacity: 0.6;
}

.pill-tab:hover .tab-close,
.pill-tab.active .tab-close {
  opacity: 1;
}

.tab-close:hover {
  background: var(--bg-hover-strong);
  color: var(--text-strong);
}

.tab-add-btn {
  width: 24px;
  height: 24px;
  color: var(--icon-muted);
}

.tab-bar-right {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 4px;
  padding-left: 6px;
}

.center-content {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.console-island {
  margin-top: 6px;
}

.drawer-backdrop {
  position: absolute;
  inset: 0;
  background: rgba(0, 0, 0, 0.44);
  z-index: 30;
  display: flex;
  padding: 6px;
}

.pane-drawer {
  width: min(360px, 86vw);
  height: 100%;
  box-shadow: var(--shadow-modal);
  display: flex;
  flex-direction: column;
}

.drawer-right {
  margin-left: auto;
}
</style>
