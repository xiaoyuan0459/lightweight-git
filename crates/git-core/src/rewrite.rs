use crate::error::{GitError, GitResult};
use crate::identity::{OngoingGitOp, RepoIdentity};
use crate::log::{parse_commit_rows_z, CommitRow, LOG_ROW_FORMAT};
use crate::ops::{classify_op_outcome, ensure_clean_ongoing, GitOpResult, OpKind};
use crate::process::{require_trusted, short_oid, validate_oid_arg, validate_ref_arg, GitRunner};
use crate::status::read_status;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const REBASE_QUEUE_DIR: &str = "lightweight-git-rebase-msgs";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ResetMode {
    Soft,
    Mixed,
    Hard,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetPreview {
    #[serde(default)]
    pub plan_id: String,
    pub target_oid: String,
    pub target_short_oid: String,
    pub target_subject: String,
    pub current_head: Option<String>,
    pub branch_name: String,
    pub commits_to_move: Vec<CommitRow>,
    pub total_commits: usize,
    pub dirty_file_count: usize,
    pub untracked_file_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UncommitOutcome {
    pub previous_oid: String,
    pub previous_short_oid: String,
    pub previous_message: String,
    pub new_head: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RebaseAction {
    Pick,
    Reword,
    Squash,
    Fixup,
    Drop,
}

impl RebaseAction {
    fn kw(self) -> &'static str {
        match self {
            Self::Pick => "pick",
            Self::Reword => "reword",
            Self::Squash => "squash",
            Self::Fixup => "fixup",
            Self::Drop => "drop",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RebaseTodoItem {
    pub oid: String,
    pub short_oid: String,
    pub subject: String,
    pub action: RebaseAction,
    pub new_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InteractiveRebasePlan {
    #[serde(default)]
    pub plan_id: String,
    pub base_oid: String,
    pub base_short_oid: String,
    pub is_root_base: bool,
    pub head_oid: String,
    pub items: Vec<RebaseTodoItem>,
    pub has_merges: bool,
}

fn sh_quote(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").replace('\'', "'\\''")
}
fn val_err(msg: impl Into<String>) -> GitError {
    GitError::Validation { message: msg.into() }
}

fn rev_parse_verify(r: &GitRunner, id: &RepoIdentity, rev: &str, label: &str) -> GitResult<String> {
    let clean = validate_ref_arg(rev, label)?;
    Ok(r.run_read(&id.worktree_root, &["rev-parse", "--verify", clean], false, None)?
        .stdout_lossy()
        .trim()
        .to_string())
}

pub(crate) fn active_rebase_msg_editor_cmd(id: &RepoIdentity) -> Option<String> {
    let script = id.git_dir.join(REBASE_QUEUE_DIR).join("msg-editor.sh");
    script.is_file().then(|| format!("sh '{}'", sh_quote(&script)))
}
pub(crate) fn cleanup_rebase_msg_queue(id: &RepoIdentity) {
    let _ = std::fs::remove_dir_all(id.git_dir.join(REBASE_QUEUE_DIR));
}

pub fn reset_page(r: &GitRunner, id: &RepoIdentity, target: &str, head: &str, offset: usize) -> GitResult<Vec<CommitRow>> {
    let range = format!(
        "{}..{}",
        validate_oid_arg(target, "Reset target")?,
        validate_oid_arg(head, "Reset source")?
    );
    let out = r.run_read(
        &id.worktree_root,
        &[
            "log",
            "-n",
            "200",
            &format!("--skip={offset}"),
            "--decorate=full",
            "-z",
            LOG_ROW_FORMAT,
            &range,
        ],
        false,
        None,
    )?;
    Ok(parse_commit_rows_z(&out.stdout))
}

pub fn preview_reset(r: &GitRunner, id: &RepoIdentity, target_rev: &str) -> GitResult<ResetPreview> {
    let resolved = rev_parse_verify(r, id, target_rev, "Reset target revision")?;
    let target_subject = r
        .run_read(&id.worktree_root, &["log", "-1", "--format=%s", &resolved], false, None)?
        .stdout_lossy()
        .trim()
        .to_string();
    let status = read_status(r, id, false, None)?;
    let (commits_to_move, total_commits) = match status.branch_oid.as_deref() {
        Some(h) if h != resolved => {
            let rows = reset_page(r, id, &resolved, h, 0)?;
            let count = crate::log::count_commits(r, id, &format!("{resolved}..{h}"))?;
            (rows, count)
        }
        _ => (Vec::new(), 0),
    };
    Ok(ResetPreview {
        plan_id: String::new(),
        target_short_oid: short_oid(&resolved),
        target_oid: resolved,
        target_subject,
        current_head: status.branch_oid,
        branch_name: status.branch_head,
        commits_to_move,
        total_commits,
        dirty_file_count: status.entries.iter().filter(|e| !e.is_untracked && !e.is_ignored).count(),
        untracked_file_count: status.entries.iter().filter(|e| e.is_untracked).count(),
    })
}

pub fn reset_to_commit(r: &GitRunner, id: &RepoIdentity, target_rev: &str, mode: ResetMode, trusted: bool) -> GitResult<String> {
    require_trusted(trusted)?;
    ensure_clean_ongoing(id)?;
    let resolved = rev_parse_verify(r, id, target_rev, "Reset target revision")?;
    if mode == ResetMode::Hard {
        // Compared with the destination, a missing file can actually be a directory
        // or a newly created, ignored file sitting at a staged deletion's old path.
        let missing = r.run_read(
            &id.worktree_root,
            &["diff", "--no-renames", "--diff-filter=D", "--name-only", "-z", &resolved, "--"],
            false,
            None,
        )?;
        for raw in missing.stdout.split(|b| *b == 0).filter(|p| !p.is_empty()) {
            let path = std::str::from_utf8(raw).map_err(|_| val_err("无法安全核对重置路径"))?;
            if crate::process::check_restore_path(&id.worktree_root, path)? {
                return Err(val_err(format!("重置将覆盖本地新文件，请先移走：{path}")));
            }
        }
    }
    let flag = match mode {
        ResetMode::Soft => "--soft",
        ResetMode::Mixed => "--mixed",
        ResetMode::Hard => "--hard",
    };
    r.write(&id.worktree_root, &["reset", flag, &resolved])?;
    Ok(format!("已将当前分支重置到 {} ({flag})", short_oid(&resolved)))
}

pub fn uncommit_head(r: &GitRunner, id: &RepoIdentity, trusted: bool) -> GitResult<UncommitOutcome> {
    require_trusted(trusted)?;
    ensure_clean_ongoing(id)?;
    let meta = r
        .run_read(&id.worktree_root, &["log", "-1", "--format=%H%x1f%P%x1f%B", "HEAD"], false, None)
        .map_err(|_| val_err("当前分支尚无提交可撤销"))?
        .stdout_lossy();
    let p: Vec<&str> = meta.splitn(3, '\x1f').collect();
    if p.len() < 3 {
        return Err(val_err("无法解析最新提交信息"));
    }
    let parents: Vec<&str> = p[1].split_whitespace().collect();
    if parents.is_empty() {
        return Err(val_err("初始根提交无法执行 Uncommit (没有父提交)"));
    }
    if parents.len() > 1 {
        return Err(val_err("合并提交包含多个父提交，请使用 Reset 选择目标父提交"));
    }
    let (prev_oid, target) = (p[0].trim().to_string(), parents[0].to_string());
    r.write(&id.worktree_root, &["reset", "--soft", &target])?;
    Ok(UncommitOutcome {
        previous_short_oid: short_oid(&prev_oid),
        previous_oid: prev_oid,
        previous_message: p[2].trim_end().into(),
        new_head: Some(target),
    })
}

pub fn plan_interactive_rebase(r: &GitRunner, id: &RepoIdentity, base_rev: &str) -> GitResult<InteractiveRebasePlan> {
    let trimmed = base_rev.trim();
    if trimmed.is_empty() {
        return Err(val_err("Base revision for interactive rebase cannot be empty"));
    }
    let head_oid = rev_parse_verify(r, id, "HEAD", "HEAD")?;
    let is_root_base = trimmed == "--root";
    let (base_oid, range) = if is_root_base {
        ("--root".into(), head_oid.clone())
    } else {
        let res = rev_parse_verify(r, id, trimmed, "Base revision")?;
        let rng = format!("{res}..{head_oid}");
        (res, rng)
    };
    let rows = parse_commit_rows_z(
        &r.run_read(&id.worktree_root, &["log", "--reverse", "-z", LOG_ROW_FORMAT, &range], false, None)?
            .stdout,
    );
    let has_merges = rows.iter().any(|x| x.parents.len() > 1);
    let items = rows
        .into_iter()
        .map(|x| RebaseTodoItem {
            oid: x.oid,
            short_oid: x.short_oid,
            subject: x.subject,
            action: RebaseAction::Pick,
            new_message: None,
        })
        .collect();
    Ok(InteractiveRebasePlan {
        plan_id: String::new(),
        base_short_oid: if is_root_base { "ROOT".into() } else { short_oid(&base_oid) },
        base_oid,
        is_root_base,
        head_oid,
        items,
        has_merges,
    })
}

fn validate_rebase_items(items: &[RebaseTodoItem]) -> GitResult<()> {
    if items.is_empty() {
        return Err(val_err("Interactive rebase todo list cannot be empty"));
    }
    let mut kept = false;
    for it in items {
        let oid = validate_oid_arg(&it.oid, "Rebase commit OID")?;
        if !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(val_err(format!("Invalid commit OID in rebase todo: `{oid}`")));
        }
        match it.action {
            RebaseAction::Drop => {}
            RebaseAction::Pick | RebaseAction::Reword => kept = true,
            RebaseAction::Squash | RebaseAction::Fixup if !kept => return Err(val_err("Squash or fixup requires an earlier kept commit")),
            RebaseAction::Squash | RebaseAction::Fixup => {}
        }
    }
    if !kept {
        return Err(val_err("Cannot drop every commit in interactive rebase"));
    }
    Ok(())
}

fn build_editor_message_queue(r: &GitRunner, id: &RepoIdentity, items: &[RebaseTodoItem]) -> GitResult<Vec<String>> {
    fn custom_of(it: &RebaseTodoItem) -> Option<&str> {
        it.new_message.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }
    let mut needed: HashSet<&str> = HashSet::new();
    let mut i = 0;
    while i < items.len() {
        if matches!(items[i].action, RebaseAction::Pick | RebaseAction::Reword) {
            let (mut j, mut has_sq) = (i + 1, false);
            while j < items.len() && !matches!(items[j].action, RebaseAction::Pick | RebaseAction::Reword) {
                if items[j].action == RebaseAction::Squash {
                    has_sq = true;
                    if custom_of(&items[j]).is_none() {
                        needed.insert(items[j].oid.trim());
                    }
                }
                j += 1;
            }
            if (items[i].action == RebaseAction::Reword || has_sq)
                && !(items[i].action == RebaseAction::Reword && custom_of(&items[i]).is_some())
            {
                needed.insert(items[i].oid.trim());
            }
            i = j;
        } else {
            i += 1;
        }
    }
    let mut msgs: HashMap<String, String> = HashMap::new();
    if !needed.is_empty() {
        let mut args = vec!["log", "--no-walk=unsorted", "-z", "--format=%H%x1f%B"];
        args.extend(needed.iter().copied());
        for rec in r
            .run_read(&id.worktree_root, &args, false, None)?
            .stdout
            .split(|&b| b == 0)
            .filter(|x| !x.is_empty())
        {
            if let Some((oid, body)) = String::from_utf8_lossy(rec).split_once('\x1f') {
                msgs.insert(oid.trim().into(), body.trim_end().into());
            }
        }
    }
    let (mut queue, mut i) = (Vec::new(), 0);
    while i < items.len() {
        let it = &items[i];
        if !matches!(it.action, RebaseAction::Pick | RebaseAction::Reword) {
            i += 1;
            continue;
        }
        let lead = if it.action == RebaseAction::Reword {
            let m = custom_of(it)
                .map(str::to_string)
                .or_else(|| msgs.get(it.oid.trim()).cloned())
                .unwrap_or_else(|| it.subject.clone());
            queue.push(m.clone());
            m
        } else {
            msgs.get(it.oid.trim()).cloned().unwrap_or_else(|| it.subject.clone())
        };
        let (mut j, mut has_sq, mut parts, mut ov) = (i + 1, false, vec![lead], None);
        while j < items.len() && !matches!(items[j].action, RebaseAction::Pick | RebaseAction::Reword) {
            if items[j].action == RebaseAction::Squash {
                has_sq = true;
                if let Some(c) = custom_of(&items[j]) {
                    ov = Some(c.to_string());
                    parts.push(c.to_string());
                } else if let Some(p) = msgs.get(items[j].oid.trim()).filter(|s| !s.trim().is_empty()) {
                    parts.push(p.clone());
                }
            }
            j += 1;
        }
        if has_sq {
            queue.push(ov.unwrap_or_else(|| parts.join("\n\n")));
        }
        i = j;
    }
    Ok(queue)
}

pub fn execute_interactive_rebase(
    r: &GitRunner,
    id: &RepoIdentity,
    base_oid: &str,
    items: &[RebaseTodoItem],
    trusted: bool,
) -> GitResult<GitOpResult> {
    require_trusted(trusted)?;
    ensure_clean_ongoing(id)?;
    validate_rebase_items(items)?;
    let base_arg = base_oid.trim();
    if base_arg != "--root" {
        validate_oid_arg(base_arg, "Base revision")?;
    }
    let work_dir = id.git_dir.join(REBASE_QUEUE_DIR);
    let _ = std::fs::remove_dir_all(&work_dir);
    let queue_dir = work_dir.join("msgs");
    std::fs::create_dir_all(&queue_dir)?;

    let todo: Vec<String> = items
        .iter()
        .map(|it| format!("{} {} {}", it.action.kw(), it.oid.trim(), it.subject.replace(['\r', '\n'], " ")))
        .collect();
    let todo_path = work_dir.join("todo.txt");
    std::fs::write(&todo_path, format!("{}\n", todo.join("\n")))?;
    for (idx, msg) in build_editor_message_queue(r, id, items)?.iter().enumerate() {
        std::fs::write(queue_dir.join(format!("{:04}.msg", idx + 1)), format!("{}\n", msg.trim_end()))?;
    }
    let (seq_script, msg_script) = (work_dir.join("seq-editor.sh"), work_dir.join("msg-editor.sh"));
    std::fs::write(&seq_script, format!("#!/bin/sh\ncp '{}' \"$1\"\n", sh_quote(&todo_path)))?;
    std::fs::write(
        &msg_script,
        format!(
            "#!/bin/sh\nfor f in '{}'/*.msg; do\n  [ -e \"$f\" ] || exit 0\n  cp \"$f\" \"$1\"\n  rm -f \"$f\"\n  exit 0\ndone\n",
            sh_quote(&queue_dir)
        ),
    )?;

    let (seq_cmd, msg_cmd) = (format!("sh '{}'", sh_quote(&seq_script)), format!("sh '{}'", sh_quote(&msg_script)));
    let res = r.run_write_with_env(
        Some(&id.worktree_root),
        &["rebase", "-i", base_arg],
        &[("GIT_SEQUENCE_EDITOR", &seq_cmd), ("GIT_EDITOR", &msg_cmd)],
        None,
        None,
        None,
    );
    let outcome = classify_op_outcome(r, id, res, &OpKind::InteractiveRebase, true);
    if matches!(&outcome, Ok(o) if o.ongoing_op == OngoingGitOp::None) || outcome.is_err() {
        cleanup_rebase_msg_queue(id);
    }
    outcome
}

pub fn reword_commit(r: &GitRunner, id: &RepoIdentity, oid: &str, new_message: &str, trusted: bool) -> GitResult<GitOpResult> {
    require_trusted(trusted)?;
    ensure_clean_ongoing(id)?;
    let msg = new_message.trim();
    if msg.is_empty() {
        return Err(val_err("New commit message cannot be empty"));
    }
    let (target_oid, head_oid) = (
        rev_parse_verify(r, id, oid, "Commit OID")?,
        rev_parse_verify(r, id, "HEAD", "HEAD")?,
    );
    if head_oid == target_oid {
        let res = r.run_write(
            Some(&id.worktree_root),
            &["commit", "--amend", "--only", "-F", "-"],
            None,
            Some(msg.as_bytes()),
            None,
        );
        return classify_op_outcome(r, id, res, &OpKind::Reword, true);
    }
    if r.run_read(
        &id.worktree_root,
        &["merge-base", "--is-ancestor", &target_oid, &head_oid],
        false,
        None,
    )
    .is_err()
    {
        return Err(val_err(format!(
            "提交 {} 不在当前分支 HEAD 的祖先链中，无法修改说明",
            short_oid(&target_oid)
        )));
    }
    let base_arg = r
        .run_read(
            &id.worktree_root,
            &["rev-parse", "--verify", "-q", &format!("{target_oid}^")],
            false,
            None,
        )
        .ok()
        .map(|o| o.stdout_lossy().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "--root".into());
    let mut plan = plan_interactive_rebase(r, id, &base_arg)?;
    if plan.has_merges {
        return Err(val_err("目标提交之后包含合并提交，已阻止自动变基以避免破坏合并拓扑"));
    }
    for it in &mut plan.items {
        if it.oid == target_oid {
            it.action = RebaseAction::Reword;
            it.new_message = Some(msg.into());
        }
    }
    execute_interactive_rebase(r, id, &plan.base_oid, &plan.items, trusted)
}

pub fn create_fixup_commit(r: &GitRunner, id: &RepoIdentity, target_oid: &str, trusted: bool) -> GitResult<String> {
    require_trusted(trusted)?;
    ensure_clean_ongoing(id)?;
    let target = validate_oid_arg(target_oid, "Fixup target commit")?;
    r.write(&id.worktree_root, &["commit", &format!("--fixup={target}")])?;
    Ok(r.run_read(&id.worktree_root, &["rev-parse", "--short", "HEAD"], false, None)?
        .stdout_lossy()
        .trim()
        .to_string())
}

pub fn find_cherry_picked_oids(r: &GitRunner, id: &RepoIdentity, up: &str, hd: &str, untrusted: bool) -> GitResult<Vec<String>> {
    let (Ok(u), Ok(h)) = (validate_ref_arg(up, "Upstream"), validate_ref_arg(hd, "Head")) else {
        return Ok(Vec::new());
    };
    Ok(r.run_read(&id.worktree_root, &["cherry", u, h], untrusted, None)?
        .stdout_lossy()
        .lines()
        .filter_map(|l| l.trim().strip_prefix("- "))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect())
}
