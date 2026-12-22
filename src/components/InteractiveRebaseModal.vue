<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { api } from "../api/tauri";
import type { RebaseAction, RebaseTodoItem } from "../api/types";
import { extractMessage, handleGitOpResult, state } from "../stores/appStore";
import UiDialog from "./ui/UiDialog.vue";

const items = ref<RebaseTodoItem[]>([]);
const running = ref(false);
const localError = ref<string | null>(null);

watch(
  () => [state.modal.kind, state.modal.interactiveRebasePlan, state.modal.rebasePresetOverrides] as const,
  () => {
    localError.value = null;
    const plan = state.modal.interactiveRebasePlan;
    if (state.modal.kind === "interactiveRebase" && plan) {
      const overrides = state.modal.rebasePresetOverrides ?? {};
      items.value = plan.items.map((it) => {
        const action = overrides[it.oid] ?? it.action;
        return { ...it, action, newMessage: action === "reword" || action === "squash" ? it.newMessage ?? it.subject : null };
      });
    } else items.value = [];
  },
  { immediate: true },
);

const closeModal = () => { state.modal = { kind: "none" }; };

function moveItem(idx: number, delta: number) {
  const next = idx + delta;
  if (next < 0 || next >= items.value.length) return;
  const copy = [...items.value];
  const [picked] = copy.splice(idx, 1);
  copy.splice(next, 0, picked);
  items.value = copy;
}

function onActionChange(item: RebaseTodoItem, action: RebaseAction) {
  item.action = action;
  if ((action === "reword" || action === "squash") && !item.newMessage) item.newMessage = item.subject;
}

const summaryCounts = computed(() => {
  const c = { pick: 0, reword: 0, squash: 0, fixup: 0, drop: 0 };
  for (const it of items.value) c[it.action] += 1;
  return c;
});

const validationMessage = computed(() => {
  if (items.value.length === 0) return "计划列表中没有可改写的提交";
  let kept = false;
  for (const it of items.value) {
    if (it.action === "pick" || it.action === "reword") kept = true;
    else if ((it.action === "squash" || it.action === "fixup") && !kept) return "压缩 (Squash) 或修正 (Fixup) 之前必须至少保留一个提交（pick / reword）";
  }
  return kept ? null : "不能将所有提交都标记为丢弃 (Drop)";
});

async function executeRebase() {
  const plan = state.modal.interactiveRebasePlan;
  if (!state.activeWorktreeId || !plan || validationMessage.value) return;
  running.value = true;
  localError.value = null;
  try {
    const res = await api.executeInteractiveRebase(state.activeWorktreeId, plan.planId, items.value);
    closeModal();
    await handleGitOpResult(res);
  } catch (err) {
    localError.value = extractMessage(err);
  } finally { running.value = false; }
}
</script>

<template>
  <UiDialog v-if="state.modal.interactiveRebasePlan" :width="720" @close="closeModal">
    <template #title>
      交互式变基 (Interactive Rebase · 基准 <span class="mono">{{ state.modal.interactiveRebasePlan.baseShortOid }}</span>)
    </template>

    <div v-if="localError" class="err-box">{{ localError }}</div>
    <div v-if="state.modal.interactiveRebasePlan.hasMerges" class="warn-box">
      范围内包含合并提交；普通交互式变基会线性重放非合并改动，执行前请核对顺序。
    </div>

    <div class="impact-bar">
      <span>重放顺序：最旧提交在最上方（自顶向下执行）</span>
      <span class="muted">
        保留 (Pick) {{ summaryCounts.pick }} · 改写说明 (Reword) {{ summaryCounts.reword }} · 合并提交 (Squash) {{ summaryCounts.squash }} · 合并(弃说明) (Fixup) {{ summaryCounts.fixup }} · 丢弃 (Drop) {{ summaryCounts.drop }}
      </span>
    </div>

    <div class="todo-list">
      <div v-for="(item, idx) in items" :key="item.oid" class="todo-row" :class="`act-${item.action}`">
        <div class="todo-main">
          <div class="move-btns">
            <button class="mini-action" :disabled="idx === 0" title="上移" @click="moveItem(idx, -1)">↑</button>
            <button class="mini-action" :disabled="idx === items.length - 1" title="下移" @click="moveItem(idx, 1)">↓</button>
          </div>
          <select :value="item.action" class="input act-select" @change="onActionChange(item, ($event.target as HTMLSelectElement).value as RebaseAction)">
            <option value="pick">pick · 保留</option><option value="reword">reword · 改写说明</option><option value="squash">squash · 合并提交</option><option value="fixup">fixup · 合并(弃说明)</option><option value="drop">drop · 丢弃</option>
          </select>
          <span class="mono muted">{{ item.shortOid }}</span>
          <span class="todo-subject">{{ item.subject }}</span>
        </div>
        <div v-if="item.action === 'reword' || item.action === 'squash'" class="todo-msg-wrap">
          <input v-model="item.newMessage" class="input" :placeholder="item.action === 'reword' ? '新的提交说明…' : '自定义合并说明（留空则自动合并各提交说明）…'" />
        </div>
      </div>
    </div>

    <div v-if="validationMessage" class="warn-box">{{ validationMessage }}</div>

    <template #footer>
      <button class="btn" @click="closeModal">取消</button>
      <button class="btn btn-primary" :disabled="running || Boolean(validationMessage)" @click="executeRebase">{{ running ? "执行中…" : "开始交互式变基" }}</button>
    </template>
  </UiDialog>
</template>

<style scoped>
.impact-bar { display: flex; justify-content: space-between; align-items: center; flex-wrap: wrap; gap: 8px; font-size: 12px; }
.todo-list { border: 1px solid var(--border-subtle); border-radius: 7px; background: var(--bg-surface); max-height: 360px; overflow-y: auto; }
.todo-row { padding: 7px 10px; border-bottom: 1px solid var(--border-subtle); display: flex; flex-direction: column; gap: 6px; }
.todo-row.act-drop { opacity: 0.55; }
.todo-row.act-drop .todo-subject { text-decoration: line-through; }
.todo-main { display: flex; align-items: center; gap: 8px; }
.move-btns { display: flex; gap: 2px; }
.act-select { width: 136px; padding: 3px 6px; }
.todo-subject { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.todo-msg-wrap { padding-left: 48px; }
.todo-msg-wrap input { width: 100%; }
</style>
