<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { useVirtualizer } from "@tanstack/vue-virtual";
import { closeDiffTab, selectCommit, state, type OpenBlameTab } from "../stores/appStore";
import FileIcon from "./FileIcon.vue";
import Icons from "./Icons.vue";

const props = defineProps<{ tab: OpenBlameTab }>();

const blameScrollRef = ref<HTMLDivElement | null>(null);

const blameVirtualizer = useVirtualizer(computed(() => ({
  count: props.tab.lines.length,
  getScrollElement: () => blameScrollRef.value,
  estimateSize: () => 20,
  overscan: 20,
  getItemKey: (i: number) => props.tab.lines[i]?.lineNo ?? i,
})));

watch(() => props.tab.lines, () => {
  void nextTick(() => {
    if (blameScrollRef.value) blameScrollRef.value.scrollTop = 0;
    blameVirtualizer.value.measure();
  });
});

function formatDate(ts: number): string {
  if (!ts) return "";
  const d = new Date(ts * 1000);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

async function jumpToCommit(oid: string) {
  state.activeCenterTabId = "log";
  await selectCommit(oid, 0);
}
</script>

<template>
  <section class="blame-pane">
    <div class="blame-head">
      <div class="head-left">
        <FileIcon :path="tab.path" :size="15" style="flex-shrink: 0" />
        <span class="mono strong path-cut" :title="tab.path">{{ tab.path }}</span>
      </div>
      <div class="head-right">
        <span class="muted">代码追溯 (Blame) · 共 {{ tab.lines.length }} 行</span>
        <button class="icon-btn sm" title="关闭" @click="closeDiffTab(tab.id)"><Icons name="close" :size="14" /></button>
      </div>
    </div>
    <div v-if="tab.loading" class="placeholder">正在加载代码追溯 (Blame)…</div>
    <div v-else-if="tab.error" class="placeholder error">{{ tab.error }}</div>
    <div v-else ref="blameScrollRef" class="blame-scroll">
      <div class="blame-vlist" :style="{ height: `${blameVirtualizer.getTotalSize()}px` }">
        <div
          v-for="vItem in blameVirtualizer.getVirtualItems()"
          :key="String(vItem.key)"
          class="blame-vrow mono"
          :style="{ transform: `translateY(${vItem.start}px)` }"
        >
          <template v-for="line in [tab.lines[vItem.index]]" :key="vItem.key">
            <div class="b-meta" :title="line.summary">
              <button class="hash-link mono" @click="jumpToCommit(line.oid)">{{ line.shortOid }}</button>
              <span class="b-author">{{ line.author }}</span>
              <span class="muted">{{ formatDate(line.authorTime) }}</span>
            </div>
            <div class="ln">{{ line.lineNo }}</div>
            <div class="b-code">{{ line.text }}</div>
          </template>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.blame-pane { display: flex; flex-direction: column; height: 100%; background: var(--bg-island); min-width: 0; }
.blame-head { height: 36px; padding: 0 10px; background: var(--bg-island); border-bottom: 1px solid var(--border-subtle); display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-shrink: 0; }
.head-left { display: flex; align-items: center; gap: 7px; min-width: 0; flex: 1; overflow: hidden; }
.head-right { display: flex; align-items: center; gap: 7px; flex-shrink: 0; white-space: nowrap; }
.path-cut { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
.icon-btn.sm { width: 24px; height: 24px; border-radius: 5px; }
.blame-scroll { flex: 1; overflow: auto; user-select: text; position: relative; }
.blame-vlist { position: relative; min-width: 100%; }
.blame-vrow {
  position: absolute;
  top: 0;
  left: 0;
  min-width: 100%;
  width: max-content;
  height: 20px;
  line-height: 20px;
  font-size: 12px;
  display: grid;
  grid-template-columns: 250px 46px auto;
  align-items: stretch;
}
.blame-vrow:hover { background: var(--bg-hover); }
.b-meta { width: 250px; padding: 0 8px; background: var(--bg-surface); border-right: 1px solid var(--border-subtle); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.hash-link { border: none; background: transparent; color: var(--accent-text); cursor: pointer; padding: 0 6px 0 0; }
.hash-link:hover { text-decoration: underline; }
.b-author { color: var(--text-primary); margin-right: 8px; }
.b-code { padding: 0 8px; white-space: pre; }
</style>
