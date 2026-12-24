use super::{RepoSnapshot, Storage, MAX_SNAPSHOT_BYTES};
use git_core::commit::{CommitMode, RecoveryRecord, RecoveryStatus};
use tempfile::TempDir;

#[test]
fn isolates_drafts_caps_snapshots_and_preserves_recovery_on_cache_clear() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("state.sqlite3");
    let storage = Storage::open(&db_path).unwrap();

    storage.upsert_repository("wt1", "repo1", "/tmp/repo1", "repo1", true).unwrap();

    // Drafts are isolated per (worktree_id, branch_name).
    storage.save_draft("wt1", "main", "draft on main", false).unwrap();
    storage.save_draft("wt1", "feature/x", "draft on feature", true).unwrap();
    assert_eq!(storage.load_draft("wt1", "main").unwrap().unwrap().message, "draft on main");
    assert_eq!(storage.load_draft("wt1", "feature/x").unwrap().unwrap().message, "draft on feature");

    // Oversized snapshot subject gets capped within MAX_SNAPSHOT_BYTES.
    let huge_subject = "x".repeat(MAX_SNAPSHOT_BYTES + 4096);
    let snap = RepoSnapshot {
        branch_head: "main".into(),
        detached: false,
        unborn: false,
        upstream: None,
        ahead: 0,
        behind: 0,
        changed_count: 1,
        untracked_count: 0,
        conflict_count: 0,
        last_commit_oid: Some("abc1234".into()),
        last_commit_subject: Some(huge_subject),
        last_commit_time: Some(100),
        ongoing_op: "none".into(),
        available: true,
        unavailable_reason: None,
        snapshot_truncated: false,
    };
    storage.update_snapshot("wt1", &snap).unwrap();
    let loaded = storage.get_repository("wt1").unwrap().unwrap().snapshot.unwrap();
    assert!(loaded.snapshot_truncated);
    assert!(serde_json::to_string(&loaded).unwrap().len() <= MAX_SNAPSHOT_BYTES);

    // Recovery records survive clear_caches().
    let rec = RecoveryRecord {
        id: "rec-1".into(),
        repo_id: "repo1".into(),
        worktree_id: "wt1".into(),
        mode: CommitMode::Checkbox,
        head_ref: Some("refs/heads/main".into()),
        expected_parents: None,
        old_head: Some("old".into()),
        expected_tree: "tree".into(),
        original_index_sha256: "idx".into(),
        selected_paths: vec!["a.txt".into()],
        new_head: Some("new".into()),
        new_tree: Some("tree".into()),
        status: RecoveryStatus::CommittedPendingIndexSync,
        details: None,
    };
    storage.upsert_recovery_record(&rec).unwrap();
    storage.clear_caches().unwrap();

    assert!(storage.get_repository("wt1").unwrap().unwrap().snapshot.is_none());
    assert_eq!(storage.list_pending_recoveries(Some("wt1")).unwrap().len(), 1);
    assert_eq!(storage.load_draft("wt1", "main").unwrap().unwrap().message, "draft on main");
}

#[test]
fn message_history_operation_logs_and_relocation_work() {
    let dir = TempDir::new().unwrap();
    let storage = Storage::open(&dir.path().join("state.sqlite3")).unwrap();
    storage
        .upsert_repository("wt-old", "repo-old", "/old/path", "old-repo", true)
        .unwrap();
    storage.save_draft("wt-old", "main", "draft-body", false).unwrap();

    // Dedup + cap at 20 commit messages
    for i in 1..=25 {
        storage.push_commit_message_history("wt-old", &format!("msg-{i}")).unwrap();
    }
    storage.push_commit_message_history("wt-old", "msg-1").unwrap();
    let hist = storage.list_commit_message_history("wt-old", 20).unwrap();
    assert_eq!(hist.len(), 20);
    assert_eq!(hist[0].message, "msg-1");

    // Operation logs reverse chronological & redacted
    storage
        .append_operation_log("repo-old", "wt-old", "fetch", "ok", "https://u:pw@host/r.git")
        .unwrap();
    let logs = storage.list_operation_logs(Some("wt-old"), 10).unwrap();
    assert_eq!(logs.len(), 1);
    assert!(!logs[0].summary.contains("pw"));
    let private = "person@example.invalid /private/work/project refs/heads/customer-request";
    storage
        .append_operation_log("repo-old", "wt-old", "checkout_branch", "ok", private)
        .unwrap();
    let stored: String = storage
        .lock_conn()
        .query_row(
            "SELECT summary FROM operation_logs WHERE worktree_id = ?1 ORDER BY id DESC LIMIT 1",
            ["wt-old"],
            |row| row.get(0),
        )
        .unwrap();
    assert!(stored.is_empty(), "operation history must not persist free-form text");

    // Relocate repository moves drafts and history cleanly
    storage
        .relocate_repository("wt-old", "wt-new", "repo-new", "/new/path", "new-repo")
        .unwrap();
    assert!(storage.get_repository("wt-old").unwrap().is_none());
    let moved = storage.get_repository("wt-new").unwrap().unwrap();
    assert_eq!(moved.path, "/new/path");
    assert_eq!(storage.load_draft("wt-new", "main").unwrap().unwrap().message, "draft-body");
    assert_eq!(storage.list_commit_message_history("wt-new", 20).unwrap().len(), 20);
}

#[test]
fn shelves_and_changelists_isolate_by_worktree_and_survive_cache_clear() {
    let dir = TempDir::new().unwrap();
    let storage = Storage::open(&dir.path().join("state.sqlite3")).unwrap();

    let s1 = storage
        .create_shelf("wt-a", "shelf-A", "diff --git a/a.txt b/a.txt\n", &[], &["a.txt".into()])
        .unwrap();
    let _s2 = storage.create_shelf("wt-b", "shelf-B", "patch-B", &[], &["b.txt".into()]).unwrap();

    // Isolated per worktree_id
    assert_eq!(storage.list_shelves("wt-a").unwrap().len(), 1);
    assert!(storage.get_shelf("wt-a", &s1.id).unwrap().is_some());
    assert!(storage.get_shelf("wt-b", &s1.id).unwrap().is_none());

    storage.clear_caches().unwrap();
    assert_eq!(storage.list_shelves("wt-a").unwrap().len(), 1);
    storage.rename_shelf("wt-a", &s1.id, "renamed shelf").unwrap();
    assert_eq!(storage.list_shelves("wt-a").unwrap()[0].name, "renamed shelf");

    // Changelists
    let initial = storage.list_changelists("wt-a").unwrap();
    assert_eq!(initial.len(), 1);
    assert!(initial[0].is_default);

    let cl2 = storage.create_changelist("wt-a", "实验列表").unwrap();
    storage.assign_paths_to_changelist("wt-a", &cl2.id, &["a.txt".into()]).unwrap();
    storage.set_default_changelist("wt-a", &cl2.id).unwrap();
    let after = storage.list_changelists("wt-a").unwrap();
    let found = after.iter().find(|c| c.id == cl2.id).unwrap();
    assert_eq!(found.files, vec!["a.txt"]);
    assert!(found.is_default);
    assert!(!after.iter().find(|c| c.id == initial[0].id).unwrap().is_default);

    // Switch default back to initial list before removing cl2.
    storage.set_default_changelist("wt-a", &initial[0].id).unwrap();
    storage.delete_changelist("wt-a", &cl2.id).unwrap();
    assert_eq!(storage.list_changelists("wt-a").unwrap().len(), 1);
}

#[test]
fn formal_storage_invariants_hold_under_adversarial_inputs() {
    let dir = TempDir::new().unwrap();
    let storage = Storage::open(&dir.path().join("state.sqlite3")).unwrap();
    storage.upsert_repository("wt-x", "repo-x", "/x", "x", true).unwrap();

    // 1. Adversarial oversized branch_head + upstream still satisfies <= MAX_SNAPSHOT_BYTES.
    let huge = "b".repeat(MAX_SNAPSHOT_BYTES + 1024);
    let snap = RepoSnapshot {
        branch_head: huge.clone(),
        upstream: Some(huge),
        last_commit_subject: Some("s".repeat(MAX_SNAPSHOT_BYTES)),
        available: true,
        ongoing_op: "none".into(),
        ..RepoSnapshot::default()
    };
    storage.update_snapshot("wt-x", &snap).unwrap();
    let loaded = storage.get_repository("wt-x").unwrap().unwrap().snapshot.unwrap();
    assert!(loaded.snapshot_truncated);
    assert!(serde_json::to_string(&loaded).unwrap().len() <= MAX_SNAPSHOT_BYTES);

    // 2. set_default_changelist with bogus ID must preserve existing default invariant (exactly 1 default).
    let cls = storage.list_changelists("wt-x").unwrap();
    assert_eq!(cls.iter().filter(|c| c.is_default).count(), 1);
    storage.set_default_changelist("wt-x", "nonexistent-id").unwrap();
    let after = storage.list_changelists("wt-x").unwrap();
    assert_eq!(after.iter().filter(|c| c.is_default).count(), 1);

    // 3. snapshot_from_status must NOT count ignored files as changed_count.
    let status = git_core::status::RepoStatus {
        branch_head: "main".into(),
        branch_oid: None,
        detached: false,
        unborn: false,
        upstream: None,
        ahead: 0,
        behind: 0,
        ongoing_op: git_core::identity::OngoingGitOp::None,
        state_fingerprint: String::new(),
        entries: vec![
            git_core::status::FileChangeEntry {
                path: "ignored.log".into(),
                orig_path: None,
                index_status: git_core::status::ChangeKind::Ignored,
                worktree_status: git_core::status::ChangeKind::Ignored,
                is_staged: false,
                is_unstaged: false,
                is_mixed: false,
                is_untracked: false,
                is_conflict: false,
                is_ignored: true,
            },
            git_core::status::FileChangeEntry {
                path: "real.rs".into(),
                orig_path: None,
                index_status: git_core::status::ChangeKind::Unmodified,
                worktree_status: git_core::status::ChangeKind::Modified,
                is_staged: false,
                is_unstaged: true,
                is_mixed: false,
                is_untracked: false,
                is_conflict: false,
                is_ignored: false,
            },
        ],
    };
    let s = super::snapshot_from_status(&status, None, None, None);
    assert_eq!(s.changed_count, 1);

    // Removing a repository from the list keeps its user data.
    storage.save_draft("wt-x", "main", "m", false).unwrap();
    storage.create_shelf("wt-x", "sh", "diff", &[], &["real.rs".into()]).unwrap();
    storage.append_operation_log("repo-x", "wt-x", "op", "ok", "sum").unwrap();
    storage.push_commit_message_history("wt-x", "commit msg").unwrap();
    storage.remove_repository("wt-x").unwrap();
    assert!(storage.get_repository("wt-x").unwrap().is_none());
    storage.upsert_repository("wt-x", "repo-x", "/x", "x", false).unwrap();
    assert!(storage.load_draft("wt-x", "main").unwrap().is_some());
    assert_eq!(storage.list_shelves("wt-x").unwrap().len(), 1);
    assert_eq!(storage.list_operation_logs(Some("wt-x"), 10).unwrap().len(), 1);
    assert_eq!(storage.list_commit_message_history("wt-x", 10).unwrap().len(), 1);
}

#[test]
fn migrates_legacy_shelves_table_without_index_patch_and_roundtrips_layered_shelf() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("legacy.sqlite3");
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE repositories (worktree_id TEXT PRIMARY KEY, repo_id TEXT NOT NULL, path TEXT NOT NULL UNIQUE, display_name TEXT NOT NULL, trusted INTEGER NOT NULL DEFAULT 0, is_favorite INTEGER NOT NULL DEFAULT 0, watch_live INTEGER NOT NULL DEFAULT 0, last_checked_at INTEGER, snapshot_json TEXT, updated_at INTEGER NOT NULL);
             CREATE TABLE shelves (id TEXT PRIMARY KEY, worktree_id TEXT NOT NULL, name TEXT NOT NULL, patch_text TEXT NOT NULL, untracked_json TEXT NOT NULL, file_paths_json TEXT NOT NULL, created_at INTEGER NOT NULL);
             INSERT INTO shelves (id, worktree_id, name, patch_text, untracked_json, file_paths_json, created_at)
             VALUES ('legacy-1', 'wt-legacy', 'legacy shelf', 'diff --git a/a.txt b/a.txt\n', '[]', '[\"a.txt\"]', 123);",
        )
        .unwrap();
    }

    let storage = Storage::open(&db_path).unwrap();
    let legacy = storage.get_shelf("wt-legacy", "legacy-1").unwrap().unwrap();
    assert_eq!(legacy.name, "legacy shelf");
    assert_eq!(legacy.index_patch, None);

    let layered = storage
        .create_layered_shelf("wt-legacy", "layered", "work", Some("staged"), &[], &["b.txt".into()])
        .unwrap();
    assert_eq!(layered.index_patch.as_deref(), Some("staged"));
    let reloaded = storage.get_shelf("wt-legacy", &layered.id).unwrap().unwrap();
    assert_eq!(reloaded.index_patch.as_deref(), Some("staged"));
}

#[test]
fn account_profiles_and_repo_bindings_crud_and_cascade_cleanly() {
    use super::AccountProfileRecord;

    let dir = TempDir::new().unwrap();
    let storage = Storage::open(&dir.path().join("accounts.sqlite3")).unwrap();
    storage.upsert_repository("wt-a", "repo-a", "/tmp/a", "repo-a", true).unwrap();
    storage.upsert_repository("wt-b", "repo-b", "/tmp/b", "repo-b", true).unwrap();

    let p1 = AccountProfileRecord {
        id: "acc-work".into(),
        label: "Work Account".into(),
        protocol: "https".into(),
        host: "github.com".into(),
        username: "alice-work".into(),
        path_scope: Some("acme/repo-a.git".into()),
        auth_kind: "fine_grained_pat".into(),
        stored_in_os_manager: true,
        stored_in_vault: false,
        created_at: 100,
        updated_at: 100,
    };
    let p2 = AccountProfileRecord {
        id: "acc-personal".into(),
        label: "Personal Account".into(),
        protocol: "https".into(),
        host: "github.com".into(),
        username: "alice-home".into(),
        path_scope: None,
        auth_kind: "fine_grained_pat".into(),
        stored_in_os_manager: false,
        stored_in_vault: false,
        created_at: 101,
        updated_at: 200,
    };

    storage.upsert_account_profile(&p1).unwrap();
    storage.upsert_account_profile(&p2).unwrap();
    let profiles = storage.list_account_profiles().unwrap();
    assert_eq!(profiles.len(), 2);
    assert_eq!(profiles[0].id, "acc-personal");

    storage.set_repo_account_binding("wt-a", Some("acc-work")).unwrap();
    storage.set_repo_account_binding("wt-b", Some("acc-personal")).unwrap();
    assert_eq!(storage.get_repo_account_binding("wt-a").unwrap().as_deref(), Some("acc-work"));
    assert_eq!(storage.get_repo_account_binding("wt-b").unwrap().as_deref(), Some("acc-personal"));
    assert_eq!(storage.list_repo_account_bindings().unwrap().len(), 2);

    // Deleting an account cascades its repo binding.
    storage.delete_account_profile("acc-work").unwrap();
    assert!(storage.get_account_profile("acc-work").unwrap().is_none());
    assert!(storage.get_repo_account_binding("wt-a").unwrap().is_none());

    // Removing a repository cascades its repo binding.
    storage.remove_repository("wt-b").unwrap();
    assert!(storage.get_repo_account_binding("wt-b").unwrap().is_none());
}

#[test]
fn app_settings_defaults_locale_for_legacy_json_and_persists_updates() {
    use super::AppSettings;

    let legacy: AppSettings = serde_json::from_str(
        r#"{"theme":"dark","defaultCommitMode":"checkbox","singleClickPreview":false,"logPageSize":200,"showTagNames":true}"#,
    )
    .unwrap();
    assert_eq!(legacy.locale, "zh-CN");
    assert_eq!(legacy.preferred_credential_store, "os_manager");

    let dir = TempDir::new().unwrap();
    let storage = Storage::open(&dir.path().join("settings.sqlite3")).unwrap();
    let mut cfg = AppSettings::default();
    assert_eq!(cfg.locale, "zh-CN");
    assert_eq!(cfg.preferred_credential_store, "os_manager");
    cfg.locale = "en-US".into();
    cfg.preferred_credential_store = "vault".into();
    storage.save_settings(&cfg).unwrap();

    let reloaded = storage.load_settings().unwrap();
    assert_eq!(reloaded.locale, "en-US");
    assert_eq!(reloaded.preferred_credential_store, "vault");
}

#[test]
fn exports_wal_snapshot_including_quotes_in_target_path() {
    use super::{export_sqlite_snapshot, AccountProfileRecord, AppSettings};

    let dir = TempDir::new().unwrap();
    let src_path = dir.path().join("source.sqlite3");
    let storage = Storage::open(&src_path).unwrap();

    storage.upsert_repository("wt-1", "repo-1", "/tmp/repo-1", "repo-1", true).unwrap();
    let settings = AppSettings {
        locale: "en-US".into(),
        theme: "light".into(),
        ..Default::default()
    };
    storage.save_settings(&settings).unwrap();
    storage
        .upsert_account_profile(&AccountProfileRecord {
            id: "acc-1".into(),
            label: "Work".into(),
            protocol: "https".into(),
            host: "github.com".into(),
            username: "alice".into(),
            path_scope: Some("org/repo".into()),
            auth_kind: "fine_grained_pat".into(),
            stored_in_os_manager: true,
            stored_in_vault: false,
            created_at: 100,
            updated_at: 200,
        })
        .unwrap();

    let dst_path = dir.path().join("user's data").join("state.sqlite3");
    export_sqlite_snapshot(&src_path, &dst_path).unwrap();

    drop(storage);
    let reopened = Storage::open(&dst_path).unwrap();
    let repos = reopened.list_repositories().unwrap();
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0].worktree_id, "wt-1");

    let loaded_settings = reopened.load_settings().unwrap();
    assert_eq!(loaded_settings.locale, "en-US");
    assert_eq!(loaded_settings.theme, "light");

    let profiles = reopened.list_account_profiles().unwrap();
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].username, "alice");
}

#[test]
fn migrates_legacy_account_profiles_table_without_stored_in_vault_column() {
    use super::AccountProfileRecord;

    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("legacy-accounts.sqlite3");
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE account_profiles (id TEXT PRIMARY KEY, label TEXT NOT NULL, protocol TEXT NOT NULL DEFAULT 'https', host TEXT NOT NULL, username TEXT NOT NULL, path_scope TEXT, auth_kind TEXT NOT NULL DEFAULT 'fine_grained_pat', stored_in_os_manager INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
             INSERT INTO account_profiles (id, label, protocol, host, username, path_scope, auth_kind, stored_in_os_manager, created_at, updated_at)
             VALUES ('acc-old', 'Old', 'https', 'github.com', 'alice', NULL, 'fine_grained_pat', 1, 10, 20);",
        )
        .unwrap();
    }

    let storage = Storage::open(&db_path).unwrap();
    let old = storage.get_account_profile("acc-old").unwrap().unwrap();
    assert!(!old.stored_in_vault);
    assert!(old.stored_in_os_manager);

    let vault_acc = AccountProfileRecord {
        id: "acc-vault".into(),
        label: "Vault".into(),
        protocol: "http".into(),
        host: "192.168.1.10:8080".into(),
        username: "bob".into(),
        path_scope: None,
        auth_kind: "fine_grained_pat".into(),
        stored_in_os_manager: false,
        stored_in_vault: true,
        created_at: 30,
        updated_at: 30,
    };
    storage.upsert_account_profile(&vault_acc).unwrap();
    assert!(storage.get_account_profile("acc-vault").unwrap().unwrap().stored_in_vault);

    storage.clear_all_vault_flags().unwrap();
    assert!(!storage.get_account_profile("acc-vault").unwrap().unwrap().stored_in_vault);
}
