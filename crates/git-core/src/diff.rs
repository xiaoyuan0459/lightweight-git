use crate::error::{GitError, GitResult};
use crate::fingerprint::read_head_oid;
use crate::identity::RepoIdentity;
use crate::process::{safe_join_repo_path, CancelToken, GitRunner};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_DIFF_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_DIFF_LINES: usize = 20_000;
const DIFF_BASE: &[&str] = &["diff", "--unified=3", "--no-color", "--no-ext-diff", "--no-textconv"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum DiffTarget {
    WorktreeVsHead {
        path: String,
    },
    IndexVsHead {
        path: String,
    },
    WorktreeVsIndex {
        path: String,
    },
    Untracked {
        path: String,
    },
    CommitVsParent {
        commit_oid: String,
        parent_oid: Option<String>,
        path: String,
    },
    RevisionRange {
        base_oid: String,
        target_oid: String,
        path: String,
    },
}

impl DiffTarget {
    pub fn path(&self) -> &str {
        match self {
            Self::WorktreeVsHead { path }
            | Self::IndexVsHead { path }
            | Self::WorktreeVsIndex { path }
            | Self::Untracked { path }
            | Self::CommitVsParent { path, .. }
            | Self::RevisionRange { path, .. } => path,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffLineKind {
    Context,
    Add,
    Delete,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_newline: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub id: String,
    pub header: String,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<DiffLine>,
    #[serde(default, skip_serializing)]
    pub raw_hunk: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffResult {
    pub path: String,
    pub target: DiffTarget,
    pub read_only: bool,
    pub is_binary: bool,
    pub is_truncated: bool,
    pub truncate_reason: Option<String>,
    pub file_size_bytes: u64,
    pub line_count: usize,
    pub is_new_file: bool,
    pub is_deleted_file: bool,
    pub file_header: String,
    pub hunks: Vec<DiffHunk>,
}

pub fn read_diff(
    runner: &GitRunner,
    id: &RepoIdentity,
    target: &DiffTarget,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<DiffResult> {
    let path = target.path();
    let mut args: Vec<&str> = DIFF_BASE.to_vec();
    let (read_only, reported_size) = match target {
        DiffTarget::Untracked { .. } => return read_untracked_diff(id, target, path),
        DiffTarget::WorktreeVsHead { .. } => {
            if read_head_oid(runner, id)?.is_none() {
                return read_untracked_diff(id, target, path);
            }
            let sz = worktree_file_len(id, path);
            if sz > MAX_DIFF_BYTES {
                return Ok(truncated_result(
                    path,
                    target,
                    false,
                    sz,
                    0,
                    format!("文件体积超过 {} MiB 安全预览上限", MAX_DIFF_BYTES / (1024 * 1024)),
                ));
            }
            args.extend(["HEAD", "--", path]);
            (false, sz)
        }
        DiffTarget::IndexVsHead { .. } => {
            args.push("--cached");
            if read_head_oid(runner, id)?.is_some() {
                args.push("HEAD");
            }
            args.extend(["--", path]);
            (false, 0)
        }
        DiffTarget::WorktreeVsIndex { .. } => {
            let sz = worktree_file_len(id, path);
            if sz > MAX_DIFF_BYTES {
                return Ok(truncated_result(
                    path,
                    target,
                    false,
                    sz,
                    0,
                    format!("文件体积超过 {} MiB 安全预览上限", MAX_DIFF_BYTES / (1024 * 1024)),
                ));
            }
            args.extend(["--", path]);
            (false, sz)
        }
        DiffTarget::CommitVsParent {
            commit_oid, parent_oid, ..
        } => {
            match parent_oid {
                Some(p) => args.extend([p.as_str(), commit_oid.as_str(), "--", path]),
                None => {
                    args = vec![
                        "diff-tree",
                        "--root",
                        "-p",
                        "--unified=3",
                        "--no-color",
                        "--no-ext-diff",
                        "--no-textconv",
                        commit_oid.as_str(),
                        "--",
                        path,
                    ]
                }
            }
            (true, 0)
        }
        DiffTarget::RevisionRange { base_oid, target_oid, .. } => {
            args.extend([base_oid.as_str(), target_oid.as_str(), "--", path]);
            (true, 0)
        }
    };

    let (raw, capped) = runner.run_read_capped(&id.worktree_root, &args, MAX_DIFF_BYTES as usize, untrusted, cancel)?;
    if capped {
        return Ok(truncated_result(
            path,
            target,
            read_only,
            reported_size.max(MAX_DIFF_BYTES + 1),
            0,
            format!("Diff 输出超过 {} MiB 安全上限", MAX_DIFF_BYTES / (1024 * 1024)),
        ));
    }
    let size = if reported_size > 0 {
        reported_size
    } else {
        raw.stdout.len() as u64
    };
    parse_unified_diff(path, target, read_only, &raw.stdout, size)
}

pub fn read_combined_diffs_batched(
    runner: &GitRunner,
    id: &RepoIdentity,
    targets: &[DiffTarget],
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<Vec<DiffResult>> {
    if targets.len() <= 2 {
        return targets.iter().map(|t| read_diff(runner, id, t, untrusted, cancel)).collect();
    }
    let base = || DIFF_BASE.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
    let prefix: Option<(Vec<String>, bool)> = match &targets[0] {
        DiffTarget::WorktreeVsHead { .. }
            if targets.iter().all(|t| matches!(t, DiffTarget::WorktreeVsHead { .. })) && read_head_oid(runner, id)?.is_some() =>
        {
            let mut v = base();
            v.push("HEAD".into());
            Some((v, false))
        }
        DiffTarget::WorktreeVsIndex { .. } if targets.iter().all(|t| matches!(t, DiffTarget::WorktreeVsIndex { .. })) => {
            Some((base(), false))
        }
        DiffTarget::IndexVsHead { .. } if targets.iter().all(|t| matches!(t, DiffTarget::IndexVsHead { .. })) => {
            let mut v = base();
            v.push("--cached".into());
            if read_head_oid(runner, id)?.is_some() {
                v.push("HEAD".into());
            }
            Some((v, false))
        }
        DiffTarget::CommitVsParent {
            commit_oid,
            parent_oid: Some(par),
            ..
        } if targets
            .iter()
            .all(|t| matches!(t, DiffTarget::CommitVsParent { commit_oid: c, parent_oid: Some(p), .. } if c == commit_oid && p == par)) =>
        {
            let mut v = base();
            v.extend([par.clone(), commit_oid.clone()]);
            Some((v, true))
        }
        DiffTarget::RevisionRange { base_oid, target_oid, .. }
            if targets.iter().all(
                |t| matches!(t, DiffTarget::RevisionRange { base_oid: b, target_oid: tg, .. } if b == base_oid && tg == target_oid),
            ) =>
        {
            let mut v = base();
            v.extend([base_oid.clone(), target_oid.clone()]);
            Some((v, true))
        }
        _ => None,
    };

    if let Some((base_args, read_only)) = prefix {
        let mut args: Vec<&str> = base_args.iter().map(String::as_str).collect();
        args.push("--");
        args.extend(targets.iter().map(DiffTarget::path));
        if let Ok((out, false)) = runner.run_read_capped(
            &id.worktree_root,
            &args,
            (MAX_DIFF_BYTES as usize).saturating_mul(4),
            untrusted,
            cancel,
        ) {
            let by_path = split_multi_file_diff(&out.stdout);
            return targets
                .iter()
                .map(|t| {
                    let c = by_path.get(t.path()).map_or(&[][..], Vec::as_slice);
                    parse_unified_diff(t.path(), t, read_only, c, c.len() as u64)
                })
                .collect();
        }
    }
    targets.iter().map(|t| read_diff(runner, id, t, untrusted, cancel)).collect()
}

fn split_multi_file_diff(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let (mut map, mut cur_path, mut cur_buf) = (BTreeMap::new(), None::<String>, Vec::new());
    for line in bytes.split_inclusive(|&b| b == b'\n') {
        if line.starts_with(b"diff --git ") {
            if let Some(p) = cur_path.take() {
                map.insert(p, std::mem::take(&mut cur_buf));
            }
            let text = String::from_utf8_lossy(line);
            cur_path = text
                .trim_end_matches(['\r', '\n'])
                .strip_prefix("diff --git a/")
                .and_then(|r| r.split_once(" b/"))
                .map(|(_, b)| b.into());
        }
        if cur_path.is_some() {
            cur_buf.extend_from_slice(line);
        }
    }
    if let Some(p) = cur_path {
        map.insert(p, cur_buf);
    }
    map
}

fn read_untracked_diff(id: &RepoIdentity, target: &DiffTarget, path: &str) -> GitResult<DiffResult> {
    let abs = safe_join_repo_path(&id.worktree_root, path)?;
    let size = std::fs::metadata(&abs)?.len();
    if size > MAX_DIFF_BYTES {
        return Ok(truncated_result(
            path,
            target,
            false,
            size,
            0,
            format!("未跟踪文件体积超过 {} MiB 安全预览上限", MAX_DIFF_BYTES / (1024 * 1024)),
        ));
    }
    let bytes = std::fs::read(&abs)?;
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return Ok(binary_result(path, target, false, size));
    }
    let text = String::from_utf8_lossy(&bytes);
    let raw_lines: Vec<&str> = text.lines().collect();
    if raw_lines.len() > MAX_DIFF_LINES {
        return Ok(truncated_result(
            path,
            target,
            false,
            size,
            raw_lines.len(),
            format!("未跟踪文件行数超过 {MAX_DIFF_LINES} 行安全预览上限"),
        ));
    }
    let count = raw_lines.len() as u32;
    let header = format!("@@ -0,0 +1,{count} @@");
    let no_nl = !bytes.is_empty() && !bytes.ends_with(b"\n");
    let mut lines = Vec::with_capacity(raw_lines.len());
    let mut raw_hunk = format!("{header}\n");
    for (idx, line) in raw_lines.iter().enumerate() {
        let last_no_nl = no_nl && idx + 1 == raw_lines.len();
        lines.push(DiffLine {
            kind: DiffLineKind::Add,
            old_line: None,
            new_line: Some((idx + 1) as u32),
            text: (*line).into(),
            no_newline: last_no_nl,
        });
        raw_hunk.push('+');
        raw_hunk.push_str(line);
        raw_hunk.push('\n');
        if last_no_nl {
            raw_hunk.push_str("\\ No newline at end of file\n");
        }
    }
    let file_header = format!("diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n");
    let hunks = if lines.is_empty() {
        Vec::new()
    } else {
        vec![DiffHunk {
            id: hash_hunk(&header, &raw_hunk),
            header,
            old_start: 0,
            old_lines: 0,
            new_start: 1,
            new_lines: count,
            lines,
            raw_hunk,
        }]
    };
    Ok(DiffResult {
        path: path.into(),
        target: target.clone(),
        read_only: false,
        is_binary: false,
        is_truncated: false,
        truncate_reason: None,
        file_size_bytes: size,
        line_count: raw_lines.len(),
        is_new_file: true,
        is_deleted_file: false,
        file_header,
        hunks,
    })
}

pub fn parse_unified_diff(path: &str, target: &DiffTarget, read_only: bool, raw_bytes: &[u8], reported_size: u64) -> GitResult<DiffResult> {
    if raw_bytes.len() as u64 > MAX_DIFF_BYTES {
        return Ok(truncated_result(
            path,
            target,
            read_only,
            raw_bytes.len() as u64,
            0,
            format!("Diff 输出超过 {} MiB 安全上限", MAX_DIFF_BYTES / (1024 * 1024)),
        ));
    }
    let text = String::from_utf8_lossy(raw_bytes);
    let all_lines: Vec<&str> = text.split_inclusive('\n').collect();
    if all_lines.len() > MAX_DIFF_LINES {
        return Ok(truncated_result(
            path,
            target,
            read_only,
            reported_size.max(raw_bytes.len() as u64),
            all_lines.len(),
            format!("Diff 行数超过 {MAX_DIFF_LINES} 行安全上限"),
        ));
    }

    let (mut file_header, mut in_header, mut is_binary, mut is_new_file, mut is_deleted_file) = (String::new(), true, false, false, false);
    let (mut hunks, mut cur_header, mut cur_raw, mut cur_lines) = (Vec::new(), String::new(), String::new(), Vec::new());
    let (mut os, mut ol, mut ns, mut nl, mut old_c, mut new_c, mut total) = (0u32, 0u32, 0u32, 0u32, 0u32, 0u32, 0usize);

    let flush = |hunks: &mut Vec<DiffHunk>, ch: &mut String, cr: &mut String, cl: &mut Vec<DiffLine>, os, ol, ns, nl| {
        if !ch.is_empty() {
            hunks.push(DiffHunk {
                id: hash_hunk(ch, cr),
                header: std::mem::take(ch),
                old_start: os,
                old_lines: ol,
                new_start: ns,
                new_lines: nl,
                lines: std::mem::take(cl),
                raw_hunk: std::mem::take(cr),
            });
        }
    };

    for raw in all_lines {
        let s = raw.strip_suffix('\n').unwrap_or(raw);
        if s.starts_with("Binary files ") || s == "GIT binary patch" {
            is_binary = true;
        }
        if s.starts_with("@@ ") {
            in_header = false;
            flush(&mut hunks, &mut cur_header, &mut cur_raw, &mut cur_lines, os, ol, ns, nl);
            if let Some((a, b, c, d)) = parse_hunk_header(s) {
                (os, ol, ns, nl, old_c, new_c) = (a, b, c, d, a, c);
            }
            cur_header = s.into();
            cur_raw.push_str(raw);
            if !raw.ends_with('\n') {
                cur_raw.push('\n');
            }
            continue;
        }
        if in_header {
            if file_header.is_empty() && !s.starts_with("diff --git") && s.len() >= 40 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            is_new_file |= s.starts_with("new file mode ");
            is_deleted_file |= s.starts_with("deleted file mode ");
            file_header.push_str(raw);
            if !raw.ends_with('\n') {
                file_header.push('\n');
            }
            continue;
        }
        cur_raw.push_str(raw);
        if let Some(body) = s.strip_prefix('+') {
            cur_lines.push(DiffLine {
                kind: DiffLineKind::Add,
                old_line: None,
                new_line: Some(new_c),
                text: body.into(),
                no_newline: false,
            });
            new_c += 1;
            total += 1;
        } else if let Some(body) = s.strip_prefix('-') {
            cur_lines.push(DiffLine {
                kind: DiffLineKind::Delete,
                old_line: Some(old_c),
                new_line: None,
                text: body.into(),
                no_newline: false,
            });
            old_c += 1;
            total += 1;
        } else if let Some(body) = s.strip_prefix(' ') {
            cur_lines.push(DiffLine {
                kind: DiffLineKind::Context,
                old_line: Some(old_c),
                new_line: Some(new_c),
                text: body.into(),
                no_newline: false,
            });
            old_c += 1;
            new_c += 1;
            total += 1;
        } else if s.starts_with('\\') {
            if let Some(last) = cur_lines.last_mut() {
                last.no_newline = true;
            }
        }
    }
    flush(&mut hunks, &mut cur_header, &mut cur_raw, &mut cur_lines, os, ol, ns, nl);
    if is_binary {
        return Ok(binary_result(path, target, read_only, reported_size));
    }
    Ok(DiffResult {
        path: path.into(),
        target: target.clone(),
        read_only,
        is_binary: false,
        is_truncated: false,
        truncate_reason: None,
        file_size_bytes: reported_size,
        line_count: total,
        is_new_file,
        is_deleted_file,
        file_header,
        hunks,
    })
}

fn validate_patchable(d: &DiffResult) -> GitResult<()> {
    if d.is_truncated {
        return Err(GitError::LargeOrTruncatedDiff {
            size_bytes: d.file_size_bytes,
            lines: d.line_count,
        });
    }
    if d.is_binary {
        return Err(GitError::Validation {
            message: format!("Cannot build patch for binary file {}", d.path),
        });
    }
    if d.file_header.is_empty() {
        return Err(GitError::Validation {
            message: format!("Missing unified diff header for {}", d.path),
        });
    }
    Ok(())
}

pub fn build_selected_hunks_patch(diff: &DiffResult, ids: &[String]) -> GitResult<String> {
    validate_patchable(diff)?;
    let (mut patch, mut matched) = (diff.file_header.clone(), 0usize);
    for h in &diff.hunks {
        if ids.iter().any(|id| id == &h.id) {
            patch.push_str(&h.raw_hunk);
            if !patch.ends_with('\n') {
                patch.push('\n');
            }
            matched += 1;
        }
    }
    if matched == 0 || matched != ids.len() {
        return Err(GitError::Validation {
            message: format!("Selected hunks no longer exist in {}", diff.path),
        });
    }
    Ok(patch)
}

pub fn build_selected_lines_patch(diff: &DiffResult, sel: &BTreeMap<String, Vec<usize>>) -> GitResult<String> {
    build_selected_lines_patch_dir(diff, sel, false)
}

pub fn build_selected_lines_patch_dir(diff: &DiffResult, sel: &BTreeMap<String, Vec<usize>>, reverse: bool) -> GitResult<String> {
    validate_patchable(diff)?;
    for (id, indexes) in sel {
        let Some(h) = diff.hunks.iter().find(|h| &h.id == id) else {
            return Err(GitError::StalePlan {
                reason: "选中的代码块已变化".into(),
            });
        };
        if indexes
            .iter()
            .any(|i| h.lines.get(*i).is_none_or(|l| l.kind == DiffLineKind::Context))
        {
            return Err(GitError::StalePlan {
                reason: "选中的变更行已变化".into(),
            });
        }
    }
    let (mut patch, mut delta, mut picked_any) = (diff.file_header.clone(), 0isize, false);
    for hunk in &diff.hunks {
        let Some(idxs) = sel.get(&hunk.id) else { continue };
        let set: BTreeSet<usize> = idxs.iter().copied().collect();
        if !hunk
            .lines
            .iter()
            .enumerate()
            .any(|(i, l)| set.contains(&i) && l.kind != DiffLineKind::Context)
        {
            continue;
        }
        let (mut body, mut oc, mut nc) = (String::new(), 0u32, 0u32);
        let push = |b: &mut String, pfx: char, l: &DiffLine| {
            b.push(pfx);
            b.push_str(&l.text);
            b.push('\n');
            if l.no_newline {
                b.push_str("\\ No newline at end of file\n");
            }
        };
        for (i, l) in hunk.lines.iter().enumerate() {
            match (reverse, l.kind, set.contains(&i)) {
                (_, DiffLineKind::Context, _) | (false, DiffLineKind::Delete, false) | (true, DiffLineKind::Add, false) => {
                    push(&mut body, ' ', l);
                    oc += 1;
                    nc += 1;
                }
                (false, DiffLineKind::Delete, true) | (true, DiffLineKind::Add, true) => {
                    push(&mut body, '-', l);
                    oc += 1;
                    picked_any = true;
                }
                (false, DiffLineKind::Add, true) | (true, DiffLineKind::Delete, true) => {
                    push(&mut body, '+', l);
                    nc += 1;
                    picked_any = true;
                }
                (false, DiffLineKind::Add, false) | (true, DiffLineKind::Delete, false) => {}
            }
        }
        if picked_any && !body.is_empty() {
            let base = if reverse { hunk.new_start } else { hunk.old_start };
            let adj = if nc == 0 { 0 } else { (base as isize + delta).max(1) as u32 };
            let fmt = |s: char, st: u32, c: u32| {
                if c == 1 && st > 0 {
                    format!("{s}{st}")
                } else {
                    format!("{s}{st},{c}")
                }
            };
            patch.push_str(&format!("@@ {} {} @@\n{body}", fmt('-', base, oc), fmt('+', adj, nc)));
            delta += nc as isize - oc as isize;
        }
    }
    if !picked_any {
        return Err(GitError::Validation {
            message: format!("No changed lines selected in {}", diff.path),
        });
    }
    Ok(patch)
}

fn parse_hunk_header(header: &str) -> Option<(u32, u32, u32, u32)> {
    let inner = header.strip_prefix("@@ ")?;
    let mut parts = inner[..inner.find(" @@")?].split_whitespace();
    let parse_r = |raw: &str| {
        raw.split_once(',').map_or_else(
            || (raw.parse().unwrap_or(0), 1),
            |(s, c)| (s.parse().unwrap_or(0), c.parse().unwrap_or(0)),
        )
    };
    let (os, ol) = parse_r(parts.next()?.strip_prefix('-')?);
    let (ns, nl) = parse_r(parts.next()?.strip_prefix('+')?);
    Some((os, ol, ns, nl))
}

fn worktree_file_len(id: &RepoIdentity, rel: &str) -> u64 {
    safe_join_repo_path(&id.worktree_root, rel)
        .ok()
        .and_then(|p| std::fs::metadata(p).ok())
        .map_or(0, |m| m.len())
}

fn binary_result(path: &str, target: &DiffTarget, read_only: bool, size: u64) -> DiffResult {
    DiffResult {
        path: path.into(),
        target: target.clone(),
        read_only,
        is_binary: true,
        is_truncated: false,
        truncate_reason: Some("二进制文件，请使用外部工具查看".into()),
        file_size_bytes: size,
        line_count: 0,
        is_new_file: false,
        is_deleted_file: false,
        file_header: String::new(),
        hunks: Vec::new(),
    }
}

fn truncated_result(path: &str, target: &DiffTarget, read_only: bool, size: u64, lines: usize, reason: String) -> DiffResult {
    DiffResult {
        path: path.into(),
        target: target.clone(),
        read_only,
        is_binary: false,
        is_truncated: true,
        truncate_reason: Some(reason),
        file_size_bytes: size,
        line_count: lines,
        is_new_file: false,
        is_deleted_file: false,
        file_header: String::new(),
        hunks: Vec::new(),
    }
}

fn hash_hunk(header: &str, raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(header.as_bytes());
    h.update(b"\n");
    h.update(raw.as_bytes());
    hex::encode(h.finalize())[..16].to_string()
}
