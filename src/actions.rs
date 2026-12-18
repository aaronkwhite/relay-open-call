//! The things an owner can do to a finding. Shared by every surface.
//! These change the state and the log. They do not print or save.

use crate::cards::Alert;
use crate::data::Business;
use crate::ledger::waiting_on;
use crate::model::{Kind, Leak};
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
        week: st.week,
        kind,
        leak_id: Some(l.id.clone()),
        title: l.title.clone(),
        collect,
        per_year,
        reason: reason.to_string(),
    });
}

/// Approves the fix and logs the simulated send line as its reason. Returns false, and
/// changes nothing, when it's already approved: approving again must not move the week
/// the money counts from.
pub fn approve(st: &mut State, l: &Leak, b: &Business) -> bool {
    if st.status(&l.id) == Some(&Status::Approved) {
        return false;
    }
    record(st, l, Status::Approved, EventKind::Approved, &sent_line(b, l));
    true
}

pub fn dismiss(st: &mut State, l: &Leak, reason: &str) {
    record(st, l, Status::Dismissed, EventKind::Dismissed, reason);
}

/// The owner's address, made from their first name and the business name:
/// "dan@ridgelineplumbing.com". "office@" when there is no owner on record.
fn sender(b: &Business) -> String {
    let local = match b.first_name() {
        "" => "office".to_string(),
        first => first.to_lowercase(),
    };
    let domain: String = b.name.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
    format!("{local}@{domain}.com")
}

/// What approving did, in one line. Nothing is really sent. Who it waits on comes
/// from `waiting_on`, the same words as the leak's status. An internal note has no one
/// outside to wait on, so it says only where it was saved.
pub fn sent_line(b: &Business, l: &Leak) -> String {
    // A note to the owner's own team, not a message to anyone outside: nobody to wait on.
    if l.kind == Kind::DuplicateTool {
        return "Saved for your team (simulated).".to_string();
    }
    format!("Sent from {} (simulated). {}.", sender(b), capitalized(&waiting_on(l)))
}

pub(crate) fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn event(st: &mut State, kind: EventKind, title: &str) {
    st.log.push(Event {
        at: Local::now(),
        week: st.week,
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

/// Records what the owner did with an alert. The log names the bill, its vendor and
/// the overcharge: "Metro Supply bill B-1802, $202 over quote".
pub fn alert(st: &mut State, a: &Alert, act: AlertAction) {
    st.alerts.insert(a.bill.clone(), act);
    let kind = match act {
        AlertAction::Held => EventKind::Held,
        AlertAction::Paid => EventKind::Paid,
    };
    event(st, kind, &a.summary());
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
