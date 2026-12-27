import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import type * as T from "./types";
import { isAuthRequired, promptForGitAuth } from "./authPrompt.ts";
import { isVaultLocked, promptForVaultUnlock } from "./vaultPrompt.ts";

export interface DialogFilter {
  name: string;
  extensions: string[];
}

export function hasTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function pickFolder(title: string): Promise<string | null> {
  if (!hasTauriRuntime()) return null;
  const picked = await openDialog({ directory: true, multiple: false, title });
  return typeof picked === "string" ? picked : null;
}

export async function pickFile(title: string, filters?: DialogFilter[]): Promise<string | null> {
  if (!hasTauriRuntime()) return null;
  const picked = await openDialog({ directory: false, multiple: false, title, filters });
  return typeof picked === "string" ? picked : null;
}

export async function saveFile(title: string, defaultPath?: string, filters?: DialogFilter[]): Promise<string | null> {
  if (!hasTauriRuntime()) return null;
  const picked = await saveDialog({ title, defaultPath, filters });
  return typeof picked === "string" ? picked : null;
}

const MAX_AUTH_ATTEMPTS = 3;

/**
 * Invokes a Tauri command. Credential challenges from Git open the in-app login dialog and retry
 * the same command transparently. Locked-vault errors open the unlock dialog and retry as well.
 * `execute_plan` plans are single-use, so those are retried by `confirmAndExecutePlan` after
 * re-planning instead.
 */
const cmd = async <R>(name: string, args?: Record<string, unknown>): Promise<R> => {
  let attempt = 0;
  for (;;) {
    try {
      return await invoke<R>(name, args);
    } catch (err) {
      if (name !== "execute_plan" && isAuthRequired(err) && attempt < MAX_AUTH_ATTEMPTS) {
        attempt += 1;
        const worktreeId = args && typeof args.worktreeId === "string" ? args.worktreeId : null;
        await promptForGitAuth(err, attempt - 1, worktreeId ? { worktreeId } : undefined);
        continue;
      }
      if (name !== "execute_plan" && isVaultLocked(err) && attempt < MAX_AUTH_ATTEMPTS) {
        attempt += 1;
        await promptForVaultUnlock(err);
        continue;
      }
      throw err;
    }
  }
};
const plan = (request: Record<string, unknown>) => cmd<T.OperationPlanSummary>("plan_operation", { request });

export const api = {
  feedbackReport: (through?: number) => invoke<T.FeedbackReport>("feedback_report", { through: through ?? null }),
  saveFeedbackLog: (through: number) => invoke<string>("save_feedback_log", { through }),
  openFeedbackFolder: () => invoke<void>("open_feedback_folder"),
  recordUiFault: (kind: "vue" | "script" | "promise") => invoke<void>("record_ui_fault", { kind }),
  openWorkspace: () => cmd<T.OpenWorkspaceResult>("open_workspace"),
  listRepositories: () => cmd<T.RepoOverviewItem[]>("list_repositories"),
  addRepository: (path: string, trusted = false) => cmd<T.RepositoryRecord>("add_repository", { path, trusted }),
  initRepository: (dir: string) => cmd<T.RepositoryRecord>("init_repository", { dir }),
  cloneRepository: (url: string, dir: string) => cmd<T.RepositoryRecord>("clone_repository", { url, dir }),
  removeRepository: (worktreeId: string) => cmd<void>("remove_repository", { worktreeId }),
  trustRepository: (worktreeId: string, trusted: boolean) => cmd<void>("trust_repository", { worktreeId, trusted }),
  toggleFavorite: (worktreeId: string, isFavorite: boolean) => cmd<void>("toggle_favorite", { worktreeId, isFavorite }),
  setLiveWatch: (worktreeId: string, enable: boolean, replaceWorktreeId?: string) =>
    cmd<T.WatchChangeResult>("set_live_watch", { worktreeId, enable, replaceWorktreeId: replaceWorktreeId ?? null }),
  focusRepo: (worktreeId: string) => cmd<T.FocusRepoResult>("focus_repo", { worktreeId }),
  refreshSnapshot: (worktreeId: string, active = false) => cmd<T.RepoSnapshot>("refresh_snapshot", { worktreeId, active }),
  readStatus: (worktreeId: string, viewGen: number, includeIgnored = false) =>
    cmd<T.RepoStatus>("read_status", { worktreeId, viewGen, includeIgnored }),
  readSnapshotDetail: (worktreeId: string) => cmd<T.SnapshotDetail>("read_snapshot_detail", { worktreeId }),
  relocateRepository: (oldWorktreeId: string, newPath: string) =>
    cmd<T.RepositoryRecord>("relocate_repository", { oldWorktreeId, newPath }),
  expandUntrackedDir: (worktreeId: string, dirPrefix: string, viewGen: number) =>
    cmd<T.FileChangeEntry[]>("expand_untracked_dir", { worktreeId, dirPrefix, viewGen }),

  readLog: async (worktreeId: string, filter: T.LogFilter, viewGen: number, pageSize: number, onMessage?: (c: T.LogChunk) => void) => {
    const chunk = await cmd<T.LogChunk>("read_log", { worktreeId, filter, viewGen, pageSize });
    onMessage?.(chunk);
    return chunk;
  },
  readLogNextPage: async (queryId: string, viewGen: number, pageSize: number, onMessage?: (c: T.LogChunk) => void) => {
    const chunk = await cmd<T.LogChunk>("read_log_next_page", { queryId, viewGen, pageSize });
    onMessage?.(chunk);
    return chunk;
  },
  listLogAuthors: (worktreeId: string) => cmd<T.LogAuthor[]>("list_log_authors", { worktreeId }),
  readCommitDetail: (worktreeId: string, oid: string, parentIndex: number, viewGen: number) =>
    cmd<T.CommitDetail>("read_commit_detail", { worktreeId, oid, parentIndex, viewGen }),
  readDiff: async (worktreeId: string, target: T.DiffTarget, viewGen: number, onMessage?: (c: T.DiffChunk) => void) => {
    const chunk = await cmd<T.DiffChunk>("read_diff", { worktreeId, target, viewGen });
    onMessage?.(chunk);
    return chunk;
  },

  listBranches: (worktreeId: string) => cmd<T.BranchInfo[]>("list_branches", { worktreeId }),
  createBranch: (worktreeId: string, name: string, startPoint: string | null, checkout: boolean) =>
    cmd<void>("create_branch", { worktreeId, name, startPoint, checkout }),
  checkoutBranch: (worktreeId: string, name: string) => cmd<void>("checkout_branch", { worktreeId, name }),
  checkoutRemoteBranch: (worktreeId: string, remoteRef: string, localName: string) =>
    cmd<void>("checkout_remote_branch", { worktreeId, remoteRef, localName }),
  renameBranch: (worktreeId: string, oldName: string, newName: string) =>
    cmd<void>("rename_branch", { worktreeId, oldName, newName }),
  deleteLocalBranch: (worktreeId: string, name: string, force: boolean) =>
    cmd<void>("delete_local_branch", { worktreeId, name, force }),
  listRemotes: (worktreeId: string) => cmd<T.RemoteInfo[]>("list_remotes", { worktreeId }),
  addRemote: (worktreeId: string, name: string, url: string) => cmd<void>("add_remote", { worktreeId, name, url }),
  removeRemote: (worktreeId: string, name: string) => cmd<void>("remove_remote", { worktreeId, name }),
  setRemoteUrl: (worktreeId: string, name: string, url: string) => cmd<void>("set_remote_url", { worktreeId, name, url }),
  fetchSingleRepo: (worktreeId: string, remote?: string) => cmd<T.FetchOutcome>("fetch_single_repo", { worktreeId, remote: remote ?? null }),
  resolveRevision: (worktreeId: string, revSpec: string, viewGen: number) =>
    cmd<string | null>("resolve_revision", { worktreeId, revSpec, viewGen }),
  compareRevisions: (worktreeId: string, baseRev: string, targetRev: string, viewGen: number) =>
    cmd<T.RevisionComparison>("compare_revisions", { worktreeId, baseRev, targetRev, viewGen }),

  stagePaths: (worktreeId: string, paths: string[]) => cmd<void>("stage_paths", { worktreeId, paths }),
  stageTrackedOnly: (worktreeId: string) => cmd<void>("stage_tracked_only", { worktreeId }),
  stageAll: (worktreeId: string) => cmd<void>("stage_all", { worktreeId }),
  unstagePaths: (worktreeId: string, paths: string[]) => cmd<void>("unstage_paths", { worktreeId, paths }),
  stageHunk: (worktreeId: string, path: string, hunkId: string) => cmd<void>("stage_hunk", { worktreeId, path, hunkId }),
  unstageHunk: (worktreeId: string, path: string, hunkId: string) => cmd<void>("unstage_hunk", { worktreeId, path, hunkId }),
  stageLines: (worktreeId: string, path: string, lineSelections: Record<string, number[]>) =>
    cmd<void>("stage_lines", { worktreeId, path, lineSelections }),
  unstageLines: (worktreeId: string, path: string, lineSelections: Record<string, number[]>) =>
    cmd<void>("unstage_lines", { worktreeId, path, lineSelections }),
  stageIntentToAdd: (worktreeId: string, paths: string[]) => cmd<void>("stage_intent_to_add", { worktreeId, paths }),
  revertWorkingPaths: (worktreeId: string, paths: string[]) => cmd<void>("revert_working_paths", { worktreeId, paths }),

  mergeRef: (worktreeId: string, targetRef: string) => cmd<T.GitOpResult>("merge_ref", { worktreeId, targetRef }),
  rebaseOnto: (worktreeId: string, ontoRef: string) => cmd<T.GitOpResult>("rebase_onto", { worktreeId, ontoRef }),
  cherryPickCommit: (worktreeId: string, oid: string) => cmd<T.GitOpResult>("cherry_pick_commit", { worktreeId, oid }),
  revertCommit: (worktreeId: string, oid: string) => cmd<T.GitOpResult>("revert_commit", { worktreeId, oid }),
  continueOngoingOp: (worktreeId: string) => cmd<T.GitOpResult>("continue_ongoing_op", { worktreeId }),
  skipOngoingOp: (worktreeId: string) => cmd<T.GitOpResult>("skip_ongoing_op", { worktreeId }),
  abortOngoingOp: (worktreeId: string) => cmd<T.GitOpResult>("abort_ongoing_op", { worktreeId }),
  readConflictSides: (worktreeId: string, path: string) => cmd<T.ConflictSides>("read_conflict_sides", { worktreeId, path }),
  resolveConflict: (worktreeId: string, path: string, resolution: T.ConflictResolution, version: string) =>
    cmd<void>("resolve_conflict", { worktreeId, path, resolution, version }),

  listStashes: (worktreeId: string) => cmd<T.StashEntry[]>("list_stashes", { worktreeId }),
  readStashDetail: (worktreeId: string, reference: string) => cmd<T.StashDetail>("read_stash_detail", { worktreeId, reference }),
  stashSave: (worktreeId: string, message: string, includeUntracked: boolean, paths: string[]) =>
    cmd<string>("stash_save", { worktreeId, message, includeUntracked, paths }),
  stashApply: (worktreeId: string, reference: string, expectedOid: string) => cmd<T.StashApplyOutcome>("stash_apply", { worktreeId, reference, expectedOid }),
  stashPop: (worktreeId: string, reference: string, expectedOid: string) => cmd<T.StashApplyOutcome>("stash_pop", { worktreeId, reference, expectedOid }),
  stashDrop: (worktreeId: string, reference: string, expectedOid: string) => cmd<void>("stash_drop", { worktreeId, reference, expectedOid }),
  stashClear: (worktreeId: string) => cmd<void>("stash_clear", { worktreeId }),

  listShelves: (worktreeId: string) => cmd<T.ShelfSummary[]>("list_shelves", { worktreeId }),
  previewShelf: (worktreeId: string, shelfId: string) => cmd<T.ShelfEntry>("preview_shelf", { worktreeId, shelfId }),
  shelveChanges: (worktreeId: string, name: string, paths: string[]) => cmd<T.ShelfEntry>("shelve_changes", { worktreeId, name, paths }),
  unshelve: (worktreeId: string, shelfId: string, deleteAfter: boolean) => cmd<string>("unshelve", { worktreeId, shelfId, deleteAfter }),
  deleteShelf: (worktreeId: string, shelfId: string) => cmd<void>("delete_shelf", { worktreeId, shelfId }),
  renameShelf: (worktreeId: string, shelfId: string, newName: string) => cmd<void>("rename_shelf", { worktreeId, shelfId, newName }),
  importPatchToShelf: (worktreeId: string, name: string, patchText: string) =>
    cmd<T.ShelfEntry>("import_patch_to_shelf", { worktreeId, name, patchText }),

  listChangelists: (worktreeId: string) => cmd<T.ChangelistRecord[]>("list_changelists", { worktreeId }),
  createChangelist: (worktreeId: string, name: string) => cmd<T.ChangelistRecord>("create_changelist", { worktreeId, name }),
  renameChangelist: (worktreeId: string, changelistId: string, newName: string) =>
    cmd<void>("rename_changelist", { worktreeId, changelistId, newName }),
  deleteChangelist: (worktreeId: string, changelistId: string) => cmd<void>("delete_changelist", { worktreeId, changelistId }),
  setDefaultChangelist: (worktreeId: string, changelistId: string) => cmd<void>("set_default_changelist", { worktreeId, changelistId }),
  assignPathsToChangelist: (worktreeId: string, changelistId: string, paths: string[]) =>
    cmd<void>("assign_paths_to_changelist", { worktreeId, changelistId, paths }),

  listTags: (worktreeId: string) => cmd<T.TagInfo[]>("list_tags", { worktreeId }),
  createTag: (worktreeId: string, name: string, targetOid?: string | null, message?: string | null) =>
    cmd<void>("create_tag", { worktreeId, name, targetOid: targetOid ?? null, message: message ?? null }),
  deleteTag: (worktreeId: string, name: string) => cmd<void>("delete_tag", { worktreeId, name }),
  pushTag: (worktreeId: string, remote: string, name: string) => cmd<string>("push_tag", { worktreeId, remote, name }),

  readFileHistory: (worktreeId: string, path: string, viewGen: number, limit = 200) =>
    cmd<T.CommitRow[]>("read_file_history", { worktreeId, path, limit, viewGen }),
  readFileBlame: (worktreeId: string, path: string, viewGen: number, revOpt?: string | null) =>
    cmd<T.BlameLine[]>("read_file_blame", { worktreeId, path, revOpt: revOpt ?? null, viewGen }),
  listTreeAtRevision: (worktreeId: string, rev: string, dirPath: string | null, viewGen: number) =>
    cmd<T.TreeEntry[]>("list_tree_at_revision", { worktreeId, rev, dirPath, viewGen }),
  readBlobAtRevision: (worktreeId: string, rev: string, relPath: string, viewGen: number) =>
    cmd<T.BlobPreview>("read_blob_at_revision", { worktreeId, rev, relPath, viewGen }),
  readBlockHistory: (worktreeId: string, path: string, startLine: number, endLine: number, revOpt: string | null, viewGen: number) =>
    cmd<T.CommitRow[]>("read_block_history", { worktreeId, path, startLine, endLine, revOpt, viewGen }),
  readCombinedDiffs: (worktreeId: string, targets: T.DiffTarget[], viewGen: number) =>
    cmd<T.DiffResult[]>("read_combined_diffs", { worktreeId, targets, viewGen }),

  previewReset: (worktreeId: string, targetOid: string) => cmd<T.ResetPreview>("preview_reset", { worktreeId, targetOid }),
  readResetPage: (worktreeId: string, planId: string, offset: number) =>
    cmd<T.CommitRow[]>("read_reset_page", { worktreeId, planId, offset }),
  resetToCommit: (worktreeId: string, planId: string, mode: T.ResetMode) => cmd<string>("reset_to_commit", { worktreeId, planId, mode }),
  uncommitHead: (worktreeId: string) => cmd<T.UncommitOutcome>("uncommit_head", { worktreeId }),
  planInteractiveRebase: (worktreeId: string, baseOid: string) => cmd<T.InteractiveRebasePlan>("plan_interactive_rebase", { worktreeId, baseOid }),
  executeInteractiveRebase: (worktreeId: string, planId: string, items: T.RebaseTodoItem[]) =>
    cmd<T.GitOpResult>("execute_interactive_rebase", { worktreeId, planId, items }),
  rewordCommit: (worktreeId: string, oid: string, newMessage: string) => cmd<T.GitOpResult>("reword_commit", { worktreeId, oid, newMessage }),
  createFixupCommit: (worktreeId: string, targetOid: string) => cmd<string>("create_fixup_commit", { worktreeId, targetOid }),
  findCherryPickedOids: (worktreeId: string, upstreamRef: string, headRef: string) =>
    cmd<string[]>("find_cherry_picked_oids", { worktreeId, upstreamRef, headRef }),

  listWorktrees: (worktreeId: string) => cmd<T.WorktreeInfo[]>("list_worktrees", { worktreeId }),
  addWorktree: (worktreeId: string, targetPath: string, branchName: string, createBranch: boolean, startPoint: string | null, openAfter: boolean) =>
    cmd<T.WorktreeInfo>("add_worktree", { worktreeId, targetPath, branchName, createBranch, startPoint, openAfter }),
  removeWorktree: (worktreeId: string, targetPath: string, force: boolean) => cmd<void>("remove_worktree", { worktreeId, targetPath, force }),
  setWorktreeLock: (worktreeId: string, targetPath: string, locked: boolean, reason: string | null) =>
    cmd<void>("set_worktree_lock", { worktreeId, targetPath, locked, reason }),
  pruneWorktrees: (worktreeId: string) => cmd<string>("prune_worktrees", { worktreeId }),
  inspectRepoCapabilities: (worktreeId: string) => cmd<T.RepoCapabilities>("inspect_repo_capabilities", { worktreeId }),
  listLfsFiles: (worktreeId: string) => cmd<T.LfsFileInfo[]>("list_lfs_files", { worktreeId }),
  lfsPull: (worktreeId: string) => cmd<string>("lfs_pull", { worktreeId }),
  lfsFetch: (worktreeId: string) => cmd<string>("lfs_fetch", { worktreeId }),
  lfsPrune: (worktreeId: string) => cmd<string>("lfs_prune", { worktreeId }),
  unshallowRepo: (worktreeId: string) => cmd<string>("unshallow_repo", { worktreeId }),
  updateSubmodules: (worktreeId: string, init: boolean, recursive: boolean) => cmd<string>("update_submodules", { worktreeId, init, recursive }),
  setSparseCheckout: (worktreeId: string, patterns: string[]) => cmd<string[]>("set_sparse_checkout", { worktreeId, patterns }),
  readExcludeFile: (worktreeId: string) => cmd<string>("read_exclude_file", { worktreeId }),
  writeExcludeFile: (worktreeId: string, content: string) => cmd<void>("write_exclude_file", { worktreeId, content }),

  createPatch: (worktreeId: string, paths: string[]) => cmd<string>("create_patch", { worktreeId, paths }),
  applyPatchText: (worktreeId: string, patchText: string, threeWay: boolean) => cmd<string>("apply_patch_text", { worktreeId, patchText, threeWay }),
  readGpgConfig: (worktreeId: string) => cmd<T.GpgConfig>("read_gpg_config", { worktreeId }),
  writeGpgConfig: (worktreeId: string, cfg: T.GpgConfig) => cmd<void>("write_gpg_config", { worktreeId, cfg }),
  readRepoUserIdentity: (worktreeId: string) => cmd<T.RepoUserIdentityConfig>("read_repo_user_identity", { worktreeId }),
  writeRepoUserIdentity: (worktreeId: string, input: T.UpdateRepoUserIdentityInput) =>
    cmd<T.RepoUserIdentityConfig>("write_repo_user_identity", { worktreeId, input }),
  listRepoHooks: (worktreeId: string) => cmd<T.RepoHooksOverview>("list_repo_hooks", { worktreeId }),
  readRepoHook: (worktreeId: string, name: string) => cmd<T.GitHookDetail>("read_repo_hook", { worktreeId, name }),
  writeRepoHook: (worktreeId: string, name: string, content: string, enabled: boolean) =>
    cmd<T.GitHookDetail>("write_repo_hook", { worktreeId, name, content, enabled }),
  setRepoHookEnabled: (worktreeId: string, name: string, enabled: boolean) =>
    cmd<T.GitHookSummary>("set_repo_hook_enabled", { worktreeId, name, enabled }),
  deleteRepoHook: (worktreeId: string, name: string) => cmd<void>("delete_repo_hook", { worktreeId, name }),
  setRepoHooksPath: (worktreeId: string, hooksPath: string) =>
    cmd<T.RepoHooksOverview>("set_repo_hooks_path", { worktreeId, hooksPath }),
  getRemoteReviewUrl: (worktreeId: string) => cmd<T.RemoteReviewUrl | null>("get_remote_review_url", { worktreeId }),
  launchExternalDiff: (worktreeId: string, relPath: string) => cmd<void>("launch_external_diff", { worktreeId, relPath }),
  openExternalUrl: (url: string) => cmd<void>("open_external_url", { url }),
  revealInFileManager: (worktreeId: string, relPath: string) => cmd<void>("reveal_in_file_manager", { worktreeId, relPath }),

  getVaultStatus: () => cmd<T.VaultStatus>("get_vault_status"),
  initializeVault: (masterPassword: string) => invoke<T.VaultStatus>("initialize_vault", { masterPassword }),
  unlockVault: (masterPassword: string) => invoke<T.VaultStatus>("unlock_vault", { masterPassword }),
  lockVault: () => cmd<T.VaultStatus>("lock_vault"),
  changeVaultPassword: (currentPassword: string, newPassword: string) =>
    invoke<T.VaultStatus>("change_vault_password", { currentPassword, newPassword }),
  resetVault: () => cmd<T.VaultStatus>("reset_vault"),
  validateCredentialVaultFile: (srcPath: string) =>
    cmd<void>("validate_credential_vault_file", { srcPath }),
  exportCredentialVault: (destPath: string) => cmd<string>("export_credential_vault", { destPath }),
  importCredentialVault: (srcPath: string, importPassword: string | null = null, localPassword: string | null = null) =>
    invoke<T.VaultImportResult>("import_credential_vault", { srcPath, importPassword, localPassword }),
  listAccountProfiles: () => cmd<T.AccountProfileView[]>("list_account_profiles"),
  saveAccountProfile: (input: T.SaveAccountProfileInput) => cmd<T.AccountProfileView>("save_account_profile", { input }),
  deleteAccountProfile: (accountId: string, purgeOsCredential = false) =>
    cmd<void>("delete_account_profile", { accountId, purgeOsCredential }),
  getRepoCredentialState: (worktreeId: string) => cmd<T.RepoCredentialState>("get_repo_credential_state", { worktreeId }),
  switchRepoAccount: (worktreeId: string, accountId: string | null) =>
    cmd<T.RepoCredentialState>("switch_repo_account", { worktreeId, accountId }),
  setRepoUseHttpPath: (worktreeId: string, enabled: boolean | null) =>
    cmd<T.RepoCredentialState>("set_repo_use_http_path", { worktreeId, enabled }),
  purgeRepoOsCredentials: (worktreeId: string, username: string | null = null, includeHostLevel = false) =>
    cmd<string>("purge_repo_os_credentials", { worktreeId, username, includeHostLevel }),
  testRepoRemoteAuth: (worktreeId: string) => cmd<string>("test_repo_remote_auth", { worktreeId }),
  getForkWorkflowStatus: (worktreeId: string) => cmd<T.ForkWorkflowStatus>("get_fork_workflow_status", { worktreeId }),
  syncWithUpstream: (worktreeId: string, mode: "ff" | "rebase") => cmd<string>("sync_with_upstream", { worktreeId, mode }),
  listGitHubPullRequests: (worktreeId: string, stateFilter: T.ReviewFilter = "open", page = 1) =>
    cmd<T.PullRequestListResult>("list_github_pull_requests", { worktreeId, stateFilter, page }),
  listGitLabMergeRequests: (worktreeId: string, stateFilter: T.ReviewFilter = "open", page = 1) =>
    cmd<T.PullRequestListResult>("list_gitlab_merge_requests", { worktreeId, stateFilter, page }),
  createGitHubPullRequest: (worktreeId: string, project: string, input: T.CreatePullRequestInput) =>
    cmd<T.CreatedPullRequest>("create_github_pull_request", { worktreeId, project, input }),
  createGitLabMergeRequest: (worktreeId: string, project: string, input: T.CreatePullRequestInput) =>
    cmd<T.CreatedPullRequest>("create_gitlab_merge_request", { worktreeId, project, input }),

  planCommit: (p: { worktreeId: string; mode: T.CommitMode; selections: T.PathSelection[]; message: string; amend: boolean; andPush: boolean; noVerify?: boolean }) =>
    plan({ kind: "commit", ...p }),
  planPush: (p: { worktreeId: string; remote: string; localBranch: string; setUpstream: boolean; forceWithLease?: boolean; noVerify?: boolean; expectedRemoteOid?: string | null; targetCommitOid?: string | null }) =>
    plan({ kind: "push", ...p }),
  planUpdateFf: (worktreeId: string) => plan({ kind: "updateFf", worktreeId }),
  planBatchFetch: (worktreeIds: string[]) => plan({ kind: "batchFetch", worktreeIds }),
  planBatchCheckout: (worktreeIds: string[], branchName: string, createIfMissing: boolean) =>
    plan({ kind: "batchCheckout", worktreeIds, branchName, createIfMissing }),
  planBatchCommit: (items: T.BatchCommitTarget[]) => plan({ kind: "batchCommit", items }),
  planBatchPush: (worktreeIds: string[]) => plan({ kind: "batchPush", worktreeIds }),
  planRaw: (request: Record<string, unknown>) => plan(request),
  executePlan: (planId: string, onMessage: (evt: T.PlanProgressEvent) => void) => {
    const onProgress = new Channel<T.PlanProgressEvent>();
    onProgress.onmessage = onMessage;
    return cmd<T.PlanProgressEvent>("execute_plan", { planId, onProgress });
  },

  cancelTask: (taskId: string) => cmd<boolean>("cancel_task", { taskId }),
  saveViewState: (worktreeId: string, viewState: T.ViewStateRecord) => cmd<void>("save_view_state", { worktreeId, viewState }),
  saveDraft: (worktreeId: string, branchName: string, message: string, amend: boolean) =>
    cmd<void>("save_draft", { worktreeId, branchName, message, amend }),
  loadDraft: (worktreeId: string, branchName: string) => cmd<T.DraftRecord | null>("load_draft", { worktreeId, branchName }),
  listCommitMessageHistory: (worktreeId: string) => cmd<T.CommitMessageHistoryEntry[]>("list_commit_message_history", { worktreeId }),
  listOperationLogs: (worktreeId?: string, limit = 100) => cmd<T.OperationLogRecord[]>("list_operation_logs", { worktreeId: worktreeId ?? null, limit }),
  getSettings: () => cmd<T.AppSettings>("get_settings"),
  updateSettings: (settings: T.AppSettings) => cmd<void>("update_settings", { settings }),
  checkRecovery: (worktreeId: string) => cmd<[T.RecoveryRecord, T.RecoveryDiagnosis][]>("check_recovery", { worktreeId }),
  applyRecovery: (worktreeId: string, recordId: string) => cmd<T.RecoveryDiagnosis>("apply_recovery", { worktreeId, recordId }),
  dismissRecovery: (recordId: string) => cmd<void>("dismiss_recovery", { recordId }),
  getDiagnostics: () => cmd<T.DiagnosticsSnapshot>("get_diagnostics"),
  clearCaches: () => cmd<void>("clear_caches"),
  onRepoSummaryStale: (handler: (payload: { worktreeId: string; degraded: string | null }) => void) =>
    listen<{ worktreeId: string; degraded: string | null }>("repo-summary-stale", (e) => handler(e.payload)),
};
