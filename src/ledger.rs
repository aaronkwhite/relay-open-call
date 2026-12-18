//! What the owner's approvals have brought back. Approving a fix counts as in
//! progress only. Money moves to recovered when the records show it arrived,
//! and a yearly cost counts as stopped when its charge stops showing up.

use crate::data::Records;
use crate::detect::{late_invoices, paid_by};
use crate::model::{dollars, money_round, Kind, Leak};
use crate::state::{Action, State, Status};
use chrono::{Duration, Months, NaiveDate};

/// Three numbers kept apart everywhere they're shown.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Ledger {
    /// Money actually back, to the cent: overdue invoices paid, vendor credits received.
    pub recovered: f64,
    /// Approved money to collect that hasn't arrived yet.
    pub in_progress: f64,
    /// Approved yearly costs whose charge no longer appears.
    pub stopped_per_year: f64,
    /// True once any fix is approved.
    pub approved: bool,
}

pub fn ledger(r: &Records, leaks: &[Leak], st: &State) -> Ledger {
    let mut books = Ledger::default();
    for (id, a) in st.actions.iter().filter(|(_, a)| a.status == Status::Approved) {
        books.approved = true;
        let back: f64 = came_back_for(r, leaks, id, a).iter().map(|b| b.amount).sum();
        books.recovered += back;
        books.in_progress += a.collect - back;
        let leak = leaks.iter().find(|l| &l.id == id);
        if let Some(merchant) = leak.and_then(stops_charge)
            && charge_stopped(r, merchant, approved_on(r, a))
        {
            books.stopped_per_year += a.per_year;
        }
    }
    books
}

/// One payment or credit that counts as recovered: money that arrived for an approved fix.
#[derive(Debug, Clone, PartialEq)]
pub struct Back {
    pub on: NaiveDate,
    /// The customer who paid or the vendor who credited.
    pub who: String,
    pub amount: f64,
    /// A vendor credit rather than a customer payment.
    pub credit: bool,
}

/// Every payment and credit behind `Ledger::recovered`, oldest first. Their amounts add up to it.
pub fn came_back(r: &Records, leaks: &[Leak], st: &State) -> Vec<Back> {
    let mut out: Vec<Back> = st
        .actions
        .iter()
        .filter(|(_, a)| a.status == Status::Approved)
        .flat_map(|(id, a)| came_back_for(r, leaks, id, a))
        .collect();
    out.sort_by_key(|b| b.on);
    out
}

/// The as-of date of the week the owner approved in. Only money after it counts.
fn approved_on(r: &Records, a: &Action) -> NaiveDate {
    r.business.as_of - Duration::days(7 * i64::from(r.week.saturating_sub(a.week)))
}

/// What arrived for one approved fix, capped at what the owner asked for.
fn came_back_for(r: &Records, leaks: &[Leak], id: &str, a: &Action) -> Vec<Back> {
    let as_of = r.business.as_of;
    let since = approved_on(r, a);
    let leak = leaks.iter().find(|l| l.id == id);
    // An overdue leak drops out of the scan once every invoice is paid. Its money still counts.
    let kind = leak.map(|l| l.kind).or((id == "overdue").then_some(Kind::Overdue));
    let mut items: Vec<Back> = match kind {
        Some(Kind::Overdue) => {
            let paid_now = paid_by(r, as_of);
            late_invoices(r, since)
                .into_iter()
                .filter_map(|i| {
                    paid_now.get(i.invoice_id.as_str()).map(|d| Back { on: *d, who: i.customer.clone(), amount: i.amount, credit: false })
                })
                .collect()
        }
        Some(Kind::SupplierCreep) => {
            let vendor = leak.and_then(|l| fact(l, "vendor")).unwrap_or_default();
            r.transactions
                .iter()
                .filter(|t| t.category == "supplier_credit" && t.counterparty == vendor)
                .filter(|t| t.date > since && t.date <= as_of)
                .map(|t| Back { on: t.date, who: t.counterparty.clone(), amount: t.amount, credit: true })
                .collect()
        }
        _ => Vec::new(),
    };
    // Never more than was asked for: trim the latest arrivals past the cap.
    let mut left = a.collect;
    for b in &mut items {
        b.amount = b.amount.min(left).max(0.0);
        left -= b.amount;
    }
    items.retain(|b| b.amount > 0.0);
    items
}

/// The merchant whose charge should stop, for leaks fixed by cancelling or renegotiating.
fn stops_charge(l: &Leak) -> Option<&str> {
    match l.kind {
        Kind::RecurringCreep => fact(l, "merchant"),
        Kind::DuplicateTool => fact(l, "cancel"),
        _ => None,
    }
}

/// True when a billing date has come since `approved_on` and no charge from `merchant` followed.
fn charge_stopped(r: &Records, merchant: &str, approved_on: NaiveDate) -> bool {
    let charges = || r.transactions.iter().filter(|t| t.category.starts_with("subscription:") && t.counterparty == merchant);
    let Some(last) = charges().filter(|t| t.date <= approved_on).map(|t| t.date).max() else { return false };
    let due = last.checked_add_months(Months::new(1)).unwrap_or(last);
    due <= r.business.as_of && !charges().any(|t| t.date > approved_on)
}

fn fact<'a>(l: &'a Leak, key: &str) -> Option<&'a str> {
    l.draft_facts.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

impl Ledger {
    /// Each figure with whether it is money back (shown green). Zero figures are left out.
    /// Actual money shows whole dollars; the yearly figure is an estimate, rounded to $10.
    pub fn parts(&self) -> Vec<(String, bool)> {
        let mut parts = Vec::new();
        if self.recovered >= 0.005 {
            parts.push((format!("Recovered so far: {}", dollars(self.recovered)), true));
        }
        if self.in_progress >= 0.005 {
            parts.push((format!("In progress: {}", dollars(self.in_progress)), false));
        }
        if self.stopped_per_year >= 0.005 {
            parts.push((format!("{} a year stopped", money_round(self.stopped_per_year)), true));
        }
        parts
    }

    /// "Recovered so far: $10,289 · In progress: $7,900"
    pub fn line(&self) -> String {
        let parts: Vec<String> = self.parts().into_iter().map(|(t, _)| t).collect();
        match (parts.is_empty(), self.approved) {
            (false, _) => parts.join(" · "),
            (true, false) => "Nothing approved yet".into(),
            (true, true) => "Nothing back yet".into(),
        }
    }
}

/// What came in after `since` that a leak was waiting for: late invoices paid and vendor
/// credits, in whole dollars like the rest of the money owed: "Metro Supply credited $4,089."
pub fn arrivals(r: &Records, since: NaiveDate) -> Vec<String> {
    let as_of = r.business.as_of;
    let paid = paid_by(r, as_of);
    let mut out: Vec<(NaiveDate, String)> = late_invoices(r, since)
        .into_iter()
        .filter_map(|i| paid.get(i.invoice_id.as_str()).map(|d| (*d, format!("{} paid {}.", i.customer, dollars(i.amount)))))
        .filter(|(d, _)| *d > since)
        .collect();
    for t in r.transactions.iter().filter(|t| t.category == "supplier_credit" && t.date > since && t.date <= as_of) {
        out.push((t.date, format!("{} credited {}.", t.counterparty, dollars(t.amount))));
    }
    out.sort_by_key(|(d, _)| *d);
    out.into_iter().map(|(_, s)| s).collect()
}

/// An approved leak's status: who the fix is waiting on.
pub fn waiting_on(l: &Leak) -> String {
    let who = match l.kind {
        Kind::Overdue | Kind::StalePricing => "customers",
        Kind::CardRate => "your processor",
        Kind::SupplierCreep => fact(l, "vendor").unwrap_or("the vendor"),
        Kind::RecurringCreep => stops_charge(l).unwrap_or("the vendor"),
        // Picking a tool is the owner's call, so the note goes to their own team.
        Kind::DuplicateTool => "your team",
    };
    format!("waiting on {who}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions;
    use crate::detect::{scan, Connected};
    use std::path::Path;

    fn records(week: u8) -> Records {
        Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), week).unwrap()
    }

    fn approve(st: &mut State, leaks: &[Leak], id: &str) {
        actions::approve(st, leaks.iter().find(|l| l.id == id).unwrap(), &records(1).business);
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.005
    }

    /// Approve overdue and supplier creep in week one, then show the books as of `week`.
    fn after_approving(ids: &[&str], week: u8) -> (Ledger, Vec<Leak>, State) {
        let one = records(1);
        let leaks = scan(&one, &Connected::default());
        let mut st = State::default();
        for id in ids {
            approve(&mut st, &leaks, id);
        }
        if week == 2 {
            actions::next_week(&mut st);
        }
        let r = records(week);
        let now = scan(&r, &Connected::default());
        (ledger(&r, &now, &st), now, st)
    }

    #[test]
    fn approving_again_keeps_what_came_back() {
        // Approve both in week one, move on, then approve both again.
        let one = records(1);
        let leaks = scan(&one, &Connected::default());
        let mut st = State::default();
        approve(&mut st, &leaks, "overdue");
        approve(&mut st, &leaks, "supplier-creep");
        actions::next_week(&mut st);
        let r = records(2);
        let now = scan(&r, &Connected::default());
        let events = st.log.len();
        approve(&mut st, &now, "overdue");
        approve(&mut st, &now, "supplier-creep");
        assert_eq!(st.log.len(), events, "a second approval logs nothing");
        let l = ledger(&r, &now, &st);
        assert!(close(l.recovered, 10_289.08), "{}", l.recovered);
        assert!(close(l.in_progress, 7_900.0), "{}", l.in_progress);
    }

    #[test]
    fn nothing_approved_says_so() {
        for week in [1, 2] {
            let (l, _, _) = after_approving(&[], week);
            assert_eq!(l.recovered, 0.0);
            assert_eq!(l.in_progress, 0.0);
            assert!(!l.approved);
            assert_eq!(l.line(), "Nothing approved yet");
        }
    }

    #[test]
    fn approving_is_in_progress_not_recovered() {
        let (l, _, _) = after_approving(&["overdue", "supplier-creep"], 1);
        assert_eq!(l.recovered, 0.0);
        assert!(close(l.in_progress, 14_100.0 + 4_089.08), "{}", l.in_progress);
        assert_eq!(l.stopped_per_year, 0.0);
        assert_eq!(l.line(), "In progress: $18,189");
    }

    #[test]
    fn week_two_counts_what_arrived() {
        let (l, now, st) = after_approving(&["overdue", "supplier-creep"], 2);
        // The credit is settled, so the leak asks for nothing more; the approval still counts it as back.
        assert_eq!(now.iter().find(|l| l.id == "supplier-creep").unwrap().credit, None);
        assert!(close(st.actions["supplier-creep"].collect, 4_089.08));
        // Greenleaf paid $6,200.00 and Metro credited $4,089.08.
        assert!(close(l.recovered, 10_289.08), "{}", l.recovered);
        // Sterling Gym $4,850 and Delmont Dental $3,050 are still out.
        assert!(close(l.in_progress, 7_900.0), "{}", l.in_progress);
        assert_eq!(l.stopped_per_year, 0.0);
        assert_eq!(l.line(), "Recovered so far: $10,289 · In progress: $7,900");
    }

    #[test]
    fn what_came_back_adds_up_to_recovered() {
        let (l, now, st) = after_approving(&["overdue", "supplier-creep"], 2);
        let back = came_back(&records(2), &now, &st);
        let said: Vec<(&str, i64, bool)> = back.iter().map(|b| (b.who.as_str(), b.amount.round() as i64, b.credit)).collect();
        assert_eq!(said, [("Greenleaf Apartments", 6_200, false), ("Metro Supply", 4_089, true)]);
        assert!(close(back.iter().map(|b| b.amount).sum(), l.recovered));
        // Only approved fixes count: Greenleaf paid, but no reminder was approved.
        let (_, now, st) = after_approving(&["supplier-creep"], 2);
        assert_eq!(came_back(&records(2), &now, &st).len(), 1);
        let (_, now, st) = after_approving(&["overdue", "supplier-creep"], 1);
        assert!(came_back(&records(1), &now, &st).is_empty());
    }

    #[test]
    fn money_with_no_approved_fix_is_not_claimed() {
        let (l, _, _) = after_approving(&["supplier-creep"], 2);
        assert!(close(l.recovered, 4_089.08), "Greenleaf's payment must not count: {}", l.recovered);
        assert_eq!(l.in_progress, 0.0);
        assert_eq!(l.line(), "Recovered so far: $4,089");
    }

    #[test]
    fn approving_in_week_two_waits_for_later_money() {
        let r = records(2);
        let leaks = scan(&r, &Connected::default());
        let mut st = State::default();
        actions::next_week(&mut st);
        approve(&mut st, &leaks, "overdue");
        let l = ledger(&r, &leaks, &st);
        assert_eq!(l.recovered, 0.0);
        assert!(close(l.in_progress, 7_900.0));
    }

    #[test]
    fn dismissed_leaks_count_for_nothing() {
        let r = records(2);
        let leaks = scan(&r, &Connected::default());
        let mut st = State::default();
        actions::dismiss(&mut st, leaks.iter().find(|l| l.id == "overdue").unwrap(), "Handled.");
        let l = ledger(&r, &leaks, &st);
        assert_eq!((l.recovered, l.in_progress, l.approved), (0.0, 0.0, false));
    }

    #[test]
    fn a_charge_still_billing_is_not_stopped() {
        // DispatchPro billed again on December 5, so cancelling it hasn't happened yet.
        let (l, _, _) = after_approving(&["duplicate-scheduling"], 2);
        assert_eq!(l.stopped_per_year, 0.0);
        assert!(l.approved);
        assert_eq!(l.line(), "Nothing back yet");
    }

    #[test]
    fn a_charge_that_stops_counts_as_stopped() {
        let one = records(1);
        let leaks = scan(&one, &Connected::default());
        let mut st = State::default();
        approve(&mut st, &leaks, "duplicate-scheduling");
        // Right after approving, no billing date has passed yet.
        assert_eq!(ledger(&one, &leaks, &st).stopped_per_year, 0.0);
        actions::next_week(&mut st);
        let mut two = records(2);
        two.transactions.retain(|t| !(t.counterparty == "DispatchPro" && t.date > one.business.as_of));
        let l = ledger(&two, &scan(&two, &Connected::default()), &st);
        assert!(close(l.stopped_per_year, 79.0 * 12.0), "{}", l.stopped_per_year);
        assert_eq!(l.line(), "$950 a year stopped");
    }

    #[test]
    fn whats_new_in_week_two() {
        let r = records(2);
        assert_eq!(
            arrivals(&r, records(1).business.as_of),
            ["Greenleaf Apartments paid $6,200.", "Metro Supply credited $4,089."]
        );
        assert!(arrivals(&records(1), records(1).business.as_of).is_empty());
    }

    #[test]
    fn metro_credit_is_the_overcharge_to_the_cent() {
        let r = records(2);
        let credit = r.transactions.iter().find(|t| t.category == "supplier_credit").unwrap().amount;
        // What week one asked for is exactly what came back.
        let leak = crate::detect::supplier_creep(&records(1)).unwrap();
        assert!(close(credit, leak.credit.unwrap()), "{credit} vs {:?}", leak.credit);
    }

    #[test]
    fn approved_leaks_say_who_they_wait_on() {
        let leaks = scan(&records(1), &Connected::default());
        let who = |id: &str| waiting_on(leaks.iter().find(|l| l.id == id).unwrap());
        assert_eq!(who("overdue"), "waiting on customers");
        assert_eq!(who("supplier-creep"), "waiting on Metro Supply");
        assert_eq!(who("card-rate"), "waiting on your processor");
        assert_eq!(who("price-trackfleet-gps"), "waiting on TrackFleet GPS");
        assert_eq!(who("duplicate-scheduling"), "waiting on your team");
        assert_eq!(who("service-fee"), "waiting on customers");
    }
}
