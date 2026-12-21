<script setup lang="ts">
import { onMounted, ref, shallowRef } from "vue";
import { api } from "../api/tauri";
import type { FeedbackReport } from "../api/types";
import { state, t } from "../stores/appStore";
import Icons from "./Icons.vue";
import UiDialog from "./ui/UiDialog.vue";

const repository = "https://github.com/xiaoyuan0459/lightweight-git";
const report = shallowRef<FeedbackReport | null>(null);
const includeLog = ref(false);
const busy = ref(false);
const error = ref("");
const receipt = ref("");
const savedName = ref("");
const close = () => { state.modal = { kind: "none" }; };

async function run(action: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  error.value = receipt.value = "";
  try { await action(); }
  catch {
    error.value = t("feedback.failure");
  } finally { busy.value = false; }
}

function refresh() {
  includeLog.value = false;
  if (!state.tauriAvailable) { error.value = t("feedback.noRuntime"); return; }
  void run(async () => { report.value = await api.feedbackReport(); });
}
onMounted(refresh);

async function openLink(url: string) {
  if (state.tauriAvailable) await api.openExternalUrl(url);
  else window.open(url, "_blank", "noopener,noreferrer");
}

function submitIssue() {
  void run(async () => {
    const preview = report.value;
    const modal = state.modal;
    if (!preview) return openLink(repository + "/issues/new?template=bug_report.yml");
    if (!includeLog.value) return openLink(preview.issueUrl);
    const recent = await api.feedbackReport(preview.through);
    if (state.modal === modal) await openLink(recent.issueWithLogUrl);
  });
}

function copyReport() {
  void run(async () => {
    if (!report.value) return;
    const modal = state.modal;
    const recent = await api.feedbackReport(report.value.through);
    if (state.modal !== modal) return;
    await navigator.clipboard.writeText(recent.environment + "\n\n" + recent.log);
    receipt.value = t("feedback.copied");
  });
}

function saveLog() {
  void run(async () => {
    if (report.value) savedName.value = await api.saveFeedbackLog(report.value.through);
  });
}
</script>

<template>
  <UiDialog :title="t('feedback.title')" :description="t('feedback.intro')" :width="640" @close="close">
    <div class="line">
      <span class="strong">xiaoyuan0459 / lightweight-git</span>
      <button class="btn btn-sm" :disabled="busy" @click="run(() => openLink(repository))">
        {{ t("feedback.repo") }} ↗
      </button>
    </div>
    <p class="hint">{{ t("feedback.intro") }}</p>
    <div v-if="error" class="err-box" role="alert">{{ error }}</div>
    <div v-if="!report && busy" role="status">{{ t("common.loading") }}</div>
    <div class="line">
      <strong>{{ t("feedback.env") }}</strong>
      <button class="mini-action" :disabled="busy" @click="refresh">{{ t("feedback.refresh") }}</button>
    </div>
    <template v-if="report">
      <pre class="mono surface">{{ report.environment }}</pre>
      <div class="line">
        <strong>{{ t("feedback.trace") }}</strong>
        <span class="muted">{{ t("feedback.count", { count: report.count }) }}</span>
      </div>
      <pre class="mono surface trace">{{ report.count ? report.log : t("feedback.empty") }}</pre>
      <div v-if="report.truncated" class="muted">{{ t("feedback.clipped") }}</div>
      <div class="privacy">
        <Icons name="shield" :size="15" />
        <span>{{ t("feedback.privacy") }}</span>
      </div>
      <label class="inline-check">
        <input v-model="includeLog" type="checkbox" :disabled="busy || !report.count" />
        {{ t("feedback.include") }}
      </label>
      <div class="hint muted" role="status">
        <template v-if="receipt">{{ receipt }}</template>
        <template v-else-if="includeLog && report.included < report.count">{{ t("feedback.partial", { included: report.included }) }}</template>
        <template v-else>{{ t("feedback.notice") }}</template>
      </div>
      <div v-if="savedName" class="line" role="status">
        <span class="hint">{{ t("feedback.saved", { file: savedName }) }}</span>
        <button class="mini-action" :disabled="busy" @click="run(api.openFeedbackFolder)">{{ t("feedback.folder") }}</button>
      </div>
    </template>
    <template #footer>
      <div class="actions">
        <button class="btn" :disabled="busy || !report" @click="copyReport">{{ t("feedback.copy") }}</button>
        <button class="btn" :disabled="busy || !report" @click="saveLog">{{ t("feedback.save") }}</button>
        <button class="btn btn-primary" :disabled="busy" @click="submitIssue">{{ t("feedback.issue") }} ↗</button>
      </div>
    </template>
  </UiDialog>
</template>

<style scoped>
.line, .actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.line { justify-content: space-between; }
.hint, .privacy { font-size: 12px; line-height: 1.55; margin: 0; }
.privacy { display: flex; gap: 7px; align-items: flex-start; }
.privacy svg { color: var(--status-added); flex-shrink: 0; margin-top: 2px; }
.surface { border: 1px solid var(--border-subtle); background: var(--bg-input); padding: 9px 11px; border-radius: 6px;
  white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; font-size: 12px; line-height: 1.5; margin: 0; flex-shrink: 0; }
.trace { max-height: 156px; overflow-y: auto; }
.actions { width: 100%; }
.actions .btn-primary { margin-left: auto; }
</style>
