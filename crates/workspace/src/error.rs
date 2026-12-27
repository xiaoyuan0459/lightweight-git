use git_core::GitError;
use storage::vault::VaultError;
use storage::StorageError;
use thiserror::Error;

pub type WorkspaceResult<T> = Result<T, WorkspaceError>;

#[derive(Debug, Error)]
pub enum WorkspaceError {
    #[error("{0}")]
    Git(#[from] GitError),
    #[error("{0}")]
    Storage(#[from] StorageError),
    #[error("{0}")]
    Vault(#[from] VaultError),
    #[error("加密保险库已锁定，请输入加密密码解锁以使用账户 {account_label}（{host}）")]
    VaultLocked { account_label: String, host: String },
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
            Self::Vault(v) => match v {
                VaultError::Locked => "VAULT_LOCKED",
                VaultError::ConcurrentChange => "VAULT_CHANGED",
                VaultError::InvalidPassword => "VAULT_INVALID_PASSWORD",
                VaultError::InvalidImportPassword => "VAULT_INVALID_IMPORT_PASSWORD",
                VaultError::InvalidLocalPassword => "VAULT_INVALID_LOCAL_PASSWORD",
                VaultError::NotInitialized => "VAULT_NOT_INITIALIZED",
                VaultError::AlreadyInitialized | VaultError::WeakPassword | VaultError::InvalidFormat(_) => "VALIDATION",
                VaultError::Io(_) | VaultError::Json(_) => "STORAGE_ERROR",
            },
            Self::VaultLocked { .. } => "VAULT_LOCKED",
            Self::UnknownRepository { .. } => "UNKNOWN_REPOSITORY",
            Self::PlanNotFound { .. } => "PLAN_NOT_FOUND",
            Self::StaleViewGen { .. } => "STALE_VIEW_GEN",
            Self::WatchLimitReached { .. } => "WATCH_LIMIT_REACHED",
            Self::CancelPendingVerification => "CANCEL_PENDING_VERIFICATION",
            Self::Validation { .. } => "VALIDATION",
        }
    }
}
