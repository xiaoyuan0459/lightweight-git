use crate::error::{GitError, GitResult};
use crate::identity::RepoIdentity;
use crate::ops::collect_conflicted_files;
use crate::process::{require_trusted, GitRunner};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashEntry {
    pub reference: String,
    pub oid: String,
    pub message: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashApplyOutcome {
    pub had_conflicts: bool,
    pub stash_preserved: bool,
    pub conflicted_files: Vec<String>,
    pub summary: String,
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
            (parts.len() >= 4).then(|| StashEntry {
                reference: parts[0].trim().into(),
                oid: parts[1].trim().into(),
                created_at: parts[2].trim().parse().unwrap_or(0),
                message: parts[3].trim().into(),
            })
        })
        .collect())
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
    Ok(runner.write(&identity.worktree_root, &args)?.stdout_lossy().trim().to_string())
}

pub fn stash_apply(runner: &GitRunner, identity: &RepoIdentity, reference: &str) -> GitResult<StashApplyOutcome> {
    apply_or_pop_stash(runner, identity, reference, false)
}

pub fn stash_pop(runner: &GitRunner, identity: &RepoIdentity, reference: &str) -> GitResult<StashApplyOutcome> {
    apply_or_pop_stash(runner, identity, reference, true)
}

fn apply_or_pop_stash(runner: &GitRunner, identity: &RepoIdentity, reference: &str, pop: bool) -> GitResult<StashApplyOutcome> {
    let r = validate_stash_ref(reference)?;
    let (sub, kept_on_ok, ok_msg) = if pop {
        ("pop", false, "已弹出并删除 Stash")
    } else {
        ("apply", true, "已应用 Stash（保留源记录）")
    };
    match runner.write(&identity.worktree_root, &["stash", sub, r]) {
        Ok(_) => Ok(StashApplyOutcome {
            had_conflicts: false,
            stash_preserved: kept_on_ok,
            conflicted_files: Vec::new(),
            summary: ok_msg.into(),
        }),
        Err(err) => {
            let conflicted_files = collect_conflicted_files(runner, identity).unwrap_or_default();
            if !conflicted_files.is_empty() {
                Ok(StashApplyOutcome {
                    had_conflicts: true,
                    stash_preserved: true,
                    conflicted_files,
                    summary: "应用 Stash 时出现冲突，原 Stash 记录已保留".into(),
                })
            } else {
                Err(err)
            }
        }
    }
}

pub fn stash_drop(runner: &GitRunner, identity: &RepoIdentity, reference: &str) -> GitResult<()> {
    let r = validate_stash_ref(reference)?;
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
    if s.starts_with("stash@{") && s.ends_with('}') && s[7..s.len() - 1].bytes().all(|b| b.is_ascii_digit()) {
        Ok(s)
    } else {
        Err(GitError::Validation {
            message: format!("Invalid stash reference `{reference}`"),
        })
    }
}
