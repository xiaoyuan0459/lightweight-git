<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { api } from "../api/tauri";
import type { RepoUserIdentityConfig } from "../api/types";
import { activeRepoItem, extractMessage, pushToast, state, t } from "../stores/appStore";

let loadSeq = 0;

const identity = ref<RepoUserIdentityConfig | null>(null);
const loading = ref(false);
const saving = ref(false);
const feedback = ref<string | null>(null);
const errorText = ref<string | null>(null);
const nameInput = ref("");
const emailInput = ref("");

const isTrusted = computed(() => Boolean(activeRepoItem.value?.record.trusted));
const hasLocalOverride = computed(() => Boolean(identity.value?.localName || identity.value?.localEmail));

function sourceLabel(src: string | undefined): string {
  switch (src) {
    case "local": return t("identity.sourceLocal");
    case "global": return t("identity.sourceGlobal");
    case "inherited": return t("identity.sourceInherited");
    default: return t("identity.sourceUnset");
  }
}

function applyConfig(cfg: RepoUserIdentityConfig | null) {
  identity.value = cfg;
  state.repoUserIdentity = cfg;
  nameInput.value = cfg?.localName ?? "";
  emailInput.value = cfg?.localEmail ?? "";
}

async function loadIdentity() {
  const seq = ++loadSeq;
  feedback.value = null;
  errorText.value = null;
  const wtId = state.activeWorktreeId;
  if (!state.tauriAvailable || !wtId) {
    applyConfig(null);
    return;
  }
  loading.value = true;
  try {
    const cfg = await api.readRepoUserIdentity(wtId);
    if (seq !== loadSeq || state.activeWorktreeId !== wtId) return;
    applyConfig(cfg);
  } catch (err) {
    if (seq === loadSeq) errorText.value = extractMessage(err);
  } finally {
    if (seq === loadSeq) loading.value = false;
  }
}

watch(() => state.activeWorktreeId, () => {
  void loadIdentity();
}, { immediate: true });

async function trustRepo() {
  const wtId = state.activeWorktreeId;
  if (!wtId) return;
  errorText.value = null;
  try {
    await api.trustRepository(wtId, true);
    state.repositories = await api.listRepositories();
    await loadIdentity();
  } catch (err) {
    errorText.value = extractMessage(err);
  }
}

async function saveIdentity(clearOverride = false) {
  const wtId = state.activeWorktreeId;
  if (!wtId || saving.value) return;
  saving.value = true;
  feedback.value = null;
  errorText.value = null;
  try {
    const payload = clearOverride
      ? { name: "", email: "" }
      : { name: nameInput.value, email: emailInput.value };
    const updated = await api.writeRepoUserIdentity(wtId, payload);
    if (state.activeWorktreeId !== wtId) return;
    applyConfig(updated);
    const msg = clearOverride ? t("identity.clearedNotice") : t("identity.savedNotice");
    feedback.value = msg;
    pushToast({ kind: "success", title: msg });
  } catch (err) {
    const msg = extractMessage(err);
    errorText.value = msg;
    pushToast({ kind: "error", title: msg });
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <div class="identity-card">
    <div class="card-head">
      <h4>{{ t("identity.title") }}</h4>
      <button v-if="state.activeWorktreeId" type="button" class="btn btn-sm" :disabled="loading || saving" @click="loadIdentity">
        {{ t("common.refresh") }}
      </button>
    </div>

    <div v-if="!state.activeWorktreeId" class="muted">{{ t("identity.noRepo") }}</div>
    <template v-else>
      <div v-if="!isTrusted" class="trust-box">
        <span>{{ t("identity.untrustedHint") }}</span>
        <button type="button" class="btn btn-sm btn-primary" @click="trustRepo">{{ t("identity.trustBtn") }}</button>
      </div>

      <div v-if="loading && !identity" class="muted">{{ t("identity.loading") }}</div>
      <template v-else-if="identity">
        <div class="effective-box">
          <div class="eff-row">
            <span class="muted">{{ t("identity.effectiveLabel") }}：</span>
            <span class="mono strong">{{ identity.effectiveName || t("identity.unsetText") }}</span>
            <span class="source-pill" :class="`src-${identity.nameSource}`">{{ sourceLabel(identity.nameSource) }}</span>
            <span class="mono">&lt;{{ identity.effectiveEmail || t("identity.unsetText") }}&gt;</span>
            <span class="source-pill" :class="`src-${identity.emailSource}`">{{ sourceLabel(identity.emailSource) }}</span>
          </div>
          <div v-if="identity.globalName || identity.globalEmail" class="muted mono global-note">
            {{
              t("identity.globalFallback", {
                name: identity.globalName ?? t("identity.unsetText"),
                email: identity.globalEmail ?? t("identity.unsetText"),
              })
            }}
          </div>
        </div>

        <div class="form-grid">
          <label class="field">
            <span>{{ t("identity.fieldName") }}</span>
            <input
              v-model="nameInput"
              class="input"
              type="text"
              :disabled="!isTrusted || saving"
              :placeholder="t('identity.fieldNamePlaceholder', { fallback: identity.globalName || t('identity.fieldNameDefault') })"
            />
          </label>
          <label class="field">
            <span>{{ t("identity.fieldEmail") }}</span>
            <input
              v-model="emailInput"
              class="input mono"
              type="email"
              :disabled="!isTrusted || saving"
              :placeholder="t('identity.fieldEmailPlaceholder', { fallback: identity.globalEmail || t('identity.fieldEmailDefault') })"
            />
          </label>
        </div>

        <p class="muted hint-text">{{ t("identity.localHint") }}</p>

        <div v-if="errorText" class="err-box">{{ errorText }}</div>
        <div v-if="feedback" class="ok-banner">{{ feedback }}</div>

        <div class="btn-group">
          <button type="button" class="btn btn-sm btn-primary" :disabled="!isTrusted || saving" @click="saveIdentity(false)">
            {{ saving ? t("identity.saving") : t("identity.saveLocal") }}
          </button>
          <button
            type="button"
            class="btn btn-sm"
            :disabled="!isTrusted || saving || !hasLocalOverride"
            @click="saveIdentity(true)"
          >
            {{ t("identity.clearLocal") }}
          </button>
        </div>
      </template>
    </template>
  </div>
</template>

<style scoped>
.identity-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  border-radius: 8px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
}
.card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.card-head h4 {
  margin: 0;
  font-size: 13px;
  color: var(--text-strong);
}
.effective-box {
  padding: 8px 10px;
  border-radius: 6px;
  background: var(--bg-window);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.eff-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  font-size: 12px;
}
.global-note {
  font-size: 11.5px;
}
.source-pill {
  font-size: 10.5px;
  padding: 1px 6px;
  border-radius: 999px;
  border: 1px solid var(--border-control);
  color: var(--text-muted);
}
.source-pill.src-local {
  color: var(--status-added);
  border-color: color-mix(in srgb, var(--status-added) 45%, transparent);
}
.source-pill.src-global,
.source-pill.src-inherited {
  color: var(--accent-text);
  border-color: var(--tab-active-border);
}
.source-pill.src-unset {
  color: var(--status-warning);
  border-color: color-mix(in srgb, var(--status-warning) 45%, transparent);
}
.form-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 10px 12px;
}
.form-grid .field {
  min-width: 0;
}
.form-grid .field .input {
  width: 100%;
  min-width: 0;
}
.hint-text {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.45;
}
.btn-group {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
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
