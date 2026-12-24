use super::*;
use git_core::log::LogFilter;
use git_core::process::GitEnvConfig;
use git_core::{GitError, GitRunner};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use storage::Storage;
use tempfile::TempDir;

fn test_runner(empty_cfg: &Path) -> GitRunner {
    GitRunner::with_env(GitEnvConfig {
        extra_env: vec![
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("GIT_CONFIG_GLOBAL".into(), empty_cfg.display().to_string()),
            ("GIT_AUTHOR_NAME".into(), "Workspace Tester".into()),
            ("GIT_AUTHOR_EMAIL".into(), "ws@example.com".into()),
            ("GIT_COMMITTER_NAME".into(), "Workspace Tester".into()),
            ("GIT_COMMITTER_EMAIL".into(), "ws@example.com".into()),
        ],
        remove_env: Vec::new(),
    })
}

fn create_sample_repo(runner: &GitRunner, dir: &Path, name: &str) {
    fs::create_dir_all(dir).unwrap();
    runner.run_write(Some(dir), &["init", "-b", "main"], None, None, None).unwrap();
    runner
        .run_write(Some(dir), &["config", "user.name", "Tester"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "user.email", "t@example.com"], None, None, None)
        .unwrap();
    fs::write(dir.join("readme.txt"), format!("{name}\n")).unwrap();
    runner.run_write(Some(dir), &["add", "readme.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(dir), &["commit", "-m", &format!("init {name}")], None, None, None)
        .unwrap();
}

#[tokio::test]
async fn twenty_repo_100_switch_stress_keeps_watchers_and_caches_bounded() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);

    let db_path = temp.path().join("appdata").join("state.sqlite3");
    let storage = Storage::open(&db_path).unwrap();
    let mgr = WorkspaceManager::new(storage, runner.clone(), Arc::new(|_, _| {})).unwrap();

    let mut ids = Vec::new();
    for i in 0..20 {
        let dir = temp.path().join(format!("repo-{i:02}"));
        create_sample_repo(&runner, &dir, &format!("repo-{i:02}"));
        let rec = mgr.add_repository(&dir, true).unwrap();
        ids.push(rec.worktree_id);
    }

    for step in 0..100 {
        let target = &ids[step % ids.len()];
        let focus = mgr.focus_repo(target).unwrap();
        let _status = mgr.read_status(target, focus.view_gen, false).await.unwrap();
        let _log = mgr.open_log_stream(target, Default::default(), focus.view_gen, 50).await.unwrap();
    }

    let diag = mgr.get_diagnostics().unwrap();
    assert_eq!(diag.open_repo_count, 20);
    assert!(diag.active_watcher_count <= 1);
    assert!(diag.log_cache_bytes <= manager::LOG_CACHE_LIMIT_BYTES);
    assert!(diag.diff_cache_bytes <= manager::DIFF_CACHE_LIMIT_BYTES);

    // Stale view_gen must be rejected.
    let stale_err = mgr.read_status(&ids[0], 1, false).await.unwrap_err();
    assert!(matches!(stale_err, WorkspaceError::StaleViewGen { .. }));
}

#[tokio::test]
async fn snapshot_detail_does_not_activate_watchers_or_switch_active_repo() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);

    let storage = Storage::open(&temp.path().join("state.sqlite3")).unwrap();
    let mgr = WorkspaceManager::new(storage, runner.clone(), Arc::new(|_, _| {})).unwrap();

    let dir_a = temp.path().join("repo-a");
    let dir_b = temp.path().join("repo-b");
    create_sample_repo(&runner, &dir_a, "a");
    create_sample_repo(&runner, &dir_b, "b");

    let id_a = mgr.add_repository(&dir_a, true).unwrap().worktree_id;
    let id_b = mgr.add_repository(&dir_b, true).unwrap().worktree_id;

    mgr.focus_repo(&id_a).unwrap();
    assert_eq!(mgr.get_diagnostics().unwrap().active_watcher_count, 1);

    let detail = mgr.read_snapshot_detail(&id_b).await.unwrap();
    assert_eq!(detail.worktree_id, id_b);
    assert_eq!(detail.recent_commits.len(), 1);
    // Watcher count stays 1 (active repo A only) and path traversal is blocked.
    assert_eq!(mgr.get_diagnostics().unwrap().active_watcher_count, 1);
    assert!(mgr.resolve_safe_worktree_file(&id_a, "../repo-b/readme.txt").is_err());
    assert!(mgr.resolve_safe_worktree_file(&id_a, "readme.txt").is_ok());
}

#[tokio::test]
async fn shelf_preserves_on_conflict_and_batch_checkout_commit_do_not_rollback_partial_success() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);

    let storage = Storage::open(&temp.path().join("state.sqlite3")).unwrap();
    let mgr = WorkspaceManager::new(storage, runner.clone(), Arc::new(|_, _| {})).unwrap();

    let dir_a = temp.path().join("repo-a");
    let dir_b = temp.path().join("repo-b");
    create_sample_repo(&runner, &dir_a, "a");
    create_sample_repo(&runner, &dir_b, "b");

    let id_a = mgr.add_repository(&dir_a, true).unwrap().worktree_id;
    let id_b = mgr.add_repository(&dir_b, true).unwrap().worktree_id;

    // 1. Shelf tracked + untracked changes in repo A, verify worktree clean, test conflict preservation on unshelve
    fs::write(dir_a.join("readme.txt"), "shelved-edit\n").unwrap();
    fs::write(dir_a.join("new_note.txt"), "untracked-shelved\n").unwrap();
    let shelf = mgr
        .shelve_changes(&id_a, "my-shelf".into(), vec!["readme.txt".into(), "new_note.txt".into()])
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(dir_a.join("readme.txt")).unwrap(), "a\n");
    assert!(!dir_a.join("new_note.txt").exists());
    // Isolated from repo B
    assert!(mgr.list_shelves(&id_b).unwrap().is_empty());

    // Create blocking untracked file in repo A so unshelve fails cleanly and preserves shelf
    fs::write(dir_a.join("new_note.txt"), "blocker\n").unwrap();
    assert!(mgr.unshelve(&id_a, &shelf.id, true).await.is_err());
    assert_eq!(mgr.list_shelves(&id_a).unwrap().len(), 1);

    fs::remove_file(dir_a.join("new_note.txt")).unwrap();
    mgr.unshelve(&id_a, &shelf.id, true).await.unwrap();
    assert!(mgr.list_shelves(&id_a).unwrap().is_empty());
    assert_eq!(fs::read_to_string(dir_a.join("readme.txt")).unwrap(), "shelved-edit\n");

    // 2. BatchCommit commits repo A cleanly while repo B (clean) is skipped without rolling back A
    let commit_plan = mgr
        .plan_operation(OperationPlanRequest::BatchCommit {
            items: vec![
                BatchCommitTarget {
                    worktree_id: id_a.clone(),
                    mode: git_core::commit::CommitMode::Checkbox,
                    message: "batch msg".into(),
                },
                BatchCommitTarget {
                    worktree_id: id_b.clone(),
                    mode: git_core::commit::CommitMode::Checkbox,
                    message: "batch msg".into(),
                },
            ],
        })
        .await
        .unwrap();
    assert_eq!(commit_plan.batch_preflight[0].status, BatchItemStatus::Ready);
    assert_eq!(commit_plan.batch_preflight[1].status, BatchItemStatus::Skipped);
    let commit_exec = mgr.execute_plan(&commit_plan.plan_id, |_| {}).await.unwrap();
    assert_eq!(commit_exec.batch_items.len(), 1);
    assert_eq!(commit_exec.batch_items[0].status, BatchItemStatus::Succeeded);

    // 3. BatchCheckout switches both repos to `batch-branch`, keeping repo A dirty if uncleaned or switching clean repos
    let co_plan = mgr
        .plan_operation(OperationPlanRequest::BatchCheckout {
            worktree_ids: vec![id_a.clone(), id_b.clone()],
            branch_name: "batch-branch".into(),
            create_if_missing: true,
        })
        .await
        .unwrap();
    let co_exec = mgr.execute_plan(&co_plan.plan_id, |_| {}).await.unwrap();
    assert!(co_exec.batch_items.iter().all(|i| i.status == BatchItemStatus::Succeeded));
}

#[tokio::test]
async fn live_watch_enforces_max_two_and_supports_replacement() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);

    let storage = Storage::open(&temp.path().join("state.sqlite3")).unwrap();
    let mgr = WorkspaceManager::new(storage, runner.clone(), Arc::new(|_, _| {})).unwrap();

    let mut ids = Vec::new();
    for i in 0..4 {
        let dir = temp.path().join(format!("w-{i}"));
        create_sample_repo(&runner, &dir, &format!("w-{i}"));
        ids.push(mgr.add_repository(&dir, true).unwrap().worktree_id);
    }

    assert!(matches!(
        mgr.set_live_watch(&ids[0], true, None).unwrap(),
        WatchChangeResult::Updated { .. }
    ));
    assert!(matches!(
        mgr.set_live_watch(&ids[1], true, None).unwrap(),
        WatchChangeResult::Updated { .. }
    ));

    // 3rd live watch asks to pick replacement.
    let res = mgr.set_live_watch(&ids[2], true, None).unwrap();
    match res {
        WatchChangeResult::LimitReached { limit, current_watched } => {
            assert_eq!(limit, 2);
            assert_eq!(current_watched.len(), 2);
        }
        _ => panic!("expected WatchChangeResult::LimitReached"),
    }

    // Replace ids[0] with ids[2].
    let replaced = mgr.set_live_watch(&ids[2], true, Some(&ids[0])).unwrap();
    match replaced {
        WatchChangeResult::Updated { watched_ids } => {
            assert_eq!(watched_ids.len(), 2);
            assert!(watched_ids.contains(&ids[1]));
            assert!(watched_ids.contains(&ids[2]));
        }
        _ => panic!("expected replacement success"),
    }

    // Focus one of the already watched repos -> should NOT duplicate watcher.
    mgr.focus_repo(&ids[1]).unwrap();
    assert!(mgr.get_diagnostics().unwrap().active_watcher_count <= 2);
}

#[tokio::test]
async fn batch_fetch_preflight_skips_missing_remote_and_isolates_failure() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);

    let bare_ok = temp.path().join("ok.git");
    fs::create_dir_all(&bare_ok).unwrap();
    runner.run_write(Some(&bare_ok), &["init", "--bare"], None, None, None).unwrap();

    let repo_a = temp.path().join("repo-a");
    create_sample_repo(&runner, &repo_a, "a");
    runner
        .run_write(
            Some(&repo_a),
            &["remote", "add", "origin", bare_ok.to_str().unwrap()],
            None,
            None,
            None,
        )
        .unwrap();
    runner
        .run_write(Some(&repo_a), &["push", "-u", "origin", "main"], None, None, None)
        .unwrap();

    let repo_b = temp.path().join("repo-b");
    create_sample_repo(&runner, &repo_b, "b");
    runner
        .run_write(
            Some(&repo_b),
            &["remote", "add", "origin", temp.path().join("missing.git").to_str().unwrap()],
            None,
            None,
            None,
        )
        .unwrap();

    let repo_c = temp.path().join("repo-c");
    create_sample_repo(&runner, &repo_c, "c");

    let storage = Storage::open(&temp.path().join("state.sqlite3")).unwrap();
    let mgr = WorkspaceManager::new(storage, runner, Arc::new(|_, _| {})).unwrap();

    let id_a = mgr.add_repository(&repo_a, true).unwrap().worktree_id;
    let id_b = mgr.add_repository(&repo_b, true).unwrap().worktree_id;
    let id_c = mgr.add_repository(&repo_c, true).unwrap().worktree_id;

    let summary = mgr
        .plan_operation(OperationPlanRequest::BatchFetch {
            worktree_ids: vec![id_a.clone(), id_b.clone(), id_c.clone()],
        })
        .await
        .unwrap();

    assert_eq!(summary.batch_preflight.len(), 3);
    assert_eq!(summary.batch_preflight[2].status, BatchItemStatus::Skipped);

    let result = mgr.execute_plan(&summary.plan_id, |_| {}).await.unwrap();
    let a_out = result.batch_items.iter().find(|i| i.worktree_id == id_a).unwrap();
    let b_out = result.batch_items.iter().find(|i| i.worktree_id == id_b).unwrap();
    assert_eq!(a_out.status, BatchItemStatus::Succeeded);
    assert_eq!(b_out.status, BatchItemStatus::Failed);
    assert!(b_out.can_retry);

    // Single-use plan_id cannot replay.
    let replay_err = mgr.execute_plan(&summary.plan_id, |_| {}).await.unwrap_err();
    assert!(matches!(replay_err, WorkspaceError::PlanNotFound { .. }));
}

#[tokio::test]
async fn linked_worktrees_isolate_drafts_and_force_with_lease_stops_on_stale_remote() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);

    let bare = temp.path().join("bare-up.git");
    fs::create_dir_all(&bare).unwrap();
    runner
        .run_write(Some(&bare), &["init", "--bare", "-b", "main"], None, None, None)
        .unwrap();

    let main_dir = temp.path().join("ws-main");
    create_sample_repo(&runner, &main_dir, "main");
    runner
        .run_write(
            Some(&main_dir),
            &["remote", "add", "origin", bare.to_str().unwrap()],
            None,
            None,
            None,
        )
        .unwrap();
    runner
        .run_write(Some(&main_dir), &["push", "-u", "origin", "main"], None, None, None)
        .unwrap();

    let storage = Storage::open(&temp.path().join("state.sqlite3")).unwrap();
    let mgr = WorkspaceManager::new(storage, runner.clone(), Arc::new(|_, _| {})).unwrap();
    let main_rec = mgr.add_repository(&main_dir, true).unwrap();

    let wt_dir = temp.path().join("ws-linked");
    let wt_info = mgr
        .add_worktree(
            &main_rec.worktree_id,
            wt_dir.to_string_lossy().into_owned(),
            "wt-branch".into(),
            true,
            None,
            true,
        )
        .await
        .unwrap();
    assert_eq!(wt_info.branch.as_deref(), Some("wt-branch"));

    let repos = mgr.list_repositories().unwrap();
    assert_eq!(repos.len(), 2);
    let linked_rec = repos
        .iter()
        .find(|r| r.record.worktree_id != main_rec.worktree_id)
        .unwrap()
        .record
        .clone();
    assert_eq!(linked_rec.repo_id, main_rec.repo_id);

    // Drafts are isolated per worktree_id.
    mgr.save_draft(&main_rec.worktree_id, "main", "draft on main", false).unwrap();
    mgr.save_draft(&linked_rec.worktree_id, "wt-branch", "draft on linked", false)
        .unwrap();
    assert_eq!(
        mgr.load_draft(&main_rec.worktree_id, "main").unwrap().unwrap().message,
        "draft on main"
    );
    assert_eq!(
        mgr.load_draft(&linked_rec.worktree_id, "wt-branch").unwrap().unwrap().message,
        "draft on linked"
    );

    // Dirty linked worktree cannot be removed when force=false.
    fs::write(wt_dir.join("untracked.txt"), "dirty\n").unwrap();
    assert!(mgr
        .remove_worktree(&main_rec.worktree_id, wt_info.path.clone(), false)
        .await
        .is_err());

    fs::remove_file(wt_dir.join("untracked.txt")).unwrap();
    mgr.remove_worktree(&main_rec.worktree_id, wt_info.path.clone(), false)
        .await
        .unwrap();
    assert_eq!(mgr.list_repositories().unwrap().len(), 1);

    // Plan protected force push, then simulate remote advancing via second clone before execute_plan.
    let clone2 = temp.path().join("ws-other");
    runner
        .run_write(None, &["clone", bare.to_str().unwrap(), clone2.to_str().unwrap()], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&clone2), &["config", "user.name", "Other"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&clone2), &["config", "user.email", "o@example.com"], None, None, None)
        .unwrap();
    fs::write(clone2.join("other.txt"), "ahead\n").unwrap();
    runner.run_write(Some(&clone2), &["add", "other.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&clone2), &["commit", "-m", "other commit"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&clone2), &["push", "origin", "main"], None, None, None)
        .unwrap();

    runner
        .run_write(
            Some(&main_dir),
            &["commit", "--amend", "--allow-empty", "-m", "main amended"],
            None,
            None,
            None,
        )
        .unwrap();

    let plan = mgr
        .plan_operation(OperationPlanRequest::Push {
            worktree_id: main_rec.worktree_id.clone(),
            remote: "origin".into(),
            local_branch: "main".into(),
            set_upstream: false,
            force_with_lease: true,
            no_verify: false,
            expected_remote_oid: None,
            target_commit_oid: None,
        })
        .await
        .unwrap();
    assert!(plan.push_preview.as_ref().unwrap().can_force_with_lease);

    let push_err = mgr.execute_plan(&plan.plan_id, |_| {}).await;
    assert!(push_err.is_err(), "stale remote OID must reject force-with-lease push");
}

#[tokio::test]
async fn multiple_log_sessions_paginate_independently_and_evict_bounded() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);
    let repo_dir = temp.path().join("multi-log");
    create_sample_repo(&runner, &repo_dir, "multi");

    for i in 1..=6 {
        fs::write(repo_dir.join("readme.txt"), format!("rev-{i}\n")).unwrap();
        runner.run_write(Some(&repo_dir), &["add", "readme.txt"], None, None, None).unwrap();
        let msg = if i % 2 == 0 {
            format!("feat: item {i}")
        } else {
            format!("fix: item {i}")
        };
        runner
            .run_write(Some(&repo_dir), &["commit", "-m", &msg], None, None, None)
            .unwrap();
    }

    let storage = Storage::open(&temp.path().join("state.sqlite3")).unwrap();
    let mgr = WorkspaceManager::new(storage, runner, Arc::new(|_, _| {})).unwrap();
    let rec = mgr.add_repository(&repo_dir, true).unwrap();
    let focus = mgr.focus_repo(&rec.worktree_id).unwrap();

    let all_first = mgr
        .open_log_stream(&rec.worktree_id, LogFilter::default(), focus.view_gen, 2)
        .await
        .unwrap();
    assert_eq!(all_first.commits.len(), 2);
    assert!(all_first.has_more);

    let feat_filter = LogFilter {
        text: Some("feat:".into()),
        ..LogFilter::default()
    };
    let feat_first = mgr.open_log_stream(&rec.worktree_id, feat_filter, focus.view_gen, 2).await.unwrap();
    assert_eq!(feat_first.commits.len(), 2);
    assert!(feat_first.commits.iter().all(|c| c.subject.contains("feat:")));

    // Both queries remain usable independently until LRU eviction (> 4).
    let all_second = mgr.read_log_next_page(&all_first.query_id, focus.view_gen, 2).await.unwrap();
    assert_eq!(all_second.commits.len(), 2);
    assert_ne!(all_second.commits[0].oid, all_first.commits[0].oid);

    let feat_second = mgr.read_log_next_page(&feat_first.query_id, focus.view_gen, 2).await.unwrap();
    assert_eq!(feat_second.commits.len(), 1);
    assert!(!feat_second.has_more);

    // Opening 4 more sessions must evict the oldest session (`all_first`) due to MAX_OPEN_LOG_SESSIONS = 4.
    for _ in 0..4 {
        let _ = mgr
            .open_log_stream(&rec.worktree_id, LogFilter::default(), focus.view_gen, 2)
            .await
            .unwrap();
    }
    assert!(
        mgr.read_log_next_page(&all_first.query_id, focus.view_gen, 2).await.is_err(),
        "oldest log session must be evicted once pool exceeds 4 sessions"
    );
}

#[tokio::test]
async fn scheduler_deadlock_free_on_drop_and_cancel_and_watcher_filter_invariants() {
    use crate::scheduler::{ReadScheduler, TaskPriority};
    use crate::watcher::should_ignore_git_event;
    use git_core::CancelToken;
    use notify::{Event, EventKind};
    use std::path::PathBuf;
    use std::time::Duration;

    // 1. ReadScheduler: dropping a queued future and cancelling via CancelToken must never deadlock.
    let sched = Arc::new(ReadScheduler::new());
    let p1 = sched.acquire(TaskPriority::Active, None).await.unwrap();
    let p2 = sched.acquire(TaskPriority::Active, None).await.unwrap();

    // Queue a cancelled waiter — cancelling its token must wake it immediately without releasing p1/p2.
    let tok = CancelToken::new();
    let sched_c = Arc::clone(&sched);
    let tok_c = tok.clone();
    let cancelled_task = tokio::spawn(async move { sched_c.acquire(TaskPriority::Background, Some(&tok_c)).await.is_err() });
    tokio::time::sleep(Duration::from_millis(15)).await;
    tok.cancel();
    assert!(tokio::time::timeout(Duration::from_secs(1), cancelled_task).await.unwrap().unwrap());

    // Queue a second waiter and drop its future via timeout, then release permits — subsequent acquire must succeed!
    assert!(
        tokio::time::timeout(Duration::from_millis(20), sched.acquire(TaskPriority::Active, None))
            .await
            .is_err()
    );
    drop(p1);
    drop(p2);
    let p3 = tokio::time::timeout(Duration::from_secs(1), sched.acquire(TaskPriority::Background, None))
        .await
        .expect("scheduler must not deadlock after dropped/cancelled waiters")
        .unwrap();
    drop(p3);

    // 2. Watcher filter invariants: empty paths & worktree Cargo.lock are NOT ignored; .git/index.lock & objects ARE ignored.
    let ev_empty = Event {
        kind: EventKind::Any,
        paths: vec![],
        attrs: Default::default(),
    };
    assert!(!should_ignore_git_event(&ev_empty));
    let ev_cargo_lock = Event {
        kind: EventKind::Any,
        paths: vec![PathBuf::from("/repo/Cargo.lock")],
        attrs: Default::default(),
    };
    assert!(!should_ignore_git_event(&ev_cargo_lock));
    let ev_git_lock = Event {
        kind: EventKind::Any,
        paths: vec![PathBuf::from("/repo/.git/index.lock")],
        attrs: Default::default(),
    };
    assert!(should_ignore_git_event(&ev_git_lock));
    let ev_git_obj = Event {
        kind: EventKind::Any,
        paths: vec![PathBuf::from("/repo/.git/objects/ab/cd")],
        attrs: Default::default(),
    };
    assert!(should_ignore_git_event(&ev_git_obj));
}

#[tokio::test]
async fn trust_and_continue_watch_cap_bypass_and_task_registry_cleanup() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);

    let bare = temp.path().join("bare-trust.git");
    fs::create_dir_all(&bare).unwrap();
    runner
        .run_write(Some(&bare), &["init", "--bare", "-b", "main"], None, None, None)
        .unwrap();
    let r_dir = temp.path().join("untrusted-repo");
    create_sample_repo(&runner, &r_dir, "ut");
    runner
        .run_write(Some(&r_dir), &["remote", "add", "origin", bare.to_str().unwrap()], None, None, None)
        .unwrap();

    let storage = Storage::open(&temp.path().join("state.sqlite3")).unwrap();
    let mgr = WorkspaceManager::new(storage, runner.clone(), Arc::new(|_, _| {})).unwrap();
    let rec = mgr.add_repository(&r_dir, false).unwrap();

    // 1. Plan Push while untrusted -> trust_repository(true) -> execute_plan MUST succeed (re-reads live trust!).
    let plan = mgr
        .plan_operation(OperationPlanRequest::Push {
            worktree_id: rec.worktree_id.clone(),
            remote: "origin".into(),
            local_branch: "main".into(),
            set_upstream: true,
            force_with_lease: false,
            no_verify: false,
            expected_remote_oid: None,
            target_commit_oid: None,
        })
        .await
        .unwrap();
    assert!(!plan.trusted);
    mgr.trust_repository(&rec.worktree_id, true).unwrap();
    let exec = mgr.execute_plan(&plan.plan_id, |_| {}).await.unwrap();
    assert!(exec.push_outcome.is_some());

    // 2. Bogus replace_worktree_id must NOT bypass MAX_EXTRA_LIVE_WATCHES = 2.
    let mut ids = vec![rec.worktree_id.clone()];
    for i in 1..3 {
        let d = temp.path().join(format!("cap-{i}"));
        create_sample_repo(&runner, &d, &format!("cap-{i}"));
        ids.push(mgr.add_repository(&d, true).unwrap().worktree_id);
    }
    mgr.set_live_watch(&ids[0], true, None).unwrap();
    mgr.set_live_watch(&ids[1], true, None).unwrap();
    let bypass = mgr.set_live_watch(&ids[2], true, Some("bogus-id")).unwrap();
    assert!(matches!(bypass, WatchChangeResult::LimitReached { limit: 2, .. }));
    assert_eq!(mgr.get_diagnostics().unwrap().live_watch_count, 2);

    // 3. TaskRegistry must return to 0 active tasks even after stale view_gen error.
    let _ = mgr.read_status(&ids[0], 99999, false).await;
    assert_eq!(mgr.get_diagnostics().unwrap().active_task_count, 0);
}

#[tokio::test]
async fn log_cache_bytes_tracks_session_and_focus_stays_on_chosen_repo_after_snapshot_refreshes() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);

    let mut dirs = Vec::new();
    for i in 0..3 {
        let dir = temp.path().join(format!("focus-{i}"));
        create_sample_repo(&runner, &dir, &format!("focus-{i}"));
        dirs.push(dir);
    }
    for i in 1..=5 {
        fs::write(dirs[0].join("readme.txt"), format!("step-{i}\n")).unwrap();
        runner.run_write(Some(&dirs[0]), &["add", "readme.txt"], None, None, None).unwrap();
        runner
            .run_write(Some(&dirs[0]), &["commit", "-m", &format!("commit {i}")], None, None, None)
            .unwrap();
    }

    let storage = Storage::open(&temp.path().join("state.sqlite3")).unwrap();
    let mgr = WorkspaceManager::new(storage, runner, Arc::new(|_, _| {})).unwrap();
    let ids: Vec<String> = dirs.iter().map(|d| mgr.add_repository(d, true).unwrap().worktree_id).collect();

    let focus0 = mgr.focus_repo(&ids[0]).unwrap();
    mgr.refresh_snapshot(&ids[1], TaskPriority::Background).await.unwrap();
    mgr.refresh_snapshot(&ids[2], TaskPriority::Background).await.unwrap();
    mgr.refresh_snapshot(&ids[0], TaskPriority::Background).await.unwrap();
    let active = mgr
        .list_repositories()
        .unwrap()
        .into_iter()
        .find(|r| r.is_active)
        .map(|r| r.record.worktree_id);
    assert_eq!(active.as_deref(), Some(ids[0].as_str()));

    let p1 = mgr
        .open_log_stream(&ids[0], LogFilter::default(), focus0.view_gen, 2)
        .await
        .unwrap();
    let _p2 = mgr.read_log_next_page(&p1.query_id, focus0.view_gen, 2).await.unwrap();
    assert!(mgr.get_diagnostics().unwrap().log_cache_bytes > 0);

    mgr.focus_repo(&ids[1]).unwrap();
    assert_eq!(mgr.get_diagnostics().unwrap().log_cache_bytes, 0);
}

#[cfg(unix)]
#[tokio::test]
async fn shelf_round_trip_preserves_untracked_executable_mode() {
    use std::os::unix::fs::PermissionsExt;

    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);
    let storage = Storage::open(&temp.path().join("state.sqlite3")).unwrap();
    let mgr = WorkspaceManager::new(storage, runner.clone(), Arc::new(|_, _| {})).unwrap();
    let dir = temp.path().join("repo");
    create_sample_repo(&runner, &dir, "base");
    let wt = mgr.add_repository(&dir, true).unwrap().worktree_id;
    let script = dir.join("run.sh");
    fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o751)).unwrap();

    let shelf = mgr.shelve_changes(&wt, "script".into(), vec!["run.sh".into()]).await.unwrap();
    assert!(!script.exists());
    mgr.unshelve(&wt, &shelf.id, true).await.unwrap();

    assert_eq!(fs::read_to_string(&script).unwrap(), "#!/bin/sh\nexit 0\n");
    assert_eq!(script.metadata().unwrap().permissions().mode() & 0o777, 0o751);
    assert!(mgr.list_shelves(&wt).unwrap().is_empty());
}

#[tokio::test]
async fn shelf_restore_rolls_back_index_and_worktree_and_can_retry() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);
    let storage = Storage::open(&temp.path().join("state.sqlite3")).unwrap();
    let mgr = WorkspaceManager::new(storage, runner.clone(), Arc::new(|_, _| {})).unwrap();
    let dir = temp.path().join("repo");
    create_sample_repo(&runner, &dir, "base");
    let wt = mgr.add_repository(&dir, true).unwrap().worktree_id;
    let readme = dir.join("readme.txt");
    let cached = || runner.run_read(&dir, &["show", ":readme.txt"], false, None).unwrap().stdout;
    fs::write(&readme, "staged\n").unwrap();
    runner.write(&dir, &["add", "readme.txt"]).unwrap();
    fs::write(&readme, "working\n").unwrap();
    fs::create_dir(dir.join("z-dir")).unwrap();
    fs::create_dir(dir.join("aa-dir")).unwrap();
    fs::write(dir.join("aa-dir/a.txt"), "restored before the error").unwrap();
    fs::write(dir.join("z-dir/b.txt"), "blocked file").unwrap();
    let shelf = mgr
        .shelve_changes(
            &wt,
            "two layers".into(),
            vec!["readme.txt".into(), "aa-dir/".into(), "z-dir/".into()],
        )
        .await
        .unwrap();

    fs::remove_dir(dir.join("aa-dir")).unwrap();
    fs::remove_dir(dir.join("z-dir")).unwrap();
    fs::write(dir.join("z-dir"), "unrelated blocker").unwrap();
    let err = mgr.unshelve(&wt, &shelf.id, true).await.unwrap_err();
    assert!(err.to_string().contains("已撤销已完成的步骤"), "{err}");
    assert_eq!(cached(), b"base\n");
    assert_eq!(fs::read(&readme).unwrap(), b"base\n");
    assert_eq!(fs::read(dir.join("z-dir")).unwrap(), b"unrelated blocker");
    assert!(!dir.join("aa-dir").exists());
    assert_eq!(mgr.list_shelves(&wt).unwrap().len(), 1);

    fs::remove_file(dir.join("z-dir")).unwrap();
    mgr.unshelve(&wt, &shelf.id, true).await.unwrap();
    assert_eq!(cached(), b"staged\n");
    assert_eq!(fs::read(&readme).unwrap(), b"working\n");
    assert_eq!(fs::read(dir.join("aa-dir/a.txt")).unwrap(), b"restored before the error");
    assert_eq!(fs::read(dir.join("z-dir/b.txt")).unwrap(), b"blocked file");
    assert!(mgr.list_shelves(&wt).unwrap().is_empty());
}

#[tokio::test]
async fn multi_account_credential_isolation_switch_and_use_http_path_work() {
    use crate::SaveAccountProfileInput;

    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);
    let r_a = temp.path().join("repo-a");
    let r_b = temp.path().join("repo-b");
    create_sample_repo(&runner, &r_a, "a");
    create_sample_repo(&runner, &r_b, "b");
    runner
        .run_write(
            Some(&r_a),
            &["remote", "add", "origin", "https://github.com/org/repo-a.git"],
            None,
            None,
            None,
        )
        .unwrap();
    runner
        .run_write(
            Some(&r_b),
            &["remote", "add", "origin", "https://github.com/org/repo-b.git"],
            None,
            None,
            None,
        )
        .unwrap();

    let storage = Storage::open(&temp.path().join("state.sqlite3")).unwrap();
    let mgr = WorkspaceManager::new(storage, runner.clone(), Arc::new(|_, _| {})).unwrap();
    let rec_a = mgr.add_repository(&r_a, true).unwrap();
    let rec_b = mgr.add_repository(&r_b, true).unwrap();

    let alice = mgr
        .save_account_profile(SaveAccountProfileInput {
            id: None,
            label: "Alice Work".into(),
            protocol: Some("https".into()),
            host: "github.com".into(),
            username: "alice-work".into(),
            path_scope: Some("org/repo-a.git".into()),
            auth_kind: Some("fine_grained_pat".into()),
            secret: Some("github_pat_alice_secret".into()),
            remember_in_os_manager: Some(false),
            storage_mode: None,
            vault_password: None,
            bind_worktree_id: Some(rec_a.worktree_id.clone()),
        })
        .unwrap();
    assert!(alice.has_session_secret);

    let bob = mgr
        .save_account_profile(SaveAccountProfileInput {
            id: None,
            label: "Bob Personal".into(),
            protocol: Some("https".into()),
            host: "github.com".into(),
            username: "bob-home".into(),
            path_scope: None,
            auth_kind: Some("fine_grained_pat".into()),
            secret: None,
            remember_in_os_manager: Some(false),
            storage_mode: None,
            vault_password: None,
            bind_worktree_id: Some(rec_b.worktree_id.clone()),
        })
        .unwrap();
    assert!(!bob.has_session_secret);

    let state_a = mgr.get_repo_credential_state(&rec_a.worktree_id).unwrap();
    assert_eq!(state_a.bound_account_id.as_deref(), Some(alice.id.as_str()));
    assert!(state_a.has_active_session_credential);
    assert_eq!(state_a.active_session_username.as_deref(), Some("alice-work"));

    // Switching repo A to Bob (who has no session secret) must clear Alice's session token on repo A!
    let switched = mgr.switch_repo_account(&rec_a.worktree_id, Some(&bob.id)).unwrap();
    assert_eq!(switched.bound_account_id.as_deref(), Some(bob.id.as_str()));
    assert!(!switched.has_active_session_credential);
    assert_eq!(switched.active_session_username, None);

    // Toggling credential.https://github.com.useHttpPath locally writes only repo config.
    let http_on = mgr.set_repo_use_http_path(&rec_a.worktree_id, Some(true)).unwrap();
    assert_eq!(http_on.config.use_http_path_local, Some(true));
    assert!(http_on.config.use_http_path_effective);
    let http_unset = mgr.set_repo_use_http_path(&rec_a.worktree_id, None).unwrap();
    assert_eq!(http_unset.config.use_http_path_local, None);

    // Switching back to Alice restores Alice's session credential.
    let back = mgr.switch_repo_account(&rec_a.worktree_id, Some(&alice.id)).unwrap();
    assert!(back.has_active_session_credential);
    assert_eq!(back.active_session_username.as_deref(), Some("alice-work"));

    mgr.purge_repo_os_credentials(&rec_a.worktree_id, Some("unrelated"), false).unwrap();
    assert!(
        mgr.get_repo_credential_state(&rec_a.worktree_id)
            .unwrap()
            .has_active_session_credential
    );
    mgr.purge_repo_os_credentials(&rec_a.worktree_id, None, false).unwrap();
    mgr.focus_repo(&rec_b.worktree_id).unwrap();
    mgr.focus_repo(&rec_a.worktree_id).unwrap();
    let purged = mgr.get_repo_credential_state(&rec_a.worktree_id).unwrap();
    assert!(!purged.has_active_session_credential);
    assert_eq!(purged.bound_account_id, None);
    assert_eq!(
        mgr.get_repo_credential_state(&rec_b.worktree_id).unwrap().bound_account_id,
        Some(bob.id.clone())
    );
    mgr.switch_repo_account(&rec_a.worktree_id, Some(&alice.id)).unwrap();

    // Deleting Alice removes her binding and clears the session credential.
    mgr.delete_account_profile(&alice.id, false).unwrap();
    let after_del = mgr.get_repo_credential_state(&rec_a.worktree_id).unwrap();
    assert_eq!(after_del.bound_account_id, None);
    assert!(!after_del.has_active_session_credential);
}

#[tokio::test]
async fn vault_isolates_same_ip_port_projects_locks_and_transfers_across_devices() {
    use crate::{OperationPlanRequest, SaveAccountProfileInput};

    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);

    let r_a = temp.path().join("repo-ip-a");
    let r_b = temp.path().join("repo-ip-b");
    create_sample_repo(&runner, &r_a, "a");
    create_sample_repo(&runner, &r_b, "b");
    runner
        .run_write(
            Some(&r_a),
            &["remote", "add", "origin", "http://192.168.1.10:8080/team/proj-a.git"],
            None,
            None,
            None,
        )
        .unwrap();
    runner
        .run_write(
            Some(&r_b),
            &["remote", "add", "origin", "http://192.168.1.10:8080/team/proj-b.git"],
            None,
            None,
            None,
        )
        .unwrap();

    let storage = Storage::open(&temp.path().join("dev1").join("state.sqlite3")).unwrap();
    let mgr = WorkspaceManager::new(storage, runner.clone(), Arc::new(|_, _| {})).unwrap();
    let rec_a = mgr.add_repository(&r_a, true).unwrap();
    let rec_b = mgr.add_repository(&r_b, true).unwrap();

    assert!(!mgr.get_vault_status().initialized);

    // Save two accounts on the exact same IP:port using vault_password to initialize on first save.
    let acc_a = mgr
        .save_account_profile(SaveAccountProfileInput {
            id: None,
            label: "IP Account A".into(),
            protocol: Some("http".into()),
            host: "192.168.1.10:8080".into(),
            username: "user-a".into(),
            path_scope: None,
            auth_kind: Some("fine_grained_pat".into()),
            secret: Some("tok-a-1".into()),
            remember_in_os_manager: None,
            storage_mode: Some("vault".into()),
            vault_password: Some("vault-pw-1".into()),
            bind_worktree_id: Some(rec_a.worktree_id.clone()),
        })
        .unwrap();
    assert!(acc_a.stored_in_vault);
    assert!(!acc_a.stored_in_os_manager);
    assert!(acc_a.has_session_secret);

    let acc_b = mgr
        .save_account_profile(SaveAccountProfileInput {
            id: None,
            label: "IP Account B".into(),
            protocol: Some("http".into()),
            host: "192.168.1.10:8080".into(),
            username: "user-b".into(),
            path_scope: None,
            auth_kind: Some("fine_grained_pat".into()),
            secret: Some("tok-b-1".into()),
            remember_in_os_manager: None,
            storage_mode: Some("vault".into()),
            vault_password: None,
            bind_worktree_id: Some(rec_b.worktree_id.clone()),
        })
        .unwrap();
    assert!(acc_b.stored_in_vault);

    // Editing Account B never alters Account A or Repo A's credential.
    mgr.save_account_profile(SaveAccountProfileInput {
        id: Some(acc_b.id.clone()),
        label: "IP Account B Updated".into(),
        protocol: Some("http".into()),
        host: "192.168.1.10:8080".into(),
        username: "user-b2".into(),
        path_scope: None,
        auth_kind: Some("fine_grained_pat".into()),
        secret: Some("tok-b-2".into()),
        remember_in_os_manager: None,
        storage_mode: Some("vault".into()),
        vault_password: None,
        bind_worktree_id: None,
    })
    .unwrap();

    let st_a = mgr.get_repo_credential_state(&rec_a.worktree_id).unwrap();
    let st_b = mgr.get_repo_credential_state(&rec_b.worktree_id).unwrap();
    assert_eq!(st_a.config.host, "192.168.1.10:8080");
    assert_eq!(st_a.active_session_username.as_deref(), Some("user-a"));
    assert_eq!(st_b.active_session_username.as_deref(), Some("user-b2"));
    assert!(st_a.bound_account_in_vault);

    // Locking clears session credentials and blocks remote ops & vault deletions with VAULT_LOCKED,
    // while local focus_repo & read_status continue working.
    let locked_st = mgr.lock_vault().unwrap();
    assert!(locked_st.initialized);
    assert!(!locked_st.unlocked);
    assert!(mgr.focus_repo(&rec_a.worktree_id).is_ok());
    assert!(mgr.read_status(&rec_a.worktree_id, mgr.current_view_gen(), false).await.is_ok());

    let fetch_err = mgr.fetch_single_repo(&rec_a.worktree_id, None).await.unwrap_err();
    assert_eq!(fetch_err.code(), "VAULT_LOCKED");
    let plan_err = mgr
        .plan_operation(OperationPlanRequest::Push {
            worktree_id: rec_a.worktree_id.clone(),
            remote: "origin".into(),
            local_branch: "main".into(),
            set_upstream: false,
            force_with_lease: false,
            no_verify: false,
            expected_remote_oid: None,
            target_commit_oid: None,
        })
        .await
        .unwrap_err();
    assert_eq!(plan_err.code(), "VAULT_LOCKED");
    assert_eq!(mgr.delete_account_profile(&acc_b.id, false).unwrap_err().code(), "VAULT_LOCKED");

    // Password change rotates password and restores access.
    assert_eq!(
        mgr.change_vault_password("wrong", "vault-pw-2").unwrap_err().code(),
        "VAULT_INVALID_PASSWORD"
    );
    let rotated = mgr.change_vault_password("vault-pw-1", "vault-pw-2").unwrap();
    assert!(rotated.unlocked);
    assert_eq!(
        mgr.get_repo_credential_state(&rec_a.worktree_id)
            .unwrap()
            .active_session_username
            .as_deref(),
        Some("user-a")
    );

    // Deleting Account B leaves Account A untouched.
    mgr.delete_account_profile(&acc_b.id, false).unwrap();
    assert_eq!(mgr.list_account_profiles().unwrap().len(), 1);
    assert_eq!(
        mgr.get_repo_credential_state(&rec_a.worktree_id)
            .unwrap()
            .active_session_username
            .as_deref(),
        Some("user-a")
    );

    // Export from Device 1 and import locked onto fresh Device 2.
    let export_path = temp.path().join("exported.lgvault");
    mgr.export_credential_vault(&export_path).unwrap();

    let runner2 = test_runner(&cfg);
    let storage2 = Storage::open(&temp.path().join("dev2").join("state.sqlite3")).unwrap();
    let mgr2 = WorkspaceManager::new(storage2, runner2, Arc::new(|_, _| {})).unwrap();
    let rec2_a = mgr2.add_repository(&r_a, true).unwrap();

    let imp = mgr2.import_credential_vault(&export_path, None, None).unwrap();
    assert!(imp.locked);
    assert!(mgr2.list_account_profiles().unwrap().is_empty());

    assert_eq!(mgr2.unlock_vault("wrong-pw").unwrap_err().code(), "VAULT_INVALID_PASSWORD");
    let unlocked2 = mgr2.unlock_vault("vault-pw-2").unwrap();
    assert!(unlocked2.unlocked);
    assert_eq!(unlocked2.entry_count, Some(1));

    let profiles2 = mgr2.list_account_profiles().unwrap();
    assert_eq!(profiles2.len(), 1);
    assert_eq!(profiles2[0].username, "user-a");
    assert!(profiles2[0].stored_in_vault);
    assert!(profiles2[0].has_session_secret);

    mgr2.switch_repo_account(&rec2_a.worktree_id, Some(&profiles2[0].id)).unwrap();
    assert_eq!(
        mgr2.get_repo_credential_state(&rec2_a.worktree_id)
            .unwrap()
            .active_session_username
            .as_deref(),
        Some("user-a")
    );

    // Merge import into a vault with a different local password.
    let runner3 = test_runner(&cfg);
    let storage3 = Storage::open(&temp.path().join("dev3").join("state.sqlite3")).unwrap();
    let mgr3 = WorkspaceManager::new(storage3, runner3, Arc::new(|_, _| {})).unwrap();
    mgr3.initialize_vault("device3-pw").unwrap();
    mgr3.save_account_profile(SaveAccountProfileInput {
        id: None,
        label: "Device 3 Own".into(),
        protocol: Some("https".into()),
        host: "github.com".into(),
        username: "dev3-user".into(),
        path_scope: None,
        auth_kind: Some("fine_grained_pat".into()),
        secret: Some("tok-dev3".into()),
        remember_in_os_manager: None,
        storage_mode: Some("vault".into()),
        vault_password: None,
        bind_worktree_id: None,
    })
    .unwrap();
    mgr3.lock_vault().unwrap();

    let merged = mgr3
        .import_credential_vault(&export_path, Some("vault-pw-2"), Some("device3-pw"))
        .unwrap();
    assert!(!merged.locked);
    assert_eq!(merged.imported_count, Some(1));
    assert_eq!(mgr3.list_account_profiles().unwrap().len(), 2);

    // Reset clears vault and flags while preserving profile metadata.
    let reset_st = mgr3.reset_vault().unwrap();
    assert!(!reset_st.initialized);
    assert!(!reset_st.unlocked);
    let after_reset = mgr3.list_account_profiles().unwrap();
    assert_eq!(after_reset.len(), 2);
    assert!(after_reset.iter().all(|p| !p.stored_in_vault && !p.has_session_secret));
}

#[tokio::test]
async fn vault_mode_transitions_and_fallback_cleanup_preserve_integrity() {
    use crate::SaveAccountProfileInput;

    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = test_runner(&cfg);

    let storage = Storage::open(&temp.path().join("state.sqlite3")).unwrap();
    let mgr = WorkspaceManager::new(storage, runner.clone(), Arc::new(|_, _| {})).unwrap();

    // Save a vault credential without a worktree (clone fallback flow).
    mgr.set_git_credentials(
        "192.168.1.50:8080",
        "http",
        "clone-user",
        "vault-secret-1",
        false,
        None,
        None,
        true,
        Some("Clone Account"),
        Some("fine_grained_pat"),
        Some("vault"),
        Some("master-pw-1"),
    )
    .unwrap();
    assert!(runner.stored_credential().is_some());

    // Locking vault must clear fallback credentials too.
    mgr.lock_vault().unwrap();
    assert!(runner.stored_credential().is_none());

    // Re-unlock restores the account credential; setting clone fallback again and resetting clears it.
    mgr.unlock_vault("master-pw-1").unwrap();
    let profiles = mgr.list_account_profiles().unwrap();
    assert_eq!(profiles.len(), 1);
    let profile = profiles[0].clone();
    assert!(profile.stored_in_vault);

    // Migrating a vault account to session with an invalid secret must fail WITHOUT deleting the vault entry.
    let bad_res = mgr.save_account_profile(SaveAccountProfileInput {
        id: Some(profile.id.clone()),
        label: profile.label.clone(),
        protocol: Some(profile.protocol.clone()),
        host: profile.host.clone(),
        username: profile.username.clone(),
        path_scope: profile.path_scope.clone(),
        auth_kind: Some(profile.auth_kind.clone()),
        secret: Some("bad\nsecret".into()),
        remember_in_os_manager: None,
        storage_mode: Some("session".into()),
        vault_password: None,
        bind_worktree_id: None,
    });
    assert!(bad_res.is_err());
    let still_in_vault = mgr.list_account_profiles().unwrap();
    assert!(still_in_vault[0].stored_in_vault);
    mgr.lock_vault().unwrap();
    mgr.unlock_vault("master-pw-1").unwrap();
    assert_eq!(runner.account_credential(&profile.id).unwrap().password, "vault-secret-1");

    // Updating the same account via set_git_credentials in "session" mode removes it from the vault,
    // so subsequent lock/unlock does not resurrect the old vault secret.
    mgr.set_git_credentials(
        "192.168.1.50:8080",
        "http",
        "clone-user",
        "session-secret-2",
        false,
        None,
        None,
        true,
        Some("Clone Account"),
        Some("fine_grained_pat"),
        Some("session"),
        None,
    )
    .unwrap();
    let after_session = mgr.list_account_profiles().unwrap();
    assert!(!after_session[0].stored_in_vault);
    assert!(runner.stored_credential().is_some());

    mgr.lock_vault().unwrap();
    mgr.unlock_vault("master-pw-1").unwrap();
    assert_eq!(mgr.get_vault_status().entry_count, Some(0));
    assert!(!mgr.list_account_profiles().unwrap()[0].stored_in_vault);
    assert_eq!(runner.account_credential(&profile.id).unwrap().password, "session-secret-2");

    // Save back to vault as fallback and verify reset_vault clears fallback as well.
    mgr.set_git_credentials(
        "192.168.1.50:8080",
        "http",
        "clone-user",
        "vault-secret-3",
        false,
        None,
        None,
        true,
        Some("Clone Account"),
        Some("fine_grained_pat"),
        Some("vault"),
        None,
    )
    .unwrap();
    assert!(runner.stored_credential().is_some());
    mgr.reset_vault().unwrap();
    assert!(runner.stored_credential().is_none());
}

#[tokio::test]
async fn workspace_identity_and_hooks_respect_trust_and_repo_isolation() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("global.gitconfig");
    fs::write(&cfg, "[user]\n\tname = Global Dev\n\temail = global@example.com\n").unwrap();
    let runner = test_runner(&cfg);

    let db_path = temp.path().join("appdata").join("state.sqlite3");
    let storage = Storage::open(&db_path).unwrap();
    let mgr = WorkspaceManager::new(storage, runner.clone(), Arc::new(|_, _| {})).unwrap();

    let dir_a = temp.path().join("repo-a");
    let dir_b = temp.path().join("repo-b");
    create_sample_repo(&runner, &dir_a, "A");
    create_sample_repo(&runner, &dir_b, "B");

    // Add repo A as untrusted initially, repo B as trusted.
    let rec_a = mgr.add_repository(&dir_a, false).unwrap();
    let rec_b = mgr.add_repository(&dir_b, true).unwrap();

    assert!(matches!(
        mgr.write_repo_user_identity(
            &rec_a.worktree_id,
            git_core::config::UpdateRepoUserIdentityInput {
                name: "Alice".into(),
                email: "alice@example.com".into(),
            },
        )
        .await,
        Err(WorkspaceError::Git(GitError::UntrustedRepo))
    ));
    assert!(matches!(
        mgr.write_repo_hook(&rec_a.worktree_id, "pre-commit".into(), "#!/bin/sh\nexit 0\n".into(), true)
            .await,
        Err(WorkspaceError::Git(GitError::UntrustedRepo))
    ));

    // Trust repo A and update local identity without affecting repo B.
    mgr.trust_repository(&rec_a.worktree_id, true).unwrap();
    let updated_a = mgr
        .write_repo_user_identity(
            &rec_a.worktree_id,
            git_core::config::UpdateRepoUserIdentityInput {
                name: "Alice Local".into(),
                email: "alice-local@example.com".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(updated_a.local_name.as_deref(), Some("Alice Local"));
    assert_eq!(updated_a.local_email.as_deref(), Some("alice-local@example.com"));
    assert_eq!(updated_a.name_source, "local");

    let id_b = mgr.read_repo_user_identity(&rec_b.worktree_id).await.unwrap();
    assert_eq!(id_b.local_name.as_deref(), Some("Tester"));
    assert_ne!(id_b.local_name, updated_a.local_name);

    // Manage hooks on repo A and verify repo B remains clean.
    let ov_a = mgr.set_repo_hooks_path(&rec_a.worktree_id, ".githooks".into()).await.unwrap();
    assert!(ov_a.inside_worktree);
    let detail = mgr
        .write_repo_hook(&rec_a.worktree_id, "pre-commit".into(), "#!/bin/sh\nexit 0\n".into(), true)
        .await
        .unwrap();
    assert!(detail.enabled);
    let toggled = mgr
        .set_repo_hook_enabled(&rec_a.worktree_id, "pre-commit".into(), false)
        .await
        .unwrap();
    assert!(!toggled.enabled);
    let fetched = mgr.read_repo_hook(&rec_a.worktree_id, "pre-commit".into()).await.unwrap();
    assert!(!fetched.enabled);
    assert_eq!(fetched.content, "#!/bin/sh\nexit 0\n");

    let hooks_b = mgr.list_repo_hooks(&rec_b.worktree_id).await.unwrap();
    assert!(!hooks_b.hooks.iter().find(|h| h.name == "pre-commit").unwrap().exists);

    mgr.delete_repo_hook(&rec_a.worktree_id, "pre-commit".into()).await.unwrap();
    let hooks_a_after = mgr.list_repo_hooks(&rec_a.worktree_id).await.unwrap();
    assert!(!hooks_a_after.hooks.iter().find(|h| h.name == "pre-commit").unwrap().exists);
}
