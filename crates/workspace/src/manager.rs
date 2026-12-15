mod guarded;
mod shelf;
use crate::error::{WorkspaceError, WorkspaceResult};
use crate::scheduler::{ReadScheduler, RepoWriteLockMap, TaskKind, TaskPriority, TaskRegistry};
use crate::watcher::{RepoWatcherManager, StaleCallback, MAX_EXTRA_LIVE_WATCHES};
use git_core::commit::{
    apply_recovery, execute_commit, inspect_recovery, plan_commit, plan_commit_with_status, revert_working_paths, stage_all, stage_hunk,
    stage_intent_to_add, stage_lines, stage_paths, stage_tracked_only, unstage_hunk, unstage_lines, unstage_paths, CommitMode,
    CommitOutcome, CommitPlanData, PathSelection, PostCommitSyncMode, RecoveryDiagnosis, RecoveryRecord,
};
use git_core::config::{
    apply_patch_text, build_remote_review_url, create_patch, read_gpg_config, write_gpg_config, GpgConfig, RemoteReviewUrl,
};
use git_core::diff::{read_combined_diffs_batched, read_diff, DiffResult, DiffTarget, MAX_DIFF_BYTES};
use git_core::identity::{clone_repository, detect_ongoing_op, init_repository, resolve_identity, RepoIdentity};
use git_core::log::{
    compare_revisions, list_tree_at_revision, read_blob_at_revision, read_block_history, read_commit_detail, read_file_blame,
    read_file_history, read_head_commit_summary, resolve_revision, BlameLine, BlobPreview, BlockHistoryQuery, CommitDetail, CommitRow,
    GitLogSession, LogFilter, RevisionComparison, TreeEntry,
};
use git_core::ops::{
    abort_ongoing_op, cherry_pick_commit, continue_ongoing_op, merge_ref, read_conflict_sides, rebase_onto, resolve_conflict,
    revert_commit, skip_ongoing_op, ConflictResolution, ConflictSides, GitOpResult,
};
use git_core::process::{canonical_path_key, require_trusted, safe_join_repo_path, short_oid};
use git_core::refs::{
    add_remote, checkout_branch, checkout_remote_branch, create_branch, create_tag, delete_local_branch, delete_tag, list_branches,
    list_remotes, list_tags, push_tag, remove_remote, rename_branch, set_remote_url, BranchInfo, RemoteInfo, TagInfo,
};
use git_core::remote::{
    execute_push_with_options, fetch_remote, preview_push, preview_push_up_to, update_fast_forward, FetchOutcome, PushOptions, PushOutcome,
    PushPreview, UpdateOutcome,
};
use git_core::rewrite::{
    create_fixup_commit, execute_interactive_rebase, find_cherry_picked_oids, plan_interactive_rebase, preview_reset, reset_to_commit,
    reword_commit, uncommit_head, InteractiveRebasePlan, RebaseTodoItem, ResetMode, ResetPreview, UncommitOutcome,
};
use git_core::stash::{list_stashes, stash_apply, stash_clear, stash_drop, stash_pop, stash_save, StashApplyOutcome, StashEntry};
use git_core::status::{expand_untracked_dir, read_status_with_options, FileChangeEntry, RepoStatus};
use git_core::worktree::{
    add_worktree, inspect_repo_capabilities, list_worktrees, prune_worktrees, read_exclude_file, remove_worktree, set_sparse_checkout,
    set_worktree_lock, unshallow_repo, update_submodules, write_exclude_file, RepoCapabilities, WorktreeInfo,
};
use git_core::{CancelToken, GitError, GitResult, GitRunner};
use guarded::{stale, PushPlan, Rewrite, Snapshot};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use storage::{
    snapshot_from_status, AppSettings, ChangelistRecord, CommitMessageHistoryEntry, DraftRecord, OperationLogRecord, RepoSnapshot,
    RepositoryRecord, ShelfEntry, ShelfSummary, ShelvedUntrackedFile, Storage, ViewStateRecord,
};
use uuid::Uuid;

pub const LOG_CACHE_LIMIT_BYTES: usize = 8 * 1024 * 1024;
pub const DIFF_CACHE_LIMIT_BYTES: usize = 8 * 1024 * 1024;
const MAX_OPEN_LOG_SESSIONS: usize = 4;
const MAX_STORED_PLANS: usize = 64;
const PLAN_TTL: Duration = Duration::from_secs(900);

fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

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
    pub pending_recoveries: Vec<RecoveryRecord>,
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
    },
    Push {
        worktree_id: String,
        remote: String,
        local_branch: String,
        set_upstream: bool,
        #[serde(default)]
        force_with_lease: bool,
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItemOutcome {
    pub worktree_id: String,
    pub display_name: String,
    pub status: BatchItemStatus,
    pub message: String,
    pub can_retry: bool,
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
    fn base(task_id: String, plan_id: &str, stage: &str, finished: bool) -> Self {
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

enum StoredPlan {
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
        targets: Vec<(RepoIdentity, BatchPreflightItem)>,
    },
    BatchCommit {
        targets: Vec<(RepoIdentity, CommitPlanData, BatchPreflightItem)>,
    },
    BatchPush {
        targets: Vec<(RepoIdentity, PushPlan, BatchPreflightItem)>,
    },
}

impl StoredPlan {
    fn touches_worktree(&self, wt_id: &str) -> bool {
        match self {
            Self::Commit { identity, .. } | Self::Push { identity, .. } | Self::UpdateFf { identity, .. } => identity.worktree_id == wt_id,
            Self::Rewrite { snapshot, .. } => snapshot.state.worktree_id == wt_id,
            Self::BatchFetch { targets } | Self::BatchCheckout { targets, .. } => targets.iter().any(|(id, _)| id.worktree_id == wt_id),
            Self::BatchCommit { targets } => targets.iter().any(|(id, _, _)| id.worktree_id == wt_id),
            Self::BatchPush { targets } => targets.iter().any(|(id, _, _)| id.worktree_id == wt_id),
        }
    }
}

struct PlanEntry {
    plan: StoredPlan,
    created_at: Instant,
}
struct ActiveLogState {
    worktree_id: String,
    view_gen: u64,
    session: GitLogSession,
    cached_bytes: usize,
}

#[derive(Default)]
struct LogSessionPool {
    entries: HashMap<String, ActiveLogState>,
    order: VecDeque<String>,
}

impl LogSessionPool {
    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }
    fn total_bytes(&self) -> usize {
        self.entries.values().fold(0usize, |a, s| a.saturating_add(s.cached_bytes))
    }
    fn insert(&mut self, query_id: String, state: ActiveLogState) {
        self.order.retain(|k| k != &query_id);
        self.entries.insert(query_id.clone(), state);
        self.order.push_back(query_id);
        while self.entries.len() > MAX_OPEN_LOG_SESSIONS || (self.entries.len() > 1 && self.total_bytes() > LOG_CACHE_LIMIT_BYTES) {
            let Some(oldest) = self.order.pop_front() else { break };
            self.entries.remove(&oldest);
        }
    }
    fn take(&mut self, query_id: &str) -> Option<ActiveLogState> {
        self.order.retain(|k| k != query_id);
        self.entries.remove(query_id)
    }
}

#[derive(Default)]
struct DiffCache {
    entries: HashMap<String, (DiffResult, usize)>,
    order: VecDeque<String>,
    total_bytes: usize,
}

impl DiffCache {
    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.total_bytes = 0;
    }
    fn invalidate_worktree(&mut self, worktree_id: &str) {
        let prefix = format!("{worktree_id}:");
        let mut removed = 0usize;
        self.entries.retain(|k, (_, sz)| {
            if k.starts_with(&prefix) {
                removed = removed.saturating_add(*sz);
                false
            } else {
                true
            }
        });
        if removed > 0 {
            self.order.retain(|k| !k.starts_with(&prefix));
            self.total_bytes = self.total_bytes.saturating_sub(removed);
        }
    }
    fn get(&self, key: &str) -> Option<DiffResult> {
        self.entries.get(key).map(|(d, _)| d.clone())
    }
    fn insert(&mut self, key: String, diff: DiffResult) {
        let sz = diff.file_header.len() + diff.hunks.iter().map(|h| h.raw_hunk.len() + 128).sum::<usize>() + 256;
        if sz > DIFF_CACHE_LIMIT_BYTES {
            return;
        }
        if let Some((_, old_sz)) = self.entries.remove(&key) {
            self.order.retain(|k| k != &key);
            self.total_bytes = self.total_bytes.saturating_sub(old_sz);
        }
        while self.total_bytes + sz > DIFF_CACHE_LIMIT_BYTES {
            let Some(evict) = self.order.pop_front() else { break };
            if let Some((_, esz)) = self.entries.remove(&evict) {
                self.total_bytes = self.total_bytes.saturating_sub(esz);
            }
        }
        self.total_bytes += sz;
        self.order.push_back(key.clone());
        self.entries.insert(key, (diff, sz));
    }
}

pub struct WorkspaceManager {
    runner: GitRunner,
    storage: Arc<Storage>,
    scheduler: Arc<ReadScheduler>,
    write_locks: Arc<RepoWriteLockMap>,
    tasks: Arc<TaskRegistry>,
    watchers: Arc<RepoWatcherManager>,
    view_gen: AtomicU64,
    active_worktree: Mutex<Option<String>>,
    identities: Mutex<HashMap<String, RepoIdentity>>,
    active_log: Mutex<LogSessionPool>,
    diff_cache: Arc<Mutex<DiffCache>>,
    plans: Mutex<HashMap<String, PlanEntry>>,
    watch_change_lock: Mutex<()>,
}

fn spawn_panic<T>(res: Result<T, tokio::task::JoinError>, label: &str) -> WorkspaceResult<T> {
    res.map_err(|_| WorkspaceError::Validation {
        message: format!("{label} panicked"),
    })
}

fn batch_skip(rec: &RepositoryRecord, branch: String, reason: impl Into<String>) -> BatchPreflightItem {
    BatchPreflightItem {
        worktree_id: rec.worktree_id.clone(),
        display_name: rec.display_name.clone(),
        branch,
        remote: None,
        status: BatchItemStatus::Skipped,
        reason: Some(reason.into()),
    }
}

fn batch_ready(rec: &RepositoryRecord, branch: String, remote: Option<String>) -> BatchPreflightItem {
    BatchPreflightItem {
        worktree_id: rec.worktree_id.clone(),
        display_name: rec.display_name.clone(),
        branch,
        remote,
        status: BatchItemStatus::Ready,
        reason: None,
    }
}

fn batch_branch_hint(rec: &RepositoryRecord, fallback: &str) -> String {
    rec.snapshot
        .as_ref()
        .map(|s| s.branch_head.clone())
        .unwrap_or_else(|| fallback.into())
}

fn batch_outcome(item: &BatchPreflightItem, status: BatchItemStatus, message: String, can_retry: bool) -> BatchItemOutcome {
    BatchItemOutcome {
        worktree_id: item.worktree_id.clone(),
        display_name: item.display_name.clone(),
        status,
        message,
        can_retry,
    }
}

macro_rules! delegate_storage {
    ($vis:vis fn $name:ident(&self $(, $arg:ident : $ty:ty)*) -> $ret:ty => $meth:ident($($call:expr),*)) => {
        $vis fn $name(&self $(, $arg : $ty)*) -> WorkspaceResult<$ret> { Ok(self.storage.$meth($($call),*)?) }
    };
}

impl WorkspaceManager {
    pub fn new(storage: Storage, runner: GitRunner, on_stale: StaleCallback) -> WorkspaceResult<Self> {
        let storage_arc = Arc::new(storage);
        let diff_cache = Arc::new(Mutex::new(DiffCache::default()));
        let dc_cb = Arc::clone(&diff_cache);
        let watchers = Arc::new(RepoWatcherManager::new(Arc::new(move |wt_id, deg| {
            lock_or_recover(&dc_cb).invalidate_worktree(wt_id);
            on_stale(wt_id, deg);
        })));
        let existing = storage_arc.list_repositories()?;
        watchers.register_paths_batch(existing.into_iter().map(|r| (r.worktree_id, PathBuf::from(r.path), r.watch_live)));
        Ok(Self {
            runner,
            storage: storage_arc,
            scheduler: Arc::new(ReadScheduler::new()),
            write_locks: Arc::new(RepoWriteLockMap::default()),
            tasks: Arc::new(TaskRegistry::default()),
            watchers,
            view_gen: AtomicU64::new(1),
            active_worktree: Mutex::new(None),
            identities: Mutex::new(HashMap::new()),
            active_log: Mutex::new(LogSessionPool::default()),
            diff_cache,
            plans: Mutex::new(HashMap::new()),
            watch_change_lock: Mutex::new(()),
        })
    }

    pub fn current_view_gen(&self) -> u64 {
        self.view_gen.load(Ordering::SeqCst)
    }

    async fn run_read<T, F>(
        &self,
        worktree_id: &str,
        priority: TaskPriority,
        expected_view_gen: Option<u64>,
        label: &str,
        f: F,
    ) -> WorkspaceResult<T>
    where
        T: Send + 'static,
        F: FnOnce(GitRunner, RepoIdentity, bool, CancelToken) -> GitResult<T> + Send + 'static,
    {
        if let Some(vg) = expected_view_gen {
            self.check_view_gen(vg)?;
        }
        let (identity, untrusted) = self.identity_and_trust(worktree_id)?;
        let cancel = CancelToken::new();
        let _task_guard = self
            .tasks
            .track(Uuid::new_v4().to_string(), worktree_id.to_string(), TaskKind::Read, cancel.clone());
        let _permit = self.scheduler.acquire(priority, Some(&cancel)).await?;
        let runner = self.runner.clone();
        let out = spawn_panic(
            tokio::task::spawn_blocking(move || f(runner, identity, untrusted, cancel)).await,
            label,
        )??;
        if let Some(vg) = expected_view_gen {
            self.check_view_gen(vg)?;
        }
        Ok(out)
    }

    async fn run_write<T, F, L>(
        &self,
        worktree_id: &str,
        invalidate_log: bool,
        log_action: Option<(&'static str, L)>,
        label: &str,
        f: F,
    ) -> WorkspaceResult<T>
    where
        T: Send + 'static,
        F: FnOnce(GitRunner, RepoIdentity, bool) -> GitResult<T> + Send + 'static,
        L: FnOnce(&T) -> String,
    {
        let (identity, untrusted) = self.identity_and_trust(worktree_id)?;
        let trusted = !untrusted;
        require_trusted(trusted)?;
        let lock = self.write_locks.lock_for(&identity.repo_id);
        let _guard = lock.lock().await;
        if invalidate_log {
            self.invalidate_active_buffers(worktree_id);
        } else {
            self.tasks.cancel_reads_for_worktree(worktree_id);
            lock_or_recover(&self.diff_cache).invalidate_worktree(worktree_id);
        }
        let (runner, id_clone) = (self.runner.clone(), identity.clone());
        let out = spawn_panic(tokio::task::spawn_blocking(move || f(runner, id_clone, trusted)).await, label)??;
        if let Some((action, fmt)) = log_action {
            let _ = self
                .storage
                .append_operation_log(&identity.repo_id, worktree_id, action, "ok", &fmt(&out));
        }
        Ok(out)
    }

    async fn run_write_quiet<T, F>(&self, worktree_id: &str, invalidate_log: bool, label: &str, f: F) -> WorkspaceResult<T>
    where
        T: Send + 'static,
        F: FnOnce(GitRunner, RepoIdentity, bool) -> GitResult<T> + Send + 'static,
    {
        self.run_write(worktree_id, invalidate_log, None::<(&str, fn(&T) -> String)>, label, f)
            .await
    }

    fn insert_plan(&self, plan_id: String, plan: StoredPlan) {
        let mut plans = lock_or_recover(&self.plans);
        let now = Instant::now();
        plans.retain(|_, e| now.duration_since(e.created_at) < PLAN_TTL);
        while plans.len() >= MAX_STORED_PLANS {
            let Some(k) = plans.iter().min_by_key(|(_, e)| e.created_at).map(|(k, _)| k.clone()) else {
                break;
            };
            plans.remove(&k);
        }
        plans.insert(plan_id, PlanEntry { plan, created_at: now });
    }

    fn take_plan(&self, plan_id: &str) -> WorkspaceResult<StoredPlan> {
        let entry = lock_or_recover(&self.plans)
            .remove(plan_id)
            .ok_or_else(|| WorkspaceError::PlanNotFound { plan_id: plan_id.into() })?;
        if Instant::now().duration_since(entry.created_at) >= PLAN_TTL {
            return Err(WorkspaceError::PlanNotFound { plan_id: plan_id.into() });
        }
        Ok(entry.plan)
    }

    pub fn list_repositories(&self) -> WorkspaceResult<Vec<RepoOverviewItem>> {
        let active_id = lock_or_recover(&self.active_worktree).clone();
        let degraded = self.watchers.degraded_watches();
        Ok(self
            .storage
            .list_repositories()?
            .into_iter()
            .map(|record| {
                let is_active = active_id.as_deref() == Some(record.worktree_id.as_str());
                let watch_degraded = degraded.get(&record.worktree_id).cloned();
                RepoOverviewItem {
                    record,
                    is_active,
                    watch_degraded,
                }
            })
            .collect())
    }

    pub fn add_repository(&self, path: &Path, trusted: bool) -> WorkspaceResult<RepositoryRecord> {
        let id = resolve_identity(&self.runner, path, !trusted)?;
        let abs = id.worktree_root.to_string_lossy().into_owned();
        self.storage
            .upsert_repository(&id.worktree_id, &id.repo_id, &abs, &id.display_name, trusted)?;
        lock_or_recover(&self.identities).insert(id.worktree_id.clone(), id.clone());
        self.watchers.register_path(&id.worktree_id, id.worktree_root.clone(), false);
        self.get_repo_record(&id.worktree_id)
    }

    pub fn init_repository(&self, dir: &Path) -> WorkspaceResult<RepositoryRecord> {
        let id = init_repository(&self.runner, dir)?;
        self.add_repository(&id.worktree_root, true)
    }

    pub fn clone_repository(&self, url: &str, dir: &Path) -> WorkspaceResult<RepositoryRecord> {
        let id = clone_repository(&self.runner, url, dir)?;
        self.add_repository(&id.worktree_root, false)
    }

    pub fn remove_repository(&self, worktree_id: &str) -> WorkspaceResult<()> {
        self.tasks.cancel_reads_for_worktree(worktree_id);
        self.watchers.remove_repo(worktree_id);
        let removed_id = lock_or_recover(&self.identities).remove(worktree_id);
        lock_or_recover(&self.plans).retain(|_, e| !e.plan.touches_worktree(worktree_id));
        lock_or_recover(&self.diff_cache).invalidate_worktree(worktree_id);
        {
            let mut active = lock_or_recover(&self.active_worktree);
            if active.as_deref() == Some(worktree_id) {
                *active = None;
                lock_or_recover(&self.active_log).clear();
            }
        }
        self.storage.remove_repository(worktree_id)?;
        if let Some(id) = removed_id {
            if !self
                .storage
                .list_repositories()
                .map(|rs| rs.iter().any(|r| r.repo_id == id.repo_id))
                .unwrap_or(true)
            {
                self.write_locks.remove(&id.repo_id);
            }
        }
        Ok(())
    }

    delegate_storage!(pub fn trust_repository(&self, worktree_id: &str, trusted: bool) -> () => set_repository_trusted(worktree_id, trusted));
    delegate_storage!(pub fn toggle_favorite(&self, worktree_id: &str, is_favorite: bool) -> () => set_repository_favorite(worktree_id, is_favorite));
    delegate_storage!(pub fn list_commit_message_history(&self, worktree_id: &str) -> Vec<CommitMessageHistoryEntry> => list_commit_message_history(worktree_id, 20));
    delegate_storage!(pub fn list_operation_logs(&self, worktree_id: Option<&str>, limit: usize) -> Vec<OperationLogRecord> => list_operation_logs(worktree_id, limit));
    delegate_storage!(pub fn list_shelves(&self, worktree_id: &str) -> Vec<ShelfSummary> => list_shelves(worktree_id));
    delegate_storage!(pub fn delete_shelf(&self, worktree_id: &str, shelf_id: &str) -> () => delete_shelf(worktree_id, shelf_id));
    delegate_storage!(pub fn rename_shelf(&self, worktree_id: &str, shelf_id: &str, new_name: &str) -> () => rename_shelf(worktree_id, shelf_id, new_name));
    delegate_storage!(pub fn list_changelists(&self, worktree_id: &str) -> Vec<ChangelistRecord> => list_changelists(worktree_id));
    delegate_storage!(pub fn create_changelist(&self, worktree_id: &str, name: &str) -> ChangelistRecord => create_changelist(worktree_id, name));
    delegate_storage!(pub fn rename_changelist(&self, worktree_id: &str, changelist_id: &str, new_name: &str) -> () => rename_changelist(worktree_id, changelist_id, new_name));
    delegate_storage!(pub fn delete_changelist(&self, worktree_id: &str, changelist_id: &str) -> () => delete_changelist(worktree_id, changelist_id));
    delegate_storage!(pub fn set_default_changelist(&self, worktree_id: &str, changelist_id: &str) -> () => set_default_changelist(worktree_id, changelist_id));
    delegate_storage!(pub fn assign_paths_to_changelist(&self, worktree_id: &str, changelist_id: &str, paths: Vec<String>) -> () => assign_paths_to_changelist(worktree_id, changelist_id, &paths));
    delegate_storage!(pub fn save_view_state(&self, worktree_id: &str, state: &ViewStateRecord) -> () => save_view_state(worktree_id, state));
    delegate_storage!(pub fn save_draft(&self, worktree_id: &str, branch_name: &str, message: &str, amend: bool) -> () => save_draft(worktree_id, branch_name, message, amend));
    delegate_storage!(pub fn load_draft(&self, worktree_id: &str, branch_name: &str) -> Option<DraftRecord> => load_draft(worktree_id, branch_name));
    delegate_storage!(pub fn get_settings(&self) -> AppSettings => load_settings());
    delegate_storage!(pub fn update_settings(&self, settings: &AppSettings) -> () => save_settings(settings));
    delegate_storage!(pub fn dismiss_recovery(&self, record_id: &str) -> () => dismiss_recovery(record_id));

    pub fn set_live_watch(&self, worktree_id: &str, enable: bool, replace_worktree_id: Option<&str>) -> WorkspaceResult<WatchChangeResult> {
        let _guard = lock_or_recover(&self.watch_change_lock);
        let repos = self.storage.list_repositories()?;
        if !repos.iter().any(|r| r.worktree_id == worktree_id) {
            return Err(WorkspaceError::UnknownRepository {
                worktree_id: worktree_id.into(),
            });
        }
        let watched: Vec<RepositoryRecord> = repos.iter().filter(|r| r.watch_live).cloned().collect();
        if enable {
            if watched.iter().any(|r| r.worktree_id == worktree_id) {
                return Ok(WatchChangeResult::Updated {
                    watched_ids: watched.into_iter().map(|r| r.worktree_id).collect(),
                });
            }
            if watched.len() >= MAX_EXTRA_LIVE_WATCHES {
                let Some(rid) = replace_worktree_id.filter(|id| watched.iter().any(|r| r.worktree_id == *id)) else {
                    return Ok(WatchChangeResult::LimitReached {
                        limit: MAX_EXTRA_LIVE_WATCHES,
                        current_watched: watched,
                    });
                };
                self.storage.set_repository_watch_live(rid, false)?;
                self.watchers.set_live_watch(rid, false);
            }
        }
        self.storage.set_repository_watch_live(worktree_id, enable)?;
        self.watchers.set_live_watch(worktree_id, enable);
        let updated = self
            .storage
            .list_repositories()?
            .into_iter()
            .filter(|r| r.watch_live)
            .map(|r| r.worktree_id)
            .collect();
        Ok(WatchChangeResult::Updated { watched_ids: updated })
    }

    pub fn focus_repo(&self, worktree_id: &str) -> WorkspaceResult<FocusRepoResult> {
        let rec = self.get_repo_record(worktree_id)?;
        let identity = self.fast_cached_identity(&rec)?;
        let new_gen = self.view_gen.fetch_add(1, Ordering::SeqCst) + 1;
        self.tasks.cancel_all_active_reads();
        lock_or_recover(&self.active_log).clear();
        lock_or_recover(&self.diff_cache).clear();
        *lock_or_recover(&self.active_worktree) = Some(worktree_id.into());
        self.watchers.set_active(Some(worktree_id.into()));
        let view_state = self.storage.load_view_state(worktree_id)?;
        let draft = self.storage.load_draft(worktree_id, &batch_branch_hint(&rec, "HEAD"))?;
        let pending_recoveries = self.storage.list_pending_recoveries(Some(worktree_id))?;
        Ok(FocusRepoResult {
            identity,
            record: rec,
            view_gen: new_gen,
            view_state,
            draft,
            pending_recoveries,
        })
    }

    pub async fn refresh_snapshot(&self, worktree_id: &str, priority: TaskPriority) -> WorkspaceResult<RepoSnapshot> {
        let rec = self.get_repo_record(worktree_id)?;
        let cancel = CancelToken::new();
        let _tg = self
            .tasks
            .track(Uuid::new_v4().to_string(), worktree_id.into(), TaskKind::Read, cancel.clone());
        let _permit = self.scheduler.acquire(priority, Some(&cancel)).await?;
        let (runner, path, untrusted) = (self.runner.clone(), PathBuf::from(&rec.path), !rec.trusted);
        let snap = spawn_panic(
            tokio::task::spawn_blocking(move || -> WorkspaceResult<RepoSnapshot> {
                let id = match resolve_identity(&runner, &path, untrusted) {
                    Ok(id) => id,
                    Err(err) => {
                        return Ok(RepoSnapshot {
                            branch_head: "不可用".into(),
                            ongoing_op: "none".into(),
                            available: false,
                            unavailable_reason: Some(err.to_string()),
                            ..RepoSnapshot::default()
                        })
                    }
                };
                let status = read_status_with_options(&runner, &id, untrusted, false, Some(&cancel))?;
                let (oid, subj, ts) = if !status.unborn {
                    read_head_commit_summary(&runner, &id, untrusted, Some(&cancel))?
                        .map_or((None, None, None), |(o, s, t)| (Some(o), Some(s), Some(t)))
                } else {
                    (None, None, None)
                };
                Ok(snapshot_from_status(&status, oid, subj, ts))
            })
            .await,
            "Snapshot task",
        )??;
        self.storage.update_snapshot(worktree_id, &snap)?;
        Ok(snap)
    }

    pub async fn read_status(&self, worktree_id: &str, expected_view_gen: u64, include_ignored: bool) -> WorkspaceResult<RepoStatus> {
        let status = self
            .run_read(
                worktree_id,
                TaskPriority::Active,
                Some(expected_view_gen),
                "Status task",
                move |r, id, u, c| read_status_with_options(&r, &id, u, include_ignored, Some(&c)),
            )
            .await?;
        let new_short = status.branch_oid.as_deref().map(short_oid);
        let snap = snapshot_from_status(&status, new_short.clone(), None, None);
        let prev = self.storage.get_repository(worktree_id)?.and_then(|r| r.snapshot);
        let same = prev.as_ref().and_then(|s| s.last_commit_oid.as_deref()) == new_short.as_deref();
        let merged = RepoSnapshot {
            last_commit_oid: snap
                .last_commit_oid
                .or_else(|| prev.as_ref().and_then(|s| s.last_commit_oid.clone())),
            last_commit_subject: same.then(|| prev.as_ref().and_then(|s| s.last_commit_subject.clone())).flatten(),
            last_commit_time: same.then(|| prev.as_ref().and_then(|s| s.last_commit_time)).flatten(),
            ..snap
        };
        let _ = self.storage.update_snapshot(worktree_id, &merged);
        Ok(status)
    }

    pub async fn read_snapshot_detail(&self, worktree_id: &str) -> WorkspaceResult<SnapshotDetail> {
        let rec = self.get_repo_record(worktree_id)?;
        let cancel = CancelToken::new();
        let _tg = self
            .tasks
            .track(Uuid::new_v4().to_string(), worktree_id.into(), TaskKind::Read, cancel.clone());
        let _permit = self.scheduler.acquire(TaskPriority::Background, Some(&cancel)).await?;
        let (runner, path, untrusted, wt_id) = (self.runner.clone(), PathBuf::from(&rec.path), !rec.trusted, worktree_id.to_string());
        spawn_panic(
            tokio::task::spawn_blocking(move || -> WorkspaceResult<SnapshotDetail> {
                let id = resolve_identity(&runner, &path, untrusted)?;
                let status = read_status_with_options(&runner, &id, untrusted, false, Some(&cancel))?;
                let recent_commits = if status.unborn {
                    Vec::new()
                } else {
                    GitLogSession::open(&runner, &id, &LogFilter::default(), untrusted)?
                        .next_page(5, Some(&cancel))?
                        .commits
                };
                Ok(SnapshotDetail {
                    worktree_id: wt_id,
                    status,
                    recent_commits,
                })
            })
            .await,
            "Snapshot detail task",
        )?
    }

    pub async fn open_log_stream(
        &self,
        worktree_id: &str,
        filter: LogFilter,
        expected_view_gen: u64,
        page_size: usize,
    ) -> WorkspaceResult<LogChunk> {
        self.check_view_gen(expected_view_gen)?;
        let (identity, untrusted) = self.identity_and_trust(worktree_id)?;
        let (cancel, task_id, query_id) = (CancelToken::new(), Uuid::new_v4().to_string(), Uuid::new_v4().to_string());
        let _tg = self
            .tasks
            .track(task_id.clone(), worktree_id.into(), TaskKind::Read, cancel.clone());
        let _permit = self.scheduler.acquire(TaskPriority::Active, Some(&cancel)).await?;
        let runner = self.runner.clone();
        let (session, page) = spawn_panic(
            tokio::task::spawn_blocking(move || -> GitResult<_> {
                let mut s = GitLogSession::open(&runner, &identity, &filter, untrusted)?;
                let p = s.next_page(page_size, Some(&cancel))?;
                Ok((s, p))
            })
            .await,
            "Log stream open",
        )??;
        self.check_view_gen(expected_view_gen)?;
        let cached_bytes = session.estimated_bytes();
        lock_or_recover(&self.active_log).insert(
            query_id.clone(),
            ActiveLogState {
                worktree_id: worktree_id.into(),
                view_gen: expected_view_gen,
                session,
                cached_bytes,
            },
        );
        Ok(LogChunk {
            task_id,
            query_id,
            view_gen: expected_view_gen,
            commits: page.commits,
            has_more: page.has_more,
            total_emitted: page.total_emitted,
            done: true,
        })
    }

    pub async fn read_log_next_page(&self, query_id: &str, expected_view_gen: u64, page_size: usize) -> WorkspaceResult<LogChunk> {
        self.check_view_gen(expected_view_gen)?;
        let mut st = lock_or_recover(&self.active_log)
            .take(query_id)
            .ok_or_else(|| WorkspaceError::Validation {
                message: "No active log query open".into(),
            })?;
        if st.view_gen != expected_view_gen {
            return Err(WorkspaceError::StaleViewGen {
                expected: expected_view_gen,
                current: self.current_view_gen(),
            });
        }
        let (cancel, task_id) = (CancelToken::new(), Uuid::new_v4().to_string());
        let _tg = self
            .tasks
            .track(task_id.clone(), st.worktree_id.clone(), TaskKind::Read, cancel.clone());
        let _permit = self.scheduler.acquire(TaskPriority::Active, Some(&cancel)).await?;
        let (mut st, page_res) = spawn_panic(
            tokio::task::spawn_blocking(move || {
                let r = st.session.next_page(page_size, Some(&cancel));
                (st, r)
            })
            .await,
            "Log next page",
        )?;
        let page = match page_res {
            Ok(p) => p,
            Err(err) => {
                if !matches!(err, GitError::Cancelled) && self.check_view_gen(expected_view_gen).is_ok() {
                    lock_or_recover(&self.active_log).insert(query_id.into(), st);
                }
                return Err(err.into());
            }
        };
        self.check_view_gen(expected_view_gen)?;
        st.cached_bytes = st.session.estimated_bytes();
        lock_or_recover(&self.active_log).insert(query_id.into(), st);
        Ok(LogChunk {
            task_id,
            query_id: query_id.into(),
            view_gen: expected_view_gen,
            commits: page.commits,
            has_more: page.has_more,
            total_emitted: page.total_emitted,
            done: true,
        })
    }

    pub async fn read_diff(&self, worktree_id: &str, target: DiffTarget, expected_view_gen: u64) -> WorkspaceResult<DiffChunk> {
        self.check_view_gen(expected_view_gen)?;
        let task_id = Uuid::new_v4().to_string();
        let key = format!("{worktree_id}:{}", serde_json::to_string(&target).unwrap_or_default());
        if let Some(cached) = lock_or_recover(&self.diff_cache).get(&key) {
            return Ok(DiffChunk {
                task_id,
                view_gen: expected_view_gen,
                result: cached,
            });
        }
        let result = self
            .run_read(
                worktree_id,
                TaskPriority::Active,
                Some(expected_view_gen),
                "Diff task",
                move |r, id, u, c| read_diff(&r, &id, &target, u, Some(&c)),
            )
            .await?;
        lock_or_recover(&self.diff_cache).insert(key, result.clone());
        Ok(DiffChunk {
            task_id,
            view_gen: expected_view_gen,
            result,
        })
    }

    pub async fn expand_untracked_dir(&self, wt: &str, dir: String, vg: u64) -> WorkspaceResult<Vec<FileChangeEntry>> {
        self.run_read(wt, TaskPriority::Active, Some(vg), "Expand dir", move |r, id, u, c| {
            expand_untracked_dir(&r, &id, &dir, u, Some(&c))
        })
        .await
    }
    pub async fn read_commit_detail(&self, wt: &str, oid: &str, pi: usize, vg: u64) -> WorkspaceResult<CommitDetail> {
        let oid = oid.to_string();
        self.run_read(wt, TaskPriority::Active, Some(vg), "Commit detail", move |r, id, u, c| {
            read_commit_detail(&r, &id, &oid, pi, u, Some(&c))
        })
        .await
    }
    pub async fn list_branches(&self, wt: &str) -> WorkspaceResult<Vec<BranchInfo>> {
        self.run_read(wt, TaskPriority::Active, None, "Branch list", |r, id, u, c| {
            list_branches(&r, &id, u, Some(&c))
        })
        .await
    }
    pub async fn list_remotes(&self, wt: &str) -> WorkspaceResult<Vec<RemoteInfo>> {
        self.run_read(wt, TaskPriority::Active, None, "List remotes", |r, id, u, c| {
            list_remotes(&r, &id, u, Some(&c))
        })
        .await
    }
    pub async fn resolve_revision(&self, wt: &str, rev: &str, vg: u64) -> WorkspaceResult<Option<String>> {
        let rev = rev.to_string();
        self.run_read(wt, TaskPriority::Active, Some(vg), "Resolve rev", move |r, id, u, c| {
            resolve_revision(&r, &id, &rev, u, Some(&c))
        })
        .await
    }
    pub async fn compare_revisions(&self, wt: &str, base: &str, target: &str, vg: u64) -> WorkspaceResult<RevisionComparison> {
        let (b, t) = (base.to_string(), target.to_string());
        self.run_read(wt, TaskPriority::Active, Some(vg), "Compare rev", move |r, id, u, c| {
            compare_revisions(&r, &id, &b, &t, u, Some(&c))
        })
        .await
    }
    pub async fn read_conflict_sides(&self, wt: &str, path: String) -> WorkspaceResult<ConflictSides> {
        self.run_read(wt, TaskPriority::Active, None, "Read conflict", move |r, id, _, _| {
            read_conflict_sides(&r, &id, &path)
        })
        .await
    }
    pub async fn list_stashes(&self, wt: &str) -> WorkspaceResult<Vec<StashEntry>> {
        self.run_read(wt, TaskPriority::Active, None, "List stashes", |r, id, u, _| {
            list_stashes(&r, &id, u)
        })
        .await
    }
    pub async fn list_tags(&self, wt: &str) -> WorkspaceResult<Vec<TagInfo>> {
        self.run_read(wt, TaskPriority::Active, None, "List tags", |r, id, u, _| list_tags(&r, &id, u))
            .await
    }
    pub async fn read_file_history(&self, wt: &str, path: String, limit: usize, vg: u64) -> WorkspaceResult<Vec<CommitRow>> {
        self.run_read(wt, TaskPriority::Active, Some(vg), "File history", move |r, id, u, c| {
            read_file_history(&r, &id, &path, limit, u, Some(&c))
        })
        .await
    }
    pub async fn read_file_blame(&self, wt: &str, path: String, rev: Option<String>, vg: u64) -> WorkspaceResult<Vec<BlameLine>> {
        self.run_read(wt, TaskPriority::Active, Some(vg), "File blame", move |r, id, u, c| {
            read_file_blame(&r, &id, &path, rev.as_deref(), u, Some(&c))
        })
        .await
    }
    pub async fn list_tree_at_revision(&self, wt: &str, rev: String, dir: Option<String>, vg: u64) -> WorkspaceResult<Vec<TreeEntry>> {
        self.run_read(wt, TaskPriority::Active, Some(vg), "List tree", move |r, id, u, c| {
            list_tree_at_revision(&r, &id, &rev, dir.as_deref(), u, Some(&c))
        })
        .await
    }
    pub async fn read_blob_at_revision(&self, wt: &str, rev: String, rel: String, vg: u64) -> WorkspaceResult<BlobPreview> {
        self.run_read(wt, TaskPriority::Active, Some(vg), "Read blob", move |r, id, u, c| {
            read_blob_at_revision(&r, &id, &rev, &rel, u, Some(&c))
        })
        .await
    }
    pub async fn read_block_history(&self, wt: &str, p: BlockHistoryParams) -> WorkspaceResult<Vec<CommitRow>> {
        self.run_read(
            wt,
            TaskPriority::Active,
            Some(p.expected_view_gen),
            "Block history",
            move |r, id, u, c| {
                read_block_history(
                    &r,
                    &id,
                    BlockHistoryQuery {
                        rel_path: &p.path,
                        start_line: p.start_line,
                        end_line: p.end_line,
                        rev_opt: p.rev_opt.as_deref(),
                        limit: p.limit,
                    },
                    u,
                    Some(&c),
                )
            },
        )
        .await
    }
    pub async fn read_combined_diffs(&self, wt: &str, targets: Vec<DiffTarget>, vg: u64) -> WorkspaceResult<Vec<DiffResult>> {
        let capped: Vec<DiffTarget> = targets.into_iter().take(100).collect();
        self.run_read(wt, TaskPriority::Active, Some(vg), "Combined diffs", move |r, id, u, c| {
            read_combined_diffs_batched(&r, &id, &capped, u, Some(&c))
        })
        .await
    }
    pub async fn find_cherry_picked_oids(&self, wt: &str, up: String, head: String) -> WorkspaceResult<Vec<String>> {
        self.run_read(wt, TaskPriority::Background, None, "Cherry-picked", move |r, id, u, _| {
            find_cherry_picked_oids(&r, &id, &up, &head, u)
        })
        .await
    }
    pub async fn list_worktrees(&self, wt: &str) -> WorkspaceResult<Vec<WorktreeInfo>> {
        self.run_read(wt, TaskPriority::Active, None, "List worktrees", |r, id, u, _| {
            list_worktrees(&r, &id, u)
        })
        .await
    }
    pub async fn inspect_repo_capabilities(&self, wt: &str) -> WorkspaceResult<RepoCapabilities> {
        self.run_read(wt, TaskPriority::Active, None, "Repo caps", |r, id, u, _| {
            inspect_repo_capabilities(&r, &id, u)
        })
        .await
    }
    pub async fn create_patch(&self, wt: &str, paths: Vec<String>) -> WorkspaceResult<String> {
        self.run_read(wt, TaskPriority::Active, None, "Create patch", move |r, id, u, _| {
            create_patch(&r, &id, &paths, u)
        })
        .await
    }
    pub async fn read_gpg_config(&self, wt: &str) -> WorkspaceResult<GpgConfig> {
        self.run_read(wt, TaskPriority::Active, None, "Read GPG", |r, id, u, _| {
            read_gpg_config(&r, &id, u)
        })
        .await
    }

    pub async fn create_branch(&self, wt: &str, name: &str, start: Option<String>, co: bool) -> WorkspaceResult<()> {
        let (n, ln) = (name.to_string(), name.to_string());
        self.run_write(
            wt,
            true,
            Some(("create_branch", move |_: &()| ln)),
            "Create branch",
            move |r, id, _| create_branch(&r, &id, &n, start.as_deref(), co),
        )
        .await
    }
    pub async fn checkout_branch(&self, wt: &str, name: &str) -> WorkspaceResult<()> {
        let (n, ln) = (name.to_string(), name.to_string());
        self.run_write(
            wt,
            true,
            Some(("checkout_branch", move |_: &()| ln)),
            "Checkout",
            move |r, id, _| checkout_branch(&r, &id, &n),
        )
        .await
    }
    pub async fn checkout_remote_branch(&self, wt: &str, rem: &str, loc: &str) -> WorkspaceResult<()> {
        let (rs, ls, sum) = (rem.to_string(), loc.to_string(), format!("{loc} <- {rem}"));
        self.run_write(
            wt,
            true,
            Some(("checkout_remote_branch", move |_: &()| sum)),
            "Checkout remote",
            move |r, id, _| checkout_remote_branch(&r, &id, &rs, &ls),
        )
        .await
    }
    pub async fn rename_branch(&self, wt: &str, old: &str, new: &str) -> WorkspaceResult<()> {
        let (o, n, sum) = (old.to_string(), new.to_string(), format!("{old} -> {new}"));
        self.run_write(
            wt,
            true,
            Some(("rename_branch", move |_: &()| sum)),
            "Rename branch",
            move |r, id, _| rename_branch(&r, &id, &o, &n),
        )
        .await
    }
    pub async fn delete_local_branch(&self, wt: &str, name: String, force: bool) -> WorkspaceResult<()> {
        let ln = name.clone();
        self.run_write(
            wt,
            true,
            Some(("delete_branch", move |_: &()| ln)),
            "Delete branch",
            move |r, id, _| delete_local_branch(&r, &id, &name, force),
        )
        .await
    }
    pub async fn add_remote(&self, wt: &str, name: &str, url: &str) -> WorkspaceResult<()> {
        let (n, u, ln) = (name.to_string(), url.to_string(), name.to_string());
        self.run_write(wt, false, Some(("add_remote", move |_: &()| ln)), "Add remote", move |r, id, _| {
            add_remote(&r, &id, &n, &u)
        })
        .await
    }
    pub async fn remove_remote(&self, wt: &str, name: &str) -> WorkspaceResult<()> {
        let (n, ln) = (name.to_string(), name.to_string());
        self.run_write(
            wt,
            false,
            Some(("remove_remote", move |_: &()| ln)),
            "Remove remote",
            move |r, id, _| remove_remote(&r, &id, &n),
        )
        .await
    }
    pub async fn set_remote_url(&self, wt: &str, name: &str, url: &str) -> WorkspaceResult<()> {
        let (n, u, ln) = (name.to_string(), url.to_string(), name.to_string());
        self.run_write(
            wt,
            false,
            Some(("set_remote_url", move |_: &()| ln)),
            "Set remote url",
            move |r, id, _| set_remote_url(&r, &id, &n, &u),
        )
        .await
    }
    pub async fn fetch_single_repo(&self, wt: &str, remote: Option<String>) -> WorkspaceResult<FetchOutcome> {
        self.run_write(
            wt,
            false,
            Some(("fetch", |o: &FetchOutcome| o.summary.clone())),
            "Fetch",
            move |r, id, t| fetch_remote(&r, &id, remote.as_deref(), t, None),
        )
        .await
    }
    pub async fn stage_tracked_only(&self, wt: &str) -> WorkspaceResult<()> {
        self.run_write_quiet(wt, false, "Stage tracked", |r, id, _| stage_tracked_only(&r, &id))
            .await
    }
    pub async fn stage_all(&self, wt: &str) -> WorkspaceResult<()> {
        self.run_write_quiet(wt, false, "Stage all", |r, id, _| stage_all(&r, &id)).await
    }
    pub async fn stage_paths(&self, wt: &str, paths: Vec<String>) -> WorkspaceResult<()> {
        self.run_write_quiet(wt, false, "Stage paths", move |r, id, _| stage_paths(&r, &id, &paths))
            .await
    }
    pub async fn unstage_paths(&self, wt: &str, paths: Vec<String>) -> WorkspaceResult<()> {
        self.run_write_quiet(wt, false, "Unstage paths", move |r, id, _| unstage_paths(&r, &id, &paths))
            .await
    }
    pub async fn stage_hunk(&self, wt: &str, p: String, h: String) -> WorkspaceResult<()> {
        self.run_write_quiet(wt, false, "Stage hunk", move |r, id, _| stage_hunk(&r, &id, &p, &h))
            .await
    }
    pub async fn unstage_hunk(&self, wt: &str, p: String, h: String) -> WorkspaceResult<()> {
        self.run_write_quiet(wt, false, "Unstage hunk", move |r, id, _| unstage_hunk(&r, &id, &p, &h))
            .await
    }
    pub async fn stage_lines(&self, wt: &str, p: String, sel: BTreeMap<String, Vec<usize>>) -> WorkspaceResult<()> {
        self.run_write_quiet(wt, false, "Stage lines", move |r, id, _| stage_lines(&r, &id, &p, &sel))
            .await
    }
    pub async fn unstage_lines(&self, wt: &str, p: String, sel: BTreeMap<String, Vec<usize>>) -> WorkspaceResult<()> {
        self.run_write_quiet(wt, false, "Unstage lines", move |r, id, _| unstage_lines(&r, &id, &p, &sel))
            .await
    }
    pub async fn stage_intent_to_add(&self, wt: &str, paths: Vec<String>) -> WorkspaceResult<()> {
        self.run_write_quiet(wt, false, "Intent-to-add", move |r, id, _| stage_intent_to_add(&r, &id, &paths))
            .await
    }
    pub async fn revert_working_paths(&self, wt: &str, paths: Vec<String>) -> WorkspaceResult<()> {
        let n = paths.len();
        self.run_write(
            wt,
            false,
            Some(("revert_working_paths", move |_: &()| format!("{n} file(s)"))),
            "Revert paths",
            move |r, id, _| revert_working_paths(&r, &id, &paths),
        )
        .await
    }
    pub async fn merge_ref(&self, wt: &str, target: String) -> WorkspaceResult<GitOpResult> {
        self.run_write(
            wt,
            true,
            Some(("merge", |o: &GitOpResult| o.summary.clone())),
            "Merge",
            move |r, id, t| merge_ref(&r, &id, &target, t),
        )
        .await
    }
    pub async fn rebase_onto(&self, wt: &str, onto: String) -> WorkspaceResult<GitOpResult> {
        self.run_write(
            wt,
            true,
            Some(("rebase", |o: &GitOpResult| o.summary.clone())),
            "Rebase",
            move |r, id, t| rebase_onto(&r, &id, &onto, t),
        )
        .await
    }
    pub async fn cherry_pick_commit(&self, wt: &str, oid: String) -> WorkspaceResult<GitOpResult> {
        self.run_write(
            wt,
            true,
            Some(("cherry_pick", |o: &GitOpResult| o.summary.clone())),
            "Cherry-pick",
            move |r, id, t| cherry_pick_commit(&r, &id, &oid, t),
        )
        .await
    }
    pub async fn revert_commit(&self, wt: &str, oid: String) -> WorkspaceResult<GitOpResult> {
        self.run_write(
            wt,
            true,
            Some(("revert_commit", |o: &GitOpResult| o.summary.clone())),
            "Revert commit",
            move |r, id, t| revert_commit(&r, &id, &oid, t),
        )
        .await
    }
    pub async fn continue_ongoing_op(&self, wt: &str) -> WorkspaceResult<GitOpResult> {
        self.run_write(
            wt,
            true,
            Some(("continue_op", |o: &GitOpResult| o.summary.clone())),
            "Continue op",
            |r, id, t| continue_ongoing_op(&r, &id, t),
        )
        .await
    }
    pub async fn skip_ongoing_op(&self, wt: &str) -> WorkspaceResult<GitOpResult> {
        self.run_write(
            wt,
            true,
            Some(("skip_op", |o: &GitOpResult| o.summary.clone())),
            "Skip op",
            |r, id, t| skip_ongoing_op(&r, &id, t),
        )
        .await
    }
    pub async fn abort_ongoing_op(&self, wt: &str) -> WorkspaceResult<GitOpResult> {
        self.run_write(
            wt,
            true,
            Some(("abort_op", |o: &GitOpResult| o.summary.clone())),
            "Abort op",
            |r, id, _| abort_ongoing_op(&r, &id),
        )
        .await
    }
    pub async fn resolve_conflict(&self, wt: &str, path: String, res: ConflictResolution) -> WorkspaceResult<()> {
        self.run_write_quiet(wt, false, "Resolve conflict", move |r, id, _| resolve_conflict(&r, &id, &path, res))
            .await
    }
    pub async fn stash_save(&self, wt: &str, msg: String, inc: bool, paths: Vec<String>) -> WorkspaceResult<String> {
        self.run_write(wt, false, Some(("stash_save", Clone::clone)), "Stash save", move |r, id, _| {
            stash_save(&r, &id, &msg, inc, &paths)
        })
        .await
    }
    pub async fn stash_apply(&self, wt: &str, rf: String) -> WorkspaceResult<StashApplyOutcome> {
        self.run_write_quiet(wt, false, "Stash apply", move |r, id, _| stash_apply(&r, &id, &rf))
            .await
    }
    pub async fn stash_pop(&self, wt: &str, rf: String) -> WorkspaceResult<StashApplyOutcome> {
        self.run_write_quiet(wt, false, "Stash pop", move |r, id, _| stash_pop(&r, &id, &rf))
            .await
    }
    pub async fn stash_drop(&self, wt: &str, rf: String) -> WorkspaceResult<()> {
        self.run_write_quiet(wt, false, "Stash drop", move |r, id, _| stash_drop(&r, &id, &rf))
            .await
    }
    pub async fn stash_clear(&self, wt: &str) -> WorkspaceResult<()> {
        self.run_write(
            wt,
            false,
            Some(("stash_clear", |_: &()| "cleared stash".into())),
            "Stash clear",
            |r, id, t| stash_clear(&r, &id, t),
        )
        .await
    }
    pub async fn create_tag(&self, wt: &str, name: String, oid: Option<String>, msg: Option<String>) -> WorkspaceResult<()> {
        let ln = name.clone();
        self.run_write(wt, false, Some(("create_tag", move |_: &()| ln)), "Create tag", move |r, id, _| {
            create_tag(&r, &id, &name, oid.as_deref(), msg.as_deref())
        })
        .await
    }
    pub async fn delete_tag(&self, wt: &str, name: String) -> WorkspaceResult<()> {
        let ln = name.clone();
        self.run_write(wt, false, Some(("delete_tag", move |_: &()| ln)), "Delete tag", move |r, id, _| {
            delete_tag(&r, &id, &name)
        })
        .await
    }
    pub async fn push_tag(&self, wt: &str, remote: String, name: String) -> WorkspaceResult<String> {
        self.run_write(wt, false, Some(("push_tag", Clone::clone)), "Push tag", move |r, id, t| {
            push_tag(&r, &id, &remote, &name, t)
        })
        .await
    }
    pub async fn uncommit_head(&self, wt: &str) -> WorkspaceResult<UncommitOutcome> {
        self.run_write(
            wt,
            true,
            Some(("uncommit", |o: &UncommitOutcome| o.previous_short_oid.clone())),
            "Uncommit",
            |r, id, t| uncommit_head(&r, &id, t),
        )
        .await
    }
    pub async fn reword_commit(&self, wt: &str, oid: String, msg: String) -> WorkspaceResult<GitOpResult> {
        self.run_write(
            wt,
            true,
            Some(("reword", |o: &GitOpResult| o.summary.clone())),
            "Reword",
            move |r, id, t| reword_commit(&r, &id, &oid, &msg, t),
        )
        .await
    }
    pub async fn create_fixup_commit(&self, wt: &str, oid: String) -> WorkspaceResult<String> {
        self.run_write(wt, true, Some(("fixup", Clone::clone)), "Fixup", move |r, id, t| {
            create_fixup_commit(&r, &id, &oid, t)
        })
        .await
    }
    pub async fn set_worktree_lock(&self, wt: &str, target: String, locked: bool, reason: Option<String>) -> WorkspaceResult<()> {
        let pb = PathBuf::from(target.trim());
        self.run_write_quiet(wt, false, "Lock worktree", move |r, id, t| {
            set_worktree_lock(&r, &id, &pb, locked, reason.as_deref(), t)
        })
        .await
    }
    pub async fn prune_worktrees(&self, wt: &str) -> WorkspaceResult<String> {
        self.run_write_quiet(wt, false, "Prune worktrees", |r, id, t| prune_worktrees(&r, &id, t))
            .await
    }
    pub async fn unshallow_repo(&self, wt: &str) -> WorkspaceResult<String> {
        self.run_write(wt, true, Some(("unshallow", Clone::clone)), "Unshallow", |r, id, t| {
            unshallow_repo(&r, &id, t)
        })
        .await
    }
    pub async fn update_submodules(&self, wt: &str, init: bool, rec: bool) -> WorkspaceResult<String> {
        self.run_write(wt, true, Some(("submodule_update", Clone::clone)), "Submodules", move |r, id, t| {
            update_submodules(&r, &id, init, rec, t)
        })
        .await
    }
    pub async fn set_sparse_checkout(&self, wt: &str, pats: Vec<String>) -> WorkspaceResult<Vec<String>> {
        self.run_write(
            wt,
            true,
            Some(("sparse_checkout", |o: &Vec<String>| format!("{} patterns", o.len()))),
            "Sparse",
            move |r, id, t| set_sparse_checkout(&r, &id, &pats, t),
        )
        .await
    }
    pub async fn apply_patch_text(&self, wt: &str, text: String, three_way: bool) -> WorkspaceResult<String> {
        self.run_write(wt, false, Some(("apply_patch", Clone::clone)), "Apply patch", move |r, id, t| {
            apply_patch_text(&r, &id, &text, three_way, t)
        })
        .await
    }
    pub async fn write_gpg_config(&self, wt: &str, cfg: GpgConfig) -> WorkspaceResult<()> {
        self.run_write(
            wt,
            false,
            Some(("gpg_config", |_: &()| "updated".into())),
            "Write GPG",
            move |r, id, t| write_gpg_config(&r, &id, &cfg, t),
        )
        .await
    }

    pub fn relocate_repository(&self, old_id: &str, new_path: &Path) -> WorkspaceResult<RepositoryRecord> {
        let existing = self.get_repo_record(old_id)?;
        let id = resolve_identity(&self.runner, new_path, !existing.trusted)?;
        let abs = id.worktree_root.to_string_lossy().into_owned();
        self.storage
            .relocate_repository(old_id, &id.worktree_id, &id.repo_id, &abs, &id.display_name)?;
        self.tasks.cancel_reads_for_worktree(old_id);
        self.watchers.remove_repo(old_id);
        self.watchers
            .register_path(&id.worktree_id, id.worktree_root.clone(), existing.watch_live);
        lock_or_recover(&self.plans).retain(|_, e| !e.plan.touches_worktree(old_id));
        lock_or_recover(&self.diff_cache).invalidate_worktree(old_id);
        {
            let mut m = lock_or_recover(&self.identities);
            m.remove(old_id);
            m.insert(id.worktree_id.clone(), id.clone());
        }
        {
            let mut active = lock_or_recover(&self.active_worktree);
            if active.as_deref() == Some(old_id) {
                *active = Some(id.worktree_id.clone());
                self.view_gen.fetch_add(1, Ordering::SeqCst);
                lock_or_recover(&self.active_log).clear();
                self.watchers.set_active(Some(id.worktree_id.clone()));
            }
        }
        self.get_repo_record(&id.worktree_id)
    }

    pub fn resolve_safe_worktree_file(&self, wt: &str, rel: &str) -> WorkspaceResult<PathBuf> {
        Ok(safe_join_repo_path(&self.identity_and_trust(wt)?.0.worktree_root, rel)?)
    }
    pub fn resolve_trusted_worktree_root(&self, wt: &str) -> WorkspaceResult<PathBuf> {
        let rec = self.get_repo_record(wt)?;
        require_trusted(rec.trusted)?;
        Ok(self.fast_cached_identity(&rec)?.worktree_root)
    }
    pub fn preview_shelf(&self, wt: &str, shelf_id: &str) -> WorkspaceResult<ShelfEntry> {
        self.storage.get_shelf(wt, shelf_id)?.ok_or_else(|| WorkspaceError::Validation {
            message: "Shelf record not found for this repository".into(),
        })
    }

    pub fn import_patch_to_shelf(&self, wt: &str, name: String, patch_text: String) -> WorkspaceResult<ShelfEntry> {
        if patch_text.trim().is_empty() {
            return Err(WorkspaceError::Validation {
                message: "补丁内容不能为空".into(),
            });
        }
        let mut paths = Vec::new();
        for line in patch_text.lines() {
            let cand = line
                .strip_prefix("diff --git a/")
                .and_then(|r| r.split_once(" b/").map(|(l, _)| l))
                .or_else(|| line.strip_prefix("+++ b/").map(str::trim).filter(|c| *c != "/dev/null"));
            if let Some(p) = cand.filter(|p| !paths.iter().any(|x| x == p)) {
                paths.push(p.to_string());
            }
        }
        let title = if name.trim().is_empty() {
            format!("导入补丁 ({} 个文件)", paths.len())
        } else {
            name.trim().into()
        };
        Ok(self.storage.create_shelf(wt, &title, &patch_text, &[], &paths)?)
    }

    async fn preflight_batch<I, T, F>(
        &self,
        items: Vec<(RepositoryRecord, I)>,
        untrusted_msg: &'static str,
        label: &str,
        mut f: F,
    ) -> WorkspaceResult<(Vec<BatchPreflightItem>, Vec<T>)>
    where
        I: Send + 'static,
        T: Send + 'static,
        F: FnMut(&GitRunner, &RepositoryRecord, RepoIdentity, I) -> WorkspaceResult<Result<(BatchPreflightItem, T), BatchPreflightItem>>
            + Send
            + 'static,
    {
        let runner = self.runner.clone();
        spawn_panic(
            tokio::task::spawn_blocking(move || -> WorkspaceResult<_> {
                let (mut pf, mut tg) = (Vec::new(), Vec::new());
                for (rec, extra) in items {
                    let Ok(id) = resolve_identity(&runner, Path::new(&rec.path), !rec.trusted) else {
                        pf.push(batch_skip(&rec, "不可用".into(), "仓库路径失效或无法访问"));
                        continue;
                    };
                    if !rec.trusted {
                        pf.push(batch_skip(&rec, batch_branch_hint(&rec, "HEAD"), untrusted_msg));
                        continue;
                    }
                    match f(&runner, &rec, id, extra)? {
                        Ok((item, target)) => {
                            pf.push(item);
                            tg.push(target);
                        }
                        Err(skipped) => pf.push(skipped),
                    }
                }
                Ok((pf, tg))
            })
            .await,
            label,
        )?
    }

    pub async fn plan_operation(&self, request: OperationPlanRequest) -> WorkspaceResult<OperationPlanSummary> {
        let plan_id = Uuid::new_v4().to_string();
        match request {
            OperationPlanRequest::Commit {
                worktree_id,
                mode,
                selections,
                message,
                amend,
                and_push,
            } => {
                let rec = self.get_repo_record(&worktree_id)?;
                let id = self.fast_cached_identity(&rec)?;
                let (runner, id_c) = (self.runner.clone(), id.clone());
                let data = spawn_panic(
                    tokio::task::spawn_blocking(move || plan_commit(&runner, &id_c, mode, &selections, &message, amend)).await,
                    "Plan commit",
                )??;
                let mut warnings = Vec::new();
                if amend {
                    warnings.push("修订上次提交会改写当前分支最近一笔历史，请确认尚未推送或已了解影响。".into());
                }
                if !rec.trusted {
                    warnings.push("该仓库尚未标记为信任；请先确认是否允许执行仓库钩子。".into());
                }
                self.insert_plan(
                    plan_id.clone(),
                    StoredPlan::Commit {
                        identity: id,
                        data: Box::new(data.clone()),
                        and_push,
                    },
                );
                Ok(OperationPlanSummary {
                    plan_id,
                    kind: PlanKind::Commit,
                    worktree_id: Some(worktree_id),
                    commit_preview: Some(data),
                    and_push,
                    push_preview: None,
                    batch_preflight: Vec::new(),
                    trusted: rec.trusted,
                    warnings,
                })
            }
            OperationPlanRequest::Push {
                worktree_id,
                remote,
                local_branch,
                set_upstream,
                force_with_lease,
                expected_remote_oid,
                target_commit_oid,
            } => {
                let rec = self.get_repo_record(&worktree_id)?;
                let id = self.fast_cached_identity(&rec)?;
                let (runner, id_c, tc) = (self.runner.clone(), id.clone(), target_commit_oid.clone());
                let push = spawn_panic(
                    tokio::task::spawn_blocking(move || {
                        let pv = preview_push_up_to(&runner, &id_c, tc.as_deref())?;
                        if pv.local_branch != local_branch
                            || (!remote.is_empty() && remote != pv.remote)
                            || (expected_remote_oid.is_some() && expected_remote_oid != pv.expected_remote_oid)
                        {
                            return Err(stale("目标分支、远端或租约与预览不一致"));
                        }
                        PushPlan::new(&runner, &id_c, pv, set_upstream, force_with_lease)
                    })
                    .await,
                    "Preview push",
                )??;
                let pv = push.preview.clone();
                let mut warnings = Vec::new();
                if !rec.trusted {
                    warnings.push("推送前需将仓库标记为已信任，以允许凭据助手与远端访问。".into());
                }
                let eff = pv.expected_remote_oid.clone();
                if force_with_lease {
                    let Some(ref oid) = eff else {
                        return Err(WorkspaceError::Validation {
                            message: "远端尚无跟踪提交，禁止执行受保护强推 (--force-with-lease)".into(),
                        });
                    };
                    warnings.push(format!(
                        "即将启用受保护强推 (--force-with-lease)：仅当远端分支仍指向 {} 时才会覆盖远端历史。",
                        short_oid(oid)
                    ));
                }
                if let Some(ref tid) = target_commit_oid {
                    warnings.push(format!("本次推送只会将远端分支推进到选定提交 {}。", short_oid(tid)));
                }
                self.insert_plan(
                    plan_id.clone(),
                    StoredPlan::Push {
                        identity: id,
                        plan: Box::new(push),
                    },
                );
                Ok(OperationPlanSummary {
                    plan_id,
                    kind: PlanKind::Push,
                    worktree_id: Some(worktree_id),
                    commit_preview: None,
                    and_push: false,
                    push_preview: Some(pv),
                    batch_preflight: Vec::new(),
                    trusted: rec.trusted,
                    warnings,
                })
            }
            OperationPlanRequest::UpdateFf { worktree_id } => {
                let rec = self.get_repo_record(&worktree_id)?;
                let id = self.fast_cached_identity(&rec)?;
                let snapshot = self
                    .run_read(&worktree_id, TaskPriority::Active, None, "Preview update", |r, id, u, _| {
                        require_trusted(!u)?;
                        Snapshot::capture(&r, &id)
                    })
                    .await?;
                self.insert_plan(
                    plan_id.clone(),
                    StoredPlan::UpdateFf {
                        identity: id,
                        snapshot: Box::new(snapshot),
                    },
                );
                Ok(OperationPlanSummary {
                    plan_id,
                    kind: PlanKind::UpdateFf,
                    worktree_id: Some(worktree_id),
                    commit_preview: None,
                    and_push: false,
                    push_preview: None,
                    batch_preflight: Vec::new(),
                    trusted: rec.trusted,
                    warnings: Vec::new(),
                })
            }
            OperationPlanRequest::BatchFetch { worktree_ids } => {
                let items = self.load_batch_records(&worktree_ids)?.into_iter().map(|r| (r, ())).collect();
                let (pf, tg) = self
                    .preflight_batch(
                        items,
                        "未信任仓库，已跳过远端操作",
                        "Batch fetch preflight",
                        |r, rec, id, ()| {
                            let remotes = list_remotes(r, &id, false, None)?;
                            if remotes.is_empty() {
                                return Ok(Err(batch_skip(rec, batch_branch_hint(rec, "未知"), "未配置远端仓库")));
                            }
                            let rem = remotes.iter().find(|x| x.name == "origin").unwrap_or(&remotes[0]).name.clone();
                            let item = batch_ready(rec, batch_branch_hint(rec, "HEAD"), Some(rem));
                            Ok(Ok((item.clone(), (id, item))))
                        },
                    )
                    .await?;
                self.insert_plan(plan_id.clone(), StoredPlan::BatchFetch { targets: tg });
                Ok(Self::batch_summary(plan_id, PlanKind::BatchFetch, pf, Vec::new()))
            }
            OperationPlanRequest::BatchCheckout {
                worktree_ids,
                branch_name,
                create_if_missing,
            } => {
                let br = branch_name.clone();
                let items = self.load_batch_records(&worktree_ids)?.into_iter().map(|r| (r, ())).collect();
                let (pf, tg) = self
                    .preflight_batch(
                        items,
                        "未信任仓库，已跳过切换",
                        "Batch checkout preflight",
                        move |r, rec, id, ()| {
                            let st = read_status_with_options(r, &id, false, false, None)?;
                            if st.entries.iter().any(|e| e.is_conflict || e.is_staged || e.is_unstaged) {
                                return Ok(Err(batch_skip(rec, st.branch_head, "存在未提交改动或冲突，已跳过切换")));
                            }
                            let item = batch_ready(rec, st.branch_head, Some(br.clone()));
                            Ok(Ok((item.clone(), (id, item))))
                        },
                    )
                    .await?;
                self.insert_plan(
                    plan_id.clone(),
                    StoredPlan::BatchCheckout {
                        branch_name,
                        create_if_missing,
                        targets: tg,
                    },
                );
                Ok(Self::batch_summary(plan_id, PlanKind::BatchCheckout, pf, Vec::new()))
            }
            OperationPlanRequest::BatchCommit { items } => {
                let mut pairs = Vec::with_capacity(items.len());
                for t in items {
                    if let Some(rec) = self.storage.get_repository(&t.worktree_id)? {
                        pairs.push((rec, t));
                    }
                }
                let (pf, tg) = self
                    .preflight_batch(
                        pairs,
                        "未信任仓库，已跳过批量提交",
                        "Batch commit preflight",
                        |r, rec, id, t| {
                            let st = read_status_with_options(r, &id, false, false, None)?;
                            let sels: Vec<PathSelection> = if t.mode == CommitMode::Checkbox {
                                st.entries
                                    .iter()
                                    .filter(|e| !e.is_staged && !e.is_conflict)
                                    .map(|e| PathSelection::WholeFile { path: e.path.clone() })
                                    .collect()
                            } else {
                                Vec::new()
                            };
                            match plan_commit_with_status(r, &id, &st, t.mode, &sels, &t.message, false) {
                                Ok(pd) => {
                                    let item = batch_ready(rec, st.branch_head, Some(format!("{} 个文件", pd.preview_files.len())));
                                    Ok(Ok((item.clone(), (id, pd, item))))
                                }
                                Err(err) => Ok(Err(batch_skip(rec, st.branch_head, err.to_string()))),
                            }
                        },
                    )
                    .await?;
                self.insert_plan(plan_id.clone(), StoredPlan::BatchCommit { targets: tg });
                Ok(Self::batch_summary(
                    plan_id,
                    PlanKind::BatchCommit,
                    pf,
                    vec!["批量提交逐仓独立执行，某仓失败不会回滚已成功仓库。".into()],
                ))
            }
            OperationPlanRequest::BatchPush { worktree_ids } => {
                let items = self.load_batch_records(&worktree_ids)?.into_iter().map(|r| (r, ())).collect();
                let (pf, tg) = self
                    .preflight_batch(
                        items,
                        "未信任仓库，已跳过推送",
                        "Batch push preflight",
                        |r, rec, id, ()| match preview_push(r, &id) {
                            Ok(pv) => {
                                let item = batch_ready(rec, pv.local_branch.clone(), Some(format!("{}/{}", pv.remote, pv.remote_branch)));
                                let push = PushPlan::new(r, &id, pv, false, false)?;
                                Ok(Ok((item.clone(), (id, push, item))))
                            }
                            Err(err) => Ok(Err(batch_skip(rec, "HEAD".into(), err.to_string()))),
                        },
                    )
                    .await?;
                self.insert_plan(plan_id.clone(), StoredPlan::BatchPush { targets: tg });
                Ok(Self::batch_summary(
                    plan_id,
                    PlanKind::BatchPush,
                    pf,
                    vec!["批量推送逐仓执行，若其中一仓失败不会自动回退其余仓库。".into()],
                ))
            }
        }
    }

    async fn exec_batch_seq<T, F>(
        &self,
        targets: Vec<(RepoIdentity, BatchPreflightItem, T)>,
        invalidate: bool,
        unknown_msg: &str,
        f: F,
    ) -> Vec<BatchItemOutcome>
    where
        T: Send + 'static,
        F: FnMut(GitRunner, Arc<Storage>, RepoIdentity, bool, T) -> GitResult<String> + Clone + Send + 'static,
    {
        let mut outcomes = Vec::with_capacity(targets.len());
        for (id, item, extra) in targets {
            let trusted = self
                .storage
                .get_repository(&id.worktree_id)
                .ok()
                .flatten()
                .is_some_and(|r| r.trusted);
            let lock = self.write_locks.lock_for(&id.repo_id);
            let _guard = lock.lock().await;
            if invalidate {
                self.invalidate_active_buffers(&id.worktree_id);
            }
            let (runner, storage, id_c, mut op) = (self.runner.clone(), Arc::clone(&self.storage), id.clone(), f.clone());
            let res = tokio::task::spawn_blocking(move || op(runner, storage, id_c, trusted, extra)).await;
            outcomes.push(match res {
                Ok(Ok(msg)) => batch_outcome(&item, BatchItemStatus::Succeeded, msg, false),
                Ok(Err(err)) => batch_outcome(&item, BatchItemStatus::Failed, err.to_string(), true),
                Err(_) => batch_outcome(&item, BatchItemStatus::Unknown, unknown_msg.into(), true),
            });
        }
        outcomes
    }

    pub async fn execute_plan<F>(&self, plan_id: &str, mut on_progress: F) -> WorkspaceResult<PlanProgressEvent>
    where
        F: FnMut(PlanProgressEvent) + Send,
    {
        let plan = self.take_plan(plan_id)?;
        let task_id = Uuid::new_v4().to_string();
        match plan {
            StoredPlan::Commit { identity, data, and_push } => {
                require_trusted(self.get_repo_record(&identity.worktree_id)?.trusted)?;
                let _tg = self
                    .tasks
                    .track(task_id.clone(), identity.worktree_id.clone(), TaskKind::Write, CancelToken::new());
                let lock = self.write_locks.lock_for(&identity.repo_id);
                let _guard = lock.lock().await;
                self.invalidate_active_buffers(&identity.worktree_id);
                let (runner, storage, id_c, msg) = (
                    self.runner.clone(),
                    Arc::clone(&self.storage),
                    identity.clone(),
                    data.message.clone(),
                );
                let outcome = spawn_panic(
                    tokio::task::spawn_blocking(move || {
                        execute_commit(&runner, &id_c, &data, PostCommitSyncMode::Normal, |r| {
                            storage
                                .upsert_recovery_record(r)
                                .map_err(|e| GitError::Validation { message: e.to_string() })
                        })
                    })
                    .await,
                    "Execute commit",
                )??;
                let _ = self.storage.push_commit_message_history(&identity.worktree_id, &msg);
                let _ = self
                    .storage
                    .append_operation_log(&identity.repo_id, &identity.worktree_id, "commit", "ok", &outcome.short_head);
                let (push_pending, push_error) = if and_push {
                    let (r, ic) = (self.runner.clone(), identity.clone());
                    match tokio::task::spawn_blocking(move || preview_push(&r, &ic)).await {
                        Ok(Ok(p)) if p.head_oid == outcome.new_head => (Some(p), None),
                        Ok(Err(e)) => (None, Some(e.to_string())),
                        _ => (None, Some("推送预览已失效，请核对当前分支".into())),
                    }
                } else {
                    (None, None)
                };
                let mut evt = PlanProgressEvent::base(
                    task_id,
                    plan_id,
                    if push_pending.is_some() {
                        "commit_done_ready_push"
                    } else if and_push {
                        "commit_done_push_failed"
                    } else {
                        "commit_done"
                    },
                    true,
                );
                evt.error = push_error;
                evt.commit_outcome = Some(outcome);
                evt.push_pending_after_commit = push_pending;
                on_progress(evt.clone());
                Ok(evt)
            }
            StoredPlan::Rewrite { .. } => Err(stale("改写计划必须在对应的确认窗口执行").into()),
            StoredPlan::Push { identity, plan } => {
                let action = if plan.force_label() { "push_force_lease" } else { "push" };
                let res = self
                    .run_write(
                        &identity.worktree_id,
                        false,
                        Some((action, |o: &PushOutcome| o.summary.clone())),
                        "Push",
                        move |r, id, t| plan.send(&r, &id, t),
                    )
                    .await?;
                let mut evt = PlanProgressEvent::base(task_id, plan_id, "push_done", true);
                evt.push_outcome = Some(res);
                on_progress(evt.clone());
                Ok(evt)
            }
            StoredPlan::UpdateFf { identity, snapshot } => {
                let trusted = self.get_repo_record(&identity.worktree_id)?.trusted;
                require_trusted(trusted)?;
                let lock = self.write_locks.lock_for(&identity.repo_id);
                let _guard = lock.lock().await;
                self.invalidate_active_buffers(&identity.worktree_id);
                let (runner, id_c) = (self.runner.clone(), identity.clone());
                let outcome = spawn_panic(
                    tokio::task::spawn_blocking(move || {
                        snapshot.verify(&runner, &id_c)?;
                        update_fast_forward(&runner, &id_c, trusted)
                    })
                    .await,
                    "Update",
                )??;
                let _ = self
                    .storage
                    .append_operation_log(&identity.repo_id, &identity.worktree_id, "update_ff", "ok", &outcome.summary);
                let mut evt = PlanProgressEvent::base(task_id, plan_id, "update_done", true);
                evt.update_outcome = Some(outcome);
                on_progress(evt.clone());
                Ok(evt)
            }
            StoredPlan::BatchFetch { targets } => {
                let sem = Arc::new(tokio::sync::Semaphore::new(2));
                let handles: Vec<_> = targets
                    .into_iter()
                    .map(|(id, item)| {
                        let (sem, runner, locks, storage) = (
                            Arc::clone(&sem),
                            self.runner.clone(),
                            Arc::clone(&self.write_locks),
                            Arc::clone(&self.storage),
                        );
                        tokio::spawn(async move {
                            let Ok(_p) = sem.acquire_owned().await else {
                                return batch_outcome(&item, BatchItemStatus::Cancelled, "获取已取消".into(), true);
                            };
                            let trusted = storage.get_repository(&id.worktree_id).ok().flatten().is_some_and(|r| r.trusted);
                            let lock = locks.lock_for(&id.repo_id);
                            let _g = lock.lock().await;
                            let (ic, rem) = (id.clone(), item.remote.clone());
                            match tokio::task::spawn_blocking(move || fetch_remote(&runner, &ic, rem.as_deref(), trusted, None)).await {
                                Ok(Ok(FetchOutcome { summary, .. })) => {
                                    let _ = storage.append_operation_log(&id.repo_id, &id.worktree_id, "batch_fetch", "ok", &summary);
                                    batch_outcome(&item, BatchItemStatus::Succeeded, summary, false)
                                }
                                Ok(Err(e)) => {
                                    let m = e.to_string();
                                    let _ = storage.append_operation_log(&id.repo_id, &id.worktree_id, "batch_fetch", "failed", &m);
                                    batch_outcome(&item, BatchItemStatus::Failed, m, true)
                                }
                                Err(_) => batch_outcome(&item, BatchItemStatus::Unknown, "获取任务异常终止，请复核远端状态".into(), true),
                            }
                        })
                    })
                    .collect();
                let mut outcomes = Vec::with_capacity(handles.len());
                for h in handles {
                    if let Ok(item) = h.await {
                        outcomes.push(item);
                        let mut p = PlanProgressEvent::base(task_id.clone(), plan_id, "batch_progress", false);
                        p.batch_items = outcomes.clone();
                        on_progress(p);
                    }
                }
                let mut evt = PlanProgressEvent::base(task_id, plan_id, "batch_done", true);
                evt.batch_items = outcomes;
                on_progress(evt.clone());
                Ok(evt)
            }
            StoredPlan::BatchCheckout {
                branch_name,
                create_if_missing,
                targets,
            } => {
                let packed = targets.into_iter().map(|(id, it)| (id, it, branch_name.clone())).collect();
                let outcomes = self
                    .exec_batch_seq(packed, true, "切分支任务异常", move |r, _, id, t, br| {
                        require_trusted(t)?;
                        if let Err(e) = checkout_branch(&r, &id, &br) {
                            if create_if_missing {
                                create_branch(&r, &id, &br, None, true)?;
                            } else {
                                return Err(e);
                            }
                        }
                        Ok(format!("已切换到 {br}"))
                    })
                    .await;
                let mut evt = PlanProgressEvent::base(task_id, plan_id, "batch_done", true);
                evt.batch_items = outcomes;
                on_progress(evt.clone());
                Ok(evt)
            }
            StoredPlan::BatchCommit { targets } => {
                let packed = targets.into_iter().map(|(id, d, it)| (id, it, d)).collect();
                let outcomes = self
                    .exec_batch_seq(
                        packed,
                        true,
                        "提交任务异常，请核对 HEAD 与恢复记录",
                        |r, st, id, t, data| {
                            require_trusted(t)?;
                            let msg = data.message.clone();
                            let co = execute_commit(&r, &id, &data, PostCommitSyncMode::Normal, |rec| {
                                st.upsert_recovery_record(rec)
                                    .map_err(|e| GitError::Validation { message: e.to_string() })
                            })?;
                            let _ = st.push_commit_message_history(&id.worktree_id, &msg);
                            let _ = st.append_operation_log(&id.repo_id, &id.worktree_id, "batch_commit", "ok", &co.short_head);
                            Ok(format!("已提交 {}", co.short_head))
                        },
                    )
                    .await;
                let mut evt = PlanProgressEvent::base(task_id, plan_id, "batch_done", true);
                evt.batch_items = outcomes;
                on_progress(evt.clone());
                Ok(evt)
            }
            StoredPlan::BatchPush { targets } => {
                let packed = targets.into_iter().map(|(id, push, it)| (id, it, push)).collect();
                let outcomes = self
                    .exec_batch_seq(packed, false, "推送结果未知，请核对远端", |r, st, id, t, push| {
                        let po = push.send(&r, &id, t)?;
                        let _ = st.append_operation_log(&id.repo_id, &id.worktree_id, "batch_push", "ok", &po.summary);
                        Ok(po.summary)
                    })
                    .await;
                let mut evt = PlanProgressEvent::base(task_id, plan_id, "batch_done", true);
                evt.batch_items = outcomes;
                on_progress(evt.clone());
                Ok(evt)
            }
        }
    }

    pub fn cancel_task(&self, task_id: &str) -> WorkspaceResult<bool> {
        self.tasks.cancel_task(task_id)
    }

    pub fn check_recovery(&self, worktree_id: &str) -> WorkspaceResult<Vec<(RecoveryRecord, RecoveryDiagnosis)>> {
        let (identity, _) = self.identity_and_trust(worktree_id)?;
        self.storage
            .list_pending_recoveries(Some(worktree_id))?
            .into_iter()
            .map(|rec| Ok((rec.clone(), inspect_recovery(&self.runner, &identity, &rec)?)))
            .collect()
    }

    pub async fn apply_recovery_by_id(&self, wt: &str, record_id: &str) -> WorkspaceResult<RecoveryDiagnosis> {
        let (identity, untrusted) = self.identity_and_trust(wt)?;
        require_trusted(!untrusted)?;
        let lock = self.write_locks.lock_for(&identity.repo_id);
        let _guard = lock.lock().await;
        self.invalidate_active_buffers(wt);
        let mut rec = self
            .storage
            .list_pending_recoveries(Some(wt))?
            .into_iter()
            .find(|r| r.id == record_id)
            .ok_or_else(|| WorkspaceError::Validation {
                message: format!("Recovery record `{record_id}` not found"),
            })?;
        let (runner, id_c) = (self.runner.clone(), identity.clone());
        let (rec, diag) = spawn_panic(
            tokio::task::spawn_blocking(move || -> GitResult<_> {
                let d = apply_recovery(&runner, &id_c, &mut rec)?;
                Ok((rec, d))
            })
            .await,
            "Apply recovery",
        )??;
        self.storage.upsert_recovery_record(&rec)?;
        Ok(diag)
    }

    pub fn get_diagnostics(&self) -> WorkspaceResult<DiagnosticsSnapshot> {
        let repos = self.storage.list_repositories()?;
        Ok(DiagnosticsSnapshot {
            open_repo_count: repos.len(),
            live_watch_count: repos.iter().filter(|r| r.watch_live).count(),
            active_watcher_count: self.watchers.active_watcher_count(),
            active_task_count: self.tasks.active_count(),
            log_cache_bytes: lock_or_recover(&self.active_log).total_bytes(),
            diff_cache_bytes: lock_or_recover(&self.diff_cache).total_bytes,
            view_gen: self.current_view_gen(),
            db_path: self.storage.db_path().display().to_string(),
        })
    }

    pub async fn add_worktree(
        &self,
        wt: &str,
        target: String,
        branch: String,
        create: bool,
        start: Option<String>,
        open_after: bool,
    ) -> WorkspaceResult<WorktreeInfo> {
        let pb = PathBuf::from(target.trim());
        let (_, untrusted) = self.identity_and_trust(wt)?;
        let info = self
            .run_write(
                wt,
                false,
                Some(("add_worktree", |w: &WorktreeInfo| w.path.clone())),
                "Add worktree",
                move |r, id, t| add_worktree(&r, &id, &pb, &branch, create, start.as_deref(), t),
            )
            .await?;
        if open_after {
            let _ = self.add_repository(Path::new(&info.path), !untrusted);
        }
        Ok(info)
    }

    pub async fn remove_worktree(&self, wt: &str, target: String, force: bool) -> WorkspaceResult<()> {
        let (pb, key, lp) = (
            PathBuf::from(target.trim()),
            canonical_path_key(Path::new(target.trim())),
            target.clone(),
        );
        self.run_write(
            wt,
            false,
            Some(("remove_worktree", move |_: &()| lp)),
            "Remove worktree",
            move |r, id, t| remove_worktree(&r, &id, &pb, force, t),
        )
        .await?;
        if let Ok(repos) = self.storage.list_repositories() {
            for r in repos {
                if canonical_path_key(Path::new(&r.path)) == key {
                    let _ = self.remove_repository(&r.worktree_id);
                }
            }
        }
        Ok(())
    }

    pub fn read_exclude_file(&self, wt: &str) -> WorkspaceResult<String> {
        Ok(read_exclude_file(&self.identity_and_trust(wt)?.0)?)
    }
    pub fn write_exclude_file(&self, wt: &str, content: String) -> WorkspaceResult<()> {
        let (id, untrusted) = self.identity_and_trust(wt)?;
        write_exclude_file(&id, &content, !untrusted)?;
        let _ = self
            .storage
            .append_operation_log(&id.repo_id, wt, "write_exclude", "ok", "info/exclude updated");
        Ok(())
    }

    pub async fn get_remote_review_url(&self, wt: &str) -> WorkspaceResult<Option<RemoteReviewUrl>> {
        self.run_read(wt, TaskPriority::Active, None, "Review URL", |r, id, u, _| {
            let st = read_status_with_options(&r, &id, u, false, None)?;
            let rems = list_remotes(&r, &id, u, None)?;
            let pref = st.upstream.as_deref().and_then(|s| s.split('/').next()).unwrap_or("origin");
            let chosen = rems
                .iter()
                .find(|x| x.name == pref)
                .or_else(|| rems.iter().find(|x| x.name == "origin"))
                .or_else(|| rems.first());
            Ok(chosen
                .and_then(|c| c.push_url.as_ref().or(c.fetch_url.as_ref()))
                .and_then(|u| build_remote_review_url(u, &st.branch_head)))
        })
        .await
    }

    fn batch_summary(
        plan_id: String,
        kind: PlanKind,
        batch_preflight: Vec<BatchPreflightItem>,
        warnings: Vec<String>,
    ) -> OperationPlanSummary {
        OperationPlanSummary {
            plan_id,
            kind,
            worktree_id: None,
            commit_preview: None,
            and_push: false,
            push_preview: None,
            batch_preflight,
            trusted: true,
            warnings,
        }
    }
    fn load_batch_records(&self, ids: &[String]) -> WorkspaceResult<Vec<RepositoryRecord>> {
        ids.iter()
            .filter_map(|id| self.storage.get_repository(id).transpose())
            .collect::<Result<_, _>>()
            .map_err(Into::into)
    }
    fn get_repo_record(&self, wt: &str) -> WorkspaceResult<RepositoryRecord> {
        self.storage
            .get_repository(wt)?
            .ok_or_else(|| WorkspaceError::UnknownRepository { worktree_id: wt.into() })
    }
    fn invalidate_active_buffers(&self, wt: &str) {
        self.tasks.cancel_reads_for_worktree(wt);
        lock_or_recover(&self.diff_cache).invalidate_worktree(wt);
        if lock_or_recover(&self.active_worktree).as_deref() == Some(wt) {
            lock_or_recover(&self.active_log).clear();
        }
    }
    fn check_view_gen(&self, expected: u64) -> WorkspaceResult<()> {
        let current = self.current_view_gen();
        if expected != current {
            return Err(WorkspaceError::StaleViewGen { expected, current });
        }
        Ok(())
    }
    fn fast_cached_identity(&self, rec: &RepositoryRecord) -> WorkspaceResult<RepoIdentity> {
        if let Some(mut cached) = lock_or_recover(&self.identities).get(&rec.worktree_id).cloned() {
            if cached.git_dir.join("HEAD").is_file() {
                cached.ongoing_op = detect_ongoing_op(&cached.git_dir);
                return Ok(cached);
            }
        }
        let id = resolve_identity(&self.runner, Path::new(&rec.path), !rec.trusted)?;
        lock_or_recover(&self.identities).insert(rec.worktree_id.clone(), id.clone());
        Ok(id)
    }
    fn identity_and_trust(&self, wt: &str) -> WorkspaceResult<(RepoIdentity, bool)> {
        let rec = self.get_repo_record(wt)?;
        Ok((self.fast_cached_identity(&rec)?, !rec.trusted))
    }
}
