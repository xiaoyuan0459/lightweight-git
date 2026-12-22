use crate::error::{redact_secrets, GitError, GitResult};
use crate::identity::RepoIdentity;
use crate::process::{canonical_path_key, require_trusted, validate_branch_name, validate_ref_arg, GitRunner};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MAX_EXCLUDE_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    pub path: String,
    pub head_oid: Option<String>,
    pub branch: Option<String>,
    pub is_main: bool,
    pub is_bare: bool,
    pub is_detached: bool,
    pub is_locked: bool,
    pub lock_reason: Option<String>,
    pub is_prunable: bool,
    pub prunable_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmoduleInfo {
    pub path: String,
    pub oid: String,
    pub status: String,
    pub describe: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoCapabilities {
    pub is_shallow: bool,
    pub is_bare: bool,
    pub is_linked_worktree: bool,
    pub sparse_checkout_enabled: bool,
    pub sparse_patterns: Vec<String>,
    pub submodules: Vec<SubmoduleInfo>,
    pub lfs_detected: bool,
    pub lfs_available: bool,
    pub lfs_tracked_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LfsFileInfo {
    pub oid: String,
    pub path: String,
    pub downloaded: bool,
}

fn resolve_worktree_target(id: &RepoIdentity, target_path: &Path) -> GitResult<PathBuf> {
    let s = target_path.to_string_lossy();
    if s.trim().is_empty() || s.trim().starts_with('-') {
        return Err(GitError::Validation {
            message: format!("Invalid worktree path `{s}`"),
        });
    }
    Ok(if target_path.is_absolute() {
        target_path.to_path_buf()
    } else {
        id.worktree_root.join(target_path)
    })
}

pub fn list_worktrees(r: &GitRunner, id: &RepoIdentity, untrusted: bool) -> GitResult<Vec<WorktreeInfo>> {
    let out = r.run_read(&id.worktree_root, &["worktree", "list", "--porcelain"], untrusted, None)?;
    let (mut items, mut cur): (Vec<WorktreeInfo>, Option<WorktreeInfo>) = (Vec::new(), None);
    let push = |items: &mut Vec<WorktreeInfo>, slot: &mut Option<WorktreeInfo>| {
        if let Some(mut wt) = slot.take() {
            wt.is_main = items.is_empty();
            items.push(wt);
        }
    };
    for line in out.stdout_lossy().lines().map(|l| l.trim_end_matches('\r')) {
        if line.is_empty() {
            push(&mut items, &mut cur);
            continue;
        }
        if let Some(path) = line.strip_prefix("worktree ") {
            push(&mut items, &mut cur);
            cur = Some(WorktreeInfo {
                path: path.into(),
                ..WorktreeInfo::default()
            });
            continue;
        }
        let Some(ref mut wt) = cur else { continue };
        if let Some(h) = line.strip_prefix("HEAD ") {
            wt.head_oid = Some(h.trim().into());
        } else if let Some(b) = line.strip_prefix("branch ") {
            wt.branch = Some(b.trim().strip_prefix("refs/heads/").unwrap_or(b.trim()).into());
        } else if line == "detached" {
            wt.is_detached = true;
        } else if line == "bare" {
            wt.is_bare = true;
        } else if let Some(x) = line.strip_prefix("locked") {
            wt.is_locked = true;
            wt.lock_reason = (!x.trim().is_empty()).then(|| x.trim().into());
        } else if let Some(x) = line.strip_prefix("prunable") {
            wt.is_prunable = true;
            wt.prunable_reason = (!x.trim().is_empty()).then(|| x.trim().into());
        }
    }
    push(&mut items, &mut cur);
    Ok(items)
}

pub fn add_worktree(
    r: &GitRunner,
    id: &RepoIdentity,
    target_path: &Path,
    branch_name: &str,
    create_branch: bool,
    start_point: Option<&str>,
    trusted: bool,
) -> GitResult<WorktreeInfo> {
    require_trusted(trusted)?;
    let branch = validate_branch_name(branch_name, "Worktree branch name")?;
    let abs = resolve_worktree_target(id, target_path)?;
    let target_s = abs.to_string_lossy().into_owned();
    let mut args = vec!["worktree", "add"];
    if create_branch {
        args.extend(["-b", branch, &target_s]);
        if let Some(sp) = start_point.map(str::trim).filter(|s| !s.is_empty()) {
            args.push(validate_ref_arg(sp, "Start point")?);
        }
    } else {
        args.extend([&target_s, branch]);
    }
    r.write(&id.worktree_root, &args)?;
    let key = canonical_path_key(&abs);
    list_worktrees(r, id, false)?
        .into_iter()
        .find(|w| canonical_path_key(Path::new(&w.path)) == key)
        .ok_or_else(|| GitError::Validation {
            message: "Worktree added but not found in git worktree list".into(),
        })
}

pub fn remove_worktree(r: &GitRunner, id: &RepoIdentity, target_path: &Path, force: bool, trusted: bool) -> GitResult<()> {
    require_trusted(trusted)?;
    let abs = resolve_worktree_target(id, target_path)?;
    let key = canonical_path_key(&abs);
    if let Some(wt) = list_worktrees(r, id, false)?
        .iter()
        .find(|w| canonical_path_key(Path::new(&w.path)) == key)
    {
        if wt.is_main {
            return Err(GitError::Validation {
                message: "主工作区不可移除".into(),
            });
        }
        if wt.is_locked && !force {
            return Err(GitError::Validation {
                message: "该 Worktree 工作区已被锁定，请先解锁或显式强制移除".into(),
            });
        }
        if !force
            && Path::new(&wt.path).exists()
            && !r
                .run_read(
                    Path::new(&wt.path),
                    &["status", "--porcelain=v2", "--untracked-files=normal"],
                    false,
                    None,
                )?
                .stdout_lossy()
                .trim()
                .is_empty()
        {
            return Err(GitError::Validation {
                message: "该 Worktree 工作区存在未提交或未跟踪修改，已阻止移除（请先清理或启用强制移除）".into(),
            });
        }
    }
    let ts = abs.to_string_lossy().into_owned();
    let mut args = vec!["worktree", "remove"];
    if force {
        args.push("--force");
    }
    args.push(&ts);
    r.write(&id.worktree_root, &args)?;
    Ok(())
}

pub fn set_worktree_lock(
    r: &GitRunner,
    id: &RepoIdentity,
    target_path: &Path,
    locked: bool,
    reason: Option<&str>,
    trusted: bool,
) -> GitResult<()> {
    require_trusted(trusted)?;
    let ts = resolve_worktree_target(id, target_path)?.to_string_lossy().into_owned();
    let mut args = vec!["worktree", if locked { "lock" } else { "unlock" }];
    if locked {
        if let Some(rsn) = reason.map(str::trim).filter(|s| !s.is_empty()) {
            args.extend(["--reason", rsn]);
        }
    }
    args.push(&ts);
    r.write(&id.worktree_root, &args)?;
    Ok(())
}

pub fn prune_worktrees(r: &GitRunner, id: &RepoIdentity, trusted: bool) -> GitResult<String> {
    require_trusted(trusted)?;
    let msg = r
        .write(&id.worktree_root, &["worktree", "prune", "-v"])?
        .stdout_lossy()
        .trim()
        .to_string();
    Ok(if msg.is_empty() {
        "已清理过期 Worktree 引用".into()
    } else {
        msg
    })
}

pub fn inspect_repo_capabilities(r: &GitRunner, id: &RepoIdentity, untrusted: bool) -> GitResult<RepoCapabilities> {
    let is_shallow = id.git_dir.join("shallow").exists() || id.common_dir.join("shallow").exists();
    let sparse_checkout_enabled = r
        .run_read(&id.worktree_root, &["config", "--bool", "core.sparseCheckout"], untrusted, None)
        .ok()
        .is_some_and(|o| o.stdout_lossy().trim() == "true");
    let sparse_file = id.git_dir.join("info").join("sparse-checkout");
    let sparse_patterns = if sparse_checkout_enabled && sparse_file.is_file() {
        std::fs::read_to_string(&sparse_file)
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_string)
            .collect()
    } else {
        Vec::new()
    };
    let submodules = if id.worktree_root.join(".gitmodules").is_file() {
        read_submodule_status(r, id, untrusted)
    } else {
        Vec::new()
    };
    let attrs = id.worktree_root.join(".gitattributes");
    let attrs_has_lfs = attrs.is_file() && std::fs::read_to_string(attrs).unwrap_or_default().contains("filter=lfs");
    let has_lfs = attrs_has_lfs || id.common_dir.join("lfs").is_dir();
    let (lfs_available, lfs_tracked_count) = if has_lfs {
        let avail = r.run_read(&id.worktree_root, &["lfs", "version"], untrusted, None).is_ok();
        let cnt = if avail {
            r.run_read(&id.worktree_root, &["lfs", "ls-files", "-n"], untrusted, None)
                .ok()
                .map_or(0, |o| o.stdout_lossy().lines().filter(|l| !l.trim().is_empty()).count())
        } else {
            0
        };
        (avail, cnt)
    } else {
        (false, 0)
    };
    Ok(RepoCapabilities {
        is_shallow,
        is_bare: id.is_bare,
        is_linked_worktree: id.is_linked_worktree,
        sparse_checkout_enabled,
        sparse_patterns,
        submodules,
        lfs_detected: has_lfs || lfs_tracked_count > 0,
        lfs_available,
        lfs_tracked_count,
    })
}

fn read_submodule_status(r: &GitRunner, id: &RepoIdentity, untrusted: bool) -> Vec<SubmoduleInfo> {
    let Ok(out) = r.run_read(&id.worktree_root, &["submodule", "status", "--recursive"], untrusted, None) else {
        return Vec::new();
    };
    out.stdout_lossy()
        .lines()
        .filter_map(|raw| {
            let mut chars = raw.chars();
            let status = match chars.next()? {
                '-' => "uninitialized",
                '+' => "modified",
                'U' => "conflict",
                _ => "clean",
            }
            .into();
            let (oid, tail) = chars.as_str().trim_start().split_once(' ')?;
            let tail = tail.trim();
            let (path, describe) = tail
                .strip_suffix(')')
                .and_then(|s| s.rsplit_once(" ("))
                .map_or_else(|| (tail.into(), None), |(p, d)| (p.trim().into(), Some(d.into())));
            Some(SubmoduleInfo {
                path,
                oid: oid.trim().into(),
                status,
                describe,
            })
        })
        .collect()
}

pub fn unshallow_repo(r: &GitRunner, id: &RepoIdentity, trusted: bool) -> GitResult<String> {
    require_trusted(trusted)?;
    let msg = redact_secrets(r.write(&id.worktree_root, &["fetch", "--unshallow"])?.stderr_lossy().trim());
    Ok(if msg.is_empty() {
        "已拉取完整历史（取消浅克隆）".into()
    } else {
        msg
    })
}

pub fn update_submodules(r: &GitRunner, id: &RepoIdentity, init: bool, recursive: bool, trusted: bool) -> GitResult<String> {
    require_trusted(trusted)?;
    let mut args = vec!["submodule", "update"];
    if init {
        args.push("--init");
    }
    if recursive {
        args.push("--recursive");
    }
    let msg = redact_secrets(r.write(&id.worktree_root, &args)?.stdout_lossy().trim());
    Ok(if msg.is_empty() { "已同步更新子模块".into() } else { msg })
}

pub fn set_sparse_checkout(r: &GitRunner, id: &RepoIdentity, patterns: &[String], trusted: bool) -> GitResult<Vec<String>> {
    require_trusted(trusted)?;
    let cleaned: Vec<String> = patterns
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty() && !p.starts_with('#'))
        .map(str::to_string)
        .collect();
    if cleaned.is_empty() {
        r.write(&id.worktree_root, &["sparse-checkout", "disable"])?;
        return Ok(Vec::new());
    }
    let flag = if cleaned.iter().any(|p| p.starts_with('!') || p.contains('*') || p.contains('?')) {
        "--no-cone"
    } else {
        "--cone"
    };
    let payload = format!("{}\n", cleaned.join("\n"));
    r.run_write(
        Some(&id.worktree_root),
        &["sparse-checkout", "set", flag, "--stdin"],
        None,
        Some(payload.as_bytes()),
        None,
    )?;
    Ok(cleaned)
}

pub fn read_exclude_file(id: &RepoIdentity) -> GitResult<String> {
    let p = id.common_dir.join("info").join("exclude");
    if !p.is_file() {
        return Ok(String::new());
    }
    if std::fs::metadata(&p)?.len() as usize > MAX_EXCLUDE_BYTES {
        return Err(GitError::Validation {
            message: "info/exclude 文件过大，超出安全编辑上限 (512 KiB)".into(),
        });
    }
    Ok(std::fs::read_to_string(p)?)
}

pub fn write_exclude_file(id: &RepoIdentity, content: &str, trusted: bool) -> GitResult<()> {
    require_trusted(trusted)?;
    if content.len() > MAX_EXCLUDE_BYTES {
        return Err(GitError::Validation {
            message: "exclude 内容超出 512 KiB 上限".into(),
        });
    }
    let dir = id.common_dir.join("info");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("exclude"), content)?;
    Ok(())
}

fn ensure_lfs_available(r: &GitRunner, id: &RepoIdentity, untrusted: bool) -> GitResult<()> {
    r.run_read(&id.worktree_root, &["lfs", "version"], untrusted, None)
        .map(|_| ())
        .map_err(|_| GitError::Validation {
            message: "未检测到 git-lfs，请先安装 Git LFS".into(),
        })
}

pub fn list_lfs_files(r: &GitRunner, id: &RepoIdentity, untrusted: bool) -> GitResult<Vec<LfsFileInfo>> {
    ensure_lfs_available(r, id, untrusted)?;
    let out = r.run_read(&id.worktree_root, &["lfs", "ls-files", "-l"], untrusted, None)?;
    Ok(out
        .stdout_lossy()
        .lines()
        .filter_map(|raw| {
            let line = raw.trim_end();
            if line.is_empty() {
                return None;
            }
            let (oid, rest) = line.split_once(' ')?;
            let rest = rest.trim_start();
            let mut chars = rest.chars();
            let status = chars.next()?;
            let path = chars.as_str().strip_prefix(' ').unwrap_or(chars.as_str()).to_string();
            if oid.is_empty() || path.is_empty() {
                return None;
            }
            Some(LfsFileInfo {
                oid: oid.to_string(),
                path,
                downloaded: status == '*',
            })
        })
        .collect())
}

fn run_lfs_write(r: &GitRunner, id: &RepoIdentity, subcmd: &str, fallback: &str, trusted: bool) -> GitResult<String> {
    require_trusted(trusted)?;
    ensure_lfs_available(r, id, false)?;
    let out = r.write(&id.worktree_root, &["lfs", subcmd])?;
    let stdout = out.stdout_lossy();
    let stderr = out.stderr_lossy();
    let combined = [stdout.trim(), stderr.trim()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let clean = redact_secrets(combined.trim());
    Ok(if clean.is_empty() { fallback.into() } else { clean })
}

pub fn lfs_pull(r: &GitRunner, id: &RepoIdentity, trusted: bool) -> GitResult<String> {
    run_lfs_write(r, id, "pull", "已拉取并检出 LFS 对象", trusted)
}

pub fn lfs_fetch(r: &GitRunner, id: &RepoIdentity, trusted: bool) -> GitResult<String> {
    run_lfs_write(r, id, "fetch", "已从远端获取 LFS 对象", trusted)
}

pub fn lfs_prune(r: &GitRunner, id: &RepoIdentity, trusted: bool) -> GitResult<String> {
    run_lfs_write(r, id, "prune", "已清理过期本地 LFS 缓存对象", trusted)
}
