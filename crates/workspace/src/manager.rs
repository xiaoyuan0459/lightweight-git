mod cache;
mod guarded;
mod ops;
mod plans;
mod reviews;
pub use reviews::ReviewProvider;
mod shelf;
mod types;

pub use cache::{DIFF_CACHE_LIMIT_BYTES, LOG_CACHE_LIMIT_BYTES};
pub use types::*;

use crate::error::{WorkspaceError, WorkspaceResult};
use crate::scheduler::{ReadScheduler, RepoWriteLockMap, TaskKind, TaskPriority, TaskRegistry};
use crate::watcher::{RepoWatcherManager, StaleCallback, MAX_EXTRA_LIVE_WATCHES};
use cache::{ActiveLogState, DiffCache, LogSessionPool};
use chrono::Utc;
use git_core::config::{read_repo_credential_config, set_repo_use_http_path, test_remote_auth, unset_repo_use_http_path};
use git_core::diff::MAX_DIFF_BYTES;
use git_core::github::{inspect_fork_workflow, sync_branch_with_upstream, ForkWorkflowStatus};
use git_core::identity::{clone_repository, detect_ongoing_op, init_repository, resolve_identity, RepoIdentity};
use git_core::process::{normalize_cred_path, require_trusted, safe_join_repo_path, validate_credential_field, StoredCredential};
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
    AccountProfileRecord, AppSettings, ChangelistRecord, CommitMessageHistoryEntry, DraftRecord, OperationLogRecord, RepositoryRecord,
    ShelfSummary, ShelvedUntrackedFile, Storage, ViewStateRecord,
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
    credential_binding_lock: Mutex<()>,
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
            credential_binding_lock: Mutex::new(()),
        })
    }

    pub fn current_view_gen(&self) -> u64 {
        self.view_gen.load(Ordering::SeqCst)
    }

    fn normalize_auth_kind(raw: Option<&str>) -> String {
        match raw.map(str::trim).unwrap_or("fine_grained_pat") {
            "classic_pat" => "classic_pat".into(),
            "password" => "password".into(),
            "ssh" => "ssh".into(),
            _ => "fine_grained_pat".into(),
        }
    }

    fn normalize_cred_protocol(raw: Option<&str>) -> String {
        match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("http") => "http".into(),
            Some("ssh") => "ssh".into(),
            _ => "https".into(),
        }
    }

    fn profile_view(&self, rec: AccountProfileRecord) -> AccountProfileView {
        let has_session_secret = self.runner.has_account_credential(&rec.id);
        AccountProfileView {
            id: rec.id,
            label: rec.label,
            protocol: rec.protocol,
            host: rec.host,
            username: rec.username,
            path_scope: rec.path_scope,
            auth_kind: rec.auth_kind,
            stored_in_os_manager: rec.stored_in_os_manager,
            has_session_secret,
            created_at: rec.created_at,
            updated_at: rec.updated_at,
        }
    }

    fn refresh_bound_repos_for_account(&self, profile: &AccountProfileRecord, cred: &StoredCredential) {
        let _binding = lock_or_recover(&self.credential_binding_lock);
        let Ok(bindings) = self.storage.list_repo_account_bindings() else {
            return;
        };
        for b in bindings.into_iter().filter(|b| b.account_id == profile.id) {
            if let Ok((identity, untrusted)) = self.identity_and_trust(&b.worktree_id) {
                let repo_path = read_repo_credential_config(&self.runner, &identity, untrusted)
                    .ok()
                    .and_then(|c| c.repo_path);
                let mut scoped = cred.clone();
                scoped.path = profile.path_scope.clone().or(repo_path);
                self.runner.set_repo_credential(&identity.worktree_root, scoped);
            }
        }
    }

    fn hydrate_repo_credential(&self, worktree_id: &str, identity: &RepoIdentity, untrusted: bool) {
        let _binding = lock_or_recover(&self.credential_binding_lock);
        if self.runner.repo_credential(&identity.worktree_root).is_some() {
            return;
        }
        let Ok(Some(account_id)) = self.storage.get_repo_account_binding(worktree_id) else {
            return;
        };
        let Ok(Some(profile)) = self.storage.get_account_profile(&account_id) else {
            return;
        };
        let repo_path = read_repo_credential_config(&self.runner, identity, untrusted)
            .ok()
            .and_then(|c| c.repo_path);
        let effective_path = profile.path_scope.clone().or(repo_path);

        let resolved = self.runner.account_credential(&account_id).or_else(|| {
            if untrusted || !profile.stored_in_os_manager {
                return None;
            }
            let filled = self
                .runner
                .fill_credential(
                    Some(&identity.worktree_root),
                    &profile.protocol,
                    &profile.host,
                    profile.path_scope.as_deref(),
                    Some(&profile.username),
                )
                .ok()
                .flatten()?;
            self.runner.set_account_credential(&account_id, filled.clone());
            Some(filled)
        });
        if let Some(mut cred) = resolved {
            cred.path = effective_path;
            self.runner.set_repo_credential(&identity.worktree_root, cred);
        }
    }

    /// Stores credentials for the current session; optionally saves to the OS credential helper and profile store.
    #[expect(clippy::too_many_arguments, reason = "IPC credential prompt entry point")]
    pub fn set_git_credentials(
        &self,
        host: &str,
        protocol: &str,
        username: &str,
        password: &str,
        remember: bool,
        worktree_id: Option<&str>,
        repo_path: Option<&str>,
        save_profile: bool,
        profile_label: Option<&str>,
        auth_kind: Option<&str>,
    ) -> WorkspaceResult<()> {
        let clean_host = host.trim().trim_end_matches('.').to_ascii_lowercase();
        let clean_proto = Self::normalize_cred_protocol(Some(protocol));
        let clean_user = username.trim().to_string();
        let clean_path = normalize_cred_path(repo_path);
        validate_credential_field(&clean_host, "主机")?;
        validate_credential_field(&clean_proto, "协议")?;
        validate_credential_field(&clean_user, "用户名")?;
        validate_credential_field(password, "密码或访问令牌")?;
        if let Some(ref p) = clean_path {
            validate_credential_field(p, "仓库路径")?;
        }

        let credential = StoredCredential {
            protocol: clean_proto.clone(),
            host: clean_host.clone(),
            path: clean_path.clone(),
            username: clean_user.clone(),
            password: password.to_string(),
        };

        let target_root = worktree_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|wt| self.identity_and_trust(wt).ok().map(|(id, _)| (wt.to_string(), id.worktree_root)));

        if remember {
            let cwd_ref = target_root.as_ref().map(|(_, root)| root.as_path());
            self.runner.remember_credential(cwd_ref, &credential)?;
        }

        if let Some((_, ref root)) = target_root {
            self.runner.set_repo_credential(root, credential.clone());
        } else {
            self.runner.set_credential(credential.clone());
        }

        if save_profile {
            let existing_id = self
                .storage
                .list_account_profiles()?
                .into_iter()
                .find(|p| {
                    p.protocol.eq_ignore_ascii_case(&clean_proto)
                        && p.host.eq_ignore_ascii_case(&clean_host)
                        && p.username == clean_user
                        && p.path_scope == clean_path
                })
                .map(|p| p.id);
            let label = profile_label
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("{clean_user}@{clean_host}"));
            let now = Utc::now().timestamp();
            let existing_rec = existing_id
                .as_deref()
                .and_then(|id| self.storage.get_account_profile(id).ok().flatten());
            let record = AccountProfileRecord {
                id: existing_id.unwrap_or_else(|| Uuid::new_v4().to_string()),
                label,
                protocol: clean_proto,
                host: clean_host,
                username: clean_user,
                path_scope: clean_path,
                auth_kind: Self::normalize_auth_kind(auth_kind),
                stored_in_os_manager: remember || existing_rec.as_ref().is_some_and(|e| e.stored_in_os_manager),
                created_at: existing_rec.as_ref().map_or(now, |e| e.created_at),
                updated_at: now,
            };
            self.runner.set_account_credential(&record.id, credential.clone());
            self.storage.upsert_account_profile(&record)?;
            if let Some((ref wt, _)) = target_root {
                self.storage.set_repo_account_binding(wt, Some(&record.id))?;
            }
            self.refresh_bound_repos_for_account(&record, &credential);
        }
        Ok(())
    }

    pub fn clear_git_credentials(&self) {
        self.runner.clear_credential();
    }

    pub fn list_account_profiles(&self) -> WorkspaceResult<Vec<AccountProfileView>> {
        let rows = self.storage.list_account_profiles()?;
        Ok(rows.into_iter().map(|r| self.profile_view(r)).collect())
    }

    pub fn save_account_profile(&self, input: SaveAccountProfileInput) -> WorkspaceResult<AccountProfileView> {
        let label = input.label.trim().to_string();
        let host = input.host.trim().trim_end_matches('.').to_ascii_lowercase();
        let username = input.username.trim().to_string();
        let protocol = Self::normalize_cred_protocol(input.protocol.as_deref());
        let path_scope = normalize_cred_path(input.path_scope.as_deref());
        let auth_kind = Self::normalize_auth_kind(input.auth_kind.as_deref());

        if label.is_empty() {
            return Err(WorkspaceError::Validation {
                message: "账户标签不能为空".into(),
            });
        }
        if host.is_empty() || host.chars().any(char::is_whitespace) || host.contains('/') {
            return Err(WorkspaceError::Validation {
                message: "请输入有效的远端主机名（例如 github.com）".into(),
            });
        }
        if username.is_empty() {
            return Err(WorkspaceError::Validation {
                message: "用户名不能为空".into(),
            });
        }
        validate_credential_field(&label, "账户标签")?;
        validate_credential_field(&host, "主机")?;
        validate_credential_field(&username, "用户名")?;
        if let Some(ref p) = path_scope {
            validate_credential_field(p, "路径作用域")?;
        }

        let profile_id = input
            .id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let existing = self.storage.get_account_profile(&profile_id)?;
        let now = Utc::now().timestamp();
        let secret_opt = input.secret.as_deref().filter(|s| !s.is_empty());

        let bind_wt = input
            .bind_worktree_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let cwd_opt = bind_wt
            .as_deref()
            .and_then(|wt| self.identity_and_trust(wt).ok().map(|(id, _)| id.worktree_root));

        let mut stored_in_os_manager = existing.as_ref().is_some_and(|e| e.stored_in_os_manager);
        if input.remember_in_os_manager == Some(false) {
            stored_in_os_manager = false;
        }

        if let Some(secret) = secret_opt {
            validate_credential_field(secret, "访问令牌或密码")?;
            let cred = StoredCredential {
                protocol: protocol.clone(),
                host: host.clone(),
                path: path_scope.clone(),
                username: username.clone(),
                password: secret.to_string(),
            };
            if input.remember_in_os_manager == Some(true) {
                self.runner.remember_credential(cwd_opt.as_deref(), &cred)?;
                stored_in_os_manager = true;
            }
            self.runner.set_account_credential(&profile_id, cred);
        } else if let Some(mut cached) = self.runner.account_credential(&profile_id) {
            cached.protocol = protocol.clone();
            cached.host = host.clone();
            cached.path = path_scope.clone();
            cached.username = username.clone();
            self.runner.set_account_credential(&profile_id, cached);
        }

        let record = AccountProfileRecord {
            id: profile_id,
            label,
            protocol,
            host,
            username,
            path_scope,
            auth_kind,
            stored_in_os_manager,
            created_at: existing.as_ref().map_or(now, |e| e.created_at),
            updated_at: now,
        };
        self.storage.upsert_account_profile(&record)?;

        if let Some(cred) = self.runner.account_credential(&record.id) {
            self.refresh_bound_repos_for_account(&record, &cred);
        }
        if let Some(wt) = bind_wt {
            self.switch_repo_account(&wt, Some(&record.id))?;
        }
        Ok(self.profile_view(record))
    }

    pub fn delete_account_profile(&self, account_id: &str, purge_os_credential: bool) -> WorkspaceResult<()> {
        let Some(profile) = self.storage.get_account_profile(account_id)? else {
            return Ok(());
        };
        let bindings = self.storage.list_repo_account_bindings()?;
        self.runner.clear_account_credential(account_id);
        for b in bindings.into_iter().filter(|b| b.account_id == account_id) {
            if let Ok((id, _)) = self.identity_and_trust(&b.worktree_id) {
                self.runner.clear_repo_credential(&id.worktree_root);
            }
        }
        if purge_os_credential {
            let proto = if profile.protocol == "http" { "http" } else { "https" };
            self.runner
                .reject_credential(None, proto, &profile.host, profile.path_scope.as_deref(), Some(&profile.username))?;
        }
        self.storage.delete_account_profile(account_id)?;
        Ok(())
    }

    pub fn get_repo_credential_state(&self, worktree_id: &str) -> WorkspaceResult<RepoCredentialState> {
        let (identity, untrusted) = self.identity_and_trust(worktree_id)?;
        let config = read_repo_credential_config(&self.runner, &identity, untrusted)?;
        let bound_account_id = self.storage.get_repo_account_binding(worktree_id)?;
        let bound_profile = match bound_account_id.as_deref() {
            Some(aid) => self.storage.get_account_profile(aid)?,
            None => None,
        };
        let active_cred = self.runner.repo_credential(&identity.worktree_root);
        Ok(RepoCredentialState {
            config,
            bound_account_id: bound_profile.as_ref().map(|p| p.id.clone()),
            bound_account_label: bound_profile.as_ref().map(|p| p.label.clone()),
            bound_username: bound_profile.as_ref().map(|p| p.username.clone()),
            has_active_session_credential: active_cred.is_some(),
            active_session_username: active_cred.map(|c| c.username),
        })
    }

    pub fn switch_repo_account(&self, worktree_id: &str, account_id: Option<&str>) -> WorkspaceResult<RepoCredentialState> {
        let _binding = lock_or_recover(&self.credential_binding_lock);
        let (identity, untrusted) = self.identity_and_trust(worktree_id)?;
        match account_id.map(str::trim).filter(|s| !s.is_empty()) {
            None => {
                self.storage.set_repo_account_binding(worktree_id, None)?;
                self.runner.clear_repo_credential(&identity.worktree_root);
                let _ = self
                    .storage
                    .append_operation_log(&identity.repo_id, worktree_id, "switch_account", "ok", "已切回系统默认凭据");
            }
            Some(aid) => {
                let profile = self.storage.get_account_profile(aid)?.ok_or_else(|| WorkspaceError::Validation {
                    message: format!("未找到账户配置：{aid}"),
                })?;
                self.storage.set_repo_account_binding(worktree_id, Some(aid))?;
                let repo_path = read_repo_credential_config(&self.runner, &identity, untrusted)
                    .ok()
                    .and_then(|c| c.repo_path);
                let effective_path = profile.path_scope.clone().or(repo_path);

                let resolved = self.runner.account_credential(aid).or_else(|| {
                    if untrusted || !profile.stored_in_os_manager {
                        return None;
                    }
                    let filled = self
                        .runner
                        .fill_credential(
                            Some(&identity.worktree_root),
                            &profile.protocol,
                            &profile.host,
                            profile.path_scope.as_deref(),
                            Some(&profile.username),
                        )
                        .ok()
                        .flatten()?;
                    self.runner.set_account_credential(aid, filled.clone());
                    Some(filled)
                });
                if let Some(mut cred) = resolved {
                    cred.path = effective_path;
                    self.runner.set_repo_credential(&identity.worktree_root, cred);
                } else {
                    // Never allow a previously selected account's token to leak into the new account binding.
                    self.runner.clear_repo_credential(&identity.worktree_root);
                }
                let _ = self.storage.append_operation_log(
                    &identity.repo_id,
                    worktree_id,
                    "switch_account",
                    "ok",
                    &format!("{} ({}@{})", profile.label, profile.username, profile.host),
                );
            }
        }
        self.get_repo_credential_state(worktree_id)
    }

    pub fn set_repo_use_http_path(&self, worktree_id: &str, enabled: Option<bool>) -> WorkspaceResult<RepoCredentialState> {
        let (identity, untrusted) = self.identity_and_trust(worktree_id)?;
        let cfg = read_repo_credential_config(&self.runner, &identity, untrusted)?;
        let proto = if cfg.protocol == "http" { "http" } else { "https" };
        match enabled {
            Some(val) => {
                set_repo_use_http_path(&self.runner, &identity, proto, &cfg.host, val, !untrusted)?;
                let _ = self.storage.append_operation_log(
                    &identity.repo_id,
                    worktree_id,
                    "credential_config",
                    "ok",
                    &format!("credential.{proto}://{}.useHttpPath = {val}", cfg.host),
                );
            }
            None => {
                unset_repo_use_http_path(&self.runner, &identity, proto, &cfg.host, !untrusted)?;
                let _ = self.storage.append_operation_log(
                    &identity.repo_id,
                    worktree_id,
                    "credential_config",
                    "ok",
                    &format!("unset credential.{proto}://{}.useHttpPath", cfg.host),
                );
            }
        }
        self.get_repo_credential_state(worktree_id)
    }

    pub fn purge_repo_os_credentials(
        &self,
        worktree_id: &str,
        username: Option<&str>,
        include_host_level: bool,
    ) -> WorkspaceResult<String> {
        let (identity, untrusted) = self.identity_and_trust(worktree_id)?;
        require_trusted(!untrusted)?;
        let cfg = read_repo_credential_config(&self.runner, &identity, false)?;
        let proto = if cfg.protocol == "http" { "http" } else { "https" };
        let clean_user = username.map(str::trim).filter(|s| !s.is_empty());

        let _binding = lock_or_recover(&self.credential_binding_lock);
        let active = self.runner.repo_credential(&identity.worktree_root);
        let bound = self
            .storage
            .get_repo_account_binding(worktree_id)?
            .map(|id| self.storage.get_account_profile(&id))
            .transpose()?
            .flatten();
        if clean_user.is_none_or(|user| bound.as_ref().is_some_and(|b| b.username == user)) {
            self.storage.set_repo_account_binding(worktree_id, None)?;
        }
        if clean_user.is_none_or(|user| active.as_ref().is_some_and(|c| c.username == user)) {
            self.runner.clear_repo_credential(&identity.worktree_root);
        }
        self.runner.reject_credential(
            Some(&identity.worktree_root),
            proto,
            &cfg.host,
            cfg.repo_path.as_deref(),
            clean_user,
        )?;
        if include_host_level && cfg.repo_path.is_some() {
            self.runner
                .reject_credential(Some(&identity.worktree_root), proto, &cfg.host, None, clean_user)?;
        }
        let target_desc = match (&cfg.repo_path, include_host_level) {
            (Some(p), false) => format!("{proto}://{}/{p}", cfg.host),
            _ => format!("{proto}://{}", cfg.host),
        };
        let _ = self
            .storage
            .append_operation_log(&identity.repo_id, worktree_id, "purge_credentials", "ok", &target_desc);
        Ok(format!("已清除 {target_desc} 的会话及系统凭据缓存"))
    }

    pub async fn test_repo_remote_auth(&self, worktree_id: &str) -> WorkspaceResult<String> {
        self.run_read(
            worktree_id,
            TaskPriority::Active,
            None,
            "Test remote auth",
            move |r, id, untrusted, cancel| test_remote_auth(&r, &id, None, !untrusted, Some(&cancel)),
        )
        .await
    }

    pub async fn get_fork_workflow_status(&self, worktree_id: &str) -> WorkspaceResult<ForkWorkflowStatus> {
        self.run_read(
            worktree_id,
            TaskPriority::Active,
            None,
            "Inspect Fork workflow",
            move |r, id, untrusted, cancel| inspect_fork_workflow(&r, &id, untrusted, Some(&cancel)),
        )
        .await
    }

    pub async fn sync_with_upstream(&self, worktree_id: &str, mode: String) -> WorkspaceResult<String> {
        self.run_write(
            worktree_id,
            true,
            Some(("sync_upstream", |summary: &String| summary.clone())),
            "Sync with upstream",
            move |r, id, trusted| sync_branch_with_upstream(&r, &id, &mode, trusted, None),
        )
        .await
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
            self.runner.clear_repo_credential(&id.worktree_root);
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
        self.hydrate_repo_credential(worktree_id, &identity, !rec.trusted);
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
