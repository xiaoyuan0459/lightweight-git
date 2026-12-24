import { reactive } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { t } from "../i18n/index.ts";
import { localizeError } from "../i18n/errorMessages.ts";
import type { AuthKind, CredentialStorageMode } from "./types";

export interface GitAuthChallenge {
  host: string;
  protocol: string;
  method: string;
  repoPath?: string | null;
}

export interface AuthPromptContext {
  worktreeId?: string | null;
  repoPath?: string | null;
}

export interface AuthRequiredError {
  code?: string;
  message?: string;
  auth?: GitAuthChallenge | null;
}

export function isAuthRequired(err: unknown): err is AuthRequiredError {
  return Boolean(err && typeof err === "object" && (err as { code?: string }).code === "AUTH_REQUIRED");
}

export function authChallengeOf(err: AuthRequiredError): GitAuthChallenge {
  const auth = err.auth;
  return {
    host: auth?.host?.trim() || "remote",
    protocol: auth?.protocol?.trim() || "https",
    method: auth?.method?.trim() || "https",
    repoPath: auth?.repoPath?.trim() || null,
  };
}

interface PendingPrompt {
  resolve: () => void;
  reject: (err: unknown) => void;
  original: AuthRequiredError;
}

let pending: PendingPrompt | null = null;

export const authPrompt = reactive({
  open: false,
  host: "",
  protocol: "https",
  method: "https",
  repoPath: null as string | null,
  worktreeId: null as string | null,
  message: "",
  error: null as string | null,
  username: "",
  remember: false,
  saveProfile: false,
  profileLabel: "",
  authKind: "fine_grained_pat" as AuthKind,
  storageMode: "session" as CredentialStorageMode,
  vaultPassword: "",
  busy: false,
});

/**
 * Opens the Git login dialog and resolves once the user has supplied credentials (or chosen to
 * retry an SSH connection). Rejects with the original error when the user cancels.
 */
export function promptForGitAuth(err: AuthRequiredError, attempt = 0, context?: AuthPromptContext): Promise<void> {
  if (pending) {
    const previous = pending;
    pending = null;
    previous.reject(previous.original);
  }
  const challenge = authChallengeOf(err);
  authPrompt.open = true;
  authPrompt.host = challenge.host;
  authPrompt.protocol = challenge.protocol;
  authPrompt.method = challenge.method;
  authPrompt.repoPath = challenge.repoPath ?? context?.repoPath ?? null;
  authPrompt.worktreeId = context?.worktreeId ?? (attempt > 0 ? authPrompt.worktreeId : null);
  authPrompt.message = err.message ?? "";
  authPrompt.error = attempt > 0 ? t("auth.retryError") : null;
  authPrompt.busy = false;
  if (attempt === 0) {
    authPrompt.username = "";
    authPrompt.remember = false;
    authPrompt.saveProfile = false;
    authPrompt.profileLabel = "";
    authPrompt.authKind = "fine_grained_pat";
    authPrompt.storageMode = "session";
    authPrompt.vaultPassword = "";
  }
  return new Promise<void>((resolve, reject) => {
    pending = { resolve, reject, original: err };
  });
}

export async function submitGitAuth(password: string): Promise<void> {
  if (authPrompt.busy) return;
  const current = pending;
  if (!current) return;
  const isSsh = authPrompt.method === "ssh";
  const username = authPrompt.username.trim();
  if (!isSsh) {
    if (!username) {
      authPrompt.error = t("auth.errMissingUser");
      return;
    }
    if (!password) {
      authPrompt.error = t("auth.errMissingPassword");
      return;
    }
  }
  authPrompt.busy = true;
  authPrompt.error = null;
  try {
    if (!isSsh) {
      const mode = authPrompt.storageMode;
      const payload: Record<string, unknown> = {
        host: authPrompt.host,
        protocol: authPrompt.protocol,
        username,
        password,
        remember: mode === "os_manager" ? true : authPrompt.remember,
      };
      if (authPrompt.worktreeId) payload.worktreeId = authPrompt.worktreeId;
      if (authPrompt.repoPath) payload.repoPath = authPrompt.repoPath;
      if (mode === "vault") {
        payload.remember = false;
        payload.storageMode = "vault";
        payload.saveProfile = true;
        payload.profileLabel = authPrompt.profileLabel.trim() || `${username}@${authPrompt.host}`;
        payload.authKind = authPrompt.authKind;
        if (authPrompt.vaultPassword) payload.vaultPassword = authPrompt.vaultPassword;
      } else if (mode === "os_manager") {
        payload.storageMode = "os_manager";
        if (authPrompt.saveProfile) {
          payload.saveProfile = true;
          payload.profileLabel = authPrompt.profileLabel.trim() || `${username}@${authPrompt.host}`;
          payload.authKind = authPrompt.authKind;
        }
      } else if (authPrompt.saveProfile) {
        payload.saveProfile = true;
        payload.profileLabel = authPrompt.profileLabel.trim() || `${username}@${authPrompt.host}`;
        payload.authKind = authPrompt.authKind;
      }
      await invoke("set_git_credentials", payload);
    }
    if (pending !== current) return;
    pending = null;
    authPrompt.vaultPassword = "";
    authPrompt.open = false;
    authPrompt.busy = false;
    current.resolve();
  } catch (err) {
    authPrompt.vaultPassword = "";
    if (pending === current) {
      authPrompt.busy = false;
      authPrompt.error = localizeError(err);
    }
  }
}

export function cancelGitAuth(): void {
  if (authPrompt.busy) return;
  const current = pending;
  pending = null;
  authPrompt.vaultPassword = "";
  authPrompt.open = false;
  authPrompt.busy = false;
  authPrompt.error = null;
  current?.reject(current.original);
}
