//! User-approved persistent memory.
//!
//! Memories are ONLY written when the user explicitly approves them. The agent
//! may *propose* a memory (e.g. "remember that I prefer dark mode"), but
//! nothing persists without consent. Secrets are never stored.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use chrono::Utc;
use opendive_common::{AppError, Result};
use parking_lot::RwLock;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryEntry {
    pub id: String,
    pub content: String,
    pub category: String,
    pub created_at: String,
    pub source_task: Option<String>,
    pub approved: bool,
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS memories (
    id TEXT PRIMARY KEY,
    content TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'general',
    created_at TEXT NOT NULL,
    source_task TEXT,
    approved INTEGER NOT NULL DEFAULT 0
);
"#;

/// Memory store. Uses its own SQLite db file `memory.db` next to history.
#[derive(Clone)]
pub struct MemoryStore {
    conn: Arc<Mutex<Connection>>,
    /// Pending proposals awaiting user approval.
    pending: Arc<RwLock<Vec<MemoryEntry>>>,
}

impl MemoryStore {
    pub fn open_default() -> Result<Self> {
        let dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("opendive");
        std::fs::create_dir_all(&dir)
            .map_err(|e| AppError::Storage(format!("create data dir: {e}")))?;
        Self::open(dir.join("memory.db"))
    }

    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            pending: Arc::new(RwLock::new(Vec::new())),
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            pending: Arc::new(RwLock::new(Vec::new())),
        })
    }

    /// Propose a memory. Does NOT persist — goes to pending for user approval.
    pub fn propose(&self, content: &str, category: &str, source_task: Option<&str>) -> MemoryEntry {
        let entry = MemoryEntry {
            id: Uuid::new_v4().to_string(),
            content: opendive_history::redact_secrets(content),
            category: category.to_string(),
            created_at: Utc::now().to_rfc3339(),
            source_task: source_task.map(|s| s.to_string()),
            approved: false,
        };
        self.pending.write().push(entry.clone());
        entry
    }

    /// Approve a pending memory → persisted.
    pub fn approve(&self, id: &str) -> Result<bool> {
        let mut pending = self.pending.write();
        let pos = pending.iter().position(|m| m.id == id);
        let Some(pos) = pos else { return Ok(false) };
        let mut entry = pending.remove(pos);
        entry.approved = true;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO memories (id, content, category, created_at, source_task, approved)
             VALUES (?1,?2,?3,?4,?5,1)",
            params![
                entry.id,
                entry.content,
                entry.category,
                entry.created_at,
                entry.source_task
            ],
        )?;
        Ok(true)
    }

    /// Reject a pending memory.
    pub fn reject(&self, id: &str) -> bool {
        let mut pending = self.pending.write();
        if let Some(pos) = pending.iter().position(|m| m.id == id) {
            pending.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn pending(&self) -> Vec<MemoryEntry> {
        self.pending.read().clone()
    }

    /// All approved memories.
    pub fn list(&self) -> Result<Vec<MemoryEntry>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, content, category, created_at, source_task, approved
             FROM memories WHERE approved = 1 ORDER BY created_at DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(MemoryEntry {
                    id: r.get(0)?,
                    content: r.get(1)?,
                    category: r.get(2)?,
                    created_at: r.get(3)?,
                    source_task: r.get(4)?,
                    approved: r.get::<_, i64>(5)? == 1,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Memories formatted for injection into the agent's system prompt.
    pub fn prompt_context(&self) -> String {
        match self.list() {
            Ok(memories) if !memories.is_empty() => {
                let mut s = String::from("User-approved memories:\n");
                for m in memories.iter().take(20) {
                    s.push_str(&format!("- [{}] {}\n", m.category, m.content));
                }
                s
            }
            _ => String::new(),
        }
    }

    pub fn delete(&self, id: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let n = conn.execute("DELETE FROM memories WHERE id = ?1", params![id])?;
        Ok(n > 0)
    }

    pub fn clear(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch("DELETE FROM memories;")?;
        self.pending.write().clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn propose_then_approve() {
        let store = MemoryStore::open_in_memory().unwrap();
        let m = store.propose("User prefers dark mode", "ui", None);
        assert_eq!(store.pending().len(), 1);
        assert!(store.list().unwrap().is_empty());
        assert!(store.approve(&m.id).unwrap());
        assert_eq!(store.list().unwrap().len(), 1);
        assert!(store.pending().is_empty());
    }

    #[test]
    fn reject_drops_pending() {
        let store = MemoryStore::open_in_memory().unwrap();
        let m = store.propose("forget me", "general", None);
        assert!(store.reject(&m.id));
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn secrets_redacted_in_memory() {
        let store = MemoryStore::open_in_memory().unwrap();
        let m = store.propose("my password is hunter2", "creds", None);
        assert!(m.content.contains("redacted"));
    }
}
