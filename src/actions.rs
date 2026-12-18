//! The things an owner can do to a finding. Shared by every surface.
//! These change the state and the log. They do not print or save.

use crate::model::Leak;
use crate::state::{Action, AlertAction, Event, EventKind, State, Status};
use chrono::Local;

fn record(st: &mut State, l: &Leak, status: Status, kind: EventKind, reason: &str) {
    let (collect, per_year) = (l.recoverable(), l.annual);
    let at = Local::now();
    st.actions.insert(
        l.id.clone(),
        Action { status, at, note: reason.to_string(), amount: l.weight(), collect, per_year, week: st.week },
    );
    st.log.push(Event {
        at,
        kind,
        leak_id: Some(l.id.clone()),
        title: l.title.clone(),
        collect,
        per_year,
        reason: reason.to_string(),
    });
}

pub fn approve(st: &mut State, l: &Leak) {
    record(st, l, Status::Approved, EventKind::Approved, "");
}

pub fn dismiss(st: &mut State, l: &Leak, reason: &str) {
    record(st, l, Status::Dismissed, EventKind::Dismissed, reason);
}

fn event(st: &mut State, kind: EventKind, title: &str) {
    st.log.push(Event {
        at: Local::now(),
        kind,
        leak_id: None,
        title: title.to_string(),
        collect: 0.0,
        per_year: 0.0,
        reason: String::new(),
    });
}

/// Moves to the second week of records. Returns false if it's already showing.
pub fn next_week(st: &mut State) -> bool {
    if st.week >= 2 {
        return false;
    }
    st.week = 2;
    event(st, EventKind::NextWeek, "Week two");
    true
}

/// Records what the owner did with the alert about `bill`.
#[cfg_attr(not(test), allow(dead_code))] // `leaks alert` is the caller, and it lands after this.
pub fn alert(st: &mut State, bill: &str, act: AlertAction) {
    st.alerts.insert(bill.to_string(), act);
    let kind = match act {
        AlertAction::Held => EventKind::Held,
        AlertAction::Paid => EventKind::Paid,
    };
    event(st, kind, bill);
}

/// Returns false if the source was already connected.
pub fn connect(st: &mut State, source: &str) -> bool {
    if st.is_connected(source) {
        return false;
    }
    st.connected.push(source.to_string());
    event(st, EventKind::Connected, source);
    true
}
