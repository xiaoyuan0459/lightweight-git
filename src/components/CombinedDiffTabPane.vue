<script setup lang="ts">
import { ref } from "vue";
import { closeDiffTab, openDiffTab, type OpenCombinedDiffTab } from "../stores/appStore";

const props = defineProps<{ tab: OpenCombinedDiffTab }>();
const collapsedPaths = ref<Record<string, boolean>>({});
const blockRefs = ref<HTMLElement[]>([]);
const activeBlockIdx = ref(0);

function setAllCollapsed(collapsed: boolean) {
  for (const d of props.tab.diffs) collapsedPaths.value[d.path] = collapsed;
}

function stepBlock(delta: number) {
  const total = props.tab.diffs.length;
  if (total === 0) return;
  activeBlockIdx.value = Math.max(0, Math.min(total - 1, activeBlockIdx.value + delta));
  blockRefs.value[activeBlockIdx.value]?.scrollIntoView({ block: "start" });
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
      <div class="comb-row"><strong>{{ tab.title }}</strong><span class="muted">组合 Diff · {{ tab.diffs.length }} 个文件</span></div>
      <div class="comb-row">
        <button class="btn btn-ghost" @click="stepBlock(-1)">↑ 上一个文件</button>
        <button class="btn btn-ghost" @click="stepBlock(1)">↓ 下一个文件</button>
        <button class="btn btn-ghost" @click="setAllCollapsed(true)">全部折叠</button>
        <button class="btn btn-ghost" @click="setAllCollapsed(false)">全部展开</button>
        <button class="btn btn-ghost" @click="closeDiffTab(tab.id)">关闭</button>
      </div>
    </div>

    <div v-if="tab.loading" class="placeholder">加载组合差异内容中…</div>
    <div v-else-if="tab.error" class="placeholder error">{{ tab.error }}</div>
    <div v-else-if="tab.diffs.length === 0" class="placeholder">没有可展示的文件差异</div>

    <div v-else class="comb-scroll">
      <div v-if="tab.truncatedTargetCount && tab.truncatedTargetCount > 0" class="guard-note">
        已达到组合 Diff 上限（仅展示前 100 个文件，另有 {{ tab.truncatedTargetCount }} 个文件未加载）
      </div>
      <div v-for="(diff, dIdx) in tab.diffs" :key="diff.path" :ref="(el) => { if (el) blockRefs[dIdx] = el as HTMLElement; }" class="file-block">
        <div class="block-header" @click="collapsedPaths[diff.path] = !collapsedPaths[diff.path]">
          <div class="comb-row">
            <span class="arrow">{{ collapsedPaths[diff.path] ? "▸" : "▾" }}</span>
            <span class="mono strong">{{ diff.path }}</span>
            <span class="badge">{{ diff.hunks.length }} 块</span>
          </div>
          <button class="btn btn-ghost" @click.stop="openSingleTarget(dIdx)">独立标签打开</button>
        </div>

        <div v-if="!collapsedPaths[diff.path]">
          <div v-if="diff.isBinary || diff.isTruncated" class="guard-note">{{ diff.isBinary ? "二进制文件" : "超大文件安全截断" }} · {{ diff.truncateReason }}</div>
          <div v-else-if="diff.hunks.length === 0" class="guard-note muted">无文本行差异</div>
          <div v-for="hunk in diff.hunks" :key="hunk.id">
            <div class="hunk-cap mono muted">{{ hunk.header }}</div>
            <table class="diff-table mono">
              <tbody>
                <tr v-for="(line, lIdx) in hunk.lines" :key="lIdx">
                  <td class="ln">{{ line.oldLine ?? "" }}</td>
                  <td class="ln">{{ line.newLine ?? "" }}</td>
                  <td class="prefix">{{ line.kind === "add" ? "+" : line.kind === "delete" ? "-" : " " }}</td>
                  <td class="code" :class="`code-${line.kind}`">{{ line.text }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.combined-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-canvas); min-width: 0; }
.comb-head { display: flex; align-items: center; justify-content: space-between; padding: 6px 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); gap: 8px; flex-wrap: wrap; }
.comb-row { display: flex; align-items: center; gap: 8px; }
.comb-scroll { flex: 1; overflow: auto; user-select: text; }
.file-block { border-bottom: 1px solid var(--border-strong); }
.block-header { position: sticky; top: 0; z-index: 2; display: flex; align-items: center; justify-content: space-between; padding: 5px 10px; background: var(--bg-surface); border-bottom: 1px solid var(--border-subtle); cursor: pointer; }
.block-header:hover { background: var(--bg-hover); }
.arrow { width: 14px; color: var(--text-muted); }
.hunk-cap { padding: 3px 10px; background: var(--bg-surface-alt); border-bottom: 1px solid var(--border-subtle); }
.guard-note { padding: 10px 14px; color: var(--status-untracked); }
</style>
