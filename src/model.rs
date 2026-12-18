//! What a leak is, and the evidence behind it.

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Confidence {
    /// Proven by records the owner can check line by line.
    Confirmed,
    /// Likely, but it needs more data or a judgment call.
    WorthALook,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Kind {
    SupplierCreep,
    CardRate,
    Overdue,
    StalePricing,
    RecurringCreep,
    DuplicateTool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Fix {
    SupplierNote,
    ProcessorReview,
    PaymentReminders,
    PriceNotice,
    CancelOrRenegotiate,
}

/// A table of the exact records behind a finding.
#[derive(Debug, Clone, Serialize)]
pub struct Evidence {
    pub title: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// How many rows the detail view shows before "+ N more". `None` shows them all.
    /// Every row stays on the leak; this only limits what is drawn.
    #[serde(skip)]
    pub preview: Option<usize>,
}

impl Evidence {
    /// The rows to draw, and how many are left out. `all` shows every row.
    pub fn visible(&self, all: bool) -> (&[Vec<String>], usize) {
        let n = match self.preview {
            Some(p) if !all => p.min(self.rows.len()),
            _ => self.rows.len(),
        };
        (&self.rows[..n], self.rows.len() - n)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Leak {
    /// Stable id, used on the command line (`leaks show supplier-creep`).
    pub id: String,
    pub kind: Kind,
    pub title: String,
    /// One line for the weekly brief.
    pub headline: String,
    /// Dollars a year if nothing changes.
    pub annual: f64,
    /// Cash already earned but not collected, when that is the leak.
    pub outstanding: Option<f64>,
    /// Money already overbilled that can be asked back.
    pub credit: Option<f64>,
    pub confidence: Confidence,
    /// Why we are, or aren't, sure.
    pub confidence_reason: String,
    /// The comparison that flagged it, step by step.
    pub logic: Vec<String>,
    pub evidence: Vec<Evidence>,
    /// Label and value pairs that add up to the dollar figure.
    pub math: Vec<(String, String)>,
    /// What happens if the owner approves.
    pub next_steps: Vec<String>,
    pub fix: Fix,
    /// A source the owner could connect to raise confidence.
    pub connect_to_confirm: Option<String>,
    /// Facts the draft writer can use. Never shown as evidence.
    pub draft_facts: Vec<(String, String)>,
    /// A picture of the finding for the detail view. Left out of `scan --json`.
    #[serde(skip)]
    pub chart: Option<crate::chart::Chart>,
}

impl Leak {
    /// Money the owner can get back: invoices to collect plus credits to ask for.
    pub fn recoverable(&self) -> f64 {
        self.outstanding.unwrap_or(0.0) + self.credit.unwrap_or(0.0)
    }

    /// The figure used to rank leaks against each other.
    pub fn weight(&self) -> f64 {
        self.annual.max(self.outstanding.unwrap_or(0.0))
    }
}

pub fn money(v: f64) -> String {
    let neg = v < 0.0;
    let cents = (v.abs() * 100.0).round() as i64;
    let (mut whole, frac) = (cents / 100, cents % 100);
    if whole >= 1000 {
        whole = v.abs().round() as i64;
    }
    let mut s = whole.to_string();
    let mut i = s.len() as isize - 3;
    while i > 0 {
        s.insert(i as usize, ',');
        i -= 3;
    }
    let out = if whole >= 1000 { format!("${s}") } else { format!("${s}.{frac:02}") };
    if neg { format!("-{out}") } else { out }
}

/// Rounded to the nearest $10, the way figures are shown on screen.
pub fn round10(v: f64) -> f64 {
    (v / 10.0).round() * 10.0
}

pub fn money_round(v: f64) -> String {
    money(round10(v)).trim_end_matches(".00").to_string()
}

/// A price or amount in the owner's words: whole dollars drop the cents ("$89", "$180"),
/// and amounts with cents keep them ("$4.66", "$610.50"). Tables of records use `money`.
pub fn price(v: f64) -> String {
    let m = money(v);
    m.strip_suffix(".00").map(String::from).unwrap_or(m)
}

/// An exact amount owed or paid, to the whole dollar: "$4,089". Estimates use `money_round`.
pub fn dollars(v: f64) -> String {
    money(v.round()).trim_end_matches(".00").to_string()
}

/// A count with thousands commas: 1730 reads "1,730".
pub fn count(n: usize) -> String {
    money(n as f64).trim_start_matches('$').trim_end_matches(".00").to_string()
}

/// Money owed to the business, kept apart from money lost each year.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Totals {
    pub collect: f64,
    pub per_year: f64,
}

/// Exact totals, to the cent. The tests check the dollar math against these.
#[cfg(test)]
pub fn totals<'a>(leaks: impl IntoIterator<Item = &'a Leak>) -> Totals {
    leaks.into_iter().fold(Totals { collect: 0.0, per_year: 0.0 }, |t, l| Totals {
        collect: t.collect + l.recoverable(),
        per_year: t.per_year + l.annual,
    })
}

/// Totals for the screen: each leak's figures rounded the way its own line shows them
/// (owed money to the dollar, yearly estimates to $10), then added. A headline always
/// equals the sum of the lines under it.
pub fn shown_totals<'a>(leaks: impl IntoIterator<Item = &'a Leak>) -> Totals {
    leaks.into_iter().fold(Totals { collect: 0.0, per_year: 0.0 }, |t, l| Totals {
        collect: t.collect + l.recoverable().round(),
        per_year: t.per_year + round10(l.annual),
    })
}

impl Totals {
    pub fn line(&self) -> String {
        let mut parts = Vec::new();
        if self.collect > 0.0 {
            parts.push(format!("{} to collect", dollars(self.collect)));
        }
        if self.per_year > 0.0 {
            parts.push(format!("{} a year to stop", money_round(self.per_year)));
        }
        if parts.is_empty() { "Nothing open".into() } else { parts.join(" · ") }
    }
}

pub fn pct(v: f64) -> String {
    format!("{:.1}%", v * 100.0)
}

/// A date the way the owner says it: "April 14". The year is added only when it
/// differs from the year of `as_of`.
pub fn spoken_date(d: NaiveDate, as_of: NaiveDate) -> String {
    if d.year() == as_of.year() { d.format("%B %-d").to_string() } else { d.format("%B %-d, %Y").to_string() }
}

/// A month from a record like "2026-06", the way the owner says it: "June".
/// The year is added only when it differs from the year of `as_of`.
pub fn spoken_month(year_month: &str, as_of: NaiveDate) -> String {
    match NaiveDate::parse_from_str(&format!("{year_month}-01"), "%Y-%m-%d") {
        Ok(d) if d.year() == as_of.year() => d.format("%B").to_string(),
        Ok(d) => d.format("%B %Y").to_string(),
        Err(_) => year_month.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_money() {
        assert_eq!(money(1234567.891), "$1,234,568");
        assert_eq!(money(89.0), "$89.00");
        assert_eq!(money(-610.5), "-$610.50");
        assert_eq!(money_round(6143.0), "$6,140");
        assert_eq!(dollars(4089.08), "$4,089");
        assert_eq!(dollars(202.5), "$203");
        assert_eq!(dollars(18189.08), "$18,189");
        assert_eq!(count(1730), "1,730");
        assert_eq!(count(12), "12");
        assert_eq!(price(89.0), "$89");
        assert_eq!(price(180.0), "$180");
        assert_eq!(price(4.66), "$4.66");
        assert_eq!(price(610.5), "$610.50");
        assert_eq!(price(4089.08), "$4,089");
    }

    #[test]
    fn dates_read_like_a_person() {
        let as_of = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        assert_eq!(spoken_date(d(2026, 4, 14), as_of), "April 14");
        assert_eq!(spoken_date(d(2024, 12, 1), as_of), "December 1, 2024");
        assert_eq!(spoken_month("2026-06", as_of), "June");
        assert_eq!(spoken_month("2025-12", as_of), "December 2025");
    }

    #[test]
    fn evidence_shows_a_preview_or_every_row() {
        let e = Evidence {
            title: String::new(),
            headers: vec![],
            rows: (0..10).map(|i| vec![i.to_string()]).collect(),
            preview: Some(6),
        };
        assert_eq!((e.visible(false).0.len(), e.visible(false).1), (6, 4));
        assert_eq!((e.visible(true).0.len(), e.visible(true).1), (10, 0));
        let all = Evidence { preview: None, ..e };
        assert_eq!(all.visible(false).1, 0);
    }

    fn leak(annual: f64, outstanding: Option<f64>) -> Leak {
        Leak {
            id: "x".into(),
            kind: Kind::Overdue,
            title: String::new(),
            headline: String::new(),
            annual,
            outstanding,
            credit: None,
            confidence: Confidence::Confirmed,
            confidence_reason: String::new(),
            logic: vec![],
            evidence: vec![],
            math: vec![],
            next_steps: vec![],
            fix: Fix::PaymentReminders,
            connect_to_confirm: None,
            draft_facts: vec![],
            chart: None,
        }
    }

    #[test]
    fn totals_keep_owed_and_yearly_apart() {
        let (owed, yearly) = (leak(0.0, Some(14_100.0)), leak(6_470.0, None));
        let t = totals([&owed, &yearly]);
        assert_eq!(t.collect, 14_100.0);
        assert_eq!(t.per_year, 6_470.0);
        assert_eq!(t.line(), "$14,100 to collect · $6,470 a year to stop");
    }

    #[test]
    fn shown_totals_add_the_rounded_parts() {
        let (a, b) = (leak(3_323.1, None), leak(432.0, None));
        // Exact: $3,755.10, which rounds to $3,760. Shown: $3,320 + $430 = $3,750.
        assert_eq!(totals([&a, &b]).line(), "$3,760 a year to stop");
        assert_eq!(shown_totals([&a, &b]).line(), "$3,750 a year to stop");
    }

    #[test]
    fn totals_line_drops_empty_side() {
        let yearly = leak(430.0, None);
        assert_eq!(totals([&yearly]).line(), "$430 a year to stop");
        let owed = leak(0.0, Some(900.0));
        assert_eq!(totals([&owed]).line(), "$900 to collect");
        // Money owed is an exact figure: whole dollars, never rounded to $10.
        let (a, b) = (leak(0.0, Some(14_100.0)), leak(0.0, Some(4_089.08)));
        assert_eq!(shown_totals([&a, &b]).line(), "$18,189 to collect");
        assert_eq!(totals(std::iter::empty::<&Leak>()).line(), "Nothing open");
    }
}
