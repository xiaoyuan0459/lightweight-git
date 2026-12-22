<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import type { AccountProfileView, AuthKind, SaveAccountProfileInput } from "../api/types";
import { t } from "../i18n/index";
import {
  accountsState, deleteAccountProfile, loadAccountProfiles, loadRepoCredentialState,
  purgeRepoOsCredentials, saveAccountProfile, setRepoUseHttpPath, switchRepoAccount, testRepoRemoteAuth,
} from "../stores/accounts";
import { state } from "../stores/state";
import Icons from "./Icons.vue";

function authKindLabel(kind: string): string {
  switch (kind) {
    case "fine_grained_pat": return t("auth.kindFinePat");
    case "classic_pat": return t("auth.kindClassicPat");
    case "password": return t("auth.kindPassword");
    case "ssh": return t("auth.kindSsh");
    default: return kind;
  }
}

const showPurgePanel = ref(false);
const purgeUsername = ref("");
const purgeIncludeHost = ref(false);

const pendingDeleteId = ref<string | null>(null);
const deletePurgeOs = ref(true);

const showForm = ref(false);
const showSecret = ref(false);
const formError = ref<string | null>(null);

const form = reactive({
  id: null as string | null,
  label: "",
  protocol: "https",
  host: "github.com",
  username: "",
  pathScope: "",
  authKind: "fine_grained_pat" as AuthKind,
  secret: "",
  rememberInOsManager: true,
  bindCurrentRepo: true,
});

const repoCfg = computed(() => accountsState.repoState?.config ?? null);
const currentBoundId = computed(() => accountsState.repoState?.boundAccountId ?? "");

watch(
  () => state.activeWorktreeId,
  (wtId) => {
    if (state.tauriAvailable) {
      void loadAccountProfiles();
      if (wtId) void loadRepoCredentialState(wtId);
    }
  },
  { immediate: true },
);

function resetForm() {
  form.id = null;
  form.label = "";
  form.protocol = repoCfg.value?.protocol === "http" ? "http" : "https";
  form.host = repoCfg.value?.host || "github.com";
  form.username = "";
  form.pathScope = repoCfg.value?.repoPath || "";
  form.authKind = "fine_grained_pat";
  form.secret = "";
  form.rememberInOsManager = true;
  form.bindCurrentRepo = Boolean(state.activeWorktreeId);
  showSecret.value = false;
  formError.value = null;
}

function openCreateForm() {
  resetForm();
  showForm.value = true;
}

function openEditForm(profile: AccountProfileView) {
  form.id = profile.id;
  form.label = profile.label;
  form.protocol = profile.protocol;
  form.host = profile.host;
  form.username = profile.username;
  form.pathScope = profile.pathScope ?? "";
  form.authKind = (profile.authKind as AuthKind) || "fine_grained_pat";
  form.secret = "";
  form.rememberInOsManager = profile.storedInOsManager;
  form.bindCurrentRepo = state.activeWorktreeId ? currentBoundId.value === profile.id : false;
  showSecret.value = false;
  formError.value = null;
  showForm.value = true;
}

function fillCurrentRepoPath() {
  if (repoCfg.value?.repoPath) {
    form.pathScope = repoCfg.value.repoPath;
  }
  if (repoCfg.value?.host) {
    form.host = repoCfg.value.host;
  }
}

async function onSubmitForm() {
  formError.value = null;
  if (!form.label.trim()) { formError.value = t("accounts.errLabelRequired"); return; }
  if (!form.host.trim()) { formError.value = t("accounts.errHostRequired"); return; }
  if (!form.username.trim()) { formError.value = t("accounts.errUsernameRequired"); return; }

  const payload: SaveAccountProfileInput = {
    id: form.id,
    label: form.label.trim(),
    protocol: form.protocol,
    host: form.host.trim(),
    username: form.username.trim(),
    pathScope: form.pathScope.trim() || null,
    authKind: form.authKind,
    secret: form.secret ? form.secret : null,
    rememberInOsManager: form.secret ? form.rememberInOsManager : null,
    bindWorktreeId: form.bindCurrentRepo && state.activeWorktreeId ? state.activeWorktreeId : null,
  };
  const saved = await saveAccountProfile(payload);
  if (saved) {
    form.secret = "";
    showForm.value = false;
  }
}

async function onSwitchSelect(event: Event) {
  if (!state.activeWorktreeId) return;
  const val = (event.target as HTMLSelectElement).value;
  await switchRepoAccount(state.activeWorktreeId, val || null);
}

async function onConfirmPurge() {
  if (!state.activeWorktreeId) return;
  const res = await purgeRepoOsCredentials(
    state.activeWorktreeId,
    purgeUsername.value.trim() || null,
    purgeIncludeHost.value,
  );
  if (res) {
    showPurgePanel.value = false;
    purgeUsername.value = "";
    purgeIncludeHost.value = false;
  }
}

async function onConfirmDelete(id: string) {
  const ok = await deleteAccountProfile(id, deletePurgeOs.value);
  if (ok) pendingDeleteId.value = null;
}
</script>

<template>
  <div class="cred-root">
    <div class="sec-banner">
      <Icons name="shield" :size="15" class="sec-icon" />
      <div class="sec-copy">
        <div class="sec-title">{{ t("accounts.bannerTitle") }}</div>
        <div class="sec-desc">{{ t("accounts.bannerDesc") }}</div>
      </div>
    </div>

    <div class="cred-card">
      <div class="card-head">
        <h4>{{ t("accounts.repoCardTitle") }}</h4>
        <button
          v-if="state.activeWorktreeId"
          type="button"
          class="btn btn-sm"
          :disabled="accountsState.repoStateLoading"
          @click="loadRepoCredentialState(state.activeWorktreeId)"
        >
          {{ accountsState.repoStateLoading ? t("accounts.refreshing") : t("accounts.refreshStatus") }}
        </button>
      </div>

      <div v-if="!state.activeWorktreeId" class="muted">{{ t("accounts.noRepo") }}</div>
      <div v-else-if="accountsState.repoStateLoading && !accountsState.repoState" class="muted">{{ t("accounts.loadingRepo") }}</div>
      <div v-else-if="accountsState.repoStateError" class="err-box">{{ accountsState.repoStateError }}</div>

      <template v-else-if="accountsState.repoState && repoCfg">
        <div class="kv-grid">
          <div class="kv-row">
            <span class="kv-label">{{ t("accounts.defaultRemote") }}</span>
            <span class="mono">{{ repoCfg.remoteName || t("accounts.noRemote") }} <template v-if="repoCfg.remoteUrl">· {{ repoCfg.remoteUrl }}</template></span>
          </div>
          <div class="kv-row">
            <span class="kv-label">{{ t("accounts.pathScope") }}</span>
            <span class="mono">{{ repoCfg.protocol }}://{{ repoCfg.host }}<template v-if="repoCfg.repoPath">/{{ repoCfg.repoPath }}</template></span>
          </div>
          <div class="kv-row">
            <span class="kv-label">{{ t("accounts.credentialHelper") }}</span>
            <span class="mono">{{ repoCfg.credentialHelpers.length ? repoCfg.credentialHelpers.join(", ") : t("accounts.noHelperDetected") }}</span>
          </div>
        </div>

        <div class="sub-block">
          <div class="sub-head">
            <span>{{ t("accounts.useHttpPathLabel", { key: `credential.${repoCfg.protocol === "http" ? "http" : "https"}://${repoCfg.host}.useHttpPath` }) }}</span>
            <span class="status-tag" :class="repoCfg.useHttpPathEffective ? 'ok' : 'warn'">
              {{ repoCfg.useHttpPathLocal === true ? t("accounts.useHttpPathLocalTrue") : repoCfg.useHttpPathLocal === false ? t("accounts.useHttpPathLocalFalse") : repoCfg.useHttpPathEffective ? t("accounts.useHttpPathGlobal") : t("accounts.useHttpPathUnset") }}
            </span>
          </div>
          <p class="sub-hint">{{ t("accounts.useHttpPathHint") }}</p>
          <div class="btn-group">
            <button
              type="button"
              class="btn btn-sm"
              :class="{ 'btn-primary': repoCfg.useHttpPathLocal !== true }"
              :disabled="accountsState.updatingHttpPath || repoCfg.useHttpPathLocal === true"
              @click="setRepoUseHttpPath(state.activeWorktreeId, true)"
            >
              {{ accountsState.updatingHttpPath ? t("accounts.writing") : t("accounts.enableUseHttpPath") }}
            </button>
            <button
              type="button"
              class="btn btn-sm"
              :disabled="accountsState.updatingHttpPath || repoCfg.useHttpPathLocal === false"
              @click="setRepoUseHttpPath(state.activeWorktreeId, false)"
            >
              {{ t("accounts.disableUseHttpPath") }}
            </button>
            <button
              v-if="repoCfg.useHttpPathLocal !== null"
              type="button"
              class="btn btn-sm"
              :disabled="accountsState.updatingHttpPath"
              @click="setRepoUseHttpPath(state.activeWorktreeId, null)"
            >
              {{ t("accounts.resetUseHttpPath") }}
            </button>
          </div>
        </div>

        <div class="sub-block">
          <div class="bind-row">
            <label class="bind-select">
              <span>{{ t("accounts.boundAccountLabel") }}</span>
              <select
                class="input"
                :value="currentBoundId"
                :disabled="accountsState.switchingAccount"
                @change="onSwitchSelect"
              >
                <option value="">{{ t("accounts.systemDefault") }}</option>
                <option v-for="p in accountsState.profiles" :key="p.id" :value="p.id">
                  {{ p.label }} ({{ p.username }}@{{ p.host }})
                </option>
              </select>
            </label>
            <button
              type="button"
              class="btn btn-sm"
              :disabled="accountsState.testingAuth"
              @click="testRepoRemoteAuth(state.activeWorktreeId)"
            >
              {{ accountsState.testingAuth ? t("accounts.testing") : t("accounts.testAuth") }}
            </button>
            <button
              type="button"
              class="btn btn-sm"
              @click="showPurgePanel = !showPurgePanel"
            >
              {{ t("accounts.purgeOld") }}
            </button>
          </div>
          <div class="session-status">
            <span class="dot" :class="accountsState.repoState.hasActiveSessionCredential ? 'on' : 'idle'" />
            <span v-if="accountsState.repoState.hasActiveSessionCredential">
              {{ t("accounts.sessionActive", { username: accountsState.repoState.activeSessionUsername ?? "" }) }}
            </span>
            <span v-else class="muted">
              {{ accountsState.repoState.boundAccountId ? t("accounts.sessionMissingForBound") : t("accounts.sessionDefault") }}
            </span>
          </div>

          <div v-if="showPurgePanel" class="purge-panel">
            <div class="purge-title">{{ t("accounts.purgeTitle") }}</div>
            <div class="purge-fields">
              <input
                v-model="purgeUsername"
                class="input"
                type="text"
                :placeholder="t('accounts.purgeUserPlaceholder')"
                :disabled="accountsState.purgingCredentials"
              />
              <label class="inline-check">
                <input v-model="purgeIncludeHost" type="checkbox" :disabled="accountsState.purgingCredentials" />
                <span>{{ t("accounts.purgeIncludeHost") }}</span>
              </label>
            </div>
            <div class="btn-group">
              <button
                type="button"
                class="btn btn-sm btn-danger"
                :disabled="accountsState.purgingCredentials"
                @click="onConfirmPurge"
              >
                {{ accountsState.purgingCredentials ? t("accounts.purging") : t("accounts.purgeConfirm") }}
              </button>
              <button type="button" class="btn btn-sm" @click="showPurgePanel = false">{{ t("common.cancel") }}</button>
            </div>
          </div>
        </div>
      </template>
    </div>

    <div class="cred-card">
      <div class="card-head">
        <h4>{{ t("accounts.profilesTitle") }}</h4>
        <button type="button" class="btn btn-sm btn-primary" @click="openCreateForm">
          <Icons name="add" :size="12" />
          <span>{{ t("accounts.addAccount") }}</span>
        </button>
      </div>

      <div v-if="accountsState.profilesError" class="err-box">{{ accountsState.profilesError }}</div>

      <div v-if="showForm" class="profile-form">
        <div class="form-title">{{ form.id ? t("accounts.editFormTitle") : t("accounts.createFormTitle") }}</div>
        <div class="form-grid">
          <label class="field">
            <span>{{ t("accounts.fieldLabel") }}</span>
            <input v-model="form.label" class="input" type="text" :placeholder="t('accounts.fieldLabelPlaceholder')" :disabled="accountsState.savingProfile" />
          </label>
          <label class="field">
            <span>{{ t("accounts.fieldKind") }}</span>
            <select v-model="form.authKind" class="input" :disabled="accountsState.savingProfile">
              <option value="fine_grained_pat">{{ t("auth.kindFinePat") }}</option>
              <option value="classic_pat">{{ t("auth.kindClassicPat") }}</option>
              <option value="password">{{ t("auth.kindPassword") }}</option>
              <option value="ssh">{{ t("auth.kindSsh") }}</option>
            </select>
          </label>
          <div class="form-row-endpoint">
            <label class="field">
              <span>{{ t("accounts.fieldProtocol") }}</span>
              <select v-model="form.protocol" class="input" :disabled="accountsState.savingProfile">
                <option value="https">https</option>
                <option value="http">http</option>
                <option value="ssh">ssh</option>
              </select>
            </label>
            <label class="field">
              <span>{{ t("accounts.fieldHost") }}</span>
              <input v-model="form.host" class="input mono" type="text" placeholder="github.com" :disabled="accountsState.savingProfile" />
            </label>
            <label class="field">
              <span>{{ t("accounts.fieldUsername") }}</span>
              <input v-model="form.username" class="input mono" type="text" :placeholder="t('accounts.fieldUsernamePlaceholder')" :disabled="accountsState.savingProfile" />
            </label>
          </div>
          <div class="field field-full">
            <label for="acct-path-scope">{{ t("accounts.fieldPathScope") }}</label>
            <div class="inline-input">
              <input id="acct-path-scope" v-model="form.pathScope" class="input mono" type="text" placeholder="owner/repo.git" :disabled="accountsState.savingProfile" />
              <button v-if="repoCfg?.repoPath" type="button" class="btn btn-sm inline-btn" @click="fillCurrentRepoPath">{{ t("accounts.fillCurrentRepo") }}</button>
            </div>
          </div>
        </div>

        <div v-if="form.authKind !== 'ssh'" class="field">
          <label for="acct-secret">{{ form.id ? t("accounts.fieldSecretEdit") : t("accounts.fieldSecretNew") }}</label>
          <div class="inline-input">
            <input
              id="acct-secret"
              v-model="form.secret"
              class="input mono"
              :type="showSecret ? 'text' : 'password'"
              :placeholder="t('accounts.fieldSecretPlaceholder')"
              :disabled="accountsState.savingProfile"
            />
            <button
              type="button"
              class="icon-btn inline-icon-btn"
              :aria-label="showSecret ? t('auth.hideSecret') : t('auth.showSecret')"
              @click="showSecret = !showSecret"
            >
              <Icons name="eye" :size="14" />
            </button>
          </div>
        </div>

        <div class="form-checks">
          <label v-if="form.secret" class="inline-check">
            <input v-model="form.rememberInOsManager" type="checkbox" :disabled="accountsState.savingProfile" />
            <span>{{ t("accounts.rememberInOs") }}</span>
          </label>
          <label v-if="state.activeWorktreeId" class="inline-check">
            <input v-model="form.bindCurrentRepo" type="checkbox" :disabled="accountsState.savingProfile" />
            <span>{{ t("accounts.bindCurrentRepo") }}</span>
          </label>
        </div>

        <div v-if="formError" class="err-box">{{ formError }}</div>
        <div class="btn-group">
          <button type="button" class="btn btn-sm btn-primary" :disabled="accountsState.savingProfile" @click="onSubmitForm">
            {{ accountsState.savingProfile ? t("accounts.saving") : t("accounts.saveProfile") }}
          </button>
          <button type="button" class="btn btn-sm" :disabled="accountsState.savingProfile" @click="showForm = false">{{ t("common.cancel") }}</button>
        </div>
      </div>

      <div v-if="accountsState.profilesLoading && accountsState.profiles.length === 0" class="muted">{{ t("accounts.loadingProfiles") }}</div>
      <div v-else-if="accountsState.profiles.length === 0 && !showForm" class="muted">{{ t("accounts.emptyProfiles") }}</div>

      <div v-else class="profile-list">
        <div v-for="p in accountsState.profiles" :key="p.id" class="profile-row" :class="{ bound: currentBoundId === p.id }">
          <div class="profile-main">
            <div class="profile-top">
              <span class="profile-name">{{ p.label }}</span>
              <span class="pill">{{ authKindLabel(p.authKind) }}</span>
              <span v-if="currentBoundId === p.id" class="pill pill-accent">{{ t("accounts.badgeCurrentRepo") }}</span>
              <span v-if="p.hasSessionSecret" class="pill pill-ok">{{ t("accounts.badgeSessionReady") }}</span>
              <span v-if="p.storedInOsManager" class="pill">{{ t("accounts.badgeOsManager") }}</span>
            </div>
            <div class="profile-meta mono">
              {{ p.username }}@{{ p.protocol }}://{{ p.host }}<template v-if="p.pathScope">/{{ p.pathScope }}</template>
            </div>
          </div>

          <div class="profile-actions">
            <button
              v-if="state.activeWorktreeId && currentBoundId !== p.id"
              type="button"
              class="btn btn-sm"
              :disabled="accountsState.switchingAccount"
              @click="switchRepoAccount(state.activeWorktreeId, p.id)"
            >
              {{ t("accounts.bindToCurrent") }}
            </button>
            <button type="button" class="btn btn-sm" @click="openEditForm(p)">{{ t("common.edit") }}</button>
            <button
              type="button"
              class="btn btn-sm"
              :disabled="accountsState.deletingProfileId === p.id"
              @click="pendingDeleteId = pendingDeleteId === p.id ? null : p.id"
            >
              {{ t("common.delete") }}
            </button>
          </div>

          <div v-if="pendingDeleteId === p.id" class="delete-confirm">
            <label class="inline-check">
              <input v-model="deletePurgeOs" type="checkbox" />
              <span>{{ t("accounts.deletePurgeCheck") }}</span>
            </label>
            <div class="btn-group">
              <button
                type="button"
                class="btn btn-sm btn-danger"
                :disabled="accountsState.deletingProfileId === p.id"
                @click="onConfirmDelete(p.id)"
              >
                {{ accountsState.deletingProfileId === p.id ? t("accounts.deleting") : t("accounts.confirmDelete") }}
              </button>
              <button type="button" class="btn btn-sm" @click="pendingDeleteId = null">{{ t("common.cancel") }}</button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.cred-root { display: flex; flex-direction: column; gap: 12px; }
.sec-banner {
  display: flex;
  gap: 9px;
  padding: 10px 12px;
  border-radius: 8px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
}
.sec-icon { color: var(--status-added); flex-shrink: 0; margin-top: 2px; }
.sec-copy { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
.sec-title { font-size: 12.5px; font-weight: 600; color: var(--text-strong); }
.sec-desc { font-size: 11.5px; color: var(--text-muted); line-height: 1.5; }
.sec-desc code { font-family: var(--font-mono); color: var(--text-primary); }

.cred-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  border-radius: 8px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
}
.card-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.card-head h4 { margin: 0; font-size: 13px; color: var(--text-strong); }

.kv-grid { display: flex; flex-direction: column; gap: 4px; font-size: 12px; }
.kv-row { display: flex; gap: 8px; min-width: 0; }
.kv-label { width: 110px; flex-shrink: 0; color: var(--text-muted); }
.kv-row .mono { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

.sub-block {
  padding-top: 8px;
  border-top: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.sub-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; font-size: 12px; font-weight: 500; flex-wrap: wrap; }
.sub-head code, .session-status code, .purge-title code, .delete-confirm code { font-family: var(--font-mono); color: var(--text-strong); }
.sub-hint { margin: 0; font-size: 11.5px; color: var(--text-muted); }

.status-tag {
  font-size: 11px;
  padding: 1px 7px;
  border-radius: 999px;
  border: 1px solid var(--border-control);
}
.status-tag.ok { color: var(--status-added); border-color: color-mix(in srgb, var(--status-added) 45%, transparent); }
.status-tag.warn { color: var(--status-warning); border-color: color-mix(in srgb, var(--status-warning) 45%, transparent); }

.bind-row { display: flex; align-items: flex-end; gap: 8px; flex-wrap: wrap; }
.bind-select { flex: 1; min-width: 210px; display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-muted); }
.session-status { display: flex; align-items: center; gap: 7px; font-size: 11.5px; }
.dot { width: 7px; height: 7px; border-radius: 50%; flex-shrink: 0; }
.dot.on { background: var(--status-added); }
.dot.idle { background: var(--status-warning); }

.purge-panel {
  padding: 10px;
  border-radius: 7px;
  background: var(--bg-window);
  border: 1px solid var(--border-control);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.purge-title { font-size: 12px; color: var(--text-strong); }
.purge-fields { display: flex; flex-direction: column; gap: 6px; }

.btn-group { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
.btn-sm { height: 26px; padding: 0 9px; font-size: 11.5px; display: inline-flex; align-items: center; gap: 4px; }

.profile-form {
  padding: 10px;
  border-radius: 7px;
  background: var(--bg-window);
  border: 1px solid var(--border-control);
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
}
.form-title { font-size: 12.5px; font-weight: 600; color: var(--text-strong); }
.form-grid { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 10px 12px; }
.form-row-endpoint {
  grid-column: 1 / -1;
  display: grid;
  grid-template-columns: 96px minmax(0, 1fr) minmax(0, 1fr);
  gap: 10px 12px;
  min-width: 0;
}
.field-full { grid-column: 1 / -1; }
.profile-form .field { min-width: 0; }
.profile-form .field > span,
.profile-form .field > label { font-size: 12px; color: var(--text-muted); line-height: 1.35; }
.profile-form .field .input { width: 100%; min-width: 0; }
.inline-input { display: flex; align-items: center; gap: 6px; min-width: 0; }
.inline-input .input { flex: 1; min-width: 0; }
.inline-input .inline-btn { height: 28px; flex-shrink: 0; }
.inline-input .inline-icon-btn {
  width: 28px;
  height: 28px;
  flex-shrink: 0;
  border: 1px solid var(--border-control);
  background: var(--bg-surface);
}
.form-checks { display: flex; flex-direction: column; gap: 5px; font-size: 12px; }

.profile-list { display: flex; flex-direction: column; gap: 7px; }
.profile-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 8px;
  padding: 9px 10px;
  border-radius: 7px;
  background: var(--bg-window);
  border: 1px solid var(--border-subtle);
}
.profile-row.bound { border-color: var(--tab-active-border); background: color-mix(in srgb, var(--tab-active-bg) 35%, var(--bg-window)); }
.profile-main { min-width: 0; display: flex; flex-direction: column; gap: 3px; }
.profile-top { display: flex; align-items: center; gap: 5px; flex-wrap: wrap; }
.profile-name { font-size: 12.5px; font-weight: 600; color: var(--text-strong); }
.profile-meta { font-size: 11.5px; color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.profile-actions { display: flex; align-items: center; gap: 5px; flex-shrink: 0; }
.pill {
  font-size: 10.5px;
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
  color: var(--text-muted);
}
.pill-accent { background: var(--bg-selected-muted); border-color: var(--tab-active-border); color: var(--accent-text); }
.pill-ok { color: var(--status-added); border-color: color-mix(in srgb, var(--status-added) 45%, transparent); }
.delete-confirm {
  grid-column: 1 / -1;
  padding-top: 8px;
  border-top: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: 12px;
}
</style>
