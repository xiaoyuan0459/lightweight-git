use git_core::commit::{
    apply_recovery, execute_commit, inspect_recovery, plan_commit, plan_commit_with_options, stage_hunk, CommitMode, PathSelection,
    PostCommitSyncMode, RecoveryRecord, RecoveryStatus,
};
use git_core::config::{write_repo_user_identity, UpdateRepoUserIdentityInput};
use git_core::diff::{read_diff, DiffTarget};
use git_core::hooks::{set_repo_hook_enabled, write_repo_hook};
use git_core::identity::resolve_identity;
use git_core::process::{GitEnvConfig, GitRunner};
use git_core::status::read_status;
use git_core::GitError;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn isolated_runner(empty_global_cfg: &Path) -> GitRunner {
    GitRunner::with_env(GitEnvConfig {
        extra_env: vec![
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("GIT_CONFIG_GLOBAL".into(), empty_global_cfg.display().to_string()),
            ("GIT_AUTHOR_NAME".into(), "Test User".into()),
            ("GIT_AUTHOR_EMAIL".into(), "test@example.com".into()),
            ("GIT_COMMITTER_NAME".into(), "Test User".into()),
            ("GIT_COMMITTER_EMAIL".into(), "test@example.com".into()),
        ],
        remove_env: Vec::new(),
    })
}

fn setup_two_file_repo(temp: &TempDir) -> (GitRunner, std::path::PathBuf) {
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").expect("write empty gitconfig");
    let runner = isolated_runner(&cfg);

    let repo_dir = temp.path().join("repo");
    fs::create_dir_all(&repo_dir).expect("create repo dir");
    runner
        .run_write(Some(&repo_dir), &["init", "-b", "main"], None, None, None)
        .expect("git init");
    runner
        .run_write(Some(&repo_dir), &["config", "user.name", "Test User"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&repo_dir), &["config", "user.email", "test@example.com"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&repo_dir), &["config", "core.autocrlf", "false"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&repo_dir), &["config", "commit.gpgsign", "false"], None, None, None)
        .unwrap();

    // File A with 16 lines so hunk A1 (line 1) and hunk A2 (line 16) are independent.
    let initial_a: String = (1..=16).map(|i| format!("line-{i:02}\n")).collect();
    fs::write(repo_dir.join("file A.txt"), initial_a).expect("write initial A");
    fs::write(repo_dir.join("file B.txt"), "B-initial\n").expect("write initial B");

    runner
        .run_write(Some(&repo_dir), &["add", "file A.txt", "file B.txt"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&repo_dir), &["commit", "-m", "initial"], None, None, None)
        .unwrap();

    // Stage B's first modification, then add a worktree-only second modification to B.
    fs::write(repo_dir.join("file B.txt"), "B-staged\n").unwrap();
    runner.run_write(Some(&repo_dir), &["add", "file B.txt"], None, None, None).unwrap();
    fs::write(repo_dir.join("file B.txt"), "B-staged\nB-worktree\n").unwrap();

    // Edit file A lines 1 (A1) and 16 (A2).
    let mut edited_a: Vec<String> = (1..=16).map(|i| format!("line-{i:02}")).collect();
    edited_a[0] = "line-01-A1".to_string();
    edited_a[15] = "line-16-A2".to_string();
    fs::write(repo_dir.join("file A.txt"), format!("{}\n", edited_a.join("\n"))).unwrap();

    (runner, repo_dir)
}

#[test]
fn experiment_1_commit_only_path_counterexample_commits_both_hunks() {
    let temp = TempDir::new().unwrap();
    let (runner, repo_dir) = setup_two_file_repo(&temp);

    // Stage A1 only via temporary check, or observe `git commit --only -- "file A.txt"`.
    // In `experiments.md` scenario 1, A1 is staged, A2 is unstaged, and `git commit --only -- "file A.txt"` commits BOTH A1 and A2.
    let id = resolve_identity(&runner, &repo_dir, false).unwrap();
    let diff = read_diff(
        &runner,
        &id,
        &DiffTarget::WorktreeVsIndex { path: "file A.txt".into() },
        false,
        None,
    )
    .unwrap();
    assert_eq!(diff.hunks.len(), 2);
    stage_hunk(&runner, &id, "file A.txt", &diff.hunks[0].id).unwrap();

    runner
        .run_write(
            Some(&repo_dir),
            &["commit", "--only", "-m", "only-path-counterexample", "--", "file A.txt"],
            None,
            None,
            None,
        )
        .unwrap();

    let committed_a = runner
        .run_read(&repo_dir, &["show", "HEAD:file A.txt"], false, None)
        .unwrap()
        .stdout_lossy();
    assert!(committed_a.contains("line-01-A1"));
    assert!(committed_a.contains("line-16-A2"));

    let committed_b = runner
        .run_read(&repo_dir, &["show", "HEAD:file B.txt"], false, None)
        .unwrap()
        .stdout_lossy();
    assert_eq!(committed_b, "B-initial\n");
}

#[test]
fn experiment_2_checkbox_commits_only_a1_and_preserves_a2_and_b() {
    let temp = TempDir::new().unwrap();
    let (runner, repo_dir) = setup_two_file_repo(&temp);
    let id = resolve_identity(&runner, &repo_dir, false).unwrap();

    let diff_a = read_diff(&runner, &id, &DiffTarget::WorktreeVsHead { path: "file A.txt".into() }, false, None).unwrap();
    assert_eq!(diff_a.hunks.len(), 2);
    let a1_id = diff_a.hunks[0].id.clone();

    let plan = plan_commit(
        &runner,
        &id,
        CommitMode::Checkbox,
        &[PathSelection::Hunks {
            path: "file A.txt".into(),
            hunk_ids: vec![a1_id],
        }],
        "commit A1 only",
        false,
    )
    .unwrap();

    let mut records: Vec<RecoveryRecord> = Vec::new();
    let outcome = execute_commit(&runner, &id, &plan, PostCommitSyncMode::Normal, |rec| {
        records.push(rec.clone());
        Ok(())
    })
    .unwrap();
    assert!(outcome.synced_index);
    assert_eq!(records.last().unwrap().status, RecoveryStatus::Completed);

    let committed_a = runner
        .run_read(&repo_dir, &["show", "HEAD:file A.txt"], false, None)
        .unwrap()
        .stdout_lossy();
    assert!(committed_a.contains("line-01-A1"));
    assert!(!committed_a.contains("line-16-A2"));

    let committed_b = runner
        .run_read(&repo_dir, &["show", "HEAD:file B.txt"], false, None)
        .unwrap()
        .stdout_lossy();
    assert_eq!(committed_b, "B-initial\n");

    // Worktree retains A2 and B's worktree edit; real index still holds B staged and matches HEAD for A.
    let worktree_a = fs::read_to_string(repo_dir.join("file A.txt")).unwrap();
    assert!(worktree_a.contains("line-16-A2"));

    let status = read_status(&runner, &id, false, None).unwrap();
    let a_entry = status.entries.iter().find(|e| e.path == "file A.txt").unwrap();
    assert!(!a_entry.is_staged);
    assert!(a_entry.is_unstaged);

    let b_entry = status.entries.iter().find(|e| e.path == "file B.txt").unwrap();
    assert!(b_entry.is_staged);
    assert!(b_entry.is_unstaged);
    let staged_b = runner
        .run_read(&repo_dir, &["show", ":file B.txt"], false, None)
        .unwrap()
        .stdout_lossy();
    assert_eq!(staged_b, "B-staged\n");
}

#[test]
fn experiment_3_stage_mode_commits_staged_a1_and_existing_staged_b() {
    let temp = TempDir::new().unwrap();
    let (runner, repo_dir) = setup_two_file_repo(&temp);
    let id = resolve_identity(&runner, &repo_dir, false).unwrap();

    let diff_a = read_diff(
        &runner,
        &id,
        &DiffTarget::WorktreeVsIndex { path: "file A.txt".into() },
        false,
        None,
    )
    .unwrap();
    stage_hunk(&runner, &id, "file A.txt", &diff_a.hunks[0].id).unwrap();

    let plan = plan_commit(&runner, &id, CommitMode::Stage, &[], "stage mode commit A1+B", false).unwrap();
    let paths: Vec<&str> = plan.preview_files.iter().map(|f| f.path.as_str()).collect();
    assert!(paths.contains(&"file A.txt"));
    assert!(paths.contains(&"file B.txt"));

    execute_commit(&runner, &id, &plan, PostCommitSyncMode::Normal, |_| Ok(())).unwrap();

    let committed_a = runner
        .run_read(&repo_dir, &["show", "HEAD:file A.txt"], false, None)
        .unwrap()
        .stdout_lossy();
    assert!(committed_a.contains("line-01-A1"));
    assert!(!committed_a.contains("line-16-A2"));

    let committed_b = runner
        .run_read(&repo_dir, &["show", "HEAD:file B.txt"], false, None)
        .unwrap()
        .stdout_lossy();
    assert_eq!(committed_b, "B-staged\n");

    let worktree_b = fs::read_to_string(repo_dir.join("file B.txt")).unwrap();
    assert_eq!(worktree_b, "B-staged\nB-worktree\n");
}

#[test]
fn experiment_4_stale_preview_rejects_commit_when_external_git_stages_file() {
    let temp = TempDir::new().unwrap();
    let (runner, repo_dir) = setup_two_file_repo(&temp);
    let id = resolve_identity(&runner, &repo_dir, false).unwrap();

    let diff_a = read_diff(&runner, &id, &DiffTarget::WorktreeVsHead { path: "file A.txt".into() }, false, None).unwrap();
    let plan = plan_commit(
        &runner,
        &id,
        CommitMode::Checkbox,
        &[PathSelection::Hunks {
            path: "file A.txt".into(),
            hunk_ids: vec![diff_a.hunks[0].id.clone()],
        }],
        "should go stale",
        false,
    )
    .unwrap();
    let old_head = plan.fingerprint.head_oid.clone();

    // External process stages both A1 and A2 after preview.
    runner.run_write(Some(&repo_dir), &["add", "file A.txt"], None, None, None).unwrap();

    let err = execute_commit(&runner, &id, &plan, PostCommitSyncMode::Normal, |_| Ok(())).unwrap_err();
    assert!(matches!(err, GitError::StalePlan { .. }));

    let head_after = runner
        .run_read(&repo_dir, &["rev-parse", "HEAD"], false, None)
        .unwrap()
        .stdout_lossy()
        .trim()
        .to_string();
    assert_eq!(Some(head_after), old_head);

    let staged_a = runner
        .run_read(&repo_dir, &["show", ":file A.txt"], false, None)
        .unwrap()
        .stdout_lossy();
    assert!(staged_a.contains("line-16-A2"));
}

#[test]
fn experiment_5_interrupted_sync_recovers_without_duplicate_commit() {
    let temp = TempDir::new().unwrap();
    let (runner, repo_dir) = setup_two_file_repo(&temp);
    let id = resolve_identity(&runner, &repo_dir, false).unwrap();

    let diff_a = read_diff(&runner, &id, &DiffTarget::WorktreeVsHead { path: "file A.txt".into() }, false, None).unwrap();
    let plan = plan_commit(
        &runner,
        &id,
        CommitMode::Checkbox,
        &[PathSelection::Hunks {
            path: "file A.txt".into(),
            hunk_ids: vec![diff_a.hunks[0].id.clone()],
        }],
        "commit A1 interrupted",
        false,
    )
    .unwrap();

    let mut latest_record: Option<RecoveryRecord> = None;
    let outcome = execute_commit(&runner, &id, &plan, PostCommitSyncMode::PauseBeforeIndexSync, |rec| {
        latest_record = Some(rec.clone());
        Ok(())
    })
    .unwrap();
    assert!(!outcome.synced_index);

    let mut rec = latest_record.unwrap();
    assert_eq!(rec.status, RecoveryStatus::CommittedPendingIndexSync);

    // Before recovery: HEAD contains A1, while real index still carries old line-01 (reverse diff!).
    let staged_diff = runner
        .run_read(&repo_dir, &["diff", "--cached", "--", "file A.txt"], false, None)
        .unwrap()
        .stdout_lossy();
    assert!(staged_diff.contains("-line-01-A1"));
    assert!(staged_diff.contains("+line-01"));

    let diag = inspect_recovery(&runner, &id, &rec).unwrap();
    assert!(diag.can_sync_index);
    assert!(diag.already_committed);

    apply_recovery(&runner, &id, &mut rec).unwrap();
    assert_eq!(rec.status, RecoveryStatus::Completed);

    // After recovery: HEAD stays at `outcome.new_head` (no duplicate commit), A matches HEAD in index, B still staged.
    let cur_head = runner
        .run_read(&repo_dir, &["rev-parse", "HEAD"], false, None)
        .unwrap()
        .stdout_lossy()
        .trim()
        .to_string();
    assert_eq!(cur_head, outcome.new_head);

    let status = read_status(&runner, &id, false, None).unwrap();
    let a_entry = status.entries.iter().find(|e| e.path == "file A.txt").unwrap();
    assert!(!a_entry.is_staged);
    assert!(a_entry.is_unstaged);
    let b_entry = status.entries.iter().find(|e| e.path == "file B.txt").unwrap();
    assert!(b_entry.is_staged);
}

#[test]
fn checkbox_refuses_already_staged_path_and_keeps_unborn_head_safe() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);

    let repo_dir = temp.path().join("unborn");
    fs::create_dir_all(&repo_dir).unwrap();
    runner
        .run_write(Some(&repo_dir), &["init", "-b", "main"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&repo_dir), &["config", "user.name", "Test"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&repo_dir), &["config", "user.email", "test@example.com"], None, None, None)
        .unwrap();

    // Chinese path with spaces + second untracked file.
    fs::create_dir_all(repo_dir.join("中文 目录")).unwrap();
    fs::write(repo_dir.join("中文 目录").join("说明 文件.txt"), "hello\n").unwrap();
    fs::write(repo_dir.join("skip.txt"), "keep-untracked\n").unwrap();

    let id = resolve_identity(&runner, &repo_dir, false).unwrap();
    let plan = plan_commit(
        &runner,
        &id,
        CommitMode::Checkbox,
        &[PathSelection::WholeFile {
            path: "中文 目录/说明 文件.txt".into(),
        }],
        "initial chinese path commit",
        false,
    )
    .unwrap();

    execute_commit(&runner, &id, &plan, PostCommitSyncMode::Normal, |_| Ok(())).unwrap();

    let status = read_status(&runner, &id, false, None).unwrap();
    assert_eq!(status.entries.len(), 1);
    assert_eq!(status.entries[0].path, "skip.txt");
    assert!(status.entries[0].is_untracked);

    // Now test MixedStagedConflict refusal when a path is already staged.
    fs::write(repo_dir.join("中文 目录").join("说明 文件.txt"), "hello\nv2\n").unwrap();
    runner
        .run_write(Some(&repo_dir), &["add", "中文 目录/说明 文件.txt"], None, None, None)
        .unwrap();
    let err = plan_commit(
        &runner,
        &id,
        CommitMode::Checkbox,
        &[PathSelection::WholeFile {
            path: "中文 目录/说明 文件.txt".into(),
        }],
        "should reject mixed staged",
        false,
    )
    .unwrap_err();
    assert!(matches!(err, GitError::MixedStagedConflict { .. }));
}

#[test]
fn external_index_change_during_pause_blocks_recovery_overwrite() {
    let temp = TempDir::new().unwrap();
    let (runner, repo_dir) = setup_two_file_repo(&temp);
    let id = resolve_identity(&runner, &repo_dir, false).unwrap();

    let diff_a = read_diff(&runner, &id, &DiffTarget::WorktreeVsHead { path: "file A.txt".into() }, false, None).unwrap();
    let plan = plan_commit(
        &runner,
        &id,
        CommitMode::Checkbox,
        &[PathSelection::Hunks {
            path: "file A.txt".into(),
            hunk_ids: vec![diff_a.hunks[0].id.clone()],
        }],
        "commit before external race",
        false,
    )
    .unwrap();

    let mut latest: Option<RecoveryRecord> = None;
    execute_commit(&runner, &id, &plan, PostCommitSyncMode::PauseBeforeIndexSync, |r| {
        latest = Some(r.clone());
        Ok(())
    })
    .unwrap();
    let mut rec = latest.unwrap();

    // External git stages file A.txt completely while paused.
    runner.run_write(Some(&repo_dir), &["add", "file A.txt"], None, None, None).unwrap();

    let err = apply_recovery(&runner, &id, &mut rec).unwrap_err();
    assert!(matches!(err, GitError::ExternalIndexChanged));
    // Verify external staging was NOT overwritten.
    let staged_a = runner
        .run_read(&repo_dir, &["show", ":file A.txt"], false, None)
        .unwrap()
        .stdout_lossy();
    assert!(staged_a.contains("line-16-A2"));
}

#[test]
fn hook_mutating_tree_stops_index_sync_safely() {
    let temp = TempDir::new().unwrap();
    let (runner, repo_dir) = setup_two_file_repo(&temp);
    let id = resolve_identity(&runner, &repo_dir, false).unwrap();

    // Add a simple POSIX sh pre-commit hook (Git for Windows executes sh hooks via bundled bash).
    let hook_path = id.git_dir.join("hooks").join("pre-commit");
    fs::create_dir_all(hook_path.parent().unwrap()).unwrap();
    fs::write(
        &hook_path,
        "#!/bin/sh\necho hook-added > hook_generated.txt\ngit add hook_generated.txt\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook_path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let diff_a = read_diff(&runner, &id, &DiffTarget::WorktreeVsHead { path: "file A.txt".into() }, false, None).unwrap();
    let plan = plan_commit(
        &runner,
        &id,
        CommitMode::Checkbox,
        &[PathSelection::Hunks {
            path: "file A.txt".into(),
            hunk_ids: vec![diff_a.hunks[0].id.clone()],
        }],
        "commit with hook rewrite",
        false,
    )
    .unwrap();

    let err = execute_commit(&runner, &id, &plan, PostCommitSyncMode::Normal, |_| Ok(())).unwrap_err();
    assert!(matches!(err, GitError::HookRewriteDetected { .. }));
}

#[test]
fn linked_worktree_shares_repo_id_with_distinct_worktree_id() {
    let temp = TempDir::new().unwrap();
    let (runner, repo_dir) = setup_two_file_repo(&temp);
    let wt_dir = temp.path().join("linked-wt");

    runner
        .run_write(
            Some(&repo_dir),
            &["worktree", "add", "-b", "feature/wt", wt_dir.to_str().unwrap()],
            None,
            None,
            None,
        )
        .unwrap();

    let main_id = resolve_identity(&runner, &repo_dir, false).unwrap();
    let linked_id = resolve_identity(&runner, &wt_dir, false).unwrap();

    assert_eq!(main_id.repo_id, linked_id.repo_id);
    assert_ne!(main_id.worktree_id, linked_id.worktree_id);
    assert!(!main_id.is_linked_worktree);
    assert!(linked_id.is_linked_worktree);
}

#[test]
fn failing_pre_commit_hook_respects_no_verify_and_disable_toggle() {
    let temp = TempDir::new().unwrap();
    let (runner, repo_dir) = setup_two_file_repo(&temp);
    let id = resolve_identity(&runner, &repo_dir, false).unwrap();

    write_repo_hook(&runner, &id, "pre-commit", "#!/bin/sh\necho fail >&2\nexit 1\n", true, true).unwrap();
    fs::write(repo_dir.join("hook_test.txt"), "edit-1\n").unwrap();

    let blocked_plan = plan_commit(
        &runner,
        &id,
        CommitMode::Checkbox,
        &[PathSelection::WholeFile {
            path: "hook_test.txt".into(),
        }],
        "blocked by pre-commit",
        false,
    )
    .unwrap();
    assert!(execute_commit(&runner, &id, &blocked_plan, PostCommitSyncMode::Normal, |_| Ok(())).is_err());

    let bypass_plan = plan_commit_with_options(
        &runner,
        &id,
        CommitMode::Checkbox,
        &[PathSelection::WholeFile {
            path: "hook_test.txt".into(),
        }],
        "bypass pre-commit",
        false,
        true,
    )
    .unwrap();
    let out1 = execute_commit(&runner, &id, &bypass_plan, PostCommitSyncMode::Normal, |_| Ok(())).unwrap();
    assert!(!out1.short_head.is_empty());

    // Disable pre-commit and verify normal commit succeeds without --no-verify.
    set_repo_hook_enabled(&runner, &id, "pre-commit", false, true).unwrap();
    fs::write(repo_dir.join("hook_test.txt"), "edit-2\n").unwrap();
    let enabled_after_disable = plan_commit(
        &runner,
        &id,
        CommitMode::Checkbox,
        &[PathSelection::WholeFile {
            path: "hook_test.txt".into(),
        }],
        "commit after disable",
        false,
    )
    .unwrap();
    let out2 = execute_commit(&runner, &id, &enabled_after_disable, PostCommitSyncMode::Normal, |_| Ok(())).unwrap();
    assert_ne!(out1.new_head, out2.new_head);
}

#[test]
fn local_repo_user_identity_sets_commit_author() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("global.gitconfig");
    fs::write(&cfg, "[user]\n\tname = Global User\n\temail = global@example.invalid\n").unwrap();
    let runner = GitRunner::with_env(GitEnvConfig {
        extra_env: vec![
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("GIT_CONFIG_GLOBAL".into(), cfg.display().to_string()),
        ],
        remove_env: vec![
            "GIT_AUTHOR_NAME".into(),
            "GIT_AUTHOR_EMAIL".into(),
            "GIT_COMMITTER_NAME".into(),
            "GIT_COMMITTER_EMAIL".into(),
        ],
    });
    let repo_dir = temp.path().join("repo");
    fs::create_dir_all(&repo_dir).unwrap();
    runner
        .run_write(Some(&repo_dir), &["init", "-b", "main"], None, None, None)
        .unwrap();
    let id = resolve_identity(&runner, &repo_dir, false).unwrap();

    write_repo_user_identity(
        &runner,
        &id,
        &UpdateRepoUserIdentityInput {
            name: "Project Author".into(),
            email: "project@example.invalid".into(),
        },
        true,
    )
    .unwrap();

    fs::write(repo_dir.join("hello.txt"), "hello\n").unwrap();
    let plan = plan_commit(
        &runner,
        &id,
        CommitMode::Checkbox,
        &[PathSelection::WholeFile { path: "hello.txt".into() }],
        "initial commit",
        false,
    )
    .unwrap();
    execute_commit(&runner, &id, &plan, PostCommitSyncMode::Normal, |_| Ok(())).unwrap();
    let author = runner
        .run_read(&repo_dir, &["log", "-1", "--format=%an|%ae"], false, None)
        .unwrap()
        .stdout_lossy();
    assert_eq!(author.trim(), "Project Author|project@example.invalid");
}
