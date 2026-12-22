use crate::error::{redact_secrets, GitError, GitResult};
use crate::fingerprint::read_head_oid;
use crate::identity::{detect_ongoing_op, OngoingGitOp, RepoIdentity};
use crate::process::{require_trusted, validate_branch_name, validate_oid_arg, validate_ref_arg, CancelToken, GitRunner};
use crate::refs::{list_remotes, pick_default_remote};
use crate::status::read_status;
use crate::summary::{map_command_error, summarize_fetch_output, summarize_merge_output, summarize_push_output};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PushPreview {
    pub head_oid: String,
    pub endpoint_id: String,
    pub remote: String,
    pub local_branch: String,
    pub remote_branch: String,
    pub outgoing_commits: Vec<String>,
    pub outgoing_count: usize,
    pub has_upstream: bool,
    pub expected_remote_oid: Option<String>,
    pub can_force_with_lease: bool,
    pub target_commit_oid: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PushOptions<'a> {
    pub remote: &'a str,
    pub local_branch: &'a str,
    pub remote_branch: Option<&'a str>,
    pub set_upstream: bool,
    pub force_with_lease: bool,
    pub no_verify: bool,
    pub expected_remote_oid: Option<&'a str>,
    pub target_commit_oid: Option<&'a str>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FetchOutcome {
    pub remote: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOutcome {
    pub updated: bool,
    pub old_head: Option<String>,
    pub new_head: Option<String>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PushOutcome {
    pub remote: String,
    pub branch: String,
    pub summary: String,
}

pub fn fetch_remote(
    r: &GitRunner,
    id: &RepoIdentity,
    remote_opt: Option<&str>,
    trusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<FetchOutcome> {
    require_trusted(trusted)?;
    let remotes = list_remotes(r, id, false, cancel)?;
    if remotes.is_empty() {
        return Err(GitError::Validation {
            message: "当前仓库尚未配置远端".into(),
        });
    }
    let target = match remote_opt.map(str::trim).filter(|s| !s.is_empty()) {
        Some(x) => validate_ref_arg(x, "Remote name")?.to_string(),
        None => pick_default_remote(&remotes).unwrap_or_else(|| remotes[0].name.clone()),
    };
    let err = redact_secrets(
        r.run_write(Some(&id.worktree_root), &["fetch", "--prune", "--", &target], None, None, cancel)
            .map_err(map_command_error)?
            .stderr_lossy()
            .trim(),
    );
    Ok(FetchOutcome {
        summary: summarize_fetch_output(&target, &err),
        remote: target,
    })
}

pub fn update_fast_forward(r: &GitRunner, id: &RepoIdentity, trusted: bool) -> GitResult<UpdateOutcome> {
    require_trusted(trusted)?;
    let ongoing = detect_ongoing_op(&id.git_dir);
    if ongoing != OngoingGitOp::None {
        return Err(GitError::OngoingOperation {
            operation: ongoing.as_label().into(),
        });
    }
    let status = read_status(r, id, false, None)?;
    if status.entries.iter().any(|e| e.is_conflict) {
        return Err(GitError::OngoingOperation {
            operation: "conflicts".into(),
        });
    }
    if status.detached {
        return Err(GitError::Validation {
            message: "HEAD 处于分离状态，无法更新".into(),
        });
    }
    let upstream = status.upstream.clone().ok_or_else(|| GitError::Validation {
        message: "当前分支尚未设置上游跟踪分支".into(),
    })?;
    let rem = resolve_branch_remote(r, id, &status.branch_head, &upstream);
    fetch_remote(r, id, rem.as_deref(), true, None)?;
    let old_head = status.branch_oid.clone();
    match r.write(&id.worktree_root, &["merge", "--ff-only", "@{u}"]) {
        Ok(out) => {
            let new_head = read_head_oid(r, id)?;
            let updated = old_head != new_head;
            let stdout = out.stdout_lossy();
            let stderr = out.stderr_lossy();
            Ok(UpdateOutcome {
                updated,
                old_head,
                new_head,
                summary: if updated {
                    summarize_merge_output(None, &stdout, &stderr, true)
                } else {
                    "当前分支已是最新".into()
                },
            })
        }
        Err(GitError::CommandFailed { message, exit_code, .. }) => {
            let low = message.to_lowercase();
            if low.contains("not possible to fast-forward") || low.contains("diverg") {
                Err(GitError::NonFastForward { message })
            } else {
                Err(map_command_error(GitError::CommandFailed {
                    command: "merge".into(),
                    exit_code,
                    message,
                }))
            }
        }
        Err(e) => Err(e),
    }
}

pub fn preview_push(r: &GitRunner, id: &RepoIdentity) -> GitResult<PushPreview> {
    preview_push_up_to(r, id, None)
}

pub fn preview_push_up_to(r: &GitRunner, id: &RepoIdentity, target_opt: Option<&str>) -> GitResult<PushPreview> {
    let status = read_status(r, id, false, None)?;
    if status.detached || status.unborn {
        return Err(GitError::Validation {
            message: "分离 HEAD 或尚无提交时无法推送".into(),
        });
    }
    let remotes = list_remotes(r, id, false, None)?;
    if remotes.is_empty() {
        return Err(GitError::Validation {
            message: "当前仓库尚未配置可用于推送的远端".into(),
        });
    }
    let target_oid = match target_opt.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(
            r.run_read(
                &id.worktree_root,
                &["rev-parse", "--verify", validate_oid_arg(raw, "Target commit")?],
                false,
                None,
            )?
            .stdout_lossy()
            .trim()
            .to_string(),
        ),
        None => None,
    };
    let head_oid = status.branch_oid.ok_or_else(|| GitError::Validation {
        message: "无法读取本地提交".into(),
    })?;
    if let Some(oid) = &target_oid {
        r.run_read(&id.worktree_root, &["merge-base", "--is-ancestor", oid, &head_oid], false, None)?;
    }
    let local = status.branch_head;
    let (remote, remote_branch, has_upstream) = if let Some(up) = status.upstream {
        if let Some(rn) = resolve_branch_remote(r, id, &local, &up) {
            let rb = up.strip_prefix(&format!("{rn}/")).unwrap_or(&local).to_string();
            (rn, rb, true)
        } else {
            (remotes[0].name.clone(), local.clone(), true)
        }
    } else {
        (
            pick_default_remote(&remotes).unwrap_or_else(|| remotes[0].name.clone()),
            local.clone(),
            false,
        )
    };
    let expected = r
        .run_read(
            &id.worktree_root,
            &["rev-parse", "--verify", "-q", &format!("refs/remotes/{remote}/{remote_branch}")],
            false,
            None,
        )
        .ok()
        .map(|o| o.stdout_lossy().trim().to_string())
        .filter(|s| !s.is_empty());
    let name = validate_ref_arg(&remote, "Remote name")?;
    let urls = r
        .run_read(&id.worktree_root, &["remote", "get-url", "--all", "--push", name], true, None)?
        .stdout;
    if urls.split(|b| *b == b'\n').filter(|part| !part.is_empty()).count() != 1 {
        return Err(GitError::Validation {
            message: "远端包含多个推送地址，请先选择唯一推送目标".into(),
        });
    }
    let top = target_oid.as_deref().unwrap_or(&head_oid);
    let range = if let Some(previous) = &expected {
        format!("{previous}..{top}")
    } else {
        top.to_string()
    };
    let outgoing_count = crate::log::count_commits(r, id, &range)?;
    let outgoing = r
        .run_read(&id.worktree_root, &["log", "--oneline", "-n", "20", &range], false, None)
        .map(|o| {
            o.stdout_lossy()
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect()
        })?;
    Ok(PushPreview {
        head_oid,
        endpoint_id: crate::fingerprint::sha256_hex(&urls),
        remote,
        local_branch: local,
        remote_branch,
        outgoing_commits: outgoing,
        outgoing_count,
        has_upstream,
        can_force_with_lease: expected.is_some(),
        expected_remote_oid: expected,
        target_commit_oid: target_oid,
    })
}

pub fn execute_push(
    r: &GitRunner,
    id: &RepoIdentity,
    remote: &str,
    local_branch: &str,
    set_upstream: bool,
    trusted: bool,
) -> GitResult<PushOutcome> {
    execute_push_with_options(
        r,
        id,
        PushOptions {
            remote,
            local_branch,
            remote_branch: None,
            set_upstream,
            force_with_lease: false,
            no_verify: false,
            expected_remote_oid: None,
            target_commit_oid: None,
        },
        trusted,
    )
}

pub fn execute_push_with_options(r: &GitRunner, id: &RepoIdentity, opts: PushOptions<'_>, trusted: bool) -> GitResult<PushOutcome> {
    require_trusted(trusted)?;
    let remote = validate_ref_arg(opts.remote, "Remote name")?;
    let local = validate_branch_name(opts.local_branch, "Local branch")?;
    let dest = match opts.remote_branch.map(str::trim).filter(|s| !s.is_empty()) {
        Some(rb) => validate_branch_name(rb, "Remote branch")?,
        None => local,
    };
    let mut args = vec!["push".to_string()];
    if opts.set_upstream {
        args.push("--set-upstream".into());
    }
    if opts.no_verify {
        args.push("--no-verify".into());
    }
    if opts.force_with_lease {
        let exp = opts
            .expected_remote_oid
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| GitError::Validation {
                message: "受保护强制推送需要明确的远端预期提交 ID（--force-with-lease）".into(),
            })?;
        args.push(format!(
            "--force-with-lease=refs/heads/{dest}:{}",
            validate_oid_arg(exp, "Expected remote OID")?
        ));
    }
    let refspec = if let Some(tid) = opts.target_commit_oid.map(str::trim).filter(|s| !s.is_empty()) {
        format!("{}:refs/heads/{dest}", validate_oid_arg(tid, "Target commit OID")?)
    } else if dest != local {
        format!("{local}:refs/heads/{dest}")
    } else {
        format!("refs/heads/{local}:refs/heads/{dest}")
    };
    args.extend(["--".into(), remote.into(), refspec]);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let msg = redact_secrets(r.write(&id.worktree_root, &refs).map_err(map_command_error)?.stderr_lossy().trim());
    Ok(PushOutcome {
        remote: remote.into(),
        branch: dest.into(),
        summary: summarize_push_output(remote, dest, false, &msg),
    })
}

fn resolve_branch_remote(r: &GitRunner, id: &RepoIdentity, branch: &str, upstream: &str) -> Option<String> {
    r.run_read(
        &id.worktree_root,
        &["config", "--get", &format!("branch.{branch}.remote")],
        false,
        None,
    )
    .ok()
    .map(|o| o.stdout_lossy().trim().to_string())
    .filter(|s| !s.is_empty() && s != ".")
    .or_else(|| upstream.split_once('/').map(|(rn, _)| rn.into()))
}
