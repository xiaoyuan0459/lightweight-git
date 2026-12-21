use git_core::commit::stage_tracked_only;
use git_core::diff::{build_selected_hunks_patch, read_diff, DiffTarget, MAX_DIFF_BYTES};
use git_core::identity::resolve_identity;
use git_core::log::{compare_revisions, read_commit_detail, resolve_revision, GitLogSession, LogFilter};
use git_core::process::{GitEnvConfig, GitRunner};
use git_core::refs::{add_remote, checkout_remote_branch, list_branches, list_remotes, remove_remote, rename_branch, set_remote_url};
use git_core::remote::{fetch_remote, update_fast_forward};
use git_core::status::read_status_with_options;
use git_core::GitError;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn isolated_runner(empty_global_cfg: &Path) -> GitRunner {
    GitRunner::with_env(GitEnvConfig {
        extra_env: vec![
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("GIT_CONFIG_GLOBAL".into(), empty_global_cfg.display().to_string()),
            ("GIT_AUTHOR_NAME".into(), "Graph Tester".into()),
            ("GIT_AUTHOR_EMAIL".into(), "graph@example.com".into()),
            ("GIT_COMMITTER_NAME".into(), "Graph Tester".into()),
            ("GIT_COMMITTER_EMAIL".into(), "graph@example.com".into()),
        ],
        remove_env: Vec::new(),
    })
}

fn init_repo(runner: &GitRunner, dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    runner.run_write(Some(dir), &["init", "-b", "main"], None, None, None).unwrap();
    runner
        .run_write(Some(dir), &["config", "user.name", "Graph Tester"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "user.email", "graph@example.com"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "core.autocrlf", "false"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "commit.gpgsign", "false"], None, None, None)
        .unwrap();
}

#[test]
fn paginated_merge_graph_and_parent_switching() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);
    let repo_dir = temp.path().join("graph-repo");
    init_repo(&runner, &repo_dir);

    for i in 1..=6 {
        fs::write(repo_dir.join("main.txt"), format!("main-{i}\n")).unwrap();
        runner.run_write(Some(&repo_dir), &["add", "main.txt"], None, None, None).unwrap();
        runner
            .run_write(Some(&repo_dir), &["commit", "-m", &format!("main {i}")], None, None, None)
            .unwrap();
    }

    runner
        .run_write(Some(&repo_dir), &["checkout", "-b", "topic"], None, None, None)
        .unwrap();
    for i in 1..=4 {
        fs::write(repo_dir.join("topic.txt"), format!("topic-{i}\n")).unwrap();
        runner.run_write(Some(&repo_dir), &["add", "topic.txt"], None, None, None).unwrap();
        runner
            .run_write(Some(&repo_dir), &["commit", "-m", &format!("topic {i}")], None, None, None)
            .unwrap();
    }

    runner.run_write(Some(&repo_dir), &["checkout", "main"], None, None, None).unwrap();
    fs::write(repo_dir.join("main.txt"), "main-7\n").unwrap();
    runner.run_write(Some(&repo_dir), &["add", "main.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&repo_dir), &["commit", "-m", "main 7"], None, None, None)
        .unwrap();

    runner
        .run_write(
            Some(&repo_dir),
            &["merge", "--no-ff", "topic", "-m", "merge topic"],
            None,
            None,
            None,
        )
        .unwrap();

    let id = resolve_identity(&runner, &repo_dir, false).unwrap();
    let mut session = GitLogSession::open(&runner, &id, &LogFilter::default(), false).unwrap();

    let p1 = session.next_page(5, None).unwrap();
    assert_eq!(p1.commits.len(), 5);
    assert!(p1.has_more);

    let p2 = session.next_page(5, None).unwrap();
    assert_eq!(p2.commits.len(), 5);

    let p3 = session.next_page(5, None).unwrap();
    assert_eq!(p3.commits.len(), 2);
    assert!(!p3.has_more);

    let merge_commit = &p1.commits[0];
    assert_eq!(merge_commit.parents.len(), 2);
    for needle in [&merge_commit.oid[..10], &merge_commit.oid] {
        let filter = LogFilter {
            text: Some(needle.to_owned()),
            ..Default::default()
        };
        let mut by_hash = GitLogSession::open(&runner, &id, &filter, false).unwrap();
        let matches = by_hash.next_page(5, None).unwrap();
        assert_eq!(matches.commits.len(), 1);
        assert_eq!(matches.commits[0].oid, merge_commit.oid);
        assert!(!matches.has_more);
    }

    let detail_p0 = read_commit_detail(&runner, &id, &merge_commit.oid, 0, false, None).unwrap();
    let detail_p1 = read_commit_detail(&runner, &id, &merge_commit.oid, 1, false, None).unwrap();
    assert!(detail_p0.files.iter().any(|f| f.path == "topic.txt"));
    assert!(detail_p1.files.iter().any(|f| f.path == "main.txt"));

    // Historical diff must be read-only.
    let hist = read_diff(
        &runner,
        &id,
        &DiffTarget::CommitVsParent {
            commit_oid: merge_commit.oid.clone(),
            parent_oid: Some(merge_commit.parents[0].clone()),
            path: "topic.txt".into(),
        },
        false,
        None,
    )
    .unwrap();
    assert!(hist.read_only);
    assert!(!hist.hunks.is_empty());
}

#[test]
fn large_file_and_binary_diff_guard_blocks_patch_build() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);
    let repo_dir = temp.path().join("guard-repo");
    init_repo(&runner, &repo_dir);

    fs::write(repo_dir.join("large.txt"), "seed\n").unwrap();
    fs::write(repo_dir.join("bin.dat"), b"seed").unwrap();
    runner.run_write(Some(&repo_dir), &["add", "."], None, None, None).unwrap();
    runner
        .run_write(Some(&repo_dir), &["commit", "-m", "seed"], None, None, None)
        .unwrap();

    // > 2 MiB text file.
    let huge = "a".repeat((MAX_DIFF_BYTES as usize) + 1024);
    fs::write(repo_dir.join("large.txt"), huge).unwrap();
    fs::write(repo_dir.join("bin.dat"), [0u8, 1, 2, 0, 255, 42]).unwrap();

    let id = resolve_identity(&runner, &repo_dir, false).unwrap();
    let large_diff = read_diff(&runner, &id, &DiffTarget::WorktreeVsHead { path: "large.txt".into() }, false, None).unwrap();
    assert!(large_diff.is_truncated);
    assert!(large_diff.hunks.is_empty());

    let patch_err = build_selected_hunks_patch(&large_diff, &["any".into()]).unwrap_err();
    assert!(matches!(patch_err, GitError::LargeOrTruncatedDiff { .. }));

    let bin_diff = read_diff(&runner, &id, &DiffTarget::WorktreeVsHead { path: "bin.dat".into() }, false, None).unwrap();
    assert!(bin_diff.is_binary);
}

#[test]
fn fast_forward_update_stops_safely_on_diverged_history() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);

    let bare_dir = temp.path().join("remote.git");
    fs::create_dir_all(&bare_dir).unwrap();
    runner
        .run_write(Some(&bare_dir), &["init", "--bare", "-b", "main"], None, None, None)
        .unwrap();

    let repo_a = temp.path().join("a");
    init_repo(&runner, &repo_a);
    fs::write(repo_a.join("f.txt"), "v1\n").unwrap();
    runner.run_write(Some(&repo_a), &["add", "f.txt"], None, None, None).unwrap();
    runner.run_write(Some(&repo_a), &["commit", "-m", "v1"], None, None, None).unwrap();
    runner
        .run_write(
            Some(&repo_a),
            &["remote", "add", "origin", bare_dir.to_str().unwrap()],
            None,
            None,
            None,
        )
        .unwrap();
    runner
        .run_write(Some(&repo_a), &["push", "-u", "origin", "main"], None, None, None)
        .unwrap();

    let repo_b = temp.path().join("b");
    runner
        .run_write(
            None,
            &["clone", bare_dir.to_str().unwrap(), repo_b.to_str().unwrap()],
            None,
            None,
            None,
        )
        .unwrap();
    runner
        .run_write(Some(&repo_b), &["config", "user.name", "B"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&repo_b), &["config", "user.email", "b@example.com"], None, None, None)
        .unwrap();
    fs::write(repo_b.join("b.txt"), "from-b\n").unwrap();
    runner.run_write(Some(&repo_b), &["add", "b.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&repo_b), &["commit", "-m", "from-b"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&repo_b), &["push", "origin", "HEAD:main"], None, None, None)
        .unwrap();

    // Diverge repo_a locally.
    fs::write(repo_a.join("a.txt"), "from-a\n").unwrap();
    runner.run_write(Some(&repo_a), &["add", "a.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&repo_a), &["commit", "-m", "from-a"], None, None, None)
        .unwrap();

    let id_a = resolve_identity(&runner, &repo_a, false).unwrap();
    fetch_remote(&runner, &id_a, Some("origin"), true, None).unwrap();

    let err = update_fast_forward(&runner, &id_a, true).unwrap_err();
    assert!(matches!(err, GitError::NonFastForward { .. }));
}

#[test]
fn branches_remotes_compare_ignored_and_stage_tracked_work_correctly() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);

    let bare_dir = temp.path().join("upstream.git");
    fs::create_dir_all(&bare_dir).unwrap();
    runner
        .run_write(Some(&bare_dir), &["init", "--bare", "-b", "main"], None, None, None)
        .unwrap();

    let repo = temp.path().join("work");
    init_repo(&runner, &repo);
    fs::write(repo.join(".gitignore"), "*.log\n").unwrap();
    fs::write(repo.join("tracked.txt"), "base\n").unwrap();
    runner
        .run_write(Some(&repo), &["add", ".gitignore", "tracked.txt"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&repo), &["commit", "-m", "base commit"], None, None, None)
        .unwrap();

    let id = resolve_identity(&runner, &repo, false).unwrap();

    // Remote add / update / remove
    add_remote(&runner, &id, "origin", bare_dir.to_str().unwrap()).unwrap();
    let remotes = list_remotes(&runner, &id, false, None).unwrap();
    assert_eq!(remotes.len(), 1);
    assert_eq!(remotes[0].name, "origin");

    set_remote_url(&runner, &id, "origin", bare_dir.to_str().unwrap()).unwrap();
    runner
        .run_write(Some(&repo), &["push", "-u", "origin", "main"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(&repo), &["push", "origin", "HEAD:refs/heads/feature-remote"], None, None, None)
        .unwrap();
    fetch_remote(&runner, &id, Some("origin"), true, None).unwrap();

    // Checkout remote tracking branch without detaching, then rename it
    checkout_remote_branch(&runner, &id, "origin/feature-remote", "feature-local").unwrap();
    rename_branch(&runner, &id, "feature-local", "feature-renamed").unwrap();
    let branches = list_branches(&runner, &id, false, None).unwrap();
    assert!(branches.iter().any(|b| b.name == "feature-renamed" && b.is_current));

    // Add second commit and compare revisions
    fs::write(repo.join("tracked.txt"), "base\nnext\n").unwrap();
    runner.run_write(Some(&repo), &["add", "tracked.txt"], None, None, None).unwrap();
    runner
        .run_write(Some(&repo), &["commit", "-m", "second commit"], None, None, None)
        .unwrap();

    let oid_main = resolve_revision(&runner, &id, "main", false, None).unwrap().unwrap();
    let oid_feat = resolve_revision(&runner, &id, "feature-renamed", false, None).unwrap().unwrap();
    let cmp = compare_revisions(&runner, &id, "main", "feature-renamed", false, None).unwrap();
    assert_eq!(cmp.base_oid, oid_main);
    assert_eq!(cmp.target_oid, oid_feat);
    assert_eq!(cmp.commits.len(), 1);
    assert_eq!(cmp.files.len(), 1);

    let cmp_diff = read_diff(
        &runner,
        &id,
        &DiffTarget::RevisionRange {
            base_oid: cmp.base_oid,
            target_oid: cmp.target_oid,
            path: "tracked.txt".into(),
        },
        false,
        None,
    )
    .unwrap();
    assert!(cmp_diff.read_only);
    assert_eq!(cmp_diff.hunks.len(), 1);

    // Ignored file visibility toggle + stage_tracked_only leaves untracked file unstaged
    fs::write(repo.join("debug.log"), "ignored\n").unwrap();
    fs::write(repo.join("untracked.txt"), "new\n").unwrap();
    fs::write(repo.join("tracked.txt"), "base\nnext\nmodified\n").unwrap();

    let without_ignored = read_status_with_options(&runner, &id, false, false, None).unwrap();
    assert!(!without_ignored.entries.iter().any(|e| e.is_ignored));

    let with_ignored = read_status_with_options(&runner, &id, false, true, None).unwrap();
    assert!(with_ignored.entries.iter().any(|e| e.path == "debug.log" && e.is_ignored));

    stage_tracked_only(&runner, &id).unwrap();
    let after_stage = read_status_with_options(&runner, &id, false, false, None).unwrap();
    let tracked = after_stage.entries.iter().find(|e| e.path == "tracked.txt").unwrap();
    let untracked = after_stage.entries.iter().find(|e| e.path == "untracked.txt").unwrap();
    assert!(tracked.is_staged);
    assert!(untracked.is_untracked);

    remove_remote(&runner, &id, "origin").unwrap();
    assert!(list_remotes(&runner, &id, false, None).unwrap().is_empty());
}
