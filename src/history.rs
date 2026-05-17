//! history.rs — Conversation history persistence
//!
//! Saves/loads conversations as JSON files under:
//!   ~/.local/share/rorocode/history/YYYY-MM-DD_HH-MM-SS_<title>.json

use anyhow::Result;
use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

// ── Types ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedMessage {
    pub role:    String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Conversation {
    pub id:         String,           // filename stem
    pub title:      String,           // first user message truncated
    pub created_at: DateTime<Utc>,
    pub messages:   Vec<SavedMessage>,
}

impl Conversation {
    pub fn date_display(&self) -> String {
        let local: DateTime<Local> = self.created_at.into();
        local.format("%Y-%m-%d %H:%M").to_string()
    }
}

// ── Storage path ─────────────────────────────────────────────────────────────

pub fn history_dir() -> PathBuf {
    let base = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("rorocode").join("history")
}

fn ensure_dir() -> Result<PathBuf> {
    let dir = history_dir();
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

// ── Save ─────────────────────────────────────────────────────────────────────

pub fn save(messages: &[crate::app::ChatMsg]) -> Result<String> {
    if messages.is_empty() { return Ok(String::new()); }

    let dir = ensure_dir()?;

    // Build title from first user message
    let title = messages.iter()
        .find(|m| m.role == "user")
        .map(|m| {
            let t: String = m.content.chars().take(40).collect();
            t.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_")
        })
        .unwrap_or_else(|| "untitled".to_string());

    let now   = Local::now();
    let stamp = now.format("%Y-%m-%d_%H-%M-%S").to_string();
    let id    = format!("{}_{}", stamp, title.replace(' ', "-"));

    let conv = Conversation {
        id:         id.clone(),
        title,
        created_at: Utc::now(),
        messages:   messages.iter().map(|m| SavedMessage {
            role:    m.role.clone(),
            content: m.content.clone(),
        }).collect(),
    };

    let path = dir.join(format!("{}.json", id));
    let json = serde_json::to_string_pretty(&conv)?;
    std::fs::write(&path, json)?;

    Ok(id)
}

// ── Load list ────────────────────────────────────────────────────────────────

pub fn list() -> Vec<Conversation> {
    let dir = match ensure_dir() {
        Ok(d)  => d,
        Err(_) => return Vec::new(),
    };

    let mut conversations: Vec<Conversation> = std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter(|e| e.path().extension().map(|x| x == "json").unwrap_or(false))
                .filter_map(|e| {
                    let content = std::fs::read_to_string(e.path()).ok()?;
                    serde_json::from_str(&content).ok()
                })
                .collect()
        })
        .unwrap_or_default();

    // Newest first
    conversations.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    conversations
}

// ── Load single ──────────────────────────────────────────────────────────────

pub fn load(id: &str) -> Result<Conversation> {
    let dir  = history_dir();
    let path = dir.join(format!("{}.json", id));
    let json = std::fs::read_to_string(&path)?;
    let conv = serde_json::from_str(&json)?;
    Ok(conv)
}

// ── Delete ───────────────────────────────────────────────────────────────────

pub fn delete(id: &str) -> Result<()> {
    let dir  = history_dir();
    let path = dir.join(format!("{}.json", id));
    std::fs::remove_file(&path)?;
    Ok(())
}
