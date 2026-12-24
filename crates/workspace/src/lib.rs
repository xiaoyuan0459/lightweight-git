pub mod error;
pub mod github_api;
mod gitlab_api;
pub mod manager;
pub mod scheduler;
pub mod watcher;

pub use error::{WorkspaceError, WorkspaceResult};
pub use github_api::{CreatePullRequestInput, CreatedPullRequest, GitHubPullRequestItem, PullRequestListResult};
pub use manager::{
    AccountProfileView, BatchCommitTarget, BatchItemOutcome, BatchItemStatus, BatchPreflightItem, BlockHistoryParams, DiagnosticsSnapshot,
    DiffChunk, FocusRepoResult, LogChunk, OperationPlanRequest, OperationPlanSummary, PlanKind, PlanProgressEvent, RepoCredentialState,
    RepoOverviewItem, SaveAccountProfileInput, SnapshotDetail, VaultImportResult, VaultStatus, WatchChangeResult, WorkspaceManager,
};
pub use scheduler::TaskPriority;

#[cfg(test)]
mod tests;
