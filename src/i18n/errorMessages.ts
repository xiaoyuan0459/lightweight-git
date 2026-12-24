import { i18nState, t } from "./index.ts";
import type { I18nKey } from "./locales/zh-CN";

const ERROR_CODE_KEYS: Record<string, I18nKey> = {
  AUTH_REQUIRED: "errors.AUTH_REQUIRED",
  VAULT_LOCKED: "errors.VAULT_LOCKED",
  VAULT_INVALID_PASSWORD: "errors.VAULT_INVALID_PASSWORD",
  VAULT_INVALID_IMPORT_PASSWORD: "errors.VAULT_INVALID_IMPORT_PASSWORD",
  VAULT_INVALID_LOCAL_PASSWORD: "errors.VAULT_INVALID_LOCAL_PASSWORD",
  VAULT_NOT_INITIALIZED: "errors.VAULT_NOT_INITIALIZED",
  NON_FAST_FORWARD: "errors.NON_FAST_FORWARD",
  UNTRUSTED_REPO: "errors.UNTRUSTED_REPO",
  LOCK_CONFLICT: "errors.LOCK_CONFLICT",
  STALE_PLAN: "errors.STALE_PLAN",
  CANCELLED: "errors.CANCELLED",
  GIT_NOT_FOUND: "errors.GIT_NOT_FOUND",
  NOT_A_REPO: "errors.NOT_A_REPO",
  ONGOING_OPERATION: "errors.ONGOING_OPERATION",
  HOOK_REWRITE_DETECTED: "errors.HOOK_REWRITE_DETECTED",
  VALIDATION: "errors.VALIDATION",
  IO_ERROR: "errors.IO_ERROR",
};

function rawMessageOf(err: unknown): string {
  if (typeof err === "string") return err;
  if (err && typeof err === "object" && "message" in err && typeof (err as { message?: unknown }).message === "string") {
    return (err as { message: string }).message;
  }
  return String(err);
}

export function localizeError(err: unknown): string {
  const raw = rawMessageOf(err);
  if (i18nState.locale !== "en-US") return raw;
  if (err && typeof err === "object" && "code" in err) {
    const code = String((err as { code?: unknown }).code ?? "");
    const key = ERROR_CODE_KEYS[code];
    if (key && (!raw.trim() || /[\u4e00-\u9fff]/.test(raw))) {
      return t(key);
    }
  }
  return raw;
}
