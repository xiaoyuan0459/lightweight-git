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
const { authPrompt, submitGitAuth } = await import("../src/api/authPrompt.ts");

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
