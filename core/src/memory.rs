//! Persistent local memory for Naku Agent:
//! - Long-term facts / user preferences
//! - Personal notes
//! - Scheduled reminders
//! - Recent conversation history

use crate::llm::ChatMessage;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_HISTORY_MESSAGES: usize = 40;

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Format a unix timestamp (UTC) as YYYY-MM-DD HH:MM:SS without external crates.
pub fn format_unix_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    // Howard Hinnant's civil_from_days
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + if m <= 2 { 1 } else { 0 };

    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC", y, m, d, hour, min, sec)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryFact {
    pub id: u64,
    pub content: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteItem {
    pub id: u64,
    pub title: String,
    pub content: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReminderItem {
    pub id: u64,
    pub message: String,
    pub due_at: i64,
    #[serde(default)]
    pub fired: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AgentMemory {
    #[serde(default)]
    pub next_id: u64,
    #[serde(default)]
    pub facts: Vec<MemoryFact>,
    #[serde(default)]
    pub notes: Vec<NoteItem>,
    #[serde(default)]
    pub reminders: Vec<ReminderItem>,
    #[serde(default)]
    pub history: Vec<ChatMessage>,
}

impl AgentMemory {
    pub fn default_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("naku-pet")
            .join("memory.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::default_path())
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&Self::default_path())
    }

    pub fn load_from(path: &Path) -> Self {
        if let Ok(raw) = fs::read_to_string(path) {
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            Self::default()
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create memory dir: {}", e))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize memory: {}", e))?;
        fs::write(path, json)
            .map_err(|e| format!("Failed to write memory: {}", e))
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn add_fact(&mut self, content: impl Into<String>) -> u64 {
        let content = content.into().trim().to_string();
        let id = self.alloc_id();
        self.facts.push(MemoryFact {
            id,
            content,
            created_at: now_unix(),
        });
        id
    }

    pub fn search_facts(&self, query: Option<&str>) -> Vec<&MemoryFact> {
        match query.map(|q| q.trim().to_lowercase()).filter(|q| !q.is_empty()) {
            Some(q) => self
                .facts
                .iter()
                .filter(|f| f.content.to_lowercase().contains(&q))
                .collect(),
            None => self.facts.iter().collect(),
        }
    }

    pub fn remove_fact(&mut self, id: u64) -> bool {
        let before = self.facts.len();
        self.facts.retain(|f| f.id != id);
        self.facts.len() != before
    }

    pub fn save_note(&mut self, title: impl Into<String>, content: impl Into<String>) -> u64 {
        let title = title.into().trim().to_string();
        let content = content.into();
        let now = now_unix();
        if let Some(existing) = self.notes.iter_mut().find(|n| n.title.eq_ignore_ascii_case(&title)) {
            existing.content = content;
            existing.updated_at = now;
            return existing.id;
        }
        let id = self.alloc_id();
        self.notes.push(NoteItem {
            id,
            title,
            content,
            updated_at: now,
        });
        id
    }

    pub fn add_reminder(&mut self, message: impl Into<String>, delay_seconds: i64) -> ReminderItem {
        let id = self.alloc_id();
        let due_at = now_unix() + delay_seconds.max(1);
        let item = ReminderItem {
            id,
            message: message.into(),
            due_at,
            fired: false,
        };
        self.reminders.push(item.clone());
        item
    }

    /// Collect and mark as fired all reminders whose due_at <= now.
    pub fn pop_due_reminders(&mut self, now: i64) -> Vec<ReminderItem> {
        let mut due = Vec::new();
        for r in &mut self.reminders {
            if !r.fired && r.due_at <= now {
                r.fired = true;
                due.push(r.clone());
            }
        }
        due
    }

    pub fn push_history(&mut self, msg: ChatMessage) {
        self.history.push(msg);
        if self.history.len() > MAX_HISTORY_MESSAGES {
            let excess = self.history.len() - MAX_HISTORY_MESSAGES;
            self.history.drain(..excess);
            // Avoid leaving an orphaned "tool" message at the front without its assistant tool_calls.
            while self.history.first().map(|m| m.role.as_str()) == Some("tool") {
                self.history.remove(0);
            }
        }
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_facts_notes_and_reminders() {
        let mut mem = AgentMemory::default();
        let id = mem.add_fact("User thích cà phê sữa đá");
        assert_eq!(mem.search_facts(Some("cà phê")).len(), 1);
        assert!(mem.remove_fact(id));
        assert!(mem.search_facts(None).is_empty());

        let n1 = mem.save_note("Todo", "Mua sữa");
        let n2 = mem.save_note("todo", "Mua sữa + bánh mì");
        assert_eq!(n1, n2);
        assert_eq!(mem.notes.len(), 1);
        assert_eq!(mem.notes[0].content, "Mua sữa + bánh mì");

        let r = mem.add_reminder("Họp team", 60);
        assert!(mem.pop_due_reminders(r.due_at - 1).is_empty());
        let due = mem.pop_due_reminders(r.due_at);
        assert_eq!(due.len(), 1);
        assert!(mem.pop_due_reminders(r.due_at + 10).is_empty());
    }

    #[test]
    fn test_memory_roundtrip_and_history_cap() {
        let dir = std::env::temp_dir().join("naku_pet_mem_test");
        let path = dir.join("memory.json");
        let _ = fs::remove_file(&path);

        let mut mem = AgentMemory::default();
        mem.add_fact("Fact A");
        for i in 0..50 {
            mem.push_history(ChatMessage::user(format!("msg {}", i)));
        }
        assert!(mem.history.len() <= MAX_HISTORY_MESSAGES);
        mem.save_to(&path).unwrap();

        let loaded = AgentMemory::load_from(&path);
        assert_eq!(loaded.facts.len(), 1);
        assert_eq!(loaded.facts[0].content, "Fact A");
        let _ = fs::remove_dir_all(&dir);
    }
}
