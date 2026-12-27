use crate::commands::{AppState, CommandErrorPayload};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::State;
use workspace::{BatchItemStatus, PlanProgressEvent, WorkspaceResult};

mod environment;
use environment::Environment;

const WINDOW: Duration = Duration::from_secs(180);
const LIMIT: usize = 512;
const ISSUE: &str = "https://github.com/xiaoyuan0459/lightweight-git/issues/new";
const MAX_URL: usize = 1900;

// Only program constants can enter a trace. Never accept an IPC payload, error message or Git output.
struct Event {
    at: Instant,
    elapsed: Duration,
    action: &'static str,
    result: &'static str,
    sequence: u64,
}

#[derive(Default)]
struct Window {
    events: VecDeque<Event>,
    dropped_at: Option<Instant>,
    sequence: u64,
}

impl Window {
    fn expire(&mut self, now: Instant) {
        while self.events.front().is_some_and(|e| now.saturating_duration_since(e.at) > WINDOW) {
            self.events.pop_front();
        }
    }

    fn push(&mut self, now: Instant, start: Instant, action: &'static str, result: &'static str) {
        self.expire(now);
        if self.events.len() == LIMIT {
            self.dropped_at = self.events.pop_front().map(|e| e.at);
        }
        self.sequence += 1;
        self.events.push_back(Event {
            at: now,
            elapsed: now.saturating_duration_since(start),
            action,
            result,
            sequence: self.sequence,
        });
    }

    fn capture(&mut self, now: Instant, through: Option<u64>) -> Trace {
        self.expire(now);
        let through = through.unwrap_or(self.sequence).min(self.sequence);
        let entries = self
            .events
            .iter()
            .take_while(|e| e.sequence <= through)
            .map(|e| {
                format!(
                    "-{}ms {} {} {}ms",
                    now.saturating_duration_since(e.at).as_millis(),
                    e.action,
                    e.result,
                    e.elapsed.as_millis()
                )
            })
            .collect();
        Trace {
            through,
            entries,
            truncated: self.dropped_at.is_some_and(|t| now.saturating_duration_since(t) <= WINDOW),
        }
    }
}

struct Trace {
    through: u64,
    entries: Vec<String>,
    truncated: bool,
}

#[derive(Default)]
pub struct Recorder {
    window: Mutex<Window>,
    environment: OnceLock<Environment>,
}

impl Recorder {
    pub fn record(&self, action: &'static str, start: Instant, result: &'static str) {
        let mut window = self.window.lock().unwrap_or_else(|e| e.into_inner());
        window.push(Instant::now(), start, action, result);
    }

    pub fn finish<T>(
        &self,
        action: &'static str,
        start: Instant,
        result: Result<T, CommandErrorPayload>,
    ) -> Result<T, CommandErrorPayload> {
        if result.is_ok()
            && matches!(
                action,
                "save_draft"
                    | "load_draft"
                    | "save_view_state"
                    | "list_operation_logs"
                    | "list_repositories"
                    | "get_diagnostics"
                    | "list_account_profiles"
                    | "get_repo_credential_state"
                    | "get_vault_status"
                    | "list_commit_message_history"
            )
        {
            return result;
        }
        let code = result.as_ref().err().map_or("OK", |err| err.code);
        self.record(action, start, code);
        result
    }

    pub fn record_plan(&self, start: Instant, result: &WorkspaceResult<PlanProgressEvent>) {
        let code = match result {
            Err(error) => error.code(),
            Ok(evt)
                if evt
                    .batch_items
                    .iter()
                    .any(|i| matches!(i.status, BatchItemStatus::Unknown | BatchItemStatus::NeedsReview)) =>
            {
                "BATCH_UNKNOWN"
            }
            Ok(evt) if evt.batch_items.iter().any(|i| i.status == BatchItemStatus::Failed) => "BATCH_FAILED",
            Ok(evt) if evt.stage == "commit_done_push_failed" => "COMMITTED_PUSH_PENDING",
            Ok(evt) if evt.error.is_some() => "FAILED",
            Ok(_) => "OK",
        };
        self.record("execute_plan", start, code);
    }

    fn capture(&self, through: Option<u64>) -> Report {
        let env = self.environment.get_or_init(Environment::detect);
        let mut window = self.window.lock().unwrap_or_else(|e| e.into_inner());
        let trace = window.capture(Instant::now(), through);
        drop(window);
        Report::new(env, trace)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    environment: String,
    log: String,
    count: usize,
    truncated: bool,
    through: u64,
    issue_url: String,
    issue_with_log_url: String,
    included: usize,
}

impl Report {
    fn new(env: &Environment, trace: Trace) -> Self {
        let environment = env.description();
        let issue = |text: &str| {
            let mut url = tauri::Url::parse(ISSUE).expect("fixed GitHub endpoint");
            url.query_pairs_mut()
                .append_pair("template", "bug_report.yml")
                .append_pair("version", env.version)
                .append_pair("os", env.os)
                .append_pair("git-version", &env.git)
                .append_pair("logs", text);
            url.to_string()
        };
        let issue_url = issue(&environment);
        let mut issue_with_log_url = issue_url.clone();
        let mut included = 0;
        let count = trace.entries.len();
        let label = "App trace / last 180s: relative time, action, result, duration";
        let log = format!(
            "{}{}\n{}",
            label,
            if trace.truncated { " (earlier events omitted)" } else { "" },
            trace.entries.join("\n")
        );
        // The OS URL launcher has a length limit. Only include complete rows from the newest end.
        for start in (0..count).rev() {
            let tail = trace.entries[start..].join("\n");
            let url = issue(&format!("{environment}\n{label} (latest {} of {count})\n{tail}", count - start));
            if url.len() > MAX_URL {
                break;
            }
            included = count - start;
            issue_with_log_url = url;
        }
        Self {
            environment,
            log,
            count,
            truncated: trace.truncated,
            through: trace.through,
            issue_url,
            issue_with_log_url,
            included,
        }
    }

    fn save(&self, directory: &std::path::Path) -> Result<String, &'static str> {
        std::fs::create_dir_all(directory).map_err(|_| "SAVE_FAILED")?;
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        for n in 1..=10_000 {
            let name = format!("Lightweight-Git-diagnostics-{n:03}.txt");
            let mut file = match options.open(directory.join(&name)) {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err("SAVE_FAILED"),
            };
            writeln!(file, "{}\n\n{}", self.environment, self.log).map_err(|_| "SAVE_FAILED")?;
            return Ok(name);
        }
        Err("SAVE_FAILED")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UiFault {
    Vue,
    Script,
    Promise,
}

#[tauri::command]
pub fn record_ui_fault(state: State<'_, AppState>, kind: UiFault) {
    let code = match kind {
        UiFault::Vue => "VUE_ERROR",
        UiFault::Script => "SCRIPT_ERROR",
        UiFault::Promise => "UNHANDLED_REJECTION",
    };
    state.feedback.record("frontend", Instant::now(), code);
}

#[tauri::command]
pub async fn feedback_report(state: State<'_, AppState>, through: Option<u64>) -> Result<Report, &'static str> {
    let recorder = state.feedback.clone();
    tokio::task::spawn_blocking(move || recorder.capture(through))
        .await
        .map_err(|_| "REPORT_FAILED")
}

#[tauri::command]
pub async fn save_feedback_log(state: State<'_, AppState>, through: u64) -> Result<String, &'static str> {
    let recorder = state.feedback.clone();
    let directory = state.feedback_dir.clone();
    tokio::task::spawn_blocking(move || recorder.capture(Some(through)).save(&directory))
        .await
        .map_err(|_| "SAVE_FAILED")?
}

#[cfg(test)]
mod tests;
