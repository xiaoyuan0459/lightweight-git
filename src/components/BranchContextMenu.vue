<script setup lang="ts">
import { computed, nextTick, onUnmounted, ref, watch } from "vue";
import { api } from "../api/tauri";
import type { BranchInfo, GitOpResult, TagInfo } from "../api/types";
import {
  clampMenuPos,
  compareSelectedCommits,
  handleGitOpResult,
  openBrowseTreeTab,
  openPushPreview,
  persistDraftNow,
  refreshActiveRepo,
  reloadLog,
  setError,
  state,
} from "../stores/appStore";
import { markOverlayDismissed } from "../utils/overlayGuard";

export type BranchContextTarget =
  | { kind: "branch"; branch: BranchInfo }
  | { kind: "tag"; tag: TagInfo };

const props = defineProps<{
  open: boolean;
  x: number;
  y: number;
  target: BranchContextTarget | null;
}>();

const emit = defineEmits<{
  close: [];
  afterAction: [];
}>();

const menuRef = ref<HTMLDivElement | null>(null);
const pos = ref({ x: 8, y: 8 });

const targetLabel = computed(() => {
  if (!props.target) return "";
  return props.target.kind === "branch" ? props.target.branch.name : props.target.tag.name;
});

function closeMenu(dismissedByEsc = false) {
  if (dismissedByEsc) markOverlayDismissed();
  emit("close");
}

function finishAction() {
  emit("close");
  emit("afterAction");
}

async function runWorktreeOp(fn: (wtId: string) => Promise<void>) {
  const wtId = state.activeWorktreeId;
  finishAction();
  if (!wtId) return;
  try {
    await fn(wtId);
  } catch (err) {
    setError(err);
  }
}

function runRefGitOp(fn: (wtId: string) => Promise<GitOpResult>) {
  void runWorktreeOp(async (wtId) => {
    await handleGitOpResult(await fn(wtId));
  });
}

function mergeBranchIntoCurrent(branchName: string) {
  runRefGitOp((wt) => api.mergeRef(wt, branchName));
}

function rebaseCurrentOntoBranch(branchName: string) {
  runRefGitOp((wt) => api.rebaseOnto(wt, branchName));
}

function openModal(modal: typeof state.modal) {
  finishAction();
  state.modal = modal;
}

async function compareWithCurrent(refName: string) {
  finishAction();
  state.viewMode = "single";
  state.activeCenterTabId = "log";
  await compareSelectedCommits("HEAD", refName);
}

async function filterLogByRef(refName: string) {
  finishAction();
  state.viewMode = "single";
  state.activeCenterTabId = "log";
  state.logFilter = { ...state.logFilter, branch: refName };
  state.logScrollTop = 0;
  await reloadLog();
}

async function browseRefTree(refName: string) {
  finishAction();
  state.viewMode = "single";
  await openBrowseTreeTab(refName, refName);
}

async function copyRefName(refName: string, isTag: boolean) {
  finishAction();
  try {
    await navigator.clipboard.writeText(refName);
    state.bannerNotice = isTag ? `已复制标签名 ${refName}` : `已复制分支名 ${refName}`;
  } catch {
    state.bannerNotice = isTag ? `已复制标签名 ${refName}` : `已复制分支名 ${refName}`;
  }
}

function pushCurrentBranch() {
  finishAction();
  void openPushPreview();
}

function pushTagToRemote(tagName: string) {
  void runWorktreeOp(async (wtId) => {
    const remotes = await api.listRemotes(wtId);
    const remote = remotes.find((r) => r.name === "origin")?.name ?? remotes[0]?.name ?? "origin";
    const summary = await api.pushTag(wtId, remote, tagName);
    state.bannerNotice = summary || `已推送标签 ${tagName} 到 ${remote}`;
  });
}

function deleteLocalTag(tagName: string) {
  void runWorktreeOp(async (wtId) => {
    await api.deleteTag(wtId, tagName);
    await refreshActiveRepo();
    state.bannerNotice = `已删除本地标签 ${tagName}`;
  });
}

function checkoutLocalBranch(branchName: string) {
  void runWorktreeOp(async (wtId) => {
    await persistDraftNow();
    await api.checkoutBranch(wtId, branchName);
    await refreshActiveRepo();
  });
}

function menuItems(): HTMLButtonElement[] {
  return Array.from(menuRef.value?.querySelectorAll<HTMLButtonElement>(".ui-menu-item:not(:disabled)") ?? []);
}

function onDocPointerDown(event: PointerEvent) {
  const el = event.target as Node | null;
  if (menuRef.value && el && menuRef.value.contains(el)) return;
  closeMenu();
}

function onDocKeyDown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    closeMenu(true);
    return;
  }
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
  const items = menuItems();
  if (items.length === 0) return;
  event.preventDefault();
  event.stopPropagation();
  const idx = items.indexOf(document.activeElement as HTMLButtonElement);
  const delta = event.key === "ArrowDown" ? 1 : -1;
  const next = idx === -1 ? (delta > 0 ? 0 : items.length - 1) : (idx + delta + items.length) % items.length;
  items[next]?.focus();
}

function onWindowDismiss() {
  closeMenu();
}

let listening = false;
function attachListeners() {
  if (listening || typeof document === "undefined") return;
  listening = true;
  document.addEventListener("pointerdown", onDocPointerDown, true);
  document.addEventListener("keydown", onDocKeyDown, true);
  window.addEventListener("resize", onWindowDismiss);
  window.addEventListener("blur", onWindowDismiss);
}

function detachListeners() {
  if (!listening || typeof document === "undefined") return;
  listening = false;
  document.removeEventListener("pointerdown", onDocPointerDown, true);
  document.removeEventListener("keydown", onDocKeyDown, true);
  window.removeEventListener("resize", onWindowDismiss);
  window.removeEventListener("blur", onWindowDismiss);
}

function updateClampedPosition() {
  pos.value = clampMenuPos(props.x, props.y, 240, 360);
  void nextTick(() => {
    const el = menuRef.value;
    if (!el || typeof window === "undefined") return;
    const rect = el.getBoundingClientRect();
    const maxX = Math.max(8, window.innerWidth - rect.width - 8);
    const maxY = Math.max(8, window.innerHeight - rect.height - 8);
    pos.value = {
      x: Math.max(8, Math.min(props.x, maxX)),
      y: Math.max(8, Math.min(props.y, maxY)),
    };
  });
}

watch(
  () => [props.open, props.x, props.y, props.target] as const,
  ([isOpen]) => {
    if (isOpen && props.target) {
      updateClampedPosition();
      attachListeners();
    } else {
      detachListeners();
    }
  },
  { immediate: true },
);

onUnmounted(() => {
  detachListeners();
});
</script>

<template>
  <Teleport to="body">
    <div
      v-if="open && target"
      ref="menuRef"
      class="ui-menu branch-ctx-menu"
      data-branch-ctx-menu="true"
      role="menu"
      tabindex="-1"
      :style="{ left: `${pos.x}px`, top: `${pos.y}px` }"
      @contextmenu.prevent
    >
      <div class="ui-menu-label mono branch-ctx-title" :title="targetLabel">{{ targetLabel }}</div>

      <template v-if="target.kind === 'branch' && !target.branch.isRemote">
        <button
          v-if="!target.branch.isCurrent"
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="checkoutLocalBranch(target.branch.name)"
        >
          <span>检出分支 (Checkout)</span>
        </button>
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="openModal({ kind: 'newBranch', branchStartPoint: target.branch.name })"
        >
          <span>从此分支新建分支…</span>
        </button>
        <div class="ui-menu-sep" />
        <template v-if="!target.branch.isCurrent">
          <button
            type="button"
            class="ui-menu-item"
            role="menuitem"
            @click="mergeBranchIntoCurrent(target.branch.name)"
          >
            <span>合并到当前分支</span>
          </button>
          <button
            type="button"
            class="ui-menu-item"
            role="menuitem"
            @click="rebaseCurrentOntoBranch(target.branch.name)"
          >
            <span>将当前分支变基到此分支</span>
          </button>
          <button
            type="button"
            class="ui-menu-item"
            role="menuitem"
            @click="compareWithCurrent(target.branch.name)"
          >
            <span>与当前分支比较</span>
          </button>
        </template>
        <button
          v-else
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="pushCurrentBranch"
        >
          <span>推送当前分支…</span>
        </button>
        <div class="ui-menu-sep" />
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="filterLogByRef(target.branch.name)"
        >
          <span>在日志中筛选此分支</span>
        </button>
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="browseRefTree(target.branch.name)"
        >
          <span>浏览此分支文件树</span>
        </button>
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="copyRefName(target.branch.name, false)"
        >
          <span>复制分支名</span>
        </button>
        <div class="ui-menu-sep" />
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="openModal({ kind: 'renameBranch', targetBranchName: target.branch.name })"
        >
          <span>重命名分支…</span>
        </button>
        <button
          v-if="!target.branch.isCurrent"
          type="button"
          class="ui-menu-item danger"
          role="menuitem"
          @click="openModal({ kind: 'deleteBranch', targetBranchName: target.branch.name })"
        >
          <span>删除本地分支…</span>
        </button>
      </template>

      <template v-else-if="target.kind === 'branch' && target.branch.isRemote">
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="openModal({ kind: 'checkoutRemote', targetBranchName: target.branch.name })"
        >
          <span>检出为本地分支…</span>
        </button>
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="openModal({ kind: 'newBranch', branchStartPoint: target.branch.name })"
        >
          <span>从此远端分支新建分支…</span>
        </button>
        <div class="ui-menu-sep" />
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="mergeBranchIntoCurrent(target.branch.name)"
        >
          <span>合并到当前分支</span>
        </button>
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="rebaseCurrentOntoBranch(target.branch.name)"
        >
          <span>将当前分支变基到此远端分支</span>
        </button>
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="compareWithCurrent(target.branch.name)"
        >
          <span>与当前分支比较</span>
        </button>
        <div class="ui-menu-sep" />
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="filterLogByRef(target.branch.name)"
        >
          <span>在日志中筛选此分支</span>
        </button>
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="browseRefTree(target.branch.name)"
        >
          <span>浏览此分支文件树</span>
        </button>
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="copyRefName(target.branch.name, false)"
        >
          <span>复制分支名</span>
        </button>
      </template>

      <template v-else-if="target.kind === 'tag'">
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="openModal({ kind: 'newBranch', branchStartPoint: target.tag.name })"
        >
          <span>从此标签新建分支…</span>
        </button>
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="compareWithCurrent(target.tag.name)"
        >
          <span>与当前分支比较</span>
        </button>
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="filterLogByRef(target.tag.name)"
        >
          <span>在日志中筛选此标签</span>
        </button>
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="browseRefTree(target.tag.name)"
        >
          <span>浏览此标签文件树</span>
        </button>
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="copyRefName(target.tag.name, true)"
        >
          <span>复制标签名</span>
        </button>
        <div class="ui-menu-sep" />
        <button
          type="button"
          class="ui-menu-item"
          role="menuitem"
          @click="pushTagToRemote(target.tag.name)"
        >
          <span>推送标签到远端</span>
        </button>
        <button
          type="button"
          class="ui-menu-item danger"
          role="menuitem"
          @click="deleteLocalTag(target.tag.name)"
        >
          <span>删除本地标签</span>
        </button>
      </template>
    </div>
  </Teleport>
</template>

<style scoped>
.branch-ctx-menu {
  position: fixed;
  z-index: 110;
  min-width: 214px;
  max-width: 280px;
}

.branch-ctx-title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
