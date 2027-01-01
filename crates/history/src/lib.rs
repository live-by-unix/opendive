//! Persistent task history backed by SQLite.
//!
//! Stored at `~/.local/share/opendive/opendive.db` (platform-appropriate via
//! `dirs`). Never stores API keys, passwords, or credential input.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use opendive_common::{HistoryEntry, Result, TaskSummary};
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS tasks (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    instruction TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL,
    finished_at TEXT,
    checkpoint TEXT
);
CREATE TABLE IF NOT EXISTS actions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    action_label TEXT NOT NULL,
    result TEXT NOT NULL,
    timestamp TEXT NOT NULL,
    approval TEXT
);
CREATE TABLE IF NOT EXISTS messages (
    id TEXT PRIMARY KEY,
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    content TEXT NOT NULL,
    timestamp TEXT NOT NULL,
    ephemeral INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS audit (
    id TEXT PRIMARY KEY,
    task_id TEXT,
    timestamp TEXT NOT NULL,
    action_label TEXT NOT NULL,
    decision TEXT NOT NULL,
    reason TEXT NOT NULL,
    resolution TEXT
);
CREATE INDEX IF NOT EXISTS idx_actions_task ON actions(task_id);
CREATE INDEX IF NOT EXISTS idx_messages_task ON messages(task_id);
CREATE INDEX IF NOT EXISTS idx_audit_time ON audit(timestamp);
"#;

/// Redact obvious secrets from text before persistence.
pub fn redact_secrets(text: &str) -> String {
    // Conservative redaction: never persist anything that looks like a
    // password assignment or a long key-like token.
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let lower_markers = ["password", "passwd", "api_key", "apikey", "secret", "token"];
    let lower = text.to_lowercase();
    if lower_markers.iter().any(|m| lower.contains(m)) {
        return "[redacted: possible credential content]".into();
    }
    // Redact long base64-ish tokens (>40 chars, no spaces).
    let mut token = String::new();
    for c in chars.by_ref() {
        if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' || c == '=' {
            token.push(c);
        } else {
            if token.len() >= 40 && token.chars().any(|ch| ch.is_ascii_digit()) {
                out.push_str("[redacted]");
            } else {
                out.push_str(&token);
            }
            out.push(c);
            token.clear();
        }
    }
    if token.len() >= 40 && token.chars().any(|ch| ch.is_ascii_digit()) {
        out.push_str("[redacted]");
    } else {
        out.push_str(&token);
    }
    out
}

#[derive(Clone)]
pub struct HistoryStore {
    conn: Arc<Mutex<Connection>>,
}

impl HistoryStore {
    /// Open (or create) the database at the default app data location.
    pub fn open_default() -> Result<Self> {
        let dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("opendive");
        std::fs::create_dir_all(&dir)
            .map_err(|e| opendive_common::AppError::Storage(format!("create data dir: {e}")))?;
        Self::open(dir.join("opendive.db"))
    }

    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        // Enable foreign keys for cascade deletes.
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// In-memory store for tests.
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn create_task(&self, title: &str, instruction: &str) -> Result<String> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO tasks (id, title, instruction, status, created_at) VALUES (?1,?2,?3,'running',?4)",
            params![id, redact_secrets(title), redact_secrets(instruction), now],
        )?;
        Ok(id)
    }

    pub fn finish_task(&self, task_id: &str, status: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE tasks SET status = ?1, finished_at = ?2 WHERE id = ?3",
            params![status, Utc::now().to_rfc3339(), task_id],
        )?;
        Ok(())
    }

    pub fn save_checkpoint(&self, task_id: &str, checkpoint: &serde_json::Value) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE tasks SET checkpoint = ?1 WHERE id = ?2",
            params![checkpoint.to_string(), task_id],
        )?;
        Ok(())
    }

    pub fn load_checkpoint(&self, task_id: &str) -> Result<Option<serde_json::Value>> {
        let conn = self.conn.lock().unwrap();
        let raw: Option<String> = conn
            .query_row(
                "SELECT checkpoint FROM tasks WHERE id = ?1",
                params![task_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
    }

    /// Append an action entry. Returns the row id.
    pub fn record_action(
        &self,
        task_id: &str,
        seq: u32,
        action_label: &str,
        result: &str,
        approval: Option<&str>,
    ) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO actions (task_id, seq, action_label, result, timestamp, approval)
             VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                task_id,
                seq as i64,
                redact_secrets(action_label),
                redact_secrets(result),
                Utc::now().to_rfc3339(),
                approval.map(redact_secrets)
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn record_message(
        &self,
        task_id: &str,
        role: &str,
        content: &str,
        ephemeral: bool,
    ) -> Result<String> {
        let id = Uuid::new_v4().to_string();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO messages (id, task_id, role, content, timestamp, ephemeral)
             VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                id,
                task_id,
                role,
                if ephemeral {
                    content.to_string()
                } else {
                    redact_secrets(content)
                },
                Utc::now().to_rfc3339(),
                ephemeral as i64
            ],
        )?;
        Ok(id)
    }

    pub fn record_audit(
        &self,
        task_id: Option<&str>,
        action_label: &str,
        decision: &str,
        reason: &str,
        resolution: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO audit (id, task_id, timestamp, action_label, decision, reason, resolution)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                Uuid::new_v4().to_string(),
                task_id,
                Utc::now().to_rfc3339(),
                redact_secrets(action_label),
                decision,
                redact_secrets(reason),
                resolution.map(redact_secrets)
            ],
        )?;
        Ok(())
    }

    /// List tasks, most recent first. Optional status filter.
    pub fn list_tasks(&self, status_filter: Option<&str>, limit: u32) -> Result<Vec<TaskSummary>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = if status_filter.is_some() {
            conn.prepare(
                "SELECT t.id, t.title, t.status, t.created_at, t.finished_at,
                        (SELECT COUNT(*) FROM actions a WHERE a.task_id = t.id) AS n
                 FROM tasks t WHERE t.status = ?1
                 ORDER BY t.created_at DESC LIMIT ?2",
            )?
        } else {
            conn.prepare(
                "SELECT t.id, t.title, t.status, t.created_at, t.finished_at,
                        (SELECT COUNT(*) FROM actions a WHERE a.task_id = t.id) AS n
                 FROM tasks t ORDER BY t.created_at DESC LIMIT ?1",
            )?
        };
        let rows: Vec<TaskSummary> = if let Some(s) = status_filter {
            stmt.query_map(params![s, limit as i64], |r| {
                Ok(TaskSummary {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    status: r.get(2)?,
                    created_at: r.get(3)?,
                    finished_at: r.get(4)?,
                    action_count: r.get::<_, i64>(5)? as u32,
                })
            })?
            .collect::<rusqlite::Result<_>>()?
        } else {
            stmt.query_map(params![limit as i64], |r| {
                Ok(TaskSummary {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    status: r.get(2)?,
                    created_at: r.get(3)?,
                    finished_at: r.get(4)?,
                    action_count: r.get::<_, i64>(5)? as u32,
                })
            })?
            .collect::<rusqlite::Result<_>>()?
        };
        Ok(rows)
    }

    /// Full action history for one task.
    pub fn task_actions(&self, task_id: &str) -> Result<Vec<HistoryEntry>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, task_id, seq, action_label, result, timestamp, approval
             FROM actions WHERE task_id = ?1 ORDER BY seq",
        )?;
        let rows = stmt
            .query_map(params![task_id], |r| {
                Ok(HistoryEntry {
                    id: r.get(0)?,
                    task_id: r.get(1)?,
                    seq: r.get::<_, i64>(2)? as u32,
                    action_label: r.get(3)?,
                    result: r.get(4)?,
                    timestamp: r.get(5)?,
                    approval: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Search tasks by title/instruction substring.
    pub fn search_tasks(&self, query: &str, limit: u32) -> Result<Vec<TaskSummary>> {
        let conn = self.conn.lock().unwrap();
        let pattern = format!("%{}%", query.replace('%', ""));
        let mut stmt = conn.prepare(
            "SELECT t.id, t.title, t.status, t.created_at, t.finished_at,
                    (SELECT COUNT(*) FROM actions a WHERE a.task_id = t.id) AS n
             FROM tasks t WHERE t.title LIKE ?1 OR t.instruction LIKE ?1
             ORDER BY t.created_at DESC LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![pattern, limit as i64], |r| {
                Ok(TaskSummary {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    status: r.get(2)?,
                    created_at: r.get(3)?,
                    finished_at: r.get(4)?,
                    action_count: r.get::<_, i64>(5)? as u32,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Resume candidates: tasks left in 'running' state (crashed/interrupted).
    pub fn recoverable_tasks(&self) -> Result<Vec<TaskSummary>> {
        self.list_tasks(Some("running"), 50)
    }

    pub fn delete_task(&self, task_id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM tasks WHERE id = ?1", params![task_id])?;
        Ok(())
    }

    pub fn clear_history(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            "DELETE FROM actions; DELETE FROM messages; DELETE FROM audit; DELETE FROM tasks;",
        )?;
        Ok(())
    }

    /// Export all audit entries for review.
    pub fn audit_entries(&self, limit: u32) -> Result<Vec<(String, String, String, String)>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT timestamp, action_label, decision, reason FROM audit ORDER BY timestamp DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_lifecycle_and_checkpoint() {
        let h = HistoryStore::open_in_memory().unwrap();
        let id = h.create_task("Test task", "do the thing").unwrap();
        h.save_checkpoint(&id, &serde_json::json!({"step": 3}))
            .unwrap();
        let cp = h.load_checkpoint(&id).unwrap().unwrap();
        assert_eq!(cp["step"], 3);
        h.record_action(&id, 0, "click", "ok", None).unwrap();
        h.record_message(&id, "user", "hello", false).unwrap();
        h.finish_task(&id, "completed").unwrap();
        let tasks = h.list_tasks(None, 10).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].status, "completed");
        let actions = h.task_actions(&id).unwrap();
        assert_eq!(actions.len(), 1);
    }

    #[test]
    fn secrets_are_redacted() {
        let h = HistoryStore::open_in_memory().unwrap();
        let _id = h
            .create_task("login password=hunter2 api_key=sk-123", "do it")
            .unwrap();
        let tasks = h.list_tasks(None, 10).unwrap();
        assert!(!tasks[0].title.contains("hunter2"));
        assert!(!tasks[0].title.contains("sk-123"));
        assert!(tasks[0].title.contains("redacted"));
    }

    #[test]
    fn search_and_delete() {
        let h = HistoryStore::open_in_memory().unwrap();
        let a = h.create_task("alpha task", "find files").unwrap();
        let b = h.create_task("beta task", "send email").unwrap();
        h.finish_task(&a, "completed").unwrap();
        h.finish_task(&b, "failed").unwrap();
        let found = h.search_tasks("alpha", 10).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, a);
        let failed = h.list_tasks(Some("failed"), 10).unwrap();
        assert_eq!(failed.len(), 1);
        h.delete_task(&b).unwrap();
        assert_eq!(h.list_tasks(None, 10).unwrap().len(), 1);
    }

    #[test]
    fn recoverable_tasks_lists_unfinished() {
        let h = HistoryStore::open_in_memory().unwrap();
        let id = h.create_task("interrupted", "was running").unwrap();
        let rec = h.recoverable_tasks().unwrap();
        assert!(rec.iter().any(|t| t.id == id));
    }
}
