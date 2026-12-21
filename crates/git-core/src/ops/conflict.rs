use super::{build_conflict_labels, ConflictResolution, ConflictSides};
use crate::diff::MAX_DIFF_BYTES;
use crate::error::{GitError, GitResult};
use crate::fingerprint::{head_ref, read_head_oid};
use crate::identity::{detect_ongoing_op, OngoingGitOp, RepoIdentity};
use crate::process::{safe_join_repo_path, GitRunner};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

fn stale() -> GitError {
    GitError::StalePlan {
        reason: "冲突已解决或文件内容已改变，请重新读取冲突".into(),
    }
}

fn text_only() -> GitError {
    GitError::Validation {
        message: "此冲突不是普通 UTF-8 文本，请用外部工具处理".into(),
    }
}

fn decode(bytes: Vec<u8>) -> GitResult<String> {
    if bytes.len() as u64 > MAX_DIFF_BYTES {
        return Err(GitError::LargeOrTruncatedDiff {
            size_bytes: bytes.len() as u64,
            lines: 0,
        });
    }
    if bytes.contains(&0) {
        return Err(text_only());
    }
    String::from_utf8(bytes).map_err(|_| text_only())
}

fn working_text(path: &Path) -> GitResult<Option<String>> {
    use std::io::Read;
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => {
            let mut buf = Vec::new();
            File::open(path)?.take(MAX_DIFF_BYTES + 1).read_to_end(&mut buf)?;
            decode(buf).map(Some)
        }
        Ok(_) => Err(text_only()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

struct Snapshot {
    version: String,
    stages: [Option<String>; 3],
    working: Option<String>,
    ongoing: OngoingGitOp,
}

impl Snapshot {
    fn read(r: &GitRunner, id: &RepoIdentity, path: &str) -> GitResult<Self> {
        let abs = safe_join_repo_path(&id.worktree_root, path)?;
        let raw = r
            .run_read(&id.worktree_root, &["ls-files", "--unmerged", "-z", "--", path], true, None)?
            .stdout;
        let mut stages: [Option<String>; 3] = Default::default();
        for row in raw.split(|b| *b == 0).filter(|s| !s.is_empty()) {
            let (meta, name) = std::str::from_utf8(row).map_err(|_| stale())?.split_once('\t').ok_or_else(stale)?;
            let mut fields = meta.split_ascii_whitespace();
            if name != path {
                return Err(stale());
            }
            if !matches!(fields.next(), Some("100644" | "100755")) {
                return Err(text_only());
            }
            let oid = fields.next().ok_or_else(stale)?;
            let slot = match fields.next() {
                Some("1") => 0,
                Some("2") => 1,
                Some("3") => 2,
                _ => return Err(stale()),
            };
            if stages[slot].replace(oid.to_owned()).is_some() {
                return Err(stale());
            }
        }
        // A missing side proves deletion only in a real modify/delete conflict.
        if stages.iter().flatten().count() < 2 {
            return Err(stale());
        }
        let ongoing = detect_ongoing_op(&id.git_dir);
        let working = working_text(&abs)?;
        let branch = head_ref(r, id)?;
        let head = read_head_oid(r, id)?.unwrap_or_default();
        let mut hash = Sha256::new();
        for part in [id.worktree_id.as_str(), path, &branch, &head, ongoing.as_label()] {
            hash.update(part.as_bytes());
            hash.update([0]);
        }
        hash.update(raw);
        hash.update([u8::from(working.is_some())]);
        if let Some(s) = &working {
            hash.update(s.as_bytes());
        }
        Ok(Self {
            version: hex::encode(hash.finalize()),
            stages,
            working,
            ongoing,
        })
    }
}

pub fn read_conflict_sides(r: &GitRunner, id: &RepoIdentity, path: &str) -> GitResult<ConflictSides> {
    let snap = Snapshot::read(r, id, path)?;
    let blob = |oid: &Option<String>| -> GitResult<Option<String>> {
        let Some(oid) = oid else { return Ok(None) };
        let (out, truncated) = r.run_read_capped(&id.worktree_root, &["cat-file", "blob", oid], MAX_DIFF_BYTES as usize, true, None)?;
        if truncated {
            return Err(GitError::LargeOrTruncatedDiff {
                size_bytes: MAX_DIFF_BYTES + 1,
                lines: 0,
            });
        }
        decode(out.stdout).map(Some)
    };
    let (ours_label, theirs_label) = build_conflict_labels(id, snap.ongoing);
    Ok(ConflictSides {
        version: snap.version,
        path: path.into(),
        ongoing_op: snap.ongoing,
        swapped_by_rebase: matches!(snap.ongoing, OngoingGitOp::Rebase | OngoingGitOp::RebaseInteractive),
        base_label: "共同基线 (Stage 1)".into(),
        ours_label,
        theirs_label,
        base_content: blob(&snap.stages[0])?,
        ours_content: blob(&snap.stages[1])?,
        theirs_content: blob(&snap.stages[2])?,
        working_content: snap.working.unwrap_or_default(),
    })
}

struct IndexLock(PathBuf);
impl Drop for IndexLock {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.0);
        }
    }
}

pub fn resolve_conflict(r: &GitRunner, id: &RepoIdentity, path: &str, res: ConflictResolution, version: &str) -> GitResult<()> {
    let abs = safe_join_repo_path(&id.worktree_root, path)?;
    let index = id.git_dir.join("index");
    let lock = id.git_dir.join("index.lock");
    // Keep Git's lock from the version check through publication. Commands update the candidate index.
    let mut file = OpenOptions::new().create_new(true).write(true).open(&lock).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            GitError::LockConflict {
                message: "Git 索引正由其他进程使用".into(),
            }
        } else {
            GitError::Io(e)
        }
    })?;
    let mut guard = IndexLock(lock);
    std::io::copy(&mut File::open(&index)?, &mut file)?;
    drop(file);
    let snap = Snapshot::read(r, id, path)?;
    if snap.version != version {
        return Err(stale());
    }
    let run = |args: &[&str]| r.run_write(Some(&id.worktree_root), args, Some(&guard.0), None, None);
    match res {
        ConflictResolution::AcceptOurs | ConflictResolution::AcceptTheirs => {
            let (idx, flag) = if matches!(res, ConflictResolution::AcceptOurs) {
                (1, "--ours")
            } else {
                (2, "--theirs")
            };
            if snap.stages[idx].is_some() {
                run(&["checkout", flag, "--", path])?;
                run(&["add", "--", path])?;
            } else {
                run(&["update-index", "--force-remove", "--", path])?;
                if working_text(&abs)? != snap.working {
                    return Err(stale());
                }
                if snap.working.is_some() {
                    fs::remove_file(&abs)?;
                }
            }
        }
        ConflictResolution::SaveContent { content } => {
            if let Some(p) = abs.parent() {
                fs::create_dir_all(p)?;
            }
            fs::write(&abs, decode(content.into_bytes())?)?;
            run(&["add", "--", path])?;
        }
    }
    fs::rename(&guard.0, index)?;
    guard.0.clear();
    Ok(())
}
