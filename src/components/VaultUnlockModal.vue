<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import { cancelVaultUnlock, submitVaultUnlock, vaultPrompt } from "../api/vaultPrompt";
import { t } from "../i18n/index";
import { loadAccountProfiles, loadRepoCredentialState, loadVaultStatus } from "../stores/accounts";
import { state } from "../stores/state";
import Icons from "./Icons.vue";
import UiDialog from "./ui/UiDialog.vue";

const passwordInput = ref<HTMLInputElement | null>(null);
const password = ref("");
const showPassword = ref(false);

watch(
  () => vaultPrompt.open,
  async (open) => {
    if (!open) {
      password.value = "";
      showPassword.value = false;
      return;
    }
    password.value = "";
    showPassword.value = false;
    await nextTick();
    passwordInput.value?.focus();
  },
);

async function onSubmit() {
  if (vaultPrompt.busy) return;
  const ok = await submitVaultUnlock(password.value);
  if (ok) {
    password.value = "";
    if (state.tauriAvailable) {
      const jobs: Promise<unknown>[] = [loadVaultStatus(), loadAccountProfiles()];
      if (state.activeWorktreeId) jobs.push(loadRepoCredentialState(state.activeWorktreeId));
      void Promise.all(jobs);
    }
  }
}

function onCancel() {
  if (vaultPrompt.busy) return;
  password.value = "";
  cancelVaultUnlock();
}
</script>

<template>
  <UiDialog
    :open="vaultPrompt.open"
    :title="t('vault.unlockModalTitle')"
    :width="420"
    :z-index="145"
    :prevent-escape="vaultPrompt.busy"
    @close="onCancel"
  >
    <form id="vault-unlock-form" class="vault-unlock-form" @submit.prevent="onSubmit">
      <div class="vault-unlock-head">
        <Icons name="lock" :size="15" class="vault-lock-icon" />
        <p class="vault-unlock-msg">{{ vaultPrompt.message || t("vault.unlockPromptDefault") }}</p>
      </div>

      <label class="field">
        <span>{{ t("vault.masterPasswordLabel") }}</span>
        <div class="password-row">
          <input
            ref="passwordInput"
            v-model="password"
            class="input"
            :type="showPassword ? 'text' : 'password'"
            autocomplete="current-password"
            :placeholder="t('vault.masterPasswordPlaceholder')"
            :disabled="vaultPrompt.busy"
          />
          <button
            type="button"
            class="icon-btn"
            :class="{ active: showPassword }"
            :aria-label="showPassword ? t('vault.hidePassword') : t('vault.showPassword')"
            :title="showPassword ? t('vault.hidePassword') : t('vault.showPassword')"
            @click="showPassword = !showPassword"
          >
            <Icons name="eye" :size="14" />
          </button>
        </div>
      </label>

      <div v-if="vaultPrompt.error" class="err-box" role="alert">{{ vaultPrompt.error }}</div>
    </form>

    <template #footer>
      <button type="button" class="btn" :disabled="vaultPrompt.busy" @click="onCancel">{{ t("common.cancel") }}</button>
      <button type="submit" form="vault-unlock-form" class="btn btn-primary" :disabled="vaultPrompt.busy">
        {{ vaultPrompt.busy ? t("vault.unlocking") : t("vault.unlockAction") }}
      </button>
    </template>
  </UiDialog>
</template>

<style scoped>
.vault-unlock-form { display: flex; flex-direction: column; gap: 10px; }
.vault-unlock-head {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 9px 10px;
  border-radius: 7px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
}
.vault-lock-icon { color: var(--status-warning); flex-shrink: 0; margin-top: 2px; }
.vault-unlock-msg { margin: 0; color: var(--text-primary); font-size: 12.5px; line-height: 1.5; }
.password-row { display: flex; align-items: center; gap: 6px; }
.password-row .input { flex: 1; min-width: 0; }
</style>
