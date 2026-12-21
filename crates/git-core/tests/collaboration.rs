use git_core::commit::{execute_commit, plan_commit, revert_working_paths, stage_lines, CommitMode, PathSelection, PostCommitSyncMode};
use git_core::diff::{read_diff, DiffLineKind, DiffTarget};
use git_core::identity::{resolve_identity, OngoingGitOp};
use git_core::log::{read_file_blame, read_file_history};
use git_core::ops::{
    abort_ongoing_op, cherry_pick_commit, continue_ongoing_op, merge_ref, read_conflict_sides, rebase_onto, resolve_conflict,
    revert_commit, ConflictResolution, GitOpStatus,
};
use git_core::process::{GitEnvConfig, GitRunner};
use git_core::refs::{create_tag, delete_local_branch, delete_tag, list_branches, list_tags, push_tag};
use git_core::stash::{list_stashes, stash_apply, stash_drop, stash_pop, stash_save};
use git_core::status::read_status;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn isolated_runner(empty_global_cfg: &Path) -> GitRunner {
    GitRunner::with_env(GitEnvConfig {
        extra_env: vec![
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("GIT_CONFIG_GLOBAL".into(), empty_global_cfg.display().to_string()),
            ("GIT_AUTHOR_NAME".into(), "Collab Tester".into()),
            ("GIT_AUTHOR_EMAIL".into(), "collab@example.com".into()),
            ("GIT_COMMITTER_NAME".into(), "Collab Tester".into()),
            ("GIT_COMMITTER_EMAIL".into(), "collab@example.com".into()),
        ],
        remove_env: Vec::new(),
    })
}

fn init_repo(runner: &GitRunner, dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    runner.run_write(Some(dir), &["init", "-b", "main"], None, None, None).unwrap();
    runner
        .run_write(Some(dir), &["config", "user.name", "Collab Tester"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "user.email", "collab@example.com"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "core.autocrlf", "false"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "commit.gpgsign", "false"], None, None, None)
        .unwrap();
}

#[test]
fn line_level_commit_and_stage_separate_adjacent_modified_lines() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);
    let repo = temp.path().join("lines-repo");
    init_repo(&runner, &repo);

    let initial: String = (1..=8).map(|i| format!("line-{i}\n")).collect();
    fs::write(repo.join("notes.txt"), initial).unwrap();
    runner.run_write(Some(&repo), &["add", "notes.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&repo), &["commit", "-m", "initial"], None, None, None)
        .unwrap();

    // Adjacent lines 2 and 3 modified inside a single hunk.
    let edited = "line-1\nline-2-SELECTED\nline-3-UNSELECTED\nline-4\nline-5\nline-6\nline-7\nline-8\n";
    fs::write(repo.join("notes.txt"), edited).unwrap();

    let id = resolve_identity(&runner, &repo, false).unwrap();
    let diff = read_diff(&runner, &id, &DiffTarget::WorktreeVsHead { path: "notes.txt".into() }, false, None).unwrap();
    assert_eq!(diff.hunks.len(), 1);
    let hunk = &diff.hunks[0];

    // Pick ONLY the delete+add lines corresponding to `line-2`.
    let selected_indices: Vec<usize> = hunk
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind != DiffLineKind::Context && (l.text == "line-2" || l.text == "line-2-SELECTED"))
        .map(|(idx, _)| idx)
        .collect();
    assert_eq!(selected_indices.len(), 2);

    let mut line_map = BTreeMap::new();
    line_map.insert(hunk.id.clone(), selected_indices.clone());

    let plan = plan_commit(
        &runner,
        &id,
        CommitMode::Checkbox,
        &[PathSelection::Lines {
            path: "notes.txt".into(),
            line_selections: line_map,
        }],
        "commit only line 2",
        false,
    )
    .unwrap();
    execute_commit(&runner, &id, &plan, PostCommitSyncMode::Normal, |_| Ok(())).unwrap();

    let committed = runner
        .run_read(&repo, &["show", "HEAD:notes.txt"], false, None)
        .unwrap()
        .stdout_lossy();
    assert!(committed.contains("line-2-SELECTED"));
    assert!(committed.contains("line-3\n"));
    assert!(!committed.contains("line-3-UNSELECTED"));

    // Worktree retains line-3-UNSELECTED; real index is clean vs HEAD.
    let status = read_status(&runner, &id, false, None).unwrap();
    assert_eq!(status.entries.len(), 1);
    assert!(!status.entries[0].is_staged);
    assert!(status.entries[0].is_unstaged);

    // Stage remaining line-3 via `stage_lines`, then revert if asked.
    let diff_stage = read_diff(&runner, &id, &DiffTarget::WorktreeVsIndex { path: "notes.txt".into() }, false, None).unwrap();
    let rem_indices: Vec<usize> = diff_stage.hunks[0]
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind != DiffLineKind::Context)
        .map(|(i, _)| i)
        .collect();
    let mut stage_map = BTreeMap::new();
    stage_map.insert(diff_stage.hunks[0].id.clone(), rem_indices);
    stage_lines(&runner, &id, "notes.txt", &stage_map).unwrap();

    let after_stage = read_status(&runner, &id, false, None).unwrap();
    assert!(after_stage.entries[0].is_staged);

    // Revert working tree back to HEAD.
    revert_working_paths(&runner, &id, &["notes.txt".into()]).unwrap();
    let worktree = fs::read_to_string(repo.join("notes.txt")).unwrap();
    assert!(!worktree.contains("line-3-UNSELECTED"));
}

#[test]
fn merge_and_rebase_conflicts_expose_three_way_sides_and_recover_cleanly() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);
    let repo = temp.path().join("conflict-repo");
    init_repo(&runner, &repo);

    fs::write(repo.join("shared.txt"), "base-line\n").unwrap();
    runner.run_write(Some(&repo), &["add", "shared.txt"], None, None, None).unwrap();
    runner.run_write(Some(&repo), &["commit", "-m", "base"], None, None, None).unwrap();

    runner
        .run_write(Some(&repo), &["checkout", "-b", "topic"], None, None, None)
        .unwrap();
    fs::write(repo.join("shared.txt"), "topic-change\n").unwrap();
    runner.run_write(Some(&repo), &["add", "shared.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&repo), &["commit", "-m", "topic edit"], None, None, None)
        .unwrap();

    runner.run_write(Some(&repo), &["checkout", "main"], None, None, None).unwrap();
    fs::write(repo.join("shared.txt"), "main-change\n").unwrap();
    runner.run_write(Some(&repo), &["add", "shared.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&repo), &["commit", "-m", "main edit"], None, None, None)
        .unwrap();

    let id = resolve_identity(&runner, &repo, false).unwrap();

    // 1. Merge conflict -> read 3-way -> resolve -> continue
    let merge_res = merge_ref(&runner, &id, "topic", true).unwrap();
    assert_eq!(merge_res.status, GitOpStatus::Conflict);
    assert_eq!(merge_res.ongoing_op, OngoingGitOp::Merge);

    let sides = read_conflict_sides(&runner, &id, "shared.txt").unwrap();
    assert!(!sides.swapped_by_rebase);
    assert_eq!(sides.base_content.as_deref(), Some("base-line\n"));
    assert_eq!(sides.ours_content.as_deref(), Some("main-change\n"));
    assert_eq!(sides.theirs_content.as_deref(), Some("topic-change\n"));

    resolve_conflict(
        &runner,
        &id,
        "shared.txt",
        ConflictResolution::SaveContent {
            content: "merged-both\n".into(),
        },
        &sides.version,
    )
    .unwrap();
    let cont = continue_ongoing_op(&runner, &id, true).unwrap();
    assert_eq!(cont.status, GitOpStatus::Succeeded);
    assert_eq!(fs::read_to_string(repo.join("shared.txt")).unwrap(), "merged-both\n");

    // 2. Rebase conflict on an independent divergent branch -> verify swapped_by_rebase -> resolve -> continue, and test abort
    runner
        .run_write(Some(&repo), &["checkout", "-b", "rebased-side", "HEAD~2"], None, None, None)
        .unwrap();
    fs::write(repo.join("shared.txt"), "rebased-side-change\n").unwrap();
    runner.run_write(Some(&repo), &["add", "shared.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&repo), &["commit", "-m", "rebased-side edit"], None, None, None)
        .unwrap();

    let rb_res = rebase_onto(&runner, &id, "main", true).unwrap();
    assert_eq!(rb_res.status, GitOpStatus::Conflict);
    assert!(matches!(rb_res.ongoing_op, OngoingGitOp::Rebase | OngoingGitOp::RebaseInteractive));

    let rb_sides = read_conflict_sides(&runner, &id, "shared.txt").unwrap();
    assert!(rb_sides.swapped_by_rebase);
    assert!(rb_sides.ours_label.contains("Onto"));
    assert_eq!(rb_sides.ours_content.as_deref(), Some("merged-both\n"));
    assert_eq!(rb_sides.theirs_content.as_deref(), Some("rebased-side-change\n"));

    let aborted = abort_ongoing_op(&runner, &id).unwrap();
    assert_eq!(aborted.ongoing_op, OngoingGitOp::None);
    assert_eq!(fs::read_to_string(repo.join("shared.txt")).unwrap(), "rebased-side-change\n");

    // Retry rebase and complete it
    rebase_onto(&runner, &id, "main", true).unwrap();
    let current = read_conflict_sides(&runner, &id, "shared.txt").unwrap();
    resolve_conflict(&runner, &id, "shared.txt", ConflictResolution::AcceptTheirs, &current.version).unwrap();
    let rb_done = continue_ongoing_op(&runner, &id, true).unwrap();
    assert_eq!(rb_done.status, GitOpStatus::Succeeded);
    assert_eq!(fs::read_to_string(repo.join("shared.txt")).unwrap(), "rebased-side-change\n");
}

#[test]
fn cherry_pick_revert_stash_tags_branch_delete_and_follow_blame_work() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);

    let bare_dir = temp.path().join("remote.git");
    fs::create_dir_all(&bare_dir).unwrap();
    runner
        .run_write(Some(&bare_dir), &["init", "--bare", "-b", "main"], None, None, None)
        .unwrap();

    let repo = temp.path().join("collab");
    init_repo(&runner, &repo);
    fs::write(repo.join("old.txt"), "hello\n").unwrap();
    runner.run_write(Some(&repo), &["add", "old.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&repo), &["commit", "-m", "add old"], None, None, None)
        .unwrap();

    runner
        .run_write(
            Some(&repo),
            &["remote", "add", "origin", bare_dir.to_str().unwrap()],
            None,
            None,
            None,
        )
        .unwrap();

    // Rename file for `--follow` history + blame test
    runner
        .run_write(Some(&repo), &["mv", "old.txt", "new.txt"], None, None, None)
        .unwrap();
    fs::write(repo.join("new.txt"), "hello\nworld\n").unwrap();
    runner.run_write(Some(&repo), &["add", "new.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&repo), &["commit", "-m", "rename to new"], None, None, None)
        .unwrap();

    let id = resolve_identity(&runner, &repo, false).unwrap();

    let hist = read_file_history(&runner, &id, "new.txt", 20, false, None).unwrap();
    assert_eq!(hist.len(), 2);

    let blame = read_file_blame(&runner, &id, "new.txt", None, false, None).unwrap();
    assert_eq!(blame.len(), 2);
    assert_eq!(blame[1].text, "world");

    // Cherry-pick & revert on side branch
    runner
        .run_write(Some(&repo), &["checkout", "-b", "side"], None, None, None)
        .unwrap();
    fs::write(repo.join("side.txt"), "side-1\n").unwrap();
    runner.run_write(Some(&repo), &["add", "side.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&repo), &["commit", "-m", "side commit"], None, None, None)
        .unwrap();
    let side_oid = runner
        .run_read(&repo, &["rev-parse", "HEAD"], false, None)
        .unwrap()
        .stdout_lossy()
        .trim()
        .to_string();

    runner.run_write(Some(&repo), &["checkout", "main"], None, None, None).unwrap();
    let cp = cherry_pick_commit(&runner, &id, &side_oid, true).unwrap();
    assert_eq!(cp.status, GitOpStatus::Succeeded);
    assert!(repo.join("side.txt").exists());

    let picked_oid = runner
        .run_read(&repo, &["rev-parse", "HEAD"], false, None)
        .unwrap()
        .stdout_lossy()
        .trim()
        .to_string();
    let rv = revert_commit(&runner, &id, &picked_oid, true).unwrap();
    assert_eq!(rv.status, GitOpStatus::Succeeded);
    assert!(!repo.join("side.txt").exists());

    // Delete branch safely (force=true since side had unmerged commit vs revert)
    delete_local_branch(&runner, &id, "side", true).unwrap();
    assert!(!list_branches(&runner, &id, false, None).unwrap().iter().any(|b| b.name == "side"));

    // Tags create / list / push / delete
    create_tag(&runner, &id, "v0.2.0", None, Some("release 0.2")).unwrap();
    assert_eq!(list_tags(&runner, &id, false).unwrap().len(), 1);
    push_tag(&runner, &id, "origin", "v0.2.0", true).unwrap();
    delete_tag(&runner, &id, "v0.2.0").unwrap();
    assert!(list_tags(&runner, &id, false).unwrap().is_empty());

    // Git Stash save / list / apply conflict preservation / drop
    fs::write(repo.join("new.txt"), "hello\nworld\nstashed\n").unwrap();
    stash_save(&runner, &id, "wip-stash", false, &[]).unwrap();
    assert_eq!(list_stashes(&runner, &id, false).unwrap().len(), 1);

    // Edit working file to conflict with stash
    fs::write(repo.join("new.txt"), "hello\nworld\nconflict-local\n").unwrap();
    runner.run_write(Some(&repo), &["add", "new.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&repo), &["commit", "-m", "conflicting edit"], None, None, None)
        .unwrap();

    let pop_res = stash_pop(&runner, &id, "stash@{0}").unwrap();
    assert!(pop_res.had_conflicts);
    assert!(pop_res.stash_preserved);
    assert_eq!(list_stashes(&runner, &id, false).unwrap().len(), 1);

    // Reset conflicted index/worktree cleanly before re-applying to a clean worktree.
    runner
        .run_write(Some(&repo), &["reset", "--hard", "HEAD~1"], None, None, None)
        .unwrap();
    let apply_res = stash_apply(&runner, &id, "stash@{0}").unwrap();
    assert!(!apply_res.had_conflicts);
    stash_drop(&runner, &id, "stash@{0}").unwrap();
    assert!(list_stashes(&runner, &id, false).unwrap().is_empty());
}
