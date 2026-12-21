<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { authPrompt, cancelGitAuth, submitGitAuth } from "../api/authPrompt";
import type { AccountProfileView } from "../api/types";
import { t } from "../i18n/index";
import { accountsState, loadAccountProfiles } from "../stores/accounts";
import { state } from "../stores/state";
import Icons from "./Icons.vue";
import UiDialog from "./ui/UiDialog.vue";

const usernameInput = ref<HTMLInputElement | null>(null);
const passwordInput = ref<HTMLInputElement | null>(null);
const password = ref("");
const showPassword = ref(false);
const isSsh = computed(() => authPrompt.method === "ssh");
const isGitHubHost = computed(() => authPrompt.host === "github.com" || authPrompt.host.endsWith(".github.com"));

const matchingProfiles = computed(() =>
  accountsState.profiles.filter((p) => p.host.toLowerCase() === authPrompt.host.toLowerCase()),
);

const targetDisplay = computed(() =>
  authPrompt.repoPath ? `${authPrompt.host}/${authPrompt.repoPath}` : authPrompt.host,
);

watch(
  () => authPrompt.open,
  async (open) => {
    if (!open) return;
    password.value = "";
    showPassword.value = false;
    if (state.tauriAvailable && !accountsState.profilesLoaded) {
      void loadAccountProfiles();
    }
    await nextTick();
    if (isSsh.value) return;
    (authPrompt.username ? passwordInput.value : usernameInput.value)?.focus();
  },
);

function selectProfile(profile: AccountProfileView) {
  authPrompt.username = profile.username;
  authPrompt.profileLabel = profile.label;
  if (profile.authKind === "fine_grained_pat" || profile.authKind === "classic_pat" || profile.authKind === "password") {
    authPrompt.authKind = profile.authKind;
  }
  passwordInput.value?.focus();
}

function onSubmit() {
  if (authPrompt.busy) return;
  void submitGitAuth(password.value);
}
</script>

<template>
  <UiDialog
    :open="authPrompt.open"
    :title="isSsh ? t('auth.titleSsh') : t('auth.titleHttp')"
    :width="472"
    :z-index="140"
    @close="cancelGitAuth"
  >
    <form id="git-auth-form" class="auth-form" @submit.prevent="onSubmit">
      <div class="auth-target">
        <span class="auth-badge">{{ isSsh ? "SSH" : authPrompt.protocol.toUpperCase() }}</span>
        <span class="auth-host mono" :title="targetDisplay">{{ targetDisplay }}</span>
      </div>

      <p class="auth-message">{{ authPrompt.message || t("auth.defaultMessage") }}</p>

      <template v-if="isSsh">
        <div class="auth-hint">
          <div>{{ t("auth.sshHintTitle") }}</div>
          <ul>
            <li>{{ t("auth.sshHintItem1") }}</li>
            <li>{{ t("auth.sshHintItem2") }}</li>
            <li>{{ t("auth.sshHintItem3") }}</li>
          </ul>
        </div>
      </template>

      <template v-else>
        <div v-if="matchingProfiles.length > 0" class="profile-chips">
          <span class="chips-label">{{ t("auth.selectExistingProfile") }}</span>
          <button
            v-for="p in matchingProfiles"
            :key="p.id"
            type="button"
            class="profile-chip"
            :class="{ active: authPrompt.username === p.username }"
            :disabled="authPrompt.busy"
            @click="selectProfile(p)"
          >
            <Icons name="user" :size="11" />
            <span>{{ p.label }}</span>
            <span class="muted mono">({{ p.username }})</span>
          </button>
        </div>

        <div class="auth-security-tip">
          <Icons name="shield" :size="14" class="tip-icon" />
          <div>
            <strong>{{ t("auth.tipTitle") }}</strong>
            <span>{{ isGitHubHost ? t("auth.tipGithub") : t("auth.tipGeneric") }}</span>
          </div>
        </div>

        <div class="two-col">
          <label class="field">
            <span>{{ t("auth.username") }}</span>
            <input
              ref="usernameInput"
              v-model="authPrompt.username"
              class="input"
              type="text"
              autocomplete="username"
              :placeholder="t('auth.usernamePlaceholder')"
              :disabled="authPrompt.busy"
            />
          </label>
          <label class="field">
            <span>{{ t("auth.authKind") }}</span>
            <select v-model="authPrompt.authKind" class="input" :disabled="authPrompt.busy">
              <option value="fine_grained_pat">{{ t("auth.kindFinePat") }}</option>
              <option value="classic_pat">{{ t("auth.kindClassicPat") }}</option>
              <option value="password">{{ t("auth.kindPassword") }}</option>
            </select>
          </label>
        </div>

        <label class="field">
          <span>{{ t("auth.secretLabel") }}</span>
          <div class="password-row">
            <input
              ref="passwordInput"
              v-model="password"
              class="input"
              :type="showPassword ? 'text' : 'password'"
              autocomplete="current-password"
              :placeholder="t('auth.secretPlaceholder')"
              :disabled="authPrompt.busy"
            />
            <button
              type="button"
              class="icon-btn"
              :class="{ active: showPassword }"
              :aria-label="showPassword ? t('auth.hideSecret') : t('auth.showSecret')"
              :title="showPassword ? t('auth.hideSecret') : t('auth.showSecret')"
              @click="showPassword = !showPassword"
            >
              <Icons name="eye" :size="14" />
            </button>
          </div>
        </label>

        <label class="inline-check auth-remember">
          <input v-model="authPrompt.remember" type="checkbox" :disabled="authPrompt.busy" />
          <span>{{ t("auth.remember") }}</span>
        </label>

        <label class="inline-check auth-remember">
          <input v-model="authPrompt.saveProfile" type="checkbox" :disabled="authPrompt.busy" />
          <span>{{ t("auth.saveProfile") }}</span>
        </label>

        <label v-if="authPrompt.saveProfile" class="field">
          <span>{{ t("auth.profileLabel") }}</span>
          <input
            v-model="authPrompt.profileLabel"
            class="input"
            type="text"
            :placeholder="t('auth.profileLabelPlaceholder')"
            :disabled="authPrompt.busy"
          />
        </label>

        <p class="auth-note">{{ t("auth.securityNote") }}</p>
      </template>

      <div v-if="authPrompt.error" class="err-box" role="alert">{{ authPrompt.error }}</div>
    </form>

    <template #footer>
      <button type="button" class="btn" :disabled="authPrompt.busy" @click="cancelGitAuth">{{ t("common.cancel") }}</button>
      <button
        type="submit"
        form="git-auth-form"
        class="btn btn-primary"
        :disabled="authPrompt.busy"
      >
        {{ authPrompt.busy ? t("auth.verifying") : isSsh ? t("auth.retrySsh") : t("auth.submit") }}
      </button>
    </template>
  </UiDialog>
</template>

<style scoped>
.auth-form { display: flex; flex-direction: column; gap: 10px; }
.auth-target { display: flex; align-items: center; gap: 8px; min-width: 0; }
.auth-badge {
  height: 20px;
  padding: 0 7px;
  border-radius: 5px;
  background: var(--bg-selected-muted);
  border: 1px solid var(--tab-active-border);
  color: var(--accent-text);
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.03em;
  display: inline-flex;
  align-items: center;
  flex-shrink: 0;
}
.auth-host {
  color: var(--text-strong);
  font-size: 13px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  user-select: text;
}
.auth-message { margin: 0; color: var(--text-primary); line-height: 1.5; user-select: text; }
.auth-hint {
  padding: 9px 11px;
  border-radius: 7px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
  color: var(--text-primary);
  font-size: 12px;
  line-height: 1.55;
}
.auth-hint ul { margin: 4px 0 0; padding-left: 18px; }
.auth-hint code { font-family: var(--font-mono); color: var(--text-strong); }
.profile-chips { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; }
.chips-label { font-size: 11.5px; color: var(--text-muted); }
.profile-chip {
  height: 24px;
  padding: 0 8px;
  border-radius: 5px;
  border: 1px solid var(--border-control);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-size: 11.5px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  cursor: pointer;
}
.profile-chip:hover:not(:disabled) { background: var(--bg-hover); color: var(--text-strong); }
.profile-chip.active { background: var(--tab-active-bg); border-color: var(--tab-active-border); color: var(--text-strong); }
.auth-security-tip {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 8px 10px;
  border-radius: 7px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
  color: var(--text-primary);
  font-size: 11.5px;
  line-height: 1.5;
}
.auth-security-tip code { font-family: var(--font-mono); color: var(--text-strong); }
.tip-icon { color: var(--status-added); flex-shrink: 0; margin-top: 2px; }
.two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.password-row { display: flex; align-items: center; gap: 6px; }
.password-row .input { flex: 1; min-width: 0; }
.auth-remember { font-size: 12.5px; }
.auth-note { margin: -2px 0 0; color: var(--text-muted); font-size: 11.5px; line-height: 1.5; }
</style>
