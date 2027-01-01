<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { api } from "../api/tauri";
import { closeDiffTab, openConflictTab, refreshActiveRepo, setError, state, type OpenConflictTab } from "../stores/appStore";
import {
  computeBlockResolutionEdit, type ConflictChoice, findActiveConflictBlockIndex,
  hasStrayConflictMarkers, parseConflictBlocks,
} from "../utils/conflictBlocks";
import { formatOngoingOpLabel } from "../utils/gitStates";
import CodeMirrorConflictEditor from "./CodeMirrorConflictEditor.vue";
import FileIcon from "./FileIcon.vue";
import Icons from "./Icons.vue";

const props = defineProps<{ tab: OpenConflictTab }>();
const mergedText = ref("");
const hadPureCrlf = ref(false);
const busy = ref(false);
const stale = ref(false);
const cursorLine = ref(1);
const fallbackBlockIdx = ref(0);
const hideReferenceSides = ref(false);
const confirmSaveWithMarkers = ref(false);
const editorRef = ref<InstanceType<typeof CodeMirrorConflictEditor> | null>(null);

defineExpose({
  focusSearch: () => editorRef.value?.openSearch(),
  hasEdits: () => busy.value || Boolean(props.tab.sides && mergedText.value !== props.tab.sides.workingContent.replace(/\r\n?/g, "\n")),
});

const isPureCrlf = (text: string) => text.includes("\r\n") && !/(?:^|[^\r])\n/.test(text);

watch(() => props.tab.sides, (sides) => {
  if (sides) {
    hadPureCrlf.value = isPureCrlf(sides.workingContent);
    mergedText.value = sides.workingContent.replace(/\r\n?/g, "\n");
    stale.value = false;
    cursorLine.value = 1;
    fallbackBlockIdx.value = 0;
    confirmSaveWithMarkers.value = false;
  }
}, { immediate: true });

watch(mergedText, () => {
  confirmSaveWithMarkers.value = false;
});

const conflictBlocks = computed(() => parseConflictBlocks(mergedText.value));
const hasRemainingMarkers = computed(() =>
  conflictBlocks.value.length > 0 || hasStrayConflictMarkers(mergedText.value),
);

const cursorBlockIdx = computed(() => findActiveConflictBlockIndex(conflictBlocks.value, cursorLine.value));

watch(conflictBlocks, (blocks) => {
  if (blocks.length === 0) fallbackBlockIdx.value = 0;
  else if (fallbackBlockIdx.value >= blocks.length) fallbackBlockIdx.value = blocks.length - 1;
});

watch(cursorBlockIdx, (idx) => {
  if (idx >= 0) fallbackBlockIdx.value = idx;
});

const activeBlockIndex = computed(() => {
  if (conflictBlocks.value.length === 0) return -1;
  if (cursorBlockIdx.value >= 0) return cursorBlockIdx.value;
  return Math.min(fallbackBlockIdx.value, conflictBlocks.value.length - 1);
});

const activeBlock = computed(() =>
  activeBlockIndex.value >= 0 ? (conflictBlocks.value[activeBlockIndex.value] ?? null) : null,
);

function jumpConflict(delta: -1 | 1) {
  const blocks = conflictBlocks.value;
  if (blocks.length === 0) return;

  let targetIdx = 0;
  const curIdx = cursorBlockIdx.value;
  if (delta > 0) {
    if (curIdx >= 0) {
      targetIdx = (curIdx + 1) % blocks.length;
    } else {
      const next = blocks.findIndex((b) => b.startLine > cursorLine.value);
      targetIdx = next >= 0 ? next : 0;
    }
  } else {
    if (curIdx >= 0) {
      targetIdx = (curIdx - 1 + blocks.length) % blocks.length;
    } else {
      let prev = -1;
      for (let i = blocks.length - 1; i >= 0; i -= 1) {
        if (blocks[i].startLine < cursorLine.value) { prev = i; break; }
      }
      targetIdx = prev >= 0 ? prev : blocks.length - 1;
    }
  }

  fallbackBlockIdx.value = targetIdx;
  editorRef.value?.scrollToLine(blocks[targetIdx].startLine);
}

function resolveActiveBlock(choice: ConflictChoice) {
  if (busy.value || stale.value) return;
  const block = activeBlock.value;
  if (!block || !editorRef.value) return;
  const edit = computeBlockResolutionEdit(mergedText.value, block, choice);
  editorRef.value.applyEdit(edit.from, edit.to, edit.insert);
}

async function resolveWith(kind: "acceptOurs" | "acceptTheirs" | "saveContent", forceWithMarkers = false) {
  const wt = state.activeWorktreeId, gen = state.viewGen, tab = props.tab;
  if (!wt || !tab.sides || tab.loading || tab.error || busy.value || stale.value) return;
  if (kind === "saveContent" && hasRemainingMarkers.value && !forceWithMarkers) {
    confirmSaveWithMarkers.value = true;
    return;
  }
  confirmSaveWithMarkers.value = false;
  busy.value = true;
  try {
    const content = hadPureCrlf.value ? mergedText.value.replace(/\n/g, "\r\n") : mergedText.value;
    const resolution = kind === "saveContent" ? { kind: "saveContent" as const, content } : { kind };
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
        <span class="badge op-badge">{{ formatOngoingOpLabel(tab.sides?.ongoingOp) || "冲突" }}</span>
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
      提示：变基 (Rebase) 期间，Git 索引阶段 2 (Ours) 对应目标基线，索引阶段 3 (Theirs) 对应正在重放的本地提交；上方已按实际角色标注。
    </div>
    <div v-if="confirmSaveWithMarkers" class="marker-warn" role="alert">
      <span>编辑区中仍存在冲突标记（<<<<<<< / ======= / >>>>>>>），确定直接写入并标记解决吗？</span>
      <div class="head-row">
        <button class="mini-action danger-mini" :disabled="busy || stale" @click="resolveWith('saveContent', true)">仍要保存并标记解决</button>
        <button class="mini-action" @click="confirmSaveWithMarkers = false">取消</button>
      </div>
    </div>

    <div v-if="tab.loading" class="placeholder">加载三方冲突内容中…</div>
    <div v-else-if="tab.error" class="placeholder error">{{ tab.error }}</div>

    <div v-else-if="tab.sides" class="conflict-body">
      <div v-if="!hideReferenceSides" class="three-columns">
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

      <div class="result-section" :class="{ expanded: hideReferenceSides }">
        <div class="result-toolbar">
          <div class="head-row toolbar-left">
            <span class="side-label">最终合并结果</span>
            <span v-if="conflictBlocks.length > 0" class="conflict-pill warn">剩余 {{ conflictBlocks.length }} 处冲突</span>
            <span v-else-if="hasRemainingMarkers" class="conflict-pill warn">存在残留冲突标记</span>
            <span v-else class="conflict-pill clean">冲突标记已清空</span>

            <template v-if="conflictBlocks.length > 0">
              <span class="muted">第 {{ activeBlockIndex + 1 }} / {{ conflictBlocks.length }} 处</span>
              <button class="mini-action" @click="jumpConflict(-1)">上一处</button>
              <button class="mini-action" @click="jumpConflict(1)">下一处</button>
              <span class="tool-sep" />
              <button class="mini-action" :disabled="busy || stale || !activeBlock" @click="resolveActiveBlock('ours')">此块采用左侧</button>
              <button class="mini-action" :disabled="busy || stale || !activeBlock" @click="resolveActiveBlock('theirs')">此块采用右侧</button>
              <button class="mini-action" :disabled="busy || stale || !activeBlock" @click="resolveActiveBlock('both')">此块保留双方</button>
              <button v-if="activeBlock?.hasBase" class="mini-action" :disabled="busy || stale" @click="resolveActiveBlock('base')">此块采用基线</button>
            </template>
          </div>
          <div class="head-row toolbar-right">
            <button class="mini-action" @click="editorRef?.openSearch()">查找</button>
            <button class="mini-action" @click="hideReferenceSides = !hideReferenceSides">{{ hideReferenceSides ? "显示三栏对比" : "最大化编辑区" }}</button>
          </div>
        </div>

        <CodeMirrorConflictEditor
          ref="editorRef"
          v-model="mergedText"
          :theme="state.settings.theme"
          :read-only="busy || stale"
          @cursor-line-change="cursorLine = $event"
        />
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
.marker-warn { padding: 6px 10px; background: var(--status-danger-bg); border-bottom: 1px solid var(--border-subtle); color: var(--status-danger); font-size: 12px; display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; }
.conflict-body { flex: 1; display: flex; flex-direction: column; min-height: 0; }
.three-columns { flex: 1; display: grid; grid-template-columns: 1fr 1fr 1fr; min-height: 0; border-bottom: 1px solid var(--border-control); }
.side-col { display: flex; flex-direction: column; min-width: 0; border-right: 1px solid var(--border-subtle); }
.side-col:last-child { border-right: none; }
.side-title { padding: 5px 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); font-size: 11.5px; font-weight: 600; color: var(--text-strong); }
.side-code { flex: 1; margin: 0; padding: 8px 10px; overflow: auto; white-space: pre; font-size: 12px; user-select: text; }
.result-section { height: 48%; display: flex; flex-direction: column; min-height: 160px; }
.result-section.expanded { height: auto; flex: 1; }
.result-toolbar { padding: 4px 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; flex-shrink: 0; }
.toolbar-left { flex-wrap: wrap; min-width: 0; }
.toolbar-right { flex-shrink: 0; }
.side-label { font-size: 11.5px; font-weight: 600; color: var(--text-strong); }
.tool-sep { width: 1px; height: 14px; background: var(--border-subtle); margin: 0 2px; flex-shrink: 0; }
.conflict-pill { font-size: 11px; padding: 1px 7px; border-radius: 999px; border: 1px solid transparent; white-space: nowrap; }
.conflict-pill.warn { background: rgba(228, 173, 95, 0.14); border-color: rgba(228, 173, 95, 0.45); color: var(--status-warning); }
.conflict-pill.clean { background: var(--status-added-bg); border-color: rgba(115, 189, 121, 0.45); color: var(--status-added); }
</style>
