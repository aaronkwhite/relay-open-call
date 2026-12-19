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

    /// `v` in `s`, only when color is on.
    pub fn styled<T: Display + ?Sized>(v: &T, s: Style) -> String {
        paint(v, s)
    }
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

/// The start of a demo beat: a clean cut, then where we are ("3 of 10 · Why Metro?")
/// and what it shows. On a terminal the screen is cleared, so every beat starts at the
/// top. Piped, a rule takes its place and nothing but text is written.
pub fn beat(step: &str, caption: &str) {
    if std::io::stdout().is_terminal() {
        print!("\x1b[2J\x1b[H");
    } else {
        println!();
        println!("  {}", BEAT_RULE);
    }
    println!("  {}", step.dimmed());
    println!("  {} {}", "▸".cyan(), caption.bold());
    hold(1500);
}

/// What separates beats when the demo is piped.
const BEAT_RULE: &str = "────────────────────────────────────────────────────────────────────────────────────────────────";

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

/// `leeks` with no command: what it does and what to try.
pub fn welcome() {
    println!("  Finds where the business is losing money, shows the proof, and drafts the fix.");
    println!();
    let try_these = [
        ("leeks demo", "Watch Dan's week, start to finish"),
        ("leeks ui", "Work through the leaks yourself"),
        ("leeks scan", "Every leak found, ranked by dollars"),
        ("leeks brief", "This week's top three"),
    ];
    for (cmd, what) in try_these {
        println!("  {}  {}", format!("{cmd:<12}").cyan(), what);
    }
    println!();
    println!("  {}", "Every command: leeks --help".dimmed());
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
        (None, Some(c)) if l.annual > 0.0 => format!("{} owed · {}/yr", dollars(c), money_round(l.annual)),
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
    // Less padding, so "$3,996 owed · $6,350/yr" fits in 100 columns: none around "#"
    // (the rows line up with the notes under the table), none before the right-aligned
    // Impact (the longest title never shares a row with the widest amount) or the bar,
    // and none after Status. Columns stay at least two apart.
    for (i, pad) in [(0, (0, 0)), (2, (0, 1)), (3, (0, 1)), (4, (1, 0))] {
        if let Some(c) = t.column_mut(i) {
            c.set_padding(pad);
        }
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
    println!("  {}", "Inspect one:  leeks show 1      Weekly view:  leeks brief".dimmed());
    println!();
}

/// The weekly brief: a greeting, then the box.
pub fn brief(r: &Records, leaks: &[Leak], s: &State) {
    println!("  {}", r.business.greeting());
    println!();
    brief_box(r, leaks, s);
}

/// The brief without the greeting.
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
            format!("   [ leeks connect processor ]  [ leeks show {n} ]")
        } else {
            format!("   [ leeks draft {n} ]  [ leeks show {n} ]")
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

/// "Recovered so far: $10,196 · In progress: $7,900". Money back is green, money
/// still coming is plain, and a line with nothing in it is dim.
pub fn ledger_line(books: &Ledger) -> String {
    let parts = books.parts();
    if parts.is_empty() {
        return books.line().dimmed();
    }
    let parts: Vec<String> = parts.into_iter().map(|(txt, back)| if back { txt.green() } else { txt }).collect();
    parts.join(&" · ".dimmed())
}

/// `leeks next-week`: what came in, then the books.
pub fn next_week(r: &Records, arrived: &[String], books: &Ledger) {
    next_week_arrived(r, arrived);
    println!();
    println!("  {}", ledger_line(books));
}

/// The week it moved to and what came in, without the books.
pub fn next_week_arrived(r: &Records, arrived: &[String]) {
    ok(&format!("Moved to the week of {}.", r.business.as_of.format("%b %-d")));
    if arrived.is_empty() {
        note("  Nothing new came in.");
    }
    for chunk in wrap(&arrived.join(" "), 94) {
        println!("    {chunk}");
    }
}

/// Every open leak, added the way each one's own line shows it. `leeks ui` uses this too.
pub(crate) fn open_total(leaks: &[Leak], s: &State) -> String {
    shown_totals(leaks.iter().filter(|l| s.status(&l.id).is_none())).line()
}

/// "3 leaks this week: $14,100 to collect · $3,750 a year to stop". The figures are
/// the sum of what each leak's own line shows. `leeks ui` uses this too.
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

/// "the week of Nov 30": when something happened, by the week of records it happened in.
pub(crate) fn week_of(d: chrono::NaiveDate) -> String {
    format!("the week of {}", d.format("%b %-d"))
}

/// What the owner did with a leak, dated by the week it happened in (`week`, that week's
/// as-of date). `leeks show` and the detail pane in `leeks ui` both say it this way.
pub(crate) fn action_line(l: &Leak, a: &crate::state::Action, week: chrono::NaiveDate) -> String {
    let when = week_of(week);
    match a.status {
        // The same words as the send line: the fix went out, simulated, and waits on someone.
        Status::Approved if l.kind == Kind::DuplicateTool => format!("Fix approved in {when}, saved for your team (simulated)."),
        Status::Approved => format!("Fix approved in {when}, sent (simulated). {}.", crate::actions::capitalized(&waiting_on(l))),
        Status::Dismissed if a.note.is_empty() => format!("Dismissed in {when}."),
        Status::Dismissed => format!("Dismissed in {when}: {}", a.note),
    }
}

/// What approving an approved leak says. Nothing changes: "Already approved in the week
/// of Nov 30. Waiting on Metro Supply."
pub(crate) fn already_approved(l: &Leak, week: chrono::NaiveDate) -> String {
    format!("Already approved in {}. {}.", week_of(week), crate::actions::capitalized(&waiting_on(l)))
}

/// `as_of` is the date of the week showing, for dating what the owner did.
pub fn show(n: usize, l: &Leak, s: &State, all: bool, as_of: chrono::NaiveDate) {
    println!("  {} {}", format!("#{n}").dimmed(), l.title.bold());
    println!("  {}  {}", badge(l.confidence), impact(l).bold());
    if let Some(a) = s.actions.get(&l.id) {
        println!("  {}", action_line(l, a, s.week_date(as_of, a.week)).dimmed());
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

    section("How it was found");
    for (i, step) in l.logic.iter().enumerate() {
        let lead = format!("{}. ", i + 1);
        for (j, chunk) in wrap(step, 98 - lead.len()).iter().enumerate() {
            let head = if j == 0 { lead.dimmed() } else { " ".repeat(lead.len()) };
            println!("  {head}{chunk}");
        }
        pause(60);
    }

    for e in &l.evidence {
        section(&e.title);
        let (rows, hidden) = e.visible(all);
        evidence_table(e, rows);
        if hidden > 0 {
            println!("  {}", format!("+ {hidden} more lines, all counted in the math below").dimmed());
        }
        pause(120);
    }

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
        println!("  {}", format!("Confirm it:  leeks connect {src}").cyan());
    } else {
        println!("  {}", format!("Next:  leeks draft {n}    leeks dismiss {n} --reason \"...\"").cyan());
    }
    println!();
}

/// An evidence table with `rows` of its rows, money and percentages right-aligned.
fn evidence_table(e: &Evidence, rows: &[Vec<String>]) {
    let mut t = table();
    t.load_style(STYLE).set_content_arrangement(ContentArrangement::Dynamic);
    t.set_header(e.headers.iter().map(|h| Cell::new(h).add_attribute(Attribute::Dim)));
    for row in rows {
        t.add_row(row.iter().map(|c| {
            let cell = Cell::new(c);
            if c.starts_with('$') || c.ends_with('%') { cell.set_alignment(CellAlignment::Right) } else { cell }
        }));
    }
    for line in t.to_string().lines() {
        println!("  {line}");
    }
}

/// Chart width in `leeks show`, the same as the detail pane in `leeks ui`.
const CHART_W: u16 = 96;

/// The chart drawn the way `leeks ui` draws it, then printed a row at a time.
/// Colors go through `Paint`, so NO_COLOR and pipes get plain text. Empty when
/// `width` is too narrow to draw it.
fn chart_lines(c: &crate::chart::Chart, confidence: Confidence, width: u16) -> Vec<String> {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Color as Tui;
    let tone = if confidence == Confidence::Confirmed { Tui::Green } else { Tui::Yellow };
    let area = Rect::new(0, 0, width, c.height(width));
    let mut buf = Buffer::empty(area);
    c.render(area, &mut buf, tone);
    buffer_lines(&buf)
}

/// A drawn buffer as printable rows, trailing spaces trimmed. Green and yellow keep their
/// color, dark gray and dim print dim, bold stays bold, and reverse video stays reversed.
/// Colors go through `Paint`, so NO_COLOR and pipes get plain text; there a reversed run
/// (a button) shows as "[ label ]" in the same width.
pub(crate) fn buffer_lines(buf: &ratatui::buffer::Buffer) -> Vec<String> {
    use owo_colors::Style as Owo;
    use ratatui::style::{Color as Tui, Modifier};
    let paint = |run: &str, fg: Tui, m: Modifier| -> String {
        if m.contains(Modifier::REVERSED) && !color() {
            let n = run.chars().count();
            if n >= 2 && run.starts_with(' ') && run.ends_with(' ') {
                let inner: String = run.chars().skip(1).take(n - 2).collect();
                return format!("[{inner}]");
            }
        }
        let mut s = Owo::new();
        match fg {
            Tui::Green => s = s.green(),
            Tui::Yellow => s = s.yellow(),
            _ if fg == Tui::DarkGray || m.contains(Modifier::DIM) => s = s.dimmed(),
            _ => {}
        }
        if m.contains(Modifier::BOLD) {
            s = s.bold();
        }
        if m.contains(Modifier::REVERSED) {
            s = s.reversed();
        }
        if s.is_plain() { run.to_string() } else { paint::styled(run, s) }
    };
    let area = buf.area;
    (area.y..area.y + area.height)
        .map(|y| {
            let mut out = String::new();
            let mut run = String::new();
            let mut style = (Tui::Reset, Modifier::empty());
            for x in area.x..area.x + area.width {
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

/// A card drawn at `width` and printed a row at a time under a 2-column indent.
fn print_card(widget: impl ratatui::widgets::Widget, width: u16, height: u16) {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    let area = Rect::new(0, 0, width, height);
    let mut buf = Buffer::empty(area);
    widget.render(area, &mut buf);
    for line in buffer_lines(&buf) {
        println!("  {line}");
    }
}

/// `leeks email`: the Monday email, as it would look on a phone.
pub fn email(e: &crate::cards::Email) {
    println!();
    email_card(e);
    println!();
}

/// The email card alone, with no space around it.
pub fn email_card(e: &crate::cards::Email) {
    print_card(e, crate::cards::EMAIL_W, e.height(crate::cards::EMAIL_W));
}

/// Columns inside the 2-column indent of a 100-column screen.
const SCREEN_W: u16 = 98;

/// The alert arriving at the right edge of the screen. On a terminal it slides in
/// from the right in a few frames; otherwise it is drawn where it stops.
pub fn alert_arrives(a: &crate::cards::Alert) {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::widgets::Widget;
    let (w, h) = (crate::cards::ALERT_W, a.height(crate::cards::ALERT_W));
    let mut card = Buffer::empty(Rect::new(0, 0, w, h));
    a.render(card.area, &mut card);
    // The card with its left edge at column `x`, cut off at the screen's right edge.
    let at = |x: u16| -> Vec<String> {
        let mut screen = Buffer::empty(Rect::new(0, 0, SCREEN_W, h));
        for y in 0..h {
            for cx in 0..w.min(SCREEN_W.saturating_sub(x)) {
                screen[(x + cx, y)] = card[(cx, y)].clone();
            }
        }
        buffer_lines(&screen)
    };
    let stop = SCREEN_W - w;
    frames(h, 10, 28, |t| at(SCREEN_W - ((SCREEN_W - stop) as f64 * t).round() as u16), at(stop));
}

/// Draws `last` at the cursor. On a terminal, `steps` frames come first, each drawn
/// over the one before: `frame` gets how far along it is, eased so it slows at the end.
/// Every frame is `rows` lines tall.
fn frames(rows: u16, steps: u32, ms: u64, frame: impl Fn(f64) -> Vec<String>, last: Vec<String>) {
    let tty = interactive();
    if tty {
        for k in 0..steps {
            let t = k as f64 / steps as f64;
            for line in frame(1.0 - (1.0 - t).powi(3)) {
                println!("\x1b[2K  {line}");
            }
            pause(ms);
            print!("\x1b[{rows}A");
        }
    }
    for line in last {
        if tty {
            print!("\x1b[2K");
        }
        println!("  {line}");
    }
}

/// Rows the big digits take.
const BIG_H: u16 = 4;

/// `text` in large block digits, green: money back.
fn big_lines(text: &str) -> Vec<String> {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color as Tui, Style};
    use ratatui::widgets::Widget;
    use tui_big_text::{BigText, PixelSize};
    let big = BigText::builder()
        .pixel_size(PixelSize::HalfHeight)
        .style(Style::new().fg(Tui::Green))
        .lines(vec![text.to_string().into()])
        .build();
    let area = Rect::new(0, 0, (8 * text.chars().count() as u16).min(SCREEN_W), BIG_H);
    let mut buf = Buffer::empty(area);
    big.render(area, &mut buf);
    buffer_lines(&buf)
}

/// "Recovered so far" in large block digits. On a terminal it counts up from $0;
/// otherwise only the total is drawn. Exact dollars: this is money that came back.
pub fn recovered_big(amount: f64) {
    println!("  {}", "RECOVERED SO FAR".dimmed().bold());
    println!();
    frames(BIG_H, 30, 45, |t| big_lines(&dollars((amount * t).floor())), big_lines(&dollars(amount)));
}

/// Prints each line under the 2-column indent. Blank lines stay blank.
pub fn print_lines(lines: &[String]) {
    for line in lines {
        if line.is_empty() { println!() } else { println!("  {line}") }
    }
}

/// A leak's number and title, its badge and amount, its headline, and its chart under
/// them when `chart` is set. As lines, so the demo can draw them again in place.
pub fn head_lines(n: usize, l: &Leak, chart: bool) -> Vec<String> {
    let mut out = vec![
        format!("{} {}", format!("#{n}").dimmed(), l.title.bold()),
        format!("{}  {}", badge(l.confidence), impact(l).bold()),
        String::new(),
    ];
    out.extend(wrap(&l.headline, 94));
    let drawn = match (&l.chart, chart) {
        (Some(c), true) => chart_lines(c, l.confidence, CHART_W),
        _ => Vec::new(),
    };
    if !drawn.is_empty() {
        out.push(String::new());
        out.extend(drawn);
    }
    out
}

/// On a terminal: goes back up `old` lines, draws `after` there and `under` below it
/// again, which reads as the badge flipping in place. Otherwise `after` is printed
/// below what is already there.
pub fn redraw(old: usize, after: &[String], under: &[String]) {
    if interactive() {
        print!("\x1b[{old}A\r\x1b[J");
        print_lines(after);
        print_lines(under);
    } else {
        println!();
        print_lines(after);
    }
}

/// The first `steps` steps of how a leak was found.
pub fn found(l: &Leak, steps: usize) {
    section("How it was found");
    for (i, step) in l.logic.iter().take(steps).enumerate() {
        let lead = format!("{}. ", i + 1);
        for (j, chunk) in wrap(step, 98 - lead.len()).iter().enumerate() {
            let head = if j == 0 { lead.dimmed() } else { " ".repeat(lead.len()) };
            println!("  {head}{chunk}");
        }
        pause(90);
    }
}

/// Why a confirmed leak is sure, or what would confirm one that isn't.
pub fn sure(l: &Leak) {
    section(match l.confidence {
        Confidence::Confirmed => "Why we're sure",
        Confidence::WorthALook => "What would confirm it",
    });
    for chunk in wrap(&l.confidence_reason, 94) {
        println!("  {chunk}");
    }
}

/// The records behind a leak, cut to one screen: the first `rows` of its longest
/// evidence table, how many there are in all, and the steps from `skip` on (what was
/// left out on purpose). `leeks show --all` prints every row.
pub fn proof(n: usize, l: &Leak, rows: usize, skip: usize) {
    let Some(e) = l.evidence.iter().max_by_key(|e| e.rows.len()) else { return };
    println!("  {} {}", format!("#{n}").dimmed(), l.title.bold());
    section(&e.title);
    evidence_table(e, &e.rows[..rows.min(e.rows.len())]);
    let total = e.rows.len();
    let counted = match l.recoverable() {
        v if v > 0.0 => format!("Every one is counted in the {}.", dollars(v)),
        _ => "Every one is counted in the math.".to_string(),
    };
    let more = total.saturating_sub(rows);
    let lead = if more > 0 { format!("+ {} more, {} lines in all. ", count(more), count(total)) } else { format!("{} lines in all. ", count(total)) };
    println!("  {}", format!("{lead}{counted}").dimmed());
    let left_out: Vec<&String> = l.logic.iter().skip(skip).collect();
    if !left_out.is_empty() {
        section("Left out on purpose");
        for step in left_out {
            for chunk in wrap(step, 96) {
                println!("  {chunk}");
            }
        }
    }
    println!();
    println!("  {}", format!("All {} lines:  leeks show {n} --all", count(total)).cyan());
}

/// `leeks alert`: the notification, then how to answer it.
pub fn alert(a: &crate::cards::Alert) {
    println!();
    print_card(a, crate::cards::ALERT_W, a.height(crate::cards::ALERT_W));
    println!();
    println!("  {}", "Answer it:  leeks alert --hold    leeks alert --pay    leeks alert --why".dimmed());
    println!();
}

/// Writes a draft, calling back with each piece of text as it streams in.
/// `crate::draft::draft_live` in the app; tests pass one that never calls the network.
pub type Drafter = fn(&Records, &Leak, &mut dyn FnMut(&str)) -> Draft;

/// Inside width of the draft box, and the width its body wraps to.
const BOX_W: usize = 70;
const BODY_W: usize = BOX_W - 4;

/// One step of laying out text that arrives a piece at a time.
#[derive(Debug, PartialEq)]
enum Step {
    /// A whole word, with the space before it when it isn't first on the line.
    Word(String),
    /// The line is done. Carries how many characters it holds.
    End(usize),
}

/// Lays out streamed text into lines of `width`, the same way `wrap` does a line at a
/// time, so the body lands where a printed one would. A word is held until it ends,
/// newlines until the next word: blank lines at the start and end never show.
struct Typer {
    width: usize,
    col: usize,
    word: String,
    newlines: usize,
    started: bool,
}

impl Typer {
    fn new(width: usize) -> Self {
        Typer { width, col: 0, word: String::new(), newlines: 0, started: false }
    }

    fn push(&mut self, text: &str) -> Vec<Step> {
        let mut out = Vec::new();
        for c in text.chars() {
            if c == '\n' {
                self.end_word(&mut out);
                self.newlines += 1;
            } else if c.is_whitespace() {
                self.end_word(&mut out);
            } else {
                self.word.push(c);
            }
        }
        out
    }

    fn finish(&mut self) -> Vec<Step> {
        let mut out = Vec::new();
        self.end_word(&mut out);
        if self.started {
            out.push(Step::End(self.col));
            self.started = false;
        }
        out
    }

    fn end_word(&mut self, out: &mut Vec<Step>) {
        if self.word.is_empty() {
            return;
        }
        if self.started && self.newlines > 0 {
            out.push(Step::End(self.col));
            out.extend((1..self.newlines).map(|_| Step::End(0)));
            self.col = 0;
        }
        self.newlines = 0;
        let len = self.word.chars().count();
        if self.col > 0 && self.col + 1 + len > self.width {
            out.push(Step::End(self.col));
            self.col = 0;
        }
        let word = std::mem::take(&mut self.word);
        if self.col == 0 {
            self.col = len;
            out.push(Step::Word(word));
        } else {
            self.col += 1 + len;
            out.push(Step::Word(format!(" {word}")));
        }
        self.started = true;
    }
}

/// The draft box's body, printed a step at a time, with its borders.
struct BodyBox {
    typer: Typer,
    line_open: bool,
    /// Whole rows printed so far, the box top included.
    rows: usize,
}

impl BodyBox {
    /// Prints the top of the box (To and Subject) and returns the body, ready for text.
    fn open(out: &mut impl Write, d: &Draft) -> std::io::Result<Self> {
        writeln!(out, "  {}", format!("┌{}┐", "─".repeat(BOX_W)).dimmed())?;
        for (label, v) in [("To:", &d.to), ("Subject:", &d.subject)] {
            let txt = format!("{label:<9}{v}");
            let pad = BOX_W.saturating_sub(txt.chars().count() + 2);
            writeln!(out, "  {} {}{} {}", "│".dimmed(), txt, " ".repeat(pad), "│".dimmed())?;
        }
        writeln!(out, "  {}", format!("├{}┤", "─".repeat(BOX_W)).dimmed())?;
        Ok(BodyBox { typer: Typer::new(BODY_W), line_open: false, rows: 4 })
    }

    /// Prints `text`. `word_ms` is a pause after each word, for a body that types itself out.
    fn push(&mut self, out: &mut impl Write, text: &str, word_ms: u64) -> std::io::Result<()> {
        let steps = self.typer.push(text);
        self.print(out, steps, word_ms)?;
        out.flush()
    }

    fn close(self, out: &mut impl Write) -> std::io::Result<()> {
        self.close_with(out, None)
    }

    /// Ends the box. With a `note`, the note is its bottom border, so a box that
    /// stopped partway never looks finished.
    fn close_with(mut self, out: &mut impl Write, note: Option<&str>) -> std::io::Result<()> {
        let steps = self.typer.finish();
        self.print(out, steps, 0)?;
        match note {
            None => writeln!(out, "  {}", format!("└{}┘", "─".repeat(BOX_W)).dimmed()),
            Some(n) => {
                let fill = BOX_W.saturating_sub(n.chars().count() + 3);
                writeln!(out, "  {} {} {}", "└─".dimmed(), n.yellow(), format!("{}┘", "─".repeat(fill)).dimmed())
            }
        }
    }

    /// Takes the box back off the screen: up to its top row, then clear below.
    /// Only for a terminal.
    fn erase(self, out: &mut impl Write) -> std::io::Result<()> {
        write!(out, "\r\x1b[{}A\x1b[J", self.rows)
    }

    fn print(&mut self, out: &mut impl Write, steps: Vec<Step>, word_ms: u64) -> std::io::Result<()> {
        for s in steps {
            if !self.line_open {
                write!(out, "  {} ", "│".dimmed())?;
                self.line_open = true;
            }
            match s {
                Step::Word(w) => {
                    write!(out, "{w}")?;
                    if word_ms > 0 {
                        out.flush()?;
                        pause(word_ms);
                    }
                }
                Step::End(n) => {
                    writeln!(out, "{} {}", " ".repeat(BOX_W.saturating_sub(n + 2)), "│".dimmed())?;
                    self.line_open = false;
                    self.rows += 1;
                }
            }
        }
        Ok(())
    }
}

/// "Checked against the records" and its gap, then the gap between figures.
pub(crate) const CHECK_LABEL: &str = "Checked against the records";
pub(crate) const CHECK_LEAD: usize = 29;
pub(crate) const CHECK_GAP: usize = 3;

/// The figures laid out in rows that fit `room` columns after the label: each group
/// starts a row and wraps when it runs out of room. Each figure is drawn as "✓ "
/// and its text. `leeks ui` uses this too.
pub(crate) fn check_rows(groups: &[Vec<crate::verify::Checked>], room: usize) -> Vec<Vec<&crate::verify::Checked>> {
    let mut rows: Vec<Vec<&crate::verify::Checked>> = Vec::new();
    for group in groups {
        let mut used = 0;
        rows.push(Vec::new());
        for c in group {
            let w = c.text.chars().count() + 2;
            let row = rows.last_mut().unwrap();
            if !row.is_empty() && used + CHECK_GAP + w > room {
                rows.push(vec![c]);
                used = w;
            } else {
                used += if row.is_empty() { w } else { CHECK_GAP + w };
                row.push(c);
            }
        }
    }
    rows.retain(|r| !r.is_empty());
    rows
}

/// Each figure in turn: shown dim, then turned green with a check once it matches.
/// One that doesn't match turns amber with a cross. The flip only happens on a terminal.
fn check_line(out: &mut impl Write, tty: bool, groups: &[Vec<crate::verify::Checked>]) -> std::io::Result<()> {
    let rows = check_rows(groups, 98 - CHECK_LEAD);
    if rows.is_empty() {
        return writeln!(out, "  {}  {}", CHECK_LABEL.bold(), "No figures in it to check.".dimmed());
    }
    let animate = tty && color();
    for (r, row) in rows.iter().enumerate() {
        let lead = if r == 0 { format!("{CHECK_LABEL:<CHECK_LEAD$}").bold() } else { " ".repeat(CHECK_LEAD) };
        write!(out, "  {lead}")?;
        for (i, c) in row.iter().enumerate() {
            if i > 0 {
                write!(out, "{}", " ".repeat(CHECK_GAP))?;
            }
            if animate {
                write!(out, "{}", format!("· {}", c.text).dimmed())?;
                out.flush()?;
                pause(260);
                write!(out, "\x1b[{}D", c.text.chars().count() + 2)?;
            }
            if c.ok {
                write!(out, "{}", format!("✓ {}", c.text).green())?;
            } else {
                write!(out, "{}", format!("✗ {}", c.text).yellow())?;
            }
            out.flush()?;
            pause(140);
        }
        writeln!(out)?;
    }
    Ok(())
}

/// Shows the draft as it's written: Claude's text as it streams in, or the template
/// typing itself out. Then each figure in it is checked against the records, in turn.
/// `next` ends it with the commands to approve or dismiss; the demo leaves them off.
pub fn draft(n: usize, l: &Leak, r: &Records, write: Drafter, next: bool) {
    let mut out = std::io::stdout().lock();
    // Like println!, a closed stdout is fatal, so a pipe that goes away stops the draft.
    if let Err(e) = draft_to(&mut out, interactive(), n, l, r, write, next) {
        panic!("couldn't print the draft: {e}");
    }
}

/// `draft`, printed to `out`. `tty` allows cursor moves: the check flip, and taking a
/// draft that stopped partway back off the screen.
///
/// When Claude's text isn't kept: a figure the records don't back shows its checks
/// with the cross, then the note and the template. A dash or length note shows no
/// checks on Claude's text. A stream that stopped partway is wiped on a terminal and
/// closed with the note otherwise, so it never looks like a finished draft.
fn draft_to(out: &mut impl Write, tty: bool, n: usize, l: &Leak, r: &Records, write: Drafter, next: bool) -> std::io::Result<()> {
    writeln!(out, "  {} {}", format!("#{n}").dimmed(), format!("Draft: {}", l.title).bold())?;
    writeln!(out)?;
    let head = crate::draft::template(r, l);
    let mut live: Option<BodyBox> = None;
    let mut streamed = String::new();
    let mut failed: Option<std::io::Error> = None;
    let d = write(r, l, &mut |text| {
        if failed.is_some() {
            return;
        }
        let shown = match &mut live {
            Some(b) => b.push(out, text, 0),
            None => BodyBox::open(out, &head).and_then(|b| live.insert(b).push(out, text, 0)),
        };
        if let Err(e) = shown {
            failed = Some(e);
        }
        streamed.push_str(text);
    });
    if let Some(e) = failed {
        return Err(e);
    }
    let from_claude = d.source.starts_with("Claude");
    match live {
        None => {}
        Some(b) if from_claude || d.note.is_some() => b.close(out)?,
        // Claude stopped partway.
        Some(b) if tty => {
            b.erase(out)?;
            writeln!(out, "  {}", STOPPED.yellow())?;
            writeln!(out)?;
        }
        Some(b) => {
            b.close_with(out, Some(STOPPED))?;
            writeln!(out)?;
        }
    }
    if !from_claude {
        if let Some(note) = &d.note {
            let claude = crate::verify::tokens(&streamed, &l.draft_facts);
            let about_a_figure = claude.iter().find(|c| !c.ok).is_some_and(|bad| note.contains(&bad.text));
            if about_a_figure {
                check_line(out, tty, &[claude])?;
            }
            writeln!(out, "  {}", note.yellow())?;
            writeln!(out)?;
        }
        let mut b = BodyBox::open(out, &d)?;
        b.push(out, &d.body, 40)?;
        b.close(out)?;
    }
    writeln!(out, "  {}", crate::draft::byline(&d).dimmed())?;
    if !d.goes_to.is_empty() {
        writeln!(out)?;
        writeln!(out, "  {}", "GOES TO".dimmed().bold())?;
        writeln!(out, "  {}", "Each customer gets their own email, with only their invoice.".dimmed())?;
        let wname = d.goes_to.iter().map(|(who, _)| who.chars().count()).max().unwrap_or(0);
        for (who, what) in &d.goes_to {
            writeln!(out, "  {who:<wname$}  {what}")?;
        }
    }
    writeln!(out)?;
    check_line(out, tty, &crate::draft::checks(&d, l))?;
    writeln!(out, "  {}", "Nothing is sent until you approve it.".dimmed())?;
    if next {
        writeln!(out)?;
        writeln!(out, "  {}", format!("Approve:  leeks approve {n}      Not right:  leeks dismiss {n} --reason \"...\"").cyan())?;
    }
    writeln!(out)
}

/// Shown when Claude's stream stops before the draft is done.
const STOPPED: &str = "Claude stopped before it finished. Showing the template.";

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
        (true, true) => format!("{} owed · {}/yr", dollars(e.collect), money_round(e.per_year)),
        (true, false) => format!("{} owed", dollars(e.collect)),
        (false, true) => format!("{}/yr", money_round(e.per_year)),
        (false, false) => String::new(),
    }
}

/// The log as a vertical timeline, oldest first. Pure so the wording and layout can be
/// tested. Every printed line (2-space indent, rail and gap included) fits in 100 columns.
/// Each event is dated by its week of records, from `as_of`, the date of the week showing.
pub(crate) fn log_lines(st: &State, as_of: chrono::NaiveDate) -> Vec<TLine> {
    // 2 indent + rail + 2 gap leaves 95 columns of text.
    log_lines_at(st, as_of, 95)
}

/// The timeline with reasons wrapped to `text` columns after the rail and gap.
pub(crate) fn log_lines_at(st: &State, as_of: chrono::NaiveDate, text: usize) -> Vec<TLine> {
    let seg = |t: &str, tone| (t.to_string(), tone);
    let line = |rail, tone, segs| TLine { rail, tone, segs };
    if st.log.is_empty() {
        return vec![line(None, Tone::Dim, vec![seg("Nothing on record yet.", Tone::Dim)])];
    }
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
        // Dated by the week of records, never the clock: "Week of Nov 30  Approved".
        let week = format!("Week of {}", st.week_date(as_of, e.week).format("%b %-d"));
        out.push(line(Some('●'), tone, vec![seg(&week, Tone::Dim), seg("  ", Tone::Plain), seg(what, tone)]));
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
            for chunk in wrap(&format!("\"{}\"", e.reason), text) {
                out.push(line(Some('│'), Tone::Dim, vec![seg(&chunk, Tone::Dim)]));
            }
        }
    }
    out.push(line(None, Tone::Dim, vec![]));
    out.push(line(None, Tone::Dim, vec![seg(&log_summary(st), Tone::Dim)]));
    out
}

pub fn log(st: &State, as_of: chrono::NaiveDate) {
    for l in log_lines(st, as_of) {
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

pub fn approved(n: usize, l: &Leak, r: &Records) {
    ok(&format!("Approved fix for #{n}: {}", l.title));
    for step in &l.next_steps {
        note(&format!("  → {step}"));
    }
    println!("  {}", crate::actions::sent_line(&r.business, l));
}

pub fn dismissed(n: usize, l: &Leak) {
    ok(&format!("Dismissed #{n}: {}", l.title));
    note("  Logged with your reason.");
}

/// `after` is the scan with the source connected.
pub fn connected(source: &str, statements: usize, after: &[Leak]) {
    let card = after.iter().enumerate().find(|(_, l)| l.id == "card-rate").map(|(i, l)| (i + 1, l));
    print_lines(&connected_lines(source, statements, card));
}

/// What `connected` prints, as lines. `card` is the card rate leak after connecting and
/// the number to call it by: its new rank, or in the demo the one still on screen.
pub fn connected_lines(source: &str, statements: usize, card: Option<(usize, &Leak)>) -> Vec<String> {
    let mut out = vec![format!("{} Connected {source} (read-only). {statements} monthly statements imported.", "✓".green())];
    if let Some((n, l)) = card {
        for chunk in wrap(&connected_note(n, l), 94) {
            out.push(format!("  {chunk}").dimmed());
        }
    }
    out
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
        assert_eq!(impact(get("supplier-creep")), "$3,996 owed · $6,350/yr");
        assert_eq!(impact(get("overdue")), "$14,100 owed");
        assert_eq!(impact(get("duplicate-scheduling")), "$950/yr");
    }

    fn ev(kind: EventKind, title: &str) -> crate::state::Event {
        crate::state::Event { at: chrono::Local::now(), week: 1, kind, leak_id: None, title: title.into(), collect: 0.0, per_year: 0.0, reason: String::new() }
    }

    #[test]
    fn log_summary_counts_and_pluralizes() {
        let st = State { log: vec![ev(EventKind::Approved, "a"), ev(EventKind::Connected, "processor")], ..Default::default() };
        assert_eq!(log_summary(&st), "1 fix approved, 0 dismissed, 1 source connected.");
        let st = State { log: vec![ev(EventKind::Approved, "a"), ev(EventKind::Approved, "b"), ev(EventKind::Dismissed, "c"), ev(EventKind::Connected, "x")], ..Default::default() };
        assert_eq!(log_summary(&st), "2 fixes approved, 1 dismissed, 1 source connected.");
    }

    fn plain(st: &State) -> Vec<String> {
        // The demo's as-of date (Monday Nov 30), a week later in week two.
        let as_of = chrono::NaiveDate::from_ymd_opt(2026, 11, 30).unwrap() + chrono::Duration::days(i64::from(st.week.max(1) - 1) * 7);
        log_lines(st, as_of).iter().map(TLine::plain).collect()
    }

    fn dec(day: u8) -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(2026, 12, u32::from(day)).unwrap()
    }

    #[test]
    fn held_and_paid_name_the_bill_and_its_overcharge() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let r = Records::load(&dir, 1).unwrap();
        let leaks = scan(&r, &Connected::default());
        let a = crate::cards::alert(&r, &leaks, &State::default()).unwrap();
        for (act, word) in [(crate::state::AlertAction::Held, "Held"), (crate::state::AlertAction::Paid, "Paid")] {
            let mut st = State::default();
            crate::actions::alert(&mut st, &a, act);
            let lines = plain(&st);
            assert!(lines[0].ends_with(&format!("  {word}")), "{lines:?}");
            assert_eq!(lines[1], "│  Metro Supply bill B-1802, $202 over quote", "{lines:?}");
        }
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
        let mut a = ev(EventKind::Approved, "Metro Supply is billing above its quote");
        a.collect = 3_996.44;
        a.per_year = 6_346.52;
        a.reason = "Sent from dan@ridgelineplumbing.com (simulated). Waiting on Metro Supply.".into();
        let mut c = ev(EventKind::Connected, "processor");
        c.reason = String::new();
        let mut d = ev(EventKind::Dismissed, "Two scheduling tools");
        d.per_year = 950.0;
        d.reason = "We use both on purpose.".into();
        let mut o = ev(EventKind::Approved, "3 invoices are more than 30 days late");
        o.collect = 14_100.0;
        let mut n = ev(EventKind::NextWeek, "Week two");
        n.week = 2;
        let st = State { log: vec![o, a, c, d, n], week: 2, ..Default::default() };
        let lines = plain(&st);
        assert_eq!(
            lines,
            vec![
                "●  Week of Nov 30  Approved",
                "│  3 invoices are more than 30 days late  $14,100 owed",
                "│",
                "●  Week of Nov 30  Approved",
                "│  Metro Supply is billing above its quote  $3,996 owed · $6,350/yr",
                "│  \"Sent from dan@ridgelineplumbing.com (simulated). Waiting on Metro Supply.\"",
                "│",
                "●  Week of Nov 30  Connected",
                "│  Card processor",
                "│",
                "●  Week of Nov 30  Dismissed",
                "│  Two scheduling tools  $950/yr",
                "│  \"We use both on purpose.\"",
                "│",
                "●  Week of Dec 7  Next week",
                "│  Week two",
                "",
                "2 fixes approved, 1 dismissed, 1 source connected.",
            ]
        );
        let tones: Vec<Tone> = log_lines(&st, dec(8)).iter().filter(|l| l.rail == Some('●')).map(|l| l.tone).collect();
        assert_eq!(tones, [Tone::Green, Tone::Green, Tone::Green, Tone::Dim, Tone::Dim]);
    }

    #[test]
    fn every_approval_in_the_log_has_its_send_line() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let r = Records::load(&dir, 1).unwrap();
        let leaks = scan(&r, &Connected::default());
        let mut st = State::default();
        for id in ["supplier-creep", "duplicate-scheduling"] {
            crate::actions::approve(&mut st, leaks.iter().find(|l| l.id == id).unwrap(), &r.business);
        }
        let lines = plain(&st);
        assert_eq!(lines[2], "│  \"Sent from dan@ridgelineplumbing.com (simulated). Waiting on Metro Supply.\"", "{lines:#?}");
        assert_eq!(lines[6], "│  \"Saved for your team (simulated).\"", "{lines:#?}");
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

    /// Reads the figures back off a leak's own line: "$3,996 owed · $6,350/yr" is $3,996 to
    /// collect and $6,350 a year. Returns (collect, per year).
    fn shown_parts(l: &Leak) -> (f64, f64) {
        let dollars = |s: &str| s.trim_start_matches('$').replace(',', "").parse::<f64>().unwrap();
        let (mut collect, mut yearly) = (0.0, 0.0);
        for part in impact(l).split(" · ") {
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
            crate::actions::approve(&mut st, before.iter().find(|l| l.id == "supplier-creep").unwrap(), &r.business);
            crate::actions::connect(&mut st, "processor");
            let leaks = scan(&r, &Connected { processor: true });
            crate::actions::dismiss(&mut st, leaks.iter().find(|l| l.id == "duplicate-scheduling").unwrap(), "On purpose.");
            let open: Vec<&Leak> = leaks.iter().filter(|l| st.status(&l.id).is_none()).take(3).collect();
            let title = brief_title(&open);
            assert_eq!(title, format!("3 leaks this week: {}", sum_line(&open)), "week {week}");
            // The headline is the sum of the lines shown: $3,290/yr and $430/yr.
            assert!(title.ends_with("$3,720 a year to stop"), "{title}");
        }
    }

    #[test]
    fn brief_headline_counts_owed_money_to_the_dollar() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let leaks = scan(&Records::load(&dir, 1).unwrap(), &Connected::default());
        let open: Vec<&Leak> = leaks.iter().take(3).collect();
        assert_eq!(brief_title(&open), "3 leaks this week: $18,096 to collect · $6,780 a year to stop");
    }

    #[test]
    fn in_progress_equals_the_waiting_rows() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let one = Records::load(&dir, 1).unwrap();
        let mut st = State::default();
        let first = scan(&one, &Connected::default());
        for id in ["overdue", "supplier-creep"] {
            crate::actions::approve(&mut st, first.iter().find(|l| l.id == id).unwrap(), &one.business);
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
        let r = Records::load(&dir, 1).unwrap();
        let leaks = scan(&r, &Connected::default());
        let l = leaks.iter().find(|l| l.id == "supplier-creep").unwrap();
        let mut st = State::default();
        crate::actions::approve(&mut st, l, &r.business);
        let week = |st: &State, id: &str| st.week_date(r.business.as_of, st.actions[id].week);
        let said = action_line(l, &st.actions[&l.id], week(&st, &l.id));
        // The same words as the send line: sent, simulated, waiting on someone. Dated by the week, not the clock.
        assert_eq!(said, "Fix approved in the week of Nov 30, sent (simulated). Waiting on Metro Supply.");
        assert!(!said.contains("Nothing was sent"));
        assert_eq!(already_approved(l, week(&st, &l.id)), "Already approved in the week of Nov 30. Waiting on Metro Supply.");
        crate::actions::dismiss(&mut st, l, "Not ours.");
        assert_eq!(action_line(l, &st.actions[&l.id], week(&st, &l.id)), "Dismissed in the week of Nov 30: Not ours.");
        // An internal note is saved for the team, not sent.
        let dup = leaks.iter().find(|l| l.id == "duplicate-scheduling").unwrap();
        crate::actions::approve(&mut st, dup, &r.business);
        assert_eq!(action_line(dup, &st.actions[&dup.id], week(&st, &dup.id)), "Fix approved in the week of Nov 30, saved for your team (simulated).");
        assert_eq!(waiting_on(dup), "waiting on your team");
        // Approved in week one, looked at in week two: still the week of Nov 30.
        crate::actions::next_week(&mut st);
        assert_eq!(st.week_date(r.business.as_of + chrono::Duration::days(7), st.actions[&dup.id].week), r.business.as_of);
    }

    #[test]
    fn log_amounts_show_owed_money_to_the_dollar() {
        let mut e = ev(EventKind::Approved, "Metro");
        e.collect = 3_996.44;
        e.per_year = 6_346.52;
        assert_eq!(amount_text(&e), "$3,996 owed · $6,350/yr");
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

    /// How the body was laid out before it streamed: each line wrapped on its own.
    fn static_lines(body: &str, width: usize) -> Vec<String> {
        body.trim()
            .lines()
            .flat_map(|p| if p.trim().is_empty() { vec![String::new()] } else { wrap(p, width) })
            .collect()
    }

    fn typed_lines(pieces: &[&str], width: usize) -> Vec<String> {
        let mut t = Typer::new(width);
        let mut steps = Vec::new();
        for p in pieces {
            steps.extend(t.push(p));
        }
        steps.extend(t.finish());
        let mut lines = vec![String::new()];
        for s in steps {
            match s {
                Step::Word(w) => lines.last_mut().unwrap().push_str(&w),
                Step::End(n) => {
                    assert_eq!(lines.last().unwrap().chars().count(), n);
                    lines.push(String::new());
                }
            }
        }
        assert_eq!(lines.pop().as_deref(), Some(""), "every line is closed");
        lines
    }

    #[test]
    fn streamed_body_wraps_like_the_printed_one() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        for week in [1, 2] {
            let r = Records::load(&dir, week).unwrap();
            for leak in scan(&r, &Connected { processor: true }) {
                let id = format!("{} week {week}", leak.id);
                let body = crate::draft::template(&r, &leak).body;
                let want = static_lines(&body, BODY_W);
                let chars: Vec<String> = body.chars().map(String::from).collect();
                let by_char: Vec<&str> = chars.iter().map(String::as_str).collect();
                assert_eq!(typed_lines(&[&body], BODY_W), want, "{id}");
                assert_eq!(typed_lines(&by_char, BODY_W), want, "{id} one char at a time");
                let by_seven: Vec<String> = chars.chunks(7).map(|c| c.concat()).collect();
                let by_seven: Vec<&str> = by_seven.iter().map(String::as_str).collect();
                assert_eq!(typed_lines(&by_seven, BODY_W), want, "{id} seven at a time");
            }
        }
    }

    #[test]
    fn streamed_body_drops_leading_and_trailing_blank_lines() {
        assert_eq!(typed_lines(&["\n\nHi,\n", "\nThanks\n\n"], 20), vec!["Hi,", "", "Thanks"]);
    }

    #[test]
    fn check_line_wraps_under_its_label() {
        let item = |t: &str| crate::verify::Checked { text: t.into(), ok: true };
        let text = |rows: Vec<Vec<&crate::verify::Checked>>| -> Vec<Vec<String>> {
            rows.into_iter().map(|r| r.into_iter().map(|c| c.text.clone()).collect()).collect()
        };
        let two = vec![vec![item("Q-2026-031"), item("$3,996")]];
        assert_eq!(text(check_rows(&two, 98 - CHECK_LEAD)), vec![vec!["Q-2026-031", "$3,996"]]);
        // Each group starts its own row.
        let customers = vec![vec![item("INV-1420"), item("$6,200")], vec![item("INV-1421"), item("$4,850")]];
        assert_eq!(text(check_rows(&customers, 98 - CHECK_LEAD)), vec![vec!["INV-1420", "$6,200"], vec!["INV-1421", "$4,850"]]);
        let many = vec![(0..12).map(|i| item(&format!("INV-14{i:02}"))).collect::<Vec<_>>()];
        let rows = check_rows(&many, 98 - CHECK_LEAD);
        assert!(rows.len() > 1, "{rows:?}");
        for row in &rows {
            let w = CHECK_LEAD + row.iter().map(|c| c.text.chars().count() + 2).sum::<usize>() + CHECK_GAP * (row.len() - 1);
            assert!(w + 2 <= 100, "{w}: {row:?}");
        }
        assert_eq!(rows.concat().len(), 12);
        assert!(check_rows(&[], 40).is_empty());
    }

    /// `draft_to` with a stand-in for Claude, so nothing reaches the network.
    /// Returns what it printed, with color codes taken out.
    fn drafted(write: Drafter, tty: bool) -> String {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let r = Records::load(&dir, 1).unwrap();
        let leaks = scan(&r, &Connected::default());
        let (n, l) = leaks.iter().enumerate().find(|(_, l)| l.id == "supplier-creep").unwrap();
        let mut out = Vec::new();
        draft_to(&mut out, tty, n + 1, l, &r, write, true).unwrap();
        let raw = String::from_utf8(out).unwrap();
        // Drop color (ESC [ ... m) and keep every other escape.
        let mut plain = String::new();
        let mut rest = raw.as_str();
        while let Some(i) = rest.find('\x1b') {
            plain.push_str(&rest[..i]);
            let after = &rest[i..];
            match after.find('m') {
                Some(j) if after[2..j].chars().all(|c| c.is_ascii_digit() || c == ';') => rest = &after[j + 1..],
                _ => {
                    plain.push('\x1b');
                    rest = &after[1..];
                }
            }
        }
        plain.push_str(rest);
        plain
    }

    const TEMPLATE_START: &str = "We've been pricing jobs";

    /// Claude's text, a word at a time, then the draft the drafter settled on.
    fn stream(on: &mut dyn FnMut(&str), text: &str) {
        for piece in text.split_inclusive(' ') {
            on(piece);
        }
    }

    #[test]
    fn good_claude_draft_is_shown_once_with_its_checks() {
        let good: Drafter = |r, l, on| {
            let text = "Hi,\n\nSince April 14 our bills on quote Q-2026-031 are about 11% higher. That's $3,996 so far.\n\nThanks,\nDan\nRidgeline Plumbing";
            stream(on, text);
            Draft { body: text.into(), source: "Claude (test)".into(), ..crate::draft::template(r, l) }
        };
        let out = drafted(good, false);
        assert_eq!(out.matches("Since April 14 our bills").count(), 1, "{out}");
        assert!(!out.contains(TEMPLATE_START) && !out.contains("Showing the template") && !out.contains('✗'), "{out}");
        assert!(out.contains("Drafted by Claude (test)"), "{out}");
        assert!(out.contains("✓ Q-2026-031") && out.contains("✓ 11%") && out.contains("✓ $3,996"), "{out}");
    }

    #[test]
    fn invented_figure_shows_the_cross_the_note_then_the_template() {
        let invented: Drafter = |r, l, on| {
            let text = "Hi,\n\nSince April 14 we've paid 11% over quote Q-2026-031, about $4,200 so far.";
            stream(on, text);
            let note = crate::verify::check(text, &l.draft_facts).unwrap_err();
            Draft { note: Some(note), ..crate::draft::template(r, l) }
        };
        let out = drafted(invented, false);
        let cross = out.find("✗ $4,200").expect(&out);
        let note = out.find("Claude's draft mentioned $4,200, which isn't in the records. Showing the template.").expect(&out);
        let template = out.find(TEMPLATE_START).expect(&out);
        assert!(out.find("about $4,200").unwrap() < cross && cross < note && note < template, "{out}");
        assert_eq!(out.matches('✗').count(), 1, "{out}");
        assert!(out[template..].contains("✓ $3,996"), "the template is checked too:\n{out}");
    }

    #[test]
    fn dash_rejection_shows_no_checks_on_claudes_text() {
        let dashed: Drafter = |r, l, on| {
            let text = "Hi \u{2014} since April 14 we're at $3,996 over quote Q-2026-031.";
            stream(on, text);
            let note = crate::verify::check(text, &l.draft_facts).unwrap_err();
            Draft { note: Some(note), ..crate::draft::template(r, l) }
        };
        let out = drafted(dashed, false);
        let note = out.find("Claude's draft used a dash we don't allow. Showing the template.").expect(&out);
        assert!(!out[..note].contains('✓') && !out[..note].contains('✗') && !out[..note].contains(CHECK_LABEL), "{out}");
        assert!(out[note..].contains(TEMPLATE_START), "{out}");
    }

    fn cut_off(r: &Records, l: &Leak, on: &mut dyn FnMut(&str)) -> Draft {
        on("Hi,\n\nSince April");
        Draft { source: "template (Claude unavailable)".into(), ..crate::draft::template(r, l) }
    }

    #[test]
    fn cut_off_draft_is_closed_with_the_note_when_piped() {
        let out = drafted(cut_off, false);
        let lines: Vec<&str> = out.lines().collect();
        let i = lines.iter().position(|l| l.contains(STOPPED)).expect(&out);
        assert!(lines[i].trim_start().starts_with("└─ ") && lines[i].ends_with('┘'), "the note is the partial box's bottom: {}", lines[i]);
        assert_eq!(lines.iter().filter(|l| l.contains(STOPPED)).count(), 1, "{out}");
        // The only plain bottom border is the template's.
        assert_eq!(lines.iter().filter(|l| l.trim_start().starts_with("└──")).count(), 1, "{out}");
        assert!(out.find(TEMPLATE_START).unwrap() > out.find(STOPPED).unwrap(), "{out}");
    }

    #[test]
    fn cut_off_draft_is_wiped_on_a_terminal() {
        let out = drafted(cut_off, true);
        // Four rows of box top, "Hi," and a blank line: back up six rows and clear.
        let wipe = out.find("\r\x1b[6A\x1b[J").unwrap_or_else(|| panic!("{out:?}"));
        assert!(out.find("Since").unwrap() < wipe, "the partial text was on screen first: {out:?}");
        let note = out.find(STOPPED).expect(&out);
        assert!(wipe < note && note < out.find(TEMPLATE_START).unwrap(), "{out:?}");
        assert!(!out[wipe..note].contains('└'), "{out:?}");
    }

    #[test]
    fn approving_says_who_it_went_to() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let r = Records::load(&dir, 1).unwrap();
        let leaks = scan(&r, &Connected { processor: true });
        let sent_line = |_: &Records, l: &Leak| crate::actions::sent_line(&r.business, l);
        let get = |id: &str| sent_line(&r, leaks.iter().find(|l| l.id == id).unwrap());
        assert_eq!(get("supplier-creep"), "Sent from dan@ridgelineplumbing.com (simulated). Waiting on Metro Supply.");
        assert_eq!(get("overdue"), "Sent from dan@ridgelineplumbing.com (simulated). Waiting on customers.");
        assert_eq!(get("duplicate-scheduling"), "Saved for your team (simulated).");
        assert_eq!(get("price-trackfleet-gps"), "Sent from dan@ridgelineplumbing.com (simulated). Waiting on TrackFleet GPS.");
        assert_eq!(get("card-rate"), "Sent from dan@ridgelineplumbing.com (simulated). Waiting on your processor.");
        assert_eq!(get("service-fee"), "Sent from dan@ridgelineplumbing.com (simulated). Waiting on customers.");
        // The send line and the status come from one mapping, so they can't disagree.
        for l in leaks.iter().filter(|l| l.kind != Kind::DuplicateTool) {
            let status = waiting_on(l);
            let tail = format!("{}.", &status[1..]);
            assert!(sent_line(&r, l).ends_with(&format!(" W{tail}")), "{}: {} / {status}", l.id, sent_line(&r, l));
        }
        for l in &leaks {
            let s = sent_line(&r, l);
            assert!(s.contains("(simulated)") && !s.contains('—') && !s.contains('–'), "{}: {s}", l.id);
        }
    }

    #[test]
    fn empty_log_says_so() {
        assert_eq!(plain(&State::default()), vec!["Nothing on record yet."]);
    }
}
