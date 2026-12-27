use super::*;
use git_core::commit::{
    apply_recovery, inspect_recovery, revert_working_paths, stage_all, stage_hunk, stage_intent_to_add, stage_lines, stage_paths,
    stage_tracked_only, unstage_hunk, unstage_lines, unstage_paths, RecoveryDiagnosis, RecoveryRecord,
};
use git_core::config::{
    apply_patch_text, build_remote_review_url, create_patch, read_gpg_config, read_repo_user_identity, write_gpg_config,
    write_repo_user_identity, GpgConfig, RemoteReviewUrl, RepoUserIdentityConfig, UpdateRepoUserIdentityInput,
};
use git_core::diff::{read_combined_diffs_batched, read_diff, DiffResult, DiffTarget};
use git_core::hooks::{
    delete_repo_hook, list_repo_hooks, read_repo_hook, set_repo_hook_enabled, set_repo_hooks_path, write_repo_hook, GitHookDetail,
    GitHookSummary, RepoHooksOverview,
};
use git_core::log::{
    compare_revisions, list_log_authors, list_tree_at_revision, read_blob_at_revision, read_block_history, read_commit_detail,
    read_file_blame, read_file_history, read_head_commit_summary, resolve_revision, BlameLine, BlobPreview, BlockHistoryQuery,
    CommitDetail, CommitRow, GitLogSession, LogAuthor, LogFilter, RevisionComparison, TreeEntry,
};
use git_core::ops::{
    abort_ongoing_op, cherry_pick_commit, continue_ongoing_op, merge_ref, read_conflict_sides, rebase_onto, resolve_conflict,
    revert_commit, skip_ongoing_op, ConflictResolution, ConflictSides, GitOpResult,
};
use git_core::process::{canonical_path_key, require_trusted, short_oid};
use git_core::refs::{
    add_remote, checkout_branch, checkout_remote_branch, create_branch, create_tag, delete_local_branch, delete_tag, list_branches,
    list_remotes, list_tags, push_tag, remove_remote, rename_branch, set_remote_url, BranchInfo, RemoteInfo, TagInfo,
};
use git_core::remote::{fetch_remote, FetchOutcome};
use git_core::rewrite::{create_fixup_commit, find_cherry_picked_oids, reword_commit, uncommit_head, UncommitOutcome};
use git_core::stash::{
    list_stashes, read_stash_detail, stash_apply, stash_clear, stash_drop, stash_pop, stash_save, StashApplyOutcome, StashDetail,
    StashEntry,
};
use git_core::status::{expand_untracked_dir, read_status_with_options, FileChangeEntry, RepoStatus};
use git_core::worktree::{
    add_worktree, inspect_repo_capabilities, lfs_fetch, lfs_prune, lfs_pull, list_lfs_files, list_worktrees, prune_worktrees,
    read_exclude_file, remove_worktree, set_sparse_checkout, set_worktree_lock, unshallow_repo, update_submodules, write_exclude_file,
    LfsFileInfo, RepoCapabilities, WorktreeInfo,
};
use std::collections::BTreeMap;
use storage::{snapshot_from_status, RepoSnapshot, ShelfEntry};

impl WorkspaceManager {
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
        // Watcher invalidation is asynchronous. Only immutable revision pairs may use cached contents.
        let key = match &target {
            DiffTarget::CommitVsParent { .. } | DiffTarget::RevisionRange { .. } => {
                Some(format!("{worktree_id}:{}", serde_json::to_string(&target).unwrap_or_default()))
            }
            _ => None,
        };
        if let Some(cached) = key.as_ref().and_then(|key| lock_or_recover(&self.diff_cache).get(key)) {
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
        if let Some(key) = key {
            lock_or_recover(&self.diff_cache).insert(key, result.clone());
        }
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

    pub async fn read_stash_detail(&self, wt: &str, rf: String) -> WorkspaceResult<StashDetail> {
        self.run_read(wt, TaskPriority::Active, None, "Read stash detail", move |r, id, u, _| {
            read_stash_detail(&r, &id, &rf, u)
        })
        .await
    }

    pub async fn list_tags(&self, wt: &str) -> WorkspaceResult<Vec<TagInfo>> {
        self.run_read(wt, TaskPriority::Active, None, "List tags", |r, id, u, _| list_tags(&r, &id, u))
            .await
    }

    pub async fn list_log_authors(&self, wt: &str) -> WorkspaceResult<Vec<LogAuthor>> {
        self.run_read(wt, TaskPriority::Active, None, "Log authors", |r, id, u, c| {
            list_log_authors(&r, &id, u, Some(&c))
        })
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

    pub async fn list_lfs_files(&self, wt: &str) -> WorkspaceResult<Vec<LfsFileInfo>> {
        self.run_read(wt, TaskPriority::Active, None, "List LFS files", |r, id, u, _| {
            list_lfs_files(&r, &id, u)
        })
        .await
    }

    pub async fn lfs_pull(&self, wt: &str) -> WorkspaceResult<String> {
        self.require_repo_vault_unlocked(wt)?;
        self.run_write(wt, false, Some(("lfs_pull", Clone::clone)), "LFS pull", |r, id, t| {
            lfs_pull(&r, &id, t)
        })
        .await
    }

    pub async fn lfs_fetch(&self, wt: &str) -> WorkspaceResult<String> {
        self.require_repo_vault_unlocked(wt)?;
        self.run_write(wt, false, Some(("lfs_fetch", Clone::clone)), "LFS fetch", |r, id, t| {
            lfs_fetch(&r, &id, t)
        })
        .await
    }

    pub async fn lfs_prune(&self, wt: &str) -> WorkspaceResult<String> {
        self.run_write(wt, false, Some(("lfs_prune", Clone::clone)), "LFS prune", |r, id, t| {
            lfs_prune(&r, &id, t)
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

    pub async fn read_repo_user_identity(&self, wt: &str) -> WorkspaceResult<RepoUserIdentityConfig> {
        self.run_read(wt, TaskPriority::Active, None, "Read user identity", |r, id, u, _| {
            read_repo_user_identity(&r, &id, u)
        })
        .await
    }

    pub async fn list_repo_hooks(&self, wt: &str) -> WorkspaceResult<RepoHooksOverview> {
        self.run_read(wt, TaskPriority::Active, None, "List hooks", |r, id, u, _| {
            list_repo_hooks(&r, &id, u)
        })
        .await
    }

    pub async fn read_repo_hook(&self, wt: &str, name: String) -> WorkspaceResult<GitHookDetail> {
        self.run_read(wt, TaskPriority::Active, None, "Read hook", move |r, id, u, _| {
            read_repo_hook(&r, &id, &name, u)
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
        self.require_repo_vault_unlocked(wt)?;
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

    pub async fn resolve_conflict(&self, wt: &str, path: String, res: ConflictResolution, version: String) -> WorkspaceResult<()> {
        self.run_write_quiet(wt, false, "Resolve conflict", move |r, id, _| {
            resolve_conflict(&r, &id, &path, res, &version)
        })
        .await
    }

    pub async fn stash_save(&self, wt: &str, msg: String, inc: bool, paths: Vec<String>) -> WorkspaceResult<String> {
        self.run_write(wt, false, Some(("stash_save", Clone::clone)), "Stash save", move |r, id, _| {
            stash_save(&r, &id, &msg, inc, &paths)
        })
        .await
    }

    pub async fn stash_apply(&self, wt: &str, rf: String, expected_oid: String) -> WorkspaceResult<StashApplyOutcome> {
        self.run_write_quiet(wt, false, "Stash apply", move |r, id, _| stash_apply(&r, &id, &rf, &expected_oid))
            .await
    }

    pub async fn stash_pop(&self, wt: &str, rf: String, expected_oid: String) -> WorkspaceResult<StashApplyOutcome> {
        self.run_write_quiet(wt, false, "Stash pop", move |r, id, _| stash_pop(&r, &id, &rf, &expected_oid))
            .await
    }

    pub async fn stash_drop(&self, wt: &str, rf: String, expected_oid: String) -> WorkspaceResult<()> {
        self.run_write_quiet(wt, false, "Stash drop", move |r, id, _| stash_drop(&r, &id, &rf, &expected_oid))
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
        self.require_repo_vault_unlocked(wt)?;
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
        self.require_repo_vault_unlocked(wt)?;
        self.run_write(wt, true, Some(("unshallow", Clone::clone)), "Unshallow", |r, id, t| {
            unshallow_repo(&r, &id, t)
        })
        .await
    }

    pub async fn update_submodules(&self, wt: &str, init: bool, rec: bool) -> WorkspaceResult<String> {
        self.require_repo_vault_unlocked(wt)?;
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

    pub async fn write_repo_user_identity(&self, wt: &str, input: UpdateRepoUserIdentityInput) -> WorkspaceResult<RepoUserIdentityConfig> {
        self.run_write(
            wt,
            false,
            Some(("repo_user_identity", |out: &RepoUserIdentityConfig| {
                format!(
                    "{} <{}>",
                    out.local_name.as_deref().unwrap_or("(unset)"),
                    out.local_email.as_deref().unwrap_or("(unset)")
                )
            })),
            "Write user identity",
            move |r, id, t| write_repo_user_identity(&r, &id, &input, t),
        )
        .await
    }

    pub async fn write_repo_hook(&self, wt: &str, name: String, content: String, enabled: bool) -> WorkspaceResult<GitHookDetail> {
        let log_name = name.clone();
        self.run_write(
            wt,
            false,
            Some(("write_hook", move |d: &GitHookDetail| {
                format!("{log_name} ({})", if d.enabled { "enabled" } else { "disabled" })
            })),
            "Write hook",
            move |r, id, t| write_repo_hook(&r, &id, &name, &content, enabled, t),
        )
        .await
    }

    pub async fn set_repo_hook_enabled(&self, wt: &str, name: String, enabled: bool) -> WorkspaceResult<GitHookSummary> {
        self.run_write(
            wt,
            false,
            Some(("toggle_hook", |s: &GitHookSummary| {
                format!("{} -> {}", s.name, if s.enabled { "enabled" } else { "disabled" })
            })),
            "Toggle hook",
            move |r, id, t| set_repo_hook_enabled(&r, &id, &name, enabled, t),
        )
        .await
    }

    pub async fn delete_repo_hook(&self, wt: &str, name: String) -> WorkspaceResult<()> {
        let log_name = name.clone();
        self.run_write(
            wt,
            false,
            Some(("delete_hook", move |_: &()| log_name)),
            "Delete hook",
            move |r, id, t| delete_repo_hook(&r, &id, &name, t),
        )
        .await
    }

    pub async fn set_repo_hooks_path(&self, wt: &str, hooks_path: String) -> WorkspaceResult<RepoHooksOverview> {
        self.run_write(
            wt,
            false,
            Some(("hooks_path", |ov: &RepoHooksOverview| {
                ov.local_hooks_path.clone().unwrap_or_else(|| "default".into())
            })),
            "Set hooksPath",
            move |r, id, t| set_repo_hooks_path(&r, &id, &hooks_path, t),
        )
        .await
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
}
