use git_core::commit::{RecoveryDiagnosis, RecoveryRecord};
use git_core::config::{GpgConfig, RemoteReviewUrl};
use git_core::diff::{DiffResult, DiffTarget};
use git_core::log::{BlameLine, BlobPreview, CommitDetail, CommitRow, LogFilter, RevisionComparison, TreeEntry};
use git_core::ops::{ConflictResolution, ConflictSides, GitOpResult};
use git_core::refs::{BranchInfo, RemoteInfo, TagInfo};
use git_core::remote::FetchOutcome;
use git_core::rewrite::{InteractiveRebasePlan, RebaseTodoItem, ResetMode, ResetPreview, UncommitOutcome};
use git_core::stash::{StashApplyOutcome, StashEntry};
use git_core::status::{FileChangeEntry, RepoStatus};
use git_core::worktree::{LfsFileInfo, RepoCapabilities, WorktreeInfo};
use git_core::GitError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use storage::{
    AppSettings, ChangelistRecord, CommitMessageHistoryEntry, DraftRecord, OperationLogRecord, RepoSnapshot, RepositoryRecord, ShelfEntry,
    ShelfSummary, ViewStateRecord,
};
use tauri::ipc::Channel;
use tauri::State;
use workspace::{
    BlockHistoryParams, DiagnosticsSnapshot, DiffChunk, FocusRepoResult, LogChunk, OperationPlanRequest, OperationPlanSummary,
    PlanProgressEvent, RepoOverviewItem, SnapshotDetail, TaskPriority, WatchChangeResult, WorkspaceError, WorkspaceManager,
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub struct AppState {
    pub workspace: Arc<WorkspaceManager>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitAuthChallenge {
    pub host: String,
    pub protocol: String,
    pub method: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandErrorPayload {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth: Option<GitAuthChallenge>,
}

impl From<WorkspaceError> for CommandErrorPayload {
    fn from(value: WorkspaceError) -> Self {
        let auth = match &value {
            WorkspaceError::Git(GitError::AuthRequired {
                host, protocol, method, ..
            }) => Some(GitAuthChallenge {
                host: host.clone(),
                protocol: protocol.clone(),
                method: method.clone(),
            }),
            _ => None,
        };
        Self {
            code: value.code().to_string(),
            message: value.to_string(),
            auth,
        }
    }
}

type CmdResult<T> = Result<T, CommandErrorPayload>;

fn io_err(e: std::io::Error) -> CommandErrorPayload {
    CommandErrorPayload {
        code: "IO_ERROR".into(),
        message: e.to_string(),
        auth: None,
    }
}

fn spawn_detached(mut cmd: Command) -> CmdResult<()> {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map_err(io_err)?;
    Ok(())
}

async fn run_blocking<T, F>(ws: Arc<WorkspaceManager>, f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce(&WorkspaceManager) -> workspace::WorkspaceResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(move || f(&ws))
        .await
        .map_err(|_| CommandErrorPayload {
            code: "VALIDATION".into(),
            message: "Background command task panicked".into(),
            auth: None,
        })?
        .map_err(Into::into)
}

macro_rules! sync_cmd {
    ($name:ident ( $($arg:ident : $ty:ty),* $(,)? ) -> $ret:ty => |$ws:ident| $body:expr) => {
        #[tauri::command]
        pub fn $name(state: State<'_, AppState>, $($arg: $ty),*) -> CmdResult<$ret> {
            let $ws = &state.workspace;
            Ok($body?)
        }
    };
}

macro_rules! async_cmd {
    ($name:ident ( $($arg:ident : $ty:ty),* $(,)? ) -> $ret:ty => |$ws:ident| $body:expr) => {
        #[tauri::command]
        pub async fn $name(state: State<'_, AppState>, $($arg: $ty),*) -> CmdResult<$ret> {
            let $ws = &state.workspace;
            Ok($body.await?)
        }
    };
}

macro_rules! blocking_cmd {
    ($name:ident ( $($arg:ident : $ty:ty),* $(,)? ) -> $ret:ty => |$ws:ident| $body:expr) => {
        #[tauri::command]
        pub async fn $name(state: State<'_, AppState>, $($arg: $ty),*) -> CmdResult<$ret> {
            run_blocking(Arc::clone(&state.workspace), move |$ws| $body).await
        }
    };
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenWorkspaceResult {
    pub repositories: Vec<RepoOverviewItem>,
    pub settings: AppSettings,
    pub diagnostics: DiagnosticsSnapshot,
}

#[tauri::command]
pub fn open_workspace(state: State<'_, AppState>) -> CmdResult<OpenWorkspaceResult> {
    Ok(OpenWorkspaceResult {
        repositories: state.workspace.list_repositories()?,
        settings: state.workspace.get_settings()?,
        diagnostics: state.workspace.get_diagnostics()?,
    })
}

// --- Workspace, Repositories & Settings ---

sync_cmd!(list_repositories() -> Vec<RepoOverviewItem> => |ws| ws.list_repositories());
blocking_cmd!(add_repository(path: String, trusted: Option<bool>) -> RepositoryRecord => |ws| ws.add_repository(&PathBuf::from(path.trim()), trusted.unwrap_or(false)));
blocking_cmd!(init_repository(dir: String) -> RepositoryRecord => |ws| ws.init_repository(&PathBuf::from(dir.trim())));
blocking_cmd!(clone_repository(url: String, dir: String) -> RepositoryRecord => |ws| ws.clone_repository(url.trim(), &PathBuf::from(dir.trim())));
blocking_cmd!(relocate_repository(old_worktree_id: String, new_path: String) -> RepositoryRecord => |ws| ws.relocate_repository(&old_worktree_id, &PathBuf::from(new_path.trim())));
sync_cmd!(remove_repository(worktree_id: String) -> () => |ws| ws.remove_repository(&worktree_id));
sync_cmd!(trust_repository(worktree_id: String, trusted: bool) -> () => |ws| ws.trust_repository(&worktree_id, trusted));
sync_cmd!(toggle_favorite(worktree_id: String, is_favorite: bool) -> () => |ws| ws.toggle_favorite(&worktree_id, is_favorite));
sync_cmd!(set_live_watch(worktree_id: String, enable: bool, replace_worktree_id: Option<String>) -> WatchChangeResult => |ws| ws.set_live_watch(&worktree_id, enable, replace_worktree_id.as_deref()));
sync_cmd!(focus_repo(worktree_id: String) -> FocusRepoResult => |ws| ws.focus_repo(&worktree_id));
sync_cmd!(cancel_task(task_id: String) -> bool => |ws| ws.cancel_task(&task_id));
sync_cmd!(save_view_state(worktree_id: String, view_state: ViewStateRecord) -> () => |ws| ws.save_view_state(&worktree_id, &view_state));
sync_cmd!(save_draft(worktree_id: String, branch_name: String, message: String, amend: bool) -> () => |ws| ws.save_draft(&worktree_id, &branch_name, &message, amend));
sync_cmd!(load_draft(worktree_id: String, branch_name: String) -> Option<DraftRecord> => |ws| ws.load_draft(&worktree_id, &branch_name));
sync_cmd!(list_commit_message_history(worktree_id: String) -> Vec<CommitMessageHistoryEntry> => |ws| ws.list_commit_message_history(&worktree_id));
sync_cmd!(list_operation_logs(worktree_id: Option<String>, limit: Option<usize>) -> Vec<OperationLogRecord> => |ws| ws.list_operation_logs(worktree_id.as_deref(), limit.unwrap_or(100)));
sync_cmd!(get_settings() -> AppSettings => |ws| ws.get_settings());
sync_cmd!(update_settings(settings: AppSettings) -> () => |ws| ws.update_settings(&settings));
blocking_cmd!(check_recovery(worktree_id: String) -> Vec<(RecoveryRecord, RecoveryDiagnosis)> => |ws| ws.check_recovery(&worktree_id));
async_cmd!(apply_recovery(worktree_id: String, record_id: String) -> RecoveryDiagnosis => |ws| ws.apply_recovery_by_id(&worktree_id, &record_id));
sync_cmd!(dismiss_recovery(record_id: String) -> () => |ws| ws.dismiss_recovery(&record_id));
sync_cmd!(get_diagnostics() -> DiagnosticsSnapshot => |ws| ws.get_diagnostics());
sync_cmd!(clear_caches() -> () => |ws| ws.clear_caches());

// --- Status, Log, Diff & Review Reads ---

async_cmd!(refresh_snapshot(worktree_id: String, active: Option<bool>) -> RepoSnapshot => |ws| ws.refresh_snapshot(&worktree_id, if active.unwrap_or(false) { TaskPriority::Active } else { TaskPriority::Background }));
async_cmd!(read_status(worktree_id: String, view_gen: u64, include_ignored: Option<bool>) -> RepoStatus => |ws| ws.read_status(&worktree_id, view_gen, include_ignored.unwrap_or(false)));
async_cmd!(read_snapshot_detail(worktree_id: String) -> SnapshotDetail => |ws| ws.read_snapshot_detail(&worktree_id));
async_cmd!(expand_untracked_dir(worktree_id: String, dir_prefix: String, view_gen: u64) -> Vec<FileChangeEntry> => |ws| ws.expand_untracked_dir(&worktree_id, dir_prefix, view_gen));
async_cmd!(read_log(worktree_id: String, filter: LogFilter, view_gen: u64, page_size: Option<usize>) -> LogChunk => |ws| ws.open_log_stream(&worktree_id, filter, view_gen, page_size.unwrap_or(200)));
async_cmd!(read_log_next_page(query_id: String, view_gen: u64, page_size: Option<usize>) -> LogChunk => |ws| ws.read_log_next_page(&query_id, view_gen, page_size.unwrap_or(200)));
async_cmd!(read_commit_detail(worktree_id: String, oid: String, parent_index: usize, view_gen: u64) -> CommitDetail => |ws| ws.read_commit_detail(&worktree_id, &oid, parent_index, view_gen));
async_cmd!(read_diff(worktree_id: String, target: DiffTarget, view_gen: u64) -> DiffChunk => |ws| ws.read_diff(&worktree_id, target, view_gen));
async_cmd!(resolve_revision(worktree_id: String, rev_spec: String, view_gen: u64) -> Option<String> => |ws| ws.resolve_revision(&worktree_id, &rev_spec, view_gen));
async_cmd!(compare_revisions(worktree_id: String, base_rev: String, target_rev: String, view_gen: u64) -> RevisionComparison => |ws| ws.compare_revisions(&worktree_id, &base_rev, &target_rev, view_gen));
async_cmd!(read_file_history(worktree_id: String, path: String, limit: Option<usize>, view_gen: u64) -> Vec<CommitRow> => |ws| ws.read_file_history(&worktree_id, path, limit.unwrap_or(200), view_gen));
async_cmd!(read_file_blame(worktree_id: String, path: String, rev_opt: Option<String>, view_gen: u64) -> Vec<BlameLine> => |ws| ws.read_file_blame(&worktree_id, path, rev_opt, view_gen));
async_cmd!(list_tree_at_revision(worktree_id: String, rev: String, dir_path: Option<String>, view_gen: u64) -> Vec<TreeEntry> => |ws| ws.list_tree_at_revision(&worktree_id, rev, dir_path, view_gen));
async_cmd!(read_blob_at_revision(worktree_id: String, rev: String, rel_path: String, view_gen: u64) -> BlobPreview => |ws| ws.read_blob_at_revision(&worktree_id, rev, rel_path, view_gen));
async_cmd!(read_block_history(worktree_id: String, path: String, start_line: usize, end_line: usize, rev_opt: Option<String>, view_gen: u64) -> Vec<CommitRow> => |ws| ws.read_block_history(&worktree_id, BlockHistoryParams { path, start_line, end_line, rev_opt, limit: 100, expected_view_gen: view_gen }));
async_cmd!(read_combined_diffs(worktree_id: String, targets: Vec<DiffTarget>, view_gen: u64) -> Vec<DiffResult> => |ws| ws.read_combined_diffs(&worktree_id, targets, view_gen));

// --- Branches, Remotes, Tags & Staging ---

async_cmd!(list_branches(worktree_id: String) -> Vec<BranchInfo> => |ws| ws.list_branches(&worktree_id));
async_cmd!(create_branch(worktree_id: String, name: String, start_point: Option<String>, checkout: bool) -> () => |ws| ws.create_branch(&worktree_id, &name, start_point, checkout));
async_cmd!(checkout_branch(worktree_id: String, name: String) -> () => |ws| ws.checkout_branch(&worktree_id, &name));
async_cmd!(checkout_remote_branch(worktree_id: String, remote_ref: String, local_name: String) -> () => |ws| ws.checkout_remote_branch(&worktree_id, &remote_ref, &local_name));
async_cmd!(rename_branch(worktree_id: String, old_name: String, new_name: String) -> () => |ws| ws.rename_branch(&worktree_id, &old_name, &new_name));
async_cmd!(delete_local_branch(worktree_id: String, name: String, force: bool) -> () => |ws| ws.delete_local_branch(&worktree_id, name, force));
async_cmd!(list_remotes(worktree_id: String) -> Vec<RemoteInfo> => |ws| ws.list_remotes(&worktree_id));
async_cmd!(add_remote(worktree_id: String, name: String, url: String) -> () => |ws| ws.add_remote(&worktree_id, &name, &url));
async_cmd!(remove_remote(worktree_id: String, name: String) -> () => |ws| ws.remove_remote(&worktree_id, &name));
async_cmd!(set_remote_url(worktree_id: String, name: String, url: String) -> () => |ws| ws.set_remote_url(&worktree_id, &name, &url));
async_cmd!(fetch_single_repo(worktree_id: String, remote: Option<String>) -> FetchOutcome => |ws| ws.fetch_single_repo(&worktree_id, remote));

blocking_cmd!(set_git_credentials(host: String, protocol: Option<String>, username: String, password: String, remember: Option<bool>) -> () => |ws| ws.set_git_credentials(&host, protocol.as_deref().unwrap_or("https"), &username, &password, remember.unwrap_or(false)));

#[tauri::command]
pub fn clear_git_credentials(state: State<'_, AppState>) -> CmdResult<()> {
    state.workspace.clear_git_credentials();
    Ok(())
}
async_cmd!(list_tags(worktree_id: String) -> Vec<TagInfo> => |ws| ws.list_tags(&worktree_id));
async_cmd!(create_tag(worktree_id: String, name: String, target_oid: Option<String>, message: Option<String>) -> () => |ws| ws.create_tag(&worktree_id, name, target_oid, message));
async_cmd!(delete_tag(worktree_id: String, name: String) -> () => |ws| ws.delete_tag(&worktree_id, name));
async_cmd!(push_tag(worktree_id: String, remote: String, name: String) -> String => |ws| ws.push_tag(&worktree_id, remote, name));
async_cmd!(stage_paths(worktree_id: String, paths: Vec<String>) -> () => |ws| ws.stage_paths(&worktree_id, paths));
async_cmd!(stage_tracked_only(worktree_id: String) -> () => |ws| ws.stage_tracked_only(&worktree_id));
async_cmd!(stage_all(worktree_id: String) -> () => |ws| ws.stage_all(&worktree_id));
async_cmd!(unstage_paths(worktree_id: String, paths: Vec<String>) -> () => |ws| ws.unstage_paths(&worktree_id, paths));
async_cmd!(stage_hunk(worktree_id: String, path: String, hunk_id: String) -> () => |ws| ws.stage_hunk(&worktree_id, path, hunk_id));
async_cmd!(unstage_hunk(worktree_id: String, path: String, hunk_id: String) -> () => |ws| ws.unstage_hunk(&worktree_id, path, hunk_id));
async_cmd!(stage_lines(worktree_id: String, path: String, line_selections: BTreeMap<String, Vec<usize>>) -> () => |ws| ws.stage_lines(&worktree_id, path, line_selections));
async_cmd!(unstage_lines(worktree_id: String, path: String, line_selections: BTreeMap<String, Vec<usize>>) -> () => |ws| ws.unstage_lines(&worktree_id, path, line_selections));
async_cmd!(stage_intent_to_add(worktree_id: String, paths: Vec<String>) -> () => |ws| ws.stage_intent_to_add(&worktree_id, paths));
async_cmd!(revert_working_paths(worktree_id: String, paths: Vec<String>) -> () => |ws| ws.revert_working_paths(&worktree_id, paths));

// --- Merge, Rebase, Conflicts, Stash, Shelf & Changelists ---

async_cmd!(merge_ref(worktree_id: String, target_ref: String) -> GitOpResult => |ws| ws.merge_ref(&worktree_id, target_ref));
async_cmd!(rebase_onto(worktree_id: String, onto_ref: String) -> GitOpResult => |ws| ws.rebase_onto(&worktree_id, onto_ref));
async_cmd!(cherry_pick_commit(worktree_id: String, oid: String) -> GitOpResult => |ws| ws.cherry_pick_commit(&worktree_id, oid));
async_cmd!(revert_commit(worktree_id: String, oid: String) -> GitOpResult => |ws| ws.revert_commit(&worktree_id, oid));
async_cmd!(continue_ongoing_op(worktree_id: String) -> GitOpResult => |ws| ws.continue_ongoing_op(&worktree_id));
async_cmd!(skip_ongoing_op(worktree_id: String) -> GitOpResult => |ws| ws.skip_ongoing_op(&worktree_id));
async_cmd!(abort_ongoing_op(worktree_id: String) -> GitOpResult => |ws| ws.abort_ongoing_op(&worktree_id));
async_cmd!(read_conflict_sides(worktree_id: String, path: String) -> ConflictSides => |ws| ws.read_conflict_sides(&worktree_id, path));
async_cmd!(resolve_conflict(worktree_id: String, path: String, resolution: ConflictResolution) -> () => |ws| ws.resolve_conflict(&worktree_id, path, resolution));
async_cmd!(list_stashes(worktree_id: String) -> Vec<StashEntry> => |ws| ws.list_stashes(&worktree_id));
async_cmd!(stash_save(worktree_id: String, message: String, include_untracked: bool, paths: Vec<String>) -> String => |ws| ws.stash_save(&worktree_id, message, include_untracked, paths));
async_cmd!(stash_apply(worktree_id: String, reference: String) -> StashApplyOutcome => |ws| ws.stash_apply(&worktree_id, reference));
async_cmd!(stash_pop(worktree_id: String, reference: String) -> StashApplyOutcome => |ws| ws.stash_pop(&worktree_id, reference));
async_cmd!(stash_drop(worktree_id: String, reference: String) -> () => |ws| ws.stash_drop(&worktree_id, reference));
async_cmd!(stash_clear(worktree_id: String) -> () => |ws| ws.stash_clear(&worktree_id));
sync_cmd!(list_shelves(worktree_id: String) -> Vec<ShelfSummary> => |ws| ws.list_shelves(&worktree_id));
sync_cmd!(preview_shelf(worktree_id: String, shelf_id: String) -> ShelfEntry => |ws| ws.preview_shelf(&worktree_id, &shelf_id));
async_cmd!(shelve_changes(worktree_id: String, name: String, paths: Vec<String>) -> ShelfEntry => |ws| ws.shelve_changes(&worktree_id, name, paths));
async_cmd!(unshelve(worktree_id: String, shelf_id: String, delete_after: bool) -> String => |ws| ws.unshelve(&worktree_id, &shelf_id, delete_after));
sync_cmd!(delete_shelf(worktree_id: String, shelf_id: String) -> () => |ws| ws.delete_shelf(&worktree_id, &shelf_id));
sync_cmd!(rename_shelf(worktree_id: String, shelf_id: String, new_name: String) -> () => |ws| ws.rename_shelf(&worktree_id, &shelf_id, &new_name));
sync_cmd!(import_patch_to_shelf(worktree_id: String, name: String, patch_text: String) -> ShelfEntry => |ws| ws.import_patch_to_shelf(&worktree_id, name, patch_text));
sync_cmd!(list_changelists(worktree_id: String) -> Vec<ChangelistRecord> => |ws| ws.list_changelists(&worktree_id));
sync_cmd!(create_changelist(worktree_id: String, name: String) -> ChangelistRecord => |ws| ws.create_changelist(&worktree_id, &name));
sync_cmd!(rename_changelist(worktree_id: String, changelist_id: String, new_name: String) -> () => |ws| ws.rename_changelist(&worktree_id, &changelist_id, &new_name));
sync_cmd!(delete_changelist(worktree_id: String, changelist_id: String) -> () => |ws| ws.delete_changelist(&worktree_id, &changelist_id));
sync_cmd!(set_default_changelist(worktree_id: String, changelist_id: String) -> () => |ws| ws.set_default_changelist(&worktree_id, &changelist_id));
sync_cmd!(assign_paths_to_changelist(worktree_id: String, changelist_id: String, paths: Vec<String>) -> () => |ws| ws.assign_paths_to_changelist(&worktree_id, &changelist_id, paths));

// --- History Rewrite, Worktrees, Special Repos, Patches & Config ---

async_cmd!(preview_reset(worktree_id: String, target_oid: String) -> ResetPreview => |ws| ws.preview_reset(&worktree_id, target_oid));
async_cmd!(reset_to_commit(worktree_id: String, plan_id: String, mode: ResetMode) -> String => |ws| ws.reset_to_commit(&worktree_id, plan_id, mode));
async_cmd!(uncommit_head(worktree_id: String) -> UncommitOutcome => |ws| ws.uncommit_head(&worktree_id));
async_cmd!(plan_interactive_rebase(worktree_id: String, base_oid: String) -> InteractiveRebasePlan => |ws| ws.plan_interactive_rebase(&worktree_id, base_oid));
async_cmd!(execute_interactive_rebase(worktree_id: String, plan_id: String, items: Vec<RebaseTodoItem>) -> GitOpResult => |ws| ws.execute_interactive_rebase(&worktree_id, plan_id, items));
async_cmd!(reword_commit(worktree_id: String, oid: String, new_message: String) -> GitOpResult => |ws| ws.reword_commit(&worktree_id, oid, new_message));
async_cmd!(create_fixup_commit(worktree_id: String, target_oid: String) -> String => |ws| ws.create_fixup_commit(&worktree_id, target_oid));
async_cmd!(find_cherry_picked_oids(worktree_id: String, upstream_ref: String, head_ref: String) -> Vec<String> => |ws| ws.find_cherry_picked_oids(&worktree_id, upstream_ref, head_ref));
async_cmd!(list_worktrees(worktree_id: String) -> Vec<WorktreeInfo> => |ws| ws.list_worktrees(&worktree_id));
async_cmd!(add_worktree(worktree_id: String, target_path: String, branch_name: String, create_branch: bool, start_point: Option<String>, open_after: bool) -> WorktreeInfo => |ws| ws.add_worktree(&worktree_id, target_path, branch_name, create_branch, start_point, open_after));
async_cmd!(remove_worktree(worktree_id: String, target_path: String, force: bool) -> () => |ws| ws.remove_worktree(&worktree_id, target_path, force));
async_cmd!(set_worktree_lock(worktree_id: String, target_path: String, locked: bool, reason: Option<String>) -> () => |ws| ws.set_worktree_lock(&worktree_id, target_path, locked, reason));
async_cmd!(prune_worktrees(worktree_id: String) -> String => |ws| ws.prune_worktrees(&worktree_id));
async_cmd!(inspect_repo_capabilities(worktree_id: String) -> RepoCapabilities => |ws| ws.inspect_repo_capabilities(&worktree_id));
async_cmd!(list_lfs_files(worktree_id: String) -> Vec<LfsFileInfo> => |ws| ws.list_lfs_files(&worktree_id));
async_cmd!(lfs_pull(worktree_id: String) -> String => |ws| ws.lfs_pull(&worktree_id));
async_cmd!(lfs_fetch(worktree_id: String) -> String => |ws| ws.lfs_fetch(&worktree_id));
async_cmd!(lfs_prune(worktree_id: String) -> String => |ws| ws.lfs_prune(&worktree_id));
async_cmd!(unshallow_repo(worktree_id: String) -> String => |ws| ws.unshallow_repo(&worktree_id));
async_cmd!(update_submodules(worktree_id: String, init: bool, recursive: bool) -> String => |ws| ws.update_submodules(&worktree_id, init, recursive));
async_cmd!(set_sparse_checkout(worktree_id: String, patterns: Vec<String>) -> Vec<String> => |ws| ws.set_sparse_checkout(&worktree_id, patterns));
sync_cmd!(read_exclude_file(worktree_id: String) -> String => |ws| ws.read_exclude_file(&worktree_id));
sync_cmd!(write_exclude_file(worktree_id: String, content: String) -> () => |ws| ws.write_exclude_file(&worktree_id, content));
async_cmd!(create_patch(worktree_id: String, paths: Vec<String>) -> String => |ws| ws.create_patch(&worktree_id, paths));
async_cmd!(apply_patch_text(worktree_id: String, patch_text: String, three_way: bool) -> String => |ws| ws.apply_patch_text(&worktree_id, patch_text, three_way));
async_cmd!(read_gpg_config(worktree_id: String) -> GpgConfig => |ws| ws.read_gpg_config(&worktree_id));
async_cmd!(write_gpg_config(worktree_id: String, cfg: GpgConfig) -> () => |ws| ws.write_gpg_config(&worktree_id, cfg));
async_cmd!(get_remote_review_url(worktree_id: String) -> Option<RemoteReviewUrl> => |ws| ws.get_remote_review_url(&worktree_id));
async_cmd!(plan_operation(request: OperationPlanRequest) -> OperationPlanSummary => |ws| ws.plan_operation(request));

#[tauri::command]
pub async fn execute_plan(
    state: State<'_, AppState>,
    plan_id: String,
    on_progress: Channel<PlanProgressEvent>,
) -> CmdResult<PlanProgressEvent> {
    Ok(state
        .workspace
        .execute_plan(&plan_id, |evt| {
            let _ = on_progress.send(evt);
        })
        .await?)
}

// --- OS Integration Commands ---

#[tauri::command]
pub fn reveal_in_file_manager(state: State<'_, AppState>, worktree_id: String, rel_path: String) -> CmdResult<()> {
    let target = state.workspace.resolve_safe_worktree_file(&worktree_id, &rel_path)?;
    #[cfg(windows)]
    let cmd = {
        let mut c = Command::new("explorer");
        c.arg(format!("/select,{}", target.display()));
        c
    };
    #[cfg(target_os = "macos")]
    let cmd = {
        let mut c = Command::new("open");
        c.arg("-R").arg(&target);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(target.parent().unwrap_or(&target));
        c
    };
    spawn_detached(cmd)
}

#[tauri::command]
pub fn launch_external_diff(state: State<'_, AppState>, worktree_id: String, rel_path: String) -> CmdResult<()> {
    let root = state.workspace.resolve_trusted_worktree_root(&worktree_id)?;
    let _ = state.workspace.resolve_safe_worktree_file(&worktree_id, &rel_path)?;
    let tool = state.workspace.get_settings()?.external_diff_tool.trim().to_string();
    if !tool.is_empty() && !tool.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) {
        return Err(CommandErrorPayload {
            code: "VALIDATION".into(),
            message: "外部差异比较工具名称仅允许字母、数字、下划线、连字符和点".into(),
            auth: None,
        });
    }
    let mut cmd = Command::new("git");
    cmd.current_dir(&root).args(["difftool", "--no-prompt"]);
    if !tool.is_empty() {
        cmd.arg(format!("--tool={tool}"));
    }
    cmd.arg("--").arg(rel_path.trim());
    spawn_detached(cmd)
}

#[tauri::command]
pub fn open_external_url(url: String) -> CmdResult<()> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://"))
        || trimmed.len() > 2048
        || trimmed
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\'' | ' ' | '`' | '<' | '>'))
    {
        return Err(CommandErrorPayload {
            code: "VALIDATION".into(),
            message: "仅支持打开合法的 http/https 外部链接".into(),
            auth: None,
        });
    }
    #[cfg(windows)]
    let cmd = {
        let mut c = Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", trimmed]);
        c
    };
    #[cfg(target_os = "macos")]
    let cmd = {
        let mut c = Command::new("open");
        c.arg(trimmed);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(trimmed);
        c
    };
    spawn_detached(cmd)
}
