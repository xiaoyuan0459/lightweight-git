use crate::error::{GitError, GitResult};
use crate::identity::RepoIdentity;
use crate::log::parse_diff_tree_z;
use crate::ops::collect_conflicted_files;
use crate::process::{require_trusted, GitRunner};
use crate::summary::{map_command_error, summarize_stash_save_output};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashEntry {
    pub reference: String,
    pub oid: String,
    pub message: String,
    pub branch: Option<String>,
    pub subject: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashFileItem {
    pub path: String,
    pub old_path: Option<String>,
    pub status: String,
    pub is_untracked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashDetail {
    pub reference: String,
    pub oid: String,
    pub base_oid: String,
    pub untracked_oid: Option<String>,
    pub files: Vec<StashFileItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashApplyOutcome {
    pub had_conflicts: bool,
    pub stash_preserved: bool,
    pub conflicted_files: Vec<String>,
    pub summary: String,
}

fn normalize_stash_branch(raw: &str) -> Option<String> {
    let branch = raw.trim();
    if branch.is_empty() || branch == "(no branch)" || branch.ends_with("(no branch)") {
        None
    } else {
        Some(branch.to_string())
    }
}

fn strip_leading_wip_hash(rest: &str) -> &str {
    let mut iter = rest.splitn(2, char::is_whitespace);
    let first = iter.next().unwrap_or("");
    if (7..=40).contains(&first.len()) && first.bytes().all(|b| b.is_ascii_hexdigit()) {
        iter.next().map(str::trim_start).unwrap_or("")
    } else {
        rest
    }
}

fn split_stash_prefix<'a>(raw: &'a str, prefix: &str) -> Option<(&'a str, &'a str)> {
    raw.strip_prefix(prefix)?.split_once(':')
}

pub fn parse_stash_message(raw: &str) -> (Option<String>, String) {
    let trimmed = raw.trim();
    if let Some((branch_part, rest)) = split_stash_prefix(trimmed, "WIP on ") {
        let subject = strip_leading_wip_hash(rest.trim()).to_string();
        return (normalize_stash_branch(branch_part), subject);
    }
    if let Some((branch_part, rest)) = split_stash_prefix(trimmed, "On ") {
        return (normalize_stash_branch(branch_part), rest.trim().to_string());
    }
    (None, trimmed.to_string())
}

pub fn list_stashes(runner: &GitRunner, identity: &RepoIdentity, untrusted: bool) -> GitResult<Vec<StashEntry>> {
    let Ok(output) = runner.run_read(
        &identity.worktree_root,
        &["stash", "list", "--format=%gd%x1f%H%x1f%at%x1f%gs"],
        untrusted,
        None,
    ) else {
        return Ok(Vec::new());
    };
    Ok(output
        .stdout_lossy()
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split('\x1f').collect();
            (parts.len() >= 4).then(|| {
                let message = parts[3].trim().to_string();
                let (branch, subject) = parse_stash_message(&message);
                StashEntry {
                    reference: parts[0].trim().into(),
                    oid: parts[1].trim().into(),
                    message,
                    branch,
                    subject,
                    created_at: parts[2].trim().parse().unwrap_or(0),
                }
            })
        })
        .collect())
}

pub fn read_stash_detail(runner: &GitRunner, identity: &RepoIdentity, reference: &str, untrusted: bool) -> GitResult<StashDetail> {
    let r = validate_stash_ref(reference)?;
    let meta_out = runner.run_read(&identity.worktree_root, &["show", "-s", "--format=%H%x1f%P", r], untrusted, None)?;
    let raw_meta = meta_out.stdout_lossy();
    let trimmed = raw_meta.trim();
    let (oid_str, parents_str) = trimmed.split_once('\x1f').ok_or_else(|| GitError::CommandFailed {
        command: "show".into(),
        exit_code: meta_out.exit_code,
        message: format!("Unexpected stash metadata format for {r}"),
    })?;
    let oid = oid_str.trim().to_string();
    let parents: Vec<String> = parents_str.split_whitespace().map(str::to_string).collect();
    let base_oid = parents.first().cloned().ok_or_else(|| GitError::CommandFailed {
        command: "show".into(),
        exit_code: meta_out.exit_code,
        message: format!("Stash `{r}` has no base parent commit"),
    })?;
    let untracked_oid = parents.get(2).cloned();

    let tracked_out = runner.run_read(
        &identity.worktree_root,
        &["diff-tree", "--no-commit-id", "--name-status", "-r", "-M", "-z", &base_oid, &oid],
        untrusted,
        None,
    )?;
    let mut files: Vec<StashFileItem> = parse_diff_tree_z(&tracked_out.stdout)
        .into_iter()
        .map(|f| StashFileItem {
            path: f.path,
            old_path: f.old_path,
            status: f.status,
            is_untracked: false,
        })
        .collect();

    if let Some(ref u_oid) = untracked_oid {
        let untracked_out = runner.run_read(
            &identity.worktree_root,
            &["diff-tree", "--root", "--no-commit-id", "--name-status", "-r", "-z", u_oid],
            untrusted,
            None,
        )?;
        for f in parse_diff_tree_z(&untracked_out.stdout) {
            files.push(StashFileItem {
                path: f.path,
                old_path: None,
                status: "U".into(),
                is_untracked: true,
            });
        }
    }

    Ok(StashDetail {
        reference: r.to_string(),
        oid,
        base_oid,
        untracked_oid,
        files,
    })
}

pub fn stash_save(
    runner: &GitRunner,
    identity: &RepoIdentity,
    message: &str,
    include_untracked: bool,
    paths: &[String],
) -> GitResult<String> {
    let mut args = vec!["stash", "push"];
    if include_untracked {
        args.push("--include-untracked");
    }
    let trimmed = message.trim();
    if !trimmed.is_empty() {
        args.extend(["-m", trimmed]);
    }
    if !paths.is_empty() {
        args.push("--");
        args.extend(paths.iter().map(String::as_str));
    }
    let out = runner.write(&identity.worktree_root, &args).map_err(map_command_error)?;
    Ok(summarize_stash_save_output(trimmed, &out.stdout_lossy()))
}

fn verify_stash<'a>(runner: &GitRunner, identity: &RepoIdentity, reference: &'a str, expected_oid: &str) -> GitResult<&'a str> {
    let reference = validate_stash_ref(reference)?;
    let current = runner.run_read(&identity.worktree_root, &["rev-parse", "--verify", "-q", reference], false, None);
    match current {
        Ok(out) if !expected_oid.is_empty() && out.stdout_lossy().trim() == expected_oid => Ok(reference),
        Ok(_) | Err(GitError::CommandFailed { .. }) => Err(GitError::StalePlan {
            reason: "暂存记录已变化，请刷新列表并重新选择".into(),
        }),
        Err(err) => Err(err),
    }
}

pub fn stash_pop(runner: &GitRunner, identity: &RepoIdentity, reference: &str, expected_oid: &str) -> GitResult<StashApplyOutcome> {
    let mut outcome = stash_apply(runner, identity, reference, expected_oid)?;
    if !outcome.had_conflicts {
        // Applying may take time. Check the moving reflog slot again before dropping it.
        match stash_drop(runner, identity, reference, expected_oid) {
            Ok(()) => {
                outcome.stash_preserved = false;
                outcome.summary = "已应用并删除暂存".into();
            }
            Err(err) => outcome.summary = format!("改动已应用，请勿重复应用。删除未完成，请核对暂存列表：{err}"),
        }
    }
    Ok(outcome)
}

pub fn stash_apply(runner: &GitRunner, identity: &RepoIdentity, reference: &str, expected_oid: &str) -> GitResult<StashApplyOutcome> {
    verify_stash(runner, identity, reference, expected_oid)?;
    match runner.write(&identity.worktree_root, &["stash", "apply", expected_oid]) {
        Ok(_) => Ok(StashApplyOutcome {
            had_conflicts: false,
            stash_preserved: true,
            conflicted_files: Vec::new(),
            summary: "已应用暂存（保留原记录）".into(),
        }),
        Err(err) => {
            let conflicted_files = collect_conflicted_files(runner, identity).unwrap_or_default();
            if !conflicted_files.is_empty() {
                let count = conflicted_files.len();
                Ok(StashApplyOutcome {
                    had_conflicts: true,
                    stash_preserved: true,
                    conflicted_files,
                    summary: format!("应用暂存时发现 {count} 个冲突文件，原暂存记录已保留"),
                })
            } else {
                Err(map_command_error(err))
            }
        }
    }
}

pub fn stash_drop(runner: &GitRunner, identity: &RepoIdentity, reference: &str, expected_oid: &str) -> GitResult<()> {
    let r = verify_stash(runner, identity, reference, expected_oid)?;
    runner.write(&identity.worktree_root, &["stash", "drop", r])?;
    Ok(())
}

pub fn stash_clear(runner: &GitRunner, identity: &RepoIdentity, trusted: bool) -> GitResult<()> {
    require_trusted(trusted)?;
    runner.write(&identity.worktree_root, &["stash", "clear"])?;
    Ok(())
}

fn validate_stash_ref(reference: &str) -> GitResult<&str> {
    let s = reference.trim();
    if s.starts_with("stash@{") && s.ends_with('}') && s.len() > 8 && s[7..s.len() - 1].bytes().all(|b| b.is_ascii_digit()) {
        Ok(s)
    } else {
        Err(GitError::Validation {
            message: format!("Invalid stash reference `{reference}`"),
        })
    }
}
