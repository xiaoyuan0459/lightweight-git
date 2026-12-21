use super::*;

fn fixture() -> Environment {
    Environment {
        version: "0.1.0",
        os: "Windows",
        system: "10.0.12345".into(),
        git: "2.45.1".into(),
        webview: "122.0.1.2".into(),
    }
}

#[test]
fn cutoff_is_applied_on_read_and_does_not_extend_to_new_events() {
    let mut window = Window::default();
    let start = Instant::now();
    window.push(start, start, "first", "OK");
    let second = start + Duration::from_secs(1);
    window.push(second, start, "second", "STALE_PLAN");
    let end = start + WINDOW;
    let preview = window.capture(end, None);
    assert_eq!(preview.entries.len(), 2);
    window.push(end, end, "unreviewed", "OK");
    let save = window.capture(end + Duration::from_millis(1), Some(preview.through));
    assert_eq!(save.entries, ["-179001ms second STALE_PLAN 1000ms"]);
    assert!(window.capture(end + WINDOW + Duration::from_secs(1), None).entries.is_empty());
}

#[test]
fn only_fixed_codes_survive_to_file_and_github_and_existing_files_are_not_overwritten() {
    let recorder = Recorder::default();
    let error = CommandErrorPayload {
        code: "COMMAND_FAILED",
        message: "private@example.invalid D:/private/file https://remote.invalid/branch".into(),
        auth: None,
    };
    let _ = recorder.finish::<()>("fetch_single_repo", Instant::now(), Err(error));
    let report = Report::new(&fixture(), recorder.window.lock().unwrap().capture(Instant::now(), None));
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("private-name");
    let name = report.save(&folder).unwrap();
    let content = std::fs::read_to_string(folder.join(&name)).unwrap();
    std::fs::write(folder.join(&name), "existing").unwrap();
    assert_ne!(report.save(&folder).unwrap(), name);
    assert_eq!(std::fs::read_to_string(folder.join(name)).unwrap(), "existing");
    assert!(content.contains("fetch_single_repo COMMAND_FAILED"));
    for text in [content, serde_json::to_string(&report).unwrap()] {
        assert!(!text.contains("private") && !text.contains("remote.invalid"));
    }
    let url = tauri::Url::parse(&report.issue_url).unwrap();
    let fields: std::collections::HashMap<_, _> = url.query_pairs().collect();
    assert_eq!(fields["template"], "bug_report.yml");
    assert_eq!(fields["git-version"], "2.45.1");
    assert!(!fields["logs"].contains("fetch_single_repo"));
    assert!(report.issue_with_log_url.contains("COMMAND_FAILED"));
}

#[test]
fn bursts_keep_latest_complete_events_in_a_bounded_link() {
    let mut window = Window::default();
    let now = Instant::now();
    for _ in 0..LIMIT + 3 {
        window.push(now, now, "refresh_snapshot", "OK");
    }
    window.push(now, now, "execute_plan", "BATCH_UNKNOWN");
    let report = Report::new(&fixture(), window.capture(now, None));
    assert!(report.truncated);
    assert_eq!(report.count, LIMIT);
    assert!(report.included > 0 && report.included < LIMIT);
    assert!(report.issue_with_log_url.len() <= MAX_URL);
    assert!(report.issue_with_log_url.ends_with("BATCH_UNKNOWN+0ms"));
}
