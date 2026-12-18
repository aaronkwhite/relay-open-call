//! The weekly email and the alert, drawn as cards. Each is built from the records
//! first, so the wording and the figures can be tested on their own, then drawn with
//! ratatui into a buffer: `leeks email` and `leeks alert` print that buffer a row at a
//! time, the way charts are printed, and `leeks ui` can draw the same widget in place.

use crate::data::Records;
use crate::detect::late_invoices;
use crate::ledger::{came_back, ledger};
use crate::model::{dollars, money_round, round10, spoken_month, Confidence, Kind, Leak, Totals};
use crate::state::{State, Status};
use chrono::NaiveDate;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Widget};

/// The email is drawn this wide, like a phone held upright.
pub const EMAIL_W: u16 = 66;
/// The alert is narrower, like a notification on a lock screen.
pub const ALERT_W: u16 = 54;
/// Border and one column of padding on each side.
const FRAME: u16 = 4;
/// Leaks in the email are numbered; their lines hang under the number.
const INDENT: &str = "   ";

pub const SENDER: &str = "Profit check";
pub const SENDER_ADDRESS: &str = "<check@yourbank.com>";
pub const READ_FROM: &str = "Read from your account: transactions, bills, invoices, quotes.";
pub const NOTHING_SENT: &str = "Nothing is sent until you approve it.";
pub const NO_ALERTS: &str = "No alerts. Nothing needs you before Monday.";

/// One leak in the email.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub title: String,
    /// One sentence on what was found.
    pub sentence: String,
    pub confirmed: bool,
    /// Owed money to the dollar and the yearly estimate to $10, as the line shows them.
    pub collect: f64,
    pub per_year: f64,
    pub button: &'static str,
}

impl Item {
    /// "$14,100 owed", "$4,089 owed · $6,470/yr" or "$430/yr". Never added together.
    pub fn amount(&self) -> String {
        let mut parts = Vec::new();
        if self.collect > 0.0 {
            parts.push(format!("{} owed", dollars(self.collect)));
        }
        if self.per_year > 0.0 {
            parts.push(format!("{}/yr", money_round(self.per_year)));
        }
        parts.join(" · ")
    }
}

/// What came back, when something has. Leads the email.
#[derive(Debug, Clone, PartialEq)]
pub struct Recap {
    /// The sum of the payments and credits as the sentence shows them, to the dollar.
    pub recovered: f64,
    /// "Greenleaf Apartments paid $6,200 and Metro Supply credited $4,089."
    pub sentence: String,
    /// Approved money still to arrive, to the dollar.
    pub in_progress: f64,
    /// Yearly costs that stopped, to $10.
    pub stopped: f64,
}

/// The Monday email: a subject, up to three leaks, the rest in one line, and what came back.
#[derive(Debug, Clone, PartialEq)]
pub struct Email {
    pub date: String,
    pub subject: String,
    pub greeting: String,
    pub recap: Option<Recap>,
    pub intro: String,
    pub items: Vec<Item>,
    /// "3 more worth a look, about $12,240 a year."
    pub more: Option<String>,
    /// The ledger line at the bottom, when nothing has come back yet.
    pub ledger: Option<String>,
}

impl Email {
    pub fn build(r: &Records, leaks: &[Leak], st: &State) -> Self {
        let as_of = r.business.as_of;
        let mut open: Vec<&Leak> = leaks.iter().filter(|l| st.status(&l.id).is_none()).collect();
        // Confirmed first, then by dollars. The sort is stable, so ties keep the scan's order.
        open.sort_by(|a, b| {
            let rank = |l: &Leak| u8::from(l.confidence != Confidence::Confirmed);
            rank(a).cmp(&rank(b)).then(b.weight().total_cmp(&a.weight()))
        });
        let items: Vec<Item> = open.iter().take(3).map(|l| item(r, l)).collect();
        let rest = &open[items.len()..];

        let books = ledger(r, leaks, st);
        let back = came_back(r, leaks, st);
        let recovered: f64 = back.iter().map(|b| b.amount.round()).sum();
        let stopped = round10(books.stopped_per_year);
        let in_progress = books.in_progress.round();
        let recap = (recovered > 0.0 || stopped > 0.0).then(|| Recap {
            recovered,
            sentence: back_sentence(&back),
            in_progress,
            stopped,
        });

        let shown = Totals {
            collect: items.iter().map(|i| i.collect).sum(),
            per_year: items.iter().map(|i| i.per_year).sum(),
        };
        let subject = if recovered > 0.0 {
            // Still to collect: what approved fixes are waiting on, plus what the leaks below show owed.
            let still = in_progress + shown.collect;
            let mut s = format!("{} back so far.", dollars(recovered));
            if still > 0.0 {
                s.push_str(&format!(" {} still to collect.", dollars(still)));
            }
            s
        } else if items.is_empty() {
            "Nothing new this week".to_string()
        } else {
            shown.line().replace(" · ", ", ")
        };

        let ledger = recap.is_none().then(|| {
            let tail = if books.approved {
                if in_progress > 0.0 { format!("In progress: {}.", dollars(in_progress)) } else { "Nothing back yet.".into() }
            } else if r.week <= 1 {
                "This is your first check.".into()
            } else {
                "Nothing approved yet.".into()
            };
            format!("Recovered so far: $0. {tail}")
        });

        Self {
            date: as_of.format("%b %-d").to_string(),
            subject,
            greeting: match r.business.first_name() {
                "" => "Hi,".into(),
                first => format!("Hi {first},"),
            },
            recap,
            intro: intro(items.len()),
            more: more_line(rest),
            items,
            ledger,
        }
    }

    /// The card's text, laid out for `width` columns inside the border and padding.
    pub fn lines(&self, width: usize) -> Vec<Line<'static>> {
        let w = width.max(20);
        let dim = Style::new().fg(Color::DarkGray);
        let mut out: Vec<Line<'static>> = Vec::new();
        out.push(spread(
            vec![
                Span::styled("From:    ", dim),
                Span::styled(SENDER, Style::new().bold()),
                Span::raw(" "),
                Span::styled(SENDER_ADDRESS, dim),
            ],
            vec![Span::styled(self.date.clone(), dim)],
            w,
        ));
        for (i, chunk) in wrap(&self.subject, w - 9).into_iter().enumerate() {
            let label = if i == 0 { "Subject: " } else { "         " };
            out.push(Line::from(vec![Span::styled(label, dim), Span::styled(chunk, Style::new().bold())]));
        }
        // The rule sits mid-row, so it leaves room above the greeting on its own.
        out.push(Line::styled("─".repeat(w), dim));
        out.push(Line::raw(self.greeting.clone()));
        out.push(Line::default());

        if let Some(rc) = &self.recap {
            let head = format!("Recovered so far: {}.", dollars(rc.recovered));
            let green = Style::new().fg(Color::Green).bold();
            let mut rest = rc.sentence.clone();
            if rc.stopped > 0.0 {
                rest = format!("{rest} {} a year stopped.", money_round(rc.stopped));
            }
            if rc.in_progress > 0.0 {
                rest = format!("{rest} In progress: {}.", dollars(rc.in_progress));
            }
            let rest = rest.trim().to_string();
            for (i, chunk) in wrap(&format!("{head} {rest}"), w).into_iter().enumerate() {
                if i == 0 {
                    let tail = chunk.strip_prefix(head.as_str()).unwrap_or("").to_string();
                    out.push(Line::from(vec![Span::styled(head.clone(), green), Span::raw(tail)]));
                } else {
                    out.push(Line::raw(chunk));
                }
            }
            out.push(Line::default());
        }

        out.push(Line::raw(self.intro.clone()));
        out.push(Line::default());
        for (n, it) in self.items.iter().enumerate() {
            for (i, chunk) in wrap(&it.title, w - INDENT.len()).into_iter().enumerate() {
                let lead = if i == 0 { format!("{}. ", n + 1) } else { INDENT.into() };
                out.push(Line::from(vec![Span::styled(lead, dim), Span::styled(chunk, Style::new().bold())]));
            }
            for chunk in wrap(&it.sentence, w - INDENT.len()) {
                out.push(Line::raw(format!("{INDENT}{chunk}")));
            }
            let (tone, label) = if it.confirmed { (Color::Green, "● Confirmed") } else { (Color::Yellow, "● Worth a look") };
            out.push(spread(
                vec![
                    Span::raw(INDENT),
                    Span::styled(label, Style::new().fg(tone)),
                    Span::raw("  "),
                    Span::styled(it.amount(), Style::new().bold()),
                ],
                vec![pill(it.button)],
                w,
            ));
            out.push(Line::default());
        }
        if let Some(more) = &self.more {
            out.push(spread(vec![Span::raw(more.clone())], vec![pill("See all")], w));
            out.push(Line::default());
        }
        // With nothing back yet, the ledger is a quiet line over the footer.
        if let Some(l) = &self.ledger {
            for chunk in wrap(l, w) {
                out.push(Line::styled(chunk, dim));
            }
        }
        for text in [READ_FROM, NOTHING_SENT] {
            for chunk in wrap(text, w) {
                out.push(Line::styled(chunk, dim));
            }
        }
        out
    }

    /// Rows the card needs at `width`, border included.
    pub fn height(&self, width: u16) -> u16 {
        self.lines(width.saturating_sub(FRAME) as usize).len() as u16 + 2
    }
}

impl Widget for &Email {
    fn render(self, area: Rect, buf: &mut Buffer) {
        card(self.lines(area.width.saturating_sub(FRAME) as usize), area, buf);
    }
}

/// A notification about a bill that is about to pay too much.
#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub bill: String,
    pub vendor: String,
    /// What the bill charges above the quoted prices, to the cent.
    pub over: f64,
    pub pay_on: NaiveDate,
    /// "Friday", "today", "tomorrow" or "next Tuesday".
    pub when: String,
    /// The supplier leak behind it, for "Why?".
    pub leak_id: String,
}

impl Alert {
    /// "Metro Supply bill B-1802 is $202 over quote."
    pub fn title(&self) -> String {
        format!("{} bill {} is {} over quote.", self.vendor, self.bill, dollars(self.over))
    }

    /// How the log names it: "Metro Supply bill B-1802, $202 over quote".
    pub fn summary(&self) -> String {
        format!("{} bill {}, {} over quote", self.vendor, self.bill, dollars(self.over))
    }

    pub fn body(&self) -> String {
        format!("It's set to pay {}.", self.when)
    }

    /// What holding it says: "Held B-1802 (simulated). It won't pay Friday. Waiting on
    /// Metro Supply." Nothing is really held.
    pub fn held(&self) -> String {
        format!("Held {} (simulated). It won't pay {}. Waiting on {}.", self.bill, self.when, self.vendor)
    }

    /// What letting it pay says. The overcharge is still a leak.
    pub fn paid(&self) -> String {
        format!("{} pays {} as planned (simulated). The {} overcharge stays on your list.", self.bill, self.when, self.vendor)
    }

    pub fn lines(&self, width: usize) -> Vec<Line<'static>> {
        let w = width.max(20);
        let dim = Style::new().fg(Color::DarkGray);
        let mut out = vec![spread(
            vec![Span::styled("▍ ", Style::new().fg(Color::Green)), Span::styled(SENDER, dim)],
            vec![Span::styled("now", dim)],
            w,
        )];
        for chunk in wrap(&self.title(), w) {
            out.push(Line::styled(chunk, Style::new().bold()));
        }
        for chunk in wrap(&self.body(), w) {
            out.push(Line::raw(chunk));
        }
        out.push(Line::default());
        out.push(across([pill("Hold and ask for credit"), pill("Pay it"), pill("Why?")], w));
        out
    }

    pub fn height(&self, width: u16) -> u16 {
        self.lines(width.saturating_sub(FRAME) as usize).len() as u16 + 2
    }
}

impl Widget for &Alert {
    fn render(self, area: Rect, buf: &mut Buffer) {
        card(self.lines(area.width.saturating_sub(FRAME) as usize), area, buf);
    }
}

/// The alert that should go out now, if any. All three must hold: supplier creep is
/// confirmed and not dismissed; a bill from that vendor is set to pay within 7 days
/// and hasn't been held or paid; and that bill is above the quoted prices.
pub fn alert(r: &Records, leaks: &[Leak], st: &State) -> Option<Alert> {
    let as_of = r.business.as_of;
    let id = alert_leak(leaks, st)?;
    let leak = leaks.iter().find(|l| l.id == id)?;
    let vendor = fact(leak, "vendor")?;
    let quote = fact(leak, "quote_id")?;
    let mut bills: Vec<(&str, NaiveDate)> = r
        .scheduled
        .iter()
        .filter(|s| s.vendor == vendor && !st.alerts.contains_key(&s.bill_id))
        .filter(|s| (0..=7).contains(&(s.pay_on - as_of).num_days()))
        .map(|s| (s.bill_id.as_str(), s.pay_on))
        .collect();
    bills.sort_by_key(|(id, day)| (*day, *id));
    bills.dedup();
    bills.into_iter().find_map(|(bill, pay_on)| {
        let over: f64 = r
            .scheduled
            .iter()
            .filter(|s| s.bill_id == bill)
            .filter_map(|s| {
                let q = r.quotes.iter().find(|q| q.quote_id == quote && q.vendor == vendor && q.sku == s.sku)?;
                Some(((s.unit_price - q.unit_price) * s.qty).max(0.0))
            })
            .sum();
        (over >= 0.5).then(|| Alert {
            bill: bill.to_string(),
            vendor: vendor.to_string(),
            over,
            pay_on,
            when: when(pay_on, as_of),
            leak_id: leak.id.clone(),
        })
    })
}

/// The finding an alert is about: supplier creep, confirmed and not dismissed. `--why`
/// shows it whether or not a bill is pending.
pub fn alert_leak<'a>(leaks: &'a [Leak], st: &State) -> Option<&'a str> {
    leaks
        .iter()
        .find(|l| l.kind == Kind::SupplierCreep && l.confidence == Confidence::Confirmed && st.status(&l.id) != Some(&Status::Dismissed))
        .map(|l| l.id.as_str())
}

/// A day within the coming week, the way the owner says it.
fn when(day: NaiveDate, as_of: NaiveDate) -> String {
    match (day - as_of).num_days() {
        0 => "today".into(),
        1 => "tomorrow".into(),
        7 => day.format("next %A").to_string(),
        _ => day.format("%A").to_string(),
    }
}

/// Clears the area, then draws `lines` in a rounded card.
fn card(lines: Vec<Line<'static>>, area: Rect, buf: &mut Buffer) {
    Clear.render(area, buf);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(Color::DarkGray))
        .padding(Padding::horizontal(1));
    Paragraph::new(lines).block(block).render(area, buf);
}

/// A button: the label in reverse video, with room on each side. Printed without
/// color it reads "[ label ]".
fn pill(label: &str) -> Span<'static> {
    Span::styled(format!("  {label}  "), Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD))
}

/// Buttons spread across the line: the first at the start, the last against the end.
fn across<const N: usize>(pills: [Span<'static>; N], width: usize) -> Line<'static> {
    let used: usize = pills.iter().map(|p| p.content.chars().count()).sum();
    let gaps = N.saturating_sub(1).max(1);
    let room = width.saturating_sub(used);
    let mut spans = Vec::new();
    for (i, p) in pills.into_iter().enumerate() {
        if i > 0 {
            // Any column left over goes to the earlier gaps.
            let gap = room / gaps + usize::from(i - 1 < room % gaps);
            spans.push(Span::raw(" ".repeat(gap.max(1))));
        }
        spans.push(p);
    }
    Line::from(spans)
}

/// `left` at the start of the line and `right` against its end.
fn spread(left: Vec<Span<'static>>, right: Vec<Span<'static>>, width: usize) -> Line<'static> {
    let used: usize = left.iter().chain(&right).map(|s| s.content.chars().count()).sum();
    let mut spans = left;
    spans.push(Span::raw(" ".repeat(width.saturating_sub(used).max(1))));
    spans.extend(right);
    Line::from(spans)
}

fn wrap(s: &str, width: usize) -> Vec<String> {
    crate::ui::wrap(s, width.max(10))
}

fn fact<'a>(l: &'a Leak, key: &str) -> Option<&'a str> {
    l.draft_facts.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

pub(crate) fn number_word(n: usize) -> String {
    const WORDS: [&str; 11] = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    WORDS.get(n).map(|w| w.to_string()).unwrap_or_else(|| n.to_string())
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// "Three things this week."
fn intro(n: usize) -> String {
    match n {
        0 => "Nothing new to look at this week.".into(),
        1 => "One thing this week.".into(),
        n => format!("{} things this week.", capitalized(&number_word(n))),
    }
}

/// "A, B and C"
fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// "$180.00" reads "$180"; "11.0%" reads "11%". Other figures stay as the records give them.
fn tidy(v: &str) -> String {
    if let Some(s) = v.strip_suffix(".00") {
        return s.to_string();
    }
    if let Some(s) = v.strip_suffix(".0%") {
        return format!("{s}%");
    }
    v.to_string()
}

/// A record month or date ("2026-07" or "2026-07-03") as a spoken month: "July".
fn month(v: &str, as_of: NaiveDate) -> String {
    spoken_month(v.get(..7).unwrap_or(v), as_of)
}

fn item(r: &Records, l: &Leak) -> Item {
    let as_of = r.business.as_of;
    let mut title = l.title.clone();
    if l.kind == Kind::Overdue {
        let late = late_invoices(r, as_of);
        if let Some(oldest) = late.iter().map(|i| i.due).min() {
            let days = (as_of - oldest).num_days();
            title = match customers(r).len() {
                1 => format!("One customer is {days} days late"),
                n => format!("{} customers are up to {days} days late", capitalized(&number_word(n))),
            };
        }
    }
    Item {
        id: l.id.clone(),
        title,
        // A fact missing from the leak would leave a hole in the sentence: use its headline instead.
        sentence: sentence(r, l).unwrap_or_else(|| l.headline.clone()),
        confirmed: l.confidence == Confidence::Confirmed,
        collect: l.recoverable().round(),
        per_year: round10(l.annual),
        button: button(l),
    }
}

/// Customers with a late invoice, oldest first, each once.
fn customers(r: &Records) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for i in late_invoices(r, r.business.as_of) {
        if !names.contains(&i.customer) {
            names.push(i.customer.clone());
        }
    }
    names
}

/// One sentence on what was found, from the leak's own facts.
fn sentence(r: &Records, l: &Leak) -> Option<String> {
    let as_of = r.business.as_of;
    let f = |k: &str| fact(l, k);
    Some(match l.kind {
        Kind::Overdue => format!("{}.", and_list(&customers(r))),
        Kind::SupplierCreep => format!(
            "{} over quote {} since {}, on {} jobs.",
            tidy(f("average_increase")?),
            f("quote_id")?,
            month(f("first_overcharge")?, as_of),
            f("jobs_affected")?
        ),
        Kind::RecurringCreep => format!("{} to {} a month since {}.", tidy(f("old_price")?), tidy(f("new_price")?), month(f("since")?, as_of)),
        Kind::StalePricing => format!(
            "Still {} after {} months, while costs are up {}.",
            tidy(f("current_fee")?),
            f("months_unchanged")?,
            f("cost_increase")?
        ),
        Kind::CardRate => format!("From {} to {} since {}.", f("rate_before")?, f("rate_now")?, month(f("since")?, as_of)),
        Kind::DuplicateTool => {
            let tools: Vec<String> = f("tools")?.split(", ").map(String::from).collect();
            format!("You pay for both {}.", and_list(&tools))
        }
    })
}

/// The one button each leak gets.
fn button(l: &Leak) -> &'static str {
    match l.kind {
        Kind::Overdue => "Send reminders",
        // Once the credit has come back, there's nothing left to ask for.
        Kind::SupplierCreep if l.credit.is_some() => "Ask for a credit",
        Kind::SupplierCreep => "Review the quote",
        Kind::RecurringCreep => "Review",
        // Once the processor's statements confirm it, the ask is the old rate back.
        Kind::CardRate if l.confidence == Confidence::Confirmed => "Ask for the old rate",
        Kind::CardRate => "Confirm the rate",
        Kind::StalePricing => "Review the price",
        Kind::DuplicateTool => "Pick one",
    }
}

/// "Greenleaf Apartments paid $6,200 and Metro Supply credited $4,089."
fn back_sentence(back: &[crate::ledger::Back]) -> String {
    let parts: Vec<String> = back
        .iter()
        .map(|b| format!("{} {} {}", b.who, if b.credit { "credited" } else { "paid" }, dollars(b.amount)))
        .collect();
    if parts.is_empty() { String::new() } else { format!("{}.", and_list(&parts)) }
}

/// Everything past the first three, in one line: "3 more worth a look, about $12,240 a year."
fn more_line(rest: &[&Leak]) -> Option<String> {
    if rest.is_empty() {
        return None;
    }
    let collect: f64 = rest.iter().map(|l| l.recoverable().round()).sum();
    let yearly: f64 = rest.iter().map(|l| round10(l.annual)).sum();
    let n = rest.len();
    Some(match (collect > 0.0, yearly > 0.0) {
        (true, true) => format!("{n} more worth a look: {} to collect, about {} a year.", dollars(collect), money_round(yearly)),
        (true, false) => format!("{n} more worth a look: {} to collect.", dollars(collect)),
        _ => format!("{n} more worth a look, about {} a year.", money_round(yearly)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions;
    use crate::detect::{scan, Connected};
    use crate::state::AlertAction;
    use std::path::Path;

    fn records(week: u8) -> Records {
        Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), week).unwrap()
    }

    /// The email as of `week`, after approving `ids` in week one.
    fn email_after(ids: &[&str], week: u8) -> Email {
        let one = records(1);
        let leaks = scan(&one, &Connected::default());
        let mut st = State::default();
        for id in ids {
            actions::approve(&mut st, leaks.iter().find(|l| l.id == *id).unwrap(), &one.business);
        }
        if week == 2 {
            actions::next_week(&mut st);
        }
        let r = records(week);
        Email::build(&r, &scan(&r, &Connected::default()), &st)
    }

    /// Every row of the card drawn at `w` by `h`, as plain text.
    fn drawn(widget: impl Widget, w: u16, h: u16) -> Vec<String> {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        widget.render(area, &mut buf);
        (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>().trim_end().to_string()).collect()
    }

    #[test]
    fn week_one_email_reads_like_the_spec() {
        let e = email_after(&[], 1);
        assert_eq!(e.subject, "$18,189 to collect, $6,900 a year to stop");
        assert_eq!(e.greeting, "Hi Dan,");
        assert_eq!(e.intro, "Three things this week.");
        let ids: Vec<&str> = e.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["overdue", "supplier-creep", "price-trackfleet-gps"]);
        let buttons: Vec<&str> = e.items.iter().map(|i| i.button).collect();
        assert_eq!(buttons, ["Send reminders", "Ask for a credit", "Review"]);
        assert_eq!(e.items[0].title, "Three customers are up to 75 days late");
        assert_eq!(e.items[0].sentence, "Greenleaf Apartments, Sterling Gym and Delmont Dental.");
        assert_eq!(e.items[1].sentence, "11% over quote Q-2026-031 since April, on 184 jobs.");
        assert_eq!(e.items[2].sentence, "$180 to $216 a month since July.");
        let amounts: Vec<String> = e.items.iter().map(Item::amount).collect();
        assert_eq!(amounts, ["$14,100 owed", "$4,089 owed · $6,470/yr", "$430/yr"]);
        // $7,970 + $3,320 + $950, each as its own line in the scan shows it.
        assert_eq!(e.more.as_deref(), Some("3 more worth a look, about $12,240 a year."));
        assert_eq!(e.ledger.as_deref(), Some("Recovered so far: $0. This is your first check."));
        assert_eq!(e.recap, None);
    }

    #[test]
    fn subject_is_the_sum_of_the_lines_under_it() {
        let e = email_after(&[], 1);
        let collect: f64 = e.items.iter().map(|i| i.collect).sum();
        let yearly: f64 = e.items.iter().map(|i| i.per_year).sum();
        assert_eq!((collect, yearly), (18_189.0, 6_900.0));
        assert_eq!(e.subject, Totals { collect, per_year: yearly }.line().replace(" · ", ", "));
    }

    #[test]
    fn week_two_leads_with_what_came_back() {
        let e = email_after(&["overdue", "supplier-creep"], 2);
        assert_eq!(e.subject, "$10,289 back so far. $7,900 still to collect.");
        let rc = e.recap.clone().expect("money came back");
        assert_eq!(rc.recovered, 10_289.0);
        assert_eq!(rc.sentence, "Greenleaf Apartments paid $6,200 and Metro Supply credited $4,089.");
        assert_eq!(rc.in_progress, 7_900.0);
        assert_eq!(e.ledger, None);
        // The ledger comes right after the greeting, before the leaks.
        let rows = drawn(&e, EMAIL_W, e.height(EMAIL_W));
        let hi = rows.iter().position(|r| r.contains("Hi Dan,")).unwrap();
        assert!(rows[hi + 2].contains("Recovered so far: $10,289. Greenleaf Apartments paid $6,200"), "{rows:#?}");
        assert!(rows.iter().position(|r| r.contains("In progress: $7,900.")).unwrap() < rows.iter().position(|r| r.contains("things this week")).unwrap());
        // Even with a fourth leak to mention, the whole card fits a 30-row screen.
        assert!(e.more.is_some() && e.height(EMAIL_W) <= 28, "{}", e.height(EMAIL_W));
        // Approved leaks leave the list.
        assert!(e.items.iter().all(|i| i.id != "overdue" && i.id != "supplier-creep"), "{:?}", e.items);
    }

    #[test]
    fn week_two_with_nothing_approved_claims_nothing() {
        let e = email_after(&[], 2);
        assert!(!e.subject.contains("back so far"), "{}", e.subject);
        assert_eq!(e.recap, None);
        assert_eq!(e.ledger.as_deref(), Some("Recovered so far: $0. Nothing approved yet."));
        // Two invoices are still late; Metro's credit has come back, so it asks for nothing.
        assert_eq!(e.items[0].title, "Two customers are up to 55 days late");
        let metro = e.items.iter().find(|i| i.id == "supplier-creep").unwrap();
        assert_eq!((metro.collect, metro.button), (0.0, "Review the quote"));
        assert!(e.subject.starts_with("$7,900 to collect, "), "{}", e.subject);
    }

    #[test]
    fn approving_in_week_one_shows_in_progress_not_recovered() {
        let e = email_after(&["overdue", "supplier-creep"], 1);
        assert_eq!(e.recap, None);
        assert_eq!(e.ledger.as_deref(), Some("Recovered so far: $0. In progress: $18,189."));
        assert!(!e.subject.contains("back so far"), "{}", e.subject);
    }

    #[test]
    fn cards_draw_at_100_by_30_and_smaller_without_panic() {
        let e = email_after(&[], 1);
        let rows = drawn(&e, 100, 30);
        assert!(rows[0].starts_with('╭') && rows.iter().any(|r| r.contains("$18,189 to collect")), "{rows:#?}");
        for (w, h) in [(EMAIL_W, e.height(EMAIL_W)), (100, 30), (30, 8), (4, 2), (1, 1)] {
            drawn(&e, w, h);
        }
        let rows = drawn(&e, EMAIL_W, e.height(EMAIL_W));
        assert!(rows.last().unwrap().starts_with('╰'), "fits its own height: {rows:#?}");
        // The command, a blank line, the card, a blank line and the prompt fit in 30 rows.
        assert!(e.height(EMAIL_W) <= 26, "{}", e.height(EMAIL_W));
        assert!(rows.iter().all(|r| r.chars().count() == EMAIL_W as usize), "{rows:#?}");
        let r = records(1);
        let a = alert(&r, &scan(&r, &Connected::default()), &State::default()).unwrap();
        for (w, h) in [(ALERT_W, a.height(ALERT_W)), (100, 30), (20, 4), (1, 1)] {
            drawn(&a, w, h);
        }
    }

    #[test]
    fn email_buttons_sit_against_the_right_edge() {
        let e = email_after(&[], 1);
        let rows = drawn(&e, EMAIL_W, e.height(EMAIL_W));
        for label in ["Send reminders", "Ask for a credit", "Review", "See all"] {
            let row = rows.iter().find(|r| r.contains(&format!("  {label}  "))).expect(label);
            assert!(row.ends_with(&format!("  {label}   │")), "{row}");
        }
    }

    #[test]
    fn alert_fires_in_week_one_with_the_real_overcharge() {
        let r = records(1);
        let leaks = scan(&r, &Connected::default());
        let a = alert(&r, &leaks, &State::default()).expect("B-1802 pays Friday, over quote");
        assert_eq!(a.bill, "B-1802");
        assert!((a.over - 202.0).abs() < 0.005, "{}", a.over);
        assert_eq!(a.title(), "Metro Supply bill B-1802 is $202 over quote.");
        assert_eq!(a.body(), "It's set to pay Friday.");
        assert_eq!(a.held(), "Held B-1802 (simulated). It won't pay Friday. Waiting on Metro Supply.");
        assert_eq!(a.paid(), "B-1802 pays Friday as planned (simulated). The Metro Supply overcharge stays on your list.");
        let rows = drawn(&a, ALERT_W, a.height(ALERT_W));
        assert!(rows[1].contains("Profit check") && rows[1].ends_with("now │"), "{rows:#?}");
        let buttons = rows.iter().find(|r| r.contains("Hold and ask for credit")).expect("buttons");
        assert!(buttons.contains("Pay it") && buttons.starts_with("│   Hold") && buttons.ends_with("Why?   │"), "{buttons}");
    }

    #[test]
    fn alert_stops_once_answered() {
        let r = records(1);
        let leaks = scan(&r, &Connected::default());
        let a = alert(&r, &leaks, &State::default()).unwrap();
        for act in [AlertAction::Held, AlertAction::Paid] {
            let mut st = State::default();
            actions::alert(&mut st, &a, act);
            assert_eq!(st.log.last().unwrap().title, "Metro Supply bill B-1802, $202 over quote", "{act:?}");
            assert_eq!(alert(&r, &leaks, &st), None, "{act:?}");
            // Paying lets the bill go; the leak itself stays open.
            assert_eq!(st.status("supplier-creep"), None);
        }
    }

    #[test]
    fn no_alert_when_supplier_creep_is_dismissed() {
        let r = records(1);
        let leaks = scan(&r, &Connected::default());
        let mut st = State::default();
        actions::dismiss(&mut st, leaks.iter().find(|l| l.id == "supplier-creep").unwrap(), "Metro's fine.");
        assert_eq!(alert(&r, &leaks, &st), None);
        // Approving the note doesn't silence it: the bill would still pay too much.
        let mut st = State::default();
        actions::approve(&mut st, leaks.iter().find(|l| l.id == "supplier-creep").unwrap(), &r.business);
        assert!(alert(&r, &leaks, &st).is_some());
    }

    #[test]
    fn no_alert_in_week_two() {
        // B-1802 paid on December 4, before the week of December 8.
        let r = records(2);
        let leaks = scan(&r, &Connected::default());
        let mut st = State::default();
        actions::next_week(&mut st);
        assert_eq!(alert(&r, &leaks, &st), None);
    }

    /// Week one's records with B-1802 set to pay `days` after the as-of date.
    fn alert_paying_in(days: i64) -> Option<Alert> {
        let mut r = records(1);
        let day = r.business.as_of + chrono::Duration::days(days);
        for s in &mut r.scheduled {
            s.pay_on = day;
        }
        let leaks = scan(&r, &Connected::default());
        alert(&r, &leaks, &State::default())
    }

    #[test]
    fn alert_only_within_the_coming_week() {
        assert!(alert_paying_in(0).is_some(), "today");
        assert_eq!(alert_paying_in(7).map(|a| a.when), Some("next Tuesday".into()));
        assert_eq!(alert_paying_in(8), None, "more than 7 days out");
        assert_eq!(alert_paying_in(30), None, "a month out");
        assert_eq!(alert_paying_in(-1), None, "already paid yesterday");
    }

    #[test]
    fn why_still_points_at_the_finding_once_answered() {
        let r = records(1);
        let leaks = scan(&r, &Connected::default());
        let mut st = State::default();
        let a = alert(&r, &leaks, &st).unwrap();
        actions::alert(&mut st, &a, AlertAction::Held);
        assert_eq!(alert(&r, &leaks, &st), None);
        assert_eq!(alert_leak(&leaks, &st), Some("supplier-creep"));
        actions::dismiss(&mut st, leaks.iter().find(|l| l.id == "supplier-creep").unwrap(), "Fine.");
        assert_eq!(alert_leak(&leaks, &st), None);
    }

    #[test]
    fn no_alert_when_the_bill_is_at_quote() {
        let mut r = records(1);
        for s in &mut r.scheduled {
            let q = r.quotes.iter().find(|q| q.sku == s.sku && q.quote_id == "Q-2026-031").unwrap();
            s.unit_price = q.unit_price;
        }
        let leaks = scan(&r, &Connected::default());
        assert_eq!(alert(&r, &leaks, &State::default()), None);
    }

    #[test]
    fn a_confirmed_card_rate_asks_for_the_old_rate() {
        let r = records(1);
        let guess = scan(&r, &Connected::default());
        let sure = scan(&r, &Connected { processor: true });
        let card = |leaks: &[Leak]| button(leaks.iter().find(|l| l.id == "card-rate").unwrap());
        assert_eq!(card(&guess), "Confirm the rate");
        assert_eq!(card(&sure), "Ask for the old rate");
    }

    #[test]
    fn days_read_like_a_person() {
        let d = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        assert_eq!(when(d(1), d(1)), "today");
        assert_eq!(when(d(2), d(1)), "tomorrow");
        assert_eq!(when(d(4), d(1)), "Friday");
        assert_eq!(when(d(8), d(1)), "next Tuesday");
    }
}
