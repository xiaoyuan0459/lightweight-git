/**
 * Canonical technical terms that must remain untranslated across locales
 * whenever referenced in UI copy, preventing machine-translation drift.
 */
export const TECHNICAL_TERM_WHITELIST = [
  "Git",
  "GitHub",
  "Rebased Lite",
  "SQLite",
  "SSH",
  "GPG",
  "X.509",
  "HEAD",
  "upstream/main",
  "`main`",
  "useHttpPath",
  "credential.helper",
  "git credential reject",
  "Fine-grained PAT",
  "Classic PAT",
  "Personal Access Token",
  "Conventional Commits",
  "Pull Request",
  "Pull requests",
  ".git/config",
  "Contents",
  "Windows",
  "macOS",
  "Linux",
  "API",
  "oauth2",
] as const;

/**
 * Known machine-translation anti-patterns disallowed in Simplified Chinese copy.
 */
export const FORBIDDEN_ZH_MISTRANSLATIONS = [
  "头部指针",
  "使用HTTP路径",
  "使用 Http 路径",
  "精细颗粒度",
  "凭据助手",
  "经典令牌",
] as const;

export interface ContextualTermRule {
  term: string;
  context: string;
  zhCN: string;
  enUS: string;
}

/**
 * Context-sensitive translation rules where one English word maps to distinct Chinese phrases
 * depending on UI surface (noun/history vs primary action confirmation).
 */
export const CONTEXTUAL_GLOSSARY: readonly ContextualTermRule[] = [
  { term: "Commit", context: "Tab / history noun", zhCN: "提交", enUS: "Commit" },
  { term: "Commit", context: "Preview modal confirm button", zhCN: "确认提交", enUS: "Commit" },
  { term: "Amend", context: "Checkbox next to commit composer", zhCN: "修补 (Amend)", enUS: "Amend" },
  { term: "Stash", context: "Left pane tab & Git stash action", zhCN: "储藏", enUS: "Stash" },
  { term: "Shelf", context: "Left pane tab & local patch shelf", zhCN: "搁置", enUS: "Shelf" },
];
