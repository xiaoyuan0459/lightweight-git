export type NormalizedOngoingOp =
  | "none"
  | "merge"
  | "rebase"
  | "rebaseInteractive"
  | "cherryPick"
  | "revert"
  | "bisect";

const OP_ALIASES: Record<string, NormalizedOngoingOp> = {
  "": "none",
  none: "none",
  merge: "merge",
  rebase: "rebase",
  rebaseinteractive: "rebaseInteractive",
  "rebase-interactive": "rebaseInteractive",
  cherrypick: "cherryPick",
  "cherry-pick": "cherryPick",
  revert: "revert",
  bisect: "bisect",
};

const ONGOING_OP_LABELS: Record<Exclude<NormalizedOngoingOp, "none">, string> = {
  merge: "合并 (Merge)",
  rebase: "变基 (Rebase)",
  rebaseInteractive: "交互式变基 (Interactive Rebase)",
  cherryPick: "Cherry-Pick",
  revert: "还原 (Revert)",
  bisect: "二分排查 (Bisect)",
};

const ONGOING_OP_SHORT_LABELS: Record<Exclude<NormalizedOngoingOp, "none">, string> = {
  merge: "合并中",
  rebase: "变基中",
  rebaseInteractive: "交互式变基中",
  cherryPick: "Cherry-Pick 中",
  revert: "还原中",
  bisect: "二分排查中",
};

export function normalizeOngoingOp(raw: string | null | undefined): string {
  const trimmed = (raw ?? "").trim();
  const mapped = OP_ALIASES[trimmed.toLowerCase()];
  return mapped ?? trimmed;
}

export function formatOngoingOpLabel(raw: string | null | undefined): string {
  const norm = normalizeOngoingOp(raw);
  if (norm === "none") return "";
  if (norm in ONGOING_OP_LABELS) {
    return ONGOING_OP_LABELS[norm as Exclude<NormalizedOngoingOp, "none">];
  }
  return (raw ?? "").trim();
}

export function formatOngoingOpShort(raw: string | null | undefined): string {
  const norm = normalizeOngoingOp(raw);
  if (norm === "none") return "";
  if (norm in ONGOING_OP_SHORT_LABELS) {
    return ONGOING_OP_SHORT_LABELS[norm as Exclude<NormalizedOngoingOp, "none">];
  }
  return (raw ?? "").trim();
}

export function canSkipOngoingOp(raw: string | null | undefined): boolean {
  const norm = normalizeOngoingOp(raw);
  return norm === "rebase" || norm === "rebaseInteractive" || norm === "cherryPick";
}

export function canContinueOrAbortOngoingOp(raw: string | null | undefined): boolean {
  const norm = normalizeOngoingOp(raw);
  return (
    norm === "merge" ||
    norm === "rebase" ||
    norm === "rebaseInteractive" ||
    norm === "cherryPick" ||
    norm === "revert"
  );
}
