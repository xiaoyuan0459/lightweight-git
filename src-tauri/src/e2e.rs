use super::*;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};

// Node owns the real client API and assertions. Only the webview transport is replaced.
#[test]
fn desktop_api_to_git() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_owned();
    let temp = tempfile::Builder::new().prefix("lightweight-git-api-").tempdir().unwrap();
    let cfg = temp.path().join("empty.config");
    std::fs::write(&cfg, "").unwrap();
    let env = [
        ("GIT_CONFIG_GLOBAL", cfg.to_str().unwrap()),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_ALLOW_PROTOCOL", "file"),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_AUTHOR_NAME", "Tester"),
        ("GIT_AUTHOR_EMAIL", "tester@example.invalid"),
        ("GIT_COMMITTER_NAME", "Tester"),
        ("GIT_COMMITTER_EMAIL", "tester@example.invalid"),
    ];
    let runner = GitRunner::with_env(git_core::GitEnvConfig {
        extra_env: env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        ..Default::default()
    });
    let db = Storage::open(&temp.path().join("state.sqlite3")).unwrap();
    let workspace = Arc::new(WorkspaceManager::new(db, runner, Arc::new(|_, _| {})).unwrap());
    let app = mock_builder()
        .manage(AppState::new(workspace, temp.path()))
        .invoke_handler(command_handler())
        .build(mock_context(noop_assets()))
        .unwrap();
    let view = WebviewWindowBuilder::new(&app, "main", Default::default()).build().unwrap();
    let mut child = Command::new("node")
        .arg("tests/desktop.e2e.mjs")
        .arg(temp.path())
        .envs(env)
        .current_dir(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("install Node and run pnpm install before the desktop tests");
    let mut input = child.stdin.take().unwrap();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let msg: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let reply = get_ipc_response(
            &view,
            tauri::webview::InvokeRequest {
                cmd: msg["cmd"].as_str().unwrap().into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: if cfg!(any(windows, target_os = "android")) {
                    "http://tauri.localhost"
                } else {
                    "tauri://localhost"
                }
                .parse()
                .unwrap(),
                body: InvokeBody::Json(msg["args"].clone()),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        );
        let resp = match reply {
            Ok(v) => json!({"ok":v.deserialize::<Value>().unwrap()}),
            Err(e) => json!({"err":e}),
        };
        writeln!(input, "{}", resp).unwrap();
    }
    assert!(child.wait().unwrap().success(), "client workflow regression");
}
