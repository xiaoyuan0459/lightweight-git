<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import { pickFile, saveFile } from "../api/tauri";
import type { AccountProfileView, AuthKind, CredentialStorageMode, SaveAccountProfileInput } from "../api/types";
import { promptForVaultUnlock } from "../api/vaultPrompt";
import { t } from "../i18n/index";
import {
  accountsState, changeVaultPassword, deleteAccountProfile, exportCredentialVault, importCredentialVault, initializeVault,
  loadAccountProfiles, loadRepoCredentialState, loadVaultStatus, lockVault, purgeRepoOsCredentials, resetVault,
  saveAccountProfile, setPreferredCredentialStore, setRepoUseHttpPath, switchRepoAccount, testRepoRemoteAuth, unlockVault,
  validateVaultFile,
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

type VaultPanelKind = "none" | "init" | "unlock" | "changePw" | "import" | "reset";

const vaultPanel = ref<VaultPanelKind>("none");
const vaultFormError = ref<string | null>(null);
const showVaultFormPw = ref(false);
const importLockedBanner = ref(false);

const vaultPw = reactive({
  master: "",
  confirm: "",
  current: "",
  next: "",
  nextConfirm: "",
});

const importForm = reactive({
  srcPath: "",
  srcName: "",
  importPassword: "",
  sameLocalPassword: true,
  localPassword: "",
});

const showPurgePanel = ref(false);
const purgeUsername = ref("");
const purgeIncludeHost = ref(false);

const pendingDeleteId = ref<string | null>(null);
const deletePurgeOs = ref(true);

const showForm = ref(false);
const showSecret = ref(false);
const showInlineVaultPw = ref(false);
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
  storageMode: "os_manager" as CredentialStorageMode,
  vaultPassword: "",
  vaultPasswordConfirm: "",
  wasStoredInVault: false,
  bindCurrentRepo: true,
});

const vaultStatus = computed(() => accountsState.vaultStatus);
const preferredStore = computed(() => (state.settings.preferredCredentialStore === "vault" ? "vault" : "os_manager"));
const isVaultEmpty = computed(() => Boolean(vaultStatus.value?.unlocked) && (vaultStatus.value?.entryCount ?? 0) === 0);

const formNeedsVaultInit = computed(
  () => form.authKind !== "ssh" && form.storageMode === "vault" && Boolean(vaultStatus.value) && !vaultStatus.value!.initialized,
);
const formNeedsVaultUnlock = computed(
  () =>
    form.authKind !== "ssh"
    && (form.storageMode === "vault" || form.wasStoredInVault)
    && Boolean(vaultStatus.value?.initialized)
    && !vaultStatus.value?.unlocked,
);

const repoCfg = computed(() => accountsState.repoState?.config ?? null);
const currentBoundId = computed(() => accountsState.repoState?.boundAccountId ?? "");

watch(
  () => state.activeWorktreeId,
  (wtId) => {
    if (state.tauriAvailable) {
      void loadVaultStatus();
      void loadAccountProfiles();
      if (wtId) void loadRepoCredentialState(wtId);
    }
  },
  { immediate: true },
);

function clearVaultFormFields() {
  vaultPw.master = "";
  vaultPw.confirm = "";
  vaultPw.current = "";
  vaultPw.next = "";
  vaultPw.nextConfirm = "";
  importForm.srcPath = "";
  importForm.srcName = "";
  importForm.importPassword = "";
  importForm.sameLocalPassword = true;
  importForm.localPassword = "";
  vaultFormError.value = null;
  showVaultFormPw.value = false;
}

function openVaultPanel(kind: VaultPanelKind) {
  clearVaultFormFields();
  if (kind !== "unlock") importLockedBanner.value = false;
  vaultPanel.value = kind;
}

function closeVaultPanel() {
  clearVaultFormFields();
  importLockedBanner.value = false;
  vaultPanel.value = "none";
}

async function selectDefaultStore(mode: "os_manager" | "vault") {
  if (mode === "os_manager") {
    await setPreferredCredentialStore("os_manager");
    return;
  }
  if (!vaultStatus.value?.initialized) {
    openVaultPanel("init");
    return;
  }
  await setPreferredCredentialStore("vault");
  if (!vaultStatus.value.unlocked) {
    openVaultPanel("unlock");
  }
}

async function onSubmitVaultInit() {
  vaultFormError.value = null;
  if (!vaultPw.master.trim() || vaultPw.master.length < 6) {
    vaultFormError.value = t("vault.errPasswordWeak");
    return;
  }
  if (vaultPw.master !== vaultPw.confirm) {
    vaultFormError.value = t("vault.errPasswordMismatch");
    return;
  }
  const ok = await initializeVault(vaultPw.master);
  if (ok) {
    closeVaultPanel();
  } else {
    vaultFormError.value = accountsState.vaultError;
  }
}

async function onSubmitVaultUnlock() {
  vaultFormError.value = null;
  if (!vaultPw.master) {
    vaultFormError.value = t("vault.errPasswordRequired");
    return;
  }
  const ok = await unlockVault(vaultPw.master);
  if (ok) {
    closeVaultPanel();
  } else {
    vaultFormError.value = accountsState.vaultError;
  }
}

async function onSubmitChangePassword() {
  vaultFormError.value = null;
  if (!vaultPw.current) {
    vaultFormError.value = t("vault.errCurrentPasswordRequired");
    return;
  }
  if (!vaultPw.next.trim() || vaultPw.next.length < 6) {
    vaultFormError.value = t("vault.errPasswordWeak");
    return;
  }
  if (vaultPw.next !== vaultPw.nextConfirm) {
    vaultFormError.value = t("vault.errPasswordMismatch");
    return;
  }
  const ok = await changeVaultPassword(vaultPw.current, vaultPw.next);
  if (ok) {
    closeVaultPanel();
  } else {
    vaultFormError.value = accountsState.vaultError;
  }
}

async function onExportVault() {
  if (isVaultEmpty.value) return;
  const dest = await saveFile(t("vault.exportPickerTitle"), "lightweight-git-credentials.lgvault", [
    { name: "Lightweight Git Vault", extensions: ["lgvault", "vault"] },
  ]);
  if (!dest) return;
  await exportCredentialVault(dest);
}

async function onStartImport() {
  if (!vaultStatus.value) {
    await loadVaultStatus();
    if (!vaultStatus.value) return;
  }
  const picked = await pickFile(t("vault.importPickerTitle"), [
    { name: "Lightweight Git Vault", extensions: ["lgvault", "vault", "json"] },
  ]);
  if (!picked) return;
  const valid = await validateVaultFile(picked);
  if (!valid) return;

  if (!vaultStatus.value.initialized) {
    const res = await importCredentialVault(picked, null, null);
    if (res) {
      openVaultPanel("unlock");
      if (res.locked) importLockedBanner.value = true;
    }
    return;
  }

  openVaultPanel("import");
  importForm.srcPath = picked;
  importForm.srcName = picked.split(/[/\\]/).pop() || picked;
}

async function onSubmitImport() {
  vaultFormError.value = null;
  if (!importForm.importPassword) {
    vaultFormError.value = t("vault.errImportPasswordRequired");
    return;
  }
  const localLocked = Boolean(vaultStatus.value?.initialized) && !vaultStatus.value?.unlocked;
  if (localLocked && !importForm.sameLocalPassword && !importForm.localPassword) {
    vaultFormError.value = t("vault.errLocalPasswordRequired");
    return;
  }
  const localPw = localLocked && !importForm.sameLocalPassword ? importForm.localPassword : null;
  const res = await importCredentialVault(importForm.srcPath, importForm.importPassword, localPw);
  if (res) {
    closeVaultPanel();
  } else {
    vaultFormError.value = accountsState.vaultError;
  }
}

async function onConfirmResetVault() {
  const res = await resetVault();
  if (res) closeVaultPanel();
}

async function onUnlockFromRepoCard() {
  try {
    await promptForVaultUnlock();
    if (state.tauriAvailable) {
      await Promise.all([
        loadVaultStatus(),
        loadAccountProfiles(),
        state.activeWorktreeId ? loadRepoCredentialState(state.activeWorktreeId) : Promise.resolve(null),
      ]);
    }
  } catch {
    // user cancelled unlock prompt
  }
}

function resetForm() {
  form.id = null;
  form.label = "";
  form.protocol = repoCfg.value?.protocol === "http" ? "http" : "https";
  form.host = repoCfg.value?.host || "github.com";
  form.username = "";
  form.pathScope = repoCfg.value?.repoPath || "";
  form.authKind = "fine_grained_pat";
  form.secret = "";
  form.storageMode = preferredStore.value;
  form.vaultPassword = "";
  form.vaultPasswordConfirm = "";
  form.wasStoredInVault = false;
  form.bindCurrentRepo = Boolean(state.activeWorktreeId);
  showSecret.value = false;
  showInlineVaultPw.value = false;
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
  form.storageMode = profile.storedInVault ? "vault" : profile.storedInOsManager ? "os_manager" : "session";
  form.vaultPassword = "";
  form.vaultPasswordConfirm = "";
  form.wasStoredInVault = profile.storedInVault;
  form.bindCurrentRepo = state.activeWorktreeId ? currentBoundId.value === profile.id : false;
  showSecret.value = false;
  showInlineVaultPw.value = false;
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

  const effectiveMode: CredentialStorageMode = form.authKind === "ssh" ? "session" : form.storageMode;
  if (!form.id && effectiveMode === "vault" && !form.secret) {
    formError.value = t("accounts.errSecretRequiredForVault");
    return;
  }
  if (form.authKind !== "ssh" && (effectiveMode === "vault" || form.wasStoredInVault) && !vaultStatus.value) {
    await loadVaultStatus();
    if (!vaultStatus.value) {
      formError.value = accountsState.vaultError || t("vault.loadingStatus");
      return;
    }
    if (formNeedsVaultInit.value || formNeedsVaultUnlock.value) {
      formError.value = t("vault.errPasswordRequired");
      return;
    }
  }

  let vaultPasswordPayload: string | null = null;
  if (formNeedsVaultInit.value) {
    if (!form.vaultPassword.trim() || form.vaultPassword.length < 6) {
      formError.value = t("vault.errPasswordWeak");
      return;
    }
    if (form.vaultPassword !== form.vaultPasswordConfirm) {
      formError.value = t("vault.errPasswordMismatch");
      return;
    }
    vaultPasswordPayload = form.vaultPassword;
  } else if (formNeedsVaultUnlock.value) {
    if (!form.vaultPassword) {
      formError.value = t("vault.errPasswordRequired");
      return;
    }
    vaultPasswordPayload = form.vaultPassword;
  }
  const payload: SaveAccountProfileInput = {
    id: form.id,
    label: form.label.trim(),
    protocol: form.protocol,
    host: form.host.trim(),
    username: form.username.trim(),
    pathScope: form.pathScope.trim() || null,
    authKind: form.authKind,
    secret: form.secret ? form.secret : null,
    rememberInOsManager: effectiveMode === "os_manager" ? true : effectiveMode === "session" ? false : null,
    storageMode: effectiveMode,
    vaultPassword: vaultPasswordPayload,
    bindWorktreeId: form.bindCurrentRepo && state.activeWorktreeId ? state.activeWorktreeId : null,
  };
  const saved = await saveAccountProfile(payload);
  if (saved) {
    form.secret = "";
    form.vaultPassword = "";
    form.vaultPasswordConfirm = "";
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

async function onConfirmDelete(id: string, purgeOs: boolean) {
  const ok = await deleteAccountProfile(id, purgeOs);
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
        <h4>{{ t("vault.cardTitle") }}</h4>
        <span
          class="status-tag"
          :class="vaultStatus?.unlocked ? 'ok' : 'warn'"
        >
          {{
            !vaultStatus?.initialized
              ? t("vault.statusUninitialized")
              : vaultStatus.unlocked
                ? t("vault.statusUnlocked", { count: vaultStatus.entryCount ?? 0 })
                : t("vault.statusLocked")
          }}
        </span>
      </div>

      <div class="store-toggle-row">
        <span class="kv-label">{{ t("vault.preferredStoreLabel") }}</span>
        <div class="store-toggle-group">
          <button
            type="button"
            class="mode-btn"
            :class="{ active: preferredStore === 'os_manager' }"
            :disabled="accountsState.vaultBusy"
            @click="selectDefaultStore('os_manager')"
          >
            {{ t("vault.storeOsManager") }}
          </button>
          <button
            type="button"
            class="mode-btn"
            :class="{ active: preferredStore === 'vault' }"
            :disabled="accountsState.vaultBusy"
            @click="selectDefaultStore('vault')"
          >
            <Icons :name="vaultStatus?.unlocked ? 'unlock' : 'lock'" :size="12" />
            <span>{{ t("vault.storeBuiltinVault") }}</span>
          </button>
        </div>
      </div>

      <div v-if="vaultStatus?.vaultPath" class="kv-row">
        <span class="kv-label">{{ t("vault.pathLabel") }}</span>
        <span class="mono muted" :title="vaultStatus.vaultPath">{{ vaultStatus.vaultPath }}</span>
      </div>

      <div class="btn-group">
        <button
          v-if="!vaultStatus?.initialized"
          type="button"
          class="btn btn-sm btn-primary"
          :disabled="accountsState.vaultBusy || (accountsState.vaultLoading && !vaultStatus)"
          @click="openVaultPanel('init')"
        >
          <Icons name="lock" :size="12" />
          <span>{{ t("vault.setupAction") }}</span>
        </button>
        <button
          v-else-if="!vaultStatus.unlocked"
          type="button"
          class="btn btn-sm btn-primary"
          :disabled="accountsState.vaultBusy"
          @click="openVaultPanel('unlock')"
        >
          <Icons name="unlock" :size="12" />
          <span>{{ t("vault.unlockAction") }}</span>
        </button>
        <button
          v-else
          type="button"
          class="btn btn-sm"
          :disabled="accountsState.vaultBusy"
          @click="lockVault()"
        >
          <Icons name="lock" :size="12" />
          <span>{{ t("vault.lockAction") }}</span>
        </button>

        <button
          v-if="vaultStatus?.initialized"
          type="button"
          class="btn btn-sm"
          :disabled="accountsState.vaultBusy"
          @click="openVaultPanel('changePw')"
        >
          {{ t("vault.changePwAction") }}
        </button>
        <button
          v-if="vaultStatus?.initialized"
          type="button"
          class="btn btn-sm"
          :disabled="accountsState.vaultBusy || isVaultEmpty"
          :title="isVaultEmpty ? t('vault.exportEmptyTitle') : ''"
          @click="onExportVault"
        >
          <Icons name="upload" :size="12" />
          <span>{{ t("vault.exportAction") }}</span>
        </button>
        <button
          type="button"
          class="btn btn-sm"
          :disabled="accountsState.vaultBusy || (accountsState.vaultLoading && !vaultStatus)"
          @click="onStartImport"
        >
          <Icons name="fetch" :size="12" />
          <span>{{ t("vault.importAction") }}</span>
        </button>
        <button
          v-if="vaultStatus?.initialized"
          type="button"
          class="btn btn-sm"
          :disabled="accountsState.vaultBusy"
          @click="openVaultPanel('reset')"
        >
          {{ t("vault.resetAction") }}
        </button>
      </div>

      <form v-if="vaultPanel === 'init'" class="purge-panel" @submit.prevent="onSubmitVaultInit">
        <div class="form-title">{{ t("vault.initTitle") }}</div>
        <p class="sub-hint">{{ t("vault.passwordLengthHint") }}</p>
        <div class="two-col">
          <div class="inline-input">
            <input
              v-model="vaultPw.master"
              class="input"
              :type="showVaultFormPw ? 'text' : 'password'"
              autocomplete="new-password"
              :placeholder="t('vault.newPasswordPlaceholder')"
              :disabled="accountsState.vaultBusy"
            />
            <button type="button" class="icon-btn inline-icon-btn" :aria-label="showVaultFormPw ? t('vault.hidePassword') : t('vault.showPassword')" @click="showVaultFormPw = !showVaultFormPw">
              <Icons name="eye" :size="14" />
            </button>
          </div>
          <input
            v-model="vaultPw.confirm"
            class="input"
            :type="showVaultFormPw ? 'text' : 'password'"
            autocomplete="new-password"
            :placeholder="t('vault.confirmPasswordPlaceholder')"
            :disabled="accountsState.vaultBusy"
          />
        </div>
        <div v-if="vaultFormError" class="err-box">{{ vaultFormError }}</div>
        <div class="btn-group">
          <button type="submit" class="btn btn-sm btn-primary" :disabled="accountsState.vaultBusy">{{ t("vault.setupAction") }}</button>
          <button type="button" class="btn btn-sm" :disabled="accountsState.vaultBusy" @click="closeVaultPanel">{{ t("common.cancel") }}</button>
        </div>
      </form>

      <form v-else-if="vaultPanel === 'unlock'" class="purge-panel" @submit.prevent="onSubmitVaultUnlock">
        <div class="form-title">{{ t("vault.unlockTitle") }}</div>
        <div v-if="importLockedBanner" class="ok-banner">{{ t("vault.importLockedNotice") }}</div>
        <div class="inline-input">
          <input
            v-model="vaultPw.master"
            class="input"
            :type="showVaultFormPw ? 'text' : 'password'"
            autocomplete="current-password"
            :placeholder="t('vault.masterPasswordPlaceholder')"
            :disabled="accountsState.vaultBusy"
          />
          <button type="button" class="icon-btn inline-icon-btn" :aria-label="showVaultFormPw ? t('vault.hidePassword') : t('vault.showPassword')" @click="showVaultFormPw = !showVaultFormPw">
            <Icons name="eye" :size="14" />
          </button>
        </div>
        <div v-if="vaultFormError" class="err-box">{{ vaultFormError }}</div>
        <div class="btn-group">
          <button type="submit" class="btn btn-sm btn-primary" :disabled="accountsState.vaultBusy">
            {{ accountsState.vaultBusy ? t("vault.unlocking") : t("vault.unlockAction") }}
          </button>
          <button type="button" class="btn btn-sm" :disabled="accountsState.vaultBusy" @click="closeVaultPanel">{{ t("common.cancel") }}</button>
        </div>
      </form>

      <form v-else-if="vaultPanel === 'changePw'" class="purge-panel" @submit.prevent="onSubmitChangePassword">
        <div class="form-title">{{ t("vault.changePwTitle") }}</div>
        <p class="sub-hint">{{ t("vault.passwordLengthHint") }}</p>
        <div class="inline-input">
          <input
            v-model="vaultPw.current"
            class="input"
            :type="showVaultFormPw ? 'text' : 'password'"
            autocomplete="current-password"
            :placeholder="t('vault.currentPasswordPlaceholder')"
            :disabled="accountsState.vaultBusy"
          />
          <button type="button" class="icon-btn inline-icon-btn" :aria-label="showVaultFormPw ? t('vault.hidePassword') : t('vault.showPassword')" @click="showVaultFormPw = !showVaultFormPw">
            <Icons name="eye" :size="14" />
          </button>
        </div>
        <div class="two-col">
          <input
            v-model="vaultPw.next"
            class="input"
            :type="showVaultFormPw ? 'text' : 'password'"
            autocomplete="new-password"
            :placeholder="t('vault.newPasswordPlaceholder')"
            :disabled="accountsState.vaultBusy"
          />
          <input
            v-model="vaultPw.nextConfirm"
            class="input"
            :type="showVaultFormPw ? 'text' : 'password'"
            autocomplete="new-password"
            :placeholder="t('vault.confirmPasswordPlaceholder')"
            :disabled="accountsState.vaultBusy"
          />
        </div>
        <div v-if="vaultFormError" class="err-box">{{ vaultFormError }}</div>
        <div class="btn-group">
          <button type="submit" class="btn btn-sm btn-primary" :disabled="accountsState.vaultBusy">{{ t("vault.changePwAction") }}</button>
          <button type="button" class="btn btn-sm" :disabled="accountsState.vaultBusy" @click="closeVaultPanel">{{ t("common.cancel") }}</button>
        </div>
      </form>

      <form v-else-if="vaultPanel === 'import'" class="purge-panel" @submit.prevent="onSubmitImport">
        <div class="form-title">{{ t("vault.importTitle", { name: importForm.srcName }) }}</div>
        <label class="field">
          <span>{{ t("vault.importPasswordLabel") }}</span>
          <div class="inline-input">
            <input
              v-model="importForm.importPassword"
              class="input"
              :type="showVaultFormPw ? 'text' : 'password'"
              autocomplete="current-password"
              :placeholder="t('vault.importPasswordPlaceholder')"
              :disabled="accountsState.vaultBusy"
            />
            <button type="button" class="icon-btn inline-icon-btn" :aria-label="showVaultFormPw ? t('vault.hidePassword') : t('vault.showPassword')" @click="showVaultFormPw = !showVaultFormPw">
              <Icons name="eye" :size="14" />
            </button>
          </div>
        </label>
        <template v-if="vaultStatus?.initialized && !vaultStatus.unlocked">
          <label class="inline-check">
            <input v-model="importForm.sameLocalPassword" type="checkbox" :disabled="accountsState.vaultBusy" />
            <span>{{ t("vault.importSameLocalPw") }}</span>
          </label>
          <label v-if="!importForm.sameLocalPassword" class="field">
            <span>{{ t("vault.localPasswordLabel") }}</span>
            <input
              v-model="importForm.localPassword"
              class="input"
              :type="showVaultFormPw ? 'text' : 'password'"
              autocomplete="current-password"
              :placeholder="t('vault.localPasswordPlaceholder')"
              :disabled="accountsState.vaultBusy"
            />
          </label>
        </template>
        <div v-if="vaultFormError" class="err-box">{{ vaultFormError }}</div>
        <div class="btn-group">
          <button type="submit" class="btn btn-sm btn-primary" :disabled="accountsState.vaultBusy">{{ t("vault.importConfirm") }}</button>
          <button type="button" class="btn btn-sm" :disabled="accountsState.vaultBusy" @click="closeVaultPanel">{{ t("common.cancel") }}</button>
        </div>
      </form>

      <div v-else-if="vaultPanel === 'reset'" class="purge-panel">
        <div class="purge-title">{{ t("vault.resetTitle") }}</div>
        <div class="btn-group">
          <button type="button" class="btn btn-sm btn-danger" :disabled="accountsState.vaultBusy" @click="onConfirmResetVault">
            {{ t("vault.resetConfirm") }}
          </button>
          <button type="button" class="btn btn-sm" :disabled="accountsState.vaultBusy" @click="closeVaultPanel">{{ t("common.cancel") }}</button>
        </div>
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
            <template v-else-if="accountsState.repoState.boundAccountInVault && accountsState.repoState.vaultLocked">
              <span class="muted">{{ t("accounts.sessionVaultLocked") }}</span>
              <button type="button" class="btn btn-sm" @click="onUnlockFromRepoCard">{{ t("vault.unlockAction") }}</button>
            </template>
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

        <template v-if="form.authKind !== 'ssh'">
          <div class="field">
            <label for="acct-secret">{{ form.id ? t("accounts.fieldSecretEdit") : form.storageMode === "vault" ? t("accounts.fieldSecretNewVault") : t("accounts.fieldSecretNew") }}</label>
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

          <div class="field">
            <span>{{ t("auth.storageModeLabel") }}</span>
            <div class="mode-group">
              <button
                type="button"
                class="mode-btn"
                :class="{ active: form.storageMode === 'vault' }"
                :disabled="accountsState.savingProfile"
                @click="form.storageMode = 'vault'"
              >
                <Icons name="lock" :size="12" />
                <span>{{ t("auth.storageVault") }}</span>
              </button>
              <button
                type="button"
                class="mode-btn"
                :class="{ active: form.storageMode === 'session' }"
                :disabled="accountsState.savingProfile"
                @click="form.storageMode = 'session'"
              >
                <span>{{ t("auth.storageSession") }}</span>
              </button>
              <button
                type="button"
                class="mode-btn"
                :class="{ active: form.storageMode === 'os_manager' }"
                :disabled="accountsState.savingProfile"
                @click="form.storageMode = 'os_manager'"
              >
                <span>{{ t("auth.storageOs") }}</span>
              </button>
            </div>
          </div>

          <div v-if="(form.storageMode === 'vault' || form.wasStoredInVault) && !vaultStatus" class="purge-panel">
            <p class="sub-hint">{{ t("vault.loadingStatus") }}</p>
          </div>

          <div v-else-if="formNeedsVaultInit" class="purge-panel">
            <div class="form-title">{{ t("vault.inlineInitTitle") }}</div>
            <p class="sub-hint">{{ t("vault.passwordLengthHint") }}</p>
            <div class="two-col">
              <div class="inline-input">
                <input
                  v-model="form.vaultPassword"
                  class="input"
                  :type="showInlineVaultPw ? 'text' : 'password'"
                  autocomplete="new-password"
                  :placeholder="t('vault.newPasswordPlaceholder')"
                  :disabled="accountsState.savingProfile"
                />
                <button type="button" class="icon-btn inline-icon-btn" :aria-label="showInlineVaultPw ? t('vault.hidePassword') : t('vault.showPassword')" @click="showInlineVaultPw = !showInlineVaultPw">
                  <Icons name="eye" :size="14" />
                </button>
              </div>
              <input
                v-model="form.vaultPasswordConfirm"
                class="input"
                :type="showInlineVaultPw ? 'text' : 'password'"
                autocomplete="new-password"
                :placeholder="t('vault.confirmPasswordPlaceholder')"
                :disabled="accountsState.savingProfile"
              />
            </div>
          </div>

          <div v-else-if="formNeedsVaultUnlock" class="purge-panel">
            <div class="form-title">{{ t("vault.inlineUnlockTitle") }}</div>
            <div class="inline-input">
              <input
                v-model="form.vaultPassword"
                class="input"
                :type="showInlineVaultPw ? 'text' : 'password'"
                autocomplete="current-password"
                :placeholder="t('vault.masterPasswordPlaceholder')"
                :disabled="accountsState.savingProfile"
              />
              <button type="button" class="icon-btn inline-icon-btn" :aria-label="showInlineVaultPw ? t('vault.hidePassword') : t('vault.showPassword')" @click="showInlineVaultPw = !showInlineVaultPw">
                <Icons name="eye" :size="14" />
              </button>
            </div>
          </div>
        </template>

        <div class="form-checks">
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
              <span v-if="p.storedInVault" class="pill pill-accent">{{ t("accounts.badgeVault") }}</span>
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
              @click="pendingDeleteId = pendingDeleteId === p.id ? null : p.id; deletePurgeOs = p.storedInOsManager"
            >
              {{ t("common.delete") }}
            </button>
          </div>

          <div v-if="pendingDeleteId === p.id" class="delete-confirm">
            <label v-if="p.storedInOsManager" class="inline-check">
              <input v-model="deletePurgeOs" type="checkbox" />
              <span>{{ t("accounts.deletePurgeCheck") }}</span>
            </label>
            <div class="btn-group">
              <button
                type="button"
                class="btn btn-sm btn-danger"
                :disabled="accountsState.deletingProfileId === p.id"
                @click="onConfirmDelete(p.id, p.storedInOsManager && deletePurgeOs)"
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

.store-toggle-row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 12px; }
.store-toggle-group { display: flex; align-items: center; gap: 6px; flex: 1; min-width: 240px; }
.store-toggle-group .mode-btn { flex: 1; }
.mode-group { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 6px; }
.mode-btn {
  height: 28px;
  padding: 0 9px;
  border-radius: 6px;
  border: 1px solid var(--border-control);
  background: var(--bg-window);
  color: var(--text-primary);
  font-size: 12px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  cursor: pointer;
}
.mode-btn:hover:not(:disabled) { background: var(--bg-hover); color: var(--text-strong); }
.mode-btn.active {
  background: var(--tab-active-bg);
  border-color: var(--tab-active-border);
  color: var(--text-strong);
  font-weight: 500;
}

.kv-grid { display: flex; flex-direction: column; gap: 4px; font-size: 12px; }
.kv-row { display: flex; gap: 8px; min-width: 0; font-size: 12px; }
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
.session-status { display: flex; align-items: center; gap: 7px; font-size: 11.5px; flex-wrap: wrap; }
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
.two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }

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
.profile-form .field, .purge-panel .field { min-width: 0; }
.profile-form .field > span,
.profile-form .field > label,
.purge-panel .field > span { font-size: 12px; color: var(--text-muted); line-height: 1.35; }
.profile-form .field .input, .purge-panel .field .input { width: 100%; min-width: 0; }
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
