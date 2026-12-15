use super::*;
use git_core::fingerprint::{capture_fingerprint, verify_fingerprint};
use git_core::status::expand_untracked_dir;
use std::collections::{BTreeSet, HashSet};
use std::io::Write;
use storage::ShelfEntry;

fn invalid(message: impl Into<String>) -> GitError {
    GitError::Validation { message: message.into() }
}

fn patch(r: &GitRunner, id: &RepoIdentity, paths: &[String], cached: bool) -> GitResult<String> {
    if paths.is_empty() {
        return Ok(String::new());
    }
    let mut args = vec![
        "diff",
        "--no-color",
        "--no-renames",
        "--no-ext-diff",
        "--no-textconv",
        "--binary",
        "--full-index",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ];
    if cached {
        args.push("--cached");
    }
    args.push("--");
    args.extend(paths.iter().map(String::as_str));
    let raw = r.run_read(&id.worktree_root, &args, false, None)?.stdout;
    String::from_utf8(raw).map_err(|_| invalid("补丁包含无法无损保存的编码，已保留原文件"))
}

fn restore(r: &GitRunner, id: &RepoIdentity, entry: &ShelfEntry) -> GitResult<()> {
    let root = &id.worktree_root;
    let mut new_files = Vec::new();
    for u in &entry.untracked_files {
        let abs = safe_join_repo_path(root, &u.path)?;
        if abs.symlink_metadata().is_ok() {
            return Err(invalid(format!("目标 {} 已存在，保留搁置记录", u.path)));
        }
        new_files.push((abs, hex::decode(&u.content_hex).map_err(|_| invalid("搁置文件内容损坏"))?));
    }
    let apply = |args: &[&str], text: &str| -> GitResult<()> {
        if !text.is_empty() {
            r.run_write(Some(root), args, None, Some(text.as_bytes()), None)?;
        }
        Ok(())
    };
    if let Some(staged) = &entry.index_patch {
        let status = read_status_with_options(r, id, false, false, None)?;
        if status.entries.iter().any(|e| {
            entry.file_paths.iter().any(|p| {
                p == &e.path || e.orig_path.as_ref() == Some(p) || (e.is_untracked && e.path.ends_with('/') && p.starts_with(&e.path))
            })
        }) {
            return Err(invalid("恢复目标已有改动，请先处理本地修改。搁置记录已保留"));
        }
        // Replay both layers against a private copy before touching the real index.
        let scratch = id.git_dir.join(format!("shelf-{}.tmp", Uuid::new_v4()));
        let preflight = (|| -> GitResult<()> {
            let index = id.git_dir.join("index");
            if index.exists() {
                std::fs::copy(index, &scratch)?;
            }
            for text in [staged, &entry.patch_text] {
                if !text.is_empty() {
                    r.run_write(
                        Some(root),
                        &["apply", "--cached", "--whitespace=nowarn", "-"],
                        Some(&scratch),
                        Some(text.as_bytes()),
                        None,
                    )?;
                }
            }
            Ok(())
        })();
        let _ = std::fs::remove_file(&scratch);
        preflight?;
        apply(&["apply", "--index", "--whitespace=nowarn", "-"], staged)?;
        apply(&["apply", "--whitespace=nowarn", "-"], &entry.patch_text)?;
    } else {
        apply(&["apply", "--3way", "-"], &entry.patch_text)?;
    }
    for (abs, bytes) in new_files {
        if let Some(parent) = abs.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(abs)?;
        out.write_all(&bytes)?;
        out.sync_all()?;
    }
    Ok(())
}

impl WorkspaceManager {
    pub async fn shelve_changes(&self, wt: &str, name: String, paths: Vec<String>) -> WorkspaceResult<ShelfEntry> {
        let storage = Arc::clone(&self.storage);
        self.run_write(
            wt,
            false,
            Some(("shelve", |entry: &ShelfEntry| entry.name.clone())),
            "Shelve",
            move |r, id, _| {
                let root = &id.worktree_root;
                let status = read_status_with_options(&r, &id, false, false, None)?;
                let mut tracked = BTreeSet::new();
                let mut untracked = BTreeSet::new();
                for p in paths {
                    let entry = status
                        .entries
                        .iter()
                        .find(|e| e.path == p || (e.is_untracked && e.path.ends_with('/') && p.starts_with(&e.path)))
                        .ok_or_else(|| stale("搁置范围已失效"))?;
                    if entry.is_conflict {
                        return Err(invalid("请先解决冲突再搁置"));
                    }
                    if entry.is_untracked {
                        if p.ends_with('/') {
                            untracked.extend(expand_untracked_dir(&r, &id, &p, false, None)?.into_iter().map(|f| f.path));
                        } else {
                            untracked.insert(p);
                        }
                    } else {
                        if let Some(old) = &entry.orig_path {
                            tracked.insert(old.clone());
                        }
                        tracked.insert(p);
                    }
                }
                let tracked = tracked.into_iter().collect::<Vec<_>>();
                let all = tracked.iter().chain(untracked.iter()).cloned().collect::<Vec<_>>();
                let fp = capture_fingerprint(&r, &id, &all)?;
                let mut blobs = Vec::new();
                for p in untracked {
                    let abs = safe_join_repo_path(root, &p)?;
                    let meta = abs.symlink_metadata()?;
                    if !meta.is_file() {
                        return Err(invalid("无法安全搁置特殊文件，请保留原文件"));
                    }
                    if meta.len() > MAX_DIFF_BYTES {
                        return Err(GitError::LargeOrTruncatedDiff {
                            size_bytes: meta.len(),
                            lines: 0,
                        });
                    }
                    blobs.push(ShelvedUntrackedFile {
                        path: p,
                        content_hex: hex::encode(std::fs::read(&abs)?),
                    });
                }
                if status.unborn && !tracked.is_empty() {
                    return Err(invalid("首次提交前请先取消暂存，再按未跟踪文件搁置"));
                }
                let (in_head, added_only): (Vec<String>, Vec<String>) = if tracked.is_empty() {
                    (Vec::new(), Vec::new())
                } else {
                    let mut ls_args = vec!["ls-tree", "-z", "--name-only", "HEAD", "--"];
                    ls_args.extend(tracked.iter().map(String::as_str));
                    let ls_out = r.run_read(root, &ls_args, false, None)?;
                    let in_head_set: HashSet<String> = ls_out
                        .stdout
                        .split(|&b| b == 0)
                        .filter(|raw| !raw.is_empty())
                        .map(|raw| std::str::from_utf8(raw).map(str::to_string))
                        .collect::<Result<_, _>>()
                        .map_err(|_| invalid("文件名编码无法安全处理，已保留原文件"))?;
                    tracked.iter().cloned().partition(|p| in_head_set.contains(p))
                };
                let staged = patch(&r, &id, &tracked, true)?;
                let working = patch(&r, &id, &tracked, false)?;
                if staged.is_empty() && working.is_empty() && blobs.is_empty() {
                    return Err(invalid("没有可搁置的变更"));
                }
                let title = if name.trim().is_empty() {
                    format!("搁置 ({} 个文件)", all.len())
                } else {
                    name.trim().to_string()
                };
                verify_fingerprint(&r, &id, &fp).map_err(|reason| GitError::StalePlan { reason })?;
                let entry = storage
                    .create_layered_shelf(&id.worktree_id, &title, &working, Some(&staged), &blobs, &all)
                    .map_err(|e| invalid(e.to_string()))?;
                if let Err(reason) = verify_fingerprint(&r, &id, &fp) {
                    let _ = storage.delete_shelf(&id.worktree_id, &entry.id);
                    return Err(GitError::StalePlan { reason });
                }
                if !in_head.is_empty() {
                    let mut args = vec!["restore", "--source=HEAD", "--staged", "--worktree", "--"];
                    args.extend(in_head.iter().map(String::as_str));
                    r.write(root, &args)?;
                }
                if !added_only.is_empty() {
                    let mut args = vec!["rm", "--cached", "--force", "--"];
                    args.extend(added_only.iter().map(String::as_str));
                    r.write(root, &args)?;
                    for p in &added_only {
                        let abs = safe_join_repo_path(root, p)?;
                        if abs.symlink_metadata().is_ok() {
                            std::fs::remove_file(&abs)?;
                        }
                    }
                }
                for u in &blobs {
                    let abs = safe_join_repo_path(root, &u.path)?;
                    if hex::encode(std::fs::read(&abs)?) != u.content_hex {
                        return Err(stale("文件在搁置时被修改，已保留源文件与搁置记录"));
                    }
                    std::fs::remove_file(abs)?;
                }
                Ok(entry)
            },
        )
        .await
    }
    pub async fn unshelve(&self, wt: &str, shelf_id: &str, delete_after: bool) -> WorkspaceResult<String> {
        let storage = Arc::clone(&self.storage);
        let shelf_id = shelf_id.to_string();
        self.run_write(wt, false, Some(("unshelve", Clone::clone)), "Unshelve", move |r, id, _| {
            let shelf = storage
                .get_shelf(&id.worktree_id, &shelf_id)
                .map_err(|e| invalid(e.to_string()))?
                .ok_or_else(|| invalid("找不到搁置记录"))?;
            restore(&r, &id, &shelf)?;
            if delete_after {
                storage
                    .delete_shelf(&id.worktree_id, &shelf_id)
                    .map_err(|e| invalid(e.to_string()))?;
            }
            Ok(format!(
                "{} {}",
                if delete_after {
                    "已恢复并移除搁置"
                } else {
                    "已应用并保留搁置"
                },
                shelf.name
            ))
        })
        .await
    }
}
