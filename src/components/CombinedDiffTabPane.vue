<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { useVirtualizer } from "@tanstack/vue-virtual";
import type { DiffLine, DiffResult } from "../api/types";
import { closeDiffTab, openDiffTab, type OpenCombinedDiffTab } from "../stores/appStore";
import FileIcon from "./FileIcon.vue";
import Icons from "./Icons.vue";

type CombinedRow =
  | { kind: "truncation"; key: string; count: number }
  | { kind: "fileHeader"; key: string; diff: DiffResult; dIdx: number }
  | { kind: "guard"; key: string; text: string }
  | { kind: "empty"; key: string }
  | { kind: "hunkCap"; key: string; header: string }
  | { kind: "line"; key: string; line: DiffLine };

const props = defineProps<{ tab: OpenCombinedDiffTab }>();
const collapsedPaths = ref<Record<string, boolean>>({});
const combScrollRef = ref<HTMLDivElement | null>(null);
const activeBlockIdx = ref(0);

const combinedData = computed(() => {
  const rows: CombinedRow[] = [];
  const fileRowIndices: number[] = [];

  if (props.tab.truncatedTargetCount && props.tab.truncatedTargetCount > 0) {
    rows.push({ kind: "truncation", key: "comb:trunc", count: props.tab.truncatedTargetCount });
  }

  for (let dIdx = 0; dIdx < props.tab.diffs.length; dIdx += 1) {
    const diff = props.tab.diffs[dIdx];
    fileRowIndices.push(rows.length);
    rows.push({ kind: "fileHeader", key: `fh:${dIdx}:${diff.path}`, diff, dIdx });

    if (collapsedPaths.value[diff.path]) continue;
    if (diff.isBinary || diff.isTruncated) {
      rows.push({
        kind: "guard",
        key: `guard:${dIdx}:${diff.path}`,
        text: `${diff.isBinary ? "二进制文件" : "超大文件安全截断"} · ${diff.truncateReason ?? ""}`,
      });
      continue;
    }
    if (diff.hunks.length === 0) {
      rows.push({ kind: "empty", key: `empty:${dIdx}:${diff.path}` });
      continue;
    }

    for (let hIdx = 0; hIdx < diff.hunks.length; hIdx += 1) {
      const hunk = diff.hunks[hIdx];
      rows.push({ kind: "hunkCap", key: `hc:${dIdx}:${hIdx}:${hunk.id}`, header: hunk.header });
      for (let lIdx = 0; lIdx < hunk.lines.length; lIdx += 1) {
        rows.push({ kind: "line", key: `ln:${dIdx}:${hIdx}:${lIdx}`, line: hunk.lines[lIdx] });
      }
    }
  }

  return { rows, fileRowIndices };
});

const combinedRows = computed(() => combinedData.value.rows);
const fileRowIndices = computed(() => combinedData.value.fileRowIndices);

const combVirtualizer = useVirtualizer(computed(() => ({
  count: combinedRows.value.length,
  getScrollElement: () => combScrollRef.value,
  estimateSize: (i: number) => {
    const k = combinedRows.value[i]?.kind;
    if (k === "fileHeader") return 28;
    if (k === "hunkCap") return 23;
    if (k === "truncation" || k === "guard" || k === "empty") return 34;
    return 19;
  },
  overscan: 18,
  getItemKey: (i: number) => combinedRows.value[i]?.key ?? i,
})));

const measureCombinedRow = (el: unknown) => {
  if (el instanceof HTMLElement) {
    combVirtualizer.value.measureElement(el);
  }
};

watch(() => props.tab.diffs, () => {
  activeBlockIdx.value = 0;
  void nextTick(() => {
    if (combScrollRef.value) combScrollRef.value.scrollTop = 0;
    combVirtualizer.value.measure();
  });
});

watch(collapsedPaths, () => {
  void nextTick(() => combVirtualizer.value.measure());
}, { deep: true });

function setAllCollapsed(collapsed: boolean) {
  for (const d of props.tab.diffs) collapsedPaths.value[d.path] = collapsed;
}

function stepBlock(delta: number) {
  const total = fileRowIndices.value.length;
  if (total === 0) return;
  activeBlockIdx.value = Math.max(0, Math.min(total - 1, activeBlockIdx.value + delta));
  const targetRowIdx = fileRowIndices.value[activeBlockIdx.value];
  if (targetRowIdx !== undefined) combVirtualizer.value.scrollToIndex(targetRowIdx, { align: "start" });
}

function openSingleTarget(idx: number) {
  const diff = props.tab.diffs[idx];
  const target = props.tab.targets[idx];
  if (!diff || !target) return;
  void openDiffTab(diff.path.split("/").pop() ?? diff.path, target, diff.readOnly ? "commitDetail" : "changes");
}
</script>

<template>
  <section class="combined-pane">
    <div class="comb-head">
      <div class="comb-row comb-left">
        <Icons name="side-by-side" :size="14" style="flex-shrink: 0" />
        <strong class="strong path-cut" :title="tab.title">{{ tab.title }}</strong>
        <span class="badge">{{ tab.diffs.length }} 个文件</span>
      </div>
      <div class="comb-row comb-right">
        <button class="icon-btn sm" title="上一个文件" @click="stepBlock(-1)"><Icons name="arrow-up" :size="14" /></button>
        <button class="icon-btn sm" title="下一个文件" @click="stepBlock(1)"><Icons name="arrow-down" :size="14" /></button>
        <button class="icon-btn sm" title="全部展开" @click="setAllCollapsed(false)"><Icons name="expand-all" :size="14" /></button>
        <button class="icon-btn sm" title="全部折叠" @click="setAllCollapsed(true)"><Icons name="collapse-all" :size="14" /></button>
        <button class="icon-btn sm" title="关闭" @click="closeDiffTab(tab.id)"><Icons name="close" :size="14" /></button>
      </div>
    </div>

    <div v-if="tab.loading" class="placeholder">加载组合差异内容中…</div>
    <div v-else-if="tab.error" class="placeholder error">{{ tab.error }}</div>
    <div v-else-if="tab.diffs.length === 0" class="placeholder">没有可展示的文件差异</div>

    <div v-else ref="combScrollRef" class="comb-scroll">
      <div class="comb-vlist" :style="{ height: `${combVirtualizer.getTotalSize()}px` }">
        <div
          v-for="vItem in combVirtualizer.getVirtualItems()"
          :key="String(vItem.key)"
          :ref="measureCombinedRow"
          :data-index="vItem.index"
          class="comb-vrow"
          :style="{ transform: `translateY(${vItem.start}px)` }"
        >
          <template v-if="combinedRows[vItem.index]?.kind === 'truncation'">
            <div
              v-for="vrow in [combinedRows[vItem.index] as Extract<CombinedRow, { kind: 'truncation' }>]"
              :key="vrow.key"
              class="guard-note"
            >
              已达到组合差异上限（仅展示前 100 个文件，另有 {{ vrow.count }} 个文件未加载）
            </div>
          </template>

          <template v-else-if="combinedRows[vItem.index]?.kind === 'fileHeader'">
            <div
              v-for="vrow in [combinedRows[vItem.index] as Extract<CombinedRow, { kind: 'fileHeader' }>]"
              :key="vrow.key"
              class="block-header"
              :class="{ 'has-top': vrow.dIdx > 0 }"
              @click="collapsedPaths[vrow.diff.path] = !collapsedPaths[vrow.diff.path]"
            >
              <div class="comb-row comb-left">
                <Icons :name="collapsedPaths[vrow.diff.path] ? 'chevron-right' : 'chevron-down'" :size="12" class="arrow" />
                <FileIcon :path="vrow.diff.path" :size="14" style="flex-shrink: 0" />
                <span class="mono strong path-cut" :title="vrow.diff.path">{{ vrow.diff.path }}</span>
                <span class="badge">{{ vrow.diff.hunks.length }} 块</span>
              </div>
              <button class="mini-action" @click.stop="openSingleTarget(vrow.dIdx)">独立标签打开</button>
            </div>
          </template>

          <template v-else-if="combinedRows[vItem.index]?.kind === 'guard'">
            <div
              v-for="vrow in [combinedRows[vItem.index] as Extract<CombinedRow, { kind: 'guard' }>]"
              :key="vrow.key"
              class="guard-note"
            >
              {{ vrow.text }}
            </div>
          </template>

          <template v-else-if="combinedRows[vItem.index]?.kind === 'empty'">
            <div class="guard-note muted">无文本行差异</div>
          </template>

          <template v-else-if="combinedRows[vItem.index]?.kind === 'hunkCap'">
            <div
              v-for="vrow in [combinedRows[vItem.index] as Extract<CombinedRow, { kind: 'hunkCap' }>]"
              :key="vrow.key"
              class="hunk-cap mono muted"
            >
              {{ vrow.header }}
            </div>
          </template>

          <template v-else-if="combinedRows[vItem.index]?.kind === 'line'">
            <div
              v-for="vrow in [combinedRows[vItem.index] as Extract<CombinedRow, { kind: 'line' }>]"
              :key="vrow.key"
              class="comb-line-row mono"
            >
              <div class="ln">{{ vrow.line.oldLine ?? "" }}</div>
              <div class="ln">{{ vrow.line.newLine ?? "" }}</div>
              <div class="prefix">{{ vrow.line.kind === "add" ? "+" : vrow.line.kind === "delete" ? "-" : " " }}</div>
              <div class="code" :class="`code-${vrow.line.kind}`">{{ vrow.line.text }}</div>
            </div>
          </template>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.combined-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-island); min-width: 0; }
.comb-head { height: 36px; display: flex; align-items: center; justify-content: space-between; padding: 0 10px; background: var(--bg-island); border-bottom: 1px solid var(--border-subtle); gap: 8px; flex-shrink: 0; }
.comb-row { display: flex; align-items: center; gap: 6px; }
.comb-left { min-width: 0; flex: 1; overflow: hidden; }
.comb-right { flex-shrink: 0; }
.path-cut { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
.icon-btn.sm { width: 24px; height: 24px; border-radius: 5px; }
.comb-scroll { flex: 1; overflow: auto; user-select: text; position: relative; }
.comb-vlist { position: relative; width: 100%; }
.comb-vrow { position: absolute; top: 0; left: 0; width: 100%; }
.block-header { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 5px 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); cursor: pointer; }
.block-header.has-top { border-top: 1px solid var(--border-subtle); }
.block-header:hover { background: var(--bg-hover); }
.arrow { color: var(--icon-muted); flex-shrink: 0; }
.hunk-cap { padding: 3px 10px; background: var(--bg-surface-alt); border-bottom: 1px solid var(--border-subtle); }
.comb-line-row { display: grid; grid-template-columns: 46px 46px 18px minmax(0, 1fr); font-size: 12px; line-height: 1.48; }
.code { min-width: 0; user-select: text; }
.guard-note { padding: 10px 14px; color: var(--status-warning); }
</style>
