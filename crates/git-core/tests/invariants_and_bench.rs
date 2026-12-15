use git_core::commit::{execute_commit, plan_commit, unstage_lines, CommitMode, PathSelection, PostCommitSyncMode};
use git_core::diff::{build_selected_lines_patch, read_combined_diffs_batched, read_diff, DiffLineKind, DiffTarget};
use git_core::error::redact_secrets;
use git_core::fingerprint::capture_fingerprint;
use git_core::identity::resolve_identity;
use git_core::log::{GitLogSession, GraphLaneState, LogFilter};
use git_core::process::{join_repo_path, safe_join_repo_path, GitEnvConfig, GitRunner};
use git_core::rewrite::{execute_interactive_rebase, RebaseAction, RebaseTodoItem};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;
use tempfile::TempDir;

fn isolated_runner(empty_global_cfg: &Path) -> GitRunner {
    GitRunner::with_env(GitEnvConfig {
        extra_env: vec![
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("GIT_CONFIG_GLOBAL".into(), empty_global_cfg.display().to_string()),
            ("GIT_AUTHOR_NAME".into(), "Bench".into()),
            ("GIT_AUTHOR_EMAIL".into(), "bench@example.com".into()),
            ("GIT_COMMITTER_NAME".into(), "Bench".into()),
            ("GIT_COMMITTER_EMAIL".into(), "bench@example.com".into()),
        ],
        remove_env: Vec::new(),
    })
}

fn init_repo(runner: &GitRunner, dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    runner.run_write(Some(dir), &["init", "-b", "main"], None, None, None).unwrap();
    runner
        .run_write(Some(dir), &["config", "user.name", "Bench"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "user.email", "bench@example.com"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "core.autocrlf", "false"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "commit.gpgsign", "false"], None, None, None)
        .unwrap();
}

#[test]
#[ignore]
fn bench_hot_paths() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);

    let mut dirs = Vec::new();
    for i in 0..20 {
        let d = temp.path().join(format!("r-{i:02}"));
        init_repo(&runner, &d);
        fs::write(d.join("f.txt"), "hi\n").unwrap();
        runner.run_write(Some(&d), &["add", "f.txt"], None, None, None).unwrap();
        runner.run_write(Some(&d), &["commit", "-m", "init"], None, None, None).unwrap();
        dirs.push(d);
    }

    let t0 = Instant::now();
    for d in &dirs {
        let _ = resolve_identity(&runner, d, false).unwrap();
    }
    let resolve_20_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let big = temp.path().join("big");
    init_repo(&runner, &big);
    let mut paths = Vec::new();
    for i in 0..50 {
        let name = format!("file_{i:02}.txt");
        fs::write(big.join(&name), format!("v1-{i}\n")).unwrap();
        paths.push(name);
    }
    runner.run_write(Some(&big), &["add", "."], None, None, None).unwrap();
    runner
        .run_write(Some(&big), &["commit", "-m", "seed 50 files"], None, None, None)
        .unwrap();
    for (i, name) in paths.iter().enumerate() {
        fs::write(big.join(name), format!("v2-{i}\n")).unwrap();
    }
    let big_id = resolve_identity(&runner, &big, false).unwrap();

    let t1 = Instant::now();
    let _fp = capture_fingerprint(&runner, &big_id, &paths).unwrap();
    let fingerprint_50_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let t2 = Instant::now();
    for name in paths.iter().take(10) {
        let _ = read_diff(&runner, &big_id, &DiffTarget::WorktreeVsHead { path: name.clone() }, false, None).unwrap();
    }
    let diff_10_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let targets20: Vec<DiffTarget> = paths
        .iter()
        .take(20)
        .map(|p| DiffTarget::WorktreeVsHead { path: p.clone() })
        .collect();
    let t2b = Instant::now();
    let batched = read_combined_diffs_batched(&runner, &big_id, &targets20, false, None).unwrap();
    assert_eq!(batched.len(), 20);
    let combined_diff_20_ms = t2b.elapsed().as_secs_f64() * 1000.0;

    let sel20: Vec<PathSelection> = paths
        .iter()
        .take(20)
        .map(|p| PathSelection::WholeFile { path: p.clone() })
        .collect();
    let t3 = Instant::now();
    let plan = plan_commit(&runner, &big_id, CommitMode::Checkbox, &sel20, "batch 20", false).unwrap();
    let _out = execute_commit(&runner, &big_id, &plan, PostCommitSyncMode::Normal, |_| Ok(())).unwrap();
    let commit_20_ms = t3.elapsed().as_secs_f64() * 1000.0;

    let log_repo = temp.path().join("log-repo");
    init_repo(&runner, &log_repo);
    let mut fi = String::new();
    for i in 1..=300 {
        fi.push_str(&format!(
            "commit refs/heads/main\nmark :{i}\ncommitter Bench <b@e.com> {} +0000\ndata {}\nc{i}\nM 100644 inline f.txt\ndata {}\nv{i}\n",
            1700000000 + i,
            format!("c{i}").len(),
            format!("v{i}").len()
        ));
    }
    runner
        .run_write(Some(&log_repo), &["fast-import", "--quiet"], None, Some(fi.as_bytes()), None)
        .unwrap();
    let log_id = resolve_identity(&runner, &log_repo, false).unwrap();

    let t4 = Instant::now();
    let mut sess = GitLogSession::open(&runner, &log_id, &LogFilter::default(), false).unwrap();
    let mut last_page_ms = 0.0;
    let mut total = 0;
    for _ in 0..6 {
        let tp = Instant::now();
        let page = sess.next_page(50, None).unwrap();
        last_page_ms = tp.elapsed().as_secs_f64() * 1000.0;
        total += page.commits.len();
    }
    let log_300_ms = t4.elapsed().as_secs_f64() * 1000.0;

    println!(
        "BENCH_RESULT resolve_20_ms={resolve_20_ms:.2} fingerprint_50_ms={fingerprint_50_ms:.2} diff_10_ms={diff_10_ms:.2} combined_diff_20_ms={combined_diff_20_ms:.2} commit_20_ms={commit_20_ms:.2} log_300_ms={log_300_ms:.2} last_page_ms={last_page_ms:.2} total_commits={total}"
    );
}

#[test]
fn formal_invariants_counterexamples_are_fixed() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);

    // CE-1: Checkbox `--amend` must preserve files committed in the previous HEAD commit.
    let r1 = temp.path().join("ce1");
    init_repo(&runner, &r1);
    fs::write(r1.join("a.txt"), "v1\n").unwrap();
    runner.run_write(Some(&r1), &["add", "."], None, None, None).unwrap();
    runner.run_write(Some(&r1), &["commit", "-m", "c1"], None, None, None).unwrap();
    fs::write(r1.join("b.txt"), "must-survive\n").unwrap();
    runner.run_write(Some(&r1), &["add", "."], None, None, None).unwrap();
    runner.run_write(Some(&r1), &["commit", "-m", "c2"], None, None, None).unwrap();
    fs::write(r1.join("c.txt"), "added-in-amend\n").unwrap();
    let id1 = resolve_identity(&runner, &r1, false).unwrap();
    let plan1 = plan_commit(
        &runner,
        &id1,
        CommitMode::Checkbox,
        &[PathSelection::WholeFile { path: "c.txt".into() }],
        "c2 amended",
        true,
    )
    .unwrap();
    execute_commit(&runner, &id1, &plan1, PostCommitSyncMode::Normal, |_| Ok(())).unwrap();
    assert!(
        runner.run_read(&r1, &["cat-file", "-e", "HEAD:b.txt"], false, None).is_ok(),
        "CE-1: b.txt must survive amend"
    );
    assert!(
        runner.run_read(&r1, &["cat-file", "-e", "HEAD:c.txt"], false, None).is_ok(),
        "CE-1: c.txt must be included"
    );

    // CE-2: `unstage_lines` must succeed on a subset of adjacent staged additions and leave the rest staged.
    let r2 = temp.path().join("ce2");
    init_repo(&runner, &r2);
    fs::write(r2.join("f.txt"), "top\nbottom\n").unwrap();
    runner.run_write(Some(&r2), &["add", "."], None, None, None).unwrap();
    runner.run_write(Some(&r2), &["commit", "-m", "init"], None, None, None).unwrap();
    fs::write(r2.join("f.txt"), "top\nADD_1\nADD_2\nbottom\n").unwrap();
    runner.run_write(Some(&r2), &["add", "f.txt"], None, None, None).unwrap();
    let id2 = resolve_identity(&runner, &r2, false).unwrap();
    let diff2 = read_diff(&runner, &id2, &DiffTarget::IndexVsHead { path: "f.txt".into() }, false, None).unwrap();
    let add1_idx = diff2.hunks[0]
        .lines
        .iter()
        .position(|l| l.kind == DiffLineKind::Add && l.text == "ADD_1")
        .unwrap();
    let mut map2 = BTreeMap::new();
    map2.insert(diff2.hunks[0].id.clone(), vec![add1_idx]);
    unstage_lines(&runner, &id2, "f.txt", &map2).expect("CE-2: adjacent unstage_lines must succeed");
    let staged = runner.run_read(&r2, &["show", ":f.txt"], false, None).unwrap().stdout_lossy();
    assert_eq!(staged, "top\nADD_2\nbottom\n");

    // CE-3: Line-level patch preserves `\ No newline at end of file` markers.
    let r3 = temp.path().join("ce3");
    init_repo(&runner, &r3);
    fs::write(r3.join("e.txt"), "one\ntwo").unwrap();
    runner.run_write(Some(&r3), &["add", "."], None, None, None).unwrap();
    runner.run_write(Some(&r3), &["commit", "-m", "init"], None, None, None).unwrap();
    fs::write(r3.join("e.txt"), "one\ntwo-edited").unwrap();
    let id3 = resolve_identity(&runner, &r3, false).unwrap();
    let diff3 = read_diff(&runner, &id3, &DiffTarget::WorktreeVsHead { path: "e.txt".into() }, false, None).unwrap();
    let idxs3: Vec<usize> = diff3.hunks[0]
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind != DiffLineKind::Context)
        .map(|(i, _)| i)
        .collect();
    let mut map3 = BTreeMap::new();
    map3.insert(diff3.hunks[0].id.clone(), idxs3);
    let patch3 = build_selected_lines_patch(&diff3, &map3).unwrap();
    assert!(patch3.contains("\\ No newline at end of file"), "CE-3: marker must be emitted");
    assert!(runner
        .run_write(
            Some(&r3),
            &["apply", "--cached", "--check", "-"],
            None,
            Some(patch3.as_bytes()),
            None
        )
        .is_ok());

    // CE-4: Path containment rejects traversal, backslashes, and absolute paths.
    assert!(safe_join_repo_path(Path::new("C:/repo"), "../../etc/passwd").is_err());
    assert!(safe_join_repo_path(Path::new("C:/repo"), r"sub\..\outside").is_err());
    assert!(safe_join_repo_path(Path::new("C:/repo"), "/etc/passwd").is_err());
    assert_eq!(join_repo_path(Path::new("C:/repo"), "../../etc/passwd"), Path::new("C:/repo"));

    // CE-5: Interactive rebase blocks newline/command injection in item OIDs.
    let injected = vec![RebaseTodoItem {
        oid: "0123456789abcdef\nexec touch pwned".into(),
        short_oid: "0123456".into(),
        subject: "evil".into(),
        action: RebaseAction::Pick,
        new_message: None,
    }];
    assert!(execute_interactive_rebase(&runner, &id1, "--root", &injected, true).is_err());

    // CE-6: GraphLaneState caps lanes at MAX_GRAPH_LANES (32), bounding filtered-log edges linearly.
    let mut gl = GraphLaneState::default();
    let mut total_edges = 0usize;
    for i in 0..200 {
        let row = gl.advance(&format!("c{i:04}"), &[format!("missing_parent_{i:04}")]);
        assert!(row.lane_count_after <= 32, "CE-6: lane count must stay <= 32");
        total_edges += row.pass_through.len();
    }
    assert!(
        total_edges < 200 * 32,
        "CE-6: edges must stay O(N * MAX_GRAPH_LANES), got {total_edges}"
    );

    // CE-7: Case-insensitive credential redaction across schemes.
    let redacted = redact_secrets("HTTPS://alice:TOPSECRET@example.com/r.git");
    assert!(!redacted.contains("TOPSECRET"), "CE-7: uppercase scheme leaked secret: {redacted}");
    assert!(redacted.contains("***@example.com"));

    // Frontier pagination exactness on a non-linear merge DAG: union of all pages equals full `git log` exactly (no drops, no duplicates).
    let r_dag = temp.path().join("dag");
    init_repo(&runner, &r_dag);
    fs::write(r_dag.join("base.txt"), "0\n").unwrap();
    runner.run_write(Some(&r_dag), &["add", "."], None, None, None).unwrap();
    runner.run_write(Some(&r_dag), &["commit", "-m", "root"], None, None, None).unwrap();
    runner
        .run_write(Some(&r_dag), &["checkout", "-b", "side"], None, None, None)
        .unwrap();
    for i in 1..=5 {
        fs::write(r_dag.join("side.txt"), format!("{i}\n")).unwrap();
        runner.run_write(Some(&r_dag), &["add", "."], None, None, None).unwrap();
        runner
            .run_write(Some(&r_dag), &["commit", "-m", &format!("side-{i}")], None, None, None)
            .unwrap();
    }
    runner.run_write(Some(&r_dag), &["checkout", "main"], None, None, None).unwrap();
    for i in 1..=4 {
        fs::write(r_dag.join("main.txt"), format!("{i}\n")).unwrap();
        runner.run_write(Some(&r_dag), &["add", "."], None, None, None).unwrap();
        runner
            .run_write(Some(&r_dag), &["commit", "-m", &format!("main-{i}")], None, None, None)
            .unwrap();
    }
    runner
        .run_write(Some(&r_dag), &["merge", "--no-ff", "side", "-m", "merge side"], None, None, None)
        .unwrap();

    let id_dag = resolve_identity(&runner, &r_dag, false).unwrap();
    let expected_oids: Vec<String> = runner
        .run_read(&r_dag, &["rev-list", "--topo-order", "--all"], false, None)
        .unwrap()
        .stdout_lossy()
        .lines()
        .map(str::to_string)
        .collect();
    let mut sess = GitLogSession::open(&runner, &id_dag, &LogFilter::default(), false).unwrap();
    let mut paged_oids = Vec::new();
    loop {
        let p = sess.next_page(3, None).unwrap();
        paged_oids.extend(p.commits.into_iter().map(|c| c.oid));
        if !p.has_more {
            break;
        }
    }
    let mut sorted_exp = expected_oids.clone();
    let mut sorted_got = paged_oids.clone();
    sorted_exp.sort();
    sorted_got.sort();
    assert_eq!(
        paged_oids.len(),
        expected_oids.len(),
        "frontier pagination must emit exact commit count without duplicates"
    );
    assert_eq!(sorted_got, sorted_exp, "frontier pagination must visit exact reachable commit set");
}
