use crate::error::{redact_secrets, GitResult};
use crate::identity::RepoIdentity;
use crate::process::{require_trusted, short_oid, validate_branch_name, validate_ref_arg, CancelToken, GitRunner};
use crate::summary::{map_command_error, summarize_push_output};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchInfo {
    pub name: String,
    pub full_ref: String,
    pub is_remote: bool,
    pub is_current: bool,
    pub oid: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub last_commit_time: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub name: String,
    pub fetch_url: Option<String>,
    pub push_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagInfo {
    pub name: String,
    pub oid: String,
    pub short_oid: String,
    pub message: String,
    pub created_at: i64,
}

pub fn list_branches(r: &GitRunner, id: &RepoIdentity, untrusted: bool, cancel: Option<&CancelToken>) -> GitResult<Vec<BranchInfo>> {
    let out = r.run_read(&id.worktree_root, &[
        "for-each-ref", "--sort=-committerdate",
        "--format=%(refname)%09%(refname:short)%09%(HEAD)%09%(objectname)%09%(upstream:short)%09%(upstream:track,nobracket)%09%(committerdate:unix)",
        "refs/heads", "refs/remotes",
    ], untrusted, cancel)?;
    Ok(out
        .stdout_lossy()
        .lines()
        .filter_map(|line| {
            let c: Vec<&str> = line.split('\t').collect();
            if c.len() < 7 || c[0].ends_with("/HEAD") {
                return None;
            }
            let (mut ahead, mut behind) = (0, 0);
            for p in c[5].split(',').map(str::trim) {
                if let Some(n) = p.strip_prefix("ahead ") {
                    ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = p.strip_prefix("behind ") {
                    behind = n.parse().unwrap_or(0);
                }
            }
            Some(BranchInfo {
                name: c[1].into(),
                full_ref: c[0].into(),
                is_remote: c[0].starts_with("refs/remotes/"),
                is_current: c[2] == "*",
                oid: c[3].into(),
                upstream: (!c[4].is_empty()).then(|| c[4].into()),
                ahead,
                behind,
                last_commit_time: c[6].parse().unwrap_or(0),
            })
        })
        .collect())
}

pub fn list_remotes(r: &GitRunner, id: &RepoIdentity, untrusted: bool, cancel: Option<&CancelToken>) -> GitResult<Vec<RemoteInfo>> {
    let out = r.run_read(&id.worktree_root, &["remote", "-v"], untrusted, cancel)?;
    let mut map: BTreeMap<String, RemoteInfo> = BTreeMap::new();
    for line in out.stdout_lossy().lines() {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 3 {
            continue;
        }
        let e = map.entry(p[0].into()).or_insert_with(|| RemoteInfo {
            name: p[0].into(),
            fetch_url: None,
            push_url: None,
        });
        if p[2] == "(fetch)" {
            e.fetch_url = Some(redact_secrets(p[1]));
        } else if p[2] == "(push)" {
            e.push_url = Some(redact_secrets(p[1]));
        }
    }
    Ok(map.into_values().collect())
}

pub(crate) fn pick_default_remote(remotes: &[RemoteInfo]) -> Option<String> {
    remotes
        .iter()
        .find(|r| r.name == "origin")
        .or_else(|| remotes.first())
        .map(|r| r.name.clone())
}

pub fn create_branch(r: &GitRunner, id: &RepoIdentity, name: &str, start: Option<&str>, co: bool) -> GitResult<()> {
    let b = validate_branch_name(name, "Branch name")?;
    let mut args = if co { vec!["checkout", "-b", b] } else { vec!["branch", b] };
    if let Some(sp) = start.map(str::trim).filter(|s| !s.is_empty()) {
        args.push(validate_ref_arg(sp, "Start point")?);
    }
    r.write(&id.worktree_root, &args).map_err(map_command_error)?;
    if co {
        verify_branch(r, id, b)?;
    }
    Ok(())
}

pub fn checkout_branch(r: &GitRunner, id: &RepoIdentity, name: &str) -> GitResult<()> {
    let branch = validate_branch_name(name, "Target branch")?;
    // checkout also accepts pathspecs and can silently discard a like-named file.
    r.write(&id.worktree_root, &["switch", branch]).map_err(map_command_error)?;
    verify_branch(r, id, branch)
}

fn verify_branch(r: &GitRunner, id: &RepoIdentity, branch: &str) -> GitResult<()> {
    if crate::fingerprint::head_ref(r, id)? != format!("refs/heads/{branch}") {
        return Err(crate::GitError::StalePlan {
            reason: "实际分支与切换目标不符，请核对当前分支".into(),
        });
    }
    Ok(())
}
pub fn checkout_remote_branch(r: &GitRunner, id: &RepoIdentity, rem: &str, loc: &str) -> GitResult<()> {
    r.write(
        &id.worktree_root,
        &[
            "checkout",
            "-b",
            validate_branch_name(loc, "Local branch name")?,
            "--track",
            validate_ref_arg(rem, "Remote reference")?,
        ],
    )
    .map_err(map_command_error)?;
    Ok(())
}
pub fn rename_branch(r: &GitRunner, id: &RepoIdentity, old: &str, new: &str) -> GitResult<()> {
    r.write(
        &id.worktree_root,
        &[
            "branch",
            "-m",
            "--",
            validate_branch_name(old, "Old branch name")?,
            validate_branch_name(new, "New branch name")?,
        ],
    )
    .map_err(map_command_error)?;
    Ok(())
}
pub fn delete_local_branch(r: &GitRunner, id: &RepoIdentity, name: &str, force: bool) -> GitResult<()> {
    r.write(
        &id.worktree_root,
        &[
            "branch",
            if force { "-D" } else { "-d" },
            "--",
            validate_branch_name(name, "Branch name")?,
        ],
    )
    .map_err(map_command_error)?;
    Ok(())
}
pub fn add_remote(r: &GitRunner, id: &RepoIdentity, name: &str, url: &str) -> GitResult<()> {
    r.write(
        &id.worktree_root,
        &[
            "remote",
            "add",
            "--",
            validate_ref_arg(name, "Remote name")?,
            validate_ref_arg(url, "Remote URL")?,
        ],
    )?;
    Ok(())
}
pub fn remove_remote(r: &GitRunner, id: &RepoIdentity, name: &str) -> GitResult<()> {
    r.write(&id.worktree_root, &["remote", "remove", validate_ref_arg(name, "Remote name")?])?;
    Ok(())
}
pub fn set_remote_url(r: &GitRunner, id: &RepoIdentity, name: &str, url: &str) -> GitResult<()> {
    r.write(
        &id.worktree_root,
        &[
            "remote",
            "set-url",
            validate_ref_arg(name, "Remote name")?,
            validate_ref_arg(url, "Remote URL")?,
        ],
    )?;
    Ok(())
}

pub fn list_tags(r: &GitRunner, id: &RepoIdentity, untrusted: bool) -> GitResult<Vec<TagInfo>> {
    let out = r.run_read(
        &id.worktree_root,
        &[
            "for-each-ref",
            "--sort=-creatordate",
            "--format=%(refname:short)%09%(objectname)%09%(contents:subject)%09%(creatordate:unix)",
            "refs/tags",
        ],
        untrusted,
        None,
    )?;
    Ok(out
        .stdout_lossy()
        .lines()
        .filter_map(|line| {
            let c: Vec<&str> = line.split('\t').collect();
            if c.len() < 4 {
                return None;
            }
            let oid = c[1].trim().to_string();
            Some(TagInfo {
                name: c[0].trim().into(),
                short_oid: short_oid(&oid),
                oid,
                message: c[2].trim().into(),
                created_at: c[3].trim().parse().unwrap_or(0),
            })
        })
        .collect())
}

pub fn create_tag(r: &GitRunner, id: &RepoIdentity, name: &str, target: Option<&str>, message: Option<&str>) -> GitResult<()> {
    let tag = validate_branch_name(name, "Tag name")?;
    let mut args = vec!["tag"];
    if let Some(msg) = message.map(str::trim).filter(|m| !m.is_empty()) {
        args.extend(["-a", tag, "-m", msg]);
    } else {
        args.push(tag);
    }
    if let Some(t) = target.map(str::trim).filter(|t| !t.is_empty()) {
        args.push(validate_ref_arg(t, "Target revision")?);
    }
    r.write(&id.worktree_root, &args).map_err(map_command_error)?;
    Ok(())
}

pub fn delete_tag(r: &GitRunner, id: &RepoIdentity, name: &str) -> GitResult<()> {
    r.write(&id.worktree_root, &["tag", "-d", "--", validate_branch_name(name, "Tag name")?])
        .map_err(map_command_error)?;
    Ok(())
}

pub fn push_tag(r: &GitRunner, id: &RepoIdentity, remote: &str, name: &str, trusted: bool) -> GitResult<String> {
    require_trusted(trusted)?;
    let (rem, tag) = (validate_ref_arg(remote, "Remote name")?, validate_branch_name(name, "Tag name")?);
    let msg = redact_secrets(
        r.write(&id.worktree_root, &["push", "--", rem, &format!("refs/tags/{tag}")])
            .map_err(map_command_error)?
            .stderr_lossy()
            .trim(),
    );
    Ok(summarize_push_output(rem, tag, true, &msg))
}
