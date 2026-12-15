use crate::diff::MAX_DIFF_BYTES;
use crate::error::{GitError, GitResult};
use crate::identity::{detect_ongoing_op, OngoingGitOp, RepoIdentity};
use crate::process::{require_trusted, safe_join_repo_path, short_oid, validate_ref_arg, GitRunner};
use crate::status::read_status;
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

fn run_ref_op(
    r: &GitRunner,
    id: &RepoIdentity,
    pfx: &[&str],
    raw_ref: &str,
    label: &str,
    ok_summary: String,
    trusted: bool,
) -> GitResult<GitOpResult> {
    require_trusted(trusted)?;
    ensure_clean_ongoing(id)?;
    let mut args = pfx.to_vec();
    args.push(validate_ref_arg(raw_ref, label)?);
    classify_op_outcome(r, id, r.write(&id.worktree_root, &args), &ok_summary, true)
}

pub fn merge_ref(r: &GitRunner, id: &RepoIdentity, target: &str, t: bool) -> GitResult<GitOpResult> {
    run_ref_op(
        r,
        id,
        &["merge", "--"],
        target,
        "Target branch or revision",
        format!("已合并 {}", target.trim()),
        t,
    )
}
pub fn rebase_onto(r: &GitRunner, id: &RepoIdentity, onto: &str, t: bool) -> GitResult<GitOpResult> {
    run_ref_op(r, id, &["rebase"], onto, "Target base ref", format!("已变基到 {}", onto.trim()), t)
}
pub fn cherry_pick_commit(r: &GitRunner, id: &RepoIdentity, oid: &str, t: bool) -> GitResult<GitOpResult> {
    run_ref_op(
        r,
        id,
        &["cherry-pick"],
        oid,
        "Commit OID",
        format!("已拣选提交 {}", short_oid(oid.trim())),
        t,
    )
}
pub fn revert_commit(r: &GitRunner, id: &RepoIdentity, oid: &str, t: bool) -> GitResult<GitOpResult> {
    run_ref_op(
        r,
        id,
        &["revert", "--no-edit"],
        oid,
        "Commit OID",
        format!("已回退提交 {}", short_oid(oid.trim())),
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
    let out = classify_op_outcome(r, id, res, &format!("已继续并完成 {sub}"), false)?;
    if out.ongoing_op == OngoingGitOp::None {
        crate::rewrite::cleanup_rebase_msg_queue(id);
    }
    Ok(out)
}

pub fn skip_ongoing_op(r: &GitRunner, id: &RepoIdentity, trusted: bool) -> GitResult<GitOpResult> {
    require_trusted(trusted)?;
    let sub = ongoing_subcmd(detect_ongoing_op(&id.git_dir), false)?;
    let out = classify_op_outcome(
        r,
        id,
        r.write(&id.worktree_root, &[sub, "--skip"]),
        &format!("已跳过当前 {sub} 步"),
        false,
    )?;
    if out.ongoing_op == OngoingGitOp::None {
        crate::rewrite::cleanup_rebase_msg_queue(id);
    }
    Ok(out)
}

pub fn abort_ongoing_op(r: &GitRunner, id: &RepoIdentity) -> GitResult<GitOpResult> {
    let sub = ongoing_subcmd(detect_ongoing_op(&id.git_dir), true)?;
    r.write(&id.worktree_root, &[sub, "--abort"])?;
    crate::rewrite::cleanup_rebase_msg_queue(id);
    Ok(GitOpResult {
        status: GitOpStatus::Succeeded,
        ongoing_op: detect_ongoing_op(&id.git_dir),
        conflicted_files: Vec::new(),
        summary: format!("已中止 {sub}，仓库已恢复操作前状态"),
    })
}

pub fn read_conflict_sides(r: &GitRunner, id: &RepoIdentity, rel_path: &str) -> GitResult<ConflictSides> {
    let abs = safe_join_repo_path(&id.worktree_root, rel_path)?;
    let ongoing = detect_ongoing_op(&id.git_dir);
    let (ours_label, theirs_label) = build_conflict_labels(id, ongoing);
    let working_content = if abs.is_file() {
        let len = std::fs::metadata(&abs)?.len();
        if len > MAX_DIFF_BYTES {
            return Err(GitError::LargeOrTruncatedDiff { size_bytes: len, lines: 0 });
        }
        String::from_utf8_lossy(&std::fs::read(&abs)?).into_owned()
    } else {
        String::new()
    };
    Ok(ConflictSides {
        path: rel_path.into(),
        ongoing_op: ongoing,
        swapped_by_rebase: matches!(ongoing, OngoingGitOp::Rebase | OngoingGitOp::RebaseInteractive),
        base_label: "共同基线 (Stage 1)".into(),
        ours_label,
        theirs_label,
        base_content: read_index_stage(r, id, 1, rel_path)?,
        ours_content: read_index_stage(r, id, 2, rel_path)?,
        theirs_content: read_index_stage(r, id, 3, rel_path)?,
        working_content,
    })
}

pub fn resolve_conflict(r: &GitRunner, id: &RepoIdentity, rel_path: &str, res: ConflictResolution) -> GitResult<()> {
    let abs = safe_join_repo_path(&id.worktree_root, rel_path)?;
    match res {
        ConflictResolution::AcceptOurs | ConflictResolution::AcceptTheirs => {
            let (stage, flag) = if matches!(res, ConflictResolution::AcceptOurs) {
                (2u8, "--ours")
            } else {
                (3u8, "--theirs")
            };
            if read_index_stage(r, id, stage, rel_path)?.is_some() {
                r.write(&id.worktree_root, &["checkout", flag, "--", rel_path])?;
                r.write(&id.worktree_root, &["add", "--", rel_path])?;
            } else {
                r.write(&id.worktree_root, &["rm", "-f", "--", rel_path])?;
            }
        }
        ConflictResolution::SaveContent { content } => {
            if let Some(p) = abs.parent() {
                std::fs::create_dir_all(p)?;
            }
            std::fs::write(&abs, content.as_bytes())?;
            r.write(&id.worktree_root, &["add", "--", rel_path])?;
        }
    }
    Ok(())
}

fn read_index_stage(r: &GitRunner, id: &RepoIdentity, stage: u8, rel: &str) -> GitResult<Option<String>> {
    match r.run_read_capped(
        &id.worktree_root,
        &["show", &format!(":{stage}:{rel}")],
        MAX_DIFF_BYTES as usize,
        false,
        None,
    ) {
        Ok((_, true)) => Err(GitError::LargeOrTruncatedDiff {
            size_bytes: MAX_DIFF_BYTES + 1,
            lines: 0,
        }),
        Ok((out, false)) => Ok(Some(out.stdout_lossy())),
        Err(_) => Ok(None),
    }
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
                "拣选提交 ({})",
                marker("CHERRY_PICK_HEAD").map_or_else(|| "拣选提交".into(), |s| short_oid(&s))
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
    ok_summary: &str,
    started_clean: bool,
) -> GitResult<GitOpResult> {
    match res {
        Ok(out) => {
            let msg = out.stdout_lossy().trim().to_string();
            Ok(GitOpResult {
                status: GitOpStatus::Succeeded,
                ongoing_op: detect_ongoing_op(&id.git_dir),
                conflicted_files: Vec::new(),
                summary: if msg.is_empty() { ok_summary.into() } else { msg },
            })
        }
        Err(err) => {
            let ongoing_op = detect_ongoing_op(&id.git_dir);
            let conflicted_files = collect_conflicted_files(r, id).unwrap_or_default();
            if !conflicted_files.is_empty() || (started_clean && ongoing_op != OngoingGitOp::None) {
                Ok(GitOpResult {
                    status: GitOpStatus::Conflict,
                    ongoing_op,
                    conflicted_files,
                    summary: "检测到冲突，请逐文件解决后继续或中止".into(),
                })
            } else {
                Err(err)
            }
        }
    }
}
