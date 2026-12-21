import type { BranchCommitSummary } from "../api/types";
import { formatMessage } from "../i18n/format";

export const CONVENTIONAL_TYPES = [
  "feat", "fix", "chore", "docs", "refactor", "test", "perf", "ci", "build", "style", "revert",
] as const;

export type ConventionalType = (typeof CONVENTIONAL_TYPES)[number];

export type ConventionalTitleValidation =
  | { valid: true; type: ConventionalType; scope: string; breaking: boolean; subject: string }
  | { valid: false; reason: "empty" | "invalid_format" | "invalid_type" };

const CONVENTIONAL_RE = /^([a-z]+)(?:\(([A-Za-z0-9._/-]+)\))?(!)?:\s+(.+)$/;

export function validateConventionalTitle(title: string): ConventionalTitleValidation {
  const trimmed = title.trim();
  if (!trimmed) return { valid: false, reason: "empty" };
  const match = trimmed.match(CONVENTIONAL_RE);
  if (!match) return { valid: false, reason: "invalid_format" };
  const [, rawType, scope = "", bang = "", subject] = match;
  if (!CONVENTIONAL_TYPES.includes(rawType as ConventionalType)) {
    return { valid: false, reason: "invalid_type" };
  }
  return {
    valid: true,
    type: rawType as ConventionalType,
    scope,
    breaking: bang === "!",
    subject: subject.trim(),
  };
}

export function composeConventionalTitle(
  type: ConventionalType,
  scope: string,
  subject: string,
  breaking = false,
): string {
  const cleanScope = scope.trim().replace(/[^A-Za-z0-9._/-]/g, "");
  const cleanSubject = subject.trim();
  const scopePart = cleanScope ? `(${cleanScope})` : "";
  const bangPart = breaking ? "!" : "";
  return cleanSubject ? `${type}${scopePart}${bangPart}: ${cleanSubject}` : `${type}${scopePart}${bangPart}: `;
}

export interface StructuredPrFields {
  why: string;
  what: string;
  impact: string;
  testing: string;
}

export function buildStructuredPrBody(fields: StructuredPrFields, template: string): string {
  return formatMessage(template, {
    why: fields.why.trim() || "-",
    what: fields.what.trim() || "-",
    impact: fields.impact.trim() || "-",
    testing: fields.testing.trim() || "-",
  });
}

function inferTypeFromBranch(branchName: string): ConventionalType {
  const lower = branchName.toLowerCase();
  if (/^(fix|bugfix|hotfix)\//.test(lower)) return "fix";
  if (/^docs\//.test(lower)) return "docs";
  if (/^chore\//.test(lower)) return "chore";
  if (/^refactor\//.test(lower)) return "refactor";
  if (/^(test|tests)\//.test(lower)) return "test";
  if (/^ci\//.test(lower)) return "ci";
  if (/^perf\//.test(lower)) return "perf";
  return "feat";
}

export function draftPrFromCommits(
  commits: BranchCommitSummary[],
  branchName: string,
): { type: ConventionalType; scope: string; subject: string; what: string } {
  const what = commits.length > 0
    ? commits.map((c) => `- ${c.subject} (${c.shortOid})`).join("\n")
    : "";

  if (commits.length === 1) {
    const parsed = validateConventionalTitle(commits[0].subject);
    if (parsed.valid) {
      return {
        type: parsed.type,
        scope: parsed.scope,
        subject: parsed.subject,
        what,
      };
    }
  }

  const primarySubject = commits[0]?.subject
    || branchName.replace(/^[a-z]+\//i, "").replace(/[-_]+/g, " ").trim();
  const parsedPrimary = validateConventionalTitle(primarySubject);
  if (parsedPrimary.valid) {
    return {
      type: parsedPrimary.type,
      scope: parsedPrimary.scope,
      subject: parsedPrimary.subject,
      what,
    };
  }

  return {
    type: inferTypeFromBranch(branchName),
    scope: "",
    subject: primarySubject,
    what,
  };
}
