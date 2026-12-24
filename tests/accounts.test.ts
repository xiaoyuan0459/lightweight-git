import assert from "node:assert/strict";
import fs from "node:fs";
import { registerHooks } from "node:module";
import path from "node:path";
import test from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

registerHooks({
  resolve(specifier, context, nextResolve) {
    if ((specifier.startsWith("./") || specifier.startsWith("../")) && !path.extname(specifier) && context.parentURL) {
      const parentPath = fileURLToPath(context.parentURL);
      const candidate = path.resolve(path.dirname(parentPath), `${specifier}.ts`);
      if (fs.existsSync(candidate)) {
        return { shortCircuit: true, url: pathToFileURL(candidate).href };
      }
    }
    return nextResolve(specifier, context);
  },
});

globalThis.window = { crypto: globalThis.crypto } as unknown as Window & typeof globalThis;
const { clearMocks, mockIPC } = await import("@tauri-apps/api/mocks");
mockIPC(() => null, { shouldMockEvents: true });

const { state } = await import("../src/stores/state.ts");
const { clearToasts, dismissToast, pushToast, toastState } = await import("../src/stores/toast.ts");
const accounts = await import("../src/stores/accounts.ts");
const { api } = await import("../src/api/tauri.ts");
const { authPrompt, cancelGitAuth, submitGitAuth } = await import("../src/api/authPrompt.ts");
const { cancelVaultUnlock, submitVaultUnlock, vaultPrompt } = await import("../src/api/vaultPrompt.ts");
const { confirmAndExecutePlan } = await import("../src/stores/plans.ts");

function makeRepoCredState(overrides: Record<string, unknown> = {}) {
  return {
    config: {
      remoteName: "origin",
      remoteUrl: "https://github.com/org/repo.git",
      protocol: "https",
      host: "github.com",
      repoPath: "org/repo.git",
      useHttpPathLocal: true,
      useHttpPathEffective: true,
      credentialHelpers: ["manager"],
    },
    boundAccountId: null,
    boundAccountLabel: null,
    boundUsername: null,
    boundAccountInVault: false,
    vaultLocked: false,
    hasActiveSessionCredential: false,
    activeSessionUsername: null,
    ...overrides,
  };
}

test.beforeEach(() => {
  clearMocks();
  clearToasts();
  accounts.resetAccountsState();
  state.tauriAvailable = true;
  state.activeWorktreeId = null;
  state.modal = { kind: "none" };
});

test("toast queue caps at 4, deduplicates consecutive toasts, and dismisses cleanly", async () => {
  const id1 = pushToast({ kind: "info", title: "Alpha", durationMs: 0 });
  const id1Dup = pushToast({ kind: "info", title: "Alpha", durationMs: 0 });
  assert.equal(id1, id1Dup);
  assert.equal(toastState.items.length, 1);

  pushToast({ kind: "success", title: "Two", durationMs: 0 });
  pushToast({ kind: "warning", title: "Three", durationMs: 0 });
  pushToast({ kind: "error", title: "Four", durationMs: 0 });
  pushToast({ kind: "info", title: "Five", durationMs: 0 });
  assert.equal(toastState.items.length, 4);
  assert.equal(toastState.items[0].title, "Two");

  dismissToast(toastState.items[0].id);
  assert.equal(toastState.items.length, 3);

  pushToast({ kind: "success", title: "Auto", durationMs: 20 });
  await new Promise((r) => setTimeout(r, 45));
  assert.equal(toastState.items.some((t) => t.title === "Auto"), false);
  clearToasts();
  assert.equal(toastState.items.length, 0);
});

test("accounts store manages profiles, switching, useHttpPath, purge, and remote auth tests", async () => {
  const profiles = [
    {
      id: "acc-1",
      label: "Work",
      protocol: "https",
      host: "github.com",
      username: "alice-work",
      pathScope: "org/repo.git",
      authKind: "fine_grained_pat",
      storedInOsManager: true,
      storedInVault: false,
      hasSessionSecret: true,
      createdAt: 100,
      updatedAt: 100,
    },
    {
      id: "acc-2",
      label: "Personal",
      protocol: "https",
      host: "github.com",
      username: "alice-home",
      pathScope: null,
      authKind: "fine_grained_pat",
      storedInOsManager: false,
      storedInVault: false,
      hasSessionSecret: false,
      createdAt: 101,
      updatedAt: 101,
    },
  ];
  let currentRepoState = makeRepoCredState();
  state.activeWorktreeId = "wt-a";

  mockIPC((cmd, args = {}) => {
    if (cmd === "list_account_profiles") return profiles;
    if (cmd === "get_repo_credential_state") return currentRepoState;
    if (cmd === "save_account_profile") {
      const inp = args.input as Record<string, unknown>;
      const created = {
        id: "acc-3",
        label: String(inp.label),
        protocol: String(inp.protocol ?? "https"),
        host: String(inp.host),
        username: String(inp.username),
        pathScope: (inp.pathScope as string | null) ?? null,
        authKind: String(inp.authKind ?? "fine_grained_pat"),
        storedInOsManager: Boolean(inp.rememberInOsManager),
        storedInVault: inp.storageMode === "vault",
        hasSessionSecret: Boolean(inp.secret),
        createdAt: 102,
        updatedAt: 102,
      };
      profiles.unshift(created);
      return created;
    }
    if (cmd === "switch_repo_account") {
      const aid = (args.accountId as string | null) ?? null;
      const found = profiles.find((p) => p.id === aid);
      currentRepoState = found
        ? makeRepoCredState({
            boundAccountId: found.id,
            boundAccountLabel: found.label,
            boundUsername: found.username,
            hasActiveSessionCredential: found.hasSessionSecret,
            activeSessionUsername: found.hasSessionSecret ? found.username : null,
          })
        : makeRepoCredState();
      return currentRepoState;
    }
    if (cmd === "set_repo_use_http_path") {
      const enabled = (args.enabled as boolean | null) ?? null;
      currentRepoState = {
        ...currentRepoState,
        config: {
          ...currentRepoState.config,
          useHttpPathLocal: enabled,
          useHttpPathEffective: enabled ?? false,
        },
      };
      return currentRepoState;
    }
    if (cmd === "purge_repo_os_credentials") return "已清除 https://github.com/org/repo.git 的会话及系统凭据缓存";
    if (cmd === "test_repo_remote_auth") return "远端 origin 认证通过（检测到 3 个远端分支）";
    if (cmd === "delete_account_profile") {
      const idx = profiles.findIndex((p) => p.id === args.accountId);
      if (idx !== -1) profiles.splice(idx, 1);
      return null;
    }
    return null;
  }, { shouldMockEvents: true });

  await accounts.loadAccountProfiles();
  assert.equal(accounts.accountsState.profiles.length, 2);

  const saved = await accounts.saveAccountProfile({
    label: "OSS",
    host: "github.com",
    username: "alice-oss",
    secret: "github_pat_xyz",
    rememberInOsManager: true,
  });
  assert.equal(saved?.id, "acc-3");
  assert.equal(toastState.items.at(-1)?.kind, "success");

  // Switching to an account with an active session credential produces a success toast.
  await accounts.switchRepoAccount("wt-a", "acc-1");
  assert.equal(accounts.accountsState.repoState?.boundAccountId, "acc-1");
  assert.equal(toastState.items.at(-1)?.kind, "success");

  // Switching to an account without a session secret produces a warning toast.
  await accounts.switchRepoAccount("wt-a", "acc-2");
  assert.equal(accounts.accountsState.repoState?.boundAccountId, "acc-2");
  assert.equal(toastState.items.at(-1)?.kind, "warning");

  // Switching back to system default produces an info toast.
  await accounts.switchRepoAccount("wt-a", null);
  assert.equal(accounts.accountsState.repoState?.boundAccountId, null);
  assert.equal(toastState.items.at(-1)?.kind, "info");

  await accounts.setRepoUseHttpPath("wt-a", false);
  assert.equal(accounts.accountsState.repoState?.config.useHttpPathLocal, false);

  const authSummary = await accounts.testRepoRemoteAuth("wt-a");
  assert.match(authSummary ?? "", /认证通过/);
  assert.equal(toastState.items.at(-1)?.kind, "success");

  const purged = await accounts.purgeRepoOsCredentials("wt-a", null, true);
  assert.match(purged ?? "", /已清除/);

  const deleted = await accounts.deleteAccountProfile("acc-3", true);
  assert.equal(deleted, true);

  accounts.openAccountsSettings();
  assert.deepEqual(state.modal, { kind: "settings", settingsSection: "accounts" });
});

test("accounts store surfaces error toasts when backend operations fail", async () => {
  mockIPC((cmd) => {
    if (cmd === "test_repo_remote_auth") {
      throw { code: "COMMAND_FAILED", message: "远端拒绝访问 (403)" };
    }
    return null;
  }, { shouldMockEvents: true });

  const out = await accounts.testRepoRemoteAuth("wt-a");
  assert.equal(out, null);
  assert.equal(toastState.items.at(-1)?.kind, "error");
  assert.match(toastState.items.at(-1)?.detail ?? "", /403/);
});

test("cloneRepository keeps minimal auth payload while saveProfile forwards metadata", async () => {
  const stored: Array<Record<string, unknown>> = [];
  let cloneCalls = 0;
  mockIPC((cmd, args = {}) => {
    if (cmd === "clone_repository") {
      cloneCalls += 1;
      if (cloneCalls === 1) {
        throw {
          code: "AUTH_REQUIRED",
          message: "需要登录远程仓库 github.com",
          auth: { host: "github.com", protocol: "https", method: "https", repoPath: "acme/private.git" },
        };
      }
      return { worktreeId: "wt-cloned" };
    }
    if (cmd === "set_git_credentials") {
      stored.push(args as Record<string, unknown>);
      return null;
    }
    return null;
  }, { shouldMockEvents: true });

  const p1 = api.cloneRepository("https://github.com/acme/private.git", "/tmp/private");
  await new Promise((r) => setTimeout(r, 0));
  authPrompt.username = "alice";
  authPrompt.remember = false;
  await submitGitAuth("token-1");
  await p1;

  assert.deepEqual(stored[0], {
    host: "github.com",
    protocol: "https",
    username: "alice",
    password: "token-1",
    remember: false,
    repoPath: "acme/private.git",
  });
  assert.equal("worktreeId" in stored[0], false);

  cloneCalls = 0;
  const p2 = api.cloneRepository("https://github.com/acme/private.git", "/tmp/private-2");
  await new Promise((r) => setTimeout(r, 0));
  authPrompt.username = "alice-work";
  authPrompt.remember = true;
  authPrompt.saveProfile = true;
  authPrompt.profileLabel = "Acme Work";
  authPrompt.authKind = "fine_grained_pat";
  await submitGitAuth("token-2");
  await p2;

  assert.deepEqual(stored[1], {
    host: "github.com",
    protocol: "https",
    username: "alice-work",
    password: "token-2",
    remember: true,
    repoPath: "acme/private.git",
    saveProfile: true,
    profileLabel: "Acme Work",
    authKind: "fine_grained_pat",
  });
});

test("vault store manages lifecycle, password rotation, export/import, and transparent VAULT_LOCKED retry", async () => {
  let vaultStatus = {
    initialized: false,
    unlocked: false,
    entryCount: null as number | null,
    vaultPath: "D:/app/data/credentials.vault",
  };
  let savedSettings = { ...state.settings };
  const calls: string[] = [];

  mockIPC((cmd, args = {}) => {
    calls.push(cmd);
    if (cmd === "get_vault_status") return vaultStatus;
    if (cmd === "list_account_profiles") return [];
    if (cmd === "get_repo_credential_state") return makeRepoCredState({ vaultLocked: vaultStatus.initialized && !vaultStatus.unlocked });
    if (cmd === "update_settings") {
      savedSettings = { ...(args.settings as typeof state.settings) };
      return null;
    }
    if (cmd === "initialize_vault") {
      vaultStatus = { ...vaultStatus, initialized: true, unlocked: true, entryCount: 0 };
      return vaultStatus;
    }
    if (cmd === "lock_vault") {
      vaultStatus = { ...vaultStatus, unlocked: false, entryCount: null };
      return vaultStatus;
    }
    if (cmd === "unlock_vault") {
      if (args.masterPassword !== "secret-pw-1" && args.masterPassword !== "secret-pw-2") {
        throw { code: "VAULT_INVALID_PASSWORD", message: "加密密码错误" };
      }
      vaultStatus = { ...vaultStatus, initialized: true, unlocked: true, entryCount: 2 };
      return vaultStatus;
    }
    if (cmd === "change_vault_password") {
      vaultStatus = { ...vaultStatus, initialized: true, unlocked: true, entryCount: 2 };
      return vaultStatus;
    }
    if (cmd === "export_credential_vault") return String(args.destPath);
    if (cmd === "import_credential_vault") {
      const hasPw = Boolean(args.importPassword);
      vaultStatus = { ...vaultStatus, initialized: true, unlocked: hasPw, entryCount: hasPw ? 2 : null };
      return { importedCount: hasPw ? 2 : null, locked: !hasPw, status: vaultStatus };
    }
    if (cmd === "reset_vault") {
      vaultStatus = { ...vaultStatus, initialized: false, unlocked: false, entryCount: null };
      return vaultStatus;
    }
    if (cmd === "test_repo_remote_auth") {
      if (!vaultStatus.unlocked) {
        throw { code: "VAULT_LOCKED", message: "加密保险库已锁定" };
      }
      return "远端 origin 认证通过";
    }
    return null;
  }, { shouldMockEvents: true });

  await accounts.initializeVault("secret-pw-1");
  assert.equal(accounts.accountsState.vaultStatus?.unlocked, true);
  assert.equal(savedSettings.preferredCredentialStore, "vault");

  await accounts.lockVault();
  assert.equal(accounts.accountsState.vaultStatus?.unlocked, false);

  // Triggering a remote command while locked opens VaultUnlockModal and retries transparently.
  const pendingAuthTest = api.testRepoRemoteAuth("wt-a");
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(vaultPrompt.open, true);
  const badOk = await submitVaultUnlock("wrong");
  assert.equal(badOk, false);
  assert.match(vaultPrompt.error ?? "", /加密密码错误/);
  const ok = await submitVaultUnlock("secret-pw-1");
  assert.equal(ok, true);
  assert.equal(vaultPrompt.open, false);
  const authResult = await pendingAuthTest;
  assert.equal(authResult, "远端 origin 认证通过");

  // Cancelling unlock rejects with original VAULT_LOCKED error.
  await accounts.lockVault();
  const rejectedTest = api.testRepoRemoteAuth("wt-a");
  await new Promise((r) => setTimeout(r, 0));
  cancelVaultUnlock();
  await assert.rejects(rejectedTest, (err: { code?: string }) => err.code === "VAULT_LOCKED");

  await accounts.changeVaultPassword("secret-pw-1", "secret-pw-2");
  const exported = await accounts.exportCredentialVault("D:/backup.lgvault");
  assert.equal(exported, "D:/backup.lgvault");

  const importedLocked = await accounts.importCredentialVault("D:/backup.lgvault", null, null);
  assert.equal(importedLocked?.locked, true);
  assert.equal(toastState.items.at(-1)?.kind, "info");

  const importedMerged = await accounts.importCredentialVault("D:/backup.lgvault", "secret-pw-2", null);
  assert.equal(importedMerged?.locked, false);
  assert.equal(importedMerged?.importedCount, 2);

  await accounts.resetVault();
  assert.equal(accounts.accountsState.vaultStatus?.initialized, false);
  assert.equal(state.settings.preferredCredentialStore, "os_manager");
});

test("authPrompt forwards vault storageMode and vaultPassword and clears password afterwards", async () => {
  const stored: Array<Record<string, unknown>> = [];
  let calls = 0;
  mockIPC((cmd, args = {}) => {
    if (cmd === "fetch_single_repo") {
      calls += 1;
      if (calls === 1) {
        throw {
          code: "AUTH_REQUIRED",
          message: "需要登录",
          auth: { host: "192.168.1.10:8080", protocol: "http", method: "https", repoPath: "team/app.git" },
        };
      }
      return { remote: "origin", summary: "ok" };
    }
    if (cmd === "set_git_credentials") {
      stored.push(args as Record<string, unknown>);
      return null;
    }
    return null;
  }, { shouldMockEvents: true });

  const pending = api.fetchSingleRepo("wt-1");
  await new Promise((r) => setTimeout(r, 0));
  authPrompt.username = "dev-a";
  authPrompt.storageMode = "vault";
  authPrompt.profileLabel = "Intranet Project A";
  authPrompt.vaultPassword = "vault-pw-xyz";
  await submitGitAuth("pat-secret");
  await pending;

  assert.equal(authPrompt.vaultPassword, "");
  assert.deepEqual(stored[0], {
    host: "192.168.1.10:8080",
    protocol: "http",
    username: "dev-a",
    password: "pat-secret",
    remember: false,
    worktreeId: "wt-1",
    repoPath: "team/app.git",
    storageMode: "vault",
    saveProfile: true,
    profileLabel: "Intranet Project A",
    authKind: "fine_grained_pat",
    vaultPassword: "vault-pw-xyz",
  });
  cancelGitAuth();
});

test("vaultPrompt coalesces concurrent VAULT_LOCKED callers, blocks cancel while busy, and clears auth vaultPassword on failure", async () => {
  let unlocked = false;
  let resolveUnlock!: () => void;
  mockIPC((cmd) => {
    if (cmd === "test_repo_remote_auth") {
      if (!unlocked) throw { code: "VAULT_LOCKED", message: "加密保险库已锁定" };
      return "ok";
    }
    if (cmd === "unlock_vault") {
      return new Promise((resolve) => {
        resolveUnlock = () => {
          unlocked = true;
          resolve({ initialized: true, unlocked: true, entryCount: 1, vaultPath: "D:/data/credentials.vault" });
        };
      });
    }
    if (cmd === "fetch_single_repo") {
      throw {
        code: "AUTH_REQUIRED",
        message: "需要登录",
        auth: { host: "github.com", protocol: "https", method: "https", repoPath: "org/repo.git" },
      };
    }
    if (cmd === "set_git_credentials") {
      throw { code: "VAULT_INVALID_PASSWORD", message: "加密密码错误" };
    }
    return null;
  }, { shouldMockEvents: true });

  // Two concurrent callers hit VAULT_LOCKED and coalesce onto one prompt.
  const p1 = api.testRepoRemoteAuth("wt-1");
  const p2 = api.testRepoRemoteAuth("wt-2");
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(vaultPrompt.open, true);

  const unlockPromise = submitVaultUnlock("master-pw");
  assert.equal(vaultPrompt.busy, true);
  // Cancelling while busy is ignored.
  cancelVaultUnlock();
  assert.equal(vaultPrompt.open, true);
  resolveUnlock();
  assert.equal(await unlockPromise, true);
  assert.equal(vaultPrompt.open, false);
  assert.deepEqual(await Promise.all([p1, p2]), ["ok", "ok"]);

  // Cancelling rejects all concurrent waiters with their own errors.
  unlocked = false;
  const r1 = api.testRepoRemoteAuth("wt-1");
  const r2 = api.testRepoRemoteAuth("wt-2");
  await new Promise((r) => setTimeout(r, 0));
  cancelVaultUnlock();
  await assert.rejects(r1, (e: { code?: string }) => e.code === "VAULT_LOCKED");
  await assert.rejects(r2, (e: { code?: string }) => e.code === "VAULT_LOCKED");

  // Failed submitGitAuth clears authPrompt.vaultPassword.
  const pendingFetch = api.fetchSingleRepo("wt-1");
  await new Promise((r) => setTimeout(r, 0));
  authPrompt.username = "alice";
  authPrompt.storageMode = "vault";
  authPrompt.vaultPassword = "wrong-vault-password";
  await submitGitAuth("pat-1");
  assert.equal(authPrompt.vaultPassword, "");
  assert.match(authPrompt.error ?? "", /加密密码错误/);
  cancelGitAuth();
  await assert.rejects(pendingFetch, (e: { code?: string }) => e.code === "AUTH_REQUIRED");
});

test("confirmAndExecutePlan preserves batchFetch modal kind after VAULT_LOCKED unlock recovery", async () => {
  let unlocked = false;
  let planSeq = 0;
  mockIPC((cmd) => {
    if (cmd === "execute_plan") {
      if (!unlocked) throw { code: "VAULT_LOCKED", message: "加密保险库已锁定" };
    }
    if (cmd === "unlock_vault") {
      unlocked = true;
      return { initialized: true, unlocked: true, entryCount: 1, vaultPath: "D:/data/credentials.vault" };
    }
    if (cmd === "plan_operation") {
      planSeq += 1;
      return {
        planId: `plan-${planSeq}`,
        kind: "batchFetch",
        worktreeId: null,
        commitPreview: null,
        andPush: false,
        pushPreview: null,
        batchPreflight: [{ worktreeId: "wt-1", displayName: "repo-1", branch: "main", remote: "origin", status: "ready" }],
        trusted: true,
        warnings: [],
      };
    }
    return null;
  }, { shouldMockEvents: true });

  const plan = await api.planBatchFetch(["wt-1"]);
  state.modal = {
    kind: "batchFetch",
    plan,
    planRequest: { kind: "batchFetch", worktreeIds: ["wt-1"] },
    batchWriteMode: "push",
    batchOutcomes: [],
    batchRunning: false,
    batchExecuted: false,
    errorText: null,
  };

  const execPromise = confirmAndExecutePlan(plan.planId);
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(vaultPrompt.open, true);
  assert.equal(await submitVaultUnlock("master-pw"), true);
  await execPromise;

  assert.equal(state.modal.kind, "batchFetch");
  assert.equal(state.modal.batchWriteMode, "push");
  assert.equal(state.modal.plan?.planId, "plan-2");
  assert.equal(state.modal.batchExecuted, false);
  state.modal = { kind: "none" };
});
