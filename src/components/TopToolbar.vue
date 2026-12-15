<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { api } from "../api/tauri";
import type { BranchInfo, GitOpResult } from "../api/types";
import {
  activeRepoItem, applyTheme, compareSelectedCommits, copyPatchToClipboard, focusRepository,
  handleGitOpResult, loadOperationLogs, openBlankDiffTab, openPushPreview, openRemoteReviewInBrowser,
  openRepositoryDialog, openUpdateFfPreview, openWorktreesModal, persistDraftNow, refreshActiveRepo, setError, state,
} from "../stores/appStore";
import Icons from "./Icons.vue";

const openMenu = ref<"none" | "repo" | "branch" | "more">("none");
const repoFilter = ref("");
const branchFilter = ref("");
const groupBranchesByPath = ref(true);

const closeMenus = () => { openMenu.value = "none"; };
const toggleMenu = (m: "repo" | "branch" | "more") => { openMenu.value = openMenu.value === m ? "none" : m; };
onMounted(() => window.addEventListener("click", closeMenus));
onUnmounted(() => window.removeEventListener("click", closeMenus));

const currentRepoName = computed(() =>
  state.viewMode === "overview" ? "全部仓库" : (activeRepoItem.value?.record.displayName ?? "选择仓库"),
);
const currentBranchName = computed(() => {
  if (!state.status) return "未打开";
  return state.status.detached ? `分离 HEAD (${state.status.branchOid?.slice(0, 7) ?? ""})` : state.status.branchHead;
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

async function toggleConsole() {
  state.consoleOpen = !state.consoleOpen;
  if (state.consoleOpen) await loadOperationLogs();
}

async function toggleTheme() {
  state.settings.theme = state.settings.theme === "dark" ? "light" : "dark";
  applyTheme(state.settings.theme);
  if (state.tauriAvailable) await api.updateSettings(state.settings);
}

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
  <header class="toolbar">
    <div class="toolbar-left">
      <div class="brand"><Icons name="branch" :size="16" /><span>Rebased Lite</span></div>

      <div class="dropdown-wrap" @click.stop>
        <button class="toolbar-picker" @click="toggleMenu('repo')">
          <Icons name="repo" :size="14" /><span>{{ currentRepoName }}</span><span class="caret">▾</span>
        </button>

        <div v-if="openMenu === 'repo'" class="popover" @mouseleave="closeMenus">
          <div class="popover-search"><input v-model="repoFilter" class="input" placeholder="筛选仓库..." /></div>
          <button v-if="state.repositories.length > 0" class="popover-item strong" @click="closeMenus(); state.viewMode = 'overview'">
            <span>全部仓库 ({{ state.repositories.length }})</span><span class="muted">工作区总览</span>
          </button>
          <div class="popover-divider" />
          <div class="popover-scroll">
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
                      <template v-if="grp.fav">★ </template>
                      <span v-else-if="item.record.watchLive" class="live-dot" title="实时关注">●</span>
                      {{ item.record.displayName }}
                    </span>
                    <span class="muted mono">
                      {{ item.record.snapshot?.branchHead ?? "快照" }}
                      <template v-if="!grp.fav && item.record.snapshot && item.record.snapshot.changedCount > 0">({{ item.record.snapshot.changedCount }})</template>
                    </span>
                  </button>
                  <button class="mini-action" title="从列表移除（不删除本地文件）" @click.stop="removeRepo(item.record.worktreeId)">✕</button>
                </div>
              </template>
            </template>
            <div v-if="filteredRepos.length === 0" class="popover-empty">没有匹配仓库</div>
          </div>
          <div class="popover-divider" />
          <div class="popover-actions">
            <button class="btn" @click="closeMenus(); openRepositoryDialog()">打开仓库…</button>
            <button class="btn" @click="closeMenus(); state.modal = { kind: 'initRepo' }">初始化…</button>
            <button class="btn" @click="closeMenus(); state.modal = { kind: 'cloneRepo' }">克隆…</button>
          </div>
        </div>
      </div>

      <div v-if="state.activeWorktreeId" class="dropdown-wrap" @click.stop>
        <button class="toolbar-picker" @click="toggleMenu('branch')">
          <Icons name="branch" :size="14" /><span class="mono">{{ currentBranchName }}</span>
          <span v-if="state.status && (state.status.ahead > 0 || state.status.behind > 0)" class="ab-pill">
            <template v-if="state.status.ahead > 0">↑{{ state.status.ahead }}</template>
            <template v-if="state.status.behind > 0">↓{{ state.status.behind }}</template>
          </span>
          <span class="caret">▾</span>
        </button>

        <div v-if="openMenu === 'branch'" class="popover wide" @mouseleave="closeMenus">
          <div class="popover-search"><input v-model="branchFilter" class="input" placeholder="搜索分支..." /></div>
          <div class="popover-actions">
            <button class="btn btn-primary" @click="closeMenus(); state.modal = { kind: 'newBranch', branchStartPoint: null }">+ 新建分支…</button>
            <button class="btn" @click="copyCurrentBranchName">复制当前分支名</button>
            <button class="btn" @click="groupBranchesByPath = !groupBranchesByPath">{{ groupBranchesByPath ? "平铺" : "按路径分组" }}</button>
          </div>
          <div class="popover-scroll">
            <div class="group-label">本地分支</div>
            <template v-for="grp in groupedLocalBranches" :key="`loc:${grp.prefix}`">
              <div v-if="grp.prefix" class="subgroup-label">{{ grp.prefix }}/</div>
              <div v-for="br in grp.items" :key="br.fullRef" class="popover-row">
                <button class="popover-item" :class="{ active: br.isCurrent }" @click="runAction(async () => { await persistDraftNow(); await api.checkoutBranch(state.activeWorktreeId!, br.name); await refreshActiveRepo(); })">
                  <span class="mono">{{ br.name }}</span>
                  <span class="muted mono">{{ br.isCurrent ? "当前" : br.oid.slice(0, 7) }}</span>
                </button>
                <button class="mini-action" title="重命名" @click.stop="closeMenus(); state.modal = { kind: 'renameBranch', targetBranchName: br.name }">改名</button>
                <template v-if="!br.isCurrent">
                  <button class="mini-action" title="合并到当前分支" @click.stop="runRefGitOp((id) => api.mergeRef(id, br.name))">合并</button>
                  <button class="mini-action" title="当前分支变基到此分支" @click.stop="runRefGitOp((id) => api.rebaseOnto(id, br.name))">变基</button>
                  <button class="mini-action" title="与当前分支比较" @click.stop="closeMenus(); compareSelectedCommits('HEAD', br.name)">比较</button>
                  <button class="mini-action" title="删除本地分支" @click.stop="closeMenus(); state.modal = { kind: 'deleteBranch', targetBranchName: br.name }">删除</button>
                </template>
              </div>
            </template>

            <div class="group-label">远程分支</div>
            <template v-for="grp in groupedRemoteBranches" :key="`rem:${grp.prefix}`">
              <div v-if="grp.prefix" class="subgroup-label">{{ grp.prefix }}/</div>
              <div v-for="br in grp.items" :key="br.fullRef" class="popover-row">
                <button class="popover-item" @click="closeMenus(); state.modal = { kind: 'checkoutRemote', targetBranchName: br.name }">
                  <span class="mono">{{ br.name }}</span><span class="muted mono">{{ br.oid.slice(0, 7) }}</span>
                </button>
                <button class="mini-action" title="合并到当前分支" @click.stop="runRefGitOp((id) => api.mergeRef(id, br.name))">合并</button>
                <button class="mini-action" title="变基到此远端分支" @click.stop="runRefGitOp((id) => api.rebaseOnto(id, br.name))">变基</button>
                <button class="mini-action" title="与当前分支比较" @click.stop="closeMenus(); compareSelectedCommits('HEAD', br.name)">比较</button>
              </div>
            </template>

            <div class="group-label tag-head">
              <span>标签 (Tags)</span>
              <button class="mini-action" @click.stop="closeMenus(); state.modal = { kind: 'createTag', tagTargetOid: null }">+ 新建标签…</button>
            </div>
            <div v-for="tag in filteredTags" :key="tag.name" class="popover-row">
              <div class="popover-item" style="cursor:default;"><span class="mono">{{ tag.name }}</span><span class="muted mono">{{ tag.shortOid }}</span></div>
              <button class="mini-action" title="推送标签到远端" @click.stop="doPushTag(tag.name)">推送</button>
              <button class="mini-action" title="删除本地标签" @click.stop="doDeleteTag(tag.name)">删除</button>
            </div>
            <div v-if="filteredTags.length === 0" class="popover-empty">暂无标签</div>
          </div>
        </div>
      </div>

      <template v-if="state.activeWorktreeId">
        <button class="btn btn-ghost" title="获取远端引用 (Fetch)" @click="runAction(async () => { state.bannerNotice = (await api.fetchSingleRepo(state.activeWorktreeId!)).summary; await refreshActiveRepo(); })">
          <Icons name="refresh" :size="14" /><span>获取</span>
        </button>
        <button class="btn btn-ghost" title="快进更新 (Ctrl+T)" @click="openUpdateFfPreview"><Icons name="update" :size="15" /><span>更新</span></button>
        <button class="btn btn-ghost" title="推送预览 (Ctrl+Shift+K)" @click="openPushPreview()"><Icons name="push" :size="15" /><span>推送</span></button>
        <button class="btn btn-ghost" title="配置远程仓库地址" @click="runAction(async () => { state.modal = { kind: 'remotes', remoteList: await api.listRemotes(state.activeWorktreeId!) }; })"><span>远端</span></button>
        <button class="btn btn-ghost" title="工作树与特殊仓库管理 (Shallow / Sparse / Submodules / Exclude)" @click="openWorktreesModal('worktrees')"><span>工作树</span></button>
      </template>

      <span class="toolbar-sep" />

      <div class="dropdown-wrap" @click.stop>
        <button class="btn btn-ghost" aria-label="更多工具与操作" @click="toggleMenu('more')"><span>更多</span><span class="caret">▾</span></button>
        <div v-if="openMenu === 'more'" class="popover compact-popover" @mouseleave="closeMenus">
          <button class="popover-item" @click="openBlankDiffTab(); closeMenus()"><span>空白 / 剪贴板文本对比</span></button>
          <template v-if="state.activeWorktreeId">
            <button class="popover-item" @click="copyPatchToClipboard([]); closeMenus()"><span>复制工作区补丁到剪贴板</span></button>
            <button class="popover-item" @click="state.modal = { kind: 'applyPatch' }; closeMenus()"><span>应用补丁到工作区…</span></button>
            <button class="popover-item" @click="openRemoteReviewInBrowser(); closeMenus()"><span>在浏览器打开 PR / MR 比较页</span></button>
            <div class="popover-divider" />
            <button class="popover-item" @click="openWorktreesModal('worktrees'); closeMenus()"><span>工作树与特殊仓库管理…</span></button>
          </template>
        </div>
      </div>

      <template v-if="state.activeWorktreeId">
        <button v-if="state.activeIdentity?.isLinkedWorktree" class="badge cap-pill" @click="openWorktreesModal('worktrees')">链接工作树</button>
        <button v-if="state.repoCapabilities?.isShallow" class="badge cap-pill" @click="openWorktreesModal('special')">浅仓</button>
        <button v-if="state.repoCapabilities?.sparseCheckoutEnabled" class="badge cap-pill" @click="openWorktreesModal('special')">稀疏检出</button>
        <button v-if="(state.repoCapabilities?.submodules.length ?? 0) > 0" class="badge cap-pill" @click="openWorktreesModal('special')">子模块({{ state.repoCapabilities?.submodules.length }})</button>
        <button v-if="state.repoCapabilities?.lfsDetected" class="badge cap-pill" @click="openWorktreesModal('special')">LFS</button>
      </template>
    </div>

    <div class="toolbar-right">
      <button class="btn btn-ghost" :class="{ 'active-toggle': state.consoleOpen }" title="打开操作日志控制台" @click="toggleConsole"><span>控制台</span></button>
      <button v-if="state.activeWorktreeId && state.viewMode === 'single'" class="btn btn-ghost" title="搜索提交图 (Ctrl+F)" aria-label="搜索提交图" @click="state.triggerFocusSearchTick += 1">
        <Icons name="search" :size="15" />
      </button>
      <button class="btn btn-ghost" title="切换亮暗主题" aria-label="切换亮暗主题" @click="toggleTheme">
        <Icons :name="state.settings.theme === 'dark' ? 'sun' : 'moon'" :size="15" />
      </button>
      <button class="btn btn-ghost" title="设置" aria-label="设置" @click="state.modal = { kind: 'settings' }">
        <Icons name="settings" :size="15" /><span>设置</span>
      </button>
    </div>
  </header>
</template>

<style scoped>
.toolbar { height: 40px; display: flex; align-items: center; justify-content: space-between; padding: 0 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); flex-shrink: 0; }
.toolbar-left, .toolbar-right { display: flex; align-items: center; gap: 5px; }
.brand { display: flex; align-items: center; gap: 6px; padding-right: 8px; color: var(--text-strong); font-weight: 600; }
.dropdown-wrap { position: relative; }
.toolbar-picker { display: inline-flex; align-items: center; gap: 6px; padding: 4px 9px; background: var(--bg-surface-alt); border: 1px solid var(--border-subtle); border-radius: 4px; cursor: pointer; color: var(--text-strong); }
.toolbar-picker:hover { background: var(--bg-hover); }
.caret { color: var(--text-muted); font-size: 11px; }
.ab-pill { font-size: 11px; color: var(--accent); }
.active-toggle { background: var(--bg-selected-muted); color: var(--text-strong); }
.popover { position: absolute; top: calc(100% + 4px); left: 0; width: 330px; background: var(--bg-surface); border: 1px solid var(--border-strong); border-radius: 6px; box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35); z-index: 40; padding: 6px; display: flex; flex-direction: column; gap: 4px; }
.popover.wide { width: 390px; }
.compact-popover { width: 230px; padding: 4px; }
.popover-search input { width: 100%; }
.popover-scroll { max-height: 280px; overflow-y: auto; display: flex; flex-direction: column; gap: 2px; }
.popover-row { display: flex; align-items: center; gap: 4px; }
.popover-item { flex: 1; min-width: 0; display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 5px 8px; border: none; background: transparent; border-radius: 4px; cursor: pointer; text-align: left; }
.popover-item:hover { background: var(--bg-hover); }
.popover-item.active { background: var(--bg-selected); color: var(--text-strong); }
.row-title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.live-dot { color: var(--status-added); margin-right: 4px; }
.popover-divider { height: 1px; background: var(--border-subtle); margin: 2px 0; }
.popover-actions { display: flex; flex-wrap: wrap; gap: 6px; padding: 2px 0; }
.group-label { padding: 4px 8px 2px; font-size: 11px; color: var(--text-muted); }
.tag-head { display: flex; align-items: center; justify-content: space-between; }
.subgroup-label { padding: 2px 8px 1px 12px; font-size: 11px; color: var(--accent); }
.popover-empty { padding: 12px; text-align: center; color: var(--text-muted); }
.cap-pill { border-color: var(--border-strong); color: var(--text-strong); cursor: pointer; }
.toolbar-sep { width: 1px; height: 18px; background: var(--border-subtle); margin: 0 2px; }
</style>
