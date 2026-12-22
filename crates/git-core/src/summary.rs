use crate::error::GitError;
use crate::identity::OngoingGitOp;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffStat {
    pub files_changed: usize,
    pub insertions: usize,
    pub deletions: usize,
}

fn leading_usize(s: &str) -> Option<usize> {
    let digits: String = s.trim_start().chars().take_while(|c| c.is_ascii_digit()).collect();
    (!digits.is_empty()).then(|| digits.parse().ok()).flatten()
}

fn trailing_usize(s: &str) -> Option<usize> {
    let trimmed = s.trim_end();
    let rev: String = trimmed.chars().rev().take_while(|c| c.is_ascii_digit()).collect();
    if rev.is_empty() {
        return None;
    }
    let digits: String = rev.chars().rev().collect();
    digits.parse().ok()
}

/// Parses the final `git` diffstat summary line (`X files changed, Y insertions(+), Z deletions(-)`).
pub fn parse_diffstat(text: &str) -> Option<DiffStat> {
    for raw in text.lines().rev() {
        let line = raw.trim();
        let Some(files_idx) = line.find("file changed").or_else(|| line.find("files changed")) else {
            continue;
        };
        let Some(files_changed) = trailing_usize(&line[..files_idx]) else {
            continue;
        };
        let mut insertions = 0usize;
        let mut deletions = 0usize;
        for part in line.split(',').skip(1) {
            let low = part.trim().to_ascii_lowercase();
            if low.contains("insertion") {
                insertions = leading_usize(&low).unwrap_or(0);
            } else if low.contains("deletion") {
                deletions = leading_usize(&low).unwrap_or(0);
            }
        }
        return Some(DiffStat {
            files_changed,
            insertions,
            deletions,
        });
    }
    None
}

pub fn format_diffstat_suffix(stat: &DiffStat) -> String {
    match (stat.insertions, stat.deletions) {
        (ins, del) if ins > 0 && del > 0 => format!("（{} 个文件变更，+{} / -{}）", stat.files_changed, ins, del),
        (ins, 0) if ins > 0 => format!("（{} 个文件变更，+{}）", stat.files_changed, ins),
        (0, del) if del > 0 => format!("（{} 个文件变更，-{}）", stat.files_changed, del),
        _ => format!("（{} 个文件变更）", stat.files_changed),
    }
}

pub fn parse_updating_range(text: &str) -> Option<(String, String)> {
    for raw in text.lines() {
        let line = raw.trim();
        let Some(rest) = line.strip_prefix("Updating ") else {
            continue;
        };
        let range = rest.split_whitespace().next().unwrap_or("");
        if let Some((old, new)) = range.split_once("..") {
            let (old, new) = (old.trim(), new.trim_start_matches('.').trim());
            if !old.is_empty() && !new.is_empty() {
                return Some((old.to_string(), new.to_string()));
            }
        }
    }
    None
}

pub fn read_ongoing_progress(git_dir: &Path, ongoing: OngoingGitOp) -> Option<(usize, usize)> {
    let (cur_rel, total_rel) = match ongoing {
        OngoingGitOp::Rebase | OngoingGitOp::RebaseInteractive => {
            if git_dir.join("rebase-merge").is_dir() {
                ("rebase-merge/msgnum", "rebase-merge/end")
            } else if git_dir.join("rebase-apply").is_dir() {
                ("rebase-apply/next", "rebase-apply/last")
            } else {
                return None;
            }
        }
        _ => return None,
    };
    let cur = std::fs::read_to_string(git_dir.join(cur_rel)).ok()?.trim().parse::<usize>().ok()?;
    let total = std::fs::read_to_string(git_dir.join(total_rel))
        .ok()?
        .trim()
        .parse::<usize>()
        .ok()?;
    (cur > 0 && total >= cur).then_some((cur, total))
}

pub fn ongoing_op_label(op: OngoingGitOp) -> &'static str {
    match op {
        OngoingGitOp::None => "当前操作",
        OngoingGitOp::Merge => "合并",
        OngoingGitOp::Rebase => "变基",
        OngoingGitOp::RebaseInteractive => "交互式变基",
        OngoingGitOp::CherryPick => "Cherry-Pick",
        OngoingGitOp::Revert => "还原",
        OngoingGitOp::Bisect => "二分排查",
    }
}

fn detail_suffix_for_merge(stdout: &str, stderr: &str) -> String {
    if let Some(stat) = parse_diffstat(stdout).or_else(|| parse_diffstat(stderr)) {
        return format_diffstat_suffix(&stat);
    }
    if let Some((old, new)) = parse_updating_range(stdout).or_else(|| parse_updating_range(stderr)) {
        return format!("（{old} → {new}）");
    }
    String::new()
}

/// Formats `git merge` / `git merge --ff-only` stdout/stderr into a compact single-line summary.
pub fn summarize_merge_output(target: Option<&str>, stdout: &str, stderr: &str, is_ff_update: bool) -> String {
    let combined = format!("{stdout}\n{stderr}");
    let low = combined.to_ascii_lowercase();
    if low.contains("already up to date") || low.contains("already up-to-date") {
        return match (is_ff_update, target.map(str::trim).filter(|s| !s.is_empty())) {
            (true, _) | (false, None) => "当前分支已是最新".into(),
            (false, Some(t)) => format!("已是最新，无需合并 {t}"),
        };
    }
    let suffix = detail_suffix_for_merge(stdout, stderr);
    if low.contains("fast-forward") || is_ff_update {
        return match (is_ff_update, target.map(str::trim).filter(|s| !s.is_empty())) {
            (true, _) | (false, None) => format!("已拉取更新当前分支{suffix}"),
            (false, Some(t)) => format!("已快进合并 {t}{suffix}"),
        };
    }
    match target.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => format!("已合并 {t}{suffix}"),
        None => format!("已完成合并{suffix}"),
    }
}

pub fn summarize_rebase_output(onto: Option<&str>, stdout: &str, stderr: &str, fallback: &str) -> String {
    let low = format!("{stdout}\n{stderr}").to_ascii_lowercase();
    let onto_clean = onto.map(str::trim).filter(|s| !s.is_empty());
    if low.contains("is up to date") || low.contains("already up to date") {
        return match onto_clean {
            Some(o) => format!("当前分支已基于 {o}，无需变基"),
            None => "当前分支已是最新，无需变基".into(),
        };
    }
    if low.contains("nothing to do") {
        return "没有需要重放的提交".into();
    }
    if low.contains("successfully rebased and updated") {
        return match onto_clean {
            Some(o) => format!("已完成变基到 {o}"),
            None => fallback.into(),
        };
    }
    onto_clean.map_or_else(|| fallback.into(), |o| format!("已完成变基到 {o}"))
}

pub fn summarize_commit_op_output(fallback: &str, stdout: &str, stderr: &str) -> String {
    let low = format!("{stdout}\n{stderr}").to_ascii_lowercase();
    if low.contains("already up to date") || low.contains("is up to date") {
        return "当前分支已是最新，无需继续变基".into();
    }
    if let Some(stat) = parse_diffstat(stdout).or_else(|| parse_diffstat(stderr)) {
        return format!("{fallback}{}", format_diffstat_suffix(&stat));
    }
    fallback.into()
}

pub fn summarize_fetch_output(remote: &str, stderr: &str) -> String {
    let mut updated = 0usize;
    let mut new_branches = 0usize;
    let mut new_tags = 0usize;
    let mut deleted = 0usize;
    let mut forced = 0usize;

    for raw in stderr.lines() {
        let line = raw.trim();
        if !line.contains(" -> ") || line.starts_with("From ") || line.starts_with("remote:") {
            continue;
        }
        let low = line.to_ascii_lowercase();
        if low.contains("[up to date]") {
            continue;
        }
        if low.contains("[new branch]") {
            new_branches += 1;
        } else if low.contains("[new tag]") {
            new_tags += 1;
        } else if low.contains("[deleted]") {
            deleted += 1;
        } else if low.contains("forced update") {
            forced += 1;
        } else {
            updated += 1;
        }
    }

    let mut parts = Vec::new();
    if updated > 0 {
        parts.push(format!("更新 {updated} 个引用"));
    }
    if forced > 0 {
        parts.push(format!("强制更新 {forced} 个引用"));
    }
    if new_branches > 0 {
        parts.push(format!("新增 {new_branches} 个分支"));
    }
    if new_tags > 0 {
        parts.push(format!("新增 {new_tags} 个标签"));
    }
    if deleted > 0 {
        parts.push(format!("清理 {deleted} 个已删除引用"));
    }
    if parts.is_empty() {
        format!("已从 {remote} 获取，所有引用已是最新")
    } else {
        format!("已从 {remote} 获取：{}", parts.join("，"))
    }
}

fn extract_arrow_range(line: &str) -> Option<(String, String)> {
    for tok in line.split_whitespace() {
        if let Some((old, new)) = tok.split_once("...") {
            if !old.is_empty() && !new.is_empty() {
                return Some((old.into(), new.into()));
            }
        }
        if let Some((old, new)) = tok.split_once("..") {
            if !old.is_empty() && !new.is_empty() {
                return Some((old.into(), new.into()));
            }
        }
    }
    None
}

pub fn summarize_push_output(remote: &str, target: &str, is_tag: bool, stderr: &str) -> String {
    let low = stderr.to_ascii_lowercase();
    if low.contains("everything up-to-date") || low.contains("everything up to date") {
        return if is_tag {
            format!("远端 {remote} 已存在标签 {target}，无需推送")
        } else {
            format!("远端 {remote}/{target} 已是最新，无需推送")
        };
    }
    if low.contains("[new branch]") {
        return format!("已将新分支 {target} 推送到 {remote}");
    }
    if low.contains("[new tag]") {
        return format!("已将标签 {target} 推送到 {remote}");
    }
    if low.contains("forced update") {
        if let Some((old, new)) = stderr.lines().find(|l| l.contains(" -> ")).and_then(extract_arrow_range) {
            return format!("已强制推送 {target} 到 {remote}（{old} → {new}）");
        }
        return format!("已强制推送 {target} 到 {remote}");
    }
    if let Some((old, new)) = stderr.lines().find(|l| l.contains(" -> ")).and_then(extract_arrow_range) {
        let noun = if is_tag { format!("标签 {target}") } else { target.to_string() };
        return format!("已推送 {noun} 到 {remote}（{old} → {new}）");
    }
    if is_tag {
        format!("已推送标签 {target} 到 {remote}")
    } else {
        format!("已推送 {target} 到 {remote}")
    }
}

pub fn summarize_stash_save_output(message: &str, stdout: &str) -> String {
    let low = stdout.to_ascii_lowercase();
    if low.contains("no local changes to save") {
        return "工作区没有可暂存的本地改动".into();
    }
    let clean = message.trim();
    if clean.is_empty() {
        "已暂存工作区改动".into()
    } else {
        format!("已暂存改动：{clean}")
    }
}

pub fn is_empty_cherry_pick_message(msg: &str) -> bool {
    let low = msg.to_ascii_lowercase();
    low.contains("previous cherry-pick is now empty") || low.contains("the previous cherry-pick is now empty")
}

pub fn summarize_conflict_outcome(
    ongoing: OngoingGitOp,
    conflicted_files: &[String],
    progress: Option<(usize, usize)>,
    is_empty_cherry_pick: bool,
) -> String {
    if conflicted_files.is_empty() && is_empty_cherry_pick {
        return "该提交的改动已存在（空 Cherry-Pick），请点击「跳过」或「中止」完成操作".into();
    }
    let op_label = ongoing_op_label(ongoing);
    let step = progress.map_or_else(String::new, |(cur, total)| format!("（第 {cur}/{total} 步）"));
    if conflicted_files.is_empty() {
        format!("{op_label}已暂停{step}，请检查状态后点击「继续」或「中止」")
    } else {
        format!(
            "{op_label}时发现 {} 个冲突文件{step}，请逐文件解决后继续或中止",
            conflicted_files.len()
        )
    }
}

fn extract_overwritten_paths(raw: &str) -> Option<String> {
    let lines: Vec<&str> = raw.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.to_ascii_lowercase().contains("would be overwritten by"))?;
    let mut files = Vec::new();
    for line in lines.iter().skip(start + 1) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let low = trimmed.to_ascii_lowercase();
        if low.starts_with("please ") || low.starts_with("aborting") || low.starts_with("error:") || low.starts_with("fatal:") {
            break;
        }
        files.push(trimmed);
    }
    if files.is_empty() {
        return None;
    }
    let preview = files.iter().take(3).copied().collect::<Vec<_>>().join("、");
    Some(if files.len() > 3 {
        format!("{preview} 等 {} 个文件", files.len())
    } else {
        preview
    })
}

fn compact_hook_reason(raw: &str) -> String {
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|l| {
            let low = l.to_ascii_lowercase();
            !low.starts_with("error: failed to push some refs") && !low.starts_with("hint:")
        })
        .take(2)
        .collect();
    let joined = lines.join("；");
    if joined.chars().count() > 160 {
        let short: String = joined.chars().take(157).collect();
        format!("{short}…")
    } else if joined.is_empty() {
        "未满足钩子脚本检查".into()
    } else {
        joined
    }
}

pub fn humanize_git_command_error(command: &str, raw_message: &str) -> Option<String> {
    let low = raw_message.to_ascii_lowercase();
    if low.contains("untracked working tree files would be overwritten by") {
        let detail = extract_overwritten_paths(raw_message).map_or_else(String::new, |p| format!("（{p}）"));
        return Some(format!("操作已阻止：未跟踪文件将被覆盖{detail}，请先清理、移走或提交后再试"));
    }
    if low.contains("local changes to the following files would be overwritten by") || low.contains("would be overwritten by ") {
        let detail = extract_overwritten_paths(raw_message).map_or_else(String::new, |p| format!("（{p}）"));
        return Some(format!("操作已阻止：本地修改将被覆盖{detail}，请先提交或暂存改动后再试"));
    }
    if low.contains("not possible because you have unmerged files") || low.contains("need to resolve your current index first") {
        return Some("存在未解决的冲突文件，请先解决冲突并加入索引后再继续".into());
    }
    if low.contains("cannot rebase: you have unstaged changes")
        || low.contains("cannot pull with rebase: you have unstaged changes")
        || low.contains("your index contains uncommitted changes")
    {
        return Some("无法执行变基：工作区或索引区存在未提交改动，请先提交或暂存后再试".into());
    }
    if low.contains("refusing to merge unrelated histories") {
        return Some("无法合并：两个分支没有共同的提交历史 (unrelated histories)".into());
    }
    if low.contains("is not fully merged") {
        return Some("该分支尚未完全合并，若确认删除请勾选「强制删除 (-D)」".into());
    }
    if low.contains("used by worktree at") {
        return Some("无法删除分支：该分支正被其他 Worktree 工作区检出".into());
    }
    if low.contains("[rejected]") && (low.contains("non-fast-forward") || low.contains("fetch first")) {
        return Some("推送被拒绝：远端包含本地尚未拉取的新提交，请先获取并更新后再推送".into());
    }
    if low.contains("[rejected]") && low.contains("stale info") {
        return Some("受保护强制推送被拒绝：远端分支已更新，请重新生成预览后再确认".into());
    }
    if low.contains("hook declined") && matches!(command, "push" | "commit") {
        return Some(format!("操作被 Git 钩子拒绝：{}", compact_hook_reason(raw_message)));
    }
    if low.contains("not something we can merge") {
        return Some("目标引用无效或不存在，无法合并".into());
    }
    if low.contains("already exists") && matches!(command, "branch" | "checkout" | "tag") {
        return Some("同名分支或标签已存在".into());
    }
    None
}

pub fn map_command_error(err: GitError) -> GitError {
    match err {
        GitError::CommandFailed {
            command,
            exit_code,
            message,
        } => match humanize_git_command_error(&command, &message) {
            Some(humanized) => GitError::OperationBlocked { message: humanized },
            None => GitError::CommandFailed {
                command,
                exit_code,
                message,
            },
        },
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarize_merge_handles_large_ff_diffstat_cleanly() {
        let raw = "\
Updating 0112229..50d4cad
Fast-forward
 menuConfig.js                                      |  11 +
 src/scopes/project/N16/N1602/N160204/N160204.vue   | 514 ++++++++++++---------
 37 files changed, 1245 insertions(+), 573 deletions(-)
 create mode 100644 src/scopes/project/N16/N1616/N161615/N161615.vue
 create mode 100644 src/scopes/project/N16/N1616/N161615/routes.js
";
        let out = summarize_merge_output(Some("origin/dev_xiaoyuan"), raw, "", false);
        assert_eq!(out, "已快进合并 origin/dev_xiaoyuan（37 个文件变更，+1245 / -573）");
        assert!(!out.contains("menuConfig.js"));
        assert!(!out.contains("create mode"));
    }

    #[test]
    fn summarize_merge_and_ff_update_variants() {
        assert_eq!(
            summarize_merge_output(Some("main"), "Already up to date.\n", "", false),
            "已是最新，无需合并 main"
        );
        assert_eq!(summarize_merge_output(None, "Already up to date.\n", "", true), "当前分支已是最新");
        assert_eq!(
            summarize_merge_output(
                None,
                "Updating a1b2c3d..e4f5a6b\nFast-forward\n README.md | 2 +-\n 1 file changed, 1 insertion(+), 1 deletion(-)\n",
                "",
                true
            ),
            "已拉取更新当前分支（1 个文件变更，+1 / -1）"
        );
        assert_eq!(
            summarize_merge_output(
                Some("feature/a"),
                "Merge made by the 'ort' strategy.\n a.rs | 4 ++++\n 1 file changed, 4 insertions(+)\n",
                "",
                false
            ),
            "已合并 feature/a（1 个文件变更，+4）"
        );
    }

    #[test]
    fn summarize_rebase_fetch_push_and_stash() {
        assert_eq!(
            summarize_rebase_output(Some("main"), "Current branch feat is up to date.\n", "", "已变基到 main"),
            "当前分支已基于 main，无需变基"
        );
        assert_eq!(
            summarize_rebase_output(
                Some("main"),
                "",
                "Successfully rebased and updated refs/heads/feat.\n",
                "已变基到 main"
            ),
            "已完成变基到 main"
        );
        assert_eq!(summarize_fetch_output("origin", ""), "已从 origin 获取，所有引用已是最新");
        let fetch_err = "\
From https://example.com/repo
   0112229..50d4cad  main       -> origin/main
 * [new branch]      feat/x     -> origin/feat/x
 * [new tag]         v1.2.0     -> v1.2.0
 - [deleted]         (none)     -> origin/old
 + aaaaaaa...bbbbbbb force-br   -> origin/force-br  (forced update)
";
        assert_eq!(
            summarize_fetch_output("origin", fetch_err),
            "已从 origin 获取：更新 1 个引用，强制更新 1 个引用，新增 1 个分支，新增 1 个标签，清理 1 个已删除引用"
        );
        assert_eq!(
            summarize_push_output("origin", "main", false, "Everything up-to-date\n"),
            "远端 origin/main 已是最新，无需推送"
        );
        assert_eq!(
            summarize_push_output("origin", "v1.0", true, "To url\n * [new tag] v1.0 -> v1.0\n"),
            "已将标签 v1.0 推送到 origin"
        );
        assert_eq!(
            summarize_push_output(
                "origin",
                "feat",
                false,
                "To https://example.com/repo.git\n   1111111..2222222  feat -> feat\n"
            ),
            "已推送 feat 到 origin（1111111 → 2222222）"
        );
        assert_eq!(
            summarize_stash_save_output("", "No local changes to save\n"),
            "工作区没有可暂存的本地改动"
        );
        assert_eq!(
            summarize_stash_save_output("wip fix", "Saved working directory and index state On main: wip fix\n"),
            "已暂存改动：wip fix"
        );
    }

    #[test]
    fn summarize_conflicts_and_humanize_blocked_errors() {
        assert_eq!(
            summarize_conflict_outcome(OngoingGitOp::CherryPick, &[], None, true),
            "该提交的改动已存在（空 Cherry-Pick），请点击「跳过」或「中止」完成操作"
        );
        assert_eq!(
            summarize_conflict_outcome(
                OngoingGitOp::RebaseInteractive,
                &["a.rs".into(), "b.rs".into()],
                Some((2, 5)),
                false
            ),
            "交互式变基时发现 2 个冲突文件（第 2/5 步），请逐文件解决后继续或中止"
        );

        let local_overwrite = "\
error: Your local changes to the following files would be overwritten by merge:
\tsrc/main.rs
\tsrc/lib.rs
Please commit your changes or stash them before you merge.
Aborting
";
        assert_eq!(
            humanize_git_command_error("merge", local_overwrite).as_deref(),
            Some("操作已阻止：本地修改将被覆盖（src/main.rs、src/lib.rs），请先提交或暂存改动后再试")
        );
        assert_eq!(
            humanize_git_command_error("branch", "error: The branch 'feat' is not fully merged.\n").as_deref(),
            Some("该分支尚未完全合并，若确认删除请勾选「强制删除 (-D)」")
        );
        assert_eq!(
            humanize_git_command_error("push", "! [rejected] main -> main (non-fast-forward)\n").as_deref(),
            Some("推送被拒绝：远端包含本地尚未拉取的新提交，请先获取并更新后再推送")
        );
    }
}
