pub mod vault;

use chrono::Utc;
use git_core::commit::{CommitMode, RecoveryRecord, RecoveryStatus};
use git_core::status::RepoStatus;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use thiserror::Error;

pub const MAX_SNAPSHOT_BYTES: usize = 32 * 1024;
const MAX_OPERATION_LOGS: i64 = 2000;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("Serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type StorageResult<T> = Result<T, StorageError>;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoSnapshot {
    pub branch_head: String,
    pub detached: bool,
    pub unborn: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub changed_count: usize,
    pub untracked_count: usize,
    pub conflict_count: usize,
    pub last_commit_oid: Option<String>,
    pub last_commit_subject: Option<String>,
    pub last_commit_time: Option<i64>,
    pub ongoing_op: String,
    pub available: bool,
    pub unavailable_reason: Option<String>,
    pub snapshot_truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryRecord {
    pub worktree_id: String,
    pub repo_id: String,
    pub path: String,
    pub display_name: String,
    pub trusted: bool,
    pub is_favorite: bool,
    pub watch_live: bool,
    pub last_checked_at: Option<i64>,
    pub snapshot: Option<RepoSnapshot>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ViewStateRecord {
    pub active_tab: Option<String>,
    pub selected_commit_oid: Option<String>,
    #[serde(default)]
    pub selected_parent_index: usize,
    #[serde(default)]
    pub selected_commit_row: Option<usize>,
    pub filter_since: Option<String>,
    pub filter_until: Option<String>,
    pub log_scroll_top: f64,
    pub filter_text: Option<String>,
    pub filter_branch: Option<String>,
    pub filter_author: Option<String>,
    pub filter_path: Option<String>,
    pub filter_match_case: bool,
    #[serde(default)]
    pub filter_use_regex: bool,
    pub checked_paths: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub checked_lines: BTreeMap<String, BTreeMap<String, Vec<usize>>>,
    pub checked_fingerprint: Option<String>,
    pub commit_mode_override: Option<CommitMode>,
    pub pane_left_pct: Option<f64>,
    pub pane_right_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftRecord {
    pub worktree_id: String,
    pub branch_name: String,
    pub message: String,
    pub amend: bool,
    pub updated_at: i64,
}

fn default_detail_layout() -> String {
    "right".into()
}
fn default_true() -> bool {
    true
}
fn default_locale() -> String {
    "zh-CN".into()
}
fn default_credential_store() -> String {
    "os_manager".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: String,
    pub default_commit_mode: CommitMode,
    pub single_click_preview: bool,
    pub log_page_size: usize,
    pub show_tag_names: bool,
    #[serde(default)]
    pub compact_refs: bool,
    #[serde(default)]
    pub align_ref_labels: bool,
    #[serde(default)]
    pub prefer_commit_date: bool,
    #[serde(default = "default_detail_layout")]
    pub detail_layout: String,
    #[serde(default)]
    pub highlight_cherry_picked: bool,
    #[serde(default = "default_true")]
    pub syntax_highlighting: bool,
    #[serde(default)]
    pub show_whitespace: bool,
    #[serde(default)]
    pub external_diff_tool: String,
    #[serde(default)]
    pub keybindings: BTreeMap<String, String>,
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(default = "default_credential_store")]
    pub preferred_credential_store: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            default_commit_mode: CommitMode::Checkbox,
            single_click_preview: false,
            log_page_size: 200,
            show_tag_names: true,
            compact_refs: false,
            align_ref_labels: false,
            prefer_commit_date: false,
            detail_layout: default_detail_layout(),
            highlight_cherry_picked: false,
            syntax_highlighting: true,
            show_whitespace: false,
            external_diff_tool: String::new(),
            keybindings: BTreeMap::new(),
            locale: default_locale(),
            preferred_credential_store: default_credential_store(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitMessageHistoryEntry {
    pub id: i64,
    pub worktree_id: String,
    pub message: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelvedUntrackedFile {
    pub path: String,
    pub content_hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unix_mode: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfSummary {
    pub id: String,
    pub worktree_id: String,
    pub name: String,
    pub file_paths: Vec<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfEntry {
    #[serde(default)]
    pub index_patch: Option<String>,
    pub id: String,
    pub worktree_id: String,
    pub name: String,
    pub patch_text: String,
    pub untracked_files: Vec<ShelvedUntrackedFile>,
    pub file_paths: Vec<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangelistRecord {
    pub id: String,
    pub worktree_id: String,
    pub name: String,
    pub is_default: bool,
    pub files: Vec<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationLogRecord {
    pub id: i64,
    pub repo_id: String,
    pub worktree_id: String,
    pub action: String,
    pub status: String,
    pub summary: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountProfileRecord {
    pub id: String,
    pub label: String,
    pub protocol: String,
    pub host: String,
    pub username: String,
    pub path_scope: Option<String>,
    pub auth_kind: String,
    pub stored_in_os_manager: bool,
    #[serde(default)]
    pub stored_in_vault: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoAccountBindingRecord {
    pub worktree_id: String,
    pub account_id: String,
    pub updated_at: i64,
}

pub struct Storage {
    db_path: PathBuf,
    conn: Mutex<Connection>,
}

fn row_to_repo(row: &Row<'_>) -> rusqlite::Result<RepositoryRecord> {
    let snap: Option<String> = row.get(8)?;
    Ok(RepositoryRecord {
        worktree_id: row.get(0)?,
        repo_id: row.get(1)?,
        path: row.get(2)?,
        display_name: row.get(3)?,
        trusted: row.get::<_, i64>(4)? != 0,
        is_favorite: row.get::<_, i64>(5)? != 0,
        watch_live: row.get::<_, i64>(6)? != 0,
        last_checked_at: row.get(7)?,
        snapshot: snap.and_then(|s| serde_json::from_str(&s).ok()),
        updated_at: row.get(9)?,
    })
}

fn query_vec<T, P: rusqlite::Params, F: FnMut(&Row<'_>) -> rusqlite::Result<T>>(
    conn: &Connection,
    sql: &str,
    p: P,
    f: F,
) -> StorageResult<Vec<T>> {
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt.query_map(p, f)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn query_opt<T, P: rusqlite::Params, F: FnOnce(&Row<'_>) -> rusqlite::Result<T>>(
    conn: &Connection,
    sql: &str,
    p: P,
    f: F,
) -> StorageResult<Option<T>> {
    let mut stmt = conn.prepare_cached(sql)?;
    let row = stmt.query_row(p, f).optional()?;
    Ok(row)
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn query_changelists_on(conn: &Connection, wt: &str) -> StorageResult<Vec<ChangelistRecord>> {
    query_vec(conn, "SELECT id, worktree_id, name, is_default, files_json, updated_at FROM changelists WHERE worktree_id = ?1 ORDER BY is_default DESC, updated_at ASC", params![wt], |r| {
        let raw: String = r.get(4)?;
        Ok(ChangelistRecord { id: r.get(0)?, worktree_id: r.get(1)?, name: r.get(2)?, is_default: r.get::<_, i64>(3)? != 0, files: serde_json::from_str(&raw).unwrap_or_default(), updated_at: r.get(5)? })
    })
}

fn ensure_default_changelist_tx(tx: &rusqlite::Transaction<'_>, wt: &str, now: i64) -> StorageResult<()> {
    let count: i64 = tx.query_row("SELECT COUNT(*) FROM changelists WHERE worktree_id = ?1", params![wt], |r| r.get(0))?;
    if count == 0 {
        tx.execute(
            "INSERT INTO changelists (id, worktree_id, name, is_default, files_json, updated_at) VALUES (?1, ?2, ?3, 1, '[]', ?4)",
            params![uuid::Uuid::new_v4().to_string(), wt, "默认变更列表", now],
        )?;
    }
    Ok(())
}

const REPO_COLS: &str =
    "worktree_id, repo_id, path, display_name, trusted, is_favorite, watch_live, last_checked_at, snapshot_json, updated_at";

/// Exports a self-contained snapshot of `src` (including any WAL changes) to `dst`.
pub fn export_sqlite_snapshot(src: &Path, dst: &Path) -> StorageResult<()> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if dst.exists() {
        std::fs::remove_file(dst)?;
    }
    let dst_str = dst.to_str().ok_or_else(|| {
        StorageError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "target database path is not valid UTF-8",
        ))
    })?;
    let conn = Connection::open(src)?;
    conn.pragma_update(None, "busy_timeout", 5000i64)?;
    conn.execute("VACUUM INTO ?1", params![dst_str])?;
    drop(conn);
    Ok(())
}

impl Storage {
    pub fn open(db_path: &Path) -> StorageResult<Self> {
        if let Some(p) = db_path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let conn = Connection::open(db_path)?;
        for (k, v) in [("journal_mode", "WAL"), ("foreign_keys", "ON")] {
            conn.pragma_update(None, k, v)?;
        }
        for (k, v) in [("busy_timeout", 5000i64), ("cache_size", -2000), ("mmap_size", 0)] {
            conn.pragma_update(None, k, v)?;
        }
        migrate(&conn)?;
        Ok(Self {
            db_path: db_path.to_path_buf(),
            conn: Mutex::new(conn),
        })
    }

    fn lock_conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn exec_cached<P: rusqlite::Params>(&self, sql: &str, p: P) -> StorageResult<()> {
        self.lock_conn().prepare_cached(sql)?.execute(p)?;
        Ok(())
    }
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn upsert_repository(&self, wt: &str, repo_id: &str, path: &str, name: &str, trusted: bool) -> StorageResult<()> {
        self.exec_cached(
            "INSERT INTO repositories (worktree_id, repo_id, path, display_name, trusted, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(worktree_id) DO UPDATE SET repo_id = excluded.repo_id, path = excluded.path, display_name = excluded.display_name, updated_at = excluded.updated_at",
            params![wt, repo_id, path, name, i64::from(trusted), Utc::now().timestamp()],
        )
    }

    pub fn list_repositories(&self) -> StorageResult<Vec<RepositoryRecord>> {
        query_vec(
            &self.lock_conn(),
            &format!("SELECT {REPO_COLS} FROM repositories ORDER BY is_favorite DESC, updated_at DESC, display_name ASC"),
            [],
            row_to_repo,
        )
    }

    pub fn get_repository(&self, wt: &str) -> StorageResult<Option<RepositoryRecord>> {
        query_opt(
            &self.lock_conn(),
            &format!("SELECT {REPO_COLS} FROM repositories WHERE worktree_id = ?1"),
            params![wt],
            row_to_repo,
        )
    }

    /// Closing a checkout must preserve user data for the same worktree on reopen.
    pub fn remove_repository(&self, wt: &str) -> StorageResult<()> {
        self.exec_cached("DELETE FROM repositories WHERE worktree_id = ?1", params![wt])
    }

    pub fn set_repository_trusted(&self, wt: &str, v: bool) -> StorageResult<()> {
        self.exec_cached(
            "UPDATE repositories SET trusted = ?2, updated_at = ?3 WHERE worktree_id = ?1",
            params![wt, i64::from(v), Utc::now().timestamp()],
        )
    }
    pub fn set_repository_favorite(&self, wt: &str, v: bool) -> StorageResult<()> {
        self.exec_cached(
            "UPDATE repositories SET is_favorite = ?2, updated_at = ?3 WHERE worktree_id = ?1",
            params![wt, i64::from(v), Utc::now().timestamp()],
        )
    }
    pub fn set_repository_watch_live(&self, wt: &str, v: bool) -> StorageResult<()> {
        self.exec_cached(
            "UPDATE repositories SET watch_live = ?2, updated_at = ?3 WHERE worktree_id = ?1",
            params![wt, i64::from(v), Utc::now().timestamp()],
        )
    }

    pub fn update_snapshot(&self, wt: &str, snapshot: &RepoSnapshot) -> StorageResult<()> {
        let mut b = snapshot.clone();
        let mut json = serde_json::to_string(&b)?;
        if json.len() > MAX_SNAPSHOT_BYTES {
            b.last_commit_subject = b.last_commit_subject.as_deref().map(|s| truncate_chars(s, 120));
            b.unavailable_reason = b.unavailable_reason.as_deref().map(|s| truncate_chars(s, 200));
            b.snapshot_truncated = true;
            json = serde_json::to_string(&b)?;
            if json.len() > MAX_SNAPSHOT_BYTES {
                b.branch_head = truncate_chars(&b.branch_head, 128);
                b.upstream = b.upstream.as_deref().map(|s| truncate_chars(s, 128));
                b.last_commit_oid = b.last_commit_oid.as_deref().map(|s| truncate_chars(s, 64));
                b.ongoing_op = truncate_chars(&b.ongoing_op, 32);
                json = serde_json::to_string(&b)?;
            }
        }
        self.exec_cached(
            "UPDATE repositories SET snapshot_json = ?2, last_checked_at = ?3, updated_at = ?3 WHERE worktree_id = ?1",
            params![wt, json, Utc::now().timestamp()],
        )
    }

    pub fn save_view_state(&self, wt: &str, state: &ViewStateRecord) -> StorageResult<()> {
        self.exec_cached(
            "INSERT INTO view_states (worktree_id, state_json, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(worktree_id) DO UPDATE SET state_json = excluded.state_json, updated_at = excluded.updated_at",
            params![wt, serde_json::to_string(state)?, Utc::now().timestamp()],
        )
    }

    pub fn load_view_state(&self, wt: &str) -> StorageResult<ViewStateRecord> {
        let raw: Option<String> = query_opt(
            &self.lock_conn(),
            "SELECT state_json FROM view_states WHERE worktree_id = ?1",
            params![wt],
            |r| r.get(0),
        )?;
        Ok(match raw {
            Some(s) => serde_json::from_str(&s)?,
            None => ViewStateRecord::default(),
        })
    }

    pub fn save_draft(&self, wt: &str, branch: &str, msg: &str, amend: bool) -> StorageResult<()> {
        self.exec_cached(
            "INSERT INTO drafts (worktree_id, branch_name, message, amend, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(worktree_id, branch_name) DO UPDATE SET message = excluded.message, amend = excluded.amend, updated_at = excluded.updated_at",
            params![wt, branch, msg, i64::from(amend), Utc::now().timestamp()],
        )
    }

    pub fn load_draft(&self, wt: &str, branch: &str) -> StorageResult<Option<DraftRecord>> {
        query_opt(
            &self.lock_conn(),
            "SELECT worktree_id, branch_name, message, amend, updated_at FROM drafts WHERE worktree_id = ?1 AND branch_name = ?2",
            params![wt, branch],
            |r| {
                Ok(DraftRecord {
                    worktree_id: r.get(0)?,
                    branch_name: r.get(1)?,
                    message: r.get(2)?,
                    amend: r.get::<_, i64>(3)? != 0,
                    updated_at: r.get(4)?,
                })
            },
        )
    }

    pub fn upsert_recovery_record(&self, rec: &RecoveryRecord) -> StorageResult<()> {
        self.exec_cached(
            "INSERT INTO recovery_records (id, repo_id, worktree_id, record_json, status, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
             ON CONFLICT(id) DO UPDATE SET record_json = excluded.record_json, status = excluded.status, updated_at = excluded.updated_at",
            params![rec.id, rec.repo_id, rec.worktree_id, serde_json::to_string(rec)?, recovery_status_str(rec.status), Utc::now().timestamp()],
        )
    }

    pub fn has_pending_recovery(&self, wt: &str) -> StorageResult<bool> {
        Ok(self.lock_conn().query_row(
            "SELECT EXISTS(SELECT 1 FROM recovery_records WHERE worktree_id = ?1 AND status NOT IN ('completed','dismissed'))",
            params![wt],
            |row| row.get(0),
        )?)
    }

    pub fn list_pending_recoveries(&self, wt: Option<&str>) -> StorageResult<Vec<RecoveryRecord>> {
        let raw = query_vec(&self.lock_conn(), "SELECT record_json FROM recovery_records WHERE (?1 IS NULL OR worktree_id = ?1) AND status != 'completed' AND status != 'dismissed' ORDER BY updated_at DESC", params![wt], |r| r.get::<_, String>(0))?;
        Ok(raw.into_iter().filter_map(|s| serde_json::from_str(&s).ok()).collect())
    }

    pub fn dismiss_recovery(&self, id: &str) -> StorageResult<()> {
        self.exec_cached(
            "UPDATE recovery_records SET status = 'dismissed', updated_at = ?2 WHERE id = ?1",
            params![id, Utc::now().timestamp()],
        )
    }

    pub fn clear_caches(&self) -> StorageResult<()> {
        self.lock_conn()
            .execute("UPDATE repositories SET snapshot_json = NULL, last_checked_at = NULL", [])?;
        Ok(())
    }

    pub fn append_operation_log(
        &self,
        repo_id: &str,
        wt: &str,
        action: &'static str,
        status: &'static str,
        _summary: &str,
    ) -> StorageResult<()> {
        // Free-form summaries may contain paths, branch names, account labels or transport errors.
        let conn = self.lock_conn();
        conn.prepare_cached(
            "INSERT INTO operation_logs (repo_id, worktree_id, action, status, summary, created_at) VALUES (?1, ?2, ?3, ?4, '', ?5)",
        )?
        .execute(params![repo_id, wt, action, status, Utc::now().timestamp()])?;
        let last_id = conn.last_insert_rowid();
        if last_id > MAX_OPERATION_LOGS && last_id % 100 == 0 {
            let _ = conn.execute(
                "DELETE FROM operation_logs WHERE id <= (SELECT id FROM operation_logs ORDER BY id DESC LIMIT 1 OFFSET ?1)",
                params![MAX_OPERATION_LOGS],
            );
        }
        Ok(())
    }

    pub fn list_operation_logs(&self, wt: Option<&str>, limit: usize) -> StorageResult<Vec<OperationLogRecord>> {
        query_vec(&self.lock_conn(), "SELECT id, repo_id, worktree_id, action, status, created_at FROM operation_logs WHERE (?1 IS NULL OR worktree_id = ?1) ORDER BY id DESC LIMIT ?2", params![wt, limit.clamp(1, 500) as i64], |r| {
            Ok(OperationLogRecord { id: r.get(0)?, repo_id: r.get(1)?, worktree_id: r.get(2)?, action: r.get(3)?, status: r.get(4)?, summary: String::new(), created_at: r.get(5)? })
        })
    }

    pub fn push_commit_message_history(&self, wt: &str, message: &str) -> StorageResult<()> {
        let trimmed = message.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM commit_message_history WHERE worktree_id = ?1 AND message = ?2",
            params![wt, trimmed],
        )?;
        tx.execute(
            "INSERT INTO commit_message_history (worktree_id, message, created_at) VALUES (?1, ?2, ?3)",
            params![wt, trimmed, Utc::now().timestamp()],
        )?;
        tx.execute("DELETE FROM commit_message_history WHERE worktree_id = ?1 AND id NOT IN (SELECT id FROM commit_message_history WHERE worktree_id = ?1 ORDER BY id DESC LIMIT 20)", params![wt])?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_commit_message_history(&self, wt: &str, limit: usize) -> StorageResult<Vec<CommitMessageHistoryEntry>> {
        query_vec(
            &self.lock_conn(),
            "SELECT id, worktree_id, message, created_at FROM commit_message_history WHERE worktree_id = ?1 ORDER BY id DESC LIMIT ?2",
            params![wt, limit.clamp(1, 20) as i64],
            |r| {
                Ok(CommitMessageHistoryEntry {
                    id: r.get(0)?,
                    worktree_id: r.get(1)?,
                    message: r.get(2)?,
                    created_at: r.get(3)?,
                })
            },
        )
    }

    pub fn relocate_repository(&self, old_wt: &str, new_wt: &str, new_repo: &str, new_path: &str, new_name: &str) -> StorageResult<()> {
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE repositories SET worktree_id = ?2, repo_id = ?3, path = ?4, display_name = ?5, updated_at = ?6 WHERE worktree_id = ?1",
            params![old_wt, new_wt, new_repo, new_path, new_name, Utc::now().timestamp()],
        )?;
        if old_wt != new_wt {
            for tbl in ["view_states", "drafts", "commit_message_history", "shelves", "changelists"] {
                tx.execute(
                    &format!("UPDATE {tbl} SET worktree_id = ?2 WHERE worktree_id = ?1"),
                    params![old_wt, new_wt],
                )?;
            }
            for tbl in ["recovery_records", "operation_logs"] {
                tx.execute(
                    &format!("UPDATE {tbl} SET worktree_id = ?2, repo_id = ?3 WHERE worktree_id = ?1"),
                    params![old_wt, new_wt, new_repo],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn create_shelf(
        &self,
        wt: &str,
        name: &str,
        patch: &str,
        untracked: &[ShelvedUntrackedFile],
        paths: &[String],
    ) -> StorageResult<ShelfEntry> {
        self.create_layered_shelf(wt, name, patch, None, untracked, paths)
    }

    pub fn create_layered_shelf(
        &self,
        wt: &str,
        name: &str,
        patch: &str,
        index_patch: Option<&str>,
        untracked: &[ShelvedUntrackedFile],
        paths: &[String],
    ) -> StorageResult<ShelfEntry> {
        let (id, now) = (uuid::Uuid::new_v4().to_string(), Utc::now().timestamp());
        self.exec_cached(
            "INSERT INTO shelves (id, worktree_id, name, patch_text, untracked_json, file_paths_json, created_at, index_patch) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, wt, name, patch, serde_json::to_string(untracked)?, serde_json::to_string(paths)?, now,index_patch],
        )?;
        Ok(ShelfEntry {
            index_patch: index_patch.map(str::to_string),
            id,
            worktree_id: wt.into(),
            name: name.into(),
            patch_text: patch.into(),
            untracked_files: untracked.to_vec(),
            file_paths: paths.to_vec(),
            created_at: now,
        })
    }

    pub fn list_shelves(&self, wt: &str) -> StorageResult<Vec<ShelfSummary>> {
        query_vec(
            &self.lock_conn(),
            "SELECT id, worktree_id, name, file_paths_json, created_at FROM shelves WHERE worktree_id = ?1 ORDER BY created_at DESC",
            params![wt],
            |r| {
                let raw: String = r.get(3)?;
                Ok(ShelfSummary {
                    id: r.get(0)?,
                    worktree_id: r.get(1)?,
                    name: r.get(2)?,
                    file_paths: serde_json::from_str(&raw).unwrap_or_default(),
                    created_at: r.get(4)?,
                })
            },
        )
    }

    pub fn get_shelf(&self, wt: &str, id: &str) -> StorageResult<Option<ShelfEntry>> {
        query_opt(&self.lock_conn(), "SELECT id, worktree_id, name, patch_text, untracked_json, file_paths_json, created_at,index_patch FROM shelves WHERE id = ?1 AND worktree_id = ?2", params![id, wt], |r| {
            let (u, p): (String, String) = (r.get(4)?, r.get(5)?);
            Ok(ShelfEntry { index_patch:r.get(7)?, id: r.get(0)?, worktree_id: r.get(1)?, name: r.get(2)?, patch_text: r.get(3)?, untracked_files: serde_json::from_str(&u).unwrap_or_default(), file_paths: serde_json::from_str(&p).unwrap_or_default(), created_at: r.get(6)? })
        })
    }

    pub fn delete_shelf(&self, wt: &str, id: &str) -> StorageResult<()> {
        self.exec_cached("DELETE FROM shelves WHERE id = ?1 AND worktree_id = ?2", params![id, wt])
    }
    pub fn rename_shelf(&self, wt: &str, id: &str, new_name: &str) -> StorageResult<()> {
        let clean = new_name.trim();
        if !clean.is_empty() {
            self.exec_cached(
                "UPDATE shelves SET name = ?3 WHERE id = ?1 AND worktree_id = ?2",
                params![id, wt, clean],
            )?;
        }
        Ok(())
    }

    pub fn list_changelists(&self, wt: &str) -> StorageResult<Vec<ChangelistRecord>> {
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;
        ensure_default_changelist_tx(&tx, wt, Utc::now().timestamp())?;
        let list = query_changelists_on(&tx, wt)?;
        tx.commit()?;
        Ok(list)
    }

    pub fn create_changelist(&self, wt: &str, name: &str) -> StorageResult<ChangelistRecord> {
        let (id, now, clean) = (uuid::Uuid::new_v4().to_string(), Utc::now().timestamp(), name.trim().to_string());
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;
        ensure_default_changelist_tx(&tx, wt, now)?;
        tx.execute(
            "INSERT INTO changelists (id, worktree_id, name, is_default, files_json, updated_at) VALUES (?1, ?2, ?3, 0, '[]', ?4)",
            params![id, wt, clean, now],
        )?;
        tx.commit()?;
        Ok(ChangelistRecord {
            id,
            worktree_id: wt.into(),
            name: clean,
            is_default: false,
            files: Vec::new(),
            updated_at: now,
        })
    }

    pub fn rename_changelist(&self, wt: &str, id: &str, new_name: &str) -> StorageResult<()> {
        let clean = new_name.trim();
        if !clean.is_empty() {
            self.exec_cached(
                "UPDATE changelists SET name = ?3, updated_at = ?4 WHERE id = ?1 AND worktree_id = ?2",
                params![id, wt, clean, Utc::now().timestamp()],
            )?;
        }
        Ok(())
    }

    pub fn set_default_changelist(&self, wt: &str, id: &str) -> StorageResult<()> {
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM changelists WHERE id = ?1 AND worktree_id = ?2)",
            params![id, wt],
            |r| r.get::<_, i64>(0).map(|v| v != 0),
        )?;
        if exists {
            tx.execute(
                "UPDATE changelists SET is_default = CASE WHEN id = ?2 THEN 1 ELSE 0 END, updated_at = ?3 WHERE worktree_id = ?1",
                params![wt, id, Utc::now().timestamp()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_changelist(&self, wt: &str, id: &str) -> StorageResult<()> {
        self.exec_cached(
            "DELETE FROM changelists WHERE id = ?1 AND worktree_id = ?2 AND is_default = 0",
            params![id, wt],
        )
    }

    pub fn assign_paths_to_changelist(&self, wt: &str, target_id: &str, paths: &[String]) -> StorageResult<()> {
        let now = Utc::now().timestamp();
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;
        ensure_default_changelist_tx(&tx, wt, now)?;
        let list = query_changelists_on(&tx, wt)?;
        if !list.iter().any(|c| c.id == target_id) {
            tx.commit()?;
            return Ok(());
        }
        for cl in list {
            let mut next: Vec<String> = cl.files.into_iter().filter(|f| !paths.iter().any(|p| p == f)).collect();
            if cl.id == target_id {
                for p in paths {
                    if !next.iter().any(|e| e == p) {
                        next.push(p.clone());
                    }
                }
            }
            tx.execute(
                "UPDATE changelists SET files_json = ?3, updated_at = ?4 WHERE id = ?1 AND worktree_id = ?2",
                params![cl.id, wt, serde_json::to_string(&next)?, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn load_settings(&self) -> StorageResult<AppSettings> {
        let raw: Option<String> = query_opt(
            &self.lock_conn(),
            "SELECT value_json FROM app_settings WHERE key = 'settings'",
            [],
            |r| r.get(0),
        )?;
        Ok(match raw {
            Some(s) => serde_json::from_str(&s)?,
            None => AppSettings::default(),
        })
    }

    pub fn save_settings(&self, settings: &AppSettings) -> StorageResult<()> {
        self.exec_cached("INSERT INTO app_settings (key, value_json) VALUES ('settings', ?1) ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json", params![serde_json::to_string(settings)?])
    }

    pub fn list_account_profiles(&self) -> StorageResult<Vec<AccountProfileRecord>> {
        query_vec(
            &self.lock_conn(),
            "SELECT id, label, protocol, host, username, path_scope, auth_kind, stored_in_os_manager, stored_in_vault, created_at, updated_at FROM account_profiles ORDER BY updated_at DESC, label ASC",
            [],
            |r| {
                Ok(AccountProfileRecord {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    protocol: r.get(2)?,
                    host: r.get(3)?,
                    username: r.get(4)?,
                    path_scope: r.get(5)?,
                    auth_kind: r.get(6)?,
                    stored_in_os_manager: r.get::<_, i64>(7)? != 0,
                    stored_in_vault: r.get::<_, i64>(8)? != 0,
                    created_at: r.get(9)?,
                    updated_at: r.get(10)?,
                })
            },
        )
    }

    pub fn get_account_profile(&self, id: &str) -> StorageResult<Option<AccountProfileRecord>> {
        query_opt(
            &self.lock_conn(),
            "SELECT id, label, protocol, host, username, path_scope, auth_kind, stored_in_os_manager, stored_in_vault, created_at, updated_at FROM account_profiles WHERE id = ?1",
            params![id],
            |r| {
                Ok(AccountProfileRecord {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    protocol: r.get(2)?,
                    host: r.get(3)?,
                    username: r.get(4)?,
                    path_scope: r.get(5)?,
                    auth_kind: r.get(6)?,
                    stored_in_os_manager: r.get::<_, i64>(7)? != 0,
                    stored_in_vault: r.get::<_, i64>(8)? != 0,
                    created_at: r.get(9)?,
                    updated_at: r.get(10)?,
                })
            },
        )
    }

    pub fn upsert_account_profile(&self, rec: &AccountProfileRecord) -> StorageResult<()> {
        self.exec_cached(
            "INSERT INTO account_profiles (id, label, protocol, host, username, path_scope, auth_kind, stored_in_os_manager, stored_in_vault, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
               label = excluded.label,
               protocol = excluded.protocol,
               host = excluded.host,
               username = excluded.username,
               path_scope = excluded.path_scope,
               auth_kind = excluded.auth_kind,
               stored_in_os_manager = excluded.stored_in_os_manager,
               stored_in_vault = excluded.stored_in_vault,
               updated_at = excluded.updated_at",
            params![
                rec.id,
                rec.label,
                rec.protocol,
                rec.host,
                rec.username,
                rec.path_scope,
                rec.auth_kind,
                i64::from(rec.stored_in_os_manager),
                i64::from(rec.stored_in_vault),
                rec.created_at,
                rec.updated_at,
            ],
        )
    }

    pub fn clear_all_vault_flags(&self) -> StorageResult<()> {
        self.exec_cached(
            "UPDATE account_profiles SET stored_in_vault = 0, updated_at = ?1 WHERE stored_in_vault != 0",
            params![Utc::now().timestamp()],
        )
    }

    pub fn delete_account_profile(&self, id: &str) -> StorageResult<()> {
        self.exec_cached("DELETE FROM account_profiles WHERE id = ?1", params![id])
    }

    pub fn get_repo_account_binding(&self, wt: &str) -> StorageResult<Option<String>> {
        query_opt(
            &self.lock_conn(),
            "SELECT account_id FROM repo_account_bindings WHERE worktree_id = ?1",
            params![wt],
            |r| r.get(0),
        )
    }

    pub fn list_repo_account_bindings(&self) -> StorageResult<Vec<RepoAccountBindingRecord>> {
        query_vec(
            &self.lock_conn(),
            "SELECT worktree_id, account_id, updated_at FROM repo_account_bindings ORDER BY updated_at DESC",
            [],
            |r| {
                Ok(RepoAccountBindingRecord {
                    worktree_id: r.get(0)?,
                    account_id: r.get(1)?,
                    updated_at: r.get(2)?,
                })
            },
        )
    }

    pub fn set_repo_account_binding(&self, wt: &str, account_id: Option<&str>) -> StorageResult<()> {
        match account_id {
            Some(aid) => self.exec_cached(
                "INSERT INTO repo_account_bindings (worktree_id, account_id, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(worktree_id) DO UPDATE SET account_id = excluded.account_id, updated_at = excluded.updated_at",
                params![wt, aid, Utc::now().timestamp()],
            ),
            None => self.exec_cached("DELETE FROM repo_account_bindings WHERE worktree_id = ?1", params![wt]),
        }
    }
}

pub fn snapshot_from_status(
    status: &RepoStatus,
    last_commit_oid: Option<String>,
    last_commit_subject: Option<String>,
    last_commit_time: Option<i64>,
) -> RepoSnapshot {
    RepoSnapshot {
        branch_head: status.branch_head.clone(),
        detached: status.detached,
        unborn: status.unborn,
        upstream: status.upstream.clone(),
        ahead: status.ahead,
        behind: status.behind,
        changed_count: status
            .entries
            .iter()
            .filter(|e| !e.is_untracked && !e.is_conflict && !e.is_ignored)
            .count(),
        untracked_count: status.entries.iter().filter(|e| e.is_untracked).count(),
        conflict_count: status.entries.iter().filter(|e| e.is_conflict).count(),
        last_commit_oid,
        last_commit_subject,
        last_commit_time,
        ongoing_op: status.ongoing_op.as_label().into(),
        available: true,
        unavailable_reason: None,
        snapshot_truncated: false,
    }
}

fn recovery_status_str(s: RecoveryStatus) -> &'static str {
    match s {
        RecoveryStatus::PendingCommit => "pending_commit",
        RecoveryStatus::CommittedPendingIndexSync => "committed_pending_index_sync",
        RecoveryStatus::HookRewroteTree => "hook_rewrote_tree",
        RecoveryStatus::ExternalIndexChanged => "external_index_changed",
        RecoveryStatus::Completed => "completed",
    }
}

fn migrate(conn: &Connection) -> StorageResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS repositories (worktree_id TEXT PRIMARY KEY, repo_id TEXT NOT NULL, path TEXT NOT NULL UNIQUE, display_name TEXT NOT NULL, trusted INTEGER NOT NULL DEFAULT 0, is_favorite INTEGER NOT NULL DEFAULT 0, watch_live INTEGER NOT NULL DEFAULT 0, last_checked_at INTEGER, snapshot_json TEXT, updated_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS view_states (worktree_id TEXT PRIMARY KEY, state_json TEXT NOT NULL, updated_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS drafts (worktree_id TEXT NOT NULL, branch_name TEXT NOT NULL, message TEXT NOT NULL, amend INTEGER NOT NULL DEFAULT 0, updated_at INTEGER NOT NULL, PRIMARY KEY (worktree_id, branch_name));
         CREATE TABLE IF NOT EXISTS recovery_records (id TEXT PRIMARY KEY, repo_id TEXT NOT NULL, worktree_id TEXT NOT NULL, record_json TEXT NOT NULL, status TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS operation_logs (id INTEGER PRIMARY KEY AUTOINCREMENT, repo_id TEXT NOT NULL, worktree_id TEXT NOT NULL, action TEXT NOT NULL, status TEXT NOT NULL, summary TEXT NOT NULL, created_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS commit_message_history (id INTEGER PRIMARY KEY AUTOINCREMENT, worktree_id TEXT NOT NULL, message TEXT NOT NULL, created_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS shelves (id TEXT PRIMARY KEY, worktree_id TEXT NOT NULL, name TEXT NOT NULL, patch_text TEXT NOT NULL, untracked_json TEXT NOT NULL, file_paths_json TEXT NOT NULL, created_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS changelists (id TEXT PRIMARY KEY, worktree_id TEXT NOT NULL, name TEXT NOT NULL, is_default INTEGER NOT NULL DEFAULT 0, files_json TEXT NOT NULL, updated_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS app_settings (key TEXT PRIMARY KEY, value_json TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS account_profiles (id TEXT PRIMARY KEY, label TEXT NOT NULL, protocol TEXT NOT NULL DEFAULT 'https', host TEXT NOT NULL, username TEXT NOT NULL, path_scope TEXT, auth_kind TEXT NOT NULL DEFAULT 'fine_grained_pat', stored_in_os_manager INTEGER NOT NULL DEFAULT 0, stored_in_vault INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS repo_account_bindings (worktree_id TEXT PRIMARY KEY, account_id TEXT NOT NULL, updated_at INTEGER NOT NULL, FOREIGN KEY (worktree_id) REFERENCES repositories(worktree_id) ON DELETE CASCADE ON UPDATE CASCADE, FOREIGN KEY (account_id) REFERENCES account_profiles(id) ON DELETE CASCADE);
         CREATE INDEX IF NOT EXISTS idx_recovery_wt_status ON recovery_records(worktree_id, status);
         CREATE INDEX IF NOT EXISTS idx_oplogs_wt_id ON operation_logs(worktree_id, id DESC);
         CREATE INDEX IF NOT EXISTS idx_msg_hist_wt_id ON commit_message_history(worktree_id, id DESC);
         CREATE INDEX IF NOT EXISTS idx_shelves_wt_ts ON shelves(worktree_id, created_at DESC);
         CREATE INDEX IF NOT EXISTS idx_changelists_wt ON changelists(worktree_id);",
    )?;
    let has_index_patch = query_vec(conn, "PRAGMA table_info(shelves)", [], |r| r.get::<_, String>(1))?
        .iter()
        .any(|col| col == "index_patch");
    if !has_index_patch {
        conn.execute("ALTER TABLE shelves ADD COLUMN index_patch TEXT", [])?;
    }
    let has_stored_in_vault = query_vec(conn, "PRAGMA table_info(account_profiles)", [], |r| r.get::<_, String>(1))?
        .iter()
        .any(|col| col == "stored_in_vault");
    if !has_stored_in_vault {
        conn.execute(
            "ALTER TABLE account_profiles ADD COLUMN stored_in_vault INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
