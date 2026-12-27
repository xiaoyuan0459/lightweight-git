use super::guarded::{PushPlan, Rewrite, Snapshot};
use git_core::commit::{CommitMode, CommitOutcome, CommitPlanData, PathSelection};
use git_core::diff::DiffResult;
use git_core::identity::RepoIdentity;
use git_core::log::CommitRow;
use git_core::remote::{PushOutcome, PushPreview, UpdateOutcome};
use git_core::status::RepoStatus;
use serde::{Deserialize, Serialize};
use std::time::Instant;
pub use storage::vault::VaultStatus;
use storage::{DraftRecord, RepositoryRecord, ViewStateRecord};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoOverviewItem {
    pub record: RepositoryRecord,
    pub is_active: bool,
    pub watch_degraded: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusRepoResult {
    pub identity: RepoIdentity,
    pub record: RepositoryRecord,
    pub view_gen: u64,
    pub view_state: ViewStateRecord,
    pub draft: Option<DraftRecord>,
    pub pending_recoveries: Vec<git_core::commit::RecoveryRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogChunk {
    pub task_id: String,
    pub query_id: String,
    pub view_gen: u64,
    pub commits: Vec<CommitRow>,
    pub has_more: bool,
    pub total_emitted: usize,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffChunk {
    pub task_id: String,
    pub view_gen: u64,
    pub result: DiffResult,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum WatchChangeResult {
    Updated {
        watched_ids: Vec<String>,
    },
    LimitReached {
        limit: usize,
        current_watched: Vec<RepositoryRecord>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanKind {
    Commit,
    Push,
    UpdateFf,
    BatchFetch,
    BatchCheckout,
    BatchCommit,
    BatchPush,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchCommitTarget {
    pub worktree_id: String,
    pub mode: CommitMode,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum OperationPlanRequest {
    Commit {
        worktree_id: String,
        mode: CommitMode,
        selections: Vec<PathSelection>,
        message: String,
        amend: bool,
        and_push: bool,
        #[serde(default)]
        no_verify: bool,
    },
    Push {
        worktree_id: String,
        remote: String,
        local_branch: String,
        set_upstream: bool,
        #[serde(default)]
        force_with_lease: bool,
        #[serde(default)]
        no_verify: bool,
        #[serde(default)]
        expected_remote_oid: Option<String>,
        #[serde(default)]
        target_commit_oid: Option<String>,
    },
    UpdateFf {
        worktree_id: String,
    },
    BatchFetch {
        worktree_ids: Vec<String>,
    },
    BatchCheckout {
        worktree_ids: Vec<String>,
        branch_name: String,
        create_if_missing: bool,
    },
    BatchCommit {
        items: Vec<BatchCommitTarget>,
    },
    BatchPush {
        worktree_ids: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BatchItemStatus {
    Ready,
    Succeeded,
    NeedsReview,
    Failed,
    Skipped,
    Cancelled,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPreflightItem {
    pub worktree_id: String,
    pub display_name: String,
    pub branch: String,
    pub remote: Option<String>,
    pub status: BatchItemStatus,
    pub reason: Option<String>,
    #[serde(default)]
    pub preview_files: Vec<String>,
    #[serde(default)]
    pub total_files: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItemOutcome {
    pub worktree_id: String,
    pub display_name: String,
    pub status: BatchItemStatus,
    pub message: String,
    pub can_retry: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<BatchAuthChallenge>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchAuthChallenge {
    pub host: String,
    pub protocol: String,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultImportResult {
    pub imported_count: Option<usize>,
    pub locked: bool,
    pub status: VaultStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountProfileView {
    pub id: String,
    pub label: String,
    pub protocol: String,
    pub host: String,
    pub username: String,
    pub path_scope: Option<String>,
    pub auth_kind: String,
    pub stored_in_os_manager: bool,
    pub stored_in_vault: bool,
    pub has_session_secret: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveAccountProfileInput {
    pub id: Option<String>,
    pub label: String,
    pub protocol: Option<String>,
    pub host: String,
    pub username: String,
    pub path_scope: Option<String>,
    pub auth_kind: Option<String>,
    pub secret: Option<String>,
    pub remember_in_os_manager: Option<bool>,
    pub storage_mode: Option<String>,
    pub vault_password: Option<String>,
    pub bind_worktree_id: Option<String>,
}

impl std::fmt::Debug for SaveAccountProfileInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SaveAccountProfileInput")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("protocol", &self.protocol)
            .field("host", &self.host)
            .field("username", &self.username)
            .field("path_scope", &self.path_scope)
            .field("auth_kind", &self.auth_kind)
            .field("secret", &self.secret.as_ref().map(|_| "<redacted>"))
            .field("remember_in_os_manager", &self.remember_in_os_manager)
            .field("storage_mode", &self.storage_mode)
            .field("vault_password", &self.vault_password.as_ref().map(|_| "<redacted>"))
            .field("bind_worktree_id", &self.bind_worktree_id)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoCredentialState {
    pub config: git_core::config::RepoCredentialConfig,
    pub bound_account_id: Option<String>,
    pub bound_account_label: Option<String>,
    pub bound_username: Option<String>,
    pub bound_account_in_vault: bool,
    pub vault_locked: bool,
    pub has_active_session_credential: bool,
    pub active_session_username: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationPlanSummary {
    pub plan_id: String,
    pub kind: PlanKind,
    pub worktree_id: Option<String>,
    pub commit_preview: Option<CommitPlanData>,
    pub and_push: bool,
    pub push_preview: Option<PushPreview>,
    pub batch_preflight: Vec<BatchPreflightItem>,
    pub trusted: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanProgressEvent {
    pub task_id: String,
    pub plan_id: String,
    pub stage: String,
    pub commit_outcome: Option<CommitOutcome>,
    pub push_outcome: Option<PushOutcome>,
    pub update_outcome: Option<UpdateOutcome>,
    pub batch_items: Vec<BatchItemOutcome>,
    pub push_pending_after_commit: Option<PushPreview>,
    pub error: Option<String>,
    pub finished: bool,
}

impl PlanProgressEvent {
    pub(super) fn base(task_id: String, plan_id: &str, stage: &str, finished: bool) -> Self {
        Self {
            task_id,
            plan_id: plan_id.into(),
            stage: stage.into(),
            finished,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotDetail {
    pub worktree_id: String,
    pub status: RepoStatus,
    pub recent_commits: Vec<CommitRow>,
}

#[derive(Debug, Clone)]
pub struct BlockHistoryParams {
    pub path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub rev_opt: Option<String>,
    pub limit: usize,
    pub expected_view_gen: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsSnapshot {
    pub open_repo_count: usize,
    pub live_watch_count: usize,
    pub active_watcher_count: usize,
    pub active_task_count: usize,
    pub log_cache_bytes: usize,
    pub diff_cache_bytes: usize,
    pub view_gen: u64,
    pub db_path: String,
}

pub(super) enum StoredPlan {
    Commit {
        identity: RepoIdentity,
        data: Box<CommitPlanData>,
        and_push: bool,
    },
    Push {
        identity: RepoIdentity,
        plan: Box<PushPlan>,
    },
    Rewrite {
        snapshot: Box<Snapshot>,
        action: Rewrite,
    },
    UpdateFf {
        identity: RepoIdentity,
        snapshot: Box<Snapshot>,
    },
    BatchFetch {
        targets: Vec<(RepoIdentity, BatchPreflightItem)>,
    },
    BatchCheckout {
        branch_name: String,
        create_if_missing: bool,
        targets: Vec<(RepoIdentity, Snapshot, BatchPreflightItem)>,
    },
    BatchCommit {
        targets: Vec<(RepoIdentity, CommitPlanData, BatchPreflightItem)>,
    },
    BatchPush {
        targets: Vec<(RepoIdentity, PushPlan, BatchPreflightItem)>,
    },
}

impl StoredPlan {
    pub(super) fn touches_worktree(&self, wt_id: &str) -> bool {
        match self {
            Self::Commit { identity, .. } | Self::Push { identity, .. } | Self::UpdateFf { identity, .. } => identity.worktree_id == wt_id,
            Self::Rewrite { snapshot, .. } => snapshot.state.worktree_id == wt_id,
            Self::BatchFetch { targets } => targets.iter().any(|(id, _)| id.worktree_id == wt_id),
            Self::BatchCheckout { targets, .. } => targets.iter().any(|(id, _, _)| id.worktree_id == wt_id),
            Self::BatchCommit { targets } => targets.iter().any(|(id, _, _)| id.worktree_id == wt_id),
            Self::BatchPush { targets } => targets.iter().any(|(id, _, _)| id.worktree_id == wt_id),
        }
    }
}

pub(super) struct PlanEntry {
    pub(super) plan: StoredPlan,
    pub(super) created_at: Instant,
}
