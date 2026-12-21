<script setup lang="ts">
import { ref, watch } from "vue";
import { api } from "../api/tauri";
import { closeDiffTab, openConflictTab, refreshActiveRepo, setError, state, type OpenConflictTab } from "../stores/appStore";
import FileIcon from "./FileIcon.vue";
import Icons from "./Icons.vue";

const props = defineProps<{ tab: OpenConflictTab }>();
const mergedText = ref("");
const busy = ref(false);
const stale = ref(false);

watch(() => props.tab.sides, (sides) => {
  if (sides) { mergedText.value = sides.workingContent; stale.value = false; }
}, { immediate: true });

async function resolveWith(kind: "acceptOurs" | "acceptTheirs" | "saveContent") {
  const wt = state.activeWorktreeId, gen = state.viewGen, tab = props.tab;
  if (!wt || !tab.sides || tab.loading || tab.error || busy.value || stale.value) return;
  busy.value = true;
  try {
    const resolution = kind === "saveContent" ? { kind: "saveContent" as const, content: mergedText.value } : { kind };
    await api.resolveConflict(wt, tab.path, resolution, tab.sides.version);
    if (state.viewGen !== gen || state.activeWorktreeId !== wt) return;
    state.bannerNotice = `已标记解决冲突：${tab.path}`;
    if (state.centerTabs.includes(tab)) closeDiffTab(tab.id);
    await refreshActiveRepo();
  } catch (err) {
    if (state.viewGen !== gen || state.activeWorktreeId !== wt) return;
    stale.value = (err as {code?:string})?.code === "STALE_PLAN";
    setError(err);
  } finally { busy.value = false; }
}
</script>

<template>
  <section class="conflict-pane">
    <div class="conflict-head">
      <div class="head-row head-left">
        <FileIcon :path="tab.path" :size="15" style="flex-shrink: 0" />
        <span class="mono strong path-cut" :title="tab.path">{{ tab.path }}</span>
        <span class="badge op-badge">{{ tab.sides?.ongoingOp ?? "conflict" }}</span>
      </div>
      <div class="head-row head-right">
        <button class="icon-btn sm" title="重新读取" :disabled="busy || tab.loading" @click="openConflictTab(tab.path)"><Icons name="refresh" :size="14" /></button>
        <template v-if="tab.sides && !tab.loading && !tab.error">
          <button class="btn" :disabled="busy || stale" @click="resolveWith('acceptOurs')">{{ tab.sides.oursContent === null ? '采用左侧删除' : '采用左侧' }}</button>
          <button class="btn" :disabled="busy || stale" @click="resolveWith('acceptTheirs')">{{ tab.sides.theirsContent === null ? '采用右侧删除' : '采用右侧' }}</button>
          <button class="btn btn-primary" :disabled="busy || stale" @click="resolveWith('saveContent')">保存并标记解决</button>
        </template>
        <button class="icon-btn sm" title="关闭" @click="closeDiffTab(tab.id)"><Icons name="close" :size="14" /></button>
      </div>
    </div>

    <div v-if="stale" class="rebase-notice" role="alert">冲突内容已变化，操作已停止。请先保留需要的编辑内容，再重新读取。</div>
    <div v-if="tab.sides?.swappedByRebase" class="rebase-notice">
      提示：变基 (Rebase) 期间，Git 暂存阶段 2 (Ours) 对应目标基线，暂存阶段 3 (Theirs) 对应正在重放的本地提交；上方已按实际角色标注。
    </div>

    <div v-if="tab.loading" class="placeholder">加载三方冲突内容中…</div>
    <div v-else-if="tab.error" class="placeholder error">{{ tab.error }}</div>

    <div v-else-if="tab.sides" class="conflict-body">
      <div class="three-columns">
        <div class="side-col">
          <div class="side-title">{{ tab.sides.oursLabel }}</div>
          <pre class="side-code mono">{{ tab.sides.oursContent ?? "（此侧已删除该文件或不存在）" }}</pre>
        </div>
        <div class="side-col">
          <div class="side-title">{{ tab.sides.baseLabel }}</div>
          <pre class="side-code mono">{{ tab.sides.baseContent ?? "（无共同基线，双方新增）" }}</pre>
        </div>
        <div class="side-col">
          <div class="side-title">{{ tab.sides.theirsLabel }}</div>
          <pre class="side-code mono">{{ tab.sides.theirsContent ?? "（此侧已删除该文件或不存在）" }}</pre>
        </div>
      </div>

      <div class="result-section">
        <div class="side-title">最终合并结果（可编辑工作区文件内容）</div>
        <textarea v-model="mergedText" class="result-editor mono" />
      </div>
    </div>
  </section>
</template>

<style scoped>
.conflict-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-island); min-width: 0; }
.conflict-head { height: 36px; padding: 0 10px; background: var(--bg-island); border-bottom: 1px solid var(--border-subtle); display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-shrink: 0; }
.head-row { display: flex; align-items: center; gap: 6px; }
.head-left { min-width: 0; flex: 1; overflow: hidden; }
.head-right { flex-shrink: 0; }
.path-cut { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
.icon-btn.sm { width: 24px; height: 24px; border-radius: 5px; }
.op-badge { background: var(--status-danger-bg); border-color: var(--status-danger); color: var(--status-danger); }
.rebase-notice { padding: 6px 10px; background: rgba(228, 173, 95, 0.09); border-bottom: 1px solid var(--border-subtle); color: var(--status-warning); font-size: 12px; }
.conflict-body { flex: 1; display: flex; flex-direction: column; min-height: 0; }
.three-columns { flex: 1; display: grid; grid-template-columns: 1fr 1fr 1fr; min-height: 0; border-bottom: 1px solid var(--border-control); }
.side-col { display: flex; flex-direction: column; min-width: 0; border-right: 1px solid var(--border-subtle); }
.side-col:last-child { border-right: none; }
.side-title { padding: 5px 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); font-size: 11.5px; font-weight: 600; color: var(--text-strong); }
.side-code { flex: 1; margin: 0; padding: 8px 10px; overflow: auto; white-space: pre; font-size: 12px; user-select: text; }
.result-section { height: 42%; display: flex; flex-direction: column; min-height: 140px; }
.result-editor { flex: 1; width: 100%; border: none; padding: 8px 10px; background: var(--bg-input); color: var(--text-strong); resize: none; font-size: 12px; user-select: text; }
.result-editor:focus { outline: none; }
</style>
