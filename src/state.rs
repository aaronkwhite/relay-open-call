//! What the owner has done: sources connected, fixes approved, findings dismissed.
//! Stored next to the data in `.leaks/state.json`, so every action is on record.

use crate::model::{round10, Totals};
use anyhow::{anyhow, Result};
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
    /// Money to collect or ask back when the owner acted.
    #[serde(default)]
    pub collect: f64,
    /// Dollars a year when the owner acted.
    #[serde(default)]
    pub per_year: f64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Approved,
    Dismissed,
    Connected,
}

/// One line of the audit trail. Appended to as things happen, cleared only by reset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub at: DateTime<Local>,
    pub kind: EventKind,
    pub leak_id: Option<String>,
    pub title: String,
    pub collect: f64,
    pub per_year: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    pub connected: Vec<String>,
    pub actions: BTreeMap<String, Action>,
    #[serde(default)]
    pub log: Vec<Event>,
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
        std::fs::read_to_string(p)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .ok_or_else(|| anyhow!("Couldn't read the saved state. Run leaks reset."))
    }

    /// Writes a temp file next to the state, then renames it over, so a crash
    /// mid-write never leaves half a file behind.
    pub fn save(&self, dir: &Path) -> Result<()> {
        let p = Self::path(dir);
        std::fs::create_dir_all(p.parent().unwrap())?;
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, &p)?;
        Ok(())
    }

    pub fn is_connected(&self, source: &str) -> bool {
        self.connected.iter().any(|s| s == source)
    }

    /// What approved fixes are worth, to the cent. One action per leak, so repeats never double count.
    #[cfg(test)]
    pub fn recovered(&self) -> Totals {
        self.actions.values().filter(|a| a.status == Status::Approved).fold(
            Totals { collect: 0.0, per_year: 0.0 },
            |t, a| Totals { collect: t.collect + a.collect, per_year: t.per_year + a.per_year },
        )
    }

    /// `recovered`, for the screen: each approval rounded the way the log shows it, then added.
    pub fn recovered_shown(&self) -> Totals {
        self.actions.values().filter(|a| a.status == Status::Approved).fold(
            Totals { collect: 0.0, per_year: 0.0 },
            |t, a| Totals { collect: t.collect + round10(a.collect), per_year: t.per_year + round10(a.per_year) },
        )
    }

    pub fn status(&self, id: &str) -> Option<&Status> {
        self.actions.get(id).map(|a| &a.status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions;
    use crate::data::Records;
    use crate::detect::{scan, Connected};

    #[test]
    fn old_state_file_loads() {
        let json = r#"{"connected":["processor"],"actions":{"supplier-creep":{"status":"approved","at":"2026-12-18T11:00:00-05:00","note":"","amount":6466.0}}}"#;
        let st: State = serde_json::from_str(json).unwrap();
        assert!(st.log.is_empty());
        assert_eq!(st.actions["supplier-creep"].per_year, 0.0);
    }

    fn tmp_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("leaks-state-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn broken_state_says_to_reset() {
        let d = tmp_dir("broken");
        std::fs::create_dir_all(d.join(".leaks")).unwrap();
        std::fs::write(State::path(&d), "{\"connected\": [").unwrap();
        let err = State::load(&d).unwrap_err();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(format!("{err:#}"), "Couldn't read the saved state. Run leaks reset.");
    }

    #[test]
    fn save_writes_whole_file_and_leaves_no_temp() {
        let d = tmp_dir("save");
        let mut st = State::default();
        actions::connect(&mut st, "processor");
        st.save(&d).unwrap();
        State::default().save(&d).unwrap();
        st.save(&d).unwrap();
        let back = State::load(&d).unwrap();
        let files: Vec<_> = std::fs::read_dir(d.join(".leaks")).unwrap().map(|e| e.unwrap().file_name()).collect();
        std::fs::remove_dir_all(&d).unwrap();
        assert!(back.is_connected("processor"));
        assert_eq!(files, vec![std::ffi::OsString::from("state.json")]);
    }

    #[test]
    fn latest_action_wins_for_totals() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let leaks = scan(&Records::load(&dir).unwrap(), &Connected::default());
        let a = leaks.iter().find(|l| l.id == "overdue").unwrap();
        let b = leaks.iter().find(|l| l.id == "supplier-creep").unwrap();
        let mut st = State::default();
        actions::approve(&mut st, a);
        actions::approve(&mut st, a);
        actions::approve(&mut st, b);
        actions::dismiss(&mut st, b, "wrong");
        let r = st.recovered();
        assert!((r.collect - 14_100.0).abs() < 0.01);
        assert_eq!(r.per_year, 0.0);
        assert_eq!(st.log.len(), 4);
    }
}
