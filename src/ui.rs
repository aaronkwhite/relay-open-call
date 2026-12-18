//! Terminal rendering. Color, tables and pacing so a scan reads like a product,
//! not a log dump.

use crate::data::Records;
use crate::draft::Draft;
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
        (Some(o), _) => format!("{} owed", money_round(o)),
        (None, Some(c)) if l.annual > 0.0 => format!("{} + {}/yr", money_round(c), money_round(l.annual)),
        _ => format!("{}/yr", money_round(l.annual)),
    }
}

fn bar(v: f64, max: f64, width: usize) -> String {
    let n = ((v / max) * width as f64).round().max(1.0) as usize;
    "━".repeat(n.min(width))
}

pub fn scan_table(leaks: &[Leak], s: &State) {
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
                    Some(_) => Cell::new("approved").fg(Color::Green).add_attribute(Attribute::Bold),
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
        if s.status(&l.id) == Some(&Status::Dismissed) {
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
    }
    println!();
    println!("  {} {}", "Σ".green().bold(), open_total(leaks, s).bold());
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
    let rec = s.recovered_shown();
    let mut recovered = Vec::new();
    if rec.collect > 0.0 {
        recovered.push(format!("Recovered so far: {}", money_round(rec.collect)));
    }
    if rec.per_year > 0.0 {
        recovered.push(format!("{} a year stopped", money_round(rec.per_year)));
    }
    if recovered.is_empty() {
        recovered.push("Nothing approved yet".into());
    }
    for txt in recovered {
        line(txt.green(), txt.chars().count());
    }
    println!("  {}", format!("╰{rule}╯").dimmed());
    println!();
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

pub fn show(n: usize, l: &Leak, s: &State) {
    show_with(n, l, s, false);
}

/// `demo` shows only the first evidence table and holds after each part,
/// so it can be read before it scrolls off a 30-row screen.
pub fn show_with(n: usize, l: &Leak, s: &State, demo: bool) {
    let beat = |ms| if demo { hold(ms) };
    println!("  {} {}", format!("#{n}").dimmed(), l.title.bold());
    println!("  {}  {}", badge(l.confidence), impact(l).bold());
    if let Some(a) = s.actions.get(&l.id) {
        let what = match a.status {
            Status::Approved => "Fix approved",
            Status::Dismissed => "Dismissed",
        };
        println!("  {}", format!("{what} {} {}", a.at.format("%b %-d %H:%M"), a.note).dimmed());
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
        println!("  {} {step}", format!("{}.", i + 1).dimmed());
        pause(60);
    }
    beat(3500);

    for e in l.evidence.iter().take(if demo { 1 } else { usize::MAX }) {
        section(&e.title);
        let mut t = table();
        t.load_style(STYLE).set_content_arrangement(ContentArrangement::Dynamic);
        t.set_header(e.headers.iter().map(|h| Cell::new(h).add_attribute(Attribute::Dim)));
        for row in &e.rows {
            t.add_row(row.iter().map(|c| {
                let cell = Cell::new(c);
                if c.starts_with('$') || c.ends_with('%') { cell.set_alignment(CellAlignment::Right) } else { cell }
            }));
        }
        for line in t.to_string().lines() {
            println!("  {line}");
        }
        if e.more > 0 {
            println!("  {}", format!("+ {} more lines, all counted in the math below", e.more).dimmed());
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
/// and its text. `leaks ui` uses this too.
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
pub fn draft(n: usize, l: &Leak, r: &Records, write: Drafter) {
    let mut out = std::io::stdout().lock();
    // Like println!, a closed stdout is fatal, so a pipe that goes away stops the draft.
    if let Err(e) = draft_to(&mut out, interactive(), n, l, r, write) {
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
fn draft_to(out: &mut impl Write, tty: bool, n: usize, l: &Leak, r: &Records, write: Drafter) -> std::io::Result<()> {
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
    writeln!(out)?;
    writeln!(out, "  {}", format!("Approve:  leaks approve {n}      Not right:  leaks dismiss {n} --reason \"...\"").cyan())?;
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

/// Plain lines printed under the table (all of them when the log is empty).
/// Pure so the wording can be tested.
fn log_lines(st: &State) -> Vec<String> {
    if st.log.is_empty() {
        return vec!["Nothing on record yet.".into()];
    }
    let mut out: Vec<String> = Vec::new();
    for e in st.log.iter().filter(|e| !e.reason.is_empty()) {
        let verb = match e.kind {
            EventKind::Approved => "approved",
            EventKind::Dismissed => "dismissed",
            EventKind::Connected => "connected",
        };
        out.extend(wrapped_note(&format!("{}  {verb}: ", e.at.format("%b %-d %H:%M")), &e.reason));
    }
    if !out.is_empty() {
        out.push(String::new());
    }
    out.push(log_summary(st));
    out
}

pub fn log(st: &State) {
    if !st.log.is_empty() {
        let mut t = table();
        t.load_style(STYLE).set_content_arrangement(ContentArrangement::Disabled);
        t.set_header(["When", "What", "Leak", "Amount"].map(|h| Cell::new(h).add_attribute(Attribute::Dim)));
        for e in &st.log {
            let (what, tone) = match e.kind {
                EventKind::Approved => ("Approved", Color::Green),
                EventKind::Dismissed => ("Dismissed", Color::DarkGrey),
                EventKind::Connected => ("Connected", Color::Cyan),
            };
            // The log stores the source id ("processor"); show its name.
            let leak = if e.kind == EventKind::Connected && e.title == "processor" { "Card processor" } else { e.title.as_str() };
            let amount = match (e.collect > 0.0, e.per_year > 0.0) {
                (true, true) => format!("{} + {}/yr", money_round(e.collect), money_round(e.per_year)),
                (true, false) => money_round(e.collect),
                (false, true) => format!("{}/yr", money_round(e.per_year)),
                (false, false) => String::new(),
            };
            t.add_row(vec![
                Cell::new(e.at.format("%b %-d %H:%M")).add_attribute(Attribute::Dim),
                Cell::new(what).fg(tone),
                Cell::new(leak),
                Cell::new(amount).set_alignment(CellAlignment::Right),
            ]);
        }
        for line in t.to_string().lines() {
            println!("  {}", line.trim_end());
        }
        println!();
    }
    for line in log_lines(st) {
        if line.is_empty() {
            println!();
        } else {
            println!("  {}", line.dimmed());
        }
    }
    println!();
}

pub fn approved(n: usize, l: &Leak, r: &Records) {
    ok(&format!("Approved fix for #{n}: {}", l.title));
    for step in &l.next_steps {
        note(&format!("  → {step}"));
    }
    println!("  {}", sent_line(r, l));
}

/// The owner's address, made from their first name and the business name:
/// "dan@ridgelineplumbing.com". "office@" when there is no owner on record.
fn sender(b: &crate::data::Business) -> String {
    let local = match b.first_name() {
        "" => "office".to_string(),
        first => first.to_lowercase(),
    };
    let domain: String = b.name.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
    format!("{local}@{domain}.com")
}

/// What approving did, in one line. Nothing is really sent.
fn sent_line(r: &Records, l: &Leak) -> String {
    let fact = |k: &str| l.draft_facts.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str()).unwrap_or("");
    let waiting_on = match l.fix {
        Fix::CancelOrRenegotiate if fact("merchant").is_empty() => return "Saved for your team (simulated).".into(),
        Fix::CancelOrRenegotiate => Some(fact("merchant").to_string()),
        Fix::SupplierNote => Some(fact("vendor").to_string()),
        Fix::PaymentReminders => Some("customers".into()),
        Fix::ProcessorReview => Some("your card processor".into()),
        Fix::PriceNotice => None,
    };
    let sent = format!("Sent from {} (simulated).", sender(&r.business));
    match waiting_on {
        Some(who) if !who.is_empty() => format!("{sent} Waiting on {who}."),
        _ => sent,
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
        let leaks = scan(&Records::load(&dir).unwrap(), &Connected::default());
        let get = |id: &str| leaks.iter().find(|l| l.id == id).unwrap();
        assert_eq!(impact(get("supplier-creep")), "$4,090 + $6,470/yr");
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

    #[test]
    fn long_reason_wraps_within_100_columns_and_survives() {
        let reason = "We use both scheduling tools on purpose because the field crew lives in one and the office lives in the other, and the owner wants the old calendar kept until the spring season is over for good.";
        assert!(reason.len() > 190);
        let mut e = ev(EventKind::Dismissed, "dup");
        e.reason = reason.into();
        let lines = log_lines(&State { log: vec![e], ..Default::default() });
        assert!(lines.iter().all(|l| l.chars().count() + 2 <= 100), "{lines:?}");
        let joined = lines.iter().take_while(|l| !l.is_empty()).map(|l| l.trim()).collect::<Vec<_>>().join(" ");
        assert!(joined.contains(reason.split_whitespace().last().unwrap()));
        let words: Vec<&str> = reason.split_whitespace().collect();
        assert!(joined.ends_with(&words[words.len() - 6..].join(" ")));
        for w in words {
            assert!(joined.contains(w));
        }
    }

    #[test]
    fn connected_note_reads_plainly() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let leaks = scan(&Records::load(&dir).unwrap(), &Connected { processor: true });
        let (n, l) = leaks.iter().enumerate().find(|(_, l)| l.id == "card-rate").unwrap();
        assert_eq!(
            connected_note(n + 1, l),
            "#3 Your card processing rate went up. Now confirmed from processor statements. New fee lines since June: network access fee 0.35%; platform fee; PCI fee."
        );
    }

    /// Reads the figures back off a leak's own line: "$4,090 + $6,470/yr" is $4,090 to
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
        let r = Records::load(&dir).unwrap();
        let mut st = State::default();
        let before = scan(&r, &Connected::default());
        crate::actions::approve(&mut st, before.iter().find(|l| l.id == "supplier-creep").unwrap());
        crate::actions::connect(&mut st, "processor");
        let leaks = scan(&r, &Connected { processor: true });
        crate::actions::dismiss(&mut st, leaks.iter().find(|l| l.id == "duplicate-scheduling").unwrap(), "On purpose.");
        let open: Vec<&Leak> = leaks.iter().filter(|l| st.status(&l.id).is_none()).take(3).collect();
        let title = brief_title(&open);
        assert_eq!(title, format!("3 leaks this week: {}", sum_line(&open)));
        // The case the review caught: $3,320/yr and $430/yr under a $3,760 headline.
        assert!(title.ends_with("$3,750 a year to stop"), "{title}");
    }

    #[test]
    fn scan_footer_adds_up() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let r = Records::load(&dir).unwrap();
        let st = State::default();
        for processor in [false, true] {
            let leaks = scan(&r, &Connected { processor });
            let open: Vec<&Leak> = leaks.iter().collect();
            assert_eq!(open_total(&leaks, &st), sum_line(&open), "processor {processor}");
        }
    }

    #[test]
    fn recovered_adds_up_the_logged_amounts() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let leaks = scan(&Records::load(&dir).unwrap(), &Connected { processor: true });
        let mut st = State::default();
        for l in &leaks {
            crate::actions::approve(&mut st, l);
        }
        let r = st.recovered_shown();
        let logged_c: f64 = st.log.iter().map(|e| round10(e.collect)).sum();
        let logged_y: f64 = st.log.iter().map(|e| round10(e.per_year)).sum();
        assert_eq!((r.collect, r.per_year), (logged_c, logged_y));
        assert_eq!(money_round(r.per_year), money_round(leaks.iter().map(|l| round10(l.annual)).sum()));
    }

    #[test]
    fn chart_colors_follow_the_gate_and_the_confidence() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let r = Records::load(&dir).unwrap();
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
        let r = Records::load(&dir).unwrap();
        for leak in scan(&r, &Connected { processor: true }) {
            let body = crate::draft::template(&r, &leak).body;
            let want = static_lines(&body, BODY_W);
            let chars: Vec<String> = body.chars().map(String::from).collect();
            let by_char: Vec<&str> = chars.iter().map(String::as_str).collect();
            assert_eq!(typed_lines(&[&body], BODY_W), want, "{}", leak.id);
            assert_eq!(typed_lines(&by_char, BODY_W), want, "{} one char at a time", leak.id);
            let by_seven: Vec<String> = chars.chunks(7).map(|c| c.concat()).collect();
            let by_seven: Vec<&str> = by_seven.iter().map(String::as_str).collect();
            assert_eq!(typed_lines(&by_seven, BODY_W), want, "{} seven at a time", leak.id);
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
        let two = vec![vec![item("Q-2026-031"), item("$4,089")]];
        assert_eq!(text(check_rows(&two, 98 - CHECK_LEAD)), vec![vec!["Q-2026-031", "$4,089"]]);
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
        let r = Records::load(&dir).unwrap();
        let leaks = scan(&r, &Connected::default());
        let (n, l) = leaks.iter().enumerate().find(|(_, l)| l.id == "supplier-creep").unwrap();
        let mut out = Vec::new();
        draft_to(&mut out, tty, n + 1, l, &r, write).unwrap();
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
            let text = "Hi,\n\nSince April 14 our bills on quote Q-2026-031 are about 11% higher. That's $4,089 so far.\n\nThanks,\nDan\nRidgeline Plumbing";
            stream(on, text);
            Draft { body: text.into(), source: "Claude (test)".into(), ..crate::draft::template(r, l) }
        };
        let out = drafted(good, false);
        assert_eq!(out.matches("Since April 14 our bills").count(), 1, "{out}");
        assert!(!out.contains(TEMPLATE_START) && !out.contains("Showing the template") && !out.contains('✗'), "{out}");
        assert!(out.contains("Drafted by Claude (test)"), "{out}");
        assert!(out.contains("✓ Q-2026-031") && out.contains("✓ 11%") && out.contains("✓ $4,089"), "{out}");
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
        assert!(out[template..].contains("✓ $4,089"), "the template is checked too:\n{out}");
    }

    #[test]
    fn dash_rejection_shows_no_checks_on_claudes_text() {
        let dashed: Drafter = |r, l, on| {
            let text = "Hi \u{2014} since April 14 we're at $4,089 over quote Q-2026-031.";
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
        let r = Records::load(&dir).unwrap();
        let leaks = scan(&r, &Connected { processor: true });
        let get = |id: &str| sent_line(&r, leaks.iter().find(|l| l.id == id).unwrap());
        assert_eq!(get("supplier-creep"), "Sent from dan@ridgelineplumbing.com (simulated). Waiting on Metro Supply.");
        assert_eq!(get("overdue"), "Sent from dan@ridgelineplumbing.com (simulated). Waiting on customers.");
        assert_eq!(get("duplicate-scheduling"), "Saved for your team (simulated).");
        assert_eq!(get("price-trackfleet-gps"), "Sent from dan@ridgelineplumbing.com (simulated). Waiting on TrackFleet GPS.");
        assert_eq!(get("card-rate"), "Sent from dan@ridgelineplumbing.com (simulated). Waiting on your card processor.");
        assert_eq!(get("service-fee"), "Sent from dan@ridgelineplumbing.com (simulated).");
        for l in &leaks {
            let s = sent_line(&r, l);
            assert!(s.contains("(simulated)") && !s.contains('—') && !s.contains('–'), "{}: {s}", l.id);
        }
    }

    #[test]
    fn empty_log_says_so() {
        assert_eq!(log_lines(&State::default()), vec!["Nothing on record yet."]);
    }

    #[test]
    fn reasons_listed_under_the_table() {
        let mut e = ev(EventKind::Dismissed, "dup");
        e.reason = "On purpose.".into();
        let st = State { log: vec![ev(EventKind::Approved, "a"), e.clone()], ..Default::default() };
        let lines = log_lines(&st);
        assert_eq!(lines[0], format!("{}  dismissed: On purpose.", e.at.format("%b %-d %H:%M")));
        assert_eq!(lines.last().unwrap(), "1 fix approved, 1 dismissed, 0 sources connected.");
    }
}
