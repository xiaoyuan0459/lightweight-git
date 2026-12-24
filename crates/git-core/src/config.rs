use crate::diff::MAX_DIFF_BYTES;
use crate::error::{redact_secrets, GitError, GitResult};
use crate::fingerprint::read_head_oid;
use crate::identity::RepoIdentity;
use crate::process::{
    normalize_authority_host, normalize_cred_path, require_trusted, validate_credential_field, validate_ref_arg, CancelToken, GitRunner,
};
use crate::refs::{list_remotes, pick_default_remote};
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RepoUserIdentityConfig {
    pub local_name: Option<String>,
    pub local_email: Option<String>,
    pub global_name: Option<String>,
    pub global_email: Option<String>,
    pub effective_name: Option<String>,
    pub effective_email: Option<String>,
    pub name_source: String,
    pub email_source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateRepoUserIdentityInput {
    pub name: String,
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteReviewUrl {
    pub provider: String,
    pub repo_url: String,
    pub compare_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoCredentialConfig {
    pub remote_name: Option<String>,
    pub remote_url: Option<String>,
    pub protocol: String,
    pub host: String,
    pub repo_path: Option<String>,
    pub use_http_path_local: Option<bool>,
    pub use_http_path_effective: bool,
    pub credential_helpers: Vec<String>,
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

fn read_user_kv(runner: &GitRunner, identity: &RepoIdentity, scope_flag: Option<&str>, untrusted: bool) -> HashMap<String, String> {
    let mut args = vec!["config"];
    if let Some(flag) = scope_flag {
        args.push(flag);
    }
    args.extend(["--get-regexp", "^user\\.(name|email)$"]);
    let mut kv = HashMap::new();
    if let Ok(out) = runner.run_read(&identity.worktree_root, &args, untrusted, None) {
        for line in out.stdout_lossy().lines() {
            if let Some((k, v)) = line.split_once(' ') {
                let val = v.trim();
                if !val.is_empty() {
                    kv.insert(k.to_ascii_lowercase(), val.to_string());
                }
            }
        }
    }
    kv
}

fn resolve_identity_source(local: Option<&str>, global: Option<&str>, effective: Option<&str>) -> String {
    if local.is_some() {
        "local".into()
    } else if let Some(eff) = effective {
        if global == Some(eff) {
            "global".into()
        } else {
            "inherited".into()
        }
    } else {
        "unset".into()
    }
}

fn validate_identity_field(value: &str, label: &str, disallow_whitespace: bool) -> GitResult<()> {
    if value.bytes().any(|b| b < 0x20 || b == 0x7f) || value.contains('<') || value.contains('>') {
        return Err(GitError::Validation {
            message: format!("{label} 不能包含控制字符或尖括号 (< / >)"),
        });
    }
    if disallow_whitespace && value.chars().any(char::is_whitespace) {
        return Err(GitError::Validation {
            message: format!("{label} 不能包含空白字符"),
        });
    }
    Ok(())
}

pub fn read_repo_user_identity(runner: &GitRunner, identity: &RepoIdentity, untrusted: bool) -> GitResult<RepoUserIdentityConfig> {
    let mut local = read_user_kv(runner, identity, Some("--local"), untrusted);
    let mut global = read_user_kv(runner, identity, Some("--global"), untrusted);
    let mut effective = read_user_kv(runner, identity, None, untrusted);

    let local_name = local.remove("user.name");
    let local_email = local.remove("user.email");
    let global_name = global.remove("user.name");
    let global_email = global.remove("user.email");
    let effective_name = effective.remove("user.name");
    let effective_email = effective.remove("user.email");

    let name_source = resolve_identity_source(local_name.as_deref(), global_name.as_deref(), effective_name.as_deref());
    let email_source = resolve_identity_source(local_email.as_deref(), global_email.as_deref(), effective_email.as_deref());

    Ok(RepoUserIdentityConfig {
        local_name,
        local_email,
        global_name,
        global_email,
        effective_name,
        effective_email,
        name_source,
        email_source,
    })
}

pub fn write_repo_user_identity(
    runner: &GitRunner,
    identity: &RepoIdentity,
    input: &UpdateRepoUserIdentityInput,
    trusted: bool,
) -> GitResult<RepoUserIdentityConfig> {
    require_trusted(trusted)?;
    let name = input.name.trim();
    let email = input.email.trim();
    if !name.is_empty() {
        validate_identity_field(name, "提交用户名 (user.name)", false)?;
    }
    if !email.is_empty() {
        validate_identity_field(email, "提交邮箱 (user.email)", true)?;
    }

    let set_or_unset = |key: &str, val: &str| -> GitResult<()> {
        if val.is_empty() {
            match runner.write(&identity.worktree_root, &["config", "--local", "--unset-all", "--", key]) {
                Ok(_) => Ok(()),
                Err(GitError::CommandFailed { exit_code: Some(5), .. }) => Ok(()),
                Err(e) => Err(e),
            }
        } else {
            runner.write(&identity.worktree_root, &["config", "--local", "--", key, val])?;
            Ok(())
        }
    };

    set_or_unset("user.name", name)?;
    set_or_unset("user.email", email)?;
    read_repo_user_identity(runner, identity, false)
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
            message: "所选范围没有可导出的文本补丁（提示：未跟踪文件请先使用「标记为待跟踪 add -N」）".into(),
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

/// Parses a remote URL into `(protocol, host, repo_path)`.
pub fn parse_remote_target(remote_url: &str) -> Option<(String, String, Option<String>)> {
    let raw = remote_url.trim();
    if raw.is_empty() {
        return None;
    }
    for scheme in ["https://", "http://", "ssh://"] {
        if raw.get(..scheme.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(scheme)) {
            let rest = &raw[scheme.len()..];
            let (authority, path_opt) = match rest.split_once('/') {
                Some((a, p)) => (a, normalize_cred_path(Some(p))),
                None => (rest, None),
            };
            let proto = scheme.trim_end_matches("://");
            let host = normalize_authority_host(proto, authority)?;
            return Some((proto.to_string(), host, path_opt));
        }
    }
    if let Some((left, right)) = raw.split_once(':') {
        // Reject Windows drive paths like `C:\repo` or `C:/repo`.
        if left.len() <= 1 || right.starts_with('\\') {
            return None;
        }
        let host = left
            .rsplit('@')
            .next()
            .unwrap_or(left)
            .trim()
            .trim_end_matches('.')
            .to_ascii_lowercase();
        if host.is_empty() || host.chars().any(char::is_whitespace) {
            return None;
        }
        return Some(("ssh".into(), host, normalize_cred_path(Some(right))));
    }
    None
}

fn validate_use_http_path_target(protocol: &str, host: &str) -> GitResult<(String, String)> {
    let proto = protocol.trim().to_ascii_lowercase();
    if proto != "https" && proto != "http" {
        return Err(GitError::Validation {
            message: format!("useHttpPath 仅支持 http/https 协议，当前为 `{protocol}`"),
        });
    }
    let clean_host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    validate_credential_field(&clean_host, "主机")?;
    if clean_host.is_empty() || clean_host.starts_with('-') || clean_host.chars().any(char::is_whitespace) || clean_host.contains('/') {
        return Err(GitError::Validation {
            message: format!("无效的远端主机名：`{host}`"),
        });
    }
    Ok((proto, clean_host))
}

pub fn read_repo_credential_config(runner: &GitRunner, identity: &RepoIdentity, untrusted: bool) -> GitResult<RepoCredentialConfig> {
    let remotes = list_remotes(runner, identity, untrusted, None)?;
    let default_name = pick_default_remote(&remotes).or_else(|| remotes.first().map(|r| r.name.clone()));
    let active_remote = default_name
        .as_deref()
        .and_then(|n| remotes.iter().find(|r| r.name == n))
        .or_else(|| remotes.first());
    let raw_url = active_remote.and_then(|r| r.fetch_url.clone().or_else(|| r.push_url.clone()));
    let remote_url = raw_url.as_deref().map(redact_secrets);

    let (protocol, host, repo_path) = raw_url
        .as_deref()
        .and_then(parse_remote_target)
        .unwrap_or_else(|| ("https".into(), "github.com".into(), None));

    let cfg_proto = if protocol == "http" { "http" } else { "https" };
    let key = format!("credential.{cfg_proto}://{host}.useHttpPath");

    let parse_bool = |res: GitResult<crate::process::GitOutput>| -> Option<bool> {
        res.ok().and_then(|o| match o.stdout_lossy().trim().to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        })
    };

    let use_http_path_local = parse_bool(runner.run_read(
        &identity.worktree_root,
        &["config", "--local", "--bool", "--get", &key],
        untrusted,
        None,
    ));
    let use_http_path_effective =
        parse_bool(runner.run_read(&identity.worktree_root, &["config", "--bool", "--get", &key], untrusted, None)).unwrap_or(false);

    let credential_helpers = runner
        .run_read(
            &identity.worktree_root,
            &["config", "--get-all", "credential.helper"],
            untrusted,
            None,
        )
        .map(|o| {
            o.stdout_lossy()
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();

    Ok(RepoCredentialConfig {
        remote_name: default_name,
        remote_url,
        protocol,
        host,
        repo_path,
        use_http_path_local,
        use_http_path_effective,
        credential_helpers,
    })
}

pub fn set_repo_use_http_path(
    runner: &GitRunner,
    identity: &RepoIdentity,
    protocol: &str,
    host: &str,
    enabled: bool,
    trusted: bool,
) -> GitResult<()> {
    require_trusted(trusted)?;
    let (proto, clean_host) = validate_use_http_path_target(protocol, host)?;
    let key = format!("credential.{proto}://{clean_host}.useHttpPath");
    let val = if enabled { "true" } else { "false" };
    runner.write(&identity.worktree_root, &["config", "--local", "--", &key, val])?;
    Ok(())
}

pub fn unset_repo_use_http_path(runner: &GitRunner, identity: &RepoIdentity, protocol: &str, host: &str, trusted: bool) -> GitResult<()> {
    require_trusted(trusted)?;
    let (proto, clean_host) = validate_use_http_path_target(protocol, host)?;
    let key = format!("credential.{proto}://{clean_host}.useHttpPath");
    match runner.write(&identity.worktree_root, &["config", "--local", "--unset-all", "--", &key]) {
        Ok(_) => Ok(()),
        // Git exits with code 5 when `--unset-all` matches no entries.
        Err(GitError::CommandFailed { exit_code: Some(5), .. }) => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn test_remote_auth(
    runner: &GitRunner,
    identity: &RepoIdentity,
    remote_opt: Option<&str>,
    trusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<String> {
    require_trusted(trusted)?;
    let remotes = list_remotes(runner, identity, false, cancel)?;
    if remotes.is_empty() {
        return Err(GitError::Validation {
            message: "当前仓库尚未配置远端".into(),
        });
    }
    let target = match remote_opt.map(str::trim).filter(|s| !s.is_empty()) {
        Some(x) => validate_ref_arg(x, "Remote name")?.to_string(),
        None => pick_default_remote(&remotes).unwrap_or_else(|| remotes[0].name.clone()),
    };
    let out = runner.run_write(
        Some(&identity.worktree_root),
        &["ls-remote", "--heads", "--", &target],
        None,
        None,
        cancel,
    )?;
    let count = out.stdout_lossy().lines().filter(|l| !l.trim().is_empty()).count();
    Ok(format!("远端 {target} 认证通过（检测到 {count} 个远端分支）"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::init_repository;
    use tempfile::tempdir;

    #[test]
    fn parses_remote_targets_and_rejects_windows_drives() {
        assert_eq!(
            parse_remote_target("https://user:secret@github.com/Org/Repo.git"),
            Some(("https".into(), "github.com".into(), Some("Org/Repo.git".into())))
        );
        assert_eq!(
            parse_remote_target("http://192.168.1.10:8080/team/app.git"),
            Some(("http".into(), "192.168.1.10:8080".into(), Some("team/app.git".into())))
        );
        assert_eq!(
            parse_remote_target("https://github.com:443/org/repo.git"),
            Some(("https".into(), "github.com".into(), Some("org/repo.git".into())))
        );
        assert_eq!(
            parse_remote_target("http://192.168.1.10:80/org/repo.git"),
            Some(("http".into(), "192.168.1.10".into(), Some("org/repo.git".into())))
        );
        assert_eq!(
            parse_remote_target("git@github.com:owner/my-repo.git"),
            Some(("ssh".into(), "github.com".into(), Some("owner/my-repo.git".into())))
        );
        assert_eq!(parse_remote_target(r"C:\repo\demo"), None);
    }

    #[test]
    fn reads_and_updates_local_use_http_path_only_in_repo_config() {
        let dir = tempdir().expect("tempdir");
        let runner = GitRunner::new();
        init_repository(&runner, dir.path()).expect("init repo");
        let id = crate::identity::resolve_identity(&runner, dir.path(), false).expect("identity");
        runner
            .write(
                &id.worktree_root,
                &["remote", "add", "origin", "https://github.com/acme/widget.git"],
            )
            .expect("add remote");

        set_repo_use_http_path(&runner, &id, "https", "github.com", true, true).expect("set true");
        let cfg = read_repo_credential_config(&runner, &id, false).expect("read cfg");
        assert_eq!(cfg.remote_name.as_deref(), Some("origin"));
        assert_eq!(cfg.protocol, "https");
        assert_eq!(cfg.host, "github.com");
        assert_eq!(cfg.repo_path.as_deref(), Some("acme/widget.git"));
        assert_eq!(cfg.use_http_path_local, Some(true));
        assert!(cfg.use_http_path_effective);

        set_repo_use_http_path(&runner, &id, "https", "github.com", false, true).expect("set false");
        let cfg2 = read_repo_credential_config(&runner, &id, false).expect("read cfg2");
        assert_eq!(cfg2.use_http_path_local, Some(false));

        unset_repo_use_http_path(&runner, &id, "https", "github.com", true).expect("unset");
        let cfg3 = read_repo_credential_config(&runner, &id, false).expect("read cfg3");
        assert_eq!(cfg3.use_http_path_local, None);
    }

    #[test]
    fn reads_writes_and_unsets_repo_user_identity() {
        let dir = tempdir().expect("tempdir");
        let global_cfg = dir.path().join("global.gitconfig");
        std::fs::write(&global_cfg, "[user]\n\tname = Global Alice\n\temail = alice@global.example\n").expect("write global cfg");
        let runner = GitRunner::with_env(crate::process::GitEnvConfig {
            extra_env: vec![
                ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
                ("GIT_CONFIG_GLOBAL".into(), global_cfg.display().to_string()),
            ],
            remove_env: Vec::new(),
        });
        init_repository(&runner, dir.path()).expect("init repo");
        let id = crate::identity::resolve_identity(&runner, dir.path(), false).expect("identity");

        let initial = read_repo_user_identity(&runner, &id, false).expect("read initial");
        assert_eq!(initial.local_name, None);
        assert_eq!(initial.local_email, None);
        assert_eq!(initial.global_name.as_deref(), Some("Global Alice"));
        assert_eq!(initial.global_email.as_deref(), Some("alice@global.example"));
        assert_eq!(initial.effective_name.as_deref(), Some("Global Alice"));
        assert_eq!(initial.effective_email.as_deref(), Some("alice@global.example"));
        assert_eq!(initial.name_source, "global");
        assert_eq!(initial.email_source, "global");

        // Untrusted repositories must block writes and reject invalid characters.
        let untrusted_err = write_repo_user_identity(
            &runner,
            &id,
            &UpdateRepoUserIdentityInput {
                name: "Local Bob".into(),
                email: "bob@local.example".into(),
            },
            false,
        )
        .unwrap_err();
        assert!(matches!(untrusted_err, GitError::UntrustedRepo));

        let bad_email = write_repo_user_identity(
            &runner,
            &id,
            &UpdateRepoUserIdentityInput {
                name: "Local Bob".into(),
                email: "bob @bad".into(),
            },
            true,
        )
        .unwrap_err();
        assert!(matches!(bad_email, GitError::Validation { .. }));

        let bad_name = write_repo_user_identity(
            &runner,
            &id,
            &UpdateRepoUserIdentityInput {
                name: "Bob <evil>".into(),
                email: "bob@local.example".into(),
            },
            true,
        )
        .unwrap_err();
        assert!(matches!(bad_name, GitError::Validation { .. }));

        let updated = write_repo_user_identity(
            &runner,
            &id,
            &UpdateRepoUserIdentityInput {
                name: "Local Bob".into(),
                email: "bob@local.example".into(),
            },
            true,
        )
        .expect("write local identity");
        assert_eq!(updated.local_name.as_deref(), Some("Local Bob"));
        assert_eq!(updated.local_email.as_deref(), Some("bob@local.example"));
        assert_eq!(updated.effective_name.as_deref(), Some("Local Bob"));
        assert_eq!(updated.effective_email.as_deref(), Some("bob@local.example"));
        assert_eq!(updated.name_source, "local");
        assert_eq!(updated.email_source, "local");

        // Clearing local overrides falls back to global.
        let cleared = write_repo_user_identity(
            &runner,
            &id,
            &UpdateRepoUserIdentityInput {
                name: String::new(),
                email: String::new(),
            },
            true,
        )
        .expect("clear local identity");
        assert_eq!(cleared.local_name, None);
        assert_eq!(cleared.local_email, None);
        assert_eq!(cleared.effective_name.as_deref(), Some("Global Alice"));
        assert_eq!(cleared.name_source, "global");
    }
}
