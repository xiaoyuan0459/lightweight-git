<script setup lang="ts">
import { ref, watch } from "vue";
import { api } from "../api/tauri";
import { closeDiffTab, openConflictTab, refreshActiveRepo, setError, state, type OpenConflictTab } from "../stores/appStore";

const props = defineProps<{ tab: OpenConflictTab }>();
const mergedText = ref("");

watch(() => props.tab.sides, (sides) => { if (sides) mergedText.value = sides.workingContent; }, { immediate: true });

async function resolveWith(kind: "acceptOurs" | "acceptTheirs" | "saveContent") {
  if (!state.activeWorktreeId || !props.tab.sides) return;
  try {
    const resolution = kind === "saveContent" ? { kind: "saveContent" as const, content: mergedText.value } : { kind };
    await api.resolveConflict(state.activeWorktreeId, props.tab.path, resolution);
    state.bannerNotice = `已标记解决冲突：${props.tab.path}`;
    closeDiffTab(props.tab.id);
    await refreshActiveRepo();
  } catch (err) { setError(err); }
}
</script>

<template>
  <section class="conflict-pane">
    <div class="conflict-head">
      <div class="head-row">
        <span class="mono strong">{{ tab.path }}</span>
        <span class="badge op-badge">{{ tab.sides?.ongoingOp ?? "conflict" }}</span>
      </div>
      <div class="head-row">
        <button class="btn" @click="openConflictTab(tab.path)">重新读取</button>
        <button class="btn" @click="resolveWith('acceptOurs')">全部采用左侧</button>
        <button class="btn" @click="resolveWith('acceptTheirs')">全部采用右侧</button>
        <button class="btn btn-primary" @click="resolveWith('saveContent')">保存结果并标记已解决</button>
      </div>
    </div>

    <div v-if="tab.sides?.swappedByRebase" class="rebase-notice">
      提示：变基 (Rebase) 期间 Git 的 Stage 2 (Ours) 为目标基线，Stage 3 (Theirs) 为正在重放的本地提交。上方已按真实角色标注。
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
.conflict-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-canvas); }
.conflict-head { padding: 6px 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; }
.head-row { display: flex; align-items: center; gap: 6px; }
.op-badge { background: var(--status-deleted-bg); color: var(--status-deleted); }
.rebase-notice { padding: 6px 10px; background: var(--bg-surface-alt); border-bottom: 1px solid var(--border-subtle); color: var(--status-untracked); font-size: 12px; }
.conflict-body { flex: 1; display: flex; flex-direction: column; min-height: 0; }
.three-columns { flex: 1; display: grid; grid-template-columns: 1fr 1fr 1fr; min-height: 0; border-bottom: 1px solid var(--border-strong); }
.side-col { display: flex; flex-direction: column; min-width: 0; border-right: 1px solid var(--border-subtle); }
.side-col:last-child { border-right: none; }
.side-title { padding: 4px 8px; background: var(--bg-surface-alt); border-bottom: 1px solid var(--border-subtle); font-size: 11.5px; font-weight: 600; color: var(--text-strong); }
.side-code { flex: 1; margin: 0; padding: 8px; overflow: auto; white-space: pre; font-size: 12px; user-select: text; }
.result-section { height: 42%; display: flex; flex-direction: column; min-height: 140px; }
.result-editor { flex: 1; width: 100%; border: none; padding: 8px; background: var(--bg-input); color: var(--text-strong); resize: none; font-size: 12px; user-select: text; }
.result-editor:focus { outline: none; }
</style>
