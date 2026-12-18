//! Terminal rendering. Color, tables and pacing so a scan reads like a product,
//! not a log dump.

use crate::data::Records;
use crate::draft::Draft;
use crate::ledger::{waiting_on, Ledger};
use crate::model::*;
use crate::state::{EventKind, State, Status};
use comfy_table::{LineStyle, TableStyle, Attribute, Cell, CellAlignment, Color, ContentArrangement, Table};
use paint::Paint;
use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

/// Whether output gets color. Off with NO_COLOR or when stdout is not a terminal.
static COLOR: AtomicBool = AtomicBool::new(true);

/// Call once at startup, before anything is printed.
pub fn init_color() {
    let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
    COLOR.store(std::io::stdout().is_terminal() && !no_color, Ordering::Relaxed);
}

fn color() -> bool {
    COLOR.load(Ordering::Relaxed)
}

/// owo-colors styles, applied only when color is on. Plain text otherwise.
mod paint {
    use owo_colors::{OwoColorize, Style};
    use std::fmt::Display;

    fn paint<T: Display + ?Sized>(v: &T, s: Style) -> String {
        if super::color() { v.style(s).to_string() } else { v.to_string() }
    }

    pub trait Paint: Display {
        fn bold(&self) -> String { paint(self, Style::new().bold()) }
        fn dimmed(&self) -> String { paint(self, Style::new().dimmed()) }
        fn green(&self) -> String { paint(self, Style::new().green()) }
        fn yellow(&self) -> String { paint(self, Style::new().yellow()) }
        fn cyan(&self) -> String { paint(self, Style::new().cyan()) }
        fn black(&self) -> String { paint(self, Style::new().black()) }
        fn on_green(&self) -> String { paint(self, Style::new().on_green()) }
        fn on_yellow(&self) -> String { paint(self, Style::new().on_yellow()) }
        fn on_bright_black(&self) -> String { paint(self, Style::new().on_bright_black()) }
    }

    impl<T: Display + ?Sized> Paint for T {}
}

/// A table that drops its cell colors when color is off.
fn table() -> Table {
    let mut t = Table::new();
    if !color() {
        t.force_no_tty();
    }
    t
}

/// Header rule and a closing rule, no lines between rows.
const STYLE: TableStyle = TableStyle::new()
    .header_separator(LineStyle::none().fill('─').junction('─'))
    .bottom_border(LineStyle::none().fill('─').junction('─'));

pub fn interactive() -> bool {
    std::io::stdout().is_terminal() && std::env::var("LEAKS_FAST").is_err()
}

/// Multiplies every pause, stored as f64 bits. 1.0 is normal; 0 means no pauses at all.
static PACE: AtomicU64 = AtomicU64::new(1.0f64.to_bits());

pub fn set_pace(pace: f64) {
    let pace = if pace.is_finite() && pace > 0.0 { pace } else { 0.0 };
    PACE.store(pace.to_bits(), Ordering::Relaxed);
}

fn sleep_paced(ms: u64) {
    std::io::stdout().flush().ok();
    let pace = f64::from_bits(PACE.load(Ordering::Relaxed));
    if pace > 0.0 {
        std::thread::sleep(Duration::from_secs_f64(ms as f64 * pace / 1000.0));
    }
}

/// A beat between lines, only on a terminal (and not with LEAKS_FAST).
fn pause(ms: u64) {
    if interactive() {
        sleep_paced(ms);
    }
}

/// A reading pause for the scripted demo. Paced, on a terminal or not.
pub fn hold(ms: u64) {
    sleep_paced(ms);
}

/// One line that says what the next step of the demo shows.
pub fn caption(text: &str) {
    println!();
    println!("  {} {}", "▸".cyan(), text.bold());
    println!();
    hold(900);
}

pub fn header(r: &Records) {
    let b = &r.business;
    let title = format!(" {} ", "PROFIT LEAKS".bold());
    println!();
    println!("  {}{}", "▍".green(), title.on_bright_black());
    println!(
        "  {}  {}",
        b.name.bold(),
        format!("{} · {} people · 12 months to {}", b.trade, b.employees, b.as_of.format("%b %-d, %Y")).dimmed()
    );
    println!();
}

/// `leaks` with no command: what it does and what to try.
pub fn welcome() {
    println!("  Finds where the business is losing money, shows the proof, and drafts the fix.");
    println!();
    let try_these = [
        ("leaks demo", "Watch the whole loop, with captions"),
        ("leaks ui", "Work through the leaks yourself"),
        ("leaks scan", "Every leak found, ranked by dollars"),
        ("leaks brief", "This week's top three"),
    ];
    for (cmd, what) in try_these {
        println!("  {}  {}", format!("{cmd:<12}").cyan(), what);
    }
    println!();
    println!("  {}", "Every command: leaks --help".dimmed());
    println!();
}

pub fn scanning(r: &Records, s: &State) {
    let steps = [
        (r.transactions.len(), "bank transactions"),
        (r.bills.len(), "supplier bill lines"),
        (r.invoices.len(), "customer invoices"),
        (r.jobs.len(), "jobs"),
        (r.quotes.len(), "quote lines"),
    ];
    for (n, label) in steps {
        if interactive() {
            print!("  {} ", "·".dimmed());
            pause(110);
            print!("\r");
        }
        println!("  {} {:>6} {}", "✓".green(), count(n), label.dimmed());
    }
    if s.is_connected("processor") {
        println!("  {} {:>6} {}", "✓".green(), r.processor.len(), "processor statements (connected)".dimmed());
    } else {
        println!("  {} {:>6} {}", "○".dimmed(), "", "card processor not connected".dimmed());
    }
    pause(250);
    println!();
}

fn badge(c: Confidence) -> String {
    match c {
        Confidence::Confirmed => " CONFIRMED ".black().on_green(),
        Confidence::WorthALook => " WORTH A LOOK ".black().on_yellow(),
    }
}

pub(crate) fn impact(l: &Leak) -> String {
    match (l.outstanding, l.credit) {
        (Some(o), _) => format!("{} owed", dollars(o)),
        (None, Some(c)) if l.annual > 0.0 => format!("{} + {}/yr", dollars(c), money_round(l.annual)),
        _ => format!("{}/yr", money_round(l.annual)),
    }
}

fn bar(v: f64, max: f64, width: usize) -> String {
    let n = ((v / max) * width as f64).round().max(1.0) as usize;
    "━".repeat(n.min(width))
}

pub fn scan_table(leaks: &[Leak], s: &State, books: &Ledger) {
    let live = leaks.iter().filter(|l| s.status(&l.id) != Some(&Status::Dismissed));
    let max = live.map(|l| l.weight()).fold(1.0, f64::max);
    // One line per leak at 100 columns: no wrapping, so the widths are fixed by content.
    let mut t = table();
    t.load_style(STYLE).set_content_arrangement(ContentArrangement::Disabled);
    t.set_header(["#", "Leak", "Impact", "", "Status"].map(|h| Cell::new(h).add_attribute(Attribute::Dim)));
    for (i, l) in leaks.iter().enumerate() {
        let tone = if l.confidence == Confidence::Confirmed { Color::Green } else { Color::Yellow };
        let row = match s.status(&l.id) {
            Some(Status::Dismissed) => {
                let dim = |c: Cell| c.fg(Color::DarkGrey).add_attribute(Attribute::Dim);
                vec![
                    dim(Cell::new(i + 1)),
                    dim(Cell::new(&l.title)),
                    dim(Cell::new(impact(l)).set_alignment(CellAlignment::Right)),
                    dim(Cell::new("")),
                    dim(Cell::new("dismissed")),
                ]
            }
            status => vec![
                Cell::new(i + 1).add_attribute(Attribute::Dim),
                Cell::new(&l.title),
                Cell::new(impact(l)).set_alignment(CellAlignment::Right).add_attribute(Attribute::Bold),
                Cell::new(bar(l.weight(), max, 6)).fg(tone),
                match status {
                    // Who it waits on is spelled out under the table; the full name won't fit at 100 columns.
                    Some(_) => Cell::new("waiting"),
                    None => Cell::new(match l.confidence {
                        Confidence::Confirmed => "confirmed",
                        Confidence::WorthALook => "worth a look",
                    })
                    .fg(tone),
                },
            ],
        };
        t.add_row(row);
    }
    for line in t.to_string().lines() {
        println!("  {line}");
        pause(35);
    }
    for (i, l) in leaks.iter().enumerate() {
        match s.status(&l.id) {
            Some(Status::Dismissed) => {
                let why = &s.actions[&l.id].note;
                let lines = if why.is_empty() {
                    vec![format!("#{} dismissed", i + 1)]
                } else {
                    wrapped_note(&format!("#{} dismissed: ", i + 1), why)
                };
                for line in lines {
                    println!("  {}", line.dimmed());
                }
            }
            Some(Status::Approved) => println!("  {}", format!("#{} approved, {}", i + 1, waiting_on(l)).dimmed()),
            None => {}
        }
    }
    println!();
    println!("  {} {}", "Σ".green().bold(), open_total(leaks, s).bold());
    println!("  {}", ledger_line(books));
    println!();
    println!("  {}", "Inspect one:  leaks show 1      Weekly view:  leaks brief".dimmed());
    println!();
}

/// The weekly brief: a greeting, then the box.
pub fn brief(r: &Records, leaks: &[Leak], s: &State) {
    println!("  {}", r.business.greeting());
    println!();
    brief_box(r, leaks, s);
}

/// The brief without the greeting, for the second look in `leaks demo`.
pub fn brief_box(r: &Records, leaks: &[Leak], s: &State) {
    let open: Vec<&Leak> = leaks
        .iter()
        .filter(|l| s.status(&l.id).is_none())
        .take(3)
        .collect();
    let w = 64;
    let rule = "─".repeat(w);
    println!("  {}", format!("╭{rule}╮").dimmed());
    let line = |txt: String, raw_len: usize| {
        let pad = w.saturating_sub(raw_len + 2);
        println!("  {} {}{} {}", "│".dimmed(), txt, " ".repeat(pad), "│".dimmed());
    };
    let title = brief_title(&open);
    line(title.bold(), title.chars().count());
    let sub = format!("{} · week of {}", r.business.name, r.business.as_of.format("%b %-d"));
    line(sub.dimmed(), sub.chars().count());
    line(String::new(), 0);
    for (i, l) in open.iter().enumerate() {
        let n = leaks.iter().position(|x| x.id == l.id).unwrap() + 1;
        for (j, chunk) in wrap(&l.headline, w - 6).iter().enumerate() {
            let lead = if j == 0 { format!("{}.", i + 1) } else { "  ".into() };
            line(format!("{} {}", lead.green().bold(), chunk), chunk.chars().count() + 3);
        }
        let meta = format!("   {} · {}", impact(l), match l.confidence {
            Confidence::Confirmed => "confirmed",
            Confidence::WorthALook => "worth a look",
        });
        line(meta.dimmed(), meta.chars().count());
        let actions = if l.connect_to_confirm.is_some() {
            format!("   [ leaks connect processor ]  [ leaks show {n} ]")
        } else {
            format!("   [ leaks draft {n} ]  [ leaks show {n} ]")
        };
        line(actions.cyan(), actions.chars().count());
        line(String::new(), 0);
        pause(160);
    }
    let books = crate::ledger::ledger(r, leaks, s);
    if books.line().chars().count() <= w - 2 {
        line(ledger_line(&books), books.line().chars().count());
    } else {
        // Too long for one line in the box: one figure per line.
        for (txt, back) in books.parts() {
            let n = txt.chars().count();
            line(if back { txt.green() } else { txt }, n);
        }
    }
    println!("  {}", format!("╰{rule}╯").dimmed());
    println!();
}

/// "Recovered so far: $10,289 · In progress: $7,900". Money back is green, money
/// still coming is plain, and a line with nothing in it is dim.
pub fn ledger_line(books: &Ledger) -> String {
    let parts = books.parts();
    if parts.is_empty() {
        return books.line().dimmed();
    }
    let parts: Vec<String> = parts.into_iter().map(|(txt, back)| if back { txt.green() } else { txt }).collect();
    parts.join(&" · ".dimmed())
}

/// `leaks next-week`: what came in, then the books.
pub fn next_week(r: &Records, arrived: &[String], books: &Ledger) {
    ok(&format!("Moved to the week of {}.", r.business.as_of.format("%b %-d")));
    if arrived.is_empty() {
        note("  Nothing new came in.");
    }
    for chunk in wrap(&arrived.join(" "), 94) {
        println!("    {chunk}");
    }
    println!();
    println!("  {}", ledger_line(books));
}

/// Every open leak, added the way each one's own line shows it. `leaks ui` uses this too.
pub(crate) fn open_total(leaks: &[Leak], s: &State) -> String {
    shown_totals(leaks.iter().filter(|l| s.status(&l.id).is_none())).line()
}

/// "3 leaks this week: $14,100 to collect · $3,750 a year to stop". The figures are
/// the sum of what each leak's own line shows. `leaks ui` uses this too.
pub(crate) fn brief_title(open: &[&Leak]) -> String {
    let noun = if open.len() == 1 { "leak" } else { "leaks" };
    format!("{} {noun} this week: {}", open.len(), shown_totals(open.iter().copied()).line())
}

pub(crate) fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in s.split_whitespace() {
        let cur = out.last_mut().unwrap();
        if !cur.is_empty() && cur.chars().count() + word.chars().count() + 1 > width {
            out.push(word.to_string());
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(word);
        }
    }
    out
}

fn section(name: &str) {
    println!();
    println!("  {}", name.to_uppercase().dimmed().bold());
}

/// What the owner did with a leak, the way `leaks ui` says it in the detail pane.
fn action_line(l: &Leak, a: &crate::state::Action) -> String {
    let when = a.at.format("%b %-d %H:%M");
    match a.status {
        Status::Approved => {
            let who = waiting_on(l);
            let mut c = who.chars();
            let who: String = c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default();
            format!("Fix approved {when}. Nothing was sent. {who}.")
        }
        Status::Dismissed if a.note.is_empty() => format!("Dismissed {when}"),
        Status::Dismissed => format!("Dismissed {when}: {}", a.note),
    }
}

pub fn show(n: usize, l: &Leak, s: &State, all: bool) {
    show_with(n, l, s, false, all);
}

/// `demo` shows only the first evidence table and holds after each part,
/// so it can be read before it scrolls off a 30-row screen.
pub fn show_with(n: usize, l: &Leak, s: &State, demo: bool, all: bool) {
    let beat = |ms| if demo { hold(ms) };
    println!("  {} {}", format!("#{n}").dimmed(), l.title.bold());
    println!("  {}  {}", badge(l.confidence), impact(l).bold());
    if let Some(a) = s.actions.get(&l.id) {
        println!("  {}", action_line(l, a).dimmed());
    }
    println!();
    for chunk in wrap(&l.headline, 76) {
        println!("  {chunk}");
    }
    let chart = l.chart.as_ref().map(|c| chart_lines(c, l.confidence, CHART_W)).unwrap_or_default();
    if !chart.is_empty() {
        println!();
        for line in chart {
            println!("  {line}");
        }
    }
    // The chart is the point of this step, so it gets a longer look.
    beat(if l.chart.is_some() { 4000 } else { 1500 });

    section("How it was found");
    for (i, step) in l.logic.iter().enumerate() {
        let lead = format!("{}. ", i + 1);
        for (j, chunk) in wrap(step, 98 - lead.len()).iter().enumerate() {
            let head = if j == 0 { lead.dimmed() } else { " ".repeat(lead.len()) };
            println!("  {head}{chunk}");
        }
        pause(60);
    }
    beat(3500);

    for e in l.evidence.iter().take(if demo { 1 } else { usize::MAX }) {
        section(&e.title);
        let mut t = table();
        t.load_style(STYLE).set_content_arrangement(ContentArrangement::Dynamic);
        t.set_header(e.headers.iter().map(|h| Cell::new(h).add_attribute(Attribute::Dim)));
        let (rows, hidden) = e.visible(all);
        for row in rows {
            t.add_row(row.iter().map(|c| {
                let cell = Cell::new(c);
                if c.starts_with('$') || c.ends_with('%') { cell.set_alignment(CellAlignment::Right) } else { cell }
            }));
        }
        for line in t.to_string().lines() {
            println!("  {line}");
        }
        if hidden > 0 {
            println!("  {}", format!("+ {hidden} more lines, all counted in the math below").dimmed());
        }
        pause(120);
    }
    beat(2500);

    section("The math");
    let wlabel = l.math.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
    for (i, (k, v)) in l.math.iter().enumerate() {
        let last = i == l.math.len() - 1;
        let val = if last { v.bold().green() } else { v.clone() };
        println!("  {}  {val}", format!("{k:<wlabel$}").dimmed());
    }

    section("Confidence");
    for chunk in wrap(&l.confidence_reason, 76) {
        println!("  {chunk}");
    }

    section("If you approve");
    for step in &l.next_steps {
        println!("  {} {step}", "→".cyan());
    }
    println!();
    if let Some(src) = &l.connect_to_confirm {
        println!("  {}", format!("Confirm it:  leaks connect {src}").cyan());
    } else {
        println!("  {}", format!("Next:  leaks draft {n}    leaks dismiss {n} --reason \"...\"").cyan());
    }
    println!();
}

/// Chart width in `leaks show`, the same as the detail pane in `leaks ui`.
const CHART_W: u16 = 96;

/// The chart drawn the way `leaks ui` draws it, then printed a row at a time.
/// Colors go through `Paint`, so NO_COLOR and pipes get plain text. Empty when
/// `width` is too narrow to draw it.
fn chart_lines(c: &crate::chart::Chart, confidence: Confidence, width: u16) -> Vec<String> {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color as Tui, Modifier};
    let tone = if confidence == Confidence::Confirmed { Tui::Green } else { Tui::Yellow };
    let area = Rect::new(0, 0, width, c.height(width));
    let mut buf = Buffer::empty(area);
    c.render(area, &mut buf, tone);
    let paint = |run: &str, fg: Tui, m: Modifier| -> String {
        match fg {
            Tui::Green => run.green(),
            Tui::Yellow => run.yellow(),
            _ if fg == Tui::DarkGray || m.contains(Modifier::DIM) => run.dimmed(),
            _ => run.to_string(),
        }
    };
    (0..area.height)
        .map(|y| {
            let mut out = String::new();
            let mut run = String::new();
            let mut style = (Tui::Reset, Modifier::empty());
            for x in 0..area.width {
                let cell = &buf[(x, y)];
                let s = (cell.fg, cell.modifier);
                if s != style && !run.is_empty() {
                    out.push_str(&paint(&run, style.0, style.1));
                    run.clear();
                }
                style = s;
                run.push_str(cell.symbol());
            }
            let rest = run.trim_end().to_string();
            out.push_str(&paint(&rest, style.0, style.1));
            out.trim_end().to_string()
        })
        .collect()
}

pub fn draft(n: usize, l: &Leak, d: &Draft) {
    println!("  {} {}", format!("#{n}").dimmed(), format!("Draft: {}", l.title).bold());
    println!("  {}", crate::draft::byline(d).dimmed());
    if let Some(n) = &d.note {
        println!("  {}", n.dimmed());
    }
    println!();
    let w = 70;
    println!("  {}", format!("┌{}┐", "─".repeat(w)).dimmed());
    let row = |label: &str, v: &str| {
        let txt = format!("{label:<9}{v}");
        let pad = w.saturating_sub(txt.chars().count() + 2);
        println!("  {} {}{} {}", "│".dimmed(), txt, " ".repeat(pad), "│".dimmed());
    };
    row("To:", &d.to);
    row("Subject:", &d.subject);
    println!("  {}", format!("├{}┤", "─".repeat(w)).dimmed());
    for para in d.body.lines() {
        let lines = if para.trim().is_empty() { vec![String::new()] } else { wrap(para, w - 4) };
        for chunk in lines {
            let pad = w.saturating_sub(chunk.chars().count() + 2);
            println!("  {} {}{} {}", "│".dimmed(), chunk, " ".repeat(pad), "│".dimmed());
            pause(18);
        }
    }
    println!("  {}", format!("└{}┘", "─".repeat(w)).dimmed());
    if !d.goes_to.is_empty() {
        section("Goes to");
        println!("  {}", "Each customer gets their own email, with only their invoice.".dimmed());
        let wname = d.goes_to.iter().map(|(who, _)| who.chars().count()).max().unwrap_or(0);
        for (who, what) in &d.goes_to {
            println!("  {who:<wname$}  {what}");
        }
    }
    println!();
    println!("  {}", "Nothing is sent until you approve it.".dimmed());
    println!("  {}", format!("Approve:  leaks approve {n}      Not right:  leaks dismiss {n} --reason \"...\"").cyan());
    println!();
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Counts every event on record, not unique leaks. Factual only.
pub fn log_summary(st: &State) -> String {
    let n = |k: EventKind| st.log.iter().filter(|e| e.kind == k).count();
    format!(
        "{} approved, {} dismissed, {} connected.",
        plural(n(EventKind::Approved), "fix", "fixes"),
        n(EventKind::Dismissed),
        plural(n(EventKind::Connected), "source", "sources"),
    )
}

/// `prefix` then `text`, wrapped so every printed line (2-space indent included) stays within
/// 100 columns. Continuation lines align under the start of the text.
fn wrapped_note(prefix: &str, text: &str) -> Vec<String> {
    let lead = prefix.chars().count();
    let pad = " ".repeat(lead);
    wrap(text, 98usize.saturating_sub(lead).max(20))
        .into_iter()
        .enumerate()
        .map(|(i, chunk)| if i == 0 { format!("{prefix}{chunk}") } else { format!("{pad}{chunk}") })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Plain,
    Dim,
    Green,
    Bold,
}

/// One printed line of the log: an optional rail mark (`●` on an event's first line, `│`
/// below it) and text in tones. No rail means the line starts at the indent.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TLine {
    pub rail: Option<char>,
    pub tone: Tone,
    pub segs: Vec<(String, Tone)>,
}

#[cfg(test)]
impl TLine {
    fn plain(&self) -> String {
        let text: String = self.segs.iter().map(|(t, _)| t.as_str()).collect();
        match self.rail {
            Some(c) if text.is_empty() => c.to_string(),
            Some(c) => format!("{c}  {text}"),
            None => text,
        }
    }
}

fn amount_text(e: &crate::state::Event) -> String {
    match (e.collect > 0.0, e.per_year > 0.0) {
        (true, true) => format!("{} + {}/yr", dollars(e.collect), money_round(e.per_year)),
        (true, false) => dollars(e.collect),
        (false, true) => format!("{}/yr", money_round(e.per_year)),
        (false, false) => String::new(),
    }
}

/// The log as a vertical timeline, oldest first. Pure so the wording and layout can be
/// tested. Every printed line (2-space indent, rail and gap included) fits in 100 columns.
pub(crate) fn log_lines(st: &State) -> Vec<TLine> {
    let seg = |t: &str, tone| (t.to_string(), tone);
    let line = |rail, tone, segs| TLine { rail, tone, segs };
    if st.log.is_empty() {
        return vec![line(None, Tone::Dim, vec![seg("Nothing on record yet.", Tone::Dim)])];
    }
    // 2 indent + rail + 2 gap leaves 95 columns of text.
    const TEXT: usize = 95;
    let mut out: Vec<TLine> = Vec::new();
    for (i, e) in st.log.iter().enumerate() {
        if i > 0 {
            out.push(line(Some('│'), Tone::Dim, vec![]));
        }
        let (what, tone) = match e.kind {
            EventKind::Approved => ("Approved", Tone::Green),
            EventKind::Dismissed => ("Dismissed", Tone::Dim),
            EventKind::Connected => ("Connected", Tone::Green),
            EventKind::NextWeek => ("Next week", Tone::Dim),
            EventKind::Held => ("Held", Tone::Plain),
            EventKind::Paid => ("Paid", Tone::Dim),
        };
        out.push(line(Some('●'), tone, vec![seg(&e.at.format("%b %-d %H:%M").to_string(), Tone::Dim), seg("  ", Tone::Plain), seg(what, tone)]));
        // The log stores the source id ("processor"); show its name.
        let title = if e.kind == EventKind::Connected && e.title == "processor" { "Card processor" } else { e.title.as_str() };
        let amount = amount_text(e);
        let mut head = vec![seg(title, Tone::Bold)];
        if !amount.is_empty() {
            head.push(seg("  ", Tone::Plain));
            head.push(seg(&amount, Tone::Dim));
        }
        out.push(line(Some('│'), Tone::Dim, head));
        if !e.reason.is_empty() {
            for chunk in wrap(&format!("\"{}\"", e.reason), TEXT) {
                out.push(line(Some('│'), Tone::Dim, vec![seg(&chunk, Tone::Dim)]));
            }
        }
    }
    out.push(line(None, Tone::Dim, vec![]));
    out.push(line(None, Tone::Dim, vec![seg(&log_summary(st), Tone::Dim)]));
    out
}

pub fn log(st: &State) {
    for l in log_lines(st) {
        let body: String = l
            .segs
            .iter()
            .map(|(t, tone)| match tone {
                Tone::Plain => t.clone(),
                Tone::Dim => t.dimmed(),
                Tone::Green => t.green(),
                Tone::Bold => t.bold(),
            })
            .collect();
        match l.rail {
            Some(c) => {
                let mark = c.to_string();
                let mark = if l.tone == Tone::Green { mark.green() } else { mark.dimmed() };
                if l.segs.is_empty() { println!("  {mark}") } else { println!("  {mark}  {body}") }
            }
            None if l.segs.is_empty() => println!(),
            None => println!("  {body}"),
        }
    }
    println!();
}

pub fn approved(n: usize, l: &Leak) {
    ok(&format!("Approved fix for #{n}: {}", l.title));
    for step in &l.next_steps {
        note(&format!("  → {step}"));
    }
}

pub fn dismissed(n: usize, l: &Leak) {
    ok(&format!("Dismissed #{n}: {}", l.title));
    note("  Logged with your reason.");
}

/// `after` is the scan with the source connected.
pub fn connected(source: &str, statements: usize, after: &[Leak]) {
    ok(&format!("Connected {source} (read-only). {statements} monthly statements imported."));
    if let Some((n, l)) = after.iter().enumerate().find(|(_, l)| l.id == "card-rate") {
        for chunk in wrap(&connected_note(n + 1, l), 94) {
            note(&format!("  {chunk}"));
        }
    }
}

/// "#3 Your card processing rate went up. Now confirmed from processor statements. ..."
fn connected_note(n: usize, l: &Leak) -> String {
    let mut reason = l.confidence_reason.chars();
    let first = reason.next().map(|c| c.to_lowercase().to_string()).unwrap_or_default();
    format!("#{n} {}. Now {first}{}", l.title, reason.as_str())
}

pub fn ok(msg: &str) {
    println!("  {} {msg}", "✓".green());
}

pub fn note(msg: &str) {
    println!("  {}", msg.dimmed());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Records;
    use crate::detect::{scan, Connected};

    #[test]
    fn impact_shows_credit_and_yearly_together() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let leaks = scan(&Records::load(&dir, 1).unwrap(), &Connected::default());
        let get = |id: &str| leaks.iter().find(|l| l.id == id).unwrap();
        assert_eq!(impact(get("supplier-creep")), "$4,089 + $6,470/yr");
        assert_eq!(impact(get("overdue")), "$14,100 owed");
        assert_eq!(impact(get("duplicate-scheduling")), "$950/yr");
    }

    fn ev(kind: EventKind, title: &str) -> crate::state::Event {
        crate::state::Event { at: chrono::Local::now(), kind, leak_id: None, title: title.into(), collect: 0.0, per_year: 0.0, reason: String::new() }
    }

    #[test]
    fn log_summary_counts_and_pluralizes() {
        let st = State { log: vec![ev(EventKind::Approved, "a"), ev(EventKind::Connected, "processor")], ..Default::default() };
        assert_eq!(log_summary(&st), "1 fix approved, 0 dismissed, 1 source connected.");
        let st = State { log: vec![ev(EventKind::Approved, "a"), ev(EventKind::Approved, "b"), ev(EventKind::Dismissed, "c"), ev(EventKind::Connected, "x")], ..Default::default() };
        assert_eq!(log_summary(&st), "2 fixes approved, 1 dismissed, 1 source connected.");
    }

    fn plain(st: &State) -> Vec<String> {
        log_lines(st).iter().map(TLine::plain).collect()
    }

    #[test]
    fn long_reason_wraps_within_100_columns_and_survives() {
        let reason = "We use both scheduling tools on purpose because the field crew lives in one and the office lives in the other, and the owner wants the old calendar kept until the spring season is over for good.";
        assert!(reason.len() > 190);
        let mut e = ev(EventKind::Dismissed, "dup");
        e.reason = reason.into();
        let lines = plain(&State { log: vec![e], ..Default::default() });
        assert!(lines.iter().all(|l| l.chars().count() + 2 <= 100), "{lines:?}");
        let joined = lines[2..].iter().take_while(|l| !l.is_empty() && l.starts_with('│')).map(|l| l.trim_start_matches('│').trim()).collect::<Vec<_>>().join(" ");
        assert_eq!(joined, format!("\"{reason}\""));
    }

    #[test]
    fn timeline_has_one_dot_per_event_linked_by_rails() {
        let at = chrono::Local::now();
        let stamp = at.format("%b %-d %H:%M");
        let mut a = ev(EventKind::Approved, "Metro Supply is billing above its quote");
        a.collect = 4_089.08;
        a.per_year = 6_470.0;
        let mut c = ev(EventKind::Connected, "processor");
        c.reason = String::new();
        let mut d = ev(EventKind::Dismissed, "Two scheduling tools");
        d.per_year = 950.0;
        d.reason = "We use both on purpose.".into();
        let mut o = ev(EventKind::Approved, "3 invoices are more than 30 days late");
        o.collect = 14_100.0;
        let st = State { log: vec![o, a, c, d], ..Default::default() };
        let lines = plain(&st);
        assert_eq!(
            lines,
            vec![
                format!("●  {stamp}  Approved"),
                "│  3 invoices are more than 30 days late  $14,100".to_string(),
                "│".to_string(),
                format!("●  {stamp}  Approved"),
                "│  Metro Supply is billing above its quote  $4,089 + $6,470/yr".to_string(),
                "│".to_string(),
                format!("●  {stamp}  Connected"),
                "│  Card processor".to_string(),
                "│".to_string(),
                format!("●  {stamp}  Dismissed"),
                "│  Two scheduling tools  $950/yr".to_string(),
                "│  \"We use both on purpose.\"".to_string(),
                String::new(),
                "2 fixes approved, 1 dismissed, 1 source connected.".to_string(),
            ]
        );
        let tones: Vec<Tone> = log_lines(&st).iter().filter(|l| l.rail == Some('●')).map(|l| l.tone).collect();
        assert_eq!(tones, [Tone::Green, Tone::Green, Tone::Green, Tone::Dim]);
    }

    #[test]
    fn connected_note_reads_plainly() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let leaks = scan(&Records::load(&dir, 1).unwrap(), &Connected { processor: true });
        let (n, l) = leaks.iter().enumerate().find(|(_, l)| l.id == "card-rate").unwrap();
        assert_eq!(
            connected_note(n + 1, l),
            "#3 Your card processing rate went up. Now confirmed from processor statements. New fee lines since June: network access fee 0.35%; platform fee; PCI fee."
        );
    }

    /// Reads the figures back off a leak's own line: "$4,089 + $6,470/yr" is $4,089 to
    /// collect and $6,470 a year. Returns (collect, per year).
    fn shown_parts(l: &Leak) -> (f64, f64) {
        let dollars = |s: &str| s.trim_start_matches('$').replace(',', "").parse::<f64>().unwrap();
        let (mut collect, mut yearly) = (0.0, 0.0);
        for part in impact(l).split(" + ") {
            if let Some(v) = part.strip_suffix("/yr") {
                yearly += dollars(v);
            } else {
                collect += dollars(part.trim_end_matches(" owed"));
            }
        }
        (collect, yearly)
    }

    fn sum_line(open: &[&Leak]) -> String {
        let (c, y) = open.iter().map(|l| shown_parts(l)).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
        Totals { collect: c, per_year: y }.line()
    }

    #[test]
    fn brief_headline_adds_up_after_the_demo() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        for week in [1, 2] {
            let r = Records::load(&dir, week).unwrap();
            let mut st = State::default();
            let before = scan(&r, &Connected::default());
            crate::actions::approve(&mut st, before.iter().find(|l| l.id == "supplier-creep").unwrap());
            crate::actions::connect(&mut st, "processor");
            let leaks = scan(&r, &Connected { processor: true });
            crate::actions::dismiss(&mut st, leaks.iter().find(|l| l.id == "duplicate-scheduling").unwrap(), "On purpose.");
            let open: Vec<&Leak> = leaks.iter().filter(|l| st.status(&l.id).is_none()).take(3).collect();
            let title = brief_title(&open);
            assert_eq!(title, format!("3 leaks this week: {}", sum_line(&open)), "week {week}");
            // The case the review caught: $3,320/yr and $430/yr under a $3,760 headline.
            assert!(title.ends_with("$3,750 a year to stop"), "{title}");
        }
    }

    #[test]
    fn brief_headline_counts_owed_money_to_the_dollar() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let leaks = scan(&Records::load(&dir, 1).unwrap(), &Connected::default());
        let open: Vec<&Leak> = leaks.iter().take(3).collect();
        assert_eq!(brief_title(&open), "3 leaks this week: $18,189 to collect · $6,900 a year to stop");
    }

    #[test]
    fn in_progress_equals_the_waiting_rows() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let one = Records::load(&dir, 1).unwrap();
        let mut st = State::default();
        let first = scan(&one, &Connected::default());
        for id in ["overdue", "supplier-creep"] {
            crate::actions::approve(&mut st, first.iter().find(|l| l.id == id).unwrap());
        }
        for week in [1, 2] {
            if week == 2 {
                crate::actions::next_week(&mut st);
            }
            let r = Records::load(&dir, week).unwrap();
            let leaks = scan(&r, &Connected::default());
            let waiting: f64 = leaks.iter().filter(|l| st.status(&l.id) == Some(&Status::Approved)).map(|l| shown_parts(l).0).sum();
            let books = crate::ledger::ledger(&r, &leaks, &st);
            let in_progress = books.parts().into_iter().find_map(|(t, _)| t.strip_prefix("In progress: ").map(String::from));
            assert_eq!(in_progress, Some(dollars(waiting)), "week {week}");
        }
    }

    #[test]
    fn approved_show_line_says_who_it_waits_on() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let leaks = scan(&Records::load(&dir, 1).unwrap(), &Connected::default());
        let l = leaks.iter().find(|l| l.id == "supplier-creep").unwrap();
        let mut st = State::default();
        crate::actions::approve(&mut st, l);
        let when = st.actions[&l.id].at.format("%b %-d %H:%M");
        assert_eq!(action_line(l, &st.actions[&l.id]), format!("Fix approved {when}. Nothing was sent. Waiting on Metro Supply."));
        crate::actions::dismiss(&mut st, l, "Not ours.");
        assert_eq!(action_line(l, &st.actions[&l.id]), format!("Dismissed {when}: Not ours."));
    }

    #[test]
    fn log_amounts_show_owed_money_to_the_dollar() {
        let mut e = ev(EventKind::Approved, "Metro");
        e.collect = 4_089.08;
        e.per_year = 6_466.4;
        assert_eq!(amount_text(&e), "$4,089 + $6,470/yr");
    }

    #[test]
    fn scan_footer_adds_up() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let st = State::default();
        for week in [1, 2] {
            let r = Records::load(&dir, week).unwrap();
            for processor in [false, true] {
                let leaks = scan(&r, &Connected { processor });
                let open: Vec<&Leak> = leaks.iter().collect();
                assert_eq!(open_total(&leaks, &st), sum_line(&open), "week {week}, processor {processor}");
            }
        }
    }

    #[test]
    fn chart_colors_follow_the_gate_and_the_confidence() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let r = Records::load(&dir, 1).unwrap();
        let get = |processor: bool, id: &str| {
            let leaks = scan(&r, &Connected { processor });
            let l = leaks.into_iter().find(|l| l.id == id).unwrap();
            (l.chart.clone().unwrap(), l.confidence)
        };
        let (price, price_c) = get(false, "supplier-creep");
        let (before, before_c) = get(false, "card-rate");
        let (after, after_c) = get(true, "card-rate");
        let joined = |c, conf| chart_lines(c, conf, CHART_W).join("\n");
        // Only this test changes the color switch, and it leaves it on, as it starts.
        COLOR.store(false, Ordering::Relaxed);
        for (c, conf) in [(&price, price_c), (&before, before_c), (&after, after_c)] {
            let out = joined(c, conf);
            assert!(!out.is_empty() && !out.contains('\x1b'), "{out}");
        }
        COLOR.store(true, Ordering::Relaxed);
        let (yellow, green) = ("\x1b[33m", "\x1b[32m");
        let out = joined(&before, before_c);
        assert!(out.contains(yellow) && !out.contains(green), "estimated rate is amber: {out:?}");
        let out = joined(&after, after_c);
        assert!(out.contains(green) && !out.contains(yellow), "confirmed rate is green: {out:?}");
        assert!(joined(&price, price_c).contains(green));
        // Too narrow to draw: no lines at all, not blank ones.
        assert!(chart_lines(&price, price_c, 20).is_empty());
        assert!(chart_lines(&before, before_c, 20).is_empty());
    }

    #[test]
    fn empty_log_says_so() {
        assert_eq!(plain(&State::default()), vec!["Nothing on record yet."]);
    }
}
