use git_core::hooks::{set_repo_hook_enabled, write_repo_hook};
use git_core::identity::resolve_identity;
use git_core::log::{list_tree_at_revision, read_blob_at_revision, read_block_history, BlockHistoryQuery, GitLogSession, LogFilter};
use git_core::ops::GitOpStatus;
use git_core::process::{GitEnvConfig, GitRunner};
use git_core::remote::{execute_push_with_options, fetch_remote, preview_push_up_to, PushOptions};
use git_core::rewrite::{
    create_fixup_commit, execute_interactive_rebase, find_cherry_picked_oids, plan_interactive_rebase, preview_reset, reset_to_commit,
    reword_commit, uncommit_head, RebaseAction, ResetMode,
};
use git_core::status::read_status;
use git_core::worktree::{
    add_worktree, inspect_repo_capabilities, list_worktrees, prune_worktrees, read_exclude_file, remove_worktree, set_sparse_checkout,
    set_worktree_lock, unshallow_repo, write_exclude_file,
};
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn isolated_runner(empty_global_cfg: &Path) -> GitRunner {
    GitRunner::with_env(GitEnvConfig {
        extra_env: vec![
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("GIT_CONFIG_GLOBAL".into(), empty_global_cfg.display().to_string()),
            ("GIT_AUTHOR_NAME".into(), "DeepTester".into()),
            ("GIT_AUTHOR_EMAIL".into(), "deep@example.com".into()),
            ("GIT_COMMITTER_NAME".into(), "DeepTester".into()),
            ("GIT_COMMITTER_EMAIL".into(), "deep@example.com".into()),
        ],
        remove_env: Vec::new(),
    })
}

fn init_repo(runner: &GitRunner, dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    runner.run_write(Some(dir), &["init", "-b", "main"], None, None, None).unwrap();
    runner
        .run_write(Some(dir), &["config", "user.name", "DeepTester"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "user.email", "deep@example.com"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "core.autocrlf", "false"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "commit.gpgsign", "false"], None, None, None)
        .unwrap();
}

fn commit_file(runner: &GitRunner, dir: &Path, name: &str, content: &str, msg: &str) -> String {
    let full = dir.join(name);
    if let Some(p) = full.parent() {
        fs::create_dir_all(p).unwrap();
    }
    fs::write(&full, content).unwrap();
    runner.run_write(Some(dir), &["add", name], None, None, None).unwrap();
    runner.run_write(Some(dir), &["commit", "-m", msg], None, None, None).unwrap();
    runner
        .run_read(dir, &["rev-parse", "HEAD"], false, None)
        .unwrap()
        .stdout_lossy()
        .trim()
        .to_string()
}

#[test]
fn reset_and_uncommit_restore_message_and_preview_commits() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);
    let repo = temp.path().join("reset-repo");
    init_repo(&runner, &repo);

    let c1 = commit_file(&runner, &repo, "a.txt", "1\n", "first commit");
    let _c2 = commit_file(&runner, &repo, "b.txt", "2\n", "second commit\n\nbody line");

    let id = resolve_identity(&runner, &repo, false).unwrap();
    let preview = preview_reset(&runner, &id, &c1).unwrap();
    assert_eq!(preview.target_oid, c1);
    assert_eq!(preview.commits_to_move.len(), 1);
    assert_eq!(preview.commits_to_move[0].subject, "second commit");

    let outcome = uncommit_head(&runner, &id, true).unwrap();
    assert!(outcome.previous_message.contains("second commit"));
    assert!(outcome.previous_message.contains("body line"));
    let st_after_uncommit = read_status(&runner, &id, false, None).unwrap();
    assert_eq!(st_after_uncommit.branch_oid.as_deref(), Some(c1.as_str()));
    assert!(st_after_uncommit.entries.iter().any(|e| e.path == "b.txt" && e.is_staged));

    reset_to_commit(&runner, &id, &c1, ResetMode::Hard, true).unwrap();
    assert!(!repo.join("b.txt").exists());
}

#[test]
fn interactive_rebase_reword_squash_fixup_drop_and_reorder() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);
    let repo = temp.path().join("irebase-repo");
    init_repo(&runner, &repo);

    let c1 = commit_file(&runner, &repo, "base.txt", "base\n", "base commit");
    let c2 = commit_file(&runner, &repo, "alpha.txt", "a1\n", "feat: alpha");
    let c3 = commit_file(&runner, &repo, "beta.txt", "b1\n", "feat: beta");
    let c4 = commit_file(&runner, &repo, "fix.txt", "f1\n", "temp fixup");
    let c5 = commit_file(&runner, &repo, "drop.txt", "drop\n", "drop this commit");
    let c6 = commit_file(&runner, &repo, "sq.txt", "sq1\n", "squash tail");

    let id = resolve_identity(&runner, &repo, false).unwrap();
    let plan = plan_interactive_rebase(&runner, &id, &c1).unwrap();
    assert_eq!(plan.items.len(), 5);
    assert!(!plan.has_merges);

    let mut i2 = plan.items.iter().find(|i| i.oid == c2).unwrap().clone();
    let i3 = plan.items.iter().find(|i| i.oid == c3).unwrap().clone();
    let mut i4 = plan.items.iter().find(|i| i.oid == c4).unwrap().clone();
    let mut i5 = plan.items.iter().find(|i| i.oid == c5).unwrap().clone();
    let mut i6 = plan.items.iter().find(|i| i.oid == c6).unwrap().clone();

    i2.action = RebaseAction::Reword;
    i2.new_message = Some("feat: alpha renamed".to_string());
    i4.action = RebaseAction::Fixup;
    i6.action = RebaseAction::Squash;
    i6.new_message = Some("feat: beta+squash".to_string());
    i5.action = RebaseAction::Drop;

    let items = vec![i2, i4, i3, i6, i5];
    let res = execute_interactive_rebase(&runner, &id, &plan.base_oid, &items, true).unwrap();
    assert_eq!(res.status, GitOpStatus::Succeeded);

    let log_out = runner.run_read(&repo, &["log", "--format=%s"], false, None).unwrap().stdout_lossy();
    let subjects: Vec<&str> = log_out.lines().collect();
    assert_eq!(subjects, vec!["feat: beta+squash", "feat: alpha renamed", "base commit"]);
    assert!(repo.join("alpha.txt").exists());
    assert!(repo.join("fix.txt").exists());
    assert!(repo.join("sq.txt").exists());
    assert!(!repo.join("drop.txt").exists());

    // Reword HEAD directly + create fixup commit.
    let head_oid = runner
        .run_read(&repo, &["rev-parse", "HEAD"], false, None)
        .unwrap()
        .stdout_lossy()
        .trim()
        .to_string();
    let rw = reword_commit(&runner, &id, &head_oid, "feat: beta final", true).unwrap();
    assert_eq!(rw.status, GitOpStatus::Succeeded);

    fs::write(repo.join("beta.txt"), "b2\n").unwrap();
    runner.run_write(Some(&repo), &["add", "beta.txt"], None, None, None).unwrap();
    let new_head = runner
        .run_read(&repo, &["rev-parse", "HEAD"], false, None)
        .unwrap()
        .stdout_lossy()
        .trim()
        .to_string();
    let short_fixup = create_fixup_commit(&runner, &id, &new_head, true).unwrap();
    assert!(!short_fixup.is_empty());
    let top_msg = runner
        .run_read(&repo, &["log", "-1", "--format=%s", "HEAD"], false, None)
        .unwrap()
        .stdout_lossy();
    assert_eq!(top_msg.trim(), "fixup! feat: beta final");
}

#[test]
fn protected_force_with_lease_rejects_when_remote_changes_and_push_up_to_works() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);

    let bare = temp.path().join("upstream.git");
    fs::create_dir_all(&bare).unwrap();
    runner
        .run_write(Some(&bare), &["init", "--bare", "-b", "main"], None, None, None)
        .unwrap();

    let repo_a = temp.path().join("clone-a");
    init_repo(&runner, &repo_a);
    runner
        .run_write(
            Some(&repo_a),
            &["remote", "add", "origin", bare.to_str().unwrap()],
            None,
            None,
            None,
        )
        .unwrap();
    let c1 = commit_file(&runner, &repo_a, "m.txt", "1\n", "c1");
    runner
        .run_write(Some(&repo_a), &["push", "-u", "origin", "main"], None, None, None)
        .unwrap();

    let repo_b = temp.path().join("clone-b");
    runner
        .run_write(None, &["clone", bare.to_str().unwrap(), repo_b.to_str().unwrap()], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&repo_b), &["config", "user.name", "DeepTester"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&repo_b), &["config", "user.email", "deep@example.com"], None, None, None)
        .unwrap();

    // Advance remote from clone-a after clone-b observed c1.
    let c2 = commit_file(&runner, &repo_a, "m2.txt", "2\n", "c2 remote ahead");
    runner
        .run_write(Some(&repo_a), &["push", "origin", "main"], None, None, None)
        .unwrap();

    // In clone-b, amend/rewrite local history and attempt force-with-lease expecting old c1.
    runner
        .run_write(
            Some(&repo_b),
            &["commit", "--amend", "--allow-empty", "-m", "rewritten c1"],
            None,
            None,
            None,
        )
        .unwrap();
    let id_b = resolve_identity(&runner, &repo_b, false).unwrap();
    let pv_stale = preview_push_up_to(&runner, &id_b, None).unwrap();
    assert_eq!(pv_stale.expected_remote_oid.as_deref(), Some(c1.as_str()));
    assert!(pv_stale.can_force_with_lease);

    let rejected = execute_push_with_options(
        &runner,
        &id_b,
        PushOptions {
            remote: "origin",
            local_branch: "main",
            remote_branch: Some("main"),
            set_upstream: false,
            force_with_lease: true,
            no_verify: false,
            expected_remote_oid: pv_stale.expected_remote_oid.as_deref(),
            target_commit_oid: None,
        },
        true,
    );
    assert!(rejected.is_err(), "stale lease must be rejected by remote");

    // Fetch latest remote ref c2, then force-with-lease succeeds.
    fetch_remote(&runner, &id_b, Some("origin"), true, None).unwrap();
    let pv_fresh = preview_push_up_to(&runner, &id_b, None).unwrap();
    assert_eq!(pv_fresh.expected_remote_oid.as_deref(), Some(c2.as_str()));
    let accepted = execute_push_with_options(
        &runner,
        &id_b,
        PushOptions {
            remote: "origin",
            local_branch: "main",
            remote_branch: Some("main"),
            set_upstream: false,
            force_with_lease: true,
            no_verify: false,
            expected_remote_oid: pv_fresh.expected_remote_oid.as_deref(),
            target_commit_oid: None,
        },
        true,
    )
    .unwrap();
    assert_eq!(accepted.branch, "main");

    // Push-up-to-commit only pushes f1 even though f2 is local HEAD on feature branch.
    runner
        .run_write(Some(&repo_a), &["checkout", "-b", "feature"], None, None, None)
        .unwrap();
    let f1 = commit_file(&runner, &repo_a, "f1.txt", "f1\n", "feature 1");
    let _f2 = commit_file(&runner, &repo_a, "f2.txt", "f2\n", "feature 2");
    let id_a = resolve_identity(&runner, &repo_a, false).unwrap();
    let pv_part = preview_push_up_to(&runner, &id_a, Some(&f1)).unwrap();
    assert_eq!(pv_part.target_commit_oid.as_deref(), Some(f1.as_str()));
    execute_push_with_options(
        &runner,
        &id_a,
        PushOptions {
            remote: "origin",
            local_branch: "feature",
            remote_branch: Some("feature"),
            set_upstream: true,
            force_with_lease: false,
            no_verify: false,
            expected_remote_oid: None,
            target_commit_oid: Some(&f1),
        },
        true,
    )
    .unwrap();
    let bare_feature = runner
        .run_read(&bare, &["rev-parse", "refs/heads/feature"], false, None)
        .unwrap()
        .stdout_lossy()
        .trim()
        .to_string();
    assert_eq!(bare_feature, f1);
}

#[test]
fn worktree_lifecycle_blocks_dirty_remove_and_supports_lock_prune() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);
    let main_dir = temp.path().join("main-wt");
    init_repo(&runner, &main_dir);
    commit_file(&runner, &main_dir, "root.txt", "ok\n", "init");

    let id = resolve_identity(&runner, &main_dir, false).unwrap();
    let wt2_dir = temp.path().join("linked-wt2");
    let wt2 = add_worktree(&runner, &id, &wt2_dir, "wt-feat", true, None, true).unwrap();
    assert!(!wt2.is_main);
    assert_eq!(wt2.branch.as_deref(), Some("wt-feat"));

    let listed = list_worktrees(&runner, &id, false).unwrap();
    assert_eq!(listed.len(), 2);

    // Dirty file inside wt2 blocks non-forced remove.
    fs::write(wt2_dir.join("dirty.txt"), "uncommitted\n").unwrap();
    assert!(remove_worktree(&runner, &id, &wt2_dir, false, true).is_err());

    fs::remove_file(wt2_dir.join("dirty.txt")).unwrap();
    set_worktree_lock(&runner, &id, &wt2_dir, true, Some("in use"), true).unwrap();
    assert!(remove_worktree(&runner, &id, &wt2_dir, false, true).is_err());

    set_worktree_lock(&runner, &id, &wt2_dir, false, None, true).unwrap();
    remove_worktree(&runner, &id, &wt2_dir, false, true).unwrap();
    assert_eq!(list_worktrees(&runner, &id, false).unwrap().len(), 1);

    // Manually removed worktree directory becomes prunable.
    let wt3_dir = temp.path().join("linked-wt3");
    add_worktree(&runner, &id, &wt3_dir, "wt-prune", true, None, true).unwrap();
    fs::remove_dir_all(&wt3_dir).unwrap();
    let before_prune = list_worktrees(&runner, &id, false).unwrap();
    assert!(before_prune.iter().any(|w| w.is_prunable));
    prune_worktrees(&runner, &id, true).unwrap();
    assert_eq!(list_worktrees(&runner, &id, false).unwrap().len(), 1);
}

#[test]
fn special_repo_capabilities_exclude_tree_blob_regex_and_block_history() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);
    let src_repo = temp.path().join("src-repo");
    init_repo(&runner, &src_repo);

    commit_file(
        &runner,
        &src_repo,
        "sub/doc.txt",
        "alpha line\nmiddle\nbeta line\n",
        "feat(alpha): initial lines",
    );
    commit_file(
        &runner,
        &src_repo,
        "sub/doc.txt",
        "alpha line\nmiddle edited\nbeta line\n",
        "fix(gamma): change middle",
    );
    commit_file(&runner, &src_repo, "sub/data.bin", "plain", "tag helper");
    runner.run_write(Some(&src_repo), &["tag", "v1"], None, None, None).unwrap();

    // Shallow clone via file:// URL so depth=1 takes effect cleanly.
    let file_url = format!("file:///{}", src_repo.to_string_lossy().replace('\\', "/"));
    let shallow_dir = temp.path().join("shallow-clone");
    runner
        .run_write(
            None,
            &["clone", "--depth", "1", &file_url, shallow_dir.to_str().unwrap()],
            None,
            None,
            None,
        )
        .unwrap();
    let id_shallow = resolve_identity(&runner, &shallow_dir, false).unwrap();
    let caps = inspect_repo_capabilities(&runner, &id_shallow, false).unwrap();
    assert!(caps.is_shallow);
    unshallow_repo(&runner, &id_shallow, true).unwrap();
    let caps_after = inspect_repo_capabilities(&runner, &id_shallow, false).unwrap();
    assert!(!caps_after.is_shallow);

    // Sparse checkout set & disable.
    let applied = set_sparse_checkout(&runner, &id_shallow, &["sub".into()], true).unwrap();
    assert_eq!(applied, vec!["sub"]);
    assert!(
        inspect_repo_capabilities(&runner, &id_shallow, false)
            .unwrap()
            .sparse_checkout_enabled
    );
    set_sparse_checkout(&runner, &id_shallow, &[], true).unwrap();
    assert!(
        !inspect_repo_capabilities(&runner, &id_shallow, false)
            .unwrap()
            .sparse_checkout_enabled
    );

    // Exclude file write/read hides local ignored file.
    write_exclude_file(&id_shallow, "*.local_ignore\n", true).unwrap();
    assert!(read_exclude_file(&id_shallow).unwrap().contains("*.local_ignore"));
    fs::write(shallow_dir.join("tmp.local_ignore"), "secret\n").unwrap();
    let st = read_status(&runner, &id_shallow, false, None).unwrap();
    assert!(!st.entries.iter().any(|e| e.path == "tmp.local_ignore"));

    // Tree browse & blob preview at HEAD.
    let root_entries = list_tree_at_revision(&runner, &id_shallow, "HEAD", None, false, None).unwrap();
    assert!(root_entries.iter().any(|e| e.kind == "tree" && e.name == "sub"));
    let sub_entries = list_tree_at_revision(&runner, &id_shallow, "HEAD", Some("sub"), false, None).unwrap();
    assert!(sub_entries.iter().any(|e| e.path == "sub/doc.txt" && e.kind == "blob"));
    let blob = read_blob_at_revision(&runner, &id_shallow, "HEAD", "sub/doc.txt", false, None).unwrap();
    assert!(!blob.is_binary);
    assert!(blob.content.contains("middle edited"));

    // Regex search on log.
    let mut sess = GitLogSession::open(
        &runner,
        &id_shallow,
        &LogFilter {
            text: Some("alpha|gamma".into()),
            use_regex: true,
            ..Default::default()
        },
        false,
    )
    .unwrap();
    let page = sess.next_page(50, None).unwrap();
    assert_eq!(page.commits.len(), 2);

    // Block history on line 2 includes both line creation and line edit; line 3 only creation.
    let block_commits = read_block_history(
        &runner,
        &id_shallow,
        BlockHistoryQuery {
            rel_path: "sub/doc.txt",
            start_line: 2,
            end_line: 2,
            rev_opt: Some("HEAD"),
            limit: 20,
        },
        false,
        None,
    )
    .unwrap();
    assert_eq!(block_commits.len(), 2);
    assert_eq!(block_commits[0].subject, "fix(gamma): change middle");

    let line3_commits = read_block_history(
        &runner,
        &id_shallow,
        BlockHistoryQuery {
            rel_path: "sub/doc.txt",
            start_line: 3,
            end_line: 3,
            rev_opt: Some("HEAD"),
            limit: 20,
        },
        false,
        None,
    )
    .unwrap();
    assert_eq!(line3_commits.len(), 1);
    assert_eq!(line3_commits[0].subject, "feat(alpha): initial lines");

    // Cherry-pick equivalency detection via `git cherry` on diverged branches.
    runner
        .run_write(Some(&shallow_dir), &["checkout", "-b", "branch-up"], None, None, None)
        .unwrap();
    let up_c = commit_file(&runner, &shallow_dir, "extra.txt", "e1\n", "extra feature");
    runner
        .run_write(Some(&shallow_dir), &["checkout", "main"], None, None, None)
        .unwrap();
    commit_file(&runner, &shallow_dir, "main-only.txt", "m1\n", "main advance");
    runner
        .run_write(Some(&shallow_dir), &["cherry-pick", &up_c], None, None, None)
        .unwrap();
    let dupes = find_cherry_picked_oids(&runner, &id_shallow, "main", "branch-up", false).unwrap();
    assert!(dupes.contains(&up_c));
}

#[test]
fn pre_push_hook_blocks_push_unless_no_verify_or_disabled() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);

    let remote_dir = temp.path().join("remote.git");
    fs::create_dir_all(&remote_dir).unwrap();
    runner
        .run_write(Some(&remote_dir), &["init", "--bare", "-b", "main"], None, None, None)
        .unwrap();

    let local_dir = temp.path().join("local");
    init_repo(&runner, &local_dir);
    fs::write(local_dir.join("base.txt"), "base\n").unwrap();
    runner.run_write(Some(&local_dir), &["add", "base.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&local_dir), &["commit", "-m", "base"], None, None, None)
        .unwrap();
    runner
        .run_write(
            Some(&local_dir),
            &["remote", "add", "origin", remote_dir.to_str().unwrap()],
            None,
            None,
            None,
        )
        .unwrap();
    let id = resolve_identity(&runner, &local_dir, false).unwrap();

    write_repo_hook(&runner, &id, "pre-push", "#!/bin/sh\necho blocked >&2\nexit 1\n", true, true).unwrap();

    let blocked = execute_push_with_options(
        &runner,
        &id,
        PushOptions {
            remote: "origin",
            local_branch: "main",
            remote_branch: Some("main"),
            set_upstream: true,
            force_with_lease: false,
            no_verify: false,
            expected_remote_oid: None,
            target_commit_oid: None,
        },
        true,
    );
    assert!(blocked.is_err());

    let bypassed = execute_push_with_options(
        &runner,
        &id,
        PushOptions {
            remote: "origin",
            local_branch: "main",
            remote_branch: Some("main"),
            set_upstream: true,
            force_with_lease: false,
            no_verify: true,
            expected_remote_oid: None,
            target_commit_oid: None,
        },
        true,
    )
    .unwrap();
    assert_eq!(bypassed.branch, "main");

    // Disable pre-push and confirm normal push succeeds.
    fs::write(local_dir.join("next.txt"), "next\n").unwrap();
    runner.run_write(Some(&local_dir), &["add", "next.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&local_dir), &["commit", "-m", "next"], None, None, None)
        .unwrap();
    set_repo_hook_enabled(&runner, &id, "pre-push", false, true).unwrap();
    execute_push_with_options(
        &runner,
        &id,
        PushOptions {
            remote: "origin",
            local_branch: "main",
            remote_branch: Some("main"),
            set_upstream: false,
            force_with_lease: false,
            no_verify: false,
            expected_remote_oid: None,
            target_commit_oid: None,
        },
        true,
    )
    .unwrap();
}
