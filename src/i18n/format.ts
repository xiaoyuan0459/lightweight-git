import { FORBIDDEN_ZH_MISTRANSLATIONS, TECHNICAL_TERM_WHITELIST } from "./glossary.ts";

export type MessageParams =
  | Record<string, string | number | null | undefined>
  | ReadonlyArray<string | number>;

export interface PlaceholderSignature {
  named: string[];
  printf: string[];
  newlineCount: number;
}

export type CatalogValidationIssueKind =
  | "missing_key"
  | "extra_key"
  | "empty"
  | "placeholder_mismatch"
  | "printf_mismatch"
  | "newline_mismatch"
  | "whitelist_term_dropped"
  | "forbidden_mistranslation";

export interface CatalogValidationIssue {
  key: string;
  kind: CatalogValidationIssueKind;
  detail: string;
}

function escapeRegExp(raw: string): string {
  return raw.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function containsProtectedTerm(text: string, term: string): boolean {
  const startsWord = /^[A-Za-z0-9_]/.test(term);
  const endsWord = /[A-Za-z0-9_]$/.test(term);
  const prefix = startsWord ? "(?<![A-Za-z0-9_])" : "";
  const suffix = endsWord ? "(?![A-Za-z0-9_])" : "";
  const re = new RegExp(`${prefix}${escapeRegExp(term)}${suffix}`);
  return re.test(text);
}

/**
 * Extracts named `{var}` placeholders, positional `%s`/`%d`/`%i`/`%f` specifiers,
 * and newline counts so translations can be verified for structural parity.
 */
export function extractPlaceholders(template: string): PlaceholderSignature {
  const named: string[] = [];
  const namedRe = /\{([a-zA-Z0-9_]+)\}/g;
  for (const m of template.matchAll(namedRe)) {
    named.push(m[1]);
  }
  named.sort();

  const printf: string[] = [];
  const printfRe = /%(%|s|d|i|f)/g;
  for (const m of template.matchAll(printfRe)) {
    if (m[1] !== "%") printf.push(`%${m[1]}`);
  }

  let newlineCount = 0;
  for (let i = 0; i < template.length; i += 1) {
    if (template.charCodeAt(i) === 10) newlineCount += 1;
  }

  return { named, printf, newlineCount };
}

/**
 * Single-pass placeholder formatter that preserves unknown `{key}` or unmatched `%s` tokens
 * and never re-interpolates user-supplied values containing `{...}` or `%s`.
 */
export function formatMessage(template: string, params?: MessageParams): string {
  if (!params) return template;

  if (Array.isArray(params)) {
    let idx = 0;
    return template.replace(/%(%|s|d|i|f)/g, (full, spec: string) => {
      if (spec === "%") return "%";
      if (idx >= params.length) return full;
      const val = params[idx++];
      return val === null || val === undefined ? full : String(val);
    });
  }

  const record = params as Record<string, string | number | null | undefined>;
  return template.replace(/\{([a-zA-Z0-9_]+)\}/g, (full, key: string) => {
    if (!Object.prototype.hasOwnProperty.call(record, key)) return full;
    const val = record[key];
    return val === undefined || val === null ? full : String(val);
  });
}

function sameSequence(a: readonly string[], b: readonly string[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

/**
 * Audits an `en-US` and `zh-CN` message catalog pair for missing keys, empty values,
 * placeholder/newline mismatches, dropped whitelist terms, and forbidden mistranslations.
 */
export function validateCatalogPair(
  enCatalog: Record<string, string>,
  zhCatalog: Record<string, string>,
  whitelist: readonly string[] = TECHNICAL_TERM_WHITELIST,
  forbiddenZh: readonly string[] = FORBIDDEN_ZH_MISTRANSLATIONS,
): CatalogValidationIssue[] {
  const issues: CatalogValidationIssue[] = [];
  const enKeys = Object.keys(enCatalog);
  const zhKeys = Object.keys(zhCatalog);
  const zhSet = new Set(zhKeys);
  const enSet = new Set(enKeys);

  for (const key of enKeys) {
    if (!zhSet.has(key)) {
      issues.push({ key, kind: "missing_key", detail: "Missing key in zh-CN catalog" });
      continue;
    }
    const enVal = enCatalog[key];
    const zhVal = zhCatalog[key];
    if (!enVal.trim() || !zhVal.trim()) {
      issues.push({ key, kind: "empty", detail: "Empty translation value" });
      continue;
    }

    const enSig = extractPlaceholders(enVal);
    const zhSig = extractPlaceholders(zhVal);
    if (!sameSequence(enSig.named, zhSig.named)) {
      issues.push({
        key,
        kind: "placeholder_mismatch",
        detail: `Named placeholders mismatch: en=[${enSig.named.join(",")}] zh=[${zhSig.named.join(",")}]`,
      });
    }
    if (!sameSequence(enSig.printf, zhSig.printf)) {
      issues.push({
        key,
        kind: "printf_mismatch",
        detail: `Printf specifiers mismatch: en=[${enSig.printf.join(",")}] zh=[${zhSig.printf.join(",")}]`,
      });
    }
    if (enSig.newlineCount !== zhSig.newlineCount) {
      issues.push({
        key,
        kind: "newline_mismatch",
        detail: `Newline count mismatch: en=${enSig.newlineCount} zh=${zhSig.newlineCount}`,
      });
    }

    for (const term of whitelist) {
      if (containsProtectedTerm(enVal, term) && !containsProtectedTerm(zhVal, term)) {
        issues.push({
          key,
          kind: "whitelist_term_dropped",
          detail: `Protected term "${term}" from en-US was not preserved verbatim in zh-CN`,
        });
      }
    }

    for (const bad of forbiddenZh) {
      if (zhVal.includes(bad)) {
        issues.push({
          key,
          kind: "forbidden_mistranslation",
          detail: `Forbidden machine-translation phrase "${bad}" found in zh-CN`,
        });
      }
    }
  }

  for (const key of zhKeys) {
    if (!enSet.has(key)) {
      issues.push({ key, kind: "extra_key", detail: "Missing key in en-US catalog" });
    }
  }

  return issues;
}
