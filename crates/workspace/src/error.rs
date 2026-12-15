use git_core::GitError;
use storage::StorageError;
use thiserror::Error;

pub type WorkspaceResult<T> = Result<T, WorkspaceError>;

#[derive(Debug, Error)]
pub enum WorkspaceError {
    #[error("{0}")]
    Git(#[from] GitError),
    #[error("{0}")]
    Storage(#[from] StorageError),
    #[error("Repository `{worktree_id}` is not registered in this workspace")]
    UnknownRepository { worktree_id: String },
    #[error("Operation plan `{plan_id}` was already consumed or expired")]
    PlanNotFound { plan_id: String },
    #[error("Stale view generation (expected {expected}, current {current})")]
    StaleViewGen { expected: u64, current: u64 },
    #[error("Cannot watch more than {limit} additional repositories simultaneously")]
    WatchLimitReached { limit: usize },
    #[error("Write operation already started and cannot be aborted mid-flight; verify repository state")]
    CancelPendingVerification,
    #[error("{message}")]
    Validation { message: String },
}

impl WorkspaceError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Git(g) => g.code(),
            Self::Storage(_) => "STORAGE_ERROR",
            Self::UnknownRepository { .. } => "UNKNOWN_REPOSITORY",
            Self::PlanNotFound { .. } => "PLAN_NOT_FOUND",
            Self::StaleViewGen { .. } => "STALE_VIEW_GEN",
            Self::WatchLimitReached { .. } => "WATCH_LIMIT_REACHED",
            Self::CancelPendingVerification => "CANCEL_PENDING_VERIFICATION",
            Self::Validation { .. } => "VALIDATION",
        }
    }
}
