pub mod error;
pub mod manager;
pub mod scheduler;
pub mod watcher;

pub use error::{WorkspaceError, WorkspaceResult};
pub use manager::{
    BatchCommitTarget, BatchItemOutcome, BatchItemStatus, BatchPreflightItem, BlockHistoryParams, DiagnosticsSnapshot, DiffChunk,
    FocusRepoResult, LogChunk, OperationPlanRequest, OperationPlanSummary, PlanKind, PlanProgressEvent, RepoOverviewItem, SnapshotDetail,
    WatchChangeResult, WorkspaceManager,
};
pub use scheduler::TaskPriority;

#[cfg(test)]
mod tests;
