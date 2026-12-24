<script setup lang="ts">
import { computed, ref } from "vue";
import { DropdownMenuItem, DropdownMenuSeparator } from "reka-ui";
import { api } from "../api/tauri";
import { promptForVaultUnlock } from "../api/vaultPrompt";
import {
  accountsState, activeRepoItem, effectiveCommitMode, loadAccountProfiles, loadRepoCredentialState, loadVaultStatus, lockVault,
  openAccountsSettings, state, switchCommitMode, switchRepoAccount, testRepoRemoteAuth, t,
} from "../stores/appStore";
import Icons from "./Icons.vue";
import { formatOngoingOpShort, normalizeOngoingOp } from "../utils/gitStates";
import UiDropdown from "./ui/UiDropdown.vue";
import UiTooltip from "./ui/UiTooltip.vue";

const accountMenuOpen = ref(false);

const matchingHostProfiles = computed(() => {
  const host = accountsState.repoState?.config.host?.toLowerCase();
  if (!host) return accountsState.profiles;
  const matched = accountsState.profiles.filter((p) => p.host.toLowerCase() === host);
  return matched.length > 0 ? matched : accountsState.profiles;
});

const accountLabel = computed(() =>
  accountsState.repoState?.boundAccountLabel || accountsState.repoState?.boundUsername || t("statusbar.systemDefault"),
);

const accountDotClass = computed(() => {
  if (accountsState.repoState?.hasActiveSessionCredential) return "on";
  if (accountsState.repoState?.boundAccountId) return "warn";
  return "idle";
});

function onAccountMenuToggle(open: boolean) {
  accountMenuOpen.value = open;
  if (open && state.tauriAvailable) {
    void loadVaultStatus();
    if (!accountsState.profilesLoaded) {
      void loadAccountProfiles();
    }
  }
}

async function onUnlockVaultFromMenu() {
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

const cancelActive = () => state.activeTaskId && void api.cancelTask(state.activeTaskId);

const conflictCount = computed(() => (state.status?.entries ?? []).filter((e) => e.isConflict).length);
const ongoingBadgeText = computed(() => {
  const short = formatOngoingOpShort(state.status?.ongoingOp);
  if (!short) return "";
  return conflictCount.value > 0 ? `${short} (${conflictCount.value} 冲突)` : short;
});

function focusOngoingOpPanel() {
  if (!state.activeWorktreeId) return;
  state.viewMode = "single";
  state.leftPaneOpen = true;
  state.leftSubTab = "changes";
}

async function copyRepoPath() {
  const repoPath = activeRepoItem.value?.record.path;
  if (!repoPath) return;
  try {
    await navigator.clipboard.writeText(repoPath);
    state.bannerNotice = t("statusbar.copiedPath");
  } catch { /* clipboard unavailable */ }
}
</script>

<template>
  <footer class="statusbar">
    <div class="status-group status-left">
      <button
        v-if="activeRepoItem"
        type="button"
        class="status-widget mono path-text path-btn"
        :title="t('statusbar.pathCopyTitle', { path: activeRepoItem.record.path })"
        @click="copyRepoPath"
      >
        {{ activeRepoItem.record.path }}
      </button>
      <span v-else class="status-widget mono path-text">{{ t("statusbar.noRepo") }}</span>
      <span v-if="state.activeTaskLabel" class="task-pill">
        <span class="pulse-dot" />
        <span>{{ state.activeTaskLabel }}</span>
        <button v-if="state.activeTaskId" class="cancel-link" @click="cancelActive">{{ t("statusbar.cancelTask") }}</button>
      </span>
      <span v-if="state.staleActiveSummary" class="stale-pill">{{ t("statusbar.staleWorkspace") }}</span>
      <button
        v-if="normalizeOngoingOp(state.status?.ongoingOp) !== 'none'"
        type="button"
        class="ongoing-pill"
        title="点击打开变更面板继续、跳过或中止当前操作"
        @click="focusOngoingOpPanel"
      >
        {{ ongoingBadgeText }}
      </button>
      <span v-else-if="state.status?.detached" class="state-pill">分离 HEAD</span>
      <span v-else-if="state.status?.unborn" class="state-pill">空仓库</span>
    </div>

    <div class="status-group status-right">
      <span v-if="state.diagnostics" class="status-widget muted">
        {{ t("statusbar.diagnostics", { openCount: state.diagnostics.openRepoCount, watcherCount: state.diagnostics.activeWatcherCount }) }}
      </span>
      <UiTooltip v-if="state.activeWorktreeId" :text="t('statusbar.commitModeTooltip')" side="top">
        <button
          class="status-widget widget-btn"
          :aria-label="t('statusbar.commitModeAria')"
          @click="switchCommitMode(effectiveCommitMode === 'checkbox' ? 'stage' : 'checkbox', 'workspace')"
        >
          <span>{{ effectiveCommitMode === "checkbox" ? t("statusbar.commitModeCheckbox") : t("statusbar.commitModeStage") }}</span>
        </button>
      </UiTooltip>
      <UiDropdown
        v-if="state.activeWorktreeId"
        :open="accountMenuOpen"
        side="top"
        align="end"
        :width="268"
        :tooltip="t('statusbar.accountTooltip')"
        tooltip-side="top"
        @update:open="onAccountMenuToggle"
      >
        <template #trigger>
          <button
            type="button"
            class="status-widget widget-btn account-btn"
            :class="{ active: accountMenuOpen }"
            :aria-label="t('statusbar.accountAria')"
          >
            <span class="acct-dot" :class="accountDotClass" />
            <Icons name="user" :size="12" />
            <span class="acct-label">{{ accountsState.switchingAccount ? t("statusbar.switching") : accountLabel }}</span>
          </button>
        </template>

        <DropdownMenuItem
          v-for="p in matchingHostProfiles"
          :key="p.id"
          class="ui-menu-item"
          :class="{ active: accountsState.repoState?.boundAccountId === p.id }"
          @select="switchRepoAccount(state.activeWorktreeId!, p.id)"
        >
          <span class="menu-acct-row">
            <span>{{ p.label }}</span>
            <span class="muted mono">{{ p.username }}@{{ p.host }}</span>
          </span>
        </DropdownMenuItem>
        <DropdownMenuItem
          class="ui-menu-item"
          :class="{ active: !accountsState.repoState?.boundAccountId }"
          @select="switchRepoAccount(state.activeWorktreeId!, null)"
        >
          <span>{{ t("statusbar.useSystemDefault") }}</span>
        </DropdownMenuItem>
        <DropdownMenuSeparator class="ui-menu-sep" />
        <DropdownMenuItem
          class="ui-menu-item"
          :disabled="accountsState.testingAuth"
          @select="testRepoRemoteAuth(state.activeWorktreeId!)"
        >
          <span>{{ accountsState.testingAuth ? t("statusbar.testingAuth") : t("statusbar.testAuth") }}</span>
        </DropdownMenuItem>
        <DropdownMenuItem
          v-if="accountsState.vaultStatus?.initialized && !accountsState.vaultStatus.unlocked"
          class="ui-menu-item"
          @select="onUnlockVaultFromMenu()"
        >
          <span>{{ t("statusbar.unlockVault") }}</span>
        </DropdownMenuItem>
        <DropdownMenuItem
          v-else-if="accountsState.vaultStatus?.initialized && accountsState.vaultStatus.unlocked"
          class="ui-menu-item"
          @select="lockVault()"
        >
          <span>{{ t("statusbar.lockVault") }}</span>
        </DropdownMenuItem>
        <DropdownMenuItem class="ui-menu-item" @select="openAccountsSettings()">
          <span>{{ t("statusbar.manageAccounts") }}</span>
        </DropdownMenuItem>
      </UiDropdown>
      <span class="status-widget muted">{{ t("statusbar.lastRefresh", { label: state.lastRefreshLabel }) }}</span>
      <span v-if="state.status" class="status-widget branch-widget mono" :title="state.status.upstream ? `${state.status.branchHead} → ${state.status.upstream}` : state.status.branchHead">
        <Icons name="branch" :size="12" style="flex-shrink: 0" />
        <span class="branch-text">{{ state.status.branchHead }}<template v-if="state.status.upstream"> → {{ state.status.upstream }}</template></span>
      </span>
    </div>
  </footer>
</template>

<style scoped>
.statusbar {
  height: 26px;
  padding: 0 10px;
  background: var(--bg-window);
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
  flex-shrink: 0;
}

.status-group {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.status-left {
  flex: 1;
  min-width: 0;
  overflow: hidden;
}

.status-right {
  flex-shrink: 0;
}

.status-widget {
  height: 20px;
  padding: 0 6px;
  border-radius: 5px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--text-muted);
  white-space: nowrap;
  flex-shrink: 0;
}

.widget-btn {
  border: none;
  background: transparent;
  color: var(--text-primary);
  font-size: 11.5px;
  cursor: pointer;
  white-space: nowrap;
  flex-shrink: 0;
}

.widget-btn:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}

.path-text {
  min-width: 0;
  flex: 0 1 auto;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 420px;
}

.path-btn {
  border: none;
  background: transparent;
  cursor: pointer;
  text-align: left;
}

.path-btn:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}

.branch-widget {
  color: var(--text-primary);
  font-weight: 500;
  max-width: 240px;
  overflow: hidden;
}

.branch-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}

.task-pill {
  color: var(--accent-text);
  display: inline-flex;
  align-items: center;
  gap: 6px;
  white-space: nowrap;
  flex-shrink: 0;
}

.pulse-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--accent-text);
}

.cancel-link {
  border: none;
  background: transparent;
  color: var(--status-danger);
  cursor: pointer;
  padding: 0;
  text-decoration: underline;
  white-space: nowrap;
}

.stale-pill {
  color: var(--status-warning);
  white-space: nowrap;
  flex-shrink: 0;
}

.ongoing-pill {
  height: 18px;
  padding: 0 7px;
  border-radius: 999px;
  border: 1px solid color-mix(in srgb, var(--status-warning) 50%, transparent);
  background: color-mix(in srgb, var(--status-warning) 14%, transparent);
  color: var(--status-warning);
  font-size: 11px;
  font-weight: 500;
  white-space: nowrap;
  flex-shrink: 0;
  cursor: pointer;
}

.ongoing-pill:hover {
  background: color-mix(in srgb, var(--status-warning) 24%, transparent);
}

.state-pill {
  height: 18px;
  padding: 0 6px;
  border-radius: 999px;
  background: var(--bg-hover);
  color: var(--text-muted);
  font-size: 11px;
  white-space: nowrap;
  flex-shrink: 0;
}

.account-btn {
  max-width: 170px;
}

.account-btn.active {
  background: var(--bg-hover-strong);
  color: var(--text-strong);
}

.acct-label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.acct-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex-shrink: 0;
}

.acct-dot.on { background: var(--status-added); }
.acct-dot.warn { background: var(--status-warning); }
.acct-dot.idle { background: var(--text-secondary); }

.menu-acct-row {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}
</style>
