//! What the owner has done: sources connected, fixes approved, findings dismissed.
//! Stored next to the data in `.leaks/state.json`, so every action is on record.

use anyhow::{anyhow, Result};
use chrono::{DateTime, Duration, Local, NaiveDate};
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
    /// The week of records the owner was looking at. Money counts as back only
    /// when it arrives after that week's as-of date.
    #[serde(default = "week_one")]
    pub week: u8,
}

fn week_one() -> u8 {
    1
}

/// What the owner did with an alert about a bill set to pay.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AlertAction {
    Held,
    Paid,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Approved,
    Dismissed,
    Connected,
    NextWeek,
    Held,
    Paid,
}

/// One line of the audit trail. Appended to as things happen, cleared only by reset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub at: DateTime<Local>,
    /// The week of records showing when it happened. The log dates it by that week,
    /// not by the clock. Files from before weeks were kept read as week 1.
    #[serde(default = "week_one")]
    pub week: u8,
    pub kind: EventKind,
    pub leak_id: Option<String>,
    pub title: String,
    pub collect: f64,
    pub per_year: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    pub connected: Vec<String>,
    pub actions: BTreeMap<String, Action>,
    #[serde(default)]
    pub log: Vec<Event>,
    /// Which week of records is showing. Reset puts it back to 1.
    #[serde(default = "week_one")]
    pub week: u8,
    /// Alerts acted on, by bill id.
    #[serde(default)]
    pub alerts: BTreeMap<String, AlertAction>,
}

impl Default for State {
    fn default() -> Self {
        Self { connected: Vec::new(), actions: BTreeMap::new(), log: Vec::new(), week: 1, alerts: BTreeMap::new() }
    }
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
            .ok_or_else(|| anyhow!("Couldn't read the saved state. Run leeks reset."))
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

    pub fn status(&self, id: &str) -> Option<&Status> {
        self.actions.get(id).map(|a| &a.status)
    }

    /// The as-of date of `week`, given `as_of`, the date of the week showing now.
    /// Actions and the log are dated this way: "the week of Nov 30".
    pub fn week_date(&self, as_of: NaiveDate, week: u8) -> NaiveDate {
        as_of - Duration::days(7 * i64::from(self.week.saturating_sub(week)))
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
        // A log from before events kept their week reads as week one.
        let json = r#"{"connected":[],"actions":{},"log":[{"at":"2026-12-18T11:00:00-05:00","kind":"connected","leak_id":null,"title":"processor","collect":0.0,"per_year":0.0,"reason":""}]}"#;
        let old: State = serde_json::from_str(json).unwrap();
        assert_eq!(old.log[0].week, 1);
        assert_eq!(st.actions["supplier-creep"].per_year, 0.0);
        assert_eq!(st.week, 1);
        assert_eq!(st.actions["supplier-creep"].week, 1);
        assert!(st.alerts.is_empty());
    }

    #[test]
    fn a_fresh_state_is_week_one() {
        let st = State::default();
        assert_eq!(st.week, 1);
        assert!(st.alerts.is_empty());
    }

    #[test]
    fn next_week_moves_once_and_reset_goes_back() {
        let mut st = State::default();
        assert!(actions::next_week(&mut st));
        assert!(!actions::next_week(&mut st), "already week two");
        assert_eq!(st.week, 2);
        assert_eq!(st.log.iter().filter(|e| e.kind == EventKind::NextWeek).count(), 1);
        let a = crate::cards::Alert {
            bill: "B-1802".into(),
            vendor: "Metro Supply".into(),
            over: 202.0,
            pay_on: chrono::NaiveDate::from_ymd_opt(2026, 12, 4).unwrap(),
            when: "Friday".into(),
            leak_id: "supplier-creep".into(),
        };
        actions::alert(&mut st, &a, AlertAction::Held);
        assert_eq!(st.alerts["B-1802"], AlertAction::Held);
        assert_eq!(st.log.last().unwrap().kind, EventKind::Held);
        // Reset saves a fresh state.
        let d = tmp_dir("reset");
        st.save(&d).unwrap();
        State::default().save(&d).unwrap();
        let back = State::load(&d).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(back.week, 1);
        assert!(back.alerts.is_empty());
    }

    #[test]
    fn approvals_remember_their_week() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let r = Records::load(&dir, 1).unwrap();
        let leaks = scan(&r, &Connected::default());
        let l = leaks.iter().find(|l| l.id == "overdue").unwrap();
        let mut st = State::default();
        assert!(actions::approve(&mut st, l, &r.business));
        assert_eq!((st.actions["overdue"].week, st.log[0].week), (1, 1));
        actions::next_week(&mut st);
        assert_eq!(st.log.last().unwrap().week, 2, "the move is logged in the week it moved to");
        // Approving again changes nothing: not the week, not the log.
        assert!(!actions::approve(&mut st, l, &r.business));
        assert_eq!(st.actions["overdue"].week, 1);
        assert_eq!(st.log.len(), 2);
    }

    #[test]
    fn weeks_date_by_the_records_not_the_clock() {
        let mut st = State::default();
        let d = |day| chrono::NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        assert_eq!(st.week_date(d(1), 1), d(1));
        st.week = 2;
        assert_eq!(st.week_date(d(8), 1), d(1));
        assert_eq!(st.week_date(d(8), 2), d(8));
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
        assert_eq!(format!("{err:#}"), "Couldn't read the saved state. Run leeks reset.");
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
        let r = Records::load(&dir, 1).unwrap();
        let leaks = scan(&r, &Connected::default());
        let a = leaks.iter().find(|l| l.id == "overdue").unwrap();
        let b = leaks.iter().find(|l| l.id == "supplier-creep").unwrap();
        let mut st = State::default();
        actions::approve(&mut st, a, &r.business);
        assert!(!actions::approve(&mut st, a, &r.business), "already approved");
        actions::approve(&mut st, b, &r.business);
        actions::dismiss(&mut st, b, "wrong");
        let t = crate::ledger::ledger(&r, &leaks, &st);
        assert!((t.in_progress - 14_100.0).abs() < 0.01);
        assert_eq!(t.recovered, 0.0);
        assert_eq!(t.stopped_per_year, 0.0);
        assert_eq!(st.log.len(), 3);
    }
}
