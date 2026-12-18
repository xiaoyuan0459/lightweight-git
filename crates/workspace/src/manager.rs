mod cache;
mod guarded;
mod ops;
mod plans;
mod shelf;
mod types;

pub use cache::{DIFF_CACHE_LIMIT_BYTES, LOG_CACHE_LIMIT_BYTES};
pub use types::*;

use crate::error::{WorkspaceError, WorkspaceResult};
use crate::scheduler::{ReadScheduler, RepoWriteLockMap, TaskKind, TaskPriority, TaskRegistry};
use crate::watcher::{RepoWatcherManager, StaleCallback, MAX_EXTRA_LIVE_WATCHES};
use cache::{ActiveLogState, DiffCache, LogSessionPool};
use git_core::diff::MAX_DIFF_BYTES;
use git_core::identity::{clone_repository, detect_ongoing_op, init_repository, resolve_identity, RepoIdentity};
use git_core::process::{require_trusted, safe_join_repo_path};
use git_core::status::read_status_with_options;
use git_core::{CancelToken, GitError, GitResult, GitRunner};
use guarded::stale;
use plans::batch_branch_hint;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use storage::{
    AppSettings, ChangelistRecord, CommitMessageHistoryEntry, DraftRecord, OperationLogRecord, RepositoryRecord, ShelfSummary,
    ShelvedUntrackedFile, Storage, ViewStateRecord,
};
use uuid::Uuid;

const MAX_STORED_PLANS: usize = 64;
const PLAN_TTL: Duration = Duration::from_secs(900);

fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn spawn_panic<T>(res: Result<T, tokio::task::JoinError>, label: &str) -> WorkspaceResult<T> {
    res.map_err(|_| WorkspaceError::Validation {
        message: format!("{label} panicked"),
    })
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

    /// Stores credentials for the current session; optionally hands them to the system Git credential helper.
    pub fn set_git_credentials(&self, host: &str, protocol: &str, username: &str, password: &str, remember: bool) -> WorkspaceResult<()> {
        let credential = git_core::process::StoredCredential {
            protocol: protocol.trim().to_ascii_lowercase(),
            host: host.trim().to_ascii_lowercase(),
            username: username.to_string(),
            password: password.to_string(),
        };
        if remember {
            self.runner.remember_credential(&credential)?;
        }
        self.runner.set_credential(credential);
        Ok(())
    }

    pub fn clear_git_credentials(&self) {
        self.runner.clear_credential();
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

    pub fn cancel_task(&self, task_id: &str) -> WorkspaceResult<bool> {
        self.tasks.cancel_task(task_id)
    }

    pub fn clear_caches(&self) -> WorkspaceResult<()> {
        self.storage.clear_caches()?;
        lock_or_recover(&self.active_log).clear();
        lock_or_recover(&self.diff_cache).clear();
        Ok(())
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

    pub fn resolve_safe_worktree_file(&self, wt: &str, rel: &str) -> WorkspaceResult<PathBuf> {
        Ok(safe_join_repo_path(&self.identity_and_trust(wt)?.0.worktree_root, rel)?)
    }

    pub fn resolve_trusted_worktree_root(&self, wt: &str) -> WorkspaceResult<PathBuf> {
        let rec = self.get_repo_record(wt)?;
        require_trusted(rec.trusted)?;
        Ok(self.fast_cached_identity(&rec)?.worktree_root)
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
