import { reactive } from "vue";
import { invoke } from "@tauri-apps/api/core";

export interface GitAuthChallenge {
  host: string;
  protocol: string;
  method: string;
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
  message: "",
  error: null as string | null,
  username: "",
  remember: false,
  busy: false,
});

/**
 * Opens the Git login dialog and resolves once the user has supplied credentials (or chosen to
 * retry an SSH connection). Rejects with the original error when the user cancels.
 */
export function promptForGitAuth(err: AuthRequiredError, attempt = 0): Promise<void> {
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
  authPrompt.message = err.message ?? "";
  authPrompt.error = attempt > 0 ? "认证未通过，请检查用户名、密码或访问令牌后重试。" : null;
  authPrompt.busy = false;
  if (attempt === 0) {
    authPrompt.username = "";
    authPrompt.remember = false;
  }
  return new Promise<void>((resolve, reject) => {
    pending = { resolve, reject, original: err };
  });
}

export async function submitGitAuth(password: string): Promise<void> {
  const current = pending;
  if (!current) return;
  const isSsh = authPrompt.method === "ssh";
  const username = authPrompt.username.trim();
  if (!isSsh) {
    if (!username) {
      authPrompt.error = "请输入用户名。";
      return;
    }
    if (!password) {
      authPrompt.error = "请输入密码或访问令牌。";
      return;
    }
  }
  authPrompt.busy = true;
  authPrompt.error = null;
  try {
    if (!isSsh) {
      await invoke("set_git_credentials", {
        host: authPrompt.host,
        protocol: authPrompt.protocol,
        username,
        password,
        remember: authPrompt.remember,
      });
    }
    pending = null;
    authPrompt.open = false;
    authPrompt.busy = false;
    current.resolve();
  } catch (err) {
    authPrompt.busy = false;
    authPrompt.error = err instanceof Error ? err.message : String(err);
  }
}

export function cancelGitAuth(): void {
  const current = pending;
  pending = null;
  authPrompt.open = false;
  authPrompt.busy = false;
  authPrompt.error = null;
  current?.reject(current.original);
}
