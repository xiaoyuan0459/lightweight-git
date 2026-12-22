use crate::error::{GitError, GitResult};
use crate::identity::{read_head_oid_fast, RepoIdentity};
use crate::process::{safe_join_repo_path, GitRunner};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathFingerprint {
    pub worktree_exists: bool,
    pub worktree_sha256: Option<String>,
    pub staged_blob_oid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeFingerprint {
    pub worktree_id: String,
    pub head_ref: String,
    pub head_oid: Option<String>,
    pub real_index_sha256: String,
    pub paths: BTreeMap<String, PathFingerprint>,
}

struct ParsedIndex {
    logical_sha256: String,
    /// Map from repo-relative path -> formatted sorted stage entries `"<mode>:<oid>:<stage>,..."`.
    entries: HashMap<String, String>,
}

/// Parses Git's binary DIRC v2/v3 index in memory (~0.1 ms, zero Git spawns).
/// Returns `None` for v4, split-index, or SHA-256 repos so callers fall back to a single batched `ls-files`.
fn parse_dirc_v2_v3(bytes: &[u8]) -> Option<ParsedIndex> {
    if bytes.len() < 12 || &bytes[0..4] != b"DIRC" {
        return None;
    }
    let version = u32::from_be_bytes(bytes[4..8].try_into().ok()?);
    if version != 2 && version != 3 {
        return None;
    }
    let count = u32::from_be_bytes(bytes[8..12].try_into().ok()?) as usize;
    let mut pos = 12usize;
    let mut by_path: HashMap<String, Vec<(u8, u32, String)>> = HashMap::with_capacity(count);
    let mut logical_hasher = Sha256::new();

    for _ in 0..count {
        if pos + 62 > bytes.len() {
            return None;
        }
        let entry_start = pos;
        let mode = u32::from_be_bytes(bytes[pos + 24..pos + 28].try_into().ok()?);
        let oid = hex::encode(&bytes[pos + 40..pos + 60]);
        let flags = u16::from_be_bytes(bytes[pos + 60..pos + 62].try_into().ok()?);
        let stage = ((flags >> 12) & 0x3) as u8;
        let extended = version == 3 && (flags & 0x4000) != 0;
        pos += 62;
        if extended {
            if pos + 2 > bytes.len() {
                return None;
            }
            pos += 2;
        }
        let nul_rel = bytes[pos..].iter().position(|&b| b == 0)?;
        let path = String::from_utf8_lossy(&bytes[pos..pos + nul_rel]).into_owned();
        pos += nul_rel + 1;
        // Pad to 8-byte alignment from `entry_start`.
        let rem = (pos - entry_start) % 8;
        if rem != 0 {
            pos += 8 - rem;
        }
        if pos > bytes.len() {
            return None;
        }

        logical_hasher.update(path.as_bytes());
        logical_hasher.update([0, stage]);
        logical_hasher.update(mode.to_be_bytes());
        logical_hasher.update(oid.as_bytes());
        by_path.entry(path).or_default().push((stage, mode, oid));
    }

    // Abort pure-Rust path if a split-index (`link`) extension is present.
    let mut ext_pos = pos;
    while ext_pos + 8 <= bytes.len().saturating_sub(20) {
        let sig = &bytes[ext_pos..ext_pos + 4];
        if sig == b"link" {
            return None;
        }
        let ext_len = u32::from_be_bytes(bytes[ext_pos + 4..ext_pos + 8].try_into().ok()?) as usize;
        ext_pos = ext_pos.checked_add(8)?.checked_add(ext_len)?;
    }

    let entries = by_path
        .into_iter()
        .map(|(p, mut v)| {
            v.sort_by_key(|(stage, _, _)| *stage);
            let formatted = v
                .into_iter()
                .map(|(s, m, o)| format!("{m:o}:{o}:{s}"))
                .collect::<Vec<_>>()
                .join(",");
            (p, formatted)
        })
        .collect();

    Some(ParsedIndex {
        logical_sha256: hex::encode(logical_hasher.finalize()),
        entries,
    })
}

pub fn compute_real_index_sha256(identity: &RepoIdentity) -> GitResult<String> {
    let index_path = identity.git_dir.join("index");
    if !index_path.exists() {
        return Ok("<absent>".to_string());
    }
    let bytes = std::fs::read(&index_path)?;
    if let Some(parsed) = parse_dirc_v2_v3(&bytes) {
        return Ok(parsed.logical_sha256);
    }
    Ok(sha256_hex(&bytes))
}

pub fn read_head_oid(runner: &GitRunner, identity: &RepoIdentity) -> GitResult<Option<String>> {
    if !runner.has_git_dir_override() {
        if let Some(fast) = read_head_oid_fast(identity) {
            return Ok(fast);
        }
    }
    match runner.run_read(&identity.worktree_root, &["rev-parse", "--verify", "-q", "HEAD"], false, None) {
        Ok(out) => {
            let trimmed = out.stdout_lossy().trim().to_string();
            Ok((!trimmed.is_empty()).then_some(trimmed))
        }
        Err(GitError::CommandFailed { exit_code: Some(1), .. }) => Ok(None),
        Err(other) => Err(other),
    }
}

pub fn head_ref(runner: &GitRunner, identity: &RepoIdentity) -> GitResult<String> {
    match runner.run_read(&identity.worktree_root, &["symbolic-ref", "--quiet", "HEAD"], false, None) {
        Ok(out) => String::from_utf8(out.stdout)
            .map(|s| s.trim_end().into())
            .map_err(|_| GitError::Validation {
                message: "无法安全解析当前分支名".into(),
            }),
        Err(GitError::CommandFailed { exit_code: Some(1), .. }) => Ok("HEAD".into()),
        Err(e) => Err(e),
    }
}

pub fn capture_fingerprint(runner: &GitRunner, identity: &RepoIdentity, tracked_paths: &[String]) -> GitResult<WorktreeFingerprint> {
    let head_oid = read_head_oid(runner, identity)?;
    let index_path = identity.git_dir.join("index");
    let (real_index_sha256, staged_map) = if !index_path.exists() {
        ("<absent>".to_string(), HashMap::new())
    } else {
        let bytes = std::fs::read(&index_path)?;
        if let Some(parsed) = parse_dirc_v2_v3(&bytes) {
            (parsed.logical_sha256, parsed.entries)
        } else {
            (sha256_hex(&bytes), read_staged_batch_via_git(runner, identity, tracked_paths)?)
        }
    };

    let mut paths = BTreeMap::new();
    for rel in tracked_paths {
        let abs = safe_join_repo_path(&identity.worktree_root, rel)?;
        let (worktree_exists, worktree_sha256) = hash_worktree_entry(&abs)?;
        let clean_key = rel.trim_end_matches('/');
        let staged_blob_oid = staged_map.get(clean_key).or_else(|| staged_map.get(rel)).cloned();
        paths.insert(
            rel.clone(),
            PathFingerprint {
                worktree_exists,
                worktree_sha256,
                staged_blob_oid,
            },
        );
    }

    Ok(WorktreeFingerprint {
        worktree_id: identity.worktree_id.clone(),
        head_ref: head_ref(runner, identity)?,
        head_oid,
        real_index_sha256,
        paths,
    })
}

pub fn verify_fingerprint(runner: &GitRunner, identity: &RepoIdentity, expected: &WorktreeFingerprint) -> Result<(), String> {
    let keys: Vec<String> = expected.paths.keys().cloned().collect();
    let current = capture_fingerprint(runner, identity, &keys).map_err(|e| e.to_string())?;

    if current.worktree_id != expected.worktree_id || current.head_ref != expected.head_ref {
        return Err("目标 Worktree 工作区或 HEAD 分支已变化".into());
    }
    if current.head_oid != expected.head_oid {
        return Err("HEAD 引用已变化".to_string());
    }
    if current.real_index_sha256 != expected.real_index_sha256 {
        return Err("Git 索引区已被外部进程修改".to_string());
    }
    for (path, exp) in &expected.paths {
        if current.paths.get(path) != Some(exp) {
            return Err(format!("文件 {path} 的内容或索引状态已发生变化"));
        }
    }
    Ok(())
}

fn hash_worktree_entry(abs: &Path) -> GitResult<(bool, Option<String>)> {
    let meta = match std::fs::symlink_metadata(abs) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((false, None)),
        Err(e) => return Err(e.into()),
    };
    let ft = meta.file_type();
    if ft.is_symlink() {
        let target = std::fs::read_link(abs)?;
        let mut hasher = Sha256::new();
        hasher.update(b"symlink:");
        hasher.update(target.to_string_lossy().as_bytes());
        return Ok((true, Some(hex::encode(hasher.finalize()))));
    }
    if ft.is_file() {
        let mut hasher = Sha256::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let exec_bit = u8::from((meta.permissions().mode() & 0o111) != 0);
            hasher.update([b'f', exec_bit]);
        }
        let mut file = std::fs::File::open(abs)?;
        std::io::copy(&mut file, &mut hasher)?;
        return Ok((true, Some(hex::encode(hasher.finalize()))));
    }
    if ft.is_dir() {
        let mut entries = Vec::new();
        collect_dir_hashes(abs, "", &mut entries)?;
        entries.sort();
        let mut hasher = Sha256::new();
        hasher.update(b"dir:");
        for (rel, digest) in entries {
            hasher.update(rel.as_bytes());
            hasher.update([0]);
            hasher.update(digest.as_bytes());
            hasher.update([0]);
        }
        return Ok((true, Some(hex::encode(hasher.finalize()))));
    }
    Ok((false, None))
}

fn collect_dir_hashes(dir: &Path, prefix: &str, out: &mut Vec<(String, String)>) -> GitResult<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".git" {
            continue;
        }
        let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)?;
        if meta.file_type().is_dir() {
            collect_dir_hashes(&path, &rel, out)?;
        } else if let (_, Some(h)) = hash_worktree_entry(&path)? {
            out.push((rel, h));
        }
    }
    Ok(())
}

fn read_staged_batch_via_git(runner: &GitRunner, identity: &RepoIdentity, tracked_paths: &[String]) -> GitResult<HashMap<String, String>> {
    if tracked_paths.is_empty() {
        return Ok(HashMap::new());
    }
    let mut args = vec!["ls-files", "-s", "-z", "--"];
    for p in tracked_paths {
        args.push(p.as_str());
    }
    let out = runner.run_read(&identity.worktree_root, &args, false, None)?;
    let mut by_path: HashMap<String, Vec<String>> = HashMap::new();
    for raw in out.stdout.split(|&b| b == 0).filter(|s| !s.is_empty()) {
        let line = String::from_utf8_lossy(raw);
        if let Some((meta, file)) = line.split_once('\t') {
            let cols: Vec<&str> = meta.split_whitespace().collect();
            if cols.len() >= 3 {
                by_path
                    .entry(file.to_string())
                    .or_default()
                    .push(format!("{}:{}:{}", cols[0], cols[1], cols[2]));
            }
        }
    }
    Ok(by_path.into_iter().map(|(k, v)| (k, v.join(","))).collect())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}
