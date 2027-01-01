<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from "vue";
import { closeDiffTab, type OpenBlankDiffTab } from "../stores/appStore";
import Icons from "./Icons.vue";

defineProps<{ tab: OpenBlankDiffTab }>();

const leftText = ref("");
const rightText = ref("");
defineExpose({ hasEdits: () => Boolean(leftText.value || rightText.value) });
const debouncedLeft = ref("");
const debouncedRight = ref("");
const viewMode = ref<"unified" | "split">("split");

let timer: ReturnType<typeof setTimeout> | null = null;
watch([leftText, rightText], ([l, r]) => {
  if (timer) clearTimeout(timer);
  timer = setTimeout(() => { debouncedLeft.value = l; debouncedRight.value = r; timer = null; }, 150);
});
onUnmounted(() => { if (timer) clearTimeout(timer); });

interface BlankDiffLine { kind: "context" | "add" | "delete"; oldLine: number | null; newLine: number | null; text: string; }
const MAX_LCS_LINES = 600;

function computeBlankDiff(aRaw: string, bRaw: string): { lines: BlankDiffLine[]; truncated: boolean } {
  const a = aRaw.replace(/\r\n?/g, "\n").split("\n");
  const b = bRaw.replace(/\r\n?/g, "\n").split("\n");
  let pre = 0;
  while (pre < a.length && pre < b.length && a[pre] === b[pre]) pre += 1;
  let aEnd = a.length;
  let bEnd = b.length;
  while (aEnd > pre && bEnd > pre && a[aEnd - 1] === b[bEnd - 1]) { aEnd -= 1; bEnd -= 1; }

  const out: BlankDiffLine[] = [];
  for (let i = 0; i < pre; i += 1) out.push({ kind: "context", oldLine: i + 1, newLine: i + 1, text: a[i] });

  const m = aEnd - pre;
  const n = bEnd - pre;
  let truncated = false;
  if (m > MAX_LCS_LINES || n > MAX_LCS_LINES) {
    truncated = true;
    const lim = Math.min(Math.max(m, n), MAX_LCS_LINES);
    for (let i = 0; i < lim; i += 1) {
      const la = i < m ? a[pre + i] : undefined;
      const rb = i < n ? b[pre + i] : undefined;
      if (la === rb && la !== undefined) out.push({ kind: "context", oldLine: pre + i + 1, newLine: pre + i + 1, text: la });
      else {
        if (la !== undefined) out.push({ kind: "delete", oldLine: pre + i + 1, newLine: null, text: la });
        if (rb !== undefined) out.push({ kind: "add", oldLine: null, newLine: pre + i + 1, text: rb });
      }
    }
  } else if (m > 0 || n > 0) {
    const stride = n + 1;
    const dp = new Uint32Array((m + 1) * stride);
    for (let i = m - 1; i >= 0; i -= 1) {
      const ai = a[pre + i];
      const row = i * stride;
      const next = row + stride;
      for (let j = n - 1; j >= 0; j -= 1) {
        dp[row + j] = ai === b[pre + j] ? 1 + dp[next + j + 1] : Math.max(dp[next + j], dp[row + j + 1]);
      }
    }
    let i = 0;
    let j = 0;
    while (i < m && j < n) {
      if (a[pre + i] === b[pre + j]) { out.push({ kind: "context", oldLine: pre + i + 1, newLine: pre + j + 1, text: a[pre + i] }); i += 1; j += 1; }
      else if (dp[(i + 1) * stride + j] >= dp[i * stride + j + 1]) { out.push({ kind: "delete", oldLine: pre + i + 1, newLine: null, text: a[pre + i] }); i += 1; }
      else { out.push({ kind: "add", oldLine: null, newLine: pre + j + 1, text: b[pre + j] }); j += 1; }
    }
    while (i < m) { out.push({ kind: "delete", oldLine: pre + i + 1, newLine: null, text: a[pre + i] }); i += 1; }
    while (j < n) { out.push({ kind: "add", oldLine: null, newLine: pre + j + 1, text: b[pre + j] }); j += 1; }
  }

  for (let i = aEnd, j = bEnd; i < a.length; i += 1, j += 1) {
    out.push({ kind: "context", oldLine: i + 1, newLine: j + 1, text: a[i] });
  }
  return { lines: out, truncated };
}

const diffResult = computed(() => computeBlankDiff(debouncedLeft.value, debouncedRight.value));

const splitRows = computed(() => {
  const rows: Array<{ left: BlankDiffLine | null; right: BlankDiffLine | null }> = [];
  const dels: BlankDiffLine[] = [];
  const adds: BlankDiffLine[] = [];
  const flush = () => {
    for (let i = 0, max = Math.max(dels.length, adds.length); i < max; i += 1) rows.push({ left: dels[i] ?? null, right: adds[i] ?? null });
    dels.length = 0;
    adds.length = 0;
  };
  for (const l of diffResult.value.lines) {
    if (l.kind === "delete") dels.push(l);
    else if (l.kind === "add") adds.push(l);
    else { flush(); rows.push({ left: l, right: l }); }
  }
  flush();
  return rows;
});

async function pasteTo(side: "left" | "right") {
  try {
    const clip = await navigator.clipboard.readText();
    if (side === "left") { leftText.value = clip; debouncedLeft.value = clip; }
    else { rightText.value = clip; debouncedRight.value = clip; }
  } catch { /* clipboard denied */ }
}

function swapTexts() {
  [leftText.value, rightText.value] = [rightText.value, leftText.value];
  [debouncedLeft.value, debouncedRight.value] = [leftText.value, rightText.value];
}
</script>

<template>
  <section class="blank-diff-pane">
    <div class="bd-head">
      <div class="bd-title">
        <Icons name="diff" :size="14" style="flex-shrink: 0" />
        <strong class="strong" style="white-space: nowrap">{{ tab.title }}</strong>
        <span class="muted subtitle-cut">任意两段文本 / 剪贴板即时对比</span>
      </div>
      <div class="bd-tools">
        <button class="mini-action" @click="pasteTo('left')">粘贴左侧</button>
        <button class="mini-action" @click="pasteTo('right')">粘贴右侧</button>
        <button class="icon-btn sm" title="交换左右" @click="swapTexts"><Icons name="swap" :size="14" /></button>
        <button class="icon-btn sm" :title="viewMode === 'split' ? '统一视图' : '双栏对比'" @click="viewMode = viewMode === 'split' ? 'unified' : 'split'">
          <Icons :name="viewMode === 'split' ? 'side-by-side' : 'unified'" :size="14" />
        </button>
        <button class="icon-btn sm" title="关闭" @click="closeDiffTab(tab.id)"><Icons name="close" :size="14" /></button>
      </div>
    </div>

    <div class="editors-grid">
      <textarea v-model="leftText" class="input mono editor-box" placeholder="粘贴或输入左侧基准文本…" />
      <textarea v-model="rightText" class="input mono editor-box" placeholder="粘贴或输入右侧对比文本…" />
    </div>

    <div v-if="diffResult.truncated" class="warn-strip">输入超过 {{ MAX_LCS_LINES }} 行差异区域，已自动切换为按行对照预览。</div>

    <div class="bd-result">
      <table v-if="viewMode === 'split'" class="diff-table mono">
        <tbody>
          <tr v-for="(row, idx) in splitRows" :key="idx">
            <td class="ln">{{ row.left?.oldLine ?? "" }}</td>
            <td class="code half-code" :class="row.left ? `code-${row.left.kind}` : 'code-empty'">{{ row.left?.text ?? "" }}</td>
            <td class="ln">{{ row.right?.newLine ?? "" }}</td>
            <td class="code half-code" :class="row.right ? `code-${row.right.kind}` : 'code-empty'">{{ row.right?.text ?? "" }}</td>
          </tr>
        </tbody>
      </table>
      <table v-else class="diff-table mono">
        <tbody>
          <tr v-for="(l, idx) in diffResult.lines" :key="idx">
            <td class="ln">{{ l.oldLine ?? "" }}</td>
            <td class="ln">{{ l.newLine ?? "" }}</td>
            <td class="prefix">{{ l.kind === "add" ? "+" : l.kind === "delete" ? "-" : " " }}</td>
            <td class="code" :class="`code-${l.kind}`">{{ l.text }}</td>
          </tr>
        </tbody>
      </table>
    </div>
  </section>
</template>

<style scoped>
.blank-diff-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-island); min-width: 0; }
.bd-head { height: 36px; padding: 0 10px; background: var(--bg-island); border-bottom: 1px solid var(--border-subtle); display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-shrink: 0; }
.bd-title { display: flex; align-items: center; gap: 6px; min-width: 0; flex: 1; overflow: hidden; }
.subtitle-cut { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
.bd-tools { display: flex; align-items: center; gap: 6px; flex-shrink: 0; }
.icon-btn.sm { width: 24px; height: 24px; border-radius: 5px; }
.editors-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; padding: 8px; height: 165px; border-bottom: 1px solid var(--border-subtle); background: var(--bg-surface); }
.editor-box { width: 100%; height: 100%; resize: none; font-size: 12px; }
.warn-strip { padding: 4px 10px; background: rgba(228, 173, 95, 0.1); color: var(--status-warning); border-bottom: 1px solid var(--border-subtle); }
.bd-result { flex: 1; overflow: auto; user-select: text; }
.half-code { width: calc(50% - 46px); }
</style>
