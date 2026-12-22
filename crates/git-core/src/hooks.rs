use crate::error::{GitError, GitResult};
use crate::identity::RepoIdentity;
use crate::process::{normalize_path_key, require_trusted, strip_unc_prefix, GitRunner};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::path::{Component, Path, PathBuf};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

pub const MAX_HOOK_BYTES: usize = 512 * 1024;

pub const STANDARD_HOOKS: &[(&str, &str)] = &[
    ("pre-commit", "commit"),
    ("prepare-commit-msg", "commit"),
    ("commit-msg", "commit"),
    ("post-commit", "commit"),
    ("pre-merge-commit", "commit"),
    ("pre-push", "push"),
    ("pre-rebase", "workflow"),
    ("post-checkout", "workflow"),
    ("post-merge", "workflow"),
    ("post-rewrite", "workflow"),
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitHookSummary {
    pub name: String,
    pub category: String,
    pub exists: bool,
    pub enabled: bool,
    pub has_sample: bool,
    pub is_standard: bool,
    pub size_bytes: u64,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RepoHooksOverview {
    pub local_hooks_path: Option<String>,
    pub global_hooks_path: Option<String>,
    pub effective_hooks_path: Option<String>,
    pub hooks_path_source: String,
    pub resolved_hooks_dir: String,
    pub dir_exists: bool,
    pub inside_worktree: bool,
    pub external_untrusted_blocked: bool,
    pub trusted: bool,
    pub hooks: Vec<GitHookSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitHookDetail {
    pub name: String,
    pub exists: bool,
    pub enabled: bool,
    pub has_sample: bool,
    pub content: String,
    pub sample_content: Option<String>,
    pub path: String,
}

struct ResolvedHooksConfig {
    local_hooks_path: Option<String>,
    global_hooks_path: Option<String>,
    effective_hooks_path: Option<String>,
    hooks_path_source: String,
    resolved_dir: PathBuf,
    inside_worktree: bool,
    external_untrusted_blocked: bool,
}

pub fn validate_hook_name(raw: &str) -> GitResult<&str> {
    if raw.is_empty() || raw.len() > 64 || raw.starts_with('-') {
        return Err(GitError::Validation {
            message: format!("无效的 Git 钩子名称：`{raw}`"),
        });
    }
    if !raw.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
        return Err(GitError::Validation {
            message: format!("钩子名称仅允许 ASCII 字母、数字、连字符和下划线：`{raw}`"),
        });
    }
    Ok(raw)
}

pub fn validate_hooks_path_config(raw: &str) -> GitResult<()> {
    if raw.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(GitError::Validation {
            message: "core.hooksPath 不能包含换行符或控制字符".into(),
        });
    }
    Ok(())
}

fn read_single_config(runner: &GitRunner, identity: &RepoIdentity, args: &[&str], untrusted: bool) -> Option<String> {
    runner
        .run_read(&identity.worktree_root, args, untrusted, None)
        .ok()
        .map(|o| o.stdout_lossy().trim().to_string())
        .filter(|s| !s.is_empty())
}

fn expand_home_prefix(raw: &str) -> PathBuf {
    let rest_opt = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\"));
    if let Some(rest) = rest_opt {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
        if let Some(h) = home {
            return PathBuf::from(h).join(rest);
        }
    } else if raw == "~" {
        if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return PathBuf::from(h);
        }
    }
    PathBuf::from(raw)
}

fn canonicalize_or_normalize(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut cur = path;
    loop {
        if cur.exists() {
            let base = strip_unc_prefix(std::fs::canonicalize(cur).unwrap_or_else(|_| cur.to_path_buf()));
            let mut out = base;
            for seg in missing.into_iter().rev() {
                match seg {
                    Component::Normal(s) => out.push(s),
                    Component::CurDir => {}
                    Component::ParentDir => {
                        out.pop();
                    }
                    Component::RootDir | Component::Prefix(_) => {}
                }
            }
            return out;
        }
        let Some(name) = cur.file_name() else {
            break;
        };
        missing.push(Component::Normal(name));
        let Some(parent) = cur.parent() else {
            break;
        };
        cur = parent;
    }
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn is_path_within(candidate: &Path, base: &Path) -> bool {
    let cand_key = normalize_path_key(&canonicalize_or_normalize(candidate));
    let base_key = normalize_path_key(&canonicalize_or_normalize(base));
    cand_key == base_key || cand_key.starts_with(&format!("{base_key}/"))
}

fn resolve_hooks_config(runner: &GitRunner, identity: &RepoIdentity, untrusted: bool) -> ResolvedHooksConfig {
    let local_hooks_path = read_single_config(runner, identity, &["config", "--local", "--get", "core.hooksPath"], untrusted);
    let global_hooks_path = read_single_config(runner, identity, &["config", "--global", "--get", "core.hooksPath"], untrusted);
    let (effective_hooks_path, hooks_path_source) = if let Some(ref local) = local_hooks_path {
        (Some(local.clone()), "local".to_string())
    } else if let Some(ref global) = global_hooks_path {
        (Some(global.clone()), "global".to_string())
    } else if !untrusted {
        if let Some(inherited) = read_single_config(runner, identity, &["config", "--get", "core.hooksPath"], false) {
            (Some(inherited), "inherited".to_string())
        } else {
            (None, "default".to_string())
        }
    } else {
        (None, "default".to_string())
    };

    let raw_dir = if let Some(ref raw) = effective_hooks_path {
        let expanded = expand_home_prefix(raw);
        if expanded.is_absolute() {
            expanded
        } else {
            let base = if identity.is_bare {
                &identity.git_dir
            } else {
                &identity.worktree_root
            };
            base.join(expanded)
        }
    } else {
        identity.common_dir.join("hooks")
    };
    let resolved_dir = canonicalize_or_normalize(&raw_dir);
    let inside_worktree = !identity.is_bare && is_path_within(&resolved_dir, &identity.worktree_root);
    let inside_repo_or_git =
        inside_worktree || is_path_within(&resolved_dir, &identity.common_dir) || is_path_within(&resolved_dir, &identity.git_dir);
    let external_untrusted_blocked = untrusted && !inside_repo_or_git;

    ResolvedHooksConfig {
        local_hooks_path,
        global_hooks_path,
        effective_hooks_path,
        hooks_path_source,
        resolved_dir,
        inside_worktree,
        external_untrusted_blocked,
    }
}

fn is_symlink_or_reparse(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        meta.file_type().is_symlink() || (meta.file_attributes() & 0x0400) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn ensure_not_symlink(path: &Path) -> GitResult<()> {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if is_symlink_or_reparse(&meta) {
            return Err(GitError::Validation {
                message: format!("安全限制：拒绝操作符号链接钩子文件 `{}`", path.display()),
            });
        }
        if meta.is_dir() {
            return Err(GitError::Validation {
                message: format!("目标路径是目录而不是钩子文件：`{}`", path.display()),
            });
        }
    }
    Ok(())
}

fn is_regular_non_symlink_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .map(|m| m.is_file() && !is_symlink_or_reparse(&m))
        .unwrap_or(false)
}

fn is_hook_file_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        std::fs::metadata(path)
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn set_hook_permissions(path: &Path, executable: bool) -> GitResult<()> {
    #[cfg(unix)]
    {
        let mode = if executable { 0o755 } else { 0o644 };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    {
        let _ = (path, executable);
    }
    Ok(())
}

fn normalize_lf(content: &str) -> String {
    content.replace("\r\n", "\n").replace('\r', "\n")
}

fn inspect_hook_summary(hooks_dir: &Path, name: &str, category: &str, is_standard: bool) -> GitHookSummary {
    let active_path = hooks_dir.join(name);
    let disabled_path = hooks_dir.join(format!("{name}.disabled"));
    let sample_path = hooks_dir.join(format!("{name}.sample"));
    let has_sample = is_regular_non_symlink_file(&sample_path);

    if is_regular_non_symlink_file(&active_path) {
        let size_bytes = std::fs::metadata(&active_path).map(|m| m.len()).unwrap_or(0);
        GitHookSummary {
            name: name.to_string(),
            category: category.to_string(),
            exists: true,
            enabled: is_hook_file_executable(&active_path),
            has_sample,
            is_standard,
            size_bytes,
            path: active_path.display().to_string(),
        }
    } else if is_regular_non_symlink_file(&disabled_path) {
        let size_bytes = std::fs::metadata(&disabled_path).map(|m| m.len()).unwrap_or(0);
        GitHookSummary {
            name: name.to_string(),
            category: category.to_string(),
            exists: true,
            enabled: false,
            has_sample,
            is_standard,
            size_bytes,
            path: disabled_path.display().to_string(),
        }
    } else {
        GitHookSummary {
            name: name.to_string(),
            category: category.to_string(),
            exists: false,
            enabled: false,
            has_sample,
            is_standard,
            size_bytes: 0,
            path: active_path.display().to_string(),
        }
    }
}

pub fn list_repo_hooks(runner: &GitRunner, identity: &RepoIdentity, untrusted: bool) -> GitResult<RepoHooksOverview> {
    let cfg = resolve_hooks_config(runner, identity, untrusted);
    let standard_names: HashSet<&str> = STANDARD_HOOKS.iter().map(|(n, _)| *n).collect();
    let mut hooks = Vec::with_capacity(STANDARD_HOOKS.len());

    if cfg.external_untrusted_blocked {
        for &(name, category) in STANDARD_HOOKS {
            hooks.push(GitHookSummary {
                name: name.to_string(),
                category: category.to_string(),
                exists: false,
                enabled: false,
                has_sample: false,
                is_standard: true,
                size_bytes: 0,
                path: cfg.resolved_dir.join(name).display().to_string(),
            });
        }
        return Ok(RepoHooksOverview {
            local_hooks_path: cfg.local_hooks_path,
            global_hooks_path: cfg.global_hooks_path,
            effective_hooks_path: cfg.effective_hooks_path,
            hooks_path_source: cfg.hooks_path_source,
            resolved_hooks_dir: cfg.resolved_dir.display().to_string(),
            dir_exists: false,
            inside_worktree: cfg.inside_worktree,
            external_untrusted_blocked: true,
            trusted: !untrusted,
            hooks,
        });
    }

    let dir_exists = cfg.resolved_dir.is_dir();
    for &(name, category) in STANDARD_HOOKS {
        hooks.push(inspect_hook_summary(&cfg.resolved_dir, name, category, true));
    }

    if dir_exists {
        let mut custom = BTreeSet::new();
        if let Ok(entries) = std::fs::read_dir(&cfg.resolved_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !is_regular_non_symlink_file(&p) {
                    continue;
                }
                let Some(fname) = entry.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                if fname.starts_with('.') || fname.ends_with(".sample") {
                    continue;
                }
                let base = fname.strip_suffix(".disabled").unwrap_or(&fname);
                if !standard_names.contains(base) && validate_hook_name(base).is_ok() {
                    custom.insert(base.to_string());
                }
            }
        }
        for name in custom {
            hooks.push(inspect_hook_summary(&cfg.resolved_dir, &name, "other", false));
        }
    }

    Ok(RepoHooksOverview {
        local_hooks_path: cfg.local_hooks_path,
        global_hooks_path: cfg.global_hooks_path,
        effective_hooks_path: cfg.effective_hooks_path,
        hooks_path_source: cfg.hooks_path_source,
        resolved_hooks_dir: cfg.resolved_dir.display().to_string(),
        dir_exists,
        inside_worktree: cfg.inside_worktree,
        external_untrusted_blocked: false,
        trusted: !untrusted,
        hooks,
    })
}

fn read_text_file_bounded(path: &Path, label: &str) -> GitResult<String> {
    ensure_not_symlink(path)?;
    let meta = std::fs::metadata(path)?;
    if meta.len() as usize > MAX_HOOK_BYTES {
        return Err(GitError::Validation {
            message: format!("{label} 文件过大，超出安全编辑上限 (512 KiB)"),
        });
    }
    let bytes = std::fs::read(path)?;
    String::from_utf8(bytes).map_err(|_| GitError::Validation {
        message: format!("{label} 不是有效的 UTF-8 文本脚本，无法在界面编辑"),
    })
}

pub fn read_repo_hook(runner: &GitRunner, identity: &RepoIdentity, name: &str, untrusted: bool) -> GitResult<GitHookDetail> {
    let name = validate_hook_name(name)?;
    let cfg = resolve_hooks_config(runner, identity, untrusted);
    if cfg.external_untrusted_blocked {
        return Err(GitError::UntrustedRepo);
    }

    let active_path = cfg.resolved_dir.join(name);
    let disabled_path = cfg.resolved_dir.join(format!("{name}.disabled"));
    let sample_path = cfg.resolved_dir.join(format!("{name}.sample"));
    let has_sample = is_regular_non_symlink_file(&sample_path);
    let sample_content = if has_sample {
        read_text_file_bounded(&sample_path, &format!("{name}.sample")).ok()
    } else {
        None
    };

    if is_regular_non_symlink_file(&active_path) {
        let content = read_text_file_bounded(&active_path, name)?;
        Ok(GitHookDetail {
            name: name.to_string(),
            exists: true,
            enabled: is_hook_file_executable(&active_path),
            has_sample,
            content,
            sample_content,
            path: active_path.display().to_string(),
        })
    } else if is_regular_non_symlink_file(&disabled_path) {
        let content = read_text_file_bounded(&disabled_path, name)?;
        Ok(GitHookDetail {
            name: name.to_string(),
            exists: true,
            enabled: false,
            has_sample,
            content,
            sample_content,
            path: disabled_path.display().to_string(),
        })
    } else {
        ensure_not_symlink(&active_path)?;
        ensure_not_symlink(&disabled_path)?;
        Ok(GitHookDetail {
            name: name.to_string(),
            exists: false,
            enabled: false,
            has_sample,
            content: String::new(),
            sample_content,
            path: active_path.display().to_string(),
        })
    }
}

pub fn write_repo_hook(
    runner: &GitRunner,
    identity: &RepoIdentity,
    name: &str,
    content: &str,
    enabled: bool,
    trusted: bool,
) -> GitResult<GitHookDetail> {
    require_trusted(trusted)?;
    let name = validate_hook_name(name)?;
    let normalized = normalize_lf(content);
    if normalized.len() > MAX_HOOK_BYTES {
        return Err(GitError::Validation {
            message: "钩子脚本内容超出 512 KiB 上限".into(),
        });
    }
    let cfg = resolve_hooks_config(runner, identity, false);
    std::fs::create_dir_all(&cfg.resolved_dir)?;

    let active_path = cfg.resolved_dir.join(name);
    let disabled_path = cfg.resolved_dir.join(format!("{name}.disabled"));
    ensure_not_symlink(&active_path)?;
    ensure_not_symlink(&disabled_path)?;

    if enabled {
        std::fs::write(&active_path, normalized.as_bytes())?;
        set_hook_permissions(&active_path, true)?;
        if disabled_path.exists() {
            std::fs::remove_file(&disabled_path)?;
        }
    } else {
        std::fs::write(&disabled_path, normalized.as_bytes())?;
        set_hook_permissions(&disabled_path, false)?;
        if active_path.exists() {
            std::fs::remove_file(&active_path)?;
        }
    }

    read_repo_hook(runner, identity, name, false)
}

pub fn set_repo_hook_enabled(
    runner: &GitRunner,
    identity: &RepoIdentity,
    name: &str,
    enabled: bool,
    trusted: bool,
) -> GitResult<GitHookSummary> {
    require_trusted(trusted)?;
    let name = validate_hook_name(name)?;
    let cfg = resolve_hooks_config(runner, identity, false);
    let active_path = cfg.resolved_dir.join(name);
    let disabled_path = cfg.resolved_dir.join(format!("{name}.disabled"));
    ensure_not_symlink(&active_path)?;
    ensure_not_symlink(&disabled_path)?;

    if enabled {
        if active_path.is_file() {
            set_hook_permissions(&active_path, true)?;
        } else if disabled_path.is_file() {
            std::fs::rename(&disabled_path, &active_path)?;
            set_hook_permissions(&active_path, true)?;
        } else {
            return Err(GitError::Validation {
                message: "该钩子尚未创建，请先编辑并保存内容".into(),
            });
        }
    } else if active_path.is_file() {
        if disabled_path.exists() {
            return Err(GitError::Validation {
                message: "同时存在已启用与 .disabled 备份文件，请先在编辑区保存或手动清理".into(),
            });
        }
        std::fs::rename(&active_path, &disabled_path)?;
        set_hook_permissions(&disabled_path, false)?;
    } else if !disabled_path.is_file() {
        return Err(GitError::Validation {
            message: "该钩子尚未创建".into(),
        });
    }

    let category = STANDARD_HOOKS.iter().find(|&&(n, _)| n == name).map_or("other", |&(_, c)| c);
    let is_standard = STANDARD_HOOKS.iter().any(|&(n, _)| n == name);
    Ok(inspect_hook_summary(&cfg.resolved_dir, name, category, is_standard))
}

pub fn delete_repo_hook(runner: &GitRunner, identity: &RepoIdentity, name: &str, trusted: bool) -> GitResult<()> {
    require_trusted(trusted)?;
    let name = validate_hook_name(name)?;
    let cfg = resolve_hooks_config(runner, identity, false);
    let active_path = cfg.resolved_dir.join(name);
    let disabled_path = cfg.resolved_dir.join(format!("{name}.disabled"));
    ensure_not_symlink(&active_path)?;
    ensure_not_symlink(&disabled_path)?;

    if active_path.is_file() {
        std::fs::remove_file(&active_path)?;
    }
    if disabled_path.is_file() {
        std::fs::remove_file(&disabled_path)?;
    }
    Ok(())
}

pub fn set_repo_hooks_path(runner: &GitRunner, identity: &RepoIdentity, hooks_path: &str, trusted: bool) -> GitResult<RepoHooksOverview> {
    require_trusted(trusted)?;
    let trimmed = hooks_path.trim();
    if trimmed.is_empty() {
        match runner.write(
            &identity.worktree_root,
            &["config", "--local", "--unset-all", "--", "core.hooksPath"],
        ) {
            Ok(_) => {}
            Err(GitError::CommandFailed { exit_code: Some(5), .. }) => {}
            Err(e) => return Err(e),
        }
    } else {
        validate_hooks_path_config(trimmed)?;
        runner.write(&identity.worktree_root, &["config", "--local", "--", "core.hooksPath", trimmed])?;
    }
    list_repo_hooks(runner, identity, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::{init_repository, resolve_identity};
    use crate::process::GitEnvConfig;
    use tempfile::tempdir;

    fn isolated_runner(global_cfg: &Path) -> GitRunner {
        GitRunner::with_env(GitEnvConfig {
            extra_env: vec![
                ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
                ("GIT_CONFIG_GLOBAL".into(), global_cfg.display().to_string()),
                ("GIT_AUTHOR_NAME".into(), "Hook Tester".into()),
                ("GIT_AUTHOR_EMAIL".into(), "hook@example.invalid".into()),
                ("GIT_COMMITTER_NAME".into(), "Hook Tester".into()),
                ("GIT_COMMITTER_EMAIL".into(), "hook@example.invalid".into()),
            ],
            remove_env: Vec::new(),
        })
    }

    #[test]
    fn lists_writes_toggles_and_deletes_hooks_while_preserving_samples() {
        let dir = tempdir().unwrap();
        let global_cfg = dir.path().join("empty.gitconfig");
        std::fs::write(&global_cfg, "").unwrap();
        let runner = isolated_runner(&global_cfg);
        let repo_dir = dir.path().join("repo");
        init_repository(&runner, &repo_dir).unwrap();
        let id = resolve_identity(&runner, &repo_dir, false).unwrap();

        let hooks_dir = id.common_dir.join("hooks");
        std::fs::create_dir_all(&hooks_dir).unwrap();
        std::fs::write(hooks_dir.join("pre-commit.sample"), "#!/bin/sh\nexit 0\n").unwrap();

        let ov = list_repo_hooks(&runner, &id, false).unwrap();
        assert_eq!(ov.hooks_path_source, "default");
        let pre = ov.hooks.iter().find(|h| h.name == "pre-commit").unwrap();
        assert!(!pre.exists);
        assert!(!pre.enabled);
        assert!(pre.has_sample);

        // Write with CRLF: must normalize to LF.
        let detail = write_repo_hook(&runner, &id, "pre-commit", "#!/bin/sh\r\nexit 1\r\n", true, true).unwrap();
        assert!(detail.exists);
        assert!(detail.enabled);
        assert_eq!(detail.content, "#!/bin/sh\nexit 1\n");
        let raw_bytes = std::fs::read(hooks_dir.join("pre-commit")).unwrap();
        assert!(!raw_bytes.contains(&b'\r'));

        // Disable renames to .disabled; enable renames back.
        let disabled = set_repo_hook_enabled(&runner, &id, "pre-commit", false, true).unwrap();
        assert!(disabled.exists);
        assert!(!disabled.enabled);
        assert!(!hooks_dir.join("pre-commit").exists());
        assert!(hooks_dir.join("pre-commit.disabled").is_file());

        let enabled = set_repo_hook_enabled(&runner, &id, "pre-commit", true, true).unwrap();
        assert!(enabled.exists);
        assert!(enabled.enabled);
        assert!(hooks_dir.join("pre-commit").is_file());
        assert!(!hooks_dir.join("pre-commit.disabled").exists());

        // Custom hook shows up in listing.
        write_repo_hook(&runner, &id, "custom_check", "#!/bin/sh\nexit 0\n", false, true).unwrap();
        let ov2 = list_repo_hooks(&runner, &id, false).unwrap();
        let custom = ov2.hooks.iter().find(|h| h.name == "custom_check").unwrap();
        assert!(!custom.is_standard);
        assert_eq!(custom.category, "other");
        assert!(custom.exists);
        assert!(!custom.enabled);

        // Delete removes hook files but leaves .sample untouched.
        delete_repo_hook(&runner, &id, "pre-commit", true).unwrap();
        assert!(!hooks_dir.join("pre-commit").exists());
        assert!(hooks_dir.join("pre-commit.sample").is_file());
    }

    #[test]
    fn resolves_custom_hooks_path_linked_worktree_and_untrusted_blocks() {
        let dir = tempdir().unwrap();
        let global_cfg = dir.path().join("empty.gitconfig");
        std::fs::write(&global_cfg, "").unwrap();
        let runner = isolated_runner(&global_cfg);
        let repo_dir = dir.path().join("repo");
        init_repository(&runner, &repo_dir).unwrap();
        std::fs::write(repo_dir.join("a.txt"), "hi\n").unwrap();
        runner.write(&repo_dir, &["add", "a.txt"]).unwrap();
        runner.write(&repo_dir, &["commit", "-m", "init"]).unwrap();

        let wt_dir = dir.path().join("wt");
        runner
            .write(&repo_dir, &["worktree", "add", "-b", "feat", wt_dir.to_str().unwrap()])
            .unwrap();
        let main_id = resolve_identity(&runner, &repo_dir, false).unwrap();
        let wt_id = resolve_identity(&runner, &wt_dir, false).unwrap();

        // Linked worktree defaults to common_dir/hooks.
        let wt_ov = list_repo_hooks(&runner, &wt_id, false).unwrap();
        assert_eq!(
            normalize_path_key(Path::new(&wt_ov.resolved_hooks_dir)),
            normalize_path_key(&main_id.common_dir.join("hooks"))
        );

        // Repo-tracked relative core.hooksPath.
        let ov_rel = set_repo_hooks_path(&runner, &main_id, ".githooks", true).unwrap();
        assert_eq!(ov_rel.hooks_path_source, "local");
        assert_eq!(ov_rel.local_hooks_path.as_deref(), Some(".githooks"));
        assert!(ov_rel.inside_worktree);
        assert!(!ov_rel.external_untrusted_blocked);

        // External core.hooksPath is blocked when untrusted == true!
        let ext_dir = dir.path().join("external-hooks");
        std::fs::create_dir_all(&ext_dir).unwrap();
        std::fs::write(ext_dir.join("pre-commit"), "#!/bin/sh\necho secret\n").unwrap();
        set_repo_hooks_path(&runner, &main_id, ext_dir.to_str().unwrap(), true).unwrap();

        let untrusted_ov = list_repo_hooks(&runner, &main_id, true).unwrap();
        assert!(untrusted_ov.external_untrusted_blocked);
        assert_eq!(untrusted_ov.local_hooks_path.as_deref(), Some(ext_dir.to_str().unwrap()));
        assert!(!untrusted_ov.hooks.iter().find(|h| h.name == "pre-commit").unwrap().exists);
        assert!(matches!(
            read_repo_hook(&runner, &main_id, "pre-commit", true),
            Err(GitError::UntrustedRepo)
        ));
        assert!(matches!(
            write_repo_hook(&runner, &main_id, "pre-commit", "#!/bin/sh\n", true, false),
            Err(GitError::UntrustedRepo)
        ));

        // Reset back to default.
        let reset_ov = set_repo_hooks_path(&runner, &main_id, "", true).unwrap();
        assert_eq!(reset_ov.hooks_path_source, "default");
        assert_eq!(reset_ov.local_hooks_path, None);
    }

    #[test]
    fn rejects_invalid_hook_names() {
        for bad in [
            "",
            "../evil",
            "a/b",
            "a\\b",
            ".hidden",
            "pre-commit.sample",
            "pre-commit.disabled",
            "-flag",
        ] {
            assert!(
                matches!(validate_hook_name(bad), Err(GitError::Validation { .. })),
                "expected rejection for {bad}"
            );
        }
        assert!(validate_hook_name("pre-commit").is_ok());
        assert!(validate_hook_name("custom_hook_1").is_ok());
    }
}
