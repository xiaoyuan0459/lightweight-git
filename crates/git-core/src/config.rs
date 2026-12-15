use crate::diff::MAX_DIFF_BYTES;
use crate::error::{GitError, GitResult};
use crate::fingerprint::read_head_oid;
use crate::identity::RepoIdentity;
use crate::process::{require_trusted, GitRunner};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpgConfig {
    pub commit_gpg_sign: bool,
    pub signing_key: String,
    pub gpg_format: String,
    pub gpg_program: String,
    pub gpg_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteReviewUrl {
    pub provider: String,
    pub repo_url: String,
    pub compare_url: String,
}

pub fn read_gpg_config(runner: &GitRunner, identity: &RepoIdentity, untrusted: bool) -> GitResult<GpgConfig> {
    // Batch all 4 config reads into 1 Git spawn instead of 4.
    let mut kv: HashMap<String, String> = HashMap::new();
    if let Ok(out) = runner.run_read(
        &identity.worktree_root,
        &[
            "config",
            "--get-regexp",
            "^(commit\\.gpgsign|user\\.signingkey|gpg\\.format|gpg\\.program)$",
        ],
        untrusted,
        None,
    ) {
        for line in out.stdout_lossy().lines() {
            if let Some((k, v)) = line.split_once(' ') {
                kv.insert(k.to_ascii_lowercase(), v.trim().to_string());
            }
        }
    }

    let commit_gpg_sign = kv
        .get("commit.gpgsign")
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on"));
    let signing_key = kv.remove("user.signingkey").unwrap_or_default();
    let gpg_format = kv
        .remove("gpg.format")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "openpgp".into());
    let gpg_program = kv.remove("gpg.program").unwrap_or_default();

    // SECURITY INVARIANT: Never execute a repo-configured `gpg.program` binary when `untrusted == true`!
    let gpg_available = if untrusted && !gpg_program.trim().is_empty() {
        false
    } else if gpg_format.eq_ignore_ascii_case("ssh") {
        probe_binary("ssh-keygen", "-V")
    } else {
        let bin = if gpg_program.trim().is_empty() { "gpg" } else { gpg_program.trim() };
        probe_binary(bin, "--version")
    };

    Ok(GpgConfig {
        commit_gpg_sign,
        signing_key,
        gpg_format,
        gpg_program,
        gpg_available,
    })
}

fn probe_binary(bin: &str, flag: &str) -> bool {
    let mut cmd = Command::new(bin);
    cmd.arg(flag);
    #[cfg(windows)]
    cmd.creation_flags(crate::process::CREATE_NO_WINDOW);
    cmd.output().map(|o| o.status.success() || bin == "ssh-keygen").unwrap_or(false)
}

pub fn write_gpg_config(runner: &GitRunner, identity: &RepoIdentity, cfg: &GpgConfig, trusted: bool) -> GitResult<()> {
    require_trusted(trusted)?;
    let set_or_unset = |key: &str, val: &str| -> GitResult<()> {
        let trimmed = val.trim();
        if trimmed.is_empty() {
            let _ = runner.write(&identity.worktree_root, &["config", "--local", "--unset-all", "--", key]);
        } else {
            runner.write(&identity.worktree_root, &["config", "--local", "--", key, trimmed])?;
        }
        Ok(())
    };
    runner.write(
        &identity.worktree_root,
        &[
            "config",
            "--local",
            "--",
            "commit.gpgsign",
            if cfg.commit_gpg_sign { "true" } else { "false" },
        ],
    )?;
    set_or_unset("user.signingkey", &cfg.signing_key)?;
    set_or_unset(
        "gpg.format",
        if cfg.gpg_format.trim().is_empty() {
            "openpgp"
        } else {
            cfg.gpg_format.trim()
        },
    )?;
    set_or_unset("gpg.program", &cfg.gpg_program)?;
    Ok(())
}

fn percent_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn build_remote_review_url(remote_url: &str, branch: &str) -> Option<RemoteReviewUrl> {
    let raw = remote_url.trim();
    if raw.is_empty() {
        return None;
    }

    let (host, repo_path) = if let Some(rest) = ["https://", "http://", "ssh://"].iter().find_map(|p| raw.strip_prefix(p)) {
        let (authority, path) = rest.split_once('/')?;
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, after)| after);
        (host_port.split(':').next()?.to_string(), path.to_string())
    } else if let Some((left, right)) = raw.split_once(':') {
        // Reject Windows drive paths like `C:\repo` or `C:/repo`.
        if left.len() <= 1 || right.starts_with('\\') {
            return None;
        }
        let host = left.rsplit_once('@').map_or(left, |(_, after)| after);
        (host.to_string(), right.to_string())
    } else {
        return None;
    };

    let trimmed_path = repo_path.trim_start_matches('/').trim_end_matches('/');
    let clean_path = trimmed_path.strip_suffix(".git").unwrap_or(trimmed_path);
    if host.is_empty() || clean_path.is_empty() || host.chars().any(char::is_whitespace) {
        return None;
    }

    let repo_url = format!("https://{host}/{clean_path}");
    let encoded_branch = percent_encode_component(branch.trim());
    let host_lower = host.to_ascii_lowercase();

    let (provider, compare_url) = if host_lower == "github.com" || host_lower.ends_with(".github.com") {
        ("github", format!("{repo_url}/compare/{encoded_branch}?expand=1"))
    } else if host_lower == "gitlab.com" || host_lower.ends_with(".gitlab.com") || host_lower.starts_with("gitlab.") {
        (
            "gitlab",
            format!("{repo_url}/-/merge_requests/new?merge_request%5Bsource_branch%5D={encoded_branch}"),
        )
    } else if host_lower == "gitee.com" {
        ("gitee", format!("{repo_url}/pull/new/{encoded_branch}"))
    } else if host_lower == "bitbucket.org" {
        ("bitbucket", format!("{repo_url}/pull-requests/new?source={encoded_branch}"))
    } else {
        ("generic", repo_url.clone())
    };

    Some(RemoteReviewUrl {
        provider: provider.into(),
        repo_url,
        compare_url,
    })
}

pub fn create_patch(runner: &GitRunner, identity: &RepoIdentity, paths: &[String], untrusted: bool) -> GitResult<String> {
    let mut args = vec!["diff", "--no-color", "--no-ext-diff", "--no-textconv"];
    if read_head_oid(runner, identity)?.is_some() {
        args.push("HEAD");
    }
    if !paths.is_empty() {
        args.push("--");
        args.extend(paths.iter().map(String::as_str));
    }
    let (out, capped) = runner.run_read_capped(&identity.worktree_root, &args, (MAX_DIFF_BYTES * 2) as usize, untrusted, None)?;
    if capped {
        return Err(GitError::LargeOrTruncatedDiff {
            size_bytes: MAX_DIFF_BYTES * 2 + 1,
            lines: 0,
        });
    }
    let patch = out.stdout_lossy();
    if patch.trim().is_empty() {
        return Err(GitError::Validation {
            message: "所选范围没有可导出的文本补丁（提示：未跟踪文件请先使用意图跟踪 add -N）".into(),
        });
    }
    Ok(patch)
}

pub fn apply_patch_text(
    runner: &GitRunner,
    identity: &RepoIdentity,
    patch_text: &str,
    three_way: bool,
    trusted: bool,
) -> GitResult<String> {
    require_trusted(trusted)?;
    if patch_text.trim().is_empty() {
        return Err(GitError::Validation {
            message: "补丁内容不能为空".into(),
        });
    }
    if patch_text.len() as u64 > MAX_DIFF_BYTES * 2 {
        return Err(GitError::LargeOrTruncatedDiff {
            size_bytes: patch_text.len() as u64,
            lines: 0,
        });
    }
    let args: &[&str] = if three_way { &["apply", "--3way", "-"] } else { &["apply", "-"] };
    let out = runner.run_write(Some(&identity.worktree_root), args, None, Some(patch_text.as_bytes()), None)?;
    let msg = out.stdout_lossy().trim().to_string();
    Ok(if msg.is_empty() {
        "补丁已成功应用到工作区".into()
    } else {
        msg
    })
}
