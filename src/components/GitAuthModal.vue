<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { authPrompt, cancelGitAuth, submitGitAuth } from "../api/authPrompt";
import Icons from "./Icons.vue";
import UiDialog from "./ui/UiDialog.vue";

const usernameInput = ref<HTMLInputElement | null>(null);
const passwordInput = ref<HTMLInputElement | null>(null);
const password = ref("");
const showPassword = ref(false);
const isSsh = computed(() => authPrompt.method === "ssh");

watch(
  () => authPrompt.open,
  async (open) => {
    if (!open) return;
    password.value = "";
    showPassword.value = false;
    await nextTick();
    if (isSsh.value) return;
    (authPrompt.username ? passwordInput.value : usernameInput.value)?.focus();
  },
);

function onSubmit() {
  if (authPrompt.busy) return;
  void submitGitAuth(password.value);
}
</script>

<template>
  <UiDialog
    :open="authPrompt.open"
    :title="isSsh ? 'SSH 认证失败' : 'Git 登录'"
    :width="440"
    :z-index="140"
    @close="cancelGitAuth"
  >
    <form id="git-auth-form" class="auth-form" @submit.prevent="onSubmit">
      <div class="auth-target">
        <span class="auth-badge">{{ isSsh ? "SSH" : authPrompt.protocol.toUpperCase() }}</span>
        <span class="auth-host mono">{{ authPrompt.host }}</span>
      </div>

      <p class="auth-message">{{ authPrompt.message || "远程仓库要求身份验证。" }}</p>

      <template v-if="isSsh">
        <div class="auth-hint">
          <div>请确认：</div>
          <ul>
            <li>本机已加载对应的 SSH 密钥（可用 <code>ssh-add -l</code> 检查）；</li>
            <li>远程地址与密钥匹配，且主机指纹已受信任；</li>
            <li>使用 HTTPS 远端时可改在此处输入用户名与访问令牌。</li>
          </ul>
        </div>
      </template>

      <template v-else>
        <label class="field">
          <span>用户名</span>
          <input
            ref="usernameInput"
            v-model="authPrompt.username"
            class="input"
            type="text"
            autocomplete="username"
            placeholder="GitHub 用户名或 oauth2 / gitlab-ci-token"
            :disabled="authPrompt.busy"
          />
        </label>
        <label class="field">
          <span>密码或访问令牌</span>
          <div class="password-row">
            <input
              ref="passwordInput"
              v-model="password"
              class="input"
              :type="showPassword ? 'text' : 'password'"
              autocomplete="current-password"
              placeholder="Personal Access Token（推荐）"
              :disabled="authPrompt.busy"
            />
            <button
              type="button"
              class="icon-btn"
              :class="{ active: showPassword }"
              :aria-label="showPassword ? '隐藏密码' : '显示密码'"
              :title="showPassword ? '隐藏密码' : '显示密码'"
              @click="showPassword = !showPassword"
            >
              <Icons name="eye" :size="14" />
            </button>
          </div>
        </label>
        <label class="inline-check auth-remember">
          <input v-model="authPrompt.remember" type="checkbox" :disabled="authPrompt.busy" />
          <span>记住凭据（交给系统 Git 凭据管理器保存）</span>
        </label>
        <p class="auth-note">凭据仅保存在当前会话内存中，不会写入仓库文件。GitHub 已停用账号密码推送，请使用 Personal Access Token。</p>
      </template>

      <div v-if="authPrompt.error" class="err-box" role="alert">{{ authPrompt.error }}</div>
    </form>

    <template #footer>
      <button type="button" class="btn" :disabled="authPrompt.busy" @click="cancelGitAuth">取消</button>
      <button
        type="submit"
        form="git-auth-form"
        class="btn btn-primary"
        :disabled="authPrompt.busy"
      >
        {{ authPrompt.busy ? "正在验证…" : isSsh ? "我已配置好，重试" : "登录并重试" }}
      </button>
    </template>
  </UiDialog>
</template>

<style scoped>
.auth-form { display: flex; flex-direction: column; gap: 11px; }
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
.password-row { display: flex; align-items: center; gap: 6px; }
.password-row .input { flex: 1; min-width: 0; }
.auth-remember { font-size: 12.5px; }
.auth-note { margin: -2px 0 0; color: var(--text-muted); font-size: 11.5px; line-height: 1.5; }
</style>
