import { computed, reactive } from "vue";
import type { AppLocale } from "../api/types";
import { formatMessage, type MessageParams } from "./format.ts";
import { enUS } from "./locales/en-US.ts";
import { zhCN, type I18nKey } from "./locales/zh-CN.ts";

export type { I18nKey } from "./locales/zh-CN";
export type { MessageParams, CatalogValidationIssue } from "./format";
export { extractPlaceholders, formatMessage, validateCatalogPair } from "./format.ts";
export { CONTEXTUAL_GLOSSARY, FORBIDDEN_ZH_MISTRANSLATIONS, TECHNICAL_TERM_WHITELIST } from "./glossary.ts";

export const SUPPORTED_LOCALES: readonly AppLocale[] = ["zh-CN", "en-US"];

const CATALOGS: Record<AppLocale, Record<I18nKey, string>> = {
  "zh-CN": zhCN,
  "en-US": enUS,
};

export const i18nState = reactive({
  locale: "zh-CN" as AppLocale,
});

export function normalizeLocale(raw?: string | null): AppLocale {
  const clean = (raw ?? "").trim().toLowerCase();
  if (clean === "en" || clean.startsWith("en-") || clean.startsWith("en_")) {
    return "en-US";
  }
  return "zh-CN";
}

export function setLocale(raw?: string | null): AppLocale {
  const next = normalizeLocale(raw);
  i18nState.locale = next;
  if (typeof document !== "undefined") {
    document.documentElement.lang = next;
  }
  return next;
}

export function t(key: I18nKey, params?: MessageParams): string {
  const catalog = CATALOGS[i18nState.locale] ?? zhCN;
  const template = catalog[key] ?? zhCN[key] ?? String(key);
  return formatMessage(template, params);
}

export function useI18n() {
  return {
    locale: computed(() => i18nState.locale),
    setLocale,
    t,
  };
}
