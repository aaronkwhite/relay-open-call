//! The things an owner can do to a finding. Shared by every surface.
//! These change the state and the log. They do not print or save.

use crate::model::Leak;
use crate::state::{Action, Event, EventKind, State, Status};
use chrono::Local;

fn record(st: &mut State, l: &Leak, status: Status, kind: EventKind, reason: &str) {
    let (collect, per_year) = (l.recoverable(), l.annual);
    let at = Local::now();
    st.actions.insert(
        l.id.clone(),
        Action { status, at, note: reason.to_string(), amount: l.weight(), collect, per_year },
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

/// Returns false if the source was already connected.
pub fn connect(st: &mut State, source: &str) -> bool {
    if st.is_connected(source) {
        return false;
    }
    st.connected.push(source.to_string());
    st.log.push(Event {
        at: Local::now(),
        kind: EventKind::Connected,
        leak_id: None,
        title: source.to_string(),
        collect: 0.0,
        per_year: 0.0,
        reason: String::new(),
    });
    true
}

/// Back to a clean slate, including the log.
pub fn reset(st: &mut State) {
    *st = State::default();
}
