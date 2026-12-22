import type { StashEntry } from "../api/types";

export interface ParsedStashDisplay {
  title: string;
  branch: string | null;
  isUnnamed: boolean;
}

function normalizeStashBranch(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed || trimmed === "(no branch)" || trimmed.endsWith("(no branch)")) {
    return null;
  }
  return trimmed;
}

function stripLeadingWipHash(rest: string): string {
  const match = /^([0-9a-fA-F]{7,40})(?:\s+(.*))?$/.exec(rest);
  if (!match) return rest;
  return (match[2] ?? "").trimStart();
}

export function parseStashMessage(raw: string): { branch: string | null; subject: string } {
  const trimmed = raw.trim();
  if (trimmed.startsWith("WIP on ")) {
    const colonIdx = trimmed.indexOf(":", 7);
    if (colonIdx !== -1) {
      const branch = normalizeStashBranch(trimmed.slice(7, colonIdx));
      const rest = trimmed.slice(colonIdx + 1).trim();
      return { branch, subject: stripLeadingWipHash(rest) };
    }
  } else if (trimmed.startsWith("On ")) {
    const colonIdx = trimmed.indexOf(":", 3);
    if (colonIdx !== -1) {
      const branch = normalizeStashBranch(trimmed.slice(3, colonIdx));
      const rest = trimmed.slice(colonIdx + 1).trim();
      return { branch, subject: rest };
    }
  }
  return { branch: null, subject: trimmed };
}

export function formatStashDisplay(
  entry: Pick<StashEntry, "reference" | "message" | "branch" | "subject">,
): ParsedStashDisplay {
  const parsed =
    entry.subject !== undefined && entry.branch !== undefined
      ? { branch: entry.branch ?? null, subject: entry.subject }
      : parseStashMessage(entry.message);
  const cleanSubject = parsed.subject.trim();
  return {
    title: cleanSubject || "未命名暂存",
    branch: parsed.branch,
    isUnnamed: cleanSubject.length === 0,
  };
}
