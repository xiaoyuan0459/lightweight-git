mod conflict;
use crate::error::{GitError, GitResult};
use crate::identity::{detect_ongoing_op, OngoingGitOp, RepoIdentity};
use crate::process::{require_trusted, short_oid, validate_ref_arg, GitRunner};
use crate::status::read_status;
use crate::summary::{
    is_empty_cherry_pick_message, map_command_error, ongoing_op_label, read_ongoing_progress, summarize_commit_op_output,
    summarize_conflict_outcome, summarize_merge_output, summarize_rebase_output,
};
pub use conflict::{read_conflict_sides, resolve_conflict};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GitOpStatus {
    Succeeded,
    Conflict,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitOpResult {
    pub status: GitOpStatus,
    pub ongoing_op: OngoingGitOp,
    pub conflicted_files: Vec<String>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictSides {
    pub version: String,
    pub path: String,
    pub ongoing_op: OngoingGitOp,
    pub swapped_by_rebase: bool,
    pub base_label: String,
    pub ours_label: String,
    pub theirs_label: String,
    pub base_content: Option<String>,
    pub ours_content: Option<String>,
    pub theirs_content: Option<String>,
    pub working_content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ConflictResolution {
    AcceptOurs,
    AcceptTheirs,
    SaveContent { content: String },
}

#[derive(Debug, Clone)]
pub(crate) enum OpKind<'a> {
    Merge { target: &'a str },
    Rebase { onto: &'a str },
    InteractiveRebase,
    CherryPick { oid: &'a str },
    Revert { oid: &'a str },
    Continue { ongoing: OngoingGitOp },
    Skip { ongoing: OngoingGitOp },
    Reword,
}

fn summarize_success_op(kind: &OpKind<'_>, stdout: &str, stderr: &str) -> String {
    match kind {
        OpKind::Merge { target } => summarize_merge_output(Some(target), stdout, stderr, false),
        OpKind::Rebase { onto } => summarize_rebase_output(Some(onto), stdout, stderr, &format!("已变基到 {onto}")),
        OpKind::InteractiveRebase => summarize_rebase_output(None, stdout, stderr, "已完成交互式变基"),
        OpKind::CherryPick { oid } => summarize_commit_op_output(&format!("已 Cherry-Pick 提交 {}", short_oid(oid)), stdout, stderr),
        OpKind::Revert { oid } => summarize_commit_op_output(&format!("已回退提交 {}", short_oid(oid)), stdout, stderr),
        OpKind::Continue { ongoing } => summarize_commit_op_output(&format!("已完成{}", ongoing_op_label(*ongoing)), stdout, stderr),
        OpKind::Skip { ongoing } => summarize_commit_op_output(&format!("已跳过当前{}步骤", ongoing_op_label(*ongoing)), stdout, stderr),
        OpKind::Reword => "已修改最新提交说明".into(),
    }
}

fn run_ref_op(
    r: &GitRunner,
    id: &RepoIdentity,
    pfx: &[&str],
    raw_ref: &str,
    label: &str,
    kind_fn: impl FnOnce(&str) -> OpKind<'_>,
    trusted: bool,
) -> GitResult<GitOpResult> {
    require_trusted(trusted)?;
    ensure_clean_ongoing(id)?;
    let validated = validate_ref_arg(raw_ref, label)?;
    let mut args = pfx.to_vec();
    args.push(validated);
    classify_op_outcome(r, id, r.write(&id.worktree_root, &args), &kind_fn(validated), true)
}

pub fn merge_ref(r: &GitRunner, id: &RepoIdentity, target: &str, t: bool) -> GitResult<GitOpResult> {
    run_ref_op(
        r,
        id,
        &["merge", "--"],
        target,
        "Target branch or revision",
        |rf| OpKind::Merge { target: rf },
        t,
    )
}
pub fn rebase_onto(r: &GitRunner, id: &RepoIdentity, onto: &str, t: bool) -> GitResult<GitOpResult> {
    run_ref_op(r, id, &["rebase"], onto, "Target base ref", |rf| OpKind::Rebase { onto: rf }, t)
}
pub fn cherry_pick_commit(r: &GitRunner, id: &RepoIdentity, oid: &str, t: bool) -> GitResult<GitOpResult> {
    run_ref_op(r, id, &["cherry-pick"], oid, "Commit OID", |rf| OpKind::CherryPick { oid: rf }, t)
}
pub fn revert_commit(r: &GitRunner, id: &RepoIdentity, oid: &str, t: bool) -> GitResult<GitOpResult> {
    run_ref_op(
        r,
        id,
        &["revert", "--no-edit"],
        oid,
        "Commit OID",
        |rf| OpKind::Revert { oid: rf },
        t,
    )
}

fn ongoing_subcmd(ongoing: OngoingGitOp, allow_merge_revert: bool) -> GitResult<&'static str> {
    match ongoing {
        OngoingGitOp::Rebase | OngoingGitOp::RebaseInteractive => Ok("rebase"),
        OngoingGitOp::CherryPick => Ok("cherry-pick"),
        OngoingGitOp::Merge if allow_merge_revert => Ok("merge"),
        OngoingGitOp::Revert if allow_merge_revert => Ok("revert"),
        _ => Err(GitError::Validation {
            message: if allow_merge_revert {
                "No continuable or abortable merge, rebase, cherry-pick, or revert in progress"
            } else {
                "Skip is only supported during rebase or cherry-pick"
            }
            .into(),
        }),
    }
}

pub fn continue_ongoing_op(r: &GitRunner, id: &RepoIdentity, trusted: bool) -> GitResult<GitOpResult> {
    require_trusted(trusted)?;
    let ongoing = detect_ongoing_op(&id.git_dir);
    let sub = ongoing_subcmd(ongoing, true)?;
    let res = match (
        matches!(ongoing, OngoingGitOp::Rebase | OngoingGitOp::RebaseInteractive),
        crate::rewrite::active_rebase_msg_editor_cmd(id),
    ) {
        (true, Some(cmd)) => r.run_write_with_env(
            Some(&id.worktree_root),
            &[sub, "--continue"],
            &[("GIT_EDITOR", &cmd)],
            None,
            None,
            None,
        ),
        _ => r.write(&id.worktree_root, &["-c", "core.editor=true", sub, "--continue"]),
    };
    let out = classify_op_outcome(r, id, res, &OpKind::Continue { ongoing }, false)?;
    if out.ongoing_op == OngoingGitOp::None {
        crate::rewrite::cleanup_rebase_msg_queue(id);
    }
    Ok(out)
}

pub fn skip_ongoing_op(r: &GitRunner, id: &RepoIdentity, trusted: bool) -> GitResult<GitOpResult> {
    require_trusted(trusted)?;
    let ongoing = detect_ongoing_op(&id.git_dir);
    let sub = ongoing_subcmd(ongoing, false)?;
    let out = classify_op_outcome(
        r,
        id,
        r.write(&id.worktree_root, &[sub, "--skip"]),
        &OpKind::Skip { ongoing },
        false,
    )?;
    if out.ongoing_op == OngoingGitOp::None {
        crate::rewrite::cleanup_rebase_msg_queue(id);
    }
    Ok(out)
}

pub fn abort_ongoing_op(r: &GitRunner, id: &RepoIdentity) -> GitResult<GitOpResult> {
    let ongoing = detect_ongoing_op(&id.git_dir);
    let sub = ongoing_subcmd(ongoing, true)?;
    r.write(&id.worktree_root, &[sub, "--abort"]).map_err(map_command_error)?;
    crate::rewrite::cleanup_rebase_msg_queue(id);
    Ok(GitOpResult {
        status: GitOpStatus::Succeeded,
        ongoing_op: detect_ongoing_op(&id.git_dir),
        conflicted_files: Vec::new(),
        summary: format!("已中止{}，仓库已恢复操作前状态", ongoing_op_label(ongoing)),
    })
}

fn build_conflict_labels(id: &RepoIdentity, ongoing: OngoingGitOp) -> (String, String) {
    let marker = |rel: &str| {
        std::fs::read_to_string(id.git_dir.join(rel))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    match ongoing {
        OngoingGitOp::Rebase | OngoingGitOp::RebaseInteractive => {
            let onto = marker("rebase-merge/onto")
                .or_else(|| marker("rebase-apply/onto"))
                .map_or_else(|| "目标基线".into(), |s| short_oid(&s));
            let head: String = marker("rebase-merge/head-name")
                .or_else(|| marker("rebase-apply/head-name"))
                .map_or_else(|| "原分支".into(), |s| s.strip_prefix("refs/heads/").unwrap_or(&s).into());
            let stop = marker("rebase-merge/stopped-sha")
                .map(|s| format!(" @ {}", short_oid(&s)))
                .unwrap_or_default();
            (
                format!("目标基线 / Onto ({onto}) [Git Ours]"),
                format!("重放提交 ({head}{stop}) [Git Theirs]"),
            )
        }
        OngoingGitOp::Merge => (
            "当前分支 (Ours / HEAD)".into(),
            format!(
                "合并来源 ({})",
                marker("MERGE_HEAD").map_or_else(|| "来自分支".into(), |s| short_oid(&s))
            ),
        ),
        OngoingGitOp::CherryPick => (
            "当前分支 (Ours / HEAD)".into(),
            format!(
                "Cherry-Pick 提交 ({})",
                marker("CHERRY_PICK_HEAD").map_or_else(|| "Cherry-Pick 提交".into(), |s| short_oid(&s))
            ),
        ),
        OngoingGitOp::Revert => (
            "当前分支 (Ours / HEAD)".into(),
            format!(
                "回退目标 ({})",
                marker("REVERT_HEAD").map_or_else(|| "回退提交".into(), |s| short_oid(&s))
            ),
        ),
        _ => ("左侧 (Ours / Stage 2)".into(), "右侧 (Theirs / Stage 3)".into()),
    }
}

pub(crate) fn ensure_clean_ongoing(id: &RepoIdentity) -> GitResult<()> {
    let ongoing = detect_ongoing_op(&id.git_dir);
    if ongoing != OngoingGitOp::None {
        return Err(GitError::OngoingOperation {
            operation: ongoing.as_label().into(),
        });
    }
    Ok(())
}

pub(crate) fn collect_conflicted_files(r: &GitRunner, id: &RepoIdentity) -> GitResult<Vec<String>> {
    Ok(read_status(r, id, false, None)?
        .entries
        .into_iter()
        .filter(|e| e.is_conflict)
        .map(|e| e.path)
        .collect())
}

pub(crate) fn classify_op_outcome(
    r: &GitRunner,
    id: &RepoIdentity,
    res: GitResult<crate::GitOutput>,
    kind: &OpKind<'_>,
    started_clean: bool,
) -> GitResult<GitOpResult> {
    match res {
        Ok(out) => {
            let stdout = out.stdout_lossy();
            let stderr = out.stderr_lossy();
            Ok(GitOpResult {
                status: GitOpStatus::Succeeded,
                ongoing_op: detect_ongoing_op(&id.git_dir),
                conflicted_files: Vec::new(),
                summary: summarize_success_op(kind, &stdout, &stderr),
            })
        }
        Err(err) => {
            let ongoing_op = detect_ongoing_op(&id.git_dir);
            let conflicted_files = collect_conflicted_files(r, id).unwrap_or_default();
            if !conflicted_files.is_empty() || (started_clean && ongoing_op != OngoingGitOp::None) {
                let empty_pick = ongoing_op == OngoingGitOp::CherryPick && is_empty_cherry_pick_message(&err.to_string());
                let progress = read_ongoing_progress(&id.git_dir, ongoing_op);
                let summary = summarize_conflict_outcome(ongoing_op, &conflicted_files, progress, empty_pick);
                Ok(GitOpResult {
                    status: GitOpStatus::Conflict,
                    ongoing_op,
                    conflicted_files,
                    summary,
                })
            } else {
                Err(map_command_error(err))
            }
        }
    }
}
