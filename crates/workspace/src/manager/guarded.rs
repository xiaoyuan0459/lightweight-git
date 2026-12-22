use super::*;
use git_core::fingerprint::{capture_fingerprint, WorktreeFingerprint};
use git_core::identity::OngoingGitOp;
use git_core::ops::GitOpResult;
use git_core::remote::{execute_push_with_options, preview_push_up_to, PushOptions, PushOutcome, PushPreview};
use git_core::rewrite::{
    execute_interactive_rebase, plan_interactive_rebase, preview_reset, reset_to_commit, InteractiveRebasePlan, RebaseTodoItem, ResetMode,
    ResetPreview,
};
use git_core::status::read_status;
use std::collections::BTreeSet;

pub(super) fn stale(reason: &str) -> GitError {
    GitError::StalePlan { reason: reason.into() }
}

#[derive(PartialEq)]
pub(super) struct Snapshot {
    pub(super) state: WorktreeFingerprint,
    pub(super) upstream: Option<String>,
    ongoing: OngoingGitOp,
    paths: Vec<(String, Option<String>)>,
}
impl Snapshot {
    pub(super) fn capture(r: &GitRunner, id: &RepoIdentity) -> GitResult<Self> {
        let status = read_status(r, id, false, None)?;
        let paths: Vec<_> = status.entries.into_iter().map(|e| (e.path, e.orig_path)).collect();
        let selected = paths
            .iter()
            .flat_map(|(p, orig)| std::iter::once(p.clone()).chain(orig.clone()))
            .collect::<Vec<_>>();
        let state = capture_fingerprint(r, id, &selected)?;
        if state.head_oid != status.branch_oid
            || (!status.detached && state.head_ref != format!("refs/heads/{}", status.branch_head))
            || (status.detached && state.head_ref != "HEAD")
        {
            return Err(stale("读取期间 HEAD 已发生变化"));
        }
        Ok(Self {
            state,
            upstream: status.upstream,
            ongoing: status.ongoing_op,
            paths,
        })
    }
    pub(super) fn verify(&self, r: &GitRunner, id: &RepoIdentity) -> GitResult<()> {
        if self != &Self::capture(r, id)? {
            return Err(stale("分支、索引、文件或操作状态已变化"));
        }
        Ok(())
    }
}

pub(super) enum Rewrite {
    Reset(String),
    Rebase { base: String, oids: BTreeSet<String> },
}

impl WorkspaceManager {
    pub async fn preview_reset(&self, wt: &str, oid: String) -> WorkspaceResult<ResetPreview> {
        let (state, mut preview) = self
            .run_read(wt, TaskPriority::Active, None, "Preview reset", move |r, id, u, _| {
                require_trusted(!u)?;
                let state = Snapshot::capture(&r, &id)?;
                let preview = preview_reset(&r, &id, &oid)?;
                if preview.current_head != state.state.head_oid {
                    return Err(stale("HEAD 已变化"));
                }
                Ok((state, preview))
            })
            .await?;
        preview.plan_id = Uuid::new_v4().to_string();
        self.insert_plan(
            preview.plan_id.clone(),
            StoredPlan::Rewrite {
                snapshot: Box::new(state),
                action: Rewrite::Reset(preview.target_oid.clone()),
            },
        );
        Ok(preview)
    }

    pub async fn read_reset_page(&self, wt: &str, plan_id: &str, offset: usize) -> WorkspaceResult<Vec<git_core::log::CommitRow>> {
        let (head, target) = {
            let plans = lock_or_recover(&self.plans);
            let entry = plans
                .get(plan_id)
                .filter(|entry| entry.created_at.elapsed() < PLAN_TTL)
                .ok_or_else(|| WorkspaceError::PlanNotFound { plan_id: plan_id.into() })?;
            let StoredPlan::Rewrite {
                snapshot,
                action: Rewrite::Reset(target),
            } = &entry.plan
            else {
                return Err(stale("重置预览无效").into());
            };
            if snapshot.state.worktree_id != wt {
                return Err(stale("工作树已改变").into());
            }
            (snapshot.state.head_oid.clone().ok_or_else(|| stale("无 HEAD"))?, target.clone())
        };
        self.run_read(wt, TaskPriority::Active, None, "Reset preview page", move |r, id, u, _| {
            require_trusted(!u)?;
            git_core::rewrite::reset_page(&r, &id, &target, &head, offset)
        })
        .await
    }

    pub async fn reset_to_commit(&self, wt: &str, plan_id: String, mode: ResetMode) -> WorkspaceResult<String> {
        let StoredPlan::Rewrite {
            snapshot,
            action: Rewrite::Reset(oid),
        } = self.take_plan(&plan_id)?
        else {
            return Err(stale("重置预览无效").into());
        };
        self.run_write(wt, true, Some(("reset", Clone::clone)), "Reset", move |r, id, t| {
            snapshot.verify(&r, &id)?;
            if mode == ResetMode::Hard && snapshot.state.head_oid.is_some() {
                // A newly tracked destination could replace an ignored local file.
                let added = r.run_read(
                    &id.worktree_root,
                    &["diff", "--no-renames", "--diff-filter=A", "--name-only", "-z", "HEAD", &oid],
                    false,
                    None,
                )?;
                for path in added.stdout.split(|b| *b == 0).filter(|p| !p.is_empty()) {
                    let path = std::str::from_utf8(path).map_err(|_| stale("无法安全核对目标路径"))?;
                    let abs = safe_join_repo_path(&id.worktree_root, path)?;
                    if abs.symlink_metadata().is_ok() || abs.ancestors().skip(1).take_while(|a| *a != id.worktree_root).any(|a| a.is_file())
                    {
                        return Err(stale("目标包含会覆盖本地文件的新增路径，请先移走相关文件"));
                    }
                }
            }
            reset_to_commit(&r, &id, &oid, mode, t)
        })
        .await
    }

    pub async fn plan_interactive_rebase(&self, wt: &str, base: String) -> WorkspaceResult<InteractiveRebasePlan> {
        let (state, mut plan) = self
            .run_read(wt, TaskPriority::Active, None, "Preview rebase", move |r, id, u, _| {
                require_trusted(!u)?;
                let state = Snapshot::capture(&r, &id)?;
                let plan = plan_interactive_rebase(&r, &id, &base)?;
                if state.state.head_oid.as_ref() != Some(&plan.head_oid) {
                    return Err(stale("HEAD 已变化"));
                }
                Ok((state, plan))
            })
            .await?;
        plan.plan_id = Uuid::new_v4().to_string();
        let action = Rewrite::Rebase {
            base: plan.base_oid.clone(),
            oids: plan.items.iter().map(|i| i.oid.clone()).collect(),
        };
        self.insert_plan(
            plan.plan_id.clone(),
            StoredPlan::Rewrite {
                snapshot: Box::new(state),
                action,
            },
        );
        Ok(plan)
    }

    pub async fn execute_interactive_rebase(&self, wt: &str, plan_id: String, items: Vec<RebaseTodoItem>) -> WorkspaceResult<GitOpResult> {
        let StoredPlan::Rewrite {
            snapshot,
            action: Rewrite::Rebase { base, oids },
        } = self.take_plan(&plan_id)?
        else {
            return Err(stale("变基预览无效").into());
        };
        if items.len() != oids.len() || items.iter().map(|it| it.oid.clone()).collect::<BTreeSet<_>>() != oids {
            return Err(stale("提交清单与预览不符，移除提交请使用 Drop").into());
        }
        self.run_write(
            wt,
            true,
            Some(("interactive_rebase", |o: &GitOpResult| o.summary.clone())),
            "Rebase",
            move |r, id, t| {
                snapshot.verify(&r, &id)?;
                execute_interactive_rebase(&r, &id, &base, &items, t)
            },
        )
        .await
    }
}

pub(super) struct PushPlan {
    pub(super) preview: PushPreview,
    set_upstream: bool,
    force: bool,
    no_verify: bool,
}
impl PushPlan {
    pub(super) fn force_label(&self) -> bool {
        self.force
    }
    pub(super) fn new(preview: PushPreview, set_upstream: bool, force: bool, no_verify: bool) -> Self {
        Self {
            preview,
            set_upstream,
            force,
            no_verify,
        }
    }

    pub(super) fn send(self, r: &GitRunner, id: &RepoIdentity, trusted: bool) -> GitResult<PushOutcome> {
        require_trusted(trusted)?;
        let p = self.preview;
        let current = preview_push_up_to(r, id, p.target_commit_oid.as_deref())?;
        if current.local_branch != p.local_branch
            || current.head_oid != p.head_oid
            || current.remote != p.remote
            || current.remote_branch != p.remote_branch
            || current.expected_remote_oid != p.expected_remote_oid
            || current.has_upstream != p.has_upstream
            || current.endpoint_id != p.endpoint_id
        {
            return Err(stale("推送源、远端地址或目标分支已变化"));
        }
        let source = p.target_commit_oid.as_ref().unwrap_or(&p.head_oid);
        let mut result = execute_push_with_options(
            r,
            id,
            PushOptions {
                remote: &p.remote,
                local_branch: &p.local_branch,
                remote_branch: Some(&p.remote_branch),
                set_upstream: false,
                force_with_lease: self.force,
                no_verify: self.no_verify,
                expected_remote_oid: p.expected_remote_oid.as_deref(),
                target_commit_oid: Some(source),
            },
            trusted,
        )?;
        if self.set_upstream && !p.has_upstream {
            let upstream = format!("--set-upstream-to={}/{}", p.remote, p.remote_branch);
            if r.write(&id.worktree_root, &["branch", &upstream, "--", &p.local_branch]).is_err() {
                result.summary.push_str("（已推送，上游跟踪未设置，请手动核对）");
            }
        }
        Ok(result)
    }
}
