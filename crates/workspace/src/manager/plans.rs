use super::guarded::{PushPlan, Snapshot};
use super::*;
use git_core::commit::{
    execute_commit, plan_commit_with_options, plan_commit_with_status, CommitMode, PathSelection, PostCommitSyncMode, RecoveryStatus,
};
use git_core::process::{require_trusted, short_oid};
use git_core::refs::{checkout_branch, create_branch, list_remotes};
use git_core::remote::{fetch_remote, preview_push, preview_push_up_to, update_fast_forward, FetchOutcome, PushOutcome};
use git_core::status::read_status_with_options;

fn batch_skip(rec: &RepositoryRecord, branch: String, reason: impl Into<String>) -> BatchPreflightItem {
    BatchPreflightItem {
        worktree_id: rec.worktree_id.clone(),
        display_name: rec.display_name.clone(),
        branch,
        remote: None,
        status: BatchItemStatus::Skipped,
        reason: Some(reason.into()),
        preview_files: Vec::new(),
        total_files: 0,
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
        preview_files: Vec::new(),
        total_files: 0,
    }
}

pub(super) fn batch_branch_hint(rec: &RepositoryRecord, fallback: &str) -> String {
    rec.snapshot
        .as_ref()
        .map(|s| s.branch_head.clone())
        .unwrap_or_else(|| fallback.into())
}

fn batch_outcome(
    item: &BatchPreflightItem,
    status: BatchItemStatus,
    message: String,
    can_retry: bool,
    auth: Option<BatchAuthChallenge>,
) -> BatchItemOutcome {
    BatchItemOutcome {
        worktree_id: item.worktree_id.clone(),
        display_name: item.display_name.clone(),
        status,
        message,
        can_retry,
        auth,
    }
}

fn batch_auth(err: &GitError) -> Option<BatchAuthChallenge> {
    match err {
        GitError::AuthRequired {
            host,
            protocol,
            method,
            repo_path,
            ..
        } => Some(BatchAuthChallenge {
            host: host.clone(),
            protocol: protocol.clone(),
            method: method.clone(),
            repo_path: repo_path.clone(),
        }),
        _ => None,
    }
}

impl WorkspaceManager {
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
                no_verify,
            } => {
                if and_push {
                    self.require_repo_vault_unlocked(&worktree_id)?;
                }
                let rec = self.get_repo_record(&worktree_id)?;
                require_trusted(rec.trusted)?;
                let id = self.fast_cached_identity(&rec)?;
                let (runner, id_c) = (self.runner.clone(), id.clone());
                let data = spawn_panic(
                    tokio::task::spawn_blocking(move || {
                        plan_commit_with_options(&runner, &id_c, mode, &selections, &message, amend, no_verify)
                    })
                    .await,
                    "Plan commit",
                )??;
                let mut warnings = Vec::new();
                if amend {
                    warnings.push("修订上次提交会改写当前分支最近一笔历史，请确认尚未推送或已了解影响。".into());
                }
                if no_verify {
                    warnings.push("已启用跳过 Git Hooks (--no-verify)：本次提交将跳过 pre-commit 与 commit-msg 钩子检查。".into());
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
                no_verify,
                expected_remote_oid,
                target_commit_oid,
            } => {
                self.require_repo_vault_unlocked(&worktree_id)?;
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
                        Ok(PushPlan::new(pv, set_upstream, force_with_lease, no_verify))
                    })
                    .await,
                    "Preview push",
                )??;
                let pv = push.preview.clone();
                let mut warnings = Vec::new();
                if !rec.trusted {
                    warnings.push("推送前需将仓库标记为已信任，以允许凭据助手与远端访问。".into());
                }
                if no_verify {
                    warnings.push("已启用跳过 Git Hooks (--no-verify)：本次推送将跳过 pre-push 钩子检查。".into());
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
                self.require_repo_vault_unlocked(&worktree_id)?;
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
                for wt in &worktree_ids {
                    self.require_repo_vault_unlocked(wt)?;
                }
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
                            let snap = Snapshot::capture(r, &id)?;
                            let item = batch_ready(rec, st.branch_head, Some(br.clone()));
                            Ok(Ok((item.clone(), (id, snap, item))))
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
                let storage = Arc::clone(&self.storage);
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
                        move |r, rec, id, t| {
                            if storage.has_pending_recovery(&id.worktree_id)? {
                                return Ok(Err(batch_skip(
                                    rec,
                                    batch_branch_hint(rec, "HEAD"),
                                    "存在待核对的提交，请先打开仓库处理恢复记录",
                                )));
                            }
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
                                    let mut item = batch_ready(rec, st.branch_head, Some(format!("{} 个文件", pd.preview_files.len())));
                                    item.total_files = pd.preview_files.len();
                                    item.preview_files = pd.preview_files.iter().map(|f| f.path.clone()).collect();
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
                for wt in &worktree_ids {
                    self.require_repo_vault_unlocked(wt)?;
                }
                let items = self.load_batch_records(&worktree_ids)?.into_iter().map(|r| (r, ())).collect();
                let (pf, tg) = self
                    .preflight_batch(
                        items,
                        "未信任仓库，已跳过推送",
                        "Batch push preflight",
                        |r, rec, id, ()| match preview_push(r, &id) {
                            Ok(pv) => {
                                let item = batch_ready(rec, pv.local_branch.clone(), Some(format!("{}/{}", pv.remote, pv.remote_branch)));
                                let push = PushPlan::new(pv, false, false, false);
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
        F: FnMut(GitRunner, Arc<Storage>, RepoIdentity, bool, T) -> GitResult<(BatchItemStatus, String)> + Clone + Send + 'static,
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
                Ok(Ok((status, msg))) => batch_outcome(&item, status, msg, false, None),
                Ok(Err(err)) => batch_outcome(&item, BatchItemStatus::Failed, err.to_string(), true, batch_auth(&err)),
                Err(_) => batch_outcome(&item, BatchItemStatus::Unknown, unknown_msg.into(), false, None),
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
                self.require_repo_vault_unlocked(&identity.worktree_id)?;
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
                self.require_repo_vault_unlocked(&identity.worktree_id)?;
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
                for (id, _) in &targets {
                    self.require_repo_vault_unlocked(&id.worktree_id)?;
                }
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
                                return batch_outcome(&item, BatchItemStatus::Cancelled, "获取已取消".into(), true, None);
                            };
                            let trusted = storage.get_repository(&id.worktree_id).ok().flatten().is_some_and(|r| r.trusted);
                            let lock = locks.lock_for(&id.repo_id);
                            let _g = lock.lock().await;
                            let (ic, rem) = (id.clone(), item.remote.clone());
                            match tokio::task::spawn_blocking(move || fetch_remote(&runner, &ic, rem.as_deref(), trusted, None)).await {
                                Ok(Ok(FetchOutcome { summary, .. })) => {
                                    let _ = storage.append_operation_log(&id.repo_id, &id.worktree_id, "batch_fetch", "ok", &summary);
                                    batch_outcome(&item, BatchItemStatus::Succeeded, summary, false, None)
                                }
                                Ok(Err(e)) => {
                                    let m = e.to_string();
                                    let auth = batch_auth(&e);
                                    let _ = storage.append_operation_log(&id.repo_id, &id.worktree_id, "batch_fetch", "failed", &m);
                                    batch_outcome(&item, BatchItemStatus::Failed, m, true, auth)
                                }
                                Err(_) => batch_outcome(
                                    &item,
                                    BatchItemStatus::Unknown,
                                    "获取任务异常终止，请复核远端状态".into(),
                                    false,
                                    None,
                                ),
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
                let packed = targets
                    .into_iter()
                    .map(|(id, snap, it)| (id, it, (branch_name.clone(), snap)))
                    .collect();
                let outcomes = self
                    .exec_batch_seq(packed, true, "切分支任务异常", move |r, _, id, t, (br, snap)| {
                        require_trusted(t)?;
                        snap.verify(&r, &id)?;
                        if let Err(e) = checkout_branch(&r, &id, &br) {
                            if create_if_missing {
                                create_branch(&r, &id, &br, None, true)?;
                            } else {
                                return Err(e);
                            }
                        }
                        Ok((BatchItemStatus::Succeeded, format!("已切换到 {br}")))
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
                            if st
                                .has_pending_recovery(&id.worktree_id)
                                .map_err(|e| GitError::Validation { message: e.to_string() })?
                            {
                                return Ok((BatchItemStatus::Unknown, "存在待核对的提交，请先打开仓库处理恢复记录".into()));
                            }
                            let mut pending = false;
                            let mut committed = None;
                            let result = execute_commit(&r, &id, &data, PostCommitSyncMode::Normal, |rec| {
                                // The commit may already exist even when persisting its receipt fails.
                                committed = rec.new_head.clone();
                                st.upsert_recovery_record(rec)
                                    .map_err(|e| GitError::Validation { message: e.to_string() })?;
                                pending = rec.status == RecoveryStatus::PendingCommit;
                                Ok(())
                            });
                            let co = match result {
                                Ok(outcome) => outcome,
                                Err(err) => {
                                    if let Some(oid) = committed {
                                        return Ok((
                                            BatchItemStatus::NeedsReview,
                                            format!("提交 {} 已生成，请核对索引和恢复记录。{err}", short_oid(&oid)),
                                        ));
                                    }
                                    if pending {
                                        return Ok((BatchItemStatus::Unknown, format!("提交结果未知，请核对 HEAD 和恢复记录。{err}")));
                                    }
                                    return Err(err);
                                }
                            };
                            let _ = st.push_commit_message_history(&id.worktree_id, &msg);
                            let _ = st.append_operation_log(&id.repo_id, &id.worktree_id, "batch_commit", "ok", &co.short_head);
                            Ok((BatchItemStatus::Succeeded, format!("已提交 {}", co.short_head)))
                        },
                    )
                    .await;
                let mut evt = PlanProgressEvent::base(task_id, plan_id, "batch_done", true);
                evt.batch_items = outcomes;
                on_progress(evt.clone());
                Ok(evt)
            }
            StoredPlan::BatchPush { targets } => {
                for (id, _, _) in &targets {
                    self.require_repo_vault_unlocked(&id.worktree_id)?;
                }
                let packed = targets.into_iter().map(|(id, push, it)| (id, it, push)).collect();
                let outcomes = self
                    .exec_batch_seq(packed, false, "推送结果未知，请核对远端", |r, st, id, t, push| {
                        let po = push.send(&r, &id, t)?;
                        let _ = st.append_operation_log(&id.repo_id, &id.worktree_id, "batch_push", "ok", &po.summary);
                        Ok((BatchItemStatus::Succeeded, po.summary))
                    })
                    .await;
                let mut evt = PlanProgressEvent::base(task_id, plan_id, "batch_done", true);
                evt.batch_items = outcomes;
                on_progress(evt.clone());
                Ok(evt)
            }
        }
    }
}
