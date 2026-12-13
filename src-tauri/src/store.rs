use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: i64,
    pub conversation_id: String,
    pub role: String,
    pub content: String,
    pub tool_calls: Option<serde_json::Value>,
    pub tool_call_id: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub reactions: String,
    #[serde(default)]
    pub attachments: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TaskSchedule {
    Once { at: String },
    Daily { time: String },
    Weekly { weekday: u8, time: String },
    Interval { minutes: u64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledTask {
    pub id: i64,
    pub title: String,
    pub prompt: String,
    pub schedule: TaskSchedule,
    pub conversation: String,
    pub enabled: bool,
    pub last_run: Option<String>,
    pub next_run: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSummary {
    pub id: String,
    pub title: String,
    pub updated_at: String,
    pub message_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub id: i64,
    pub text: String,
    pub tags: String,
    pub created_at: String,
    pub pinned: bool,
}

pub struct MemoryStore {
    conn: parking_lot::Mutex<Connection>,
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS conversations (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation_id TEXT NOT NULL,
    role TEXT NOT NULL,
    content TEXT NOT NULL,
    tool_calls TEXT,
    tool_call_id TEXT,
    created_at TEXT NOT NULL,
    reactions TEXT NOT NULL DEFAULT '',
    attachments TEXT,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_messages_conv ON messages(conversation_id);
CREATE TABLE IF NOT EXISTS memories (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    text TEXT NOT NULL,
    tags TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS scheduled_tasks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    prompt TEXT NOT NULL,
    schedule TEXT NOT NULL,
    conversation TEXT NOT NULL DEFAULT '',
    enabled INTEGER NOT NULL DEFAULT 1,
    last_run TEXT,
    next_run TEXT,
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS kv (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

impl MemoryStore {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        Self::open_busy_timeout(path, std::time::Duration::from_secs(5))
    }

    pub fn open_busy_timeout(path: &Path, timeout: std::time::Duration) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(timeout)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")?;
        conn.execute_batch(SCHEMA)?;
        migrate(&conn)?;
        Ok(Self {
            conn: parking_lot::Mutex::new(conn),
        })
    }

    pub fn open_in_memory() -> anyhow::Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        migrate(&conn)?;
        Ok(Self {
            conn: parking_lot::Mutex::new(conn),
        })
    }

    pub fn create_conversation(&self, title: &str) -> anyhow::Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        let ts = now();
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO conversations (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
            params![id, title, ts],
        )?;
        Ok(id)
    }

    pub fn ensure_conversation(&self, id: &str, title: &str) -> anyhow::Result<()> {
        let ts = now();
        let conn = self.conn.lock();
        conn.execute(
            "INSERT OR IGNORE INTO conversations (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
            params![id, title, ts],
        )?;
        Ok(())
    }

    pub fn rename_conversation(&self, id: &str, title: &str) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE conversations SET title = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, title, now()],
        )?;
        Ok(())
    }

    pub fn delete_conversation(&self, id: &str) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM messages WHERE conversation_id = ?1", params![id])?;
        conn.execute("DELETE FROM conversations WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_conversations(&self) -> anyhow::Result<Vec<ConversationSummary>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT c.id, c.title, c.updated_at,
                (SELECT COUNT(*) FROM messages m WHERE m.conversation_id = c.id)
             FROM conversations c ORDER BY c.updated_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(ConversationSummary {
                id: r.get(0)?,
                title: r.get(1)?,
                updated_at: r.get(2)?,
                message_count: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn load_messages(&self, conversation_id: &str) -> anyhow::Result<Vec<Message>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, conversation_id, role, content, tool_calls, tool_call_id, created_at, reactions, attachments
             FROM messages WHERE conversation_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![conversation_id], |r| {
            let tool_calls: Option<String> = r.get(4)?;
            Ok(Message {
                id: r.get(0)?,
                conversation_id: r.get(1)?,
                role: r.get(2)?,
                content: r.get(3)?,
                tool_calls: tool_calls.and_then(|s| serde_json::from_str(&s).ok()),
                tool_call_id: r.get(5)?,
                created_at: r.get(6)?,
                reactions: r.get(7)?,
                attachments: r
                    .get::<_, Option<String>>(8)?
                    .and_then(|s| serde_json::from_str(&s).ok()),
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn get_message(&self, id: i64) -> anyhow::Result<Option<Message>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, conversation_id, role, content, tool_calls, tool_call_id, created_at, reactions, attachments
             FROM messages WHERE id = ?1",
        )?;
        let msg = stmt
            .query_row(params![id], |r| {
                let tool_calls: Option<String> = r.get(4)?;
                Ok(Message {
                    id: r.get(0)?,
                    conversation_id: r.get(1)?,
                    role: r.get(2)?,
                    content: r.get(3)?,
                    tool_calls: tool_calls.and_then(|s| serde_json::from_str(&s).ok()),
                    tool_call_id: r.get(5)?,
                    created_at: r.get(6)?,
                    reactions: r.get(7)?,
                    attachments: r
                        .get::<_, Option<String>>(8)?
                        .and_then(|s| serde_json::from_str(&s).ok()),
                })
            })
            .optional()?;
        Ok(msg)
    }

    pub fn update_message(&self, id: i64, content: &str) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE messages SET content = ?2 WHERE id = ?1",
            params![id, content],
        )?;
        Ok(())
    }

    pub fn delete_messages_after(&self, conversation_id: &str, id: i64) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM messages WHERE conversation_id = ?1 AND id > ?2",
            params![conversation_id, id],
        )?;
        Ok(())
    }

    pub fn set_reaction(&self, id: i64, reactions: &str) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE messages SET reactions = ?2 WHERE id = ?1",
            params![id, reactions],
        )?;
        Ok(())
    }

    pub fn last_user_message(&self, conversation_id: &str) -> anyhow::Result<Option<Message>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, conversation_id, role, content, tool_calls, tool_call_id, created_at, reactions, attachments
             FROM messages WHERE conversation_id = ?1 AND role = 'user' ORDER BY id DESC LIMIT 1",
        )?;
        let msg = stmt
            .query_row(params![conversation_id], |r| {
                let tool_calls: Option<String> = r.get(4)?;
                Ok(Message {
                    id: r.get(0)?,
                    conversation_id: r.get(1)?,
                    role: r.get(2)?,
                    content: r.get(3)?,
                    tool_calls: tool_calls.and_then(|s| serde_json::from_str(&s).ok()),
                    tool_call_id: r.get(5)?,
                    created_at: r.get(6)?,
                    reactions: r.get(7)?,
                    attachments: r
                        .get::<_, Option<String>>(8)?
                        .and_then(|s| serde_json::from_str(&s).ok()),
                })
            })
            .optional()?;
        Ok(msg)
    }

    pub fn create_task(
        &self,
        title: &str,
        prompt: &str,
        schedule: &TaskSchedule,
        conversation: &str,
        next_run: Option<&str>,
    ) -> anyhow::Result<i64> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO scheduled_tasks (title, prompt, schedule, conversation, enabled, next_run, created_at)
             VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6)",
            params![
                title,
                prompt,
                serde_json::to_string(schedule)?,
                conversation,
                next_run,
                now()
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_tasks(&self) -> anyhow::Result<Vec<ScheduledTask>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, title, prompt, schedule, conversation, enabled, last_run, next_run, created_at
             FROM scheduled_tasks ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let schedule: String = r.get(3)?;
            Ok(ScheduledTask {
                id: r.get(0)?,
                title: r.get(1)?,
                prompt: r.get(2)?,
                schedule: serde_json::from_str(&schedule).unwrap_or(TaskSchedule::Daily {
                    time: "09:00".into(),
                }),
                conversation: r.get(4)?,
                enabled: r.get::<_, i64>(5)? != 0,
                last_run: r.get(6)?,
                next_run: r.get(7)?,
                created_at: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Clear a task's thread link (used when its conversation is deleted).
    pub fn detach_task(&self, id: i64) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE scheduled_tasks SET conversation = '' WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    pub fn delete_task(&self, id: i64) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM scheduled_tasks WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn set_task_enabled(&self, id: i64, enabled: bool, next_run: Option<&str>) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE scheduled_tasks SET enabled = ?2, next_run = ?3 WHERE id = ?1",
            params![id, enabled as i64, next_run],
        )?;
        Ok(())
    }

    pub fn update_task_run(
        &self,
        id: i64,
        last_run: &str,
        next_run: Option<&str>,
    ) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE scheduled_tasks SET last_run = ?2, next_run = ?3 WHERE id = ?1",
            params![id, last_run, next_run],
        )?;
        Ok(())
    }

    /// Tasks whose next_run is due at or before `now` (RFC3339).
    pub fn due_tasks(&self, now: &str) -> anyhow::Result<Vec<ScheduledTask>> {
        Ok(self
            .list_tasks()?
            .into_iter()
            .filter(|t| t.enabled)
            .filter(|t| match &t.next_run {
                Some(n) => n.as_str() <= now,
                None => false,
            })
            .collect())
    }

    pub fn append_message(
        &self,
        conversation_id: &str,
        role: &str,
        content: &str,
        tool_calls: Option<&serde_json::Value>,
        tool_call_id: Option<&str>,
    ) -> anyhow::Result<i64> {
        self.append_message_full(conversation_id, role, content, tool_calls, tool_call_id, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn append_message_full(
        &self,
        conversation_id: &str,
        role: &str,
        content: &str,
        tool_calls: Option<&serde_json::Value>,
        tool_call_id: Option<&str>,
        attachments: Option<&serde_json::Value>,
    ) -> anyhow::Result<i64> {
        let ts = now();
        let tc = tool_calls.map(|v| v.to_string());
        let att = attachments.map(|v| v.to_string());
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO messages (conversation_id, role, content, tool_calls, tool_call_id, created_at, attachments)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![conversation_id, role, content, tc, tool_call_id, ts, att],
        )?;
        let id = conn.last_insert_rowid();
        conn.execute(
            "UPDATE conversations SET updated_at = ?2 WHERE id = ?1",
            params![conversation_id, ts],
        )?;
        Ok(id)
    }

    pub fn add_memory(&self, text: &str, tags: &str) -> anyhow::Result<i64> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO memories (text, tags, created_at) VALUES (?1, ?2, ?3)",
            params![text, tags, now()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn set_memory_pinned(&self, id: i64, pinned: bool) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE memories SET pinned = ?2 WHERE id = ?1",
            params![id, pinned as i64],
        )?;
        Ok(())
    }

    pub fn pinned_memories(&self) -> anyhow::Result<Vec<Memory>> {
        Ok(self.list_memories()?.into_iter().filter(|m| m.pinned).collect())
    }

    pub fn list_memories(&self) -> anyhow::Result<Vec<Memory>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, text, tags, created_at, pinned FROM memories ORDER BY pinned DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Memory {
                id: r.get(0)?,
                text: r.get(1)?,
                tags: r.get(2)?,
                created_at: r.get(3)?,
                pinned: r.get::<_, i64>(4)? != 0,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn delete_memory(&self, id: i64) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM memories WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Naive lexical recall: rank memories by shared token overlap with the query.
    pub fn recall(&self, query: &str, limit: usize) -> anyhow::Result<Vec<Memory>> {
        let all = self.list_memories()?;
        let q: Vec<String> = query
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| t.len() > 2)
            .map(|t| t.to_string())
            .collect();
        let mut scored: Vec<(usize, Memory)> = all
            .into_iter()
            .map(|m| {
                let hay = format!("{} {}", m.text.to_lowercase(), m.tags.to_lowercase());
                let score = q.iter().filter(|t| hay.contains(t.as_str())).count();
                (score, m)
            })
            .filter(|(s, _)| *s > 0)
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0));
        Ok(scored.into_iter().take(limit).map(|(_, m)| m).collect())
    }

    pub fn kv_get(&self, key: &str) -> anyhow::Result<Option<String>> {
        let conn = self.conn.lock();
        let v = conn
            .query_row("SELECT value FROM kv WHERE key = ?1", params![key], |r| {
                r.get::<_, String>(0)
            })
            .optional()?;
        Ok(v)
    }

    pub fn kv_set(&self, key: &str, value: &str) -> anyhow::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO kv (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

/// Bring databases created by earlier versions up to the current schema.
/// Runs on every open and is idempotent.
fn migrate(conn: &Connection) -> anyhow::Result<()> {
    let message_columns: Vec<String> = {
        let mut stmt = conn.prepare("PRAGMA table_info(messages)")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
        rows.collect::<Result<_, _>>()?
    };
    if !message_columns.iter().any(|c| c == "reactions") {
        conn.execute(
            "ALTER TABLE messages ADD COLUMN reactions TEXT NOT NULL DEFAULT ''",
            [],
        )?;
    }
    if !message_columns.iter().any(|c| c == "attachments") {
        conn.execute("ALTER TABLE messages ADD COLUMN attachments TEXT", [])?;
    }
    let memory_columns: Vec<String> = {
        let mut stmt = conn.prepare("PRAGMA table_info(memories)")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
        rows.collect::<Result<_, _>>()?
    };
    if !memory_columns.is_empty() && !memory_columns.iter().any(|c| c == "pinned") {
        conn.execute(
            "ALTER TABLE memories ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversation_roundtrip() {
        let store = MemoryStore::open_in_memory().unwrap();
        let id = store.create_conversation("hello").unwrap();
        store.append_message(&id, "user", "hi there", None, None).unwrap();
        store
            .append_message(&id, "assistant", "hello back", None, None)
            .unwrap();
        let msgs = store.load_messages(&id).unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1].content, "hello back");
        let convs = store.list_conversations().unwrap();
        assert_eq!(convs.len(), 1);
        assert_eq!(convs[0].message_count, 2);
    }

    #[test]
    fn memory_recall_scores_overlap() {
        let store = MemoryStore::open_in_memory().unwrap();
        store.add_memory("User prefers dark coffee", "prefs").unwrap();
        store.add_memory("Project uses Tauri and Rust", "work").unwrap();
        let hits = store.recall("what about rust project", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].text.contains("Tauri"));
    }

    #[test]
    fn migrates_old_messages_table() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE messages (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                conversation_id TEXT NOT NULL,
                role TEXT NOT NULL,
                content TEXT NOT NULL,
                tool_calls TEXT,
                tool_call_id TEXT,
                created_at TEXT NOT NULL
            );",
        )
        .unwrap();
        migrate(&conn).unwrap();
        migrate(&conn).unwrap();
        let mut stmt = conn.prepare("PRAGMA table_info(messages)").unwrap();
        let cols: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(cols.iter().any(|c| c == "reactions"));
    }

    #[test]
    fn message_actions_and_tasks() {
        let store = MemoryStore::open_in_memory().unwrap();
        let conv = store.create_conversation("t").unwrap();
        let m1 = store.append_message(&conv, "user", "hello", None, None).unwrap();
        store.append_message(&conv, "assistant", "hi", None, None).unwrap();
        store.update_message(m1, "hello edited").unwrap();
        store.set_reaction(m1, "👍").unwrap();
        let msgs = store.load_messages(&conv).unwrap();
        assert_eq!(msgs[0].content, "hello edited");
        assert_eq!(msgs[0].reactions, "👍");
        store.delete_messages_after(&conv, m1).unwrap();
        assert_eq!(store.load_messages(&conv).unwrap().len(), 1);

        let id = store
            .create_task(
                "Daily overview",
                "Give me my daily overview",
                &TaskSchedule::Daily { time: "09:00".into() },
                "",
                Some("2026-01-01T09:00:00Z"),
            )
            .unwrap();
        let tasks = store.list_tasks().unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].id, id);
        let due = store.due_tasks("2026-01-02T00:00:00Z").unwrap();
        assert_eq!(due.len(), 1);
        let not_due = store.due_tasks("2025-12-31T00:00:00Z").unwrap();
        assert_eq!(not_due.len(), 0);
        store.delete_task(id).unwrap();
        assert_eq!(store.list_tasks().unwrap().len(), 0);
    }
}
