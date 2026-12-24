import { reactive } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { t } from "../i18n/index.ts";
import { localizeError } from "../i18n/errorMessages.ts";

export interface VaultLockedError {
  code?: string;
  message?: string;
}

export function isVaultLocked(err: unknown): err is VaultLockedError {
  return Boolean(err && typeof err === "object" && (err as { code?: string }).code === "VAULT_LOCKED");
}

interface PendingUnlock {
  resolve: () => void;
  reject: (err: unknown) => void;
  original: unknown;
}

let waiters: PendingUnlock[] = [];
let promptSeq = 0;

export const vaultPrompt = reactive({
  open: false,
  message: "",
  error: null as string | null,
  busy: false,
});

function extractReason(err: unknown): string {
  if (typeof err === "string" && err.trim()) return err;
  if (err && typeof err === "object" && "message" in err && typeof (err as { message?: unknown }).message === "string") {
    const msg = (err as { message: string }).message;
    if (msg.trim()) return msg;
  }
  return t("vault.unlockPromptDefault");
}

/**
 * Opens the master-password unlock dialog and resolves once the credential vault is unlocked.
 * Coalesces concurrent VAULT_LOCKED callers onto a single modal and rejects all waiters when cancelled.
 */
export function promptForVaultUnlock(err?: unknown): Promise<void> {
  const message = extractReason(err);
  const original = err ?? { code: "VAULT_LOCKED", message };
  if (!vaultPrompt.open) {
    promptSeq += 1;
    vaultPrompt.open = true;
    vaultPrompt.message = message;
    vaultPrompt.error = null;
    vaultPrompt.busy = false;
  }
  return new Promise<void>((resolve, reject) => {
    waiters.push({ resolve, reject, original });
  });
}

export async function submitVaultUnlock(password: string): Promise<boolean> {
  if (vaultPrompt.busy) return false;
  if (!password) {
    vaultPrompt.error = t("vault.errPasswordRequired");
    return false;
  }
  const seq = promptSeq;
  vaultPrompt.busy = true;
  vaultPrompt.error = null;
  try {
    await invoke("unlock_vault", { masterPassword: password });
    if (seq !== promptSeq) return true;
    const currentWaiters = waiters;
    waiters = [];
    vaultPrompt.open = false;
    vaultPrompt.busy = false;
    for (const w of currentWaiters) w.resolve();
    return true;
  } catch (err) {
    if (seq === promptSeq) {
      vaultPrompt.busy = false;
      vaultPrompt.error = localizeError(err);
    }
    return false;
  }
}

export function cancelVaultUnlock(): void {
  if (vaultPrompt.busy) return;
  promptSeq += 1;
  const currentWaiters = waiters;
  waiters = [];
  vaultPrompt.open = false;
  vaultPrompt.busy = false;
  vaultPrompt.error = null;
  for (const w of currentWaiters) w.reject(w.original);
}
