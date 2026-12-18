//! What the owner has done: sources connected, fixes approved, findings dismissed.
//! Stored next to the data in `.leaks/state.json`, so every action is on record.

use anyhow::Result;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Approved,
    Dismissed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    pub status: Status,
    pub at: DateTime<Local>,
    pub note: String,
    /// The dollars in play when the owner acted.
    pub amount: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    pub connected: Vec<String>,
    pub actions: BTreeMap<String, Action>,
}

impl State {
    fn path(dir: &Path) -> PathBuf {
        dir.join(".leaks").join("state.json")
    }

    pub fn load(dir: &Path) -> Result<Self> {
        let p = Self::path(dir);
        if !p.exists() {
            return Ok(Self::default());
        }
        Ok(serde_json::from_str(&std::fs::read_to_string(p)?)?)
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        let p = Self::path(dir);
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(p, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    pub fn is_connected(&self, source: &str) -> bool {
        self.connected.iter().any(|s| s == source)
    }

    pub fn act(&mut self, id: &str, status: Status, note: &str, amount: f64) {
        self.actions.insert(
            id.to_string(),
            Action { status, at: Local::now(), note: note.to_string(), amount },
        );
    }

    pub fn status(&self, id: &str) -> Option<&Status> {
        self.actions.get(id).map(|a| &a.status)
    }
}
