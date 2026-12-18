//! What a leak is, and the evidence behind it.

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
    /// Rows left out of the table for length, still counted in the math.
    pub more: usize,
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
}

impl Leak {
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

pub fn money_round(v: f64) -> String {
    money((v / 10.0).round() * 10.0).trim_end_matches(".00").to_string()
}

pub fn pct(v: f64) -> String {
    format!("{:.1}%", v * 100.0)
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
    }
}
