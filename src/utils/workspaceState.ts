import type { RepoOverviewItem, RepoStatus } from "../api/types";

export const MAX_LOADED_LOG_COMMITS = 4000;
export const LOG_ROW_HEIGHT = 24;

export function computeStatusSignature(s: RepoStatus): string {
  if (s.stateFingerprint) return s.stateFingerprint;
  const entries = s.entries.map((e) => `${e.path}:${e.indexStatus}:${e.worktreeStatus}`).sort().join(";");
  return `${s.branchHead}|${s.branchOid ?? "unborn"}|${s.ongoingOp}|${entries}`;
}

export function resolveInitialRepoId(repositories: RepoOverviewItem[]): string | null {
  return (repositories.find((r) => r.isActive) ?? repositories[0])?.record.worktreeId ?? null;
}

export function appendCappedCommits<T>(
  existing: T[],
  incoming: T[],
  hasMoreFromServer: boolean,
  cap = MAX_LOADED_LOG_COMMITS,
): { commits: T[]; capped: boolean; hasMore: boolean } {
  const remaining = Math.max(0, cap - existing.length);
  const slice = remaining > 0 ? incoming.slice(0, remaining) : [];
  const commits = existing.concat(slice);
  const overflowed = incoming.length > remaining;
  const capped = commits.length >= cap && (overflowed || hasMoreFromServer);
  return { commits, capped, hasMore: capped ? false : hasMoreFromServer };
}

export function shouldFlushDraftBeforeBranchChange(
  prevBranch: string | null,
  nextBranch: string,
  draftDirty: boolean,
): boolean {
  return prevBranch !== null && prevBranch !== nextBranch && draftDirty;
}

export interface DraftRefreshResolution {
  shouldUpdateEditor: boolean;
  nextMessage: string;
  nextAmend: boolean;
  clearSavedNonAmend: boolean;
  nextDraftDirty: boolean;
}

export function resolveDraftOnStatusRefresh(params: {
  prevBranch: string | null;
  nextBranch: string;
  currentMessage: string;
  currentAmend: boolean;
  draftDirty: boolean;
  loadedDraft: { message: string; amend: boolean } | null;
}): DraftRefreshResolution {
  const branchChanged = params.prevBranch !== null && params.prevBranch !== params.nextBranch;
  if (branchChanged) {
    return {
      shouldUpdateEditor: true,
      nextMessage: params.loadedDraft?.message ?? "",
      nextAmend: params.loadedDraft?.amend ?? false,
      clearSavedNonAmend: true,
      nextDraftDirty: false,
    };
  }
  if (!params.draftDirty && !params.currentMessage && params.loadedDraft) {
    return {
      shouldUpdateEditor: true,
      nextMessage: params.loadedDraft.message,
      nextAmend: params.loadedDraft.amend,
      clearSavedNonAmend: false,
      nextDraftDirty: false,
    };
  }
  return {
    shouldUpdateEditor: false,
    nextMessage: params.currentMessage,
    nextAmend: params.currentAmend,
    clearSavedNonAmend: false,
    nextDraftDirty: params.draftDirty,
  };
}
