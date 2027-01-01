<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { DropdownMenuItem, DropdownMenuSeparator } from "reka-ui";
import { api } from "../api/tauri";
import type { BranchInfo, GitOpResult } from "../api/types";
import {
  activeRepoItem, applyTheme, compareSelectedCommits, copyPatchToClipboard, focusRepository,
  handleGitOpResult, openBlankDiffTab, openGitHubPrModal, openPushPreview, openRemoteReviewInBrowser,
  openRepositoryDialog, openUpdateFfPreview, openWorktreesModal, persistDraftNow, refreshActiveRepo, setError, state, t,
} from "../stores/appStore";
import { isMac, shortcutHint } from "../composables/useShortcuts";
import { isPlainKey } from "../utils/shortcutKeys";
import BranchContextMenu, { type BranchContextTarget } from "./BranchContextMenu.vue";
import Icons from "./Icons.vue";
import UiDropdown from "./ui/UiDropdown.vue";
import UiPopover from "./ui/UiPopover.vue";
import UiTooltip from "./ui/UiTooltip.vue";

const emit = defineEmits<{ search: [] }>();
const mainMenuOpen = ref(false);
const repoMenuOpen = ref(false);
const branchMenuOpen = ref(false);
const branchCtx = ref<{ open: boolean; x: number; y: number; target: BranchContextTarget | null }>({
  open: false,
  x: 0,
  y: 0,
  target: null,
});

function openBranchCtx(event: MouseEvent, target: BranchContextTarget) {
  branchCtx.value = { open: true, x: event.clientX, y: event.clientY, target };
}

watch(branchMenuOpen, (open) => {
  if (!open) branchCtx.value.open = false;
});
const repoSearchInputRef = ref<HTMLInputElement | null>(null);
const branchSearchInputRef = ref<HTMLInputElement | null>(null);
const repoFilter = ref("");
const branchFilter = ref("");
const groupBranchesByPath = ref(true);
const isMaximized = ref(false);

const showWinControls = computed(() => !isMac && state.tauriAvailable);

const AVATAR_PALETTE = [
  ["#e08855", "#cf6352"],
  ["#c7952c", "#b87419"],
  ["#8ea352", "#6c9248"],
  ["#3b92b8", "#4d78d8"],
  ["#6183ec", "#7565d6"],
  ["#a871d1", "#8c57bf"],
  ["#389e8c", "#2d8391"],
];

function repoAvatarStyle(name: string) {
  let hash = 0;
  for (let i = 0; i < name.length; i += 1) hash = (hash * 31 + name.charCodeAt(i)) >>> 0;
  const [c1, c2] = AVATAR_PALETTE[hash % AVATAR_PALETTE.length];
  return { background: `linear-gradient(135deg, ${c1}, ${c2})` };
}

function repoInitial(name: string): string {
  const ch = name.trim().charAt(0).toUpperCase();
  return ch || "R";
}

const closeMenus = () => {
  mainMenuOpen.value = false;
  repoMenuOpen.value = false;
  branchMenuOpen.value = false;
  branchCtx.value.open = false;
};

function focusRepoSearch(event: Event) {
  event.preventDefault();
  void nextTick(() => repoSearchInputRef.value?.focus());
}

function focusBranchSearch(event: Event) {
  event.preventDefault();
  void nextTick(() => branchSearchInputRef.value?.focus());
}

function navigatePicker(event: KeyboardEvent) {
  if (!isPlainKey(event) || !["ArrowUp", "ArrowDown"].includes(event.key)) return;
  const target = event.target as HTMLElement;
  const items = target.closest(".ui-popover")?.querySelectorAll<HTMLElement>(".popover-search-input, .popover-row > button.popover-item");
  if (!items?.length) return;
  const index = Array.from(items).indexOf(target);
  if (index < 0) return;
  event.preventDefault();
  items[(index + (event.key === "ArrowUp" ? -1 : 1) + items.length) % items.length].focus();
}

let unlistenResize: (() => void) | null = null;
onMounted(() => {
  if (state.tauriAvailable) {
    void import("@tauri-apps/api/window")
      .then(async ({ getCurrentWindow }) => {
        const win = getCurrentWindow();
        isMaximized.value = await win.isMaximized();
        unlistenResize = await win.onResized(async () => {
          isMaximized.value = await win.isMaximized();
        });
      })
      .catch(() => { /* outside Tauri runtime */ });
  }
});
onUnmounted(() => {
  unlistenResize?.();
});

async function minimizeWindow() {
  if (!state.tauriAvailable) return;
  try { const { getCurrentWindow } = await import("@tauri-apps/api/window"); await getCurrentWindow().minimize(); } catch { /* noop */ }
}

async function toggleMaximizeWindow() {
  if (!state.tauriAvailable) return;
  try {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    const win = getCurrentWindow();
    await win.toggleMaximize();
    isMaximized.value = await win.isMaximized();
  } catch { /* noop */ }
}

async function closeWindow() {
  if (!state.tauriAvailable) return;
  try { const { getCurrentWindow } = await import("@tauri-apps/api/window"); await getCurrentWindow().close(); } catch { /* noop */ }
}

const currentRepoName = computed(() =>
  state.viewMode === "overview" ? "全部仓库" : (activeRepoItem.value?.record.displayName ?? "选择仓库"),
);
const currentBranchName = computed(() => {
  if (!state.status) return "未打开";
  return state.status.detached ? `HEAD (${state.status.branchOid?.slice(0, 7) ?? ""})` : state.status.branchHead;
});

const filteredRepos = computed(() => {
  const q = repoFilter.value.trim().toLowerCase();
  return q ? state.repositories.filter((r) => r.record.displayName.toLowerCase().includes(q) || r.record.path.toLowerCase().includes(q)) : state.repositories;
});
const favoriteRepos = computed(() => filteredRepos.value.filter((r) => r.record.isFavorite));
const recentRepos = computed(() => filteredRepos.value.filter((r) => !r.record.isFavorite));

function groupBranches(remote: boolean) {
  const q = branchFilter.value.trim().toLowerCase();
  const list = state.branches.filter((b) => b.isRemote === remote && (!q || b.name.toLowerCase().includes(q)));
  if (!groupBranchesByPath.value) return [{ prefix: "", items: list }];
  const map = new Map<string, BranchInfo[]>();
  for (const b of list) {
    const slash = b.name.indexOf("/");
    const prefix = slash > 0 ? b.name.slice(0, slash) : "";
    const arr = map.get(prefix);
    if (arr) arr.push(b); else map.set(prefix, [b]);
  }
  return Array.from(map.entries()).sort(([a], [b]) => a.localeCompare(b)).map(([prefix, items]) => ({ prefix, items }));
}

const groupedLocalBranches = computed(() => groupBranches(false));
const groupedRemoteBranches = computed(() => groupBranches(true));
const filteredTags = computed(() => {
  const q = branchFilter.value.trim().toLowerCase();
  return q ? state.tags.filter((t) => t.name.toLowerCase().includes(q)) : state.tags;
});

async function runAction(fn: () => Promise<void>) {
  closeMenus();
  try { await fn(); } catch (err) { setError(err); }
}

async function removeRepo(worktreeId: string) {
  await runAction(async () => {
    await api.removeRepository(worktreeId);
    state.repositories = await api.listRepositories();
    if (state.activeWorktreeId === worktreeId) {
      if (state.repositories.length > 0) await focusRepository(state.repositories[0].record.worktreeId);
      else state.activeWorktreeId = null;
    }
  });
}

const runRefGitOp = (fn: (wtId: string) => Promise<GitOpResult>) => {
  const wtId = state.activeWorktreeId;
  if (wtId) void runAction(async () => handleGitOpResult(await fn(wtId)));
};

async function copyCurrentBranchName() {
  if (!state.status) return;
  await navigator.clipboard.writeText(state.status.branchHead);
  state.bannerNotice = `已复制分支名 ${state.status.branchHead}`;
  closeMenus();
}

async function toggleTheme() {
  state.settings.theme = state.settings.theme === "dark" ? "light" : "dark";
  applyTheme(state.settings.theme);
  if (state.tauriAvailable) await api.updateSettings(state.settings);
}

async function fetchCurrent() {
  const wt = state.activeWorktreeId;
  if (!wt) return;
  await runAction(async () => {
    const result = await api.fetchSingleRepo(wt);
    if (wt !== state.activeWorktreeId) return;
    state.bannerNotice = result.summary;
    await refreshActiveRepo();
  });
}

defineExpose({
  fetchCurrent,
  openRepoPicker: () => { repoMenuOpen.value = true; },
  openBranchPicker: () => { branchMenuOpen.value = true; },
});

const doPushTag = (name: string) => state.activeWorktreeId && runAction(async () => {
  const remote = (await api.listRemotes(state.activeWorktreeId!))[0]?.name ?? "origin";
  await api.pushTag(state.activeWorktreeId!, remote, name);
  state.bannerNotice = `已推送标签 ${name} 到 ${remote}`;
});
const doDeleteTag = (name: string) => state.activeWorktreeId && runAction(async () => {
  await api.deleteTag(state.activeWorktreeId!, name);
  await refreshActiveRepo();
  state.bannerNotice = `已删除本地标签 ${name}`;
});
</script>

<template>
  <header class="toolbar" :class="{ mac: isMac }">
    <div class="toolbar-left">
      <UiTooltip text="Lightweight Git · 切换工作区总览" :shortcut="shortcutHint('toggleOverview')" side="bottom">
        <button class="brand-btn" aria-label="Lightweight Git" @click="state.repositories.length > 0 && (state.viewMode = state.viewMode === 'overview' && state.activeWorktreeId ? 'single' : 'overview')">
          <Icons name="brand" :size="20" />
        </button>
      </UiTooltip>

      <UiDropdown v-model:open="mainMenuOpen" align="start" :width="310" tooltip="主菜单" tooltip-side="bottom">
        <template #trigger>
          <button class="icon-btn" :class="{ active: mainMenuOpen }" aria-label="主菜单">
            <Icons name="menu" :size="16" />
          </button>
        </template>
        <DropdownMenuItem class="ui-menu-item" @select="openRepositoryDialog()"><span>打开仓库…</span><span class="ui-menu-shortcut">{{ shortcutHint('openRepository') }}</span></DropdownMenuItem>
        <DropdownMenuItem class="ui-menu-item" @select="state.modal = { kind: 'initRepo' }"><span>初始化新仓库…</span><span class="ui-menu-shortcut">{{ shortcutHint('initRepo') }}</span></DropdownMenuItem>
        <DropdownMenuItem class="ui-menu-item" @select="state.modal = { kind: 'cloneRepo' }"><span>克隆远程仓库…</span><span class="ui-menu-shortcut">{{ shortcutHint('cloneRepo') }}</span></DropdownMenuItem>
        <DropdownMenuSeparator class="ui-menu-sep" />
        <DropdownMenuItem class="ui-menu-item" @select="openBlankDiffTab()"><span>空白 / 剪贴板文本对比</span><span class="ui-menu-shortcut">{{ shortcutHint('blankDiff') }}</span></DropdownMenuItem>
        <template v-if="state.activeWorktreeId">
          <DropdownMenuItem class="ui-menu-item" @select="copyPatchToClipboard([])"><span>复制工作区补丁到剪贴板</span></DropdownMenuItem>
          <DropdownMenuItem class="ui-menu-item" @select="state.modal = { kind: 'applyPatch' }"><span>应用补丁到工作区…</span><span class="ui-menu-shortcut">{{ shortcutHint('applyPatch') }}</span></DropdownMenuItem>
          <DropdownMenuItem class="ui-menu-item" @select="openGitHubPrModal('list')"><span>{{ t("pr.menuItem") }}</span><span class="ui-menu-shortcut">{{ shortcutHint('pullRequests') }}</span></DropdownMenuItem>
          <DropdownMenuItem class="ui-menu-item" @select="openRemoteReviewInBrowser()"><span>在浏览器中打开 PR / MR 对比页</span></DropdownMenuItem>
          <DropdownMenuSeparator class="ui-menu-sep" />
          <DropdownMenuItem class="ui-menu-item" @select="runAction(async () => { state.modal = { kind: 'remotes', remoteList: await api.listRemotes(state.activeWorktreeId!) }; })"><span>配置远程仓库…</span></DropdownMenuItem>
          <DropdownMenuItem class="ui-menu-item" @select="openWorktreesModal('worktrees')"><span>Worktree 与特殊仓库管理…</span><span class="ui-menu-shortcut">{{ shortcutHint('worktrees') }}</span></DropdownMenuItem>
        </template>
        <DropdownMenuSeparator class="ui-menu-sep" />
        <DropdownMenuItem class="ui-menu-item" @select="state.modal = { kind: 'feedback' }"><span>{{ t("feedback.title") }}…</span></DropdownMenuItem>
        <DropdownMenuItem class="ui-menu-item" @select="state.modal = { kind: 'settings', settingsSection: 'shortcuts' }"><span>{{ t("settings.section.shortcuts") }}…</span><span class="ui-menu-shortcut">{{ shortcutHint('shortcuts') }}</span></DropdownMenuItem>
        <DropdownMenuItem class="ui-menu-item" @select="state.modal = { kind: 'settings' }"><span>设置…</span><span class="ui-menu-shortcut">{{ shortcutHint('settings') }}</span></DropdownMenuItem>
      </UiDropdown>

      <!-- Repository Picker -->
      <UiPopover v-model:open="repoMenuOpen" align="start" :width="344" tooltip="切换仓库" :tooltip-shortcut="shortcutHint('repoPicker')" tooltip-side="bottom" @open-auto-focus="focusRepoSearch">
        <template #trigger>
          <button class="picker-pill" :class="{ open: repoMenuOpen }" aria-label="切换仓库">
            <span class="repo-avatar" :style="repoAvatarStyle(currentRepoName)">{{ repoInitial(currentRepoName) }}</span>
            <span class="picker-label">{{ currentRepoName }}</span>
            <Icons name="chevron-down" :size="13" class="picker-caret" />
          </button>
        </template>

        <div class="popover-search">
          <Icons name="search" :size="13" class="search-ico" />
          <input ref="repoSearchInputRef" v-model="repoFilter" class="popover-search-input" placeholder="筛选仓库…" @keydown="navigatePicker" />
        </div>
        <button v-if="state.repositories.length > 0" class="popover-item strong" @click="closeMenus(); state.viewMode = 'overview'">
          <span>全部仓库 ({{ state.repositories.length }})</span>
          <span class="muted">工作区总览</span>
        </button>
        <div class="popover-divider" />
        <div class="popover-scroll" @keydown="navigatePicker">
          <template v-for="(grp, gIdx) in [{ label: '收藏', list: favoriteRepos, fav: true }, { label: '最近', list: recentRepos, fav: false }]" :key="gIdx">
            <template v-if="grp.list.length > 0 || !grp.fav">
              <div class="group-label">{{ grp.label }}</div>
              <div v-for="item in grp.list" :key="item.record.worktreeId" class="popover-row">
                <button
                  class="popover-item"
                  :class="{ active: item.record.worktreeId === state.activeWorktreeId && state.viewMode === 'single' }"
                  @click="closeMenus(); focusRepository(item.record.worktreeId)"
                >
                  <span class="row-title">
                    <span class="repo-avatar sm" :style="repoAvatarStyle(item.record.displayName)">{{ repoInitial(item.record.displayName) }}</span>
                    <span v-if="item.record.watchLive" class="live-dot" title="实时关注">●</span>
                    <span class="row-name">{{ item.record.displayName }}</span>
                  </span>
                  <span class="muted mono row-meta">
                    {{ item.record.snapshot?.branchHead ?? "快照" }}
                    <template v-if="item.record.snapshot && item.record.snapshot.changedCount > 0">({{ item.record.snapshot.changedCount }})</template>
                  </span>
                </button>
                <button class="icon-btn row-hover-btn" title="从列表移除（不删除本地文件）" @click.stop="removeRepo(item.record.worktreeId)">
                  <Icons name="close" :size="12" />
                </button>
              </div>
            </template>
          </template>
          <div v-if="filteredRepos.length === 0" class="popover-empty">没有匹配仓库</div>
        </div>
        <div class="popover-divider" />
        <div class="popover-actions">
          <button class="btn" @click="closeMenus(); openRepositoryDialog()">打开…</button>
          <button class="btn" @click="closeMenus(); state.modal = { kind: 'initRepo' }">初始化…</button>
          <button class="btn" @click="closeMenus(); state.modal = { kind: 'cloneRepo' }">克隆…</button>
        </div>
      </UiPopover>

      <!-- Branch Picker -->
      <UiPopover v-if="state.activeWorktreeId" v-model:open="branchMenuOpen" align="start" :width="416" tooltip="切换分支或标签" :tooltip-shortcut="state.viewMode === 'single' ? shortcutHint('branchPicker') : undefined" tooltip-side="bottom" @open-auto-focus="focusBranchSearch">
        <template #trigger>
          <button class="picker-pill" :class="{ open: branchMenuOpen }" aria-label="切换分支或标签">
            <Icons name="branch" :size="14" class="branch-ico" />
            <span class="picker-label">{{ currentBranchName }}</span>
            <span v-if="state.status && (state.status.ahead > 0 || state.status.behind > 0)" class="ab-pill">
              <template v-if="state.status.ahead > 0">↑{{ state.status.ahead }}</template>
              <template v-if="state.status.behind > 0">↓{{ state.status.behind }}</template>
            </span>
            <Icons name="chevron-down" :size="13" class="picker-caret" />
          </button>
        </template>

        <div class="popover-search">
          <Icons name="search" :size="13" class="search-ico" />
          <input ref="branchSearchInputRef" v-model="branchFilter" class="popover-search-input" placeholder="搜索分支或标签…" @keydown="navigatePicker" />
        </div>
        <div class="popover-actions">
          <button class="btn btn-primary" @click="closeMenus(); state.modal = { kind: 'newBranch', branchStartPoint: null }" :title="shortcutHint('newBranch')">+ 新建分支…</button>
          <UiTooltip text="复制当前分支名" side="bottom">
            <button class="icon-btn" aria-label="复制当前分支名" @click="copyCurrentBranchName">
              <Icons name="copy" :size="14" />
            </button>
          </UiTooltip>
          <UiTooltip :text="groupBranchesByPath ? '按目录分组（点击切换为平铺显示）' : '平铺显示（点击切换为按目录分组）'" side="bottom">
            <button class="icon-btn" :class="{ active: groupBranchesByPath }" aria-label="切换分支显示方式" @click="groupBranchesByPath = !groupBranchesByPath">
              <Icons name="tree" :size="14" />
            </button>
          </UiTooltip>
        </div>
        <div class="popover-scroll" @keydown="navigatePicker">
          <div class="group-label">本地分支</div>
          <template v-for="grp in groupedLocalBranches" :key="`loc:${grp.prefix}`">
            <div v-if="grp.prefix" class="subgroup-label">{{ grp.prefix }}/</div>
            <div v-for="br in grp.items" :key="br.fullRef" class="popover-row" @contextmenu.prevent.stop="openBranchCtx($event, { kind: 'branch', branch: br })">
              <button class="popover-item" :class="{ active: br.isCurrent }" @click="runAction(async () => { await persistDraftNow(); await api.checkoutBranch(state.activeWorktreeId!, br.name); await refreshActiveRepo(); })">
                <span class="row-title"><Icons name="branch" :size="13" style="color:var(--ref-local-icon);flex-shrink:0" /><span class="row-name">{{ br.name }}</span></span>
                <span class="muted mono">{{ br.isCurrent ? "当前" : br.oid.slice(0, 7) }}</span>
              </button>
              <div class="row-hover-actions">
                <button class="mini-icon" title="重命名分支" aria-label="重命名分支" @click.stop="closeMenus(); state.modal = { kind: 'renameBranch', targetBranchName: br.name }"><Icons name="edit" :size="12" /></button>
                <template v-if="!br.isCurrent">
                  <button class="mini-icon" title="合并到当前分支" aria-label="合并到当前分支" @click.stop="runRefGitOp((id) => api.mergeRef(id, br.name))"><Icons name="merge" :size="12" /></button>
                  <button class="mini-icon" title="将当前分支变基到此分支" aria-label="将当前分支变基到此分支" @click.stop="runRefGitOp((id) => api.rebaseOnto(id, br.name))"><Icons name="rebase" :size="12" /></button>
                  <button class="mini-icon" title="与当前分支比较" aria-label="与当前分支比较" @click.stop="closeMenus(); compareSelectedCommits('HEAD', br.name)"><Icons name="compare" :size="12" /></button>
                  <button class="mini-icon danger-mini" title="删除本地分支" aria-label="删除本地分支" @click.stop="closeMenus(); state.modal = { kind: 'deleteBranch', targetBranchName: br.name }"><Icons name="trash" :size="12" /></button>
                </template>
              </div>
            </div>
          </template>

          <div class="group-label">远程分支</div>
          <template v-for="grp in groupedRemoteBranches" :key="`rem:${grp.prefix}`">
            <div v-if="grp.prefix" class="subgroup-label">{{ grp.prefix }}/</div>
            <div v-for="br in grp.items" :key="br.fullRef" class="popover-row" @contextmenu.prevent.stop="openBranchCtx($event, { kind: 'branch', branch: br })">
              <button class="popover-item" @click="closeMenus(); state.modal = { kind: 'checkoutRemote', targetBranchName: br.name }">
                <span class="row-title"><Icons name="branch" :size="13" style="color:var(--ref-remote-icon);flex-shrink:0" /><span class="row-name">{{ br.name }}</span></span>
                <span class="muted mono">{{ br.oid.slice(0, 7) }}</span>
              </button>
              <div class="row-hover-actions">
                <button class="mini-icon" title="合并到当前分支" aria-label="合并到当前分支" @click.stop="runRefGitOp((id) => api.mergeRef(id, br.name))"><Icons name="merge" :size="12" /></button>
                <button class="mini-icon" title="将当前分支变基到此远端分支" aria-label="将当前分支变基到此远端分支" @click.stop="runRefGitOp((id) => api.rebaseOnto(id, br.name))"><Icons name="rebase" :size="12" /></button>
                <button class="mini-icon" title="与当前分支比较" aria-label="与当前分支比较" @click.stop="closeMenus(); compareSelectedCommits('HEAD', br.name)"><Icons name="compare" :size="12" /></button>
              </div>
            </div>
          </template>

          <div class="group-label tag-head">
            <span>标签</span>
            <button class="mini-action" @click.stop="closeMenus(); state.modal = { kind: 'createTag', tagTargetOid: null }">+ 新建标签…</button>
          </div>
          <div v-for="tag in filteredTags" :key="tag.name" class="popover-row" @contextmenu.prevent.stop="openBranchCtx($event, { kind: 'tag', tag })">
            <div class="popover-item" style="cursor:default;">
              <span class="row-title"><Icons name="tag" :size="13" style="color:var(--ref-tag-icon);flex-shrink:0" /><span class="row-name">{{ tag.name }}</span></span>
              <span class="muted mono">{{ tag.shortOid }}</span>
            </div>
            <div class="row-hover-actions">
              <button class="mini-icon" title="推送标签到远端" aria-label="推送标签到远端" @click.stop="doPushTag(tag.name)"><Icons name="push" :size="12" /></button>
              <button class="mini-icon danger-mini" title="删除本地标签" aria-label="删除本地标签" @click.stop="doDeleteTag(tag.name)"><Icons name="trash" :size="12" /></button>
            </div>
          </div>
          <div v-if="filteredTags.length === 0" class="popover-empty">暂无标签</div>
        </div>
      </UiPopover>
      <BranchContextMenu
        :open="branchCtx.open"
        :x="branchCtx.x"
        :y="branchCtx.y"
        :target="branchCtx.target"
        @close="branchCtx.open = false"
        @after-action="closeMenus()"
      />

      <!-- Icon-only VCS Actions matching Rebased MainToolbar -->
      <template v-if="state.activeWorktreeId">
        <UiTooltip text="获取远程更新 (Fetch)" :shortcut="state.viewMode === 'single' ? shortcutHint('fetch') : undefined" side="bottom">
          <button class="icon-btn" aria-label="获取远程更新" @click="fetchCurrent">
            <Icons name="fetch" :size="16" />
          </button>
        </UiTooltip>
        <UiTooltip text="更新当前分支（仅快进）" :shortcut="state.viewMode === 'single' ? shortcutHint('updateFf') : undefined" side="bottom">
          <button class="icon-btn" aria-label="更新当前分支" @click="openUpdateFfPreview">
            <Icons name="update" :size="16" />
          </button>
        </UiTooltip>
        <UiTooltip text="推送 (Push)" :shortcut="state.viewMode === 'single' ? shortcutHint('pushPreview') : undefined" side="bottom">
          <button class="icon-btn" aria-label="推送" @click="openPushPreview()">
            <Icons name="push" :size="16" />
          </button>
        </UiTooltip>
        <UiTooltip :text="t('pr.toolbarTooltip')" :shortcut="state.viewMode === 'single' ? shortcutHint('pullRequests') : undefined" side="bottom">
          <button class="icon-btn" :aria-label="t('pr.toolbarTooltip')" @click="openGitHubPrModal('list')">
            <Icons name="pull-request" :size="16" />
          </button>
        </UiTooltip>

        <button v-if="state.activeIdentity?.isLinkedWorktree" class="cap-pill" title="当前仓库是链接的 Worktree 工作区" @click="openWorktreesModal('worktrees')">Worktree</button>
        <button v-if="state.repoCapabilities?.isShallow" class="cap-pill" title="浅克隆仓库，历史不完整" @click="openWorktreesModal('special')">浅克隆</button>
        <button v-if="state.repoCapabilities?.sparseCheckoutEnabled" class="cap-pill" title="已启用稀疏检出" @click="openWorktreesModal('special')">稀疏检出</button>
        <button v-if="(state.repoCapabilities?.submodules.length ?? 0) > 0" class="cap-pill" title="包含子模块" @click="openWorktreesModal('special')">子模块 ({{ state.repoCapabilities?.submodules.length }})</button>
        <button v-if="state.repoCapabilities?.lfsDetected" class="cap-pill" title="检测到 Git LFS" @click="openWorktreesModal('special')">LFS</button>
      </template>
    </div>

    <div class="toolbar-drag-spacer" data-tauri-drag-region @dblclick="toggleMaximizeWindow" />

    <div class="toolbar-right">
      <UiTooltip v-if="state.activeWorktreeId && state.viewMode === 'single'" text="搜索" :shortcut="shortcutHint('search')" side="bottom">
        <button class="icon-btn" aria-label="搜索" @click="emit('search')">
          <Icons name="search" :size="16" />
        </button>
      </UiTooltip>
      <UiTooltip :text="state.settings.theme === 'dark' ? '切换到浅色主题' : '切换到深色主题'" side="bottom">
        <button class="icon-btn" aria-label="切换亮暗主题" @click="toggleTheme">
          <Icons :name="state.settings.theme === 'dark' ? 'sun' : 'moon'" :size="16" />
        </button>
      </UiTooltip>
      <UiTooltip :text="t('feedback.title')" side="bottom">
        <button class="icon-btn" :aria-label="t('feedback.title')" @click="state.modal = { kind: 'feedback' }">
          <Icons name="feedback" :size="16" />
        </button>
      </UiTooltip>
      <UiTooltip text="设置" :shortcut="shortcutHint('settings')" side="bottom">
        <button class="icon-btn" aria-label="设置" @click="state.modal = { kind: 'settings' }">
          <Icons name="settings" :size="16" />
        </button>
      </UiTooltip>

      <div v-if="showWinControls" class="win-controls">
        <UiTooltip text="最小化" side="bottom">
          <button class="win-btn" aria-label="最小化" @click="minimizeWindow">
            <Icons name="win-min" :size="14" />
          </button>
        </UiTooltip>
        <UiTooltip :text="isMaximized ? '还原' : '最大化'" side="bottom">
          <button class="win-btn" aria-label="最大化" @click="toggleMaximizeWindow">
            <Icons :name="isMaximized ? 'win-restore' : 'win-max'" :size="14" />
          </button>
        </UiTooltip>
        <UiTooltip text="关闭" side="bottom">
          <button class="win-btn close" aria-label="关闭" @click="closeWindow">
            <Icons name="win-close" :size="14" />
          </button>
        </UiTooltip>
      </div>
    </div>
  </header>
</template>

<style scoped>
.toolbar {
  height: 40px;
  display: flex;
  align-items: center;
  padding: 0 4px 0 10px;
  background: var(--bg-window);
  flex-shrink: 0;
  gap: 2px;
}

.toolbar.mac {
  padding-left: 76px;
}

.toolbar-left {
  display: flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
  flex: 0 1 auto;
  overflow: hidden;
}

.toolbar-right {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.toolbar-drag-spacer {
  flex: 1;
  height: 100%;
  min-width: 16px;
}

.brand-btn {
  width: 28px;
  height: 28px;
  padding: 0;
  border: none;
  border-radius: 6px;
  background: transparent;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  margin-right: 2px;
  flex-shrink: 0;
}

.brand-btn:hover {
  background: var(--bg-hover);
}

.picker-pill {
  height: 28px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 0 8px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-strong);
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  min-width: 0;
  max-width: 220px;
  white-space: nowrap;
  flex-shrink: 1;
  transition: background-color 0.12s ease;
}

.picker-pill:hover,
.picker-pill.open {
  background: var(--bg-hover);
}

.picker-label {
  min-width: 0;
  max-width: 170px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.picker-caret {
  color: var(--icon-muted);
  flex-shrink: 0;
}

.branch-ico {
  color: var(--icon-default);
  flex-shrink: 0;
}

.repo-avatar {
  width: 18px;
  height: 18px;
  border-radius: 5px;
  color: #ffffff;
  font-size: 11px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}

.repo-avatar.sm {
  width: 16px;
  height: 16px;
  border-radius: 4px;
  font-size: 10px;
}

.ab-pill {
  font-size: 11px;
  color: var(--accent-text);
  font-weight: 500;
  white-space: nowrap;
  flex-shrink: 0;
}

.cap-pill {
  height: 20px;
  padding: 0 7px;
  border-radius: 999px;
  border: 1px solid var(--border-control);
  background: var(--bg-surface);
  color: var(--text-muted);
  font-size: 11px;
  cursor: pointer;
  margin-left: 2px;
  white-space: nowrap;
  flex-shrink: 0;
  transition: color 0.12s ease, border-color 0.12s ease, background-color 0.12s ease;
}

.cap-pill:hover {
  color: var(--text-strong);
  border-color: var(--border-strong);
  background: var(--bg-hover);
}

.popover-search {
  height: 28px;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 8px;
  border-radius: 6px;
  background: var(--bg-input);
  border: 1px solid var(--border-control);
}

.popover-search:focus-within {
  border-color: var(--accent);
}

.search-ico {
  color: var(--icon-muted);
  flex-shrink: 0;
}

.popover-search-input {
  border: none;
  background: transparent;
  outline: none;
  flex: 1;
  min-width: 0;
  color: var(--text-strong);
  font-size: 12.5px;
}

.popover-scroll {
  max-height: 300px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.popover-row {
  display: flex;
  align-items: center;
  gap: 4px;
  border-radius: 5px;
}

.popover-row:hover {
  background: var(--bg-hover);
}

.popover-item {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 5px 8px;
  border: none;
  background: transparent;
  border-radius: 5px;
  cursor: pointer;
  text-align: left;
  color: var(--text-primary);
}

.popover-item.active {
  background: var(--bg-selected);
  color: var(--text-strong);
}

.row-hover-actions,
.row-hover-btn {
  opacity: 0;
  transition: opacity 0.1s ease;
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding-right: 4px;
}

.mini-icon {
  width: 22px;
  height: 22px;
  padding: 0;
  border: none;
  border-radius: 5px;
  background: transparent;
  color: var(--icon-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  flex-shrink: 0;
  transition: background-color 0.12s ease, color 0.12s ease;
}

.mini-icon:hover {
  background: var(--bg-hover-strong);
  color: var(--text-strong);
}

.mini-icon.danger-mini:hover {
  background: var(--status-danger-bg);
  color: var(--status-danger);
}

.popover-row:hover .row-hover-actions,
.popover-row:hover .row-hover-btn,
.popover-row:focus-within .row-hover-actions,
.popover-row:focus-within .row-hover-btn {
  opacity: 1;
}

.row-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.row-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.row-meta {
  flex-shrink: 0;
}

.live-dot {
  color: var(--status-added);
  font-size: 9px;
  flex-shrink: 0;
}

.popover-divider {
  height: 1px;
  background: var(--border-subtle);
  margin: 2px 4px;
}

.popover-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  padding: 2px 0;
}

.popover-actions .icon-btn {
  width: 28px;
  height: 28px;
  border: 1px solid var(--border-control);
}

.group-label {
  padding: 5px 8px 2px;
  font-size: 11px;
  font-weight: 600;
  color: var(--text-secondary);
  text-transform: uppercase;
  letter-spacing: 0.02em;
}

.tag-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.subgroup-label {
  padding: 3px 8px 1px 12px;
  font-size: 11px;
  color: var(--accent-text);
  font-weight: 500;
}

.popover-empty {
  padding: 14px;
  text-align: center;
  color: var(--text-muted);
  font-size: 12px;
}

.win-controls {
  display: flex;
  align-items: stretch;
  height: 40px;
  margin-left: 6px;
}

.win-btn {
  width: 40px;
  height: 40px;
  border: none;
  background: transparent;
  color: var(--icon-default);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: background-color 0.1s ease, color 0.1s ease;
}

.win-btn:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}

.win-btn.close:hover {
  background: #c54e58;
  color: #ffffff;
}
</style>
