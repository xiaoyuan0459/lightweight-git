<script setup lang="ts">
import { ref, watch } from "vue";
import { api, pickFolder } from "../api/tauri";
import type { LfsFileInfo } from "../api/types";
import { extractMessage, focusRepository, refreshActiveRepo, setError, state } from "../stores/appStore";

const activeTab = ref<"worktrees" | "special">("worktrees");
const newWtPath = ref("");
const newWtBranch = ref("");
const createNewBranch = ref(true);
const openWtAfter = ref(true);
const forceRemove = ref(false);
const sparsePatternsText = ref("");
const excludeText = ref("");
const localError = ref<string | null>(null);
const busy = ref(false);
const lfsFiles = ref<LfsFileInfo[]>([]);

async function loadAllData() {
  if (!state.activeWorktreeId) return;
  localError.value = null;
  try {
    const [wts, caps, exc] = await Promise.all([
      api.listWorktrees(state.activeWorktreeId),
      api.inspectRepoCapabilities(state.activeWorktreeId),
      api.readExcludeFile(state.activeWorktreeId),
    ]);
    state.worktrees = wts;
    state.repoCapabilities = caps;
    sparsePatternsText.value = caps.sparsePatterns.join("\n");
    excludeText.value = exc;
    if (caps.lfsDetected && caps.lfsAvailable) {
      try { lfsFiles.value = await api.listLfsFiles(state.activeWorktreeId); } catch { lfsFiles.value = []; }
    } else {
      lfsFiles.value = [];
    }
  } catch (err) { localError.value = extractMessage(err); }
}

watch(() => [state.modal.kind, state.modal.worktreesTab] as const, ([kind, tab]) => {
  if (kind === "worktrees") {
    activeTab.value = tab === "special" ? "special" : "worktrees";
    forceRemove.value = false;
    void loadAllData();
  }
}, { immediate: true });

const closeModal = () => { state.modal = { kind: "none" }; };

async function runOp(fn: () => Promise<void>, setBusy = false, surfaceGlobal = false) {
  if (setBusy) busy.value = true;
  localError.value = null;
  try { await fn(); }
  catch (err) { localError.value = extractMessage(err); if (surfaceGlobal) setError(err); }
  finally { if (setBusy) busy.value = false; }
}

async function pickNewWorktreeFolder() {
  const dir = await pickFolder("选择新工作树目录");
  if (dir) newWtPath.value = dir;
}

const createWorktree = () => state.activeWorktreeId && newWtPath.value.trim() && newWtBranch.value.trim() && runOp(async () => {
  const wt = await api.addWorktree(state.activeWorktreeId!, newWtPath.value.trim(), newWtBranch.value.trim(), createNewBranch.value, null, openWtAfter.value);
  newWtPath.value = "";
  newWtBranch.value = "";
  state.repositories = await api.listRepositories();
  await loadAllData();
  state.bannerNotice = `已创建工作树 ${wt.path}`;
}, true, true);

const openWorktreeInApp = (wtPath: string) => runOp(async () => {
  const rec = await api.addRepository(wtPath, true);
  state.repositories = await api.listRepositories();
  closeModal();
  await focusRepository(rec.worktreeId);
}, false, true);

const toggleLock = (wtPath: string, lock: boolean) => state.activeWorktreeId && runOp(async () => {
  await api.setWorktreeLock(state.activeWorktreeId!, wtPath, lock, null);
  await loadAllData();
});

const removeWt = (wtPath: string) => state.activeWorktreeId && runOp(async () => {
  await api.removeWorktree(state.activeWorktreeId!, wtPath, forceRemove.value);
  state.repositories = await api.listRepositories();
  await loadAllData();
  state.bannerNotice = `已移除工作树 ${wtPath}`;
});

const pruneWts = () => state.activeWorktreeId && runOp(async () => {
  state.bannerNotice = await api.pruneWorktrees(state.activeWorktreeId!);
  await loadAllData();
});

const runUnshallow = () => state.activeWorktreeId && runOp(async () => {
  state.bannerNotice = await api.unshallowRepo(state.activeWorktreeId!);
  await loadAllData();
  await refreshActiveRepo();
}, true);

const runSubmoduleUpdate = () => state.activeWorktreeId && runOp(async () => {
  state.bannerNotice = await api.updateSubmodules(state.activeWorktreeId!, true, true);
  await loadAllData();
  await refreshActiveRepo();
}, true);

const applySparsePatterns = (disable = false) => state.activeWorktreeId && runOp(async () => {
  const patterns = disable ? [] : sparsePatternsText.value.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  await api.setSparseCheckout(state.activeWorktreeId!, patterns);
  state.bannerNotice = disable ? "已停用稀疏检出" : `已应用 ${patterns.length} 条稀疏检出规则`;
  await loadAllData();
  await refreshActiveRepo();
}, true);

const saveExclude = () => state.activeWorktreeId && runOp(async () => {
  await api.writeExcludeFile(state.activeWorktreeId!, excludeText.value);
  state.bannerNotice = "已保存 .git/info/exclude";
  await refreshActiveRepo();
});

const runLfsOp = (action: "pull" | "fetch" | "prune") => state.activeWorktreeId && runOp(async () => {
  const id = state.activeWorktreeId!;
  const msg = action === "pull" ? await api.lfsPull(id) : action === "fetch" ? await api.lfsFetch(id) : await api.lfsPrune(id);
  state.bannerNotice = msg;
  await loadAllData();
  await refreshActiveRepo();
}, true);
</script>

<template>
  <div class="modal-backdrop" @click.self="closeModal">
    <div class="modal-card wt-card">
      <div class="modal-head"><h3>工作树与特殊仓库管理</h3><button class="btn btn-ghost" @click="closeModal">✕</button></div>

      <div class="tab-bar">
        <button class="tab-btn" :class="{ active: activeTab === 'worktrees' }" @click="activeTab = 'worktrees'">工作树 ({{ state.worktrees.length }})</button>
        <button class="tab-btn" :class="{ active: activeTab === 'special' }" @click="activeTab = 'special'">特殊仓库与排除规则</button>
      </div>

      <div class="modal-body">
        <div v-if="localError" class="err-box">{{ localError }}</div>

        <template v-if="activeTab === 'worktrees'">
          <div class="wt-toolbar">
            <label class="inline-check"><input v-model="forceRemove" type="checkbox" /><span>允许强制移除脏/锁定工作树 (--force)</span></label>
            <button class="btn" @click="pruneWts">清理失效工作树 (Prune)</button>
          </div>

          <div class="wt-list">
            <div v-for="wt in state.worktrees" :key="wt.path" class="wt-row">
              <div class="wt-info">
                <div class="mono strong">{{ wt.path }}</div>
                <div class="wt-badges">
                  <span v-if="wt.branch" class="badge mono">{{ wt.branch }}</span>
                  <span v-else-if="wt.isDetached" class="badge">分离 HEAD</span>
                  <span v-if="wt.isMain" class="badge">主工作树</span>
                  <span v-if="wt.isLocked" class="badge warn">已锁定</span>
                  <span v-if="wt.isPrunable" class="badge err">目录已缺失 (可清理)</span>
                </div>
              </div>
              <div class="wt-actions">
                <button class="btn" @click="openWorktreeInApp(wt.path)">打开/切换</button>
                <button v-if="!wt.isMain" class="btn" @click="toggleLock(wt.path, !wt.isLocked)">{{ wt.isLocked ? "解锁" : "锁定" }}</button>
                <button v-if="!wt.isMain" class="btn btn-danger" @click="removeWt(wt.path)">移除</button>
              </div>
            </div>
          </div>

          <div class="section-box">
            <div class="strong">新建工作树</div>
            <div class="folder-pick"><input v-model="newWtPath" class="input" placeholder="目标工作树目录路径…" /><button class="btn" @click="pickNewWorktreeFolder">浏览…</button></div>
            <div class="add-row">
              <input v-model="newWtBranch" class="input" placeholder="分支名称（如 feat/wt-work）" />
              <label class="inline-check"><input v-model="createNewBranch" type="checkbox" /><span>新建分支 (-b)</span></label>
              <label class="inline-check"><input v-model="openWtAfter" type="checkbox" /><span>创建后加入列表</span></label>
              <button class="btn btn-primary" :disabled="busy || !newWtPath.trim() || !newWtBranch.trim()" @click="createWorktree">创建工作树</button>
            </div>
          </div>
        </template>

        <template v-else>
          <div v-if="state.repoCapabilities" class="caps-grid">
            <div class="cap-item">
              <div class="strong">浅克隆 (Shallow)</div>
              <div class="muted">{{ state.repoCapabilities.isShallow ? "是（仅部分历史）" : "完整历史" }}</div>
              <button v-if="state.repoCapabilities.isShallow" class="btn" :disabled="busy" @click="runUnshallow">拉取完整历史 (--unshallow)</button>
            </div>
            <div class="cap-item">
              <div class="strong">Git LFS</div>
              <div class="muted">
                {{
                  state.repoCapabilities.lfsDetected
                    ? `已检测 (.gitattributes)${state.repoCapabilities.lfsAvailable ? ` · ${state.repoCapabilities.lfsTrackedCount} 个跟踪文件` : " · 未安装 git-lfs"}`
                    : state.repoCapabilities.lfsAvailable ? "工具可用，当前仓未配置" : "未配置"
                }}
              </div>
              <div v-if="state.repoCapabilities.lfsDetected && state.repoCapabilities.lfsAvailable" class="add-row">
                <button class="btn" :disabled="busy" @click="runLfsOp('pull')">拉取对象 (pull)</button>
                <button class="btn" :disabled="busy" @click="runLfsOp('fetch')">获取对象 (fetch)</button>
                <button class="btn" :disabled="busy" @click="runLfsOp('prune')">清理缓存 (prune)</button>
              </div>
              <div v-if="lfsFiles.length > 0" class="lfs-list">
                <div v-for="lf in lfsFiles.slice(0, 20)" :key="lf.oid + lf.path" class="muted mono lfs-row">
                  <span class="badge">{{ lf.downloaded ? "已下载" : "指针" }}</span>
                  <span>{{ lf.path }}</span>
                </div>
                <div v-if="lfsFiles.length > 20" class="muted">… 共 {{ lfsFiles.length }} 个 LFS 文件</div>
              </div>
            </div>
            <div class="cap-item">
              <div class="strong">子模块 (Submodules: {{ state.repoCapabilities.submodules.length }})</div>
              <div v-for="sm in state.repoCapabilities.submodules" :key="sm.path" class="muted mono">[{{ sm.status }}] {{ sm.path }} ({{ sm.oid.slice(0, 7) }})</div>
              <button v-if="state.repoCapabilities.submodules.length > 0" class="btn" :disabled="busy" @click="runSubmoduleUpdate">初始化并递归更新子模块</button>
            </div>
          </div>

          <div class="section-box">
            <div class="strong">稀疏检出 (Sparse Checkout · 每行一条目录或模式)</div>
            <textarea v-model="sparsePatternsText" class="input mono area-sm" placeholder="例如：\nsrc/core\ndocs/" />
            <div class="add-row">
              <button class="btn btn-primary" :disabled="busy" @click="applySparsePatterns(false)">应用稀疏规则</button>
              <button v-if="state.repoCapabilities?.sparseCheckoutEnabled" class="btn" :disabled="busy" @click="applySparsePatterns(true)">停用稀疏检出</button>
            </div>
          </div>

          <div class="section-box">
            <div class="strong">本地私有排除规则 (.git/info/exclude · 仅影响本仓且不提交)</div>
            <textarea v-model="excludeText" class="input mono area-sm" placeholder="*.local\nscratch/" />
            <div class="add-row"><button class="btn btn-primary" @click="saveExclude">保存排除规则</button></div>
          </div>
        </template>
      </div>
    </div>
  </div>
</template>

<style scoped>
.wt-card { width: 760px; }
.tab-bar { display: flex; background: var(--bg-surface-alt); border-bottom: 1px solid var(--border-subtle); }
.tab-btn { padding: 7px 14px; border: none; background: transparent; color: var(--text-muted); cursor: pointer; }
.tab-btn.active { background: var(--bg-surface); color: var(--text-strong); border-bottom: 2px solid var(--accent); }
.wt-toolbar { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
.wt-list, .section-box, .cap-item { border: 1px solid var(--border-subtle); border-radius: 5px; background: var(--bg-canvas); }
.wt-row { padding: 8px 10px; border-bottom: 1px solid var(--border-subtle); display: flex; align-items: center; justify-content: space-between; gap: 10px; }
.wt-info { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
.wt-badges, .wt-actions, .folder-pick, .add-row { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
.folder-pick input { flex: 1; }
.badge.warn { color: var(--status-untracked); }
.badge.err { color: var(--status-deleted); }
.section-box, .cap-item { padding: 10px; display: flex; flex-direction: column; gap: 8px; }
.caps-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(210px, 1fr)); gap: 8px; }
.area-sm { min-height: 74px; resize: vertical; width: 100%; }
.lfs-list { display: flex; flex-direction: column; gap: 3px; max-height: 120px; overflow-y: auto; }
.lfs-row { display: flex; align-items: center; gap: 6px; word-break: break-all; }
</style>
