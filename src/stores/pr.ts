import { reactive, watch } from "vue";
import { api } from "../api/tauri";
import type {
  CreatedPullRequest, CreatePullRequestInput, ForkWorkflowStatus, GitHubPullRequestItem, ReviewFilter,
} from "../api/types";
import { t } from "../i18n/index";
import { localizeError } from "../i18n/errorMessages";
import { validateConventionalTitle } from "../utils/prFormat";
import { state } from "./state";
import { pushToast } from "./toast";
import { refreshActiveRepo } from "./workspace";

let prListSeq = 0;
let forkSeq = 0;

export const prState = reactive({
  forkStatus: null as ForkWorkflowStatus | null,
  forkLoading: false,
  forkError: null as string | null,
  syncing: false,
  repoFullName: "",
  authenticatedAs: null as string | null,
  items: [] as GitHubPullRequestItem[],
  stateFilter: "open" as ReviewFilter,
  page: 1,
  hasMore: false,
  listLoading: false,
  listError: null as string | null,
  creatingPr: false,
  createError: null as string | null,
  lastCreated: null as CreatedPullRequest | null,
});

export function resetPrState(): void {
  prListSeq += 1;
  forkSeq += 1;
  prState.forkStatus = null;
  prState.forkLoading = false;
  prState.forkError = null;
  prState.syncing = false;
  prState.repoFullName = "";
  prState.authenticatedAs = null;
  prState.items = [];
  prState.stateFilter = "open";
  prState.page = 1;
  prState.hasMore = false;
  prState.listLoading = false;
  prState.listError = null;
  prState.creatingPr = false;
  prState.createError = null;
  prState.lastCreated = null;
}

watch(() => [state.activeWorktreeId, state.viewGen], resetPrState, { flush: "sync" });

export async function loadForkWorkflowStatus(worktreeId = state.activeWorktreeId): Promise<ForkWorkflowStatus | null> {
  if (worktreeId !== state.activeWorktreeId) return null;
  const seq = ++forkSeq;
  if (!worktreeId || !state.tauriAvailable) {
    prState.forkStatus = null;
    prState.forkError = null;
    prState.forkLoading = false;
    return null;
  }
  prState.forkLoading = true;
  prState.forkError = null;
  try {
    const res = await api.getForkWorkflowStatus(worktreeId);
    if (seq !== forkSeq) return null;
    prState.forkStatus = res ?? null;
    return prState.forkStatus;
  } catch (err) {
    if (seq === forkSeq) {
      prState.forkStatus = null;
      const msg = localizeError(err);
      prState.forkError = msg;
      pushToast({ kind: "error", title: t("pr.toastForkError"), detail: msg });
    }
    return null;
  } finally {
    if (seq === forkSeq) prState.forkLoading = false;
  }
}

export async function loadPullRequests(
  worktreeId = state.activeWorktreeId,
  stateFilter: ReviewFilter = prState.stateFilter,
  page = 1,
): Promise<GitHubPullRequestItem[]> {
  if (worktreeId !== state.activeWorktreeId) return [];
  const seq = ++prListSeq;
  prState.stateFilter = stateFilter;
  prState.hasMore = false;
  prState.page = page;
  if (!worktreeId || !state.tauriAvailable) {
    prState.items = [];
    prState.listError = null;
    prState.listLoading = false;
    return [];
  }
  prState.listLoading = true;
  prState.listError = null;
  try {
    const target = prState.forkStatus?.targetRepo;
    const res = target?.host === "gitlab.com"
      ? await api.listGitLabMergeRequests(worktreeId, stateFilter, page)
      : await api.listGitHubPullRequests(worktreeId, stateFilter, page);
    if (seq !== prListSeq) return [];
    if (target && res && res.repoFullName !== `${target.owner}/${target.repo}`) {
      throw new Error(t("pr.targetChanged"));
    }
    if (res) {
      prState.hasMore = Boolean(res.hasMore);
      prState.repoFullName = res.repoFullName;
      prState.authenticatedAs = res.authenticatedAs;
      prState.items = Array.isArray(res.items) ? res.items : [];
    } else {
      prState.items = [];
    }
    return prState.items;
  } catch (err) {
    if (seq === prListSeq) {
      prState.items = [];
      prState.repoFullName = "";
      prState.authenticatedAs = null;
      const msg = localizeError(err);
      prState.listError = msg;
      pushToast({ kind: "error", title: t("pr.toastLoadError"), detail: msg });
    }
    return [];
  } finally {
    if (seq === prListSeq) prState.listLoading = false;
  }
}

export async function syncWithUpstream(worktreeId: string, mode: "ff" | "rebase"): Promise<string | null> {
  if (!state.tauriAvailable || worktreeId !== state.activeWorktreeId || prState.syncing) return null;
  const gen = state.viewGen;
  prState.syncing = true;
  prState.forkError = null;
  try {
    const summary = await api.syncWithUpstream(worktreeId, mode);
    if (gen !== state.viewGen || worktreeId !== state.activeWorktreeId) return null;
    await Promise.allSettled([loadForkWorkflowStatus(worktreeId), refreshActiveRepo()]);
    if (gen !== state.viewGen || worktreeId !== state.activeWorktreeId) return null;
    pushToast({ kind: "success", title: t("pr.toastSyncSuccess"), detail: summary });
    return summary;
  } catch (err) {
    if (gen !== state.viewGen || worktreeId !== state.activeWorktreeId) return null;
    const msg = localizeError(err);
    prState.forkError = msg;
    pushToast({ kind: "error", title: t("pr.toastSyncError"), detail: msg });
    return null;
  } finally {
    if (gen === state.viewGen && worktreeId === state.activeWorktreeId) prState.syncing = false;
  }
}

export async function createPullRequest(
  worktreeId: string,
  input: CreatePullRequestInput,
): Promise<CreatedPullRequest | null> {
  const check = validateConventionalTitle(input.title);
  if (!check.valid) {
    const msg = t("pr.toastInvalidTitle");
    prState.createError = msg;
    pushToast({ kind: "error", title: msg });
    return null;
  }
  if (!state.tauriAvailable || worktreeId !== state.activeWorktreeId || prState.creatingPr) return null;
  const gen = state.viewGen;
  prState.creatingPr = true;
  prState.createError = null;
  try {
    const workflow = prState.forkStatus;
    if (!workflow?.targetRepo || prState.forkLoading) throw new Error(t("pr.targetChanged"));
    const { host, owner, repo } = workflow.targetRepo;
    const project = `${host}/${owner}/${repo}`;
    const source = workflow.forkRepo ? `${workflow.forkRepo.owner}:${workflow.currentBranch}` : workflow.currentBranch;
    const pinned = { ...input, head: input.head?.trim() || (workflow.detached ? null : source) };
    const created = host === "gitlab.com"
      ? await api.createGitLabMergeRequest(worktreeId, project, pinned)
      : await api.createGitHubPullRequest(worktreeId, project, pinned);
    if (gen !== state.viewGen || worktreeId !== state.activeWorktreeId) return null;
    prState.lastCreated = created;
    pushToast({
      kind: "success",
      title: t(host === "gitlab.com" ? "mr.created" : "pr.toastCreateSuccess", { number: created.number }),
      detail: created.title,
    });
    void loadPullRequests(worktreeId, "open");
    return created;
  } catch (err) {
    if (gen !== state.viewGen || worktreeId !== state.activeWorktreeId) return null;
    const msg = localizeError(err);
    prState.createError = msg;
    pushToast({ kind: "error", title: t("pr.toastCreateError"), detail: msg });
    return null;
  } finally {
    if (gen === state.viewGen && worktreeId === state.activeWorktreeId) prState.creatingPr = false;
  }
}

export function openGitHubPrModal(tab: "list" | "create" = "list"): void {
  if (!state.activeWorktreeId) return;
  prState.createError = null;
  prState.lastCreated = null;
  state.modal = { kind: "githubPr", prTab: tab };
}
