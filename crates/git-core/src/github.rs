use crate::config::parse_remote_target;
use crate::error::{redact_secrets, GitError, GitResult};
use crate::identity::{detect_ongoing_op, OngoingGitOp, RepoIdentity};
use crate::process::{require_trusted, CancelToken, GitRunner};
use crate::refs::{list_remotes, RemoteInfo};
use crate::remote::fetch_remote;
use crate::status::read_status;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubRepoRef {
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub remote_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchCommitSummary {
    pub short_oid: String,
    pub subject: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForkWorkflowStatus {
    pub target_repo: GitHubRepoRef,
    pub fork_repo: Option<GitHubRepoRef>,
    pub is_fork_workflow: bool,
    pub current_branch: String,
    pub detached: bool,
    pub is_default_branch: bool,
    pub upstream_remote: Option<String>,
    pub default_base_branch: String,
    pub base_ref: String,
    pub ahead_of_base: u32,
    pub behind_base: u32,
    pub head_pushed_to_origin: bool,
    pub working_tree_dirty: bool,
    pub branch_commits: Vec<BranchCommitSummary>,
}

pub fn parse_github_repo(remote_name: &str, remote_url: &str) -> Option<GitHubRepoRef> {
    let (_proto, host, path_opt) = parse_remote_target(remote_url)?;
    if host != "github.com" && !host.ends_with(".github.com") {
        return None;
    }
    let path = path_opt?;
    let mut parts = path.split('/');
    let owner = parts.next()?.trim();
    let raw_repo = parts.next()?.trim();
    if parts.next().is_some() {
        return None;
    }
    let repo = raw_repo.strip_suffix(".git").unwrap_or(raw_repo).trim();
    if owner.is_empty() || repo.is_empty() || owner.chars().any(char::is_whitespace) || repo.chars().any(char::is_whitespace) {
        return None;
    }
    Some(GitHubRepoRef {
        host,
        owner: owner.to_string(),
        repo: repo.to_string(),
        remote_name: remote_name.to_string(),
    })
}

fn gitlab_project(remote: &RemoteInfo) -> Option<GitHubRepoRef> {
    let url = remote.fetch_url.as_deref().or(remote.push_url.as_deref())?;
    let (_, host, path) = parse_remote_target(url)?;
    if host != "gitlab.com" {
        return None;
    }
    let path = path?;
    let project = path.strip_suffix(".git").unwrap_or(&path);
    if project.split('/').any(|part| {
        part.is_empty() || matches!(part, "." | "..") || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    }) {
        return None;
    }
    let (owner, repo) = project.rsplit_once('/')?;
    Some(GitHubRepoRef {
        host,
        owner: owner.to_owned(),
        repo: repo.to_owned(),
        remote_name: remote.name.clone(),
    })
}

fn parse_remote_github(remote: &RemoteInfo) -> Option<GitHubRepoRef> {
    let url = remote.fetch_url.as_deref().or(remote.push_url.as_deref())?;
    parse_github_repo(&remote.name, url)
}

fn detect_review_remotes(
    runner: &GitRunner,
    id: &RepoIdentity,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<(GitHubRepoRef, Option<GitHubRepoRef>, Option<String>)> {
    let remotes = list_remotes(runner, id, untrusted, cancel)?;
    // GitLab MRs currently target a single project. Never pair a GitLab origin with a GitHub upstream.
    let primary = remotes.iter().find(|r| r.name == "origin").or_else(|| remotes.first());
    if let Some(project) = primary.and_then(gitlab_project) {
        return Ok((project, None, None));
    }
    let mut parsed: Vec<GitHubRepoRef> = remotes.iter().filter_map(parse_remote_github).collect();

    // Fall back to raw `remote.<name>.url` entries when `url.*.insteadOf` rewrites `git remote -v`.
    if let Ok(out) = runner.run_read(
        &id.worktree_root,
        &["config", "--get-regexp", "^remote\\.[^.]+\\.url$"],
        untrusted,
        cancel,
    ) {
        for line in out.stdout_lossy().lines() {
            if let Some((key, url)) = line.split_once(' ') {
                if let Some(name) = key.strip_prefix("remote.").and_then(|s| s.strip_suffix(".url")) {
                    if !parsed.iter().any(|r| r.remote_name == name) {
                        if let Some(gh) = parse_github_repo(name, url.trim()) {
                            parsed.push(gh);
                        }
                    }
                }
            }
        }
    }

    if parsed.is_empty() {
        return Err(GitError::Validation {
            message: "请配置 GitHub 或 GitLab.com 远端仓库".into(),
        });
    }
    let upstream = parsed.iter().find(|r| r.remote_name == "upstream").cloned();
    let origin = parsed.iter().find(|r| r.remote_name == "origin").cloned();
    let target = upstream.clone().or_else(|| origin.clone()).unwrap_or_else(|| parsed[0].clone());
    let fork = match (&upstream, &origin) {
        (Some(up), Some(orig)) if !(up.owner.eq_ignore_ascii_case(&orig.owner) && up.repo.eq_ignore_ascii_case(&orig.repo)) => {
            Some(orig.clone())
        }
        _ => None,
    };
    let upstream_remote = upstream.map(|u| u.remote_name);
    Ok((target, fork, upstream_remote))
}

fn resolve_default_base_branch(
    runner: &GitRunner,
    id: &RepoIdentity,
    remote_name: &str,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> String {
    let head_sym = format!("refs/remotes/{remote_name}/HEAD");
    if let Ok(out) = runner.run_read(&id.worktree_root, &["symbolic-ref", "--short", &head_sym], untrusted, cancel) {
        let raw = out.stdout_lossy().trim().to_string();
        if let Some(branch) = raw.strip_prefix(&format!("{remote_name}/")).filter(|s| !s.is_empty()) {
            return branch.to_string();
        }
    }
    for candidate in ["main", "master"] {
        let full = format!("refs/remotes/{remote_name}/{candidate}");
        if runner
            .run_read(&id.worktree_root, &["rev-parse", "--verify", "--quiet", &full], untrusted, cancel)
            .is_ok()
        {
            return candidate.into();
        }
    }
    "main".into()
}

pub fn inspect_fork_workflow(
    runner: &GitRunner,
    id: &RepoIdentity,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<ForkWorkflowStatus> {
    let (target_repo, fork_repo, upstream_remote) = detect_review_remotes(runner, id, untrusted, cancel)?;
    let is_fork_workflow = fork_repo.is_some();

    let status = read_status(runner, id, untrusted, cancel)?;
    let working_tree_dirty = status.entries.iter().any(|e| !e.is_ignored);
    let default_base_branch = resolve_default_base_branch(runner, id, &target_repo.remote_name, untrusted, cancel);
    let base_ref = format!("{}/{}", target_repo.remote_name, default_base_branch);
    let full_base_ref = format!("refs/remotes/{base_ref}");
    let has_base_ref = runner
        .run_read(
            &id.worktree_root,
            &["rev-parse", "--verify", "--quiet", &full_base_ref],
            untrusted,
            cancel,
        )
        .is_ok();

    let mut ahead_of_base = 0u32;
    let mut behind_base = 0u32;
    let mut branch_commits = Vec::new();
    if has_base_ref && !status.unborn {
        let range_triple = format!("{full_base_ref}...HEAD");
        if let Ok(out) = runner.run_read(
            &id.worktree_root,
            &["rev-list", "--left-right", "--count", &range_triple],
            untrusted,
            cancel,
        ) {
            let text = out.stdout_lossy();
            let mut nums = text.split_whitespace().filter_map(|s| s.parse::<u32>().ok());
            behind_base = nums.next().unwrap_or(0);
            ahead_of_base = nums.next().unwrap_or(0);
        }
        let range_double = format!("{full_base_ref}..HEAD");
        if let Ok(out) = runner.run_read(
            &id.worktree_root,
            &["log", "--format=%h%x09%s", "-n", "30", &range_double],
            untrusted,
            cancel,
        ) {
            for line in out.stdout_lossy().lines() {
                if let Some((oid, subj)) = line.split_once('\t') {
                    let s = subj.trim();
                    if !s.is_empty() {
                        branch_commits.push(BranchCommitSummary {
                            short_oid: oid.trim().to_string(),
                            subject: s.to_string(),
                        });
                    }
                }
            }
        }
    }

    let head_remote = fork_repo
        .as_ref()
        .map_or(target_repo.remote_name.as_str(), |f| f.remote_name.as_str());
    let head_pushed_to_origin = if !status.detached && !status.unborn {
        if let Some(ref head_oid) = status.branch_oid {
            let remote_head_ref = format!("refs/remotes/{head_remote}/{}", status.branch_head);
            runner
                .run_read(
                    &id.worktree_root,
                    &["rev-parse", "--verify", "--quiet", &remote_head_ref],
                    untrusted,
                    cancel,
                )
                .is_ok_and(|o| o.stdout_lossy().trim() == head_oid)
        } else {
            false
        }
    } else {
        false
    };

    let is_default_branch = !status.detached && status.branch_head == default_base_branch;
    Ok(ForkWorkflowStatus {
        target_repo,
        fork_repo,
        is_fork_workflow,
        current_branch: status.branch_head,
        detached: status.detached,
        is_default_branch,
        upstream_remote,
        default_base_branch,
        base_ref,
        ahead_of_base,
        behind_base,
        head_pushed_to_origin,
        working_tree_dirty,
        branch_commits,
    })
}

pub fn sync_branch_with_upstream(
    runner: &GitRunner,
    id: &RepoIdentity,
    mode: &str,
    trusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<String> {
    require_trusted(trusted)?;
    let ongoing = detect_ongoing_op(&id.git_dir);
    if ongoing != OngoingGitOp::None {
        return Err(GitError::OngoingOperation {
            operation: ongoing.as_label().into(),
        });
    }
    let status = read_status(runner, id, false, cancel)?;
    if status.entries.iter().any(|e| !e.is_untracked && !e.is_ignored) {
        return Err(GitError::Validation {
            message: "工作区存在未提交的已跟踪修改，请先提交、储藏或搁置后再同步上游分支".into(),
        });
    }
    if status.detached || status.unborn {
        return Err(GitError::Validation {
            message: "当前处于分离 HEAD 或空仓库状态，无法同步上游分支".into(),
        });
    }

    let clean_mode = mode.trim().to_ascii_lowercase();
    if clean_mode != "ff" && clean_mode != "rebase" {
        return Err(GitError::Validation {
            message: format!("不支持的同步模式：`{mode}`（仅支持 ff 或 rebase）"),
        });
    }

    let (target_repo, _, _) = detect_review_remotes(runner, id, false, cancel)?;
    fetch_remote(runner, id, Some(&target_repo.remote_name), true, cancel)?;

    let default_base = resolve_default_base_branch(runner, id, &target_repo.remote_name, false, cancel);
    let base_ref = format!("{}/{default_base}", target_repo.remote_name);
    let full_base_ref = format!("refs/remotes/{base_ref}");
    if runner
        .run_read(
            &id.worktree_root,
            &["rev-parse", "--verify", "--quiet", &full_base_ref],
            false,
            cancel,
        )
        .is_err()
    {
        return Err(GitError::Validation {
            message: format!("未找到远端基础分支 {base_ref}"),
        });
    }

    match clean_mode.as_str() {
        "ff" => match runner.run_write(
            Some(&id.worktree_root),
            &["merge", "--ff-only", "--", &full_base_ref],
            None,
            None,
            cancel,
        ) {
            Ok(_) => Ok(format!("已快进同步到最新 {base_ref}")),
            Err(GitError::CommandFailed { message, .. }) => {
                let low = message.to_ascii_lowercase();
                if low.contains("not possible to fast-forward") || low.contains("diverg") {
                    Err(GitError::NonFastForward { message })
                } else {
                    Err(GitError::CommandFailed {
                        command: "merge".into(),
                        exit_code: None,
                        message: redact_secrets(&message),
                    })
                }
            }
            Err(e) => Err(e),
        },
        "rebase" => match runner.run_write(Some(&id.worktree_root), &["rebase", "--", &full_base_ref], None, None, cancel) {
            Ok(_) => Ok(format!("已基于最新 {base_ref} 完成变基同步")),
            Err(GitError::CommandFailed { message, exit_code, .. }) => {
                if detect_ongoing_op(&id.git_dir) == OngoingGitOp::Rebase {
                    return Err(GitError::OngoingOperation {
                        operation: "rebase".into(),
                    });
                }
                Err(GitError::CommandFailed {
                    command: "rebase".into(),
                    exit_code,
                    message: redact_secrets(&message),
                })
            }
            Err(e) => Err(e),
        },
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::{init_repository, resolve_identity};
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn parses_github_https_and_ssh_remotes() {
        assert_eq!(
            parse_github_repo("upstream", "https://github.com/torvalds/linux.git"),
            Some(GitHubRepoRef {
                host: "github.com".into(),
                owner: "torvalds".into(),
                repo: "linux".into(),
                remote_name: "upstream".into(),
            })
        );
        assert_eq!(
            parse_github_repo("origin", "git@github.com:octocat/hello-world.git"),
            Some(GitHubRepoRef {
                host: "github.com".into(),
                owner: "octocat".into(),
                repo: "hello-world".into(),
                remote_name: "origin".into(),
            })
        );
        assert_eq!(parse_github_repo("origin", "https://gitlab.com/a/b.git"), None);
        assert_eq!(parse_github_repo("origin", "https://github.com/only-owner"), None);
    }

    #[test]
    fn inspects_fork_workflow_and_rebases_onto_upstream_main() {
        let temp = tempdir().unwrap();
        let runner = GitRunner::new();
        let upstream_bare = temp.path().join("upstream.git");
        let fork_bare = temp.path().join("fork.git");
        let seed_dir = temp.path().join("seed");
        let work_dir = temp.path().join("work");

        runner
            .run_write(
                None,
                &["init", "--bare", "--initial-branch=main", upstream_bare.to_str().unwrap()],
                None,
                None,
                None,
            )
            .unwrap();
        runner
            .run_write(
                None,
                &["init", "--bare", "--initial-branch=main", fork_bare.to_str().unwrap()],
                None,
                None,
                None,
            )
            .unwrap();

        init_repository(&runner, &seed_dir).unwrap();
        runner.write(&seed_dir, &["config", "user.name", "Test"]).unwrap();
        runner.write(&seed_dir, &["config", "user.email", "test@example.com"]).unwrap();
        runner.write(&seed_dir, &["checkout", "-B", "main"]).unwrap();
        fs::write(seed_dir.join("README.md"), "base\n").unwrap();
        runner.write(&seed_dir, &["add", "README.md"]).unwrap();
        runner.write(&seed_dir, &["commit", "-m", "chore: initial"]).unwrap();
        runner
            .write(&seed_dir, &["remote", "add", "upstream", upstream_bare.to_str().unwrap()])
            .unwrap();
        runner.write(&seed_dir, &["push", "-u", "upstream", "main"]).unwrap();
        runner
            .write(&seed_dir, &["remote", "add", "fork", fork_bare.to_str().unwrap()])
            .unwrap();
        runner.write(&seed_dir, &["push", "-u", "fork", "main"]).unwrap();

        // Clone fork into work_dir, switch origin/upstream to GitHub URLs with local url.<path>.insteadOf!
        runner
            .run_write(
                None,
                &["clone", fork_bare.to_str().unwrap(), work_dir.to_str().unwrap()],
                None,
                None,
                None,
            )
            .unwrap();
        let work_id = resolve_identity(&runner, &work_dir, false).unwrap();
        runner.write(&work_dir, &["config", "user.name", "ForkUser"]).unwrap();
        runner.write(&work_dir, &["config", "user.email", "fork@example.com"]).unwrap();
        // Map GitHub HTTPS URLs locally to bare dirs so Git fetch uses the temp repos cleanly.
        let up_url = format!("file:///{}", upstream_bare.to_string_lossy().replace('\\', "/"));
        let fork_url = format!("file:///{}", fork_bare.to_string_lossy().replace('\\', "/"));
        runner
            .write(
                &work_dir,
                &["config", &format!("url.{up_url}.insteadOf"), "https://github.com/org/app.git"],
            )
            .unwrap();
        runner
            .write(
                &work_dir,
                &["config", &format!("url.{fork_url}.insteadOf"), "https://github.com/me/app.git"],
            )
            .unwrap();
        runner
            .write(&work_dir, &["remote", "set-url", "origin", "https://github.com/me/app.git"])
            .unwrap();
        runner
            .write(&work_dir, &["remote", "add", "upstream", "https://github.com/org/app.git"])
            .unwrap();
        runner.write(&work_dir, &["fetch", "upstream"]).unwrap();

        // Feature commit on branch feat/pr-flow
        runner.write(&work_dir, &["checkout", "-b", "feat/pr-flow"]).unwrap();
        fs::write(work_dir.join("feat.txt"), "feature work\n").unwrap();
        runner.write(&work_dir, &["add", "feat.txt"]).unwrap();
        runner.write(&work_dir, &["commit", "-m", "feat: add pr flow"]).unwrap();

        // Advance upstream/main in seed_dir
        fs::write(seed_dir.join("UPSTREAM.md"), "new upstream commit\n").unwrap();
        runner.write(&seed_dir, &["add", "UPSTREAM.md"]).unwrap();
        runner.write(&seed_dir, &["commit", "-m", "fix: upstream update"]).unwrap();
        runner.write(&seed_dir, &["push", "upstream", "main"]).unwrap();

        // Fetch upstream in work_dir so behind_base == 1
        runner.write(&work_dir, &["fetch", "upstream"]).unwrap();
        let status = inspect_fork_workflow(&runner, &work_id, false, None).unwrap();
        assert!(status.is_fork_workflow);
        assert_eq!(status.target_repo.owner, "org");
        assert_eq!(status.fork_repo.as_ref().map(|f| f.owner.as_str()), Some("me"));
        assert_eq!(status.base_ref, "upstream/main");
        assert_eq!(status.ahead_of_base, 1);
        assert_eq!(status.behind_base, 1);
        assert_eq!(status.branch_commits.len(), 1);
        assert_eq!(status.branch_commits[0].subject, "feat: add pr flow");

        // Rebase onto upstream/main
        let summary = sync_branch_with_upstream(&runner, &work_id, "rebase", true, None).unwrap();
        assert!(summary.contains("upstream/main"));
        let after = inspect_fork_workflow(&runner, &work_id, false, None).unwrap();
        assert_eq!(after.ahead_of_base, 1);
        assert_eq!(after.behind_base, 0);
    }
}
