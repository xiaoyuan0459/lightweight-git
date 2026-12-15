use git_core::commit::stage_intent_to_add;
use git_core::config::{apply_patch_text, build_remote_review_url, create_patch, read_gpg_config, write_gpg_config, GpgConfig};
use git_core::identity::resolve_identity;
use git_core::process::{GitEnvConfig, GitRunner};
use git_core::stash::{list_stashes, stash_clear, stash_save};
use git_core::status::read_status;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn isolated_runner(empty_global_cfg: &Path) -> GitRunner {
    GitRunner::with_env(GitEnvConfig {
        extra_env: vec![
            ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
            ("GIT_CONFIG_GLOBAL".into(), empty_global_cfg.display().to_string()),
            ("GIT_AUTHOR_NAME".into(), "OptTester".into()),
            ("GIT_AUTHOR_EMAIL".into(), "opt@example.com".into()),
            ("GIT_COMMITTER_NAME".into(), "OptTester".into()),
            ("GIT_COMMITTER_EMAIL".into(), "opt@example.com".into()),
        ],
        remove_env: Vec::new(),
    })
}

fn init_repo(runner: &GitRunner, dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    runner.run_write(Some(dir), &["init", "-b", "main"], None, None, None).unwrap();
    runner
        .run_write(Some(dir), &["config", "user.name", "OptTester"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "user.email", "opt@example.com"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "core.autocrlf", "false"], None, None, None)
        .unwrap();
    runner
        .run_write(Some(dir), &["config", "commit.gpgsign", "false"], None, None, None)
        .unwrap();
}

#[test]
fn patch_roundtrip_intent_to_add_and_stash_clear_work() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);
    let repo = temp.path().join("opt-repo");
    init_repo(&runner, &repo);

    fs::write(repo.join("base.txt"), "hello\n").unwrap();
    runner.run_write(Some(&repo), &["add", "base.txt"], None, None, None).unwrap();
    runner.run_write(Some(&repo), &["commit", "-m", "init"], None, None, None).unwrap();

    // Edit tracked file and export patch.
    fs::write(repo.join("base.txt"), "hello patched\n").unwrap();
    let id = resolve_identity(&runner, &repo, false).unwrap();
    let patch = create_patch(&runner, &id, &["base.txt".into()], false).unwrap();
    assert!(patch.contains("+hello patched"));

    // Restore then re-apply via patch text.
    runner
        .run_write(Some(&repo), &["checkout", "--", "base.txt"], None, None, None)
        .unwrap();
    assert_eq!(fs::read_to_string(repo.join("base.txt")).unwrap(), "hello\n");
    apply_patch_text(&runner, &id, &patch, true, true).unwrap();
    assert_eq!(fs::read_to_string(repo.join("base.txt")).unwrap(), "hello patched\n");

    // Intent-to-add adds untracked file with no staged content (`add -N`), making it visible to diff/patch.
    fs::write(repo.join("new_intent.txt"), "draft content\n").unwrap();
    stage_intent_to_add(&runner, &id, &["new_intent.txt".into()]).unwrap();
    let st = read_status(&runner, &id, false, None).unwrap();
    let intent_entry = st.entries.iter().find(|e| e.path == "new_intent.txt").unwrap();
    assert!(!intent_entry.is_untracked);
    let patch_with_intent = create_patch(&runner, &id, &["new_intent.txt".into()], false).unwrap();
    assert!(patch_with_intent.contains("+draft content"));

    // Stage the intent-to-add entry before stashing, then verify stash_clear removes all stash entries.
    runner.run_write(Some(&repo), &["add", "new_intent.txt"], None, None, None).unwrap();
    stash_save(&runner, &id, "tmp-1", true, &[]).unwrap();
    assert_eq!(list_stashes(&runner, &id, false).unwrap().len(), 1);
    stash_clear(&runner, &id, true).unwrap();
    assert_eq!(list_stashes(&runner, &id, false).unwrap().len(), 0);
}

#[test]
fn gpg_config_roundtrip_and_remote_review_url_parser_work() {
    let temp = TempDir::new().unwrap();
    let cfg = temp.path().join("empty.gitconfig");
    fs::write(&cfg, "").unwrap();
    let runner = isolated_runner(&cfg);
    let repo = temp.path().join("gpg-repo");
    init_repo(&runner, &repo);
    let id = resolve_identity(&runner, &repo, false).unwrap();

    let next = GpgConfig {
        commit_gpg_sign: false,
        signing_key: "ABC123456".into(),
        gpg_format: "ssh".into(),
        gpg_program: "".into(),
        gpg_available: false,
    };
    write_gpg_config(&runner, &id, &next, true).unwrap();
    let loaded = read_gpg_config(&runner, &id, false).unwrap();
    assert!(!loaded.commit_gpg_sign);
    assert_eq!(loaded.signing_key, "ABC123456");
    assert_eq!(loaded.gpg_format, "ssh");

    let gh = build_remote_review_url("git@github.com:xiaoyuan0459/Rebased.git", "feat/ui & test").unwrap();
    assert_eq!(gh.provider, "github");
    assert_eq!(
        gh.compare_url,
        "https://github.com/xiaoyuan0459/Rebased/compare/feat%2Fui%20%26%20test?expand=1"
    );

    let gl = build_remote_review_url("https://gitlab.example.org/team/proj.git", "fix/v0.3").unwrap();
    assert_eq!(gl.provider, "gitlab");
    assert!(gl.compare_url.contains("https://gitlab.example.org/team/proj/-/merge_requests/new"));
}
