use crate::error::{GitError, GitResult};
use crate::process::{normalize_path_key, strip_unc_prefix, GitRunner};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OngoingGitOp {
    None,
    Merge,
    Rebase,
    RebaseInteractive,
    CherryPick,
    Revert,
    Bisect,
}

impl OngoingGitOp {
    pub fn as_label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Merge => "merge",
            Self::Rebase => "rebase",
            Self::RebaseInteractive => "rebase-interactive",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
            Self::Bisect => "bisect",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoIdentity {
    pub repo_id: String,
    pub worktree_id: String,
    pub common_dir: PathBuf,
    pub git_dir: PathBuf,
    pub worktree_root: PathBuf,
    pub display_name: String,
    pub is_linked_worktree: bool,
    pub is_bare: bool,
    pub ongoing_op: OngoingGitOp,
}

/// Resolves repository and worktree identity in pure Rust (~0.1 ms, zero Git spawns),
/// falling back to `git rev-parse` only when `GIT_DIR` overrides or unusual layouts exist.
pub fn resolve_identity(runner: &GitRunner, path: &Path, untrusted: bool) -> GitResult<RepoIdentity> {
    if !path.exists() {
        return Err(GitError::NotARepo {
            path: path.display().to_string(),
        });
    }
    if !runner.has_git_dir_override() {
        if let Some(id) = resolve_identity_fast(path) {
            return Ok(id);
        }
    }
    resolve_identity_via_git(runner, path, untrusted)
}

fn resolve_identity_fast(path: &Path) -> Option<RepoIdentity> {
    let start = strip_unc_prefix(std::fs::canonicalize(path).ok()?);
    let mut cur = if start.is_file() {
        start.parent()?.to_path_buf()
    } else {
        start.clone()
    };

    loop {
        let dot_git = cur.join(".git");
        if let Ok(meta) = std::fs::symlink_metadata(&dot_git) {
            let is_link = meta.file_type().is_symlink();
            if dot_git.is_dir() && dot_git.join("HEAD").is_file() {
                let git_dir = if is_link {
                    strip_unc_prefix(std::fs::canonicalize(&dot_git).unwrap_or(dot_git))
                } else {
                    dot_git
                };
                let common_dir = resolve_common_dir(&git_dir);
                return Some(build_identity(cur, git_dir, common_dir, false));
            }
            if meta.file_type().is_file() {
                if let Ok(content) = std::fs::read_to_string(&dot_git) {
                    if let Some(raw_target) = content.trim().strip_prefix("gitdir:") {
                        let target = raw_target.trim();
                        let raw_gd = if Path::new(target).is_absolute() {
                            PathBuf::from(target)
                        } else {
                            cur.join(target)
                        };
                        if raw_gd.join("HEAD").is_file() {
                            let git_dir = strip_unc_prefix(std::fs::canonicalize(&raw_gd).unwrap_or(raw_gd));
                            let common_dir = resolve_common_dir(&git_dir);
                            return Some(build_identity(cur, git_dir, common_dir, false));
                        }
                    }
                }
            }
        }
        // Bare repository check at the starting directory itself.
        if cur == start && cur.join("HEAD").is_file() && cur.join("objects").is_dir() && cur.join("refs").is_dir() {
            let common_dir = resolve_common_dir(&cur);
            return Some(build_identity(cur.clone(), cur, common_dir, true));
        }
        if !cur.pop() {
            break;
        }
    }
    None
}

fn resolve_common_dir(git_dir: &Path) -> PathBuf {
    let commondir_file = git_dir.join("commondir");
    if let Ok(rel) = std::fs::read_to_string(&commondir_file) {
        let trimmed = rel.trim();
        if !trimmed.is_empty() {
            let joined = if Path::new(trimmed).is_absolute() {
                PathBuf::from(trimmed)
            } else {
                git_dir.join(trimmed)
            };
            return strip_unc_prefix(std::fs::canonicalize(&joined).unwrap_or(joined));
        }
    }
    git_dir.to_path_buf()
}

fn resolve_identity_via_git(runner: &GitRunner, path: &Path, untrusted: bool) -> GitResult<RepoIdentity> {
    let out = runner
        .run_read(
            path,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--show-toplevel",
                "--git-dir",
                "--git-common-dir",
                "--is-bare-repository",
            ],
            untrusted,
            None,
        )
        .map_err(|e| match e {
            GitError::CommandFailed { .. } => GitError::NotARepo {
                path: path.display().to_string(),
            },
            other => other,
        })?;

    let text = out.stdout_lossy();
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let (worktree_root, git_dir, common_dir, is_bare) = match lines.as_slice() {
        [toplevel, gd, cd, bare] => (PathBuf::from(toplevel), PathBuf::from(gd), PathBuf::from(cd), *bare == "true"),
        [gd, cd, bare] if *bare == "true" => (PathBuf::from(gd), PathBuf::from(gd), PathBuf::from(cd), true),
        _ => {
            return Err(GitError::NotARepo {
                path: path.display().to_string(),
            });
        }
    };
    Ok(build_identity(worktree_root, git_dir, common_dir, is_bare))
}

fn build_identity(worktree_root: PathBuf, git_dir: PathBuf, common_dir: PathBuf, is_bare: bool) -> RepoIdentity {
    let common_key = normalize_path_key(&common_dir);
    let git_dir_key = normalize_path_key(&git_dir);
    let worktree_key = normalize_path_key(&worktree_root);
    let repo_id = short_sha256(&common_key);
    let worktree_id = short_sha256(&format!("{git_dir_key}|{worktree_key}"));
    let is_linked_worktree = !is_bare && common_key != git_dir_key;
    let display_name = worktree_root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| worktree_root.display().to_string());
    let ongoing_op = detect_ongoing_op(&git_dir);

    RepoIdentity {
        repo_id,
        worktree_id,
        common_dir,
        git_dir,
        worktree_root,
        display_name,
        is_linked_worktree,
        is_bare,
        ongoing_op,
    }
}

pub fn detect_ongoing_op(git_dir: &Path) -> OngoingGitOp {
    if git_dir.join("rebase-merge").join("interactive").exists() {
        OngoingGitOp::RebaseInteractive
    } else if git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists() {
        OngoingGitOp::Rebase
    } else if git_dir.join("MERGE_HEAD").exists() {
        OngoingGitOp::Merge
    } else if git_dir.join("CHERRY_PICK_HEAD").exists() {
        OngoingGitOp::CherryPick
    } else if git_dir.join("REVERT_HEAD").exists() {
        OngoingGitOp::Revert
    } else if git_dir.join("BISECT_LOG").exists() {
        OngoingGitOp::Bisect
    } else {
        OngoingGitOp::None
    }
}

/// Pure-Rust HEAD OID lookup (~0.05 ms). Returns `None` if reftable/unusual format requires Git fallback.
pub fn read_head_oid_fast(identity: &RepoIdentity) -> Option<Option<String>> {
    if identity.common_dir.join("reftable").exists() {
        return None;
    }
    let raw = std::fs::read_to_string(identity.git_dir.join("HEAD")).ok()?;
    let trimmed = raw.trim();
    if let Some(ref_name) = trimmed.strip_prefix("ref:") {
        let ref_name = ref_name.trim();
        for base in [&identity.git_dir, &identity.common_dir] {
            let mut p = base.clone();
            for seg in ref_name.split('/') {
                p.push(seg);
            }
            if let Ok(val) = std::fs::read_to_string(&p) {
                let oid = val.trim();
                if is_hex_oid(oid) {
                    return Some(Some(oid.to_string()));
                }
            }
        }
        if let Ok(packed) = std::fs::read_to_string(identity.common_dir.join("packed-refs")) {
            for line in packed.lines() {
                if line.starts_with('#') || line.starts_with('^') {
                    continue;
                }
                if let Some((oid, name)) = line.split_once(' ') {
                    if name.trim() == ref_name && is_hex_oid(oid) {
                        return Some(Some(oid.to_string()));
                    }
                }
            }
        }
        return Some(None);
    }
    if is_hex_oid(trimmed) {
        return Some(Some(trimmed.to_string()));
    }
    None
}

/// Pure-Rust collection of branch/remote/HEAD tips (zero spawns). Returns `None` if loose tags or reftable exist.
pub fn collect_commit_tips_fast(identity: &RepoIdentity) -> Option<Vec<String>> {
    if identity.common_dir.join("reftable").exists() {
        return None;
    }
    // If loose tags exist, fall back to `for-each-ref` so annotated/non-commit tags peel accurately.
    let loose_tags = identity.common_dir.join("refs").join("tags");
    if loose_tags.is_dir() && std::fs::read_dir(&loose_tags).ok()?.next().is_some() {
        return None;
    }

    let mut seen = HashSet::new();
    let mut oids = Vec::new();
    let mut push_oid = |oid: &str| {
        if is_hex_oid(oid) && seen.insert(oid.to_string()) {
            oids.push(oid.to_string());
        }
    };

    for sub in ["heads", "remotes"] {
        collect_loose_refs(&identity.common_dir.join("refs").join(sub), &mut push_oid);
    }
    if let Ok(packed) = std::fs::read_to_string(identity.common_dir.join("packed-refs")) {
        let mut last_tag_oid: Option<String> = None;
        for line in packed.lines() {
            if line.starts_with('#') {
                continue;
            }
            if let Some(peeled) = line.strip_prefix('^') {
                last_tag_oid = None;
                push_oid(peeled.trim());
                continue;
            }
            if let Some(prev) = last_tag_oid.take() {
                push_oid(&prev);
            }
            if let Some((oid, name)) = line.split_once(' ') {
                let name = name.trim();
                if name.starts_with("refs/tags/") {
                    last_tag_oid = Some(oid.to_string());
                } else {
                    push_oid(oid);
                }
            }
        }
        if let Some(prev) = last_tag_oid {
            push_oid(&prev);
        }
    }
    if let Some(Some(head)) = read_head_oid_fast(identity) {
        push_oid(&head);
    }
    Some(oids)
}

fn collect_loose_refs(dir: &Path, push: &mut impl FnMut(&str)) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_loose_refs(&p, push);
        } else if p.is_file() {
            if let Ok(raw) = std::fs::read_to_string(&p) {
                push(raw.trim());
            }
        }
    }
}

pub(crate) fn is_hex_oid(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn init_repository(runner: &GitRunner, target_dir: &Path) -> GitResult<RepoIdentity> {
    std::fs::create_dir_all(target_dir)?;
    runner.write(target_dir, &["init"])?;
    resolve_identity(runner, target_dir, false)
}

pub fn clone_repository(runner: &GitRunner, url: &str, target_dir: &Path) -> GitResult<RepoIdentity> {
    if let Some(parent) = target_dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let target_str = target_dir.to_string_lossy();
    runner.run_write(None, &["clone", "--", url, target_str.as_ref()], None, None, None)?;
    resolve_identity(runner, target_dir, true)
}

fn short_sha256(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())[..24].to_string()
}
