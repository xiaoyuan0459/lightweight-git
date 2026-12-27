use crate::error::GitResult;
use crate::fingerprint::compute_real_index_sha256;
use crate::identity::{detect_ongoing_op, OngoingGitOp, RepoIdentity};
use crate::process::{safe_join_repo_path, CancelToken, GitRunner};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::time::UNIX_EPOCH;

const MAX_FINGERPRINT_ENTRIES: usize = 500;
const MAX_FINGERPRINT_FILE_BYTES: u64 = 256 * 1024;
const MAX_FINGERPRINT_TOTAL_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Unmodified,
    Modified,
    Added,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    Untracked,
    Ignored,
    Conflicted,
}

impl ChangeKind {
    fn from_porcelain_char(c: char) -> Self {
        match c {
            'M' => Self::Modified,
            'A' => Self::Added,
            'D' => Self::Deleted,
            'R' => Self::Renamed,
            'C' => Self::Copied,
            'T' => Self::TypeChanged,
            '?' => Self::Untracked,
            '!' => Self::Ignored,
            'U' => Self::Conflicted,
            _ => Self::Unmodified,
        }
    }

    fn tag_byte(self) -> u8 {
        match self {
            Self::Unmodified => b'.',
            Self::Modified => b'M',
            Self::Added => b'A',
            Self::Deleted => b'D',
            Self::Renamed => b'R',
            Self::Copied => b'C',
            Self::TypeChanged => b'T',
            Self::Untracked => b'?',
            Self::Ignored => b'!',
            Self::Conflicted => b'U',
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChangeEntry {
    pub path: String,
    pub orig_path: Option<String>,
    pub index_status: ChangeKind,
    pub worktree_status: ChangeKind,
    pub is_staged: bool,
    pub is_unstaged: bool,
    pub is_mixed: bool,
    pub is_untracked: bool,
    #[serde(default)]
    pub is_ignored: bool,
    pub is_conflict: bool,
}

impl FileChangeEntry {
    fn simple(path: String, kind: ChangeKind, is_unstaged: bool, is_untracked: bool, is_ignored: bool, is_conflict: bool) -> Self {
        Self {
            path,
            orig_path: None,
            index_status: kind,
            worktree_status: kind,
            is_staged: false,
            is_unstaged,
            is_mixed: false,
            is_untracked,
            is_ignored,
            is_conflict,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoStatus {
    pub branch_oid: Option<String>,
    pub branch_head: String,
    pub detached: bool,
    pub unborn: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub ongoing_op: OngoingGitOp,
    pub entries: Vec<FileChangeEntry>,
    #[serde(default)]
    pub state_fingerprint: String,
}

impl RepoStatus {
    /// The old name can also appear as untracked, or be hidden by an ignore rule.
    pub fn removed_index_paths(&self) -> std::collections::HashSet<&str> {
        self.entries
            .iter()
            .filter_map(|e| match e.index_status {
                ChangeKind::Deleted => Some(e.path.as_str()),
                ChangeKind::Renamed => e.orig_path.as_deref(),
                _ => None,
            })
            .collect()
    }
}

pub fn read_status(runner: &GitRunner, identity: &RepoIdentity, untrusted: bool, cancel: Option<&CancelToken>) -> GitResult<RepoStatus> {
    read_status_with_options(runner, identity, untrusted, false, cancel)
}

pub fn read_status_with_options(
    runner: &GitRunner,
    identity: &RepoIdentity,
    untrusted: bool,
    include_ignored: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<RepoStatus> {
    let mut args = vec!["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=normal"];
    if include_ignored {
        args.push("--ignored=matching");
    }
    let out = runner.run_read(&identity.worktree_root, &args, untrusted, cancel)?;
    let mut status = parse_porcelain_v2_z(&out.stdout, detect_ongoing_op(&identity.git_dir))?;
    status.state_fingerprint = compute_status_fingerprint(identity, &status);
    Ok(status)
}

fn compute_status_fingerprint(identity: &RepoIdentity, status: &RepoStatus) -> String {
    let mut hasher = Sha256::new();
    hasher.update(status.branch_head.as_bytes());
    hasher.update([0]);
    hasher.update(status.branch_oid.as_deref().unwrap_or("<unborn>").as_bytes());
    hasher.update([0, u8::from(status.detached), u8::from(status.unborn)]);
    hasher.update(status.ongoing_op.as_label().as_bytes());
    hasher.update([0]);

    let index_path = identity.git_dir.join("index");
    match std::fs::metadata(&index_path) {
        Ok(meta) if meta.len() <= 4 * 1024 * 1024 => {
            if let Ok(idx_hash) = compute_real_index_sha256(identity) {
                hasher.update(idx_hash.as_bytes());
            } else {
                hasher.update(meta.len().to_le_bytes());
            }
        }
        Ok(meta) => {
            hasher.update(meta.len().to_le_bytes());
            if let Ok(mtime) = meta.modified() {
                if let Ok(dur) = mtime.duration_since(UNIX_EPOCH) {
                    hasher.update(dur.as_nanos().to_le_bytes());
                }
            }
        }
        Err(_) => hasher.update(b"<absent>"),
    }
    hasher.update([0]);

    let mut entries: Vec<&FileChangeEntry> = status.entries.iter().filter(|e| !e.is_ignored).collect();
    entries.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.orig_path.cmp(&b.orig_path)));
    hasher.update((entries.len() as u64).to_le_bytes());
    let mut remaining_budget = MAX_FINGERPRINT_TOTAL_BYTES;

    for entry in entries.into_iter().take(MAX_FINGERPRINT_ENTRIES) {
        hasher.update(entry.path.as_bytes());
        hasher.update([0]);
        if let Some(orig) = &entry.orig_path {
            hasher.update(orig.as_bytes());
        }
        hasher.update([
            0,
            entry.index_status.tag_byte(),
            entry.worktree_status.tag_byte(),
            u8::from(entry.is_staged),
            u8::from(entry.is_unstaged),
            u8::from(entry.is_untracked),
            u8::from(entry.is_conflict),
        ]);
        if !entry.path.ends_with('/') {
            if let Ok(abs) = safe_join_repo_path(&identity.worktree_root, &entry.path) {
                match std::fs::symlink_metadata(&abs) {
                    Err(_) => hasher.update(b"missing"),
                    Ok(meta) => {
                        let ft = meta.file_type();
                        if ft.is_symlink() {
                            hasher.update(b"sym");
                            if let Ok(target) = std::fs::read_link(&abs) {
                                hasher.update(target.to_string_lossy().as_bytes());
                            }
                        } else if ft.is_file() {
                            hasher.update(b"file");
                            hasher.update(meta.len().to_le_bytes());
                            if let Ok(mtime) = meta.modified() {
                                if let Ok(dur) = mtime.duration_since(UNIX_EPOCH) {
                                    hasher.update(dur.as_nanos().to_le_bytes());
                                }
                            }
                            if meta.len() <= MAX_FINGERPRINT_FILE_BYTES && remaining_budget >= meta.len() {
                                if let Ok(f) = std::fs::File::open(&abs) {
                                    let mut buf = Vec::with_capacity(meta.len() as usize);
                                    if f.take(MAX_FINGERPRINT_FILE_BYTES).read_to_end(&mut buf).is_ok() {
                                        hasher.update(&buf);
                                        remaining_budget = remaining_budget.saturating_sub(buf.len() as u64);
                                    }
                                }
                            }
                        } else if ft.is_dir() {
                            hasher.update(b"dir");
                            if let Ok(mtime) = meta.modified() {
                                if let Ok(dur) = mtime.duration_since(UNIX_EPOCH) {
                                    hasher.update(dur.as_nanos().to_le_bytes());
                                }
                            }
                        }
                    }
                }
            }
        }
        hasher.update([0xff]);
    }
    hex::encode(hasher.finalize())
}

pub fn expand_untracked_dir(
    runner: &GitRunner,
    identity: &RepoIdentity,
    dir_prefix: &str,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<Vec<FileChangeEntry>> {
    let clean = dir_prefix.trim_end_matches('/');
    let out = runner.run_read(
        &identity.worktree_root,
        &["ls-files", "--others", "--exclude-standard", "-z", "--", clean],
        untrusted,
        cancel,
    )?;
    Ok(out
        .stdout
        .split(|&b| b == 0)
        .filter(|raw| !raw.is_empty())
        .map(|raw| {
            FileChangeEntry::simple(
                String::from_utf8_lossy(raw).into_owned(),
                ChangeKind::Untracked,
                false,
                true,
                false,
                false,
            )
        })
        .collect())
}

pub fn parse_porcelain_v2_z(bytes: &[u8], ongoing_op: OngoingGitOp) -> GitResult<RepoStatus> {
    let (mut branch_oid, mut branch_head, mut detached, mut unborn, mut upstream, mut ahead, mut behind) =
        (None, String::from("(unknown)"), false, false, None, 0u32, 0u32);
    let mut entries = Vec::new();
    let records: Vec<&[u8]> = bytes.split(|&b| b == 0).collect();
    let mut idx = 0;

    while idx < records.len() {
        let rec = records[idx];
        idx += 1;
        if rec.is_empty() {
            continue;
        }
        let line = String::from_utf8_lossy(rec);
        if let Some(rest) = line.strip_prefix("# ") {
            if let Some(oid) = rest.strip_prefix("branch.oid ") {
                if oid == "(initial)" {
                    unborn = true;
                    branch_oid = None;
                } else {
                    branch_oid = Some(oid.to_string());
                }
            } else if let Some(head) = rest.strip_prefix("branch.head ") {
                detached = head == "(detached)";
                branch_head = head.to_string();
            } else if let Some(up) = rest.strip_prefix("branch.upstream ") {
                upstream = Some(up.to_string());
            } else if let Some(ab) = rest.strip_prefix("branch.ab ") {
                for part in ab.split_whitespace() {
                    if let Some(a) = part.strip_prefix('+') {
                        ahead = a.parse().unwrap_or(0);
                    } else if let Some(b) = part.strip_prefix('-') {
                        behind = b.parse().unwrap_or(0);
                    }
                }
            }
        } else if let Some(path) = line.strip_prefix("? ") {
            entries.push(FileChangeEntry::simple(
                path.to_string(),
                ChangeKind::Untracked,
                false,
                true,
                false,
                false,
            ));
        } else if let Some(path) = line.strip_prefix("! ") {
            entries.push(FileChangeEntry::simple(
                path.to_string(),
                ChangeKind::Ignored,
                false,
                false,
                true,
                false,
            ));
        } else if let Some(rest) = line.strip_prefix("1 ") {
            let parts: Vec<&str> = rest.splitn(8, ' ').collect();
            if parts.len() == 8 {
                entries.push(build_tracked_entry(parts[0], parts[7].to_string(), None));
            }
        } else if let Some(rest) = line.strip_prefix("2 ") {
            let parts: Vec<&str> = rest.splitn(9, ' ').collect();
            if parts.len() == 9 {
                let orig = if idx < records.len() && !records[idx].is_empty() {
                    let s = String::from_utf8_lossy(records[idx]).into_owned();
                    idx += 1;
                    Some(s)
                } else {
                    None
                };
                entries.push(build_tracked_entry(parts[0], parts[8].to_string(), orig));
            }
        } else if let Some(rest) = line.strip_prefix("u ") {
            let parts: Vec<&str> = rest.splitn(10, ' ').collect();
            if parts.len() == 10 {
                entries.push(FileChangeEntry::simple(
                    parts[9].to_string(),
                    ChangeKind::Conflicted,
                    true,
                    false,
                    false,
                    true,
                ));
            }
        }
    }

    Ok(RepoStatus {
        branch_oid,
        branch_head,
        detached,
        unborn,
        upstream,
        ahead,
        behind,
        ongoing_op,
        entries,
        state_fingerprint: String::new(),
    })
}

fn build_tracked_entry(xy: &str, path: String, orig_path: Option<String>) -> FileChangeEntry {
    let mut chars = xy.chars();
    let x = chars.next().unwrap_or('.');
    let y = chars.next().unwrap_or('.');
    let is_staged = x != '.';
    let is_unstaged = y != '.';
    FileChangeEntry {
        path,
        orig_path,
        index_status: ChangeKind::from_porcelain_char(x),
        worktree_status: ChangeKind::from_porcelain_char(y),
        is_staged,
        is_unstaged,
        is_mixed: is_staged && is_unstaged,
        is_untracked: false,
        is_ignored: false,
        is_conflict: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::resolve_identity;
    use crate::process::GitEnvConfig;
    use tempfile::TempDir;

    #[test]
    fn status_fingerprint_changes_on_same_length_reedit_of_modified_file() {
        let temp = TempDir::new().unwrap();
        let cfg = temp.path().join("empty.gitconfig");
        std::fs::write(&cfg, "").unwrap();
        let runner = GitRunner::with_env(GitEnvConfig {
            extra_env: vec![
                ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
                ("GIT_CONFIG_GLOBAL".into(), cfg.display().to_string()),
                ("GIT_AUTHOR_NAME".into(), "Tester".into()),
                ("GIT_AUTHOR_EMAIL".into(), "t@example.com".into()),
                ("GIT_COMMITTER_NAME".into(), "Tester".into()),
                ("GIT_COMMITTER_EMAIL".into(), "t@example.com".into()),
            ],
            remove_env: Vec::new(),
        });
        let repo = temp.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        runner.run_write(Some(&repo), &["init", "-b", "main"], None, None, None).unwrap();
        std::fs::write(repo.join("f.txt"), "old\n").unwrap();
        runner.run_write(Some(&repo), &["add", "f.txt"], None, None, None).unwrap();
        runner.run_write(Some(&repo), &["commit", "-m", "init"], None, None, None).unwrap();
        let id = resolve_identity(&runner, &repo, false).unwrap();

        std::fs::write(repo.join("f.txt"), "aaa\n").unwrap();
        let first = read_status(&runner, &id, false, None).unwrap();
        std::fs::write(repo.join("f.txt"), "bbb\n").unwrap();
        let second = read_status(&runner, &id, false, None).unwrap();

        assert!(!first.state_fingerprint.is_empty());
        assert_ne!(first.state_fingerprint, second.state_fingerprint);
    }
}
