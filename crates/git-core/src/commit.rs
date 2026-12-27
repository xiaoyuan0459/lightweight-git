use crate::diff::{build_selected_hunks_patch, build_selected_lines_patch, build_selected_lines_patch_dir, read_diff, DiffTarget};
use crate::error::{GitError, GitResult};
use crate::fingerprint::{
    capture_fingerprint, compute_real_index_sha256, head_ref, read_head_oid, verify_fingerprint, WorktreeFingerprint,
};
use crate::identity::{detect_ongoing_op, OngoingGitOp, RepoIdentity};
use crate::process::{check_restore_path, safe_join_repo_path, short_oid, GitRunner};
use crate::status::{read_status, ChangeKind, FileChangeEntry, RepoStatus};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CommitMode {
    Checkbox,
    Stage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PathSelection {
    WholeFile {
        path: String,
    },
    Hunks {
        path: String,
        hunk_ids: Vec<String>,
    },
    Lines {
        path: String,
        line_selections: BTreeMap<String, Vec<usize>>,
    },
}

impl PathSelection {
    pub fn path(&self) -> &str {
        match self {
            Self::WholeFile { path } | Self::Hunks { path, .. } | Self::Lines { path, .. } => path,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedFileSummary {
    pub path: String,
    pub scope: String,
    pub hunk_count: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitPlanData {
    pub mode: CommitMode,
    pub repo_id: String,
    pub worktree_id: String,
    pub message: String,
    pub amend: bool,
    #[serde(default)]
    pub no_verify: bool,
    pub fingerprint: WorktreeFingerprint,
    pub selections: Vec<PathSelection>,
    pub preview_files: Vec<PlannedFileSummary>,
    pub expected_tree: String,
    pub expected_parents: Vec<String>,
    #[serde(skip)]
    pub hunk_patches: BTreeMap<String, String>,
    pub deleted_paths: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RecoveryStatus {
    PendingCommit,
    CommittedPendingIndexSync,
    HookRewroteTree,
    ExternalIndexChanged,
    Completed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryRecord {
    pub id: String,
    pub repo_id: String,
    pub worktree_id: String,
    pub mode: CommitMode,
    #[serde(default)]
    pub head_ref: Option<String>,
    #[serde(default)]
    pub expected_parents: Option<Vec<String>>,
    pub old_head: Option<String>,
    pub expected_tree: String,
    pub original_index_sha256: String,
    pub selected_paths: Vec<String>,
    pub new_head: Option<String>,
    pub new_tree: Option<String>,
    pub status: RecoveryStatus,
    pub details: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitOutcome {
    pub new_head: String,
    pub short_head: String,
    pub new_tree: String,
    pub committed_paths: Vec<String>,
    pub mode: CommitMode,
    pub recovery_id: String,
    pub synced_index: bool,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostCommitSyncMode {
    Normal,
    PauseBeforeIndexSync,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryDiagnosis {
    pub record_id: String,
    pub can_sync_index: bool,
    pub already_committed: bool,
    pub reason: String,
}

fn val_err(msg: impl Into<String>) -> GitError {
    GitError::Validation { message: msg.into() }
}

pub fn plan_commit(
    runner: &GitRunner,
    id: &RepoIdentity,
    mode: CommitMode,
    selections: &[PathSelection],
    message: &str,
    amend: bool,
) -> GitResult<CommitPlanData> {
    plan_commit_with_options(runner, id, mode, selections, message, amend, false)
}

pub fn plan_commit_with_options(
    runner: &GitRunner,
    id: &RepoIdentity,
    mode: CommitMode,
    selections: &[PathSelection],
    message: &str,
    amend: bool,
    no_verify: bool,
) -> GitResult<CommitPlanData> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Err(val_err("Commit message cannot be empty"));
    }
    let ongoing = detect_ongoing_op(&id.git_dir);
    if ongoing != OngoingGitOp::None {
        return Err(GitError::OngoingOperation {
            operation: ongoing.as_label().into(),
        });
    }
    let status = read_status(runner, id, false, None)?;
    let mut plan = plan_commit_with_status(runner, id, &status, mode, selections, trimmed, amend)?;
    plan.no_verify = no_verify;
    Ok(plan)
}

pub fn plan_commit_with_status(
    runner: &GitRunner,
    id: &RepoIdentity,
    status: &RepoStatus,
    mode: CommitMode,
    selections: &[PathSelection],
    message: &str,
    amend: bool,
) -> GitResult<CommitPlanData> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Err(val_err("Commit message cannot be empty"));
    }
    if status.entries.iter().any(|e| e.is_conflict) {
        return Err(val_err("Resolve all conflicts before committing"));
    }
    if amend && status.unborn {
        return Err(val_err("Cannot amend when repository has no commits yet"));
    }
    if status.ongoing_op != OngoingGitOp::None {
        return Err(GitError::OngoingOperation {
            operation: status.ongoing_op.as_label().into(),
        });
    }
    let mut plan = match mode {
        CommitMode::Checkbox => {
            let mut expanded = Vec::new();
            let mut seen = HashSet::new();
            for sel in selections {
                let p = sel.path();
                if p.ends_with('/') {
                    if !status.entries.iter().any(|e| e.is_untracked && e.path == p) {
                        return Err(stale("未跟踪目录已改变"));
                    }
                    for child in crate::status::expand_untracked_dir(runner, id, p, false, None)? {
                        if seen.insert(child.path.clone()) {
                            expanded.push(PathSelection::WholeFile { path: child.path });
                        }
                    }
                } else if seen.insert(p.to_string()) {
                    expanded.push(sel.clone());
                }
            }
            plan_checkbox_commit(runner, id, status, &expanded, trimmed, amend)?
        }
        CommitMode::Stage => plan_stage_commit(runner, id, status, trimmed, amend)?,
    };
    let fp = &plan.fingerprint;
    if status.branch_oid != fp.head_oid
        || (!status.detached && fp.head_ref != format!("refs/heads/{}", status.branch_head))
        || (status.detached && fp.head_ref != "HEAD")
    {
        return Err(stale("生成预览期间分支已变化"));
    }
    plan.expected_parents = if amend {
        parents(runner, id, fp.head_oid.as_deref().ok_or_else(|| val_err("没有可以修订的提交"))?)?
    } else {
        fp.head_oid.clone().into_iter().collect()
    };
    plan.expected_tree = preview_tree(runner, id, &plan)?;
    Ok(plan)
}

fn plan_checkbox_commit(
    runner: &GitRunner,
    id: &RepoIdentity,
    status: &RepoStatus,
    selections: &[PathSelection],
    message: &str,
    amend: bool,
) -> GitResult<CommitPlanData> {
    if selections.is_empty() && !amend {
        return Err(val_err("Select at least one file or hunk to commit"));
    }
    let entry_map: HashMap<&str, &FileChangeEntry> = status.entries.iter().map(|e| (e.path.as_str(), e)).collect();
    let removed = status.removed_index_paths();
    let untracked_dirs: Vec<&FileChangeEntry> = status.entries.iter().filter(|e| e.is_untracked && e.path.ends_with('/')).collect();
    let (mut mixed, mut tracked, mut preview_files, mut deleted_paths, mut hunk_patches) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), BTreeMap::new());

    for sel in selections {
        let path = sel.path().to_string();
        let entry = entry_map
            .get(path.as_str())
            .copied()
            .or_else(|| untracked_dirs.iter().copied().find(|e| path.starts_with(&e.path)))
            .ok_or_else(|| val_err(format!("Selected path `{path}` has no uncommitted changes")))?;
        if entry.is_staged || removed.contains(path.as_str()) {
            mixed.push(path);
            continue;
        }
        let abs = safe_join_repo_path(&id.worktree_root, &path)?;
        tracked.push(path.clone());
        if entry.is_untracked && path.ends_with('/') && abs.is_dir() {
            preview_files.push(PlannedFileSummary {
                path,
                scope: "未跟踪目录".into(),
                hunk_count: None,
            });
            continue;
        }
        match sel {
            PathSelection::WholeFile { .. } => {
                let scope = if entry.worktree_status == ChangeKind::Deleted {
                    deleted_paths.push(path.clone());
                    "整文件删除"
                } else if entry.is_untracked {
                    "新增未跟踪文件"
                } else {
                    "整文件改动"
                };
                preview_files.push(PlannedFileSummary {
                    path,
                    scope: scope.into(),
                    hunk_count: None,
                });
            }
            PathSelection::Hunks { hunk_ids, .. } => {
                if entry.is_untracked || status.unborn {
                    return Err(val_err(format!(
                        "Untracked or initial-commit path `{path}` must be selected as a whole file"
                    )));
                }
                let diff = read_diff(runner, id, &DiffTarget::WorktreeVsHead { path: path.clone() }, false, None)?;
                hunk_patches.insert(path.clone(), build_selected_hunks_patch(&diff, hunk_ids)?);
                preview_files.push(PlannedFileSummary {
                    path,
                    scope: format!("已选 {} 个代码块", hunk_ids.len()),
                    hunk_count: Some(hunk_ids.len()),
                });
            }
            PathSelection::Lines { line_selections, .. } => {
                if entry.is_untracked || status.unborn {
                    return Err(val_err(format!(
                        "Untracked or initial-commit path `{path}` must be selected as a whole file"
                    )));
                }
                let diff = read_diff(runner, id, &DiffTarget::WorktreeVsHead { path: path.clone() }, false, None)?;
                hunk_patches.insert(path.clone(), build_selected_lines_patch(&diff, line_selections)?);
                let total: usize = line_selections.values().map(Vec::len).sum();
                preview_files.push(PlannedFileSummary {
                    path,
                    scope: format!("已选 {total} 行"),
                    hunk_count: Some(line_selections.len()),
                });
            }
        }
    }
    if !mixed.is_empty() {
        return Err(GitError::MixedStagedConflict { paths: mixed });
    }
    let fingerprint = capture_fingerprint(runner, id, &tracked)?;
    Ok(CommitPlanData {
        expected_tree: String::new(),
        expected_parents: Vec::new(),
        mode: CommitMode::Checkbox,
        repo_id: id.repo_id.clone(),
        worktree_id: id.worktree_id.clone(),
        message: message.into(),
        amend,
        no_verify: false,
        fingerprint,
        selections: selections.to_vec(),
        preview_files,
        hunk_patches,
        deleted_paths,
    })
}

fn plan_stage_commit(runner: &GitRunner, id: &RepoIdentity, status: &RepoStatus, message: &str, amend: bool) -> GitResult<CommitPlanData> {
    let staged: Vec<&FileChangeEntry> = status.entries.iter().filter(|e| e.is_staged).collect();
    if staged.is_empty() && !amend {
        return Err(val_err("No staged changes in Git index. Stage files or switch to checkbox mode."));
    }
    let tracked: Vec<String> = staged
        .iter()
        .flat_map(|e| std::iter::once(e.path.clone()).chain(e.orig_path.clone()))
        .collect();
    let preview_files = staged
        .iter()
        .map(|e| PlannedFileSummary {
            path: e.path.clone(),
            scope: if e.is_mixed {
                "部分已加入索引 (工作区另有未加入改动)"
            } else {
                "已加入索引"
            }
            .into(),
            hunk_count: None,
        })
        .collect();
    let selections = tracked.iter().map(|p| PathSelection::WholeFile { path: p.clone() }).collect();
    let fingerprint = capture_fingerprint(runner, id, &tracked)?;
    Ok(CommitPlanData {
        expected_tree: String::new(),
        expected_parents: Vec::new(),
        mode: CommitMode::Stage,
        repo_id: id.repo_id.clone(),
        worktree_id: id.worktree_id.clone(),
        message: message.into(),
        amend,
        no_verify: false,
        fingerprint,
        selections,
        preview_files,
        hunk_patches: BTreeMap::new(),
        deleted_paths: Vec::new(),
    })
}

struct TempIndexGuard(PathBuf);
impl TempIndexGuard {
    fn new(git_dir: &std::path::Path) -> Self {
        Self(git_dir.join(format!("lightweight-git-idx-{}.tmp", Uuid::new_v4())))
    }
}
impl Drop for TempIndexGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn stale(reason: impl Into<String>) -> GitError {
    GitError::StalePlan { reason: reason.into() }
}

fn parents(runner: &GitRunner, id: &RepoIdentity, oid: &str) -> GitResult<Vec<String>> {
    let output = runner.run_read(&id.worktree_root, &["rev-list", "--parents", "-1", oid], false, None)?;
    Ok(output.stdout_lossy().split_whitespace().skip(1).map(str::to_owned).collect())
}

// Materialize the selected tree during preview. Execution reads this immutable tree,
// so a later file appearing in a directory cannot silently join the commit.
fn preview_tree(runner: &GitRunner, id: &RepoIdentity, plan: &CommitPlanData) -> GitResult<String> {
    let temp = TempIndexGuard::new(&id.git_dir);
    let run = |args: &[&str], input: Option<&[u8]>| runner.run_write(Some(&id.worktree_root), args, Some(&temp.0), input, None);
    if plan.mode == CommitMode::Stage {
        let real = id.git_dir.join("index");
        if real.exists() {
            std::fs::copy(real, &temp.0)?;
        }
    } else {
        if let Some(head) = &plan.fingerprint.head_oid {
            run(&["read-tree", head], None)?;
        }
        let mut adds = Vec::new();
        let mut dels = Vec::new();
        let mut patch = String::new();
        for sel in &plan.selections {
            let p = sel.path();
            match sel {
                PathSelection::WholeFile { .. } if plan.deleted_paths.iter().any(|x| x == p) => dels.push(p),
                PathSelection::WholeFile { .. } => adds.push(p),
                _ => {
                    patch.push_str(plan.hunk_patches.get(p).ok_or_else(|| val_err("Missing selection patch"))?);
                    if !patch.ends_with('\n') {
                        patch.push('\n');
                    }
                }
            }
        }
        if !dels.is_empty() {
            let mut a = vec!["update-index", "--force-remove", "--"];
            a.extend(dels);
            run(&a, None)?;
        }
        if !adds.is_empty() {
            let mut a = vec!["add", "--"];
            a.extend(adds);
            run(&a, None)?;
        }
        if !patch.is_empty() {
            run(&["apply", "--cached", "-"], Some(patch.as_bytes()))?;
        }
    }
    let changed = run(&["diff", "--cached", "--name-only", "--no-renames", "--no-ext-diff", "-z"], None)?;
    let selected: HashSet<_> = plan.selections.iter().map(PathSelection::path).collect();
    for raw in changed.stdout.split(|b| *b == 0).filter(|x| !x.is_empty()) {
        let p = std::str::from_utf8(raw).map_err(|_| val_err("文件名无法无损显示，已停止提交"))?;
        if !selected.contains(p) {
            return Err(stale(format!("提交树出现预览外路径 {p}")));
        }
    }
    if !plan.amend && changed.stdout.is_empty() {
        return Err(val_err("没有可提交的变化"));
    }
    let tree = run(&["write-tree"], None)?.stdout_lossy().trim().to_string();
    verify_fingerprint(runner, id, &plan.fingerprint).map_err(stale)?;
    Ok(tree)
}

pub fn execute_commit<F: FnMut(&RecoveryRecord) -> GitResult<()>>(
    runner: &GitRunner,
    id: &RepoIdentity,
    plan: &CommitPlanData,
    sync_mode: PostCommitSyncMode,
    mut persist: F,
) -> GitResult<CommitOutcome> {
    if plan.repo_id != id.repo_id || plan.worktree_id != id.worktree_id {
        return Err(stale("Worktree 工作区与预览不一致"));
    }
    verify_fingerprint(runner, id, &plan.fingerprint).map_err(stale)?;
    let temp = TempIndexGuard::new(&id.git_dir);
    runner.run_write(
        Some(&id.worktree_root),
        &["read-tree", &plan.expected_tree],
        Some(&temp.0),
        None,
        None,
    )?;
    let selected_paths: Vec<_> = plan.selections.iter().map(|s| s.path().to_string()).collect();
    let mut rec = RecoveryRecord {
        id: Uuid::new_v4().to_string(),
        repo_id: id.repo_id.clone(),
        worktree_id: id.worktree_id.clone(),
        mode: plan.mode,
        old_head: plan.fingerprint.head_oid.clone(),
        expected_tree: plan.expected_tree.clone(),
        head_ref: Some(plan.fingerprint.head_ref.clone()),
        expected_parents: Some(plan.expected_parents.clone()),
        original_index_sha256: plan.fingerprint.real_index_sha256.clone(),
        selected_paths: selected_paths.clone(),
        new_head: None,
        new_tree: None,
        status: RecoveryStatus::PendingCommit,
        details: None,
    };
    persist(&rec)?;
    let mut args = vec!["commit", "-F", "-"];
    if plan.amend {
        args.push("--amend");
    }
    if plan.no_verify {
        args.push("--no-verify");
    }
    let perform = || {
        verify_fingerprint(runner, id, &plan.fingerprint).map_err(stale)?;
        if detect_ongoing_op(&id.git_dir) != OngoingGitOp::None {
            return Err(stale("已有其他 Git 操作正在进行"));
        }
        if id.git_dir.join("index.lock").exists() {
            return Err(GitError::LockConflict {
                message: "已有进程持有索引锁".into(),
            });
        }
        runner.run_write(Some(&id.worktree_root), &args, Some(&temp.0), Some(plan.message.as_bytes()), None)
    };
    if let Err(e) = perform() {
        if read_head_oid(runner, id).ok() == Some(rec.old_head.clone()) {
            rec.status = RecoveryStatus::Completed;
            rec.details = Some("Commit aborted before HEAD changed".into());
            persist(&rec)?;
        }
        return Err(e);
    }
    let new_head = read_head_oid(runner, id)?.ok_or_else(|| stale("提交后无法读取 HEAD，请核对历史"))?;
    let new_tree = read_commit_tree(runner, id, &new_head)?;
    rec.new_head = Some(new_head.clone());
    rec.new_tree = Some(new_tree.clone());
    rec.status = RecoveryStatus::CommittedPendingIndexSync;
    persist(&rec)?;
    if new_tree != plan.expected_tree {
        rec.status = RecoveryStatus::HookRewroteTree;
        rec.details = Some("实际提交树与预览不同，请核对钩子修改".into());
        persist(&rec)?;
        return Err(GitError::HookRewriteDetected {
            new_head,
            expected_tree: plan.expected_tree.clone(),
            actual_tree: new_tree,
        });
    }
    if parents(runner, id, &new_head)? != plan.expected_parents || head_ref(runner, id)? != plan.fingerprint.head_ref {
        return Err(stale(format!("提交 {new_head} 已生成，但分支或父提交已变化，请人工核对")));
    }
    let paused = sync_mode == PostCommitSyncMode::PauseBeforeIndexSync && plan.mode == CommitMode::Checkbox;
    if !paused {
        if compute_real_index_sha256(id)? != rec.original_index_sha256 {
            rec.status = RecoveryStatus::ExternalIndexChanged;
            persist(&rec)?;
            return Err(GitError::ExternalIndexChanged);
        }
        if plan.mode == CommitMode::Checkbox {
            sync_real_index_paths(runner, id, &rec)?;
        }
        rec.status = RecoveryStatus::Completed;
        persist(&rec)?;
    }
    Ok(CommitOutcome {
        short_head: short_oid(&new_head),
        new_head,
        new_tree,
        committed_paths: selected_paths,
        mode: plan.mode,
        recovery_id: rec.id,
        synced_index: !paused,
        warning: paused.then(|| "Paused before real index synchronization".into()),
    })
}

pub fn inspect_recovery(runner: &GitRunner, id: &RepoIdentity, rec: &RecoveryRecord) -> GitResult<RecoveryDiagnosis> {
    let diag = |can, committed, reason: String| RecoveryDiagnosis {
        record_id: rec.id.clone(),
        can_sync_index: can,
        already_committed: committed,
        reason,
    };
    let cur = read_head_oid(runner, id)?;
    if cur == rec.old_head {
        return Ok(diag(false, false, "提交尚未落地到 HEAD，可直接丢弃该恢复记录".into()));
    }
    let Some(ref exp_head) = rec.new_head else {
        return Ok(diag(
            false,
            true,
            "HEAD 已变化但记录缺少新提交编号，禁止自动重复提交，请人工核对".into(),
        ));
    };
    if cur.as_deref() != Some(exp_head.as_str()) {
        return Ok(diag(false, true, "HEAD 已继续推进，请手动核对真实索引区，禁止自动同步".into()));
    }
    if rec.mode != CommitMode::Checkbox
        || rec.worktree_id != id.worktree_id
        || rec.repo_id != id.repo_id
        || rec.head_ref.as_deref() != Some(head_ref(runner, id)?.as_str())
        || rec.expected_parents.as_ref() != Some(&parents(runner, id, exp_head)?)
    {
        return Ok(diag(false, true, "分支或提交关系与预览不一致，请人工核对索引".into()));
    }
    let tree = read_commit_tree(runner, id, exp_head)?;
    if tree != rec.expected_tree {
        return Ok(diag(
            false,
            true,
            format!(
                "提交树 ({tree}) 与预期 ({}) 不一致，可能被钩子改写，禁止自动覆盖索引",
                rec.expected_tree
            ),
        ));
    }
    if compute_real_index_sha256(id)? != rec.original_index_sha256 {
        return Ok(diag(false, true, "外部进程已改写真实索引区，禁止自动覆盖，请人工检查".into()));
    }
    Ok(diag(
        true,
        true,
        "提交已生成且真实索引区尚未同步，可安全补齐已提交路径的索引状态".into(),
    ))
}

pub fn apply_recovery(runner: &GitRunner, id: &RepoIdentity, rec: &mut RecoveryRecord) -> GitResult<RecoveryDiagnosis> {
    let diag = inspect_recovery(runner, id, rec)?;
    if !diag.can_sync_index {
        return Err(if diag.reason.contains("外部进程") {
            GitError::ExternalIndexChanged
        } else {
            val_err(diag.reason)
        });
    }
    sync_real_index_paths(runner, id, rec)?;
    rec.status = RecoveryStatus::Completed;
    rec.details = Some("Index sync recovered cleanly".into());
    Ok(RecoveryDiagnosis {
        record_id: rec.id.clone(),
        can_sync_index: false,
        already_committed: true,
        reason: "已完成真实索引区补齐同步，未重复创建提交".into(),
    })
}

fn sync_real_index_paths(runner: &GitRunner, id: &RepoIdentity, rec: &RecoveryRecord) -> GitResult<()> {
    if rec.selected_paths.is_empty() {
        return Ok(());
    }
    let new_head = rec.new_head.as_deref().ok_or_else(|| val_err("缺少已提交的 HEAD"))?;
    let index = id.git_dir.join("index");
    let lock = id.git_dir.join("index.lock");
    // Hold Git's own lock across comparison and atomic publication. Never unlink a foreign lock.
    let mut file = std::fs::OpenOptions::new().create_new(true).write(true).open(&lock).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            GitError::LockConflict {
                message: "Git 索引正由其他进程使用".into(),
            }
        } else {
            GitError::Io(e)
        }
    })?;
    let mut cleanup = TempIndexGuard(lock);
    let check = || -> GitResult<()> {
        if compute_real_index_sha256(id)? != rec.original_index_sha256 {
            return Err(GitError::ExternalIndexChanged);
        }
        if read_head_oid(runner, id)?.as_deref() != Some(new_head) || rec.head_ref.as_deref() != Some(head_ref(runner, id)?.as_str()) {
            return Err(stale("HEAD 已变化，停止索引同步"));
        }
        Ok(())
    };
    check()?;
    let candidate = TempIndexGuard::new(&id.git_dir);
    if index.exists() {
        std::fs::copy(&index, &candidate.0)?;
    }
    let mut args = vec!["restore", "--staged", "--source", new_head, "--"];
    args.extend(rec.selected_paths.iter().map(String::as_str));
    runner.run_write(Some(&id.worktree_root), &args, Some(&candidate.0), None, None)?;
    std::io::copy(&mut std::fs::File::open(&candidate.0)?, &mut file)?;
    file.sync_all()?;
    drop(file);
    check()?;
    std::fs::rename(&cleanup.0, index)?;
    cleanup.0.clear();
    Ok(())
}

pub fn stage_paths(r: &GitRunner, id: &RepoIdentity, paths: &[String]) -> GitResult<()> {
    run_path_batch(r, id, &["add", "--all", "--"], paths)
}
pub fn stage_tracked_only(r: &GitRunner, id: &RepoIdentity) -> GitResult<()> {
    r.write(&id.worktree_root, &["add", "--update"])?;
    Ok(())
}
pub fn stage_all(r: &GitRunner, id: &RepoIdentity) -> GitResult<()> {
    r.write(&id.worktree_root, &["add", "--all"])?;
    Ok(())
}
pub fn stage_intent_to_add(r: &GitRunner, id: &RepoIdentity, paths: &[String]) -> GitResult<()> {
    run_path_batch(r, id, &["add", "-N", "--"], paths)
}

pub fn unstage_paths(r: &GitRunner, id: &RepoIdentity, paths: &[String]) -> GitResult<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let prefix: &[&str] = if read_head_oid(r, id)?.is_some() {
        &["restore", "--staged", "--"]
    } else {
        &["rm", "--cached", "--force", "--"]
    };
    run_path_batch(r, id, prefix, paths)
}

pub fn stage_hunk(r: &GitRunner, id: &RepoIdentity, path: &str, hunk_id: &str) -> GitResult<()> {
    let diff = read_diff(r, id, &DiffTarget::WorktreeVsIndex { path: path.into() }, false, None)?;
    let patch = build_selected_hunks_patch(&diff, &[hunk_id.into()])?;
    r.run_write(
        Some(&id.worktree_root),
        &["apply", "--cached", "-"],
        None,
        Some(patch.as_bytes()),
        None,
    )?;
    Ok(())
}

pub fn unstage_hunk(r: &GitRunner, id: &RepoIdentity, path: &str, hunk_id: &str) -> GitResult<()> {
    let diff = read_diff(r, id, &DiffTarget::IndexVsHead { path: path.into() }, false, None)?;
    let patch = build_selected_hunks_patch(&diff, &[hunk_id.into()])?;
    r.run_write(
        Some(&id.worktree_root),
        &["apply", "--cached", "--reverse", "-"],
        None,
        Some(patch.as_bytes()),
        None,
    )?;
    Ok(())
}

pub fn stage_lines(r: &GitRunner, id: &RepoIdentity, path: &str, sel: &BTreeMap<String, Vec<usize>>) -> GitResult<()> {
    let diff = read_diff(r, id, &DiffTarget::WorktreeVsIndex { path: path.into() }, false, None)?;
    let patch = build_selected_lines_patch_dir(&diff, sel, false)?;
    r.run_write(
        Some(&id.worktree_root),
        &["apply", "--cached", "-"],
        None,
        Some(patch.as_bytes()),
        None,
    )?;
    Ok(())
}

pub fn unstage_lines(r: &GitRunner, id: &RepoIdentity, path: &str, sel: &BTreeMap<String, Vec<usize>>) -> GitResult<()> {
    let diff = read_diff(r, id, &DiffTarget::IndexVsHead { path: path.into() }, false, None)?;
    let patch = build_selected_lines_patch_dir(&diff, sel, true)?;
    r.run_write(
        Some(&id.worktree_root),
        &["apply", "--cached", "-"],
        None,
        Some(patch.as_bytes()),
        None,
    )?;
    Ok(())
}

pub fn revert_working_paths(r: &GitRunner, id: &RepoIdentity, paths: &[String]) -> GitResult<()> {
    if paths.is_empty() {
        return Ok(());
    }
    if read_head_oid(r, id)?.is_none() {
        return Err(val_err("Cannot revert working paths when HEAD has no commits yet"));
    }
    let status = read_status(r, id, false, None)?;
    let tracked: HashSet<_> = status
        .entries
        .iter()
        .filter(|e| !e.is_untracked && !e.is_conflict)
        .map(|e| e.path.as_str())
        .collect();
    let removed = status.removed_index_paths();
    for path in paths {
        if !tracked.contains(path.as_str()) {
            return Err(val_err(format!("仅可回滚仍有改动且无冲突的已跟踪文件：{path}")));
        }
        if check_restore_path(&id.worktree_root, path)? && removed.contains(path.as_str()) {
            return Err(val_err(format!("原路径已被新文件占用，已停止回滚：{path}")));
        }
    }
    run_path_batch(r, id, &["restore", "--source=HEAD", "--worktree", "--"], paths)
}

fn run_path_batch(r: &GitRunner, id: &RepoIdentity, prefix: &[&str], paths: &[String]) -> GitResult<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut args = Vec::with_capacity(prefix.len() + paths.len());
    args.extend_from_slice(prefix);
    args.extend(paths.iter().map(String::as_str));
    r.write(&id.worktree_root, &args)?;
    Ok(())
}

fn read_commit_tree(r: &GitRunner, id: &RepoIdentity, oid: &str) -> GitResult<String> {
    Ok(
        r.run_read(&id.worktree_root, &["rev-parse", &format!("{oid}^{{tree}}")], false, None)?
            .stdout_lossy()
            .trim()
            .to_string(),
    )
}
