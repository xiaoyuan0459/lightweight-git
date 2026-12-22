<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { api, pickFolder } from "../api/tauri";
import type { GitHookDetail, GitHookSummary, RepoHooksOverview } from "../api/types";
import { extractMessage, pushToast, state, t } from "../stores/appStore";

let overviewSeq = 0;
let detailSeq = 0;

const overview = ref<RepoHooksOverview | null>(null);
const loadingOverview = ref(false);
const hooksPathInput = ref("");
const savingPath = ref(false);

const selectedHookName = ref<string | null>(null);
const detail = ref<GitHookDetail | null>(null);
const loadingDetail = ref(false);
const editorContent = ref("");
const enableOnSave = ref(true);
const savingHook = ref(false);
const togglingHook = ref(false);
const confirmDelete = ref(false);
const deletingHook = ref(false);

const feedback = ref<string | null>(null);
const errorText = ref<string | null>(null);

const isTrusted = computed(() => Boolean(overview.value?.trusted));
const busy = computed(() => savingPath.value || savingHook.value || togglingHook.value || deletingHook.value);
const selectedSummary = computed<GitHookSummary | null>(
  () => overview.value?.hooks.find((h) => h.name === selectedHookName.value) ?? null,
);

function sourceLabel(src: string | undefined): string {
  switch (src) {
    case "local": return t("hooks.sourceLocal");
    case "global": return t("hooks.sourceGlobal");
    case "inherited": return t("hooks.sourceInherited");
    default: return t("hooks.sourceDefault");
  }
}

function hookDescription(name: string): string {
  const known = [
    "pre-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-merge-commit",
    "pre-push",
    "pre-rebase",
    "post-checkout",
    "post-merge",
    "post-rewrite",
  ];
  if (known.includes(name)) {
    return t(`hooks.desc.${name}` as Parameters<typeof t>[0]);
  }
  return t("hooks.desc.other");
}

function builtinTemplate(name: string): string {
  switch (name) {
    case "pre-commit":
      return "#!/bin/sh\n# Run checks before commit; exit non-zero to abort.\nset -e\n";
    case "commit-msg":
      return "#!/bin/sh\n# $1 points to the temporary commit message file.\nMSG_FILE=\"$1\"\ntest -s \"$MSG_FILE\"\n";
    case "pre-push":
      return "#!/bin/sh\n# $1 = remote name, $2 = remote URL; exit non-zero to abort push.\nset -e\n";
    default:
      return `#!/bin/sh\n# Git hook: ${name}\nset -e\n`;
  }
}

async function selectHook(name: string) {
  const seq = ++detailSeq;
  selectedHookName.value = name;
  confirmDelete.value = false;
  feedback.value = null;
  errorText.value = null;
  const wtId = state.activeWorktreeId;
  if (!wtId || !state.tauriAvailable) return;
  if (overview.value?.externalUntrustedBlocked) {
    detail.value = null;
    editorContent.value = "";
    return;
  }
  loadingDetail.value = true;
  try {
    const res = await api.readRepoHook(wtId, name);
    if (seq !== detailSeq || state.activeWorktreeId !== wtId) return;
    detail.value = res;
    editorContent.value = res.exists ? res.content : "";
    enableOnSave.value = res.exists ? res.enabled : true;
  } catch (err) {
    if (seq === detailSeq) errorText.value = extractMessage(err);
  } finally {
    if (seq === detailSeq) loadingDetail.value = false;
  }
}

async function loadOverview(preferredHook?: string | null) {
  const seq = ++overviewSeq;
  feedback.value = null;
  errorText.value = null;
  const wtId = state.activeWorktreeId;
  if (!wtId || !state.tauriAvailable) {
    overview.value = null;
    selectedHookName.value = null;
    detail.value = null;
    editorContent.value = "";
    return;
  }
  loadingOverview.value = true;
  try {
    const res = await api.listRepoHooks(wtId);
    if (seq !== overviewSeq || state.activeWorktreeId !== wtId) return;
    overview.value = res;
    hooksPathInput.value = res.localHooksPath ?? "";
    const target =
      (preferredHook && res.hooks.some((h) => h.name === preferredHook) ? preferredHook : null) ??
      (selectedHookName.value && res.hooks.some((h) => h.name === selectedHookName.value) ? selectedHookName.value : null) ??
      res.hooks.find((h) => h.exists)?.name ??
      res.hooks[0]?.name ??
      null;
    if (target) {
      await selectHook(target);
    } else {
      selectedHookName.value = null;
      detail.value = null;
      editorContent.value = "";
    }
  } catch (err) {
    if (seq === overviewSeq) errorText.value = extractMessage(err);
  } finally {
    if (seq === overviewSeq) loadingOverview.value = false;
  }
}

watch(() => state.activeWorktreeId, () => {
  void loadOverview();
}, { immediate: true });

async function trustRepo() {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  errorText.value = null;
  try {
    await api.trustRepository(wtId, true);
    state.repositories = await api.listRepositories();
    await loadOverview(selectedHookName.value);
  } catch (err) {
    errorText.value = extractMessage(err);
  }
}

async function browseHooksDir() {
  const picked = await pickFolder(t("hooks.pathCardTitle"));
  if (picked) hooksPathInput.value = picked;
}

async function saveHooksPath(resetDefault = false) {
  const wtId = state.activeWorktreeId;
  if (!wtId || busy.value) return;
  savingPath.value = true;
  feedback.value = null;
  errorText.value = null;
  try {
    const res = await api.setRepoHooksPath(wtId, resetDefault ? "" : hooksPathInput.value);
    if (state.activeWorktreeId !== wtId) return;
    overview.value = res;
    hooksPathInput.value = res.localHooksPath ?? "";
    const msg = resetDefault ? t("hooks.pathResetNotice") : t("hooks.pathSavedNotice");
    feedback.value = msg;
    pushToast({ kind: "success", title: msg });
    const nextHook =
      (selectedHookName.value && res.hooks.some((h) => h.name === selectedHookName.value) ? selectedHookName.value : null) ??
      res.hooks.find((h) => h.exists)?.name ??
      res.hooks[0]?.name ??
      null;
    if (nextHook) {
      await selectHook(nextHook);
    } else {
      selectedHookName.value = null;
      detail.value = null;
      editorContent.value = "";
    }
  } catch (err) {
    const msg = extractMessage(err);
    errorText.value = msg;
    pushToast({ kind: "error", title: msg });
  } finally {
    savingPath.value = false;
  }
}

function insertTemplate() {
  if (!selectedHookName.value) return;
  editorContent.value = detail.value?.sampleContent?.trim()
    ? detail.value.sampleContent
    : builtinTemplate(selectedHookName.value);
}

async function saveHook() {
  const wtId = state.activeWorktreeId;
  const name = selectedHookName.value;
  if (!wtId || !name || busy.value) return;
  savingHook.value = true;
  feedback.value = null;
  errorText.value = null;
  try {
    const saved = await api.writeRepoHook(wtId, name, editorContent.value, enableOnSave.value);
    if (state.activeWorktreeId !== wtId) return;
    detail.value = saved;
    editorContent.value = saved.content;
    enableOnSave.value = saved.enabled;
    overview.value = await api.listRepoHooks(wtId);
    const msg = t("hooks.savedNotice", { name });
    feedback.value = msg;
    pushToast({ kind: "success", title: msg });
  } catch (err) {
    const msg = extractMessage(err);
    errorText.value = msg;
    pushToast({ kind: "error", title: msg });
  } finally {
    savingHook.value = false;
  }
}

async function toggleEnabled() {
  const wtId = state.activeWorktreeId;
  const name = selectedHookName.value;
  if (!wtId || !name || !detail.value?.exists || busy.value) return;
  togglingHook.value = true;
  feedback.value = null;
  errorText.value = null;
  const nextEnabled = !detail.value.enabled;
  try {
    await api.setRepoHookEnabled(wtId, name, nextEnabled);
    if (state.activeWorktreeId !== wtId) return;
    await loadOverview(name);
    const msg = nextEnabled ? t("hooks.enabledNotice", { name }) : t("hooks.disabledNotice", { name });
    feedback.value = msg;
    pushToast({ kind: "success", title: msg });
  } catch (err) {
    const msg = extractMessage(err);
    errorText.value = msg;
    pushToast({ kind: "error", title: msg });
  } finally {
    togglingHook.value = false;
  }
}

async function deleteHook() {
  const wtId = state.activeWorktreeId;
  const name = selectedHookName.value;
  if (!wtId || !name || busy.value) return;
  deletingHook.value = true;
  feedback.value = null;
  errorText.value = null;
  try {
    await api.deleteRepoHook(wtId, name);
    if (state.activeWorktreeId !== wtId) return;
    confirmDelete.value = false;
    await loadOverview(name);
    const msg = t("hooks.deletedNotice", { name });
    feedback.value = msg;
    pushToast({ kind: "success", title: msg });
  } catch (err) {
    const msg = extractMessage(err);
    errorText.value = msg;
    pushToast({ kind: "error", title: msg });
  } finally {
    deletingHook.value = false;
  }
}
</script>

<template>
  <div class="hooks-root">
    <div class="hooks-head">
      <h4>{{ t("hooks.title") }}</h4>
      <button v-if="state.activeWorktreeId" type="button" class="btn btn-sm" :disabled="loadingOverview || busy" @click="loadOverview(selectedHookName)">
        {{ t("common.refresh") }}
      </button>
    </div>

    <div v-if="!state.activeWorktreeId" class="muted">{{ t("hooks.noRepo") }}</div>
    <div v-else-if="loadingOverview && !overview" class="muted">{{ t("hooks.loading") }}</div>
    <template v-else-if="overview">
      <div v-if="!isTrusted || overview.externalUntrustedBlocked" class="trust-box">
        <span>{{ t("hooks.untrustedWarn") }}</span>
        <button type="button" class="btn btn-sm btn-primary" @click="trustRepo">{{ t("hooks.trustBtn") }}</button>
      </div>

      <div class="hooks-card">
        <div class="path-head">
          <strong>{{ t("hooks.pathCardTitle") }}</strong>
          <span class="pill" :class="overview.hooksPathSource === 'local' ? 'pill-accent' : ''">{{ sourceLabel(overview.hooksPathSource) }}</span>
          <span v-if="overview.insideWorktree" class="pill pill-ok">{{ t("hooks.trackedBadge") }}</span>
        </div>
        <div class="resolved-line mono">
          <span class="muted">{{ t("hooks.resolvedDirLabel") }}：</span>
          <span>{{ overview.resolvedHooksDir }}</span>
        </div>
        <div class="path-row">
          <input
            v-model="hooksPathInput"
            class="input mono path-input"
            type="text"
            :disabled="!isTrusted || busy"
            :placeholder="t('hooks.pathInputPlaceholder')"
          />
          <button type="button" class="btn btn-sm" :disabled="!isTrusted || busy" @click="browseHooksDir">{{ t("hooks.browseBtn") }}</button>
          <button type="button" class="btn btn-sm btn-primary" :disabled="!isTrusted || busy" @click="saveHooksPath(false)">{{ t("hooks.savePathBtn") }}</button>
          <button
            type="button"
            class="btn btn-sm"
            :disabled="!isTrusted || busy || !overview.localHooksPath"
            @click="saveHooksPath(true)"
          >
            {{ t("hooks.resetPathBtn") }}
          </button>
        </div>
      </div>

      <div class="hooks-layout">
        <div class="hooks-list">
          <div class="list-title">{{ t("hooks.listHeader") }}</div>
          <button
            v-for="item in overview.hooks"
            :key="item.name"
            type="button"
            class="hook-item"
            :class="{ active: selectedHookName === item.name }"
            @click="selectHook(item.name)"
          >
            <span class="hook-dot" :class="!item.exists ? 'dot-missing' : item.enabled ? 'dot-on' : 'dot-off'" />
            <span class="hook-name mono">{{ item.name }}</span>
            <span class="hook-state">
              {{ !item.exists ? t("hooks.statusMissing") : item.enabled ? t("hooks.statusEnabled") : t("hooks.statusDisabled") }}
            </span>
          </button>
        </div>

        <div class="hook-detail">
          <template v-if="selectedHookName">
            <div class="detail-head">
              <div class="detail-title-row">
                <strong class="mono">{{ selectedHookName }}</strong>
                <span v-if="selectedSummary" class="pill" :class="!selectedSummary.exists ? '' : selectedSummary.enabled ? 'pill-ok' : 'pill-warn'">
                  {{ !selectedSummary.exists ? t("hooks.statusMissing") : selectedSummary.enabled ? t("hooks.statusEnabled") : t("hooks.statusDisabled") }}
                </span>
                <span v-if="detail?.hasSample" class="pill">{{ t("hooks.hasSample") }}</span>
              </div>
              <div class="muted detail-desc">{{ hookDescription(selectedHookName) }}</div>
            </div>

            <div class="detail-actions">
              <button
                v-if="detail?.exists"
                type="button"
                class="btn btn-sm"
                :disabled="!isTrusted || busy"
                @click="toggleEnabled"
              >
                {{ detail.enabled ? t("hooks.disableBtn") : t("hooks.enableBtn") }}
              </button>
              <button type="button" class="btn btn-sm" :disabled="!isTrusted || busy" @click="insertTemplate">
                {{ t("hooks.insertTemplateBtn") }}
              </button>
              <template v-if="detail?.exists">
                <button
                  v-if="!confirmDelete"
                  type="button"
                  class="btn btn-sm danger-mini"
                  :disabled="!isTrusted || busy"
                  @click="confirmDelete = true"
                >
                  {{ t("hooks.deleteBtn") }}
                </button>
                <template v-else>
                  <button type="button" class="btn btn-sm btn-danger" :disabled="!isTrusted || busy" @click="deleteHook">
                    {{ t("hooks.confirmDeleteBtn") }}
                  </button>
                  <button type="button" class="btn btn-sm" :disabled="busy" @click="confirmDelete = false">
                    {{ t("common.cancel") }}
                  </button>
                </template>
              </template>
            </div>

            <div v-if="loadingDetail" class="muted">{{ t("hooks.loadingDetail") }}</div>
            <textarea
              v-else
              v-model="editorContent"
              class="input mono hook-editor"
              spellcheck="false"
              :disabled="!isTrusted || busy"
              :placeholder="t('hooks.editorPlaceholder')"
            />

            <div class="muted lf-hint">{{ t("hooks.lfHint") }}</div>

            <div v-if="errorText" class="err-box">{{ errorText }}</div>
            <div v-if="feedback" class="ok-banner">{{ feedback }}</div>

            <div class="detail-foot">
              <label class="inline-check save-check">
                <input v-model="enableOnSave" type="checkbox" :disabled="!isTrusted || busy" />
                <span>{{ t("hooks.enableOnSave") }}</span>
              </label>
              <button type="button" class="btn btn-sm btn-primary" :disabled="!isTrusted || busy" @click="saveHook">
                {{ savingHook ? t("hooks.savingHook") : t("hooks.saveHookBtn") }}
              </button>
            </div>
          </template>
          <div v-else class="muted">{{ t("hooks.selectHint") }}</div>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
.hooks-root {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-height: 0;
}
.hooks-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.hooks-head h4 {
  margin: 0;
  font-size: 13.5px;
  color: var(--text-strong);
}
.hooks-card {
  padding: 10px 12px;
  border-radius: 8px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: 7px;
}
.path-head {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  font-size: 12.5px;
}
.resolved-line {
  font-size: 11.5px;
  word-break: break-all;
}
.path-row {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.path-input {
  flex: 1;
  min-width: 180px;
}
.hooks-layout {
  display: grid;
  grid-template-columns: 200px minmax(0, 1fr);
  gap: 10px;
  min-height: 300px;
}
.hooks-list {
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  background: var(--bg-surface);
  padding: 6px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  overflow-y: auto;
  max-height: 340px;
}
.list-title {
  padding: 3px 6px 5px;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--text-muted);
}
.hook-item {
  border: 1px solid transparent;
  background: transparent;
  border-radius: 5px;
  padding: 5px 7px;
  display: flex;
  align-items: center;
  gap: 6px;
  cursor: pointer;
  text-align: left;
  min-width: 0;
}
.hook-item:hover {
  background: var(--bg-hover);
}
.hook-item.active {
  background: var(--tab-active-bg);
  border-color: var(--tab-active-border);
  color: var(--text-strong);
}
.hook-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  flex-shrink: 0;
}
.dot-on { background: var(--status-added); }
.dot-off { background: var(--status-warning); }
.dot-missing { background: var(--text-secondary); opacity: 0.45; }
.hook-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11.5px;
}
.hook-state {
  font-size: 10.5px;
  color: var(--text-muted);
  flex-shrink: 0;
}
.hook-detail {
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  background: var(--bg-surface);
  padding: 10px 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}
.detail-head {
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.detail-title-row {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.detail-desc {
  font-size: 11.5px;
  line-height: 1.45;
}
.detail-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.hook-editor {
  width: 100%;
  min-height: 160px;
  font-size: 12px;
  line-height: 1.45;
  resize: vertical;
  white-space: pre;
  overflow: auto;
}
.lf-hint {
  font-size: 11px;
}
.detail-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}
.save-check {
  font-size: 11.5px;
}
.pill {
  font-size: 10.5px;
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--bg-window);
  border: 1px solid var(--border-subtle);
  color: var(--text-muted);
}
.pill-accent {
  background: var(--bg-selected-muted);
  border-color: var(--tab-active-border);
  color: var(--accent-text);
}
.pill-ok {
  color: var(--status-added);
  border-color: color-mix(in srgb, var(--status-added) 45%, transparent);
}
.pill-warn {
  color: var(--status-warning);
  border-color: color-mix(in srgb, var(--status-warning) 45%, transparent);
}
.btn-sm {
  height: 26px;
  padding: 0 9px;
  font-size: 11.5px;
}
.ok-banner {
  padding: 7px 10px;
  border-radius: 6px;
  background: var(--status-added-bg);
  color: var(--status-added);
  font-size: 12px;
}
</style>
