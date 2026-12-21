import { reactive } from "vue";
import { api } from "../api/tauri";
import type { AccountProfileView, RepoCredentialState, SaveAccountProfileInput } from "../api/types";
import { t } from "../i18n/index";
import { localizeError } from "../i18n/errorMessages";
import { state } from "./state";
import { pushToast } from "./toast";

let repoStateSeq = 0;

export const accountsState = reactive({
  profiles: [] as AccountProfileView[],
  profilesLoading: false,
  profilesLoaded: false,
  profilesError: null as string | null,
  repoState: null as RepoCredentialState | null,
  repoStateLoading: false,
  repoStateError: null as string | null,
  savingProfile: false,
  deletingProfileId: null as string | null,
  switchingAccount: false,
  updatingHttpPath: false,
  testingAuth: false,
  purgingCredentials: false,
});

export function resetAccountsState(): void {
  repoStateSeq += 1;
  accountsState.profiles = [];
  accountsState.profilesLoading = false;
  accountsState.profilesLoaded = false;
  accountsState.profilesError = null;
  accountsState.repoState = null;
  accountsState.repoStateLoading = false;
  accountsState.repoStateError = null;
  accountsState.savingProfile = false;
  accountsState.deletingProfileId = null;
  accountsState.switchingAccount = false;
  accountsState.updatingHttpPath = false;
  accountsState.testingAuth = false;
  accountsState.purgingCredentials = false;
}

export async function loadAccountProfiles(): Promise<AccountProfileView[]> {
  if (!state.tauriAvailable) return accountsState.profiles;
  accountsState.profilesLoading = true;
  accountsState.profilesError = null;
  try {
    const rows = await api.listAccountProfiles();
    accountsState.profiles = Array.isArray(rows) ? rows : [];
    accountsState.profilesLoaded = true;
    return accountsState.profiles;
  } catch (err) {
    accountsState.profilesError = localizeError(err);
    return accountsState.profiles;
  } finally {
    accountsState.profilesLoading = false;
  }
}

export async function loadRepoCredentialState(worktreeId = state.activeWorktreeId): Promise<RepoCredentialState | null> {
  const seq = ++repoStateSeq;
  if (!worktreeId || !state.tauriAvailable) {
    accountsState.repoState = null;
    accountsState.repoStateError = null;
    accountsState.repoStateLoading = false;
    return null;
  }
  accountsState.repoStateLoading = true;
  accountsState.repoStateError = null;
  try {
    const res = await api.getRepoCredentialState(worktreeId);
    if (seq !== repoStateSeq) return null;
    accountsState.repoState = res ?? null;
    return accountsState.repoState;
  } catch (err) {
    if (seq === repoStateSeq) {
      accountsState.repoStateError = localizeError(err);
    }
    return null;
  } finally {
    if (seq === repoStateSeq) {
      accountsState.repoStateLoading = false;
    }
  }
}

export async function saveAccountProfile(input: SaveAccountProfileInput): Promise<AccountProfileView | null> {
  if (!state.tauriAvailable) return null;
  accountsState.savingProfile = true;
  accountsState.profilesError = null;
  try {
    const saved = await api.saveAccountProfile(input);
    await loadAccountProfiles();
    if (state.activeWorktreeId) {
      await loadRepoCredentialState(state.activeWorktreeId);
    }
    pushToast({
      kind: "success",
      title: input.id ? t("accounts.toastUpdatedTitle") : t("accounts.toastCreatedTitle"),
      detail: t("accounts.toastProfileDetail", {
        label: saved.label,
        username: saved.username,
        host: saved.host,
      }),
    });
    return saved;
  } catch (err) {
    const msg = localizeError(err);
    accountsState.profilesError = msg;
    pushToast({ kind: "error", title: t("accounts.toastSaveError"), detail: msg });
    return null;
  } finally {
    accountsState.savingProfile = false;
  }
}

export async function deleteAccountProfile(accountId: string, purgeOsCredential = false): Promise<boolean> {
  if (!state.tauriAvailable) return false;
  accountsState.deletingProfileId = accountId;
  try {
    const existing = accountsState.profiles.find((p) => p.id === accountId);
    await api.deleteAccountProfile(accountId, purgeOsCredential);
    await loadAccountProfiles();
    if (state.activeWorktreeId) {
      await loadRepoCredentialState(state.activeWorktreeId);
    }
    pushToast({
      kind: "success",
      title: t("accounts.toastDeletedTitle"),
      detail: existing
        ? purgeOsCredential
          ? t("accounts.toastDeletedPurged", { label: existing.label })
          : existing.label
        : undefined,
    });
    return true;
  } catch (err) {
    pushToast({ kind: "error", title: t("accounts.toastDeleteError"), detail: localizeError(err) });
    return false;
  } finally {
    accountsState.deletingProfileId = null;
  }
}

export async function switchRepoAccount(worktreeId: string, accountId: string | null): Promise<RepoCredentialState | null> {
  if (!state.tauriAvailable) return null;
  accountsState.switchingAccount = true;
  accountsState.repoStateError = null;
  try {
    const res = await api.switchRepoAccount(worktreeId, accountId);
    accountsState.repoState = res;
    if (!accountId) {
      pushToast({ kind: "info", title: t("accounts.toastSwitchedDefault") });
    } else if (res.hasActiveSessionCredential) {
      pushToast({
        kind: "success",
        title: t("accounts.toastSwitchedActiveTitle"),
        detail: t("accounts.toastSwitchedActiveDetail", {
          account: res.boundAccountLabel ?? res.boundUsername ?? "",
        }),
      });
    } else {
      pushToast({
        kind: "warning",
        title: t("accounts.toastSwitchedPendingTitle"),
        detail: t("accounts.toastSwitchedPendingDetail"),
      });
    }
    return res;
  } catch (err) {
    const msg = localizeError(err);
    accountsState.repoStateError = msg;
    pushToast({ kind: "error", title: t("accounts.toastSwitchError"), detail: msg });
    return null;
  } finally {
    accountsState.switchingAccount = false;
  }
}

export async function setRepoUseHttpPath(worktreeId: string, enabled: boolean | null): Promise<RepoCredentialState | null> {
  if (!state.tauriAvailable) return null;
  accountsState.updatingHttpPath = true;
  accountsState.repoStateError = null;
  try {
    const res = await api.setRepoUseHttpPath(worktreeId, enabled);
    accountsState.repoState = res;
    const statusText =
      enabled === true
        ? t("accounts.toastHttpPathTrue")
        : enabled === false
          ? t("accounts.toastHttpPathFalse")
          : t("accounts.toastHttpPathUnset");
    pushToast({ kind: "success", title: t("accounts.toastHttpPathTitle"), detail: statusText });
    return res;
  } catch (err) {
    const msg = localizeError(err);
    accountsState.repoStateError = msg;
    pushToast({ kind: "error", title: t("accounts.toastHttpPathError"), detail: msg });
    return null;
  } finally {
    accountsState.updatingHttpPath = false;
  }
}

export async function purgeRepoOsCredentials(
  worktreeId: string,
  username: string | null = null,
  includeHostLevel = false,
): Promise<string | null> {
  if (!state.tauriAvailable) return null;
  accountsState.purgingCredentials = true;
  try {
    const summary = await api.purgeRepoOsCredentials(worktreeId, username, includeHostLevel);
    await Promise.all([loadRepoCredentialState(worktreeId), loadAccountProfiles()]);
    pushToast({ kind: "success", title: t("accounts.toastPurgeTitle"), detail: summary });
    return summary;
  } catch (err) {
    pushToast({ kind: "error", title: t("accounts.toastPurgeError"), detail: localizeError(err) });
    return null;
  } finally {
    accountsState.purgingCredentials = false;
  }
}

export async function testRepoRemoteAuth(worktreeId: string): Promise<string | null> {
  if (!state.tauriAvailable) return null;
  accountsState.testingAuth = true;
  try {
    const summary = await api.testRepoRemoteAuth(worktreeId);
    await Promise.all([loadRepoCredentialState(worktreeId), loadAccountProfiles()]);
    pushToast({ kind: "success", title: t("accounts.toastTestPassTitle"), detail: summary });
    return summary;
  } catch (err) {
    pushToast({ kind: "error", title: t("accounts.toastTestFailTitle"), detail: localizeError(err) });
    return null;
  } finally {
    accountsState.testingAuth = false;
  }
}

export function openAccountsSettings(): void {
  state.modal = { kind: "settings", settingsSection: "accounts" };
}
