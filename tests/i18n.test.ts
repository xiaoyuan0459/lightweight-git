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

const { enUS } = await import("../src/i18n/locales/en-US.ts");
const { zhCN } = await import("../src/i18n/locales/zh-CN.ts");
const {
  extractPlaceholders, formatMessage, i18nState, normalizeLocale, setLocale, t, validateCatalogPair,
} = await import("../src/i18n/index.ts");
const { localizeError } = await import("../src/i18n/errorMessages.ts");
const { authPrompt, submitGitAuth, promptForGitAuth, cancelGitAuth } = await import("../src/api/authPrompt.ts");

test.beforeEach(() => {
  setLocale("zh-CN");
});

test.afterEach(() => {
  setLocale("zh-CN");
});

test("zh-CN and en-US catalogs pass parity, placeholder, newline, and whitelist audits with zero issues", () => {
  const issues = validateCatalogPair(enUS, zhCN);
  assert.deepEqual(issues, []);
});

test("formatMessage protects placeholders in a single pass and handles printf & newlines safely", () => {
  // Single-pass prevents param values containing `{other}` from being re-interpolated.
  assert.equal(
    formatMessage("User {user} on {host}", { user: "{host}", host: "github.com" }),
    "User {host} on github.com",
  );

  // Missing or nullish parameters preserve original `{key}` instead of emitting "undefined".
  assert.equal(formatMessage("Repos {openCount} · Watchers {watcherCount}", { openCount: 3 }), "Repos 3 · Watchers {watcherCount}");

  // Printf positional formatting and literal %% escaping.
  assert.equal(formatMessage("Sync %d/%d (%s) 100%%", [2, 5, "upstream/main"]), "Sync 2/5 (upstream/main) 100%");
  assert.equal(formatMessage("Remain %s and %d", ["only-first"]), "Remain only-first and %d");

  const sig = extractPlaceholders("Line 1 %s\nLine 2 {count} and {count}");
  assert.deepEqual(sig.named, ["count", "count"]);
  assert.deepEqual(sig.printf, ["%s"]);
  assert.equal(sig.newlineCount, 1);
});

test("validateCatalogPair catches dropped placeholders, newlines, whitelist terms, and MT errors", () => {
  const sampleEn = {
    a: "Count {count}",
    b: "Sync %s\nDone",
    c: "Enable useHttpPath with Fine-grained PAT on upstream/main",
    d: "Current HEAD state",
  };
  const sampleZh = {
    a: "数量", // missing {count}
    b: "同步完成", // missing %s and \n
    c: "在主分支启用精细颗粒度使用HTTP路径", // dropped useHttpPath, Fine-grained PAT, upstream/main + forbidden phrases
    d: "当前头部指针状态", // dropped HEAD + forbidden phrase
  };

  const issues = validateCatalogPair(sampleEn, sampleZh);
  const kinds = new Set(issues.map((i) => i.kind));
  assert.ok(kinds.has("placeholder_mismatch"));
  assert.ok(kinds.has("printf_mismatch"));
  assert.ok(kinds.has("newline_mismatch"));
  assert.ok(kinds.has("whitelist_term_dropped"));
  assert.ok(kinds.has("forbidden_mistranslation"));
});

test("contextual terminology distinguishes commit noun from confirmation button in zh-CN", () => {
  assert.equal(zhCN["commit.noun"], "提交");
  assert.equal(zhCN["commit.action.confirm"], "确认提交");
  assert.equal(enUS["commit.noun"], "Commit");
  assert.equal(enUS["commit.action.confirm"], "Commit");
});

test("setLocale switches reactive translations, auth validation errors, and error code localization", async () => {
  assert.equal(normalizeLocale("en"), "en-US");
  assert.equal(normalizeLocale("en-GB"), "en-US");
  assert.equal(normalizeLocale("zh"), "zh-CN");
  assert.equal(normalizeLocale(undefined), "zh-CN");

  setLocale("en-US");
  assert.equal(i18nState.locale, "en-US");
  assert.equal(t("commit.action.confirm"), "Commit");
  assert.equal(
    localizeError({ code: "NON_FAST_FORWARD", message: "分支无法干净地快进，已保留本地状态，请手动处理。" }),
    enUS["errors.NON_FAST_FORWARD"],
  );
  // Explicit non-CJK server errors pass through intact.
  assert.equal(localizeError({ code: "COMMAND_FAILED", message: "HTTP 403 Forbidden" }), "HTTP 403 Forbidden");

  const pending = promptForGitAuth({
    code: "AUTH_REQUIRED",
    message: "Auth required",
    auth: { host: "github.com", protocol: "https", method: "https" },
  });
  authPrompt.username = "";
  await submitGitAuth("");
  assert.equal(authPrompt.error, enUS["auth.errMissingUser"]);
  cancelGitAuth();
  await assert.rejects(pending);

  setLocale("zh-CN");
  assert.equal(t("commit.action.confirm"), "确认提交");
});
