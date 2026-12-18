//! Draws the interactive view. Reads the App, never changes what it means.

use super::app::{App, Focus, Mode};
use crate::draft::Draft;
use crate::ledger::waiting_on;
use crate::model::{Confidence, Evidence, Leak};
use crate::state::Status;
use crate::ui::{brief_title, impact, open_total, wrap};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Cell, Clear, HighlightSpacing, Padding, Paragraph, Row, Scrollbar,
    ScrollbarOrientation, ScrollbarState, Table, TableState, Widget,
};
use ratatui::Frame;

pub const MIN_W: u16 = 100;
pub const MIN_H: u16 = 30;

const DIM: Color = Color::DarkGray;
const SELECTED_BG: Color = Color::Indexed(236);

fn dim() -> Style {
    Style::new().add_modifier(Modifier::DIM)
}

fn tone(c: Confidence) -> Color {
    match c {
        Confidence::Confirmed => Color::Green,
        Confidence::WorthALook => Color::Yellow,
    }
}

fn badge(c: Confidence) -> Span<'static> {
    let txt = match c {
        Confidence::Confirmed => " CONFIRMED ",
        Confidence::WorthALook => " WORTH A LOOK ",
    };
    Span::styled(txt, Style::new().fg(Color::Black).bg(tone(c)).bold())
}

fn confidence_word(c: Confidence) -> &'static str {
    match c {
        Confidence::Confirmed => "confirmed",
        Confidence::WorthALook => "worth a look",
    }
}

/// Keys bright, labels dim: `[("a", "approve"), ("esc", "close")]`.
fn hints(pairs: &[(&str, &str)]) -> Line<'static> {
    let mut spans = Vec::new();
    for (i, (k, label)) in pairs.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("   "));
        }
        spans.push(Span::styled(k.to_string(), Style::new().fg(Color::Gray).bold()));
        spans.push(Span::styled(format!(" {label}"), dim()));
    }
    Line::from(spans)
}

pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    if area.width < MIN_W || area.height < MIN_H {
        let y = area.y + area.height / 2;
        let line = Line::from("Make the window at least 100 by 30.").centered();
        f.render_widget(Paragraph::new(line), Rect { y, height: 1.min(area.height), ..area });
        return;
    }
    let list_h = app.leaks.len() as u16 + 3;
    let [top, _, list, detail, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(list_h),
        Constraint::Fill(1),
        Constraint::Length(2),
    ])
    .areas(area);
    top_bar(f, app, top);
    leak_list(f, app, list);
    detail_pane(f, app, detail);
    footer(f, app, foot);
    match &app.mode {
        Mode::Normal => {}
        Mode::Brief => brief(f, app),
        Mode::Drafting => popup(f, "Draft", 40, vec![Line::styled("Drafting...", dim())]),
        _ => {}
    }
    let Some(l) = app.leak() else { return };
    match &app.mode {
        Mode::ConfirmApprove => confirm(f, l),
        Mode::DismissReason(reason) => dismiss(f, l, reason),
        Mode::Draft(d) => draft(f, app, l, d),
        _ => {}
    }
}

fn top_bar(f: &mut Frame, app: &App, area: Rect) {
    let b = &app.business;
    let line = Line::from(vec![
        Span::styled(" ▍", Style::new().fg(Color::Green)),
        Span::styled(" PROFIT LEAKS ", Style::new().bg(DIM).bold()),
        Span::raw("   "),
        Span::styled(b.name.clone(), Style::new().bold()),
        Span::styled(
            format!("  {} · {} people · 12 months to {}", b.trade, b.employees, b.as_of.format("%b %-d, %Y")),
            dim(),
        ),
    ]);
    f.render_widget(Paragraph::new(line), area);
}

fn pane(title: &str, focused: bool) -> Block<'static> {
    let (border, label) = if focused {
        (Style::new().fg(Color::Gray), Style::new().fg(Color::White).bold())
    } else {
        (Style::new().fg(DIM), Style::new().fg(Color::Gray))
    };
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(border)
        .title(Span::styled(format!(" {title} "), label))
}

fn bar(v: f64, max: f64, width: usize) -> String {
    let n = ((v / max) * width as f64).round().max(1.0) as usize;
    "━".repeat(n.min(width))
}

fn leak_list(f: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Focus::List && matches!(app.mode, Mode::Normal);
    if app.leaks.is_empty() {
        let block = pane("Leaks", focused).padding(Padding::horizontal(1));
        f.render_widget(Paragraph::new("No leaks found in these records.").block(block), area);
        return;
    }
    let live = app.leaks.iter().filter(|l| app.st.status(&l.id) != Some(&Status::Dismissed));
    let max = live.map(|l| l.weight()).fold(1.0, f64::max);
    let rows = app.leaks.iter().enumerate().map(|(i, l)| {
        let rank = Line::from(format!("{}", i + 1)).right_aligned();
        match app.st.status(&l.id) {
            Some(Status::Dismissed) => {
                let s = Style::new().fg(DIM).add_modifier(Modifier::DIM);
                Row::new([
                    Cell::from(rank),
                    Cell::from(l.title.clone()),
                    Cell::from(Line::from(impact(l)).right_aligned()),
                    Cell::from(""),
                    Cell::from("dismissed"),
                ])
                .style(s)
            }
            status => {
                let word = match status {
                    // The detail pane names who it waits on; the full name won't fit here.
                    Some(_) => Span::raw("waiting"),
                    None => Span::styled(confidence_word(l.confidence), Style::new().fg(tone(l.confidence))),
                };
                Row::new([
                    Cell::from(rank.style(dim())),
                    Cell::from(l.title.clone()),
                    Cell::from(Line::from(impact(l)).right_aligned().bold()),
                    Cell::from(Span::styled(bar(l.weight(), max, 6), Style::new().fg(tone(l.confidence)))),
                    Cell::from(word),
                ])
            }
        }
    });
    let header = Row::new(["#", "Leak", "Impact", "", "Status"].map(|h| {
        let line = Line::from(h);
        Cell::from(if h == "#" || h == "Impact" { line.right_aligned() } else { line })
    }))
    .style(dim());
    let highlight = if focused { Style::new().bg(SELECTED_BG) } else { Style::new() };
    let table = Table::new(
        rows,
        [
            Constraint::Length(2),
            Constraint::Fill(1),
            Constraint::Length(18),
            Constraint::Length(6),
            Constraint::Length(12),
        ],
    )
    .header(header)
    .column_spacing(2)
    .row_highlight_style(highlight)
    .highlight_symbol(Span::styled("▍", Style::new().fg(Color::Green)))
    .highlight_spacing(HighlightSpacing::Always)
    .block(pane("Leaks", focused).padding(Padding::horizontal(1)));
    let mut state = TableState::new().with_selected(Some(app.selected));
    f.render_stateful_widget(table, area, &mut state);
}

/// A piece of the detail pane: plain lines, or a table with rules above and below its rows.
enum Part {
    Lines(Vec<Line<'static>>),
    Table(Box<Table<'static>>, u16, u16),
    /// A chart, its color, and the rows it takes.
    Chart(Box<crate::chart::Chart>, Color, u16),
}

impl Part {
    fn height(&self) -> u16 {
        match self {
            Part::Lines(l) => l.len() as u16,
            Part::Table(_, rows, _) => rows + 3,
            Part::Chart(_, _, h) => *h,
        }
    }
}

fn section(out: &mut Vec<Line<'static>>, name: &str) {
    out.push(Line::default());
    out.push(Line::styled(name.to_uppercase(), dim().bold()));
}

/// Wraps `text` with `lead` on the first line and matching spaces after.
fn hanging(out: &mut Vec<Line<'static>>, lead: Span<'static>, text: &str, width: usize) {
    let pad = lead.content.chars().count();
    for (j, chunk) in wrap(text, width.saturating_sub(pad)).into_iter().enumerate() {
        let first = if j == 0 { lead.clone() } else { Span::raw(" ".repeat(pad)) };
        out.push(Line::from(vec![first, Span::raw(chunk)]));
    }
}

fn plain(out: &mut Vec<Line<'static>>, text: &str, width: usize, style: Style) {
    for chunk in wrap(text, width) {
        out.push(Line::styled(chunk, style));
    }
}

fn numeric(c: &str) -> bool {
    c.starts_with('$') || c.ends_with('%') || (!c.is_empty() && c.chars().all(|ch| ch.is_ascii_digit() || ch == ','))
}

fn evidence_table(e: &Evidence, rows: &[Vec<String>], width: u16) -> Part {
    let n = e.headers.len();
    let mut widths: Vec<u16> = (0..n)
        .map(|i| {
            let cells = rows.iter().filter_map(|r| r.get(i)).map(|c| c.chars().count());
            cells.chain([e.headers[i].chars().count()]).max().unwrap_or(0) as u16
        })
        .collect();
    let spacing = 2;
    let gaps = spacing * n.saturating_sub(1) as u16;
    while widths.iter().sum::<u16>() + gaps > width {
        let widest = (0..n).max_by_key(|&i| widths[i]).unwrap();
        widths[widest] -= 1;
    }
    let right: Vec<bool> = (0..n).map(|i| rows.first().and_then(|r| r.get(i)).is_some_and(|c| numeric(c))).collect();
    let cell = |txt: &str, i: usize| {
        let line = Line::from(txt.to_string());
        Cell::from(if right[i] { line.right_aligned() } else { line })
    };
    let header = Row::new(e.headers.iter().enumerate().map(|(i, h)| cell(h, i))).style(dim()).bottom_margin(1);
    let body = rows.iter().map(|r| Row::new(r.iter().enumerate().map(|(i, c)| cell(c, i))));
    let total = widths.iter().sum::<u16>() + gaps;
    let table = Table::new(body, widths.into_iter().map(Constraint::Length)).header(header).column_spacing(spacing);
    Part::Table(Box::new(table), rows.len() as u16, total)
}

/// "waiting on customers" as the start of a sentence.
fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn detail_parts(app: &App, width: u16) -> Vec<Part> {
    let w = width as usize;
    let Some(l) = app.leak() else { return Vec::new() };
    let mut parts = Vec::new();
    let mut out = vec![
        Line::from(vec![Span::styled(format!("#{} ", app.selected + 1), dim()), Span::raw(l.title.clone()).bold()]),
        Line::from(vec![badge(l.confidence), Span::raw("  "), Span::raw(impact(l)).bold()]),
    ];
    if let Some(a) = app.st.actions.get(&l.id) {
        let when = a.at.format("%b %-d %H:%M");
        out.push(match a.status {
            Status::Approved => Line::styled(
                format!("✓ Fix approved {when}. Nothing was sent. {}.", capitalized(&waiting_on(l))),
                Style::new().fg(Color::Green),
            ),
            Status::Dismissed if a.note.is_empty() => Line::styled(format!("Dismissed {when}"), dim()),
            Status::Dismissed => Line::styled(format!("Dismissed {when}: {}", a.note), dim()),
        });
    }
    out.push(Line::default());
    plain(&mut out, &l.headline, w, Style::new());
    // Too narrow to draw, the chart is left out and takes no rows.
    if let Some(chart) = &l.chart
        && let h @ 1.. = chart.height(width)
    {
        out.push(Line::default());
        parts.push(Part::Lines(std::mem::take(&mut out)));
        parts.push(Part::Chart(Box::new(chart.clone()), tone(l.confidence), h));
    }

    section(&mut out, "How it was found");
    for (i, step) in l.logic.iter().enumerate() {
        hanging(&mut out, Span::styled(format!("{}. ", i + 1), dim()), step, w);
    }
    for e in &l.evidence {
        section(&mut out, &e.title);
        parts.push(Part::Lines(std::mem::take(&mut out)));
        let (rows, hidden) = e.visible(false);
        parts.push(evidence_table(e, rows, width));
        if hidden > 0 {
            out.push(Line::styled(format!("+ {hidden} more lines, all counted in the math below"), dim()));
        }
    }

    section(&mut out, "The math");
    let wlabel = l.math.iter().map(|(k, _)| k.chars().count()).max().unwrap_or(0);
    for (i, (k, v)) in l.math.iter().enumerate() {
        let last = i == l.math.len() - 1;
        let val = if last { Span::styled(v.clone(), Style::new().fg(Color::Green).bold()) } else { Span::raw(v.clone()) };
        out.push(Line::from(vec![Span::styled(format!("{k:<wlabel$}  "), dim()), val]));
    }

    section(&mut out, "Confidence");
    plain(&mut out, &l.confidence_reason, w, Style::new());

    section(&mut out, "If you approve");
    for step in &l.next_steps {
        hanging(&mut out, Span::styled("→ ", Style::new().fg(Color::Cyan)), step, w);
    }
    if let Some(src) = &l.connect_to_confirm
        && !app.st.is_connected(src)
    {
        out.push(Line::default());
        out.push(Line::styled(format!("Press c to connect your {src} (read-only) and confirm it."), Style::new().fg(Color::Cyan)));
    }
    parts.push(Part::Lines(out));
    parts
}

fn detail_pane(f: &mut Frame, app: &App, area: Rect) {
    let focused = app.focus == Focus::Detail && matches!(app.mode, Mode::Normal);
    let block = pane("Details", focused).padding(Padding::horizontal(1));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let parts = detail_parts(app, inner.width);
    let total: u16 = parts.iter().map(Part::height).sum();
    let mut content = Buffer::empty(Rect::new(0, 0, inner.width, total));
    let mut y = 0;
    for part in parts {
        let h = part.height();
        match part {
            Part::Lines(lines) => {
                for (i, line) in lines.iter().enumerate() {
                    content.set_line(0, y + i as u16, line, inner.width);
                }
            }
            Part::Table(table, rows, table_w) => {
                Widget::render(*table, Rect::new(0, y, inner.width, h), &mut content);
                let rule = "─".repeat(table_w as usize);
                content.set_string(0, y + 1, &rule, Style::new().fg(DIM));
                content.set_string(0, y + 2 + rows, &rule, Style::new().fg(DIM));
            }
            Part::Chart(chart, color, _) => chart.render(Rect::new(0, y, inner.width, h), &mut content, color),
        }
        y += h;
    }

    let max = total.saturating_sub(inner.height);
    app.scroll_max.set(max);
    let top = app.scroll.min(max);
    let buf = f.buffer_mut();
    for row in 0..inner.height.min(total - top) {
        for x in 0..inner.width {
            if let (Some(src), Some(dst)) = (content.cell((x, top + row)), buf.cell_mut((inner.x + x, inner.y + row))) {
                *dst = src.clone();
            }
        }
    }
    if max > 0 {
        let mut state = ScrollbarState::new(max as usize).position(top as usize);
        let thumb = if focused { Color::Gray } else { DIM };
        let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(None)
            .thumb_symbol("┃")
            .thumb_style(Style::new().fg(thumb));
        f.render_stateful_widget(bar, area.inner(ratatui::layout::Margin::new(0, 1)), &mut state);
    }
}

/// "Recovered so far: $10,289 · In progress: $7,900". Money back is green.
fn recovered_line(app: &App) -> Line<'static> {
    let parts = app.books.parts();
    if parts.is_empty() {
        return Line::styled(app.books.line(), dim());
    }
    let mut spans = Vec::new();
    for (i, (txt, back)) in parts.into_iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(" · ", dim()));
        }
        spans.push(if back { Span::styled(txt, Style::new().fg(Color::Green)) } else { Span::raw(txt) });
    }
    Line::from(spans)
}

fn footer(f: &mut Frame, app: &App, area: Rect) {
    let inner = area.inner(ratatui::layout::Margin::new(1, 0));
    let [first, second] = Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(inner);
    let left = Line::from(vec![
        Span::styled("Σ ", Style::new().fg(Color::Green).bold()),
        Span::raw(open_total(&app.leaks, &app.st)).bold(),
    ]);
    f.render_widget(Paragraph::new(left), first);
    f.render_widget(Paragraph::new(recovered_line(app).right_aligned()), first);
    let bottom = match &app.toast {
        Some((msg, _)) => Line::from(vec![
            Span::styled("✓ ", Style::new().fg(Color::Green).bold()),
            Span::styled(msg.clone(), Style::new().fg(Color::Green)),
        ]),
        None => hints(&[
            ("↑↓", "move"),
            ("enter", "details"),
            ("d", "draft"),
            ("a", "approve"),
            ("x", "dismiss"),
            ("c", "connect"),
            ("b", "brief"),
            ("q", "quit"),
        ]),
    };
    f.render_widget(Paragraph::new(bottom), second);
}

/// Rows a popup spends on its border and padding.
const POPUP_CHROME: u16 = 4;

/// Clears a centered box, draws its border, and returns the box and the area inside.
fn popup_frame(f: &mut Frame, title: &str, width: u16, content_h: u16) -> (Rect, Rect) {
    let area = f.area();
    let height = (content_h + POPUP_CHROME).min(area.height.saturating_sub(2));
    let width = width.min(area.width);
    let x = area.x + (area.width - width) / 2;
    let y = area.y + (area.height.saturating_sub(height)) / 2;
    let rect = Rect::new(x, y, width, height);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(Color::Gray))
        .title(Span::styled(format!(" {title} "), Style::new().fg(Color::White).bold()))
        .padding(Padding::new(2, 2, 1, 1));
    let inner = block.inner(rect);
    f.render_widget(Clear, rect);
    f.render_widget(block, rect);
    (rect, inner)
}

/// A centered box of short text with whatever was under it cleared away.
fn popup(f: &mut Frame, title: &str, width: u16, lines: Vec<Line<'static>>) {
    let (_, inner) = popup_frame(f, title, width, lines.len() as u16);
    f.render_widget(Paragraph::new(lines), inner);
}

fn confirm(f: &mut Frame, l: &Leak) {
    let width = 76;
    let mut lines = Vec::new();
    plain(&mut lines, &format!("Approve the fix for {}?", l.title), width - 6, Style::new().bold());
    lines.push(Line::styled("Nothing is sent.", dim()));
    lines.push(Line::default());
    lines.push(hints(&[("y", "yes"), ("esc", "no")]));
    popup(f, "Approve", width as u16, lines);
}

fn dismiss(f: &mut Frame, l: &Leak, reason: &str) {
    let width: u16 = 64;
    let field = (width - 8) as usize;
    let shown: String = {
        let n = reason.chars().count();
        reason.chars().skip(n.saturating_sub(field - 3)).collect()
    };
    let mut lines = Vec::new();
    plain(&mut lines, &l.title, (width - 6) as usize, dim());
    lines.push(Line::default());
    lines.push(Line::styled("Why is this wrong?", Style::new().bold()));
    lines.push(Line::styled(format!("╭{}╮", "─".repeat(field)), Style::new().fg(DIM)));
    let pad = field.saturating_sub(shown.chars().count() + 3);
    lines.push(Line::from(vec![
        Span::styled("│ ", Style::new().fg(DIM)),
        Span::raw(shown),
        Span::styled("▏", Style::new().fg(Color::Green)),
        Span::raw(" ".repeat(pad)),
        Span::styled(" │", Style::new().fg(DIM)),
    ]));
    lines.push(Line::styled(format!("╰{}╯", "─".repeat(field)), Style::new().fg(DIM)));
    lines.push(Line::default());
    lines.push(hints(&[("enter", "save"), ("esc", "cancel")]));
    popup(f, "Dismiss", width, lines);
}

/// To and Subject stay on top, the approve line stays at the bottom, and the body
/// between them scrolls when it is longer than the room left.
fn draft(f: &mut Frame, app: &App, l: &Leak, d: &Draft) {
    let width: u16 = 84;
    let w = (width - 6) as usize;
    let rule = || Line::styled("─".repeat(w), Style::new().fg(DIM));
    let head = vec![
        Line::from(vec![Span::styled("To:       ", dim()), Span::raw(d.to.clone())]),
        Line::from(vec![Span::styled("Subject:  ", dim()), Span::raw(d.subject.clone()).bold()]),
        rule(),
    ];
    let mut body = Vec::new();
    for para in d.body.lines() {
        if para.trim().is_empty() {
            body.push(Line::default());
        } else {
            let indent = para.len() - para.trim_start().len();
            for chunk in wrap(para, w - indent) {
                body.push(Line::raw(format!("{}{chunk}", " ".repeat(indent))));
            }
        }
    }
    let mut foot = vec![rule()];
    if !d.goes_to.is_empty() {
        foot.push(Line::from(vec![
            Span::styled("Goes to: ", dim().bold()),
            Span::styled("each customer gets their own email, with only their invoice", dim()),
        ]));
        let wname = d.goes_to.iter().map(|(who, _)| who.chars().count()).max().unwrap_or(0);
        for (who, what) in &d.goes_to {
            foot.push(Line::raw(format!("  {who:<wname$}  {what}")));
        }
        foot.push(rule());
    }
    foot.push(Line::styled(crate::draft::byline(d), dim()));
    if let Some(n) = &d.note {
        plain(&mut foot, n, w, dim());
    }
    checked_lines(&mut foot, &crate::draft::checks(d, l), w);
    foot.push(Line::styled("Nothing is sent until you approve it.", dim()));
    foot.push(Line::default());

    let room = f.area().height.saturating_sub(2 + POPUP_CHROME) as usize;
    let body_h = body.len().min(room.saturating_sub(head.len() + foot.len() + 1));
    let max = body.len() - body_h;
    app.draft_scroll_max.set(max as u16);
    let top = app.draft_scroll.min(max as u16);
    let keys: &[(&str, &str)] = if max > 0 {
        &[("a", "approve"), ("↑↓", "scroll"), ("esc", "close")]
    } else {
        &[("a", "approve"), ("esc", "close")]
    };
    foot.push(hints(keys));

    let content_h = (head.len() + body_h + foot.len()) as u16;
    let (rect, inner) = popup_frame(f, &format!("Draft: {}", l.title), width, content_h);
    let [h, b, ft] = Layout::vertical([
        Constraint::Length(head.len() as u16),
        Constraint::Length(body_h as u16),
        Constraint::Length(foot.len() as u16),
    ])
    .areas(inner);
    f.render_widget(Paragraph::new(head), h);
    f.render_widget(Paragraph::new(body).scroll((top, 0)), b);
    f.render_widget(Paragraph::new(foot), ft);
    if max > 0 {
        let mut state = ScrollbarState::new(max).position(top as usize);
        let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(None)
            .thumb_symbol("┃")
            .thumb_style(Style::new().fg(Color::Gray));
        f.render_stateful_widget(bar, Rect { y: b.y, height: b.height, ..rect }, &mut state);
    }
}

/// The same check list `leaks draft` prints: each figure with a green check, or an
/// amber cross when the records don't back it, wrapped under the label.
fn checked_lines(out: &mut Vec<Line<'static>>, groups: &[Vec<crate::verify::Checked>], width: usize) {
    use crate::ui::{check_rows, CHECK_GAP, CHECK_LABEL, CHECK_LEAD};
    let rows = check_rows(groups, width.saturating_sub(CHECK_LEAD));
    if rows.is_empty() {
        out.push(Line::from(vec![
            Span::styled(format!("{CHECK_LABEL}  "), Style::new().bold()),
            Span::styled("No figures in it to check.", dim()),
        ]));
        return;
    }
    for (r, row) in rows.iter().enumerate() {
        let lead = if r == 0 { format!("{CHECK_LABEL:<CHECK_LEAD$}") } else { " ".repeat(CHECK_LEAD) };
        let mut spans = vec![Span::styled(lead, Style::new().bold())];
        for (i, c) in row.iter().enumerate() {
            if i > 0 {
                spans.push(Span::raw(" ".repeat(CHECK_GAP)));
            }
            spans.push(if c.ok {
                Span::styled(format!("✓ {}", c.text), Style::new().fg(Color::Green))
            } else {
                Span::styled(format!("✗ {}", c.text), Style::new().fg(Color::Yellow))
            });
        }
        out.push(Line::from(spans));
    }
}

fn brief(f: &mut Frame, app: &App) {
    let width: u16 = 76;
    let w = (width - 6) as usize;
    let open: Vec<&Leak> = app.leaks.iter().filter(|l| app.st.status(&l.id).is_none()).take(3).collect();
    let mut lines = vec![Line::raw(app.business.greeting()), Line::default()];
    plain(&mut lines, &brief_title(&open), w, Style::new().bold());
    lines.push(Line::styled(
        format!("{} · week of {}", app.business.name, app.business.as_of.format("%b %-d")),
        dim(),
    ));
    for (i, l) in open.iter().enumerate() {
        lines.push(Line::default());
        hanging(&mut lines, Span::styled(format!("{}. ", i + 1), Style::new().fg(Color::Green).bold()), &l.headline, w);
        lines.push(Line::from(vec![
            Span::raw("   "),
            Span::raw(impact(l)).bold(),
            Span::styled(" · ", dim()),
            Span::styled(confidence_word(l.confidence), Style::new().fg(tone(l.confidence))),
        ]));
    }
    lines.push(Line::default());
    lines.push(recovered_line(app));
    lines.push(Line::default());
    lines.push(hints(&[("esc", "close")]));
    popup(f, "This week", width, lines);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Records;
    use crate::tui::app::Mode;
    use crate::state::State;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use std::path::Path;

    fn records() -> Records {
        Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), 1).unwrap()
    }

    pub(crate) fn render(app: &App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        let buf = t.backend().buffer();
        (0..h)
            .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>().trim_end().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn renders_at_100_by_30() {
        let app = App::new(&records(), State::default());
        let out = render(&app, 100, 30);
        assert!(out.contains("Metro Supply"), "{out}");
        assert!(out.contains("to collect"), "{out}");
        assert!(out.contains("Nothing approved yet"), "{out}");
    }

    #[test]
    fn tiny_terminal_does_not_panic() {
        let app = App::new(&records(), State::default());
        for (w, h) in [(40, 10), (99, 30), (100, 29), (1, 1)] {
            let out = render(&app, w, h);
            assert!(w < 20 || out.contains("Make the window"), "{w}x{h}: {out}");
        }
    }

    #[test]
    fn every_leak_and_overlay_fits() {
        let r = records();
        let mut app = App::new(&r, State::default());
        for i in 0..app.leaks.len() {
            app.selected = i;
            let d = crate::draft::template(&r, app.leak().unwrap());
            for mode in [Mode::Normal, Mode::ConfirmApprove, Mode::DismissReason("dup".into()), Mode::Draft(d), Mode::Brief] {
                app.mode = mode;
                let out = render(&app, 100, 30);
                let want = match app.mode {
                    Mode::Normal => "IF YOU APPROVE",
                    Mode::ConfirmApprove => "y yes",
                    Mode::DismissReason(_) => "enter save",
                    Mode::Draft(_) => "a approve",
                    Mode::Brief => "esc close",
                    Mode::Drafting => "Drafting...",
                };
                if want != "IF YOU APPROVE" {
                    assert!(out.contains(want), "{} {want}:\n{out}", app.leak().unwrap().id);
                }
            }
        }
    }

    #[test]
    fn week_two_footer_shows_what_came_back() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let one = records();
        let mut st = State::default();
        let leaks = crate::detect::scan(&one, &crate::detect::Connected::default());
        for id in ["overdue", "supplier-creep"] {
            crate::actions::approve(&mut st, leaks.iter().find(|l| l.id == id).unwrap());
        }
        crate::actions::next_week(&mut st);
        let two = Records::load(&dir, 2).unwrap();
        let mut app = App::new(&two, st);
        let out = render(&app, 100, 30);
        assert!(out.contains("Recovered so far: $10,289 · In progress: $7,900"), "{out}");
        assert!(out.contains("Nothing was sent. Waiting on customers."), "{out}");
        assert!(out.contains("waiting"), "{out}");
        app.mode = Mode::Brief;
        let out = render(&app, 100, 30);
        assert!(out.contains("Recovered so far: $10,289 · In progress: $7,900"), "{out}");
    }

    /// `cargo test print_screens -- --ignored --nocapture` prints every screen as text.
    #[test]
    #[ignore]
    fn print_screens() {
        let r = records();
        let mut app = App::new(&r, State::default());
        println!("{}", render(&app, 100, 30));
        for i in 0..app.leaks.len() {
            app.selected = i;
            app.mode = Mode::Draft(crate::draft::template(&r, app.leak().unwrap()));
            println!("{}", render(&app, 100, 30));
        }
        for mode in [Mode::ConfirmApprove, Mode::DismissReason("dup".into()), Mode::Brief, Mode::Drafting] {
            app.mode = mode;
            println!("{}", render(&app, 100, 30));
        }
        app.show_draft(long_draft("template"));
        println!("{}", render(&app, 100, 30));
        app.leaks.clear();
        app.mode = Mode::Normal;
        println!("{}", render(&app, 100, 30));
    }

    fn long_draft(source: &str) -> crate::draft::Draft {
        let para = "We have been pricing jobs from the quote and our bills keep coming in higher on the same items every week. ";
        crate::draft::Draft {
            to: "Metro Supply".into(),
            subject: "Pricing on quote Q-2026-031".into(),
            goes_to: vec![],
            body: format!("Hi,\n\n{}\n\n{}\n\nThanks,\nDan\nRidgeline Plumbing", para.repeat(4), para.repeat(3)),
            source: source.into(),
            note: Some("Claude's draft mentioned $4,200, which isn't in the records. Showing the template.".into()),
        }
    }

    #[test]
    fn long_draft_keeps_its_footer() {
        let r = records();
        let mut app = App::new(&r, State::default());
        let d = long_draft("template");
        assert!(d.body.split_whitespace().count() >= 140);
        app.show_draft(d);
        let out = render(&app, 100, 30);
        assert!(out.contains("Nothing is sent until you approve it."), "{out}");
        assert!(out.contains("a approve"), "{out}");
        assert!(out.contains("Drafted from a template"), "{out}");
        assert!(out.contains("isn't in the records"), "{out}");
        assert!(!out.contains("ANTHROPIC_API_KEY"), "{out}");
        assert!(app.draft_scroll_max.get() > 0, "a long body scrolls");
        app.draft_scroll = app.draft_scroll_max.get();
        let out = render(&app, 100, 30);
        assert!(out.contains("Dan"), "{out}");
    }

    #[test]
    fn brief_greets_the_owner() {
        let mut app = App::new(&records(), State::default());
        app.mode = Mode::Brief;
        let out = render(&app, 100, 30);
        assert!(out.contains("Morning, Dan."), "{out}");
    }

    #[test]
    fn draft_says_who_wrote_it() {
        let r = records();
        let mut app = App::new(&r, State::default());
        app.show_draft(crate::draft::template(&r, app.leak().unwrap()));
        let out = render(&app, 100, 30);
        assert!(out.contains("Drafted from a template") && !out.contains("ANTHROPIC_API_KEY"), "{out}");
        app.show_draft(long_draft("Claude (claude-sonnet-5-5)"));
        assert!(render(&app, 100, 30).contains("Drafted by Claude"));
    }

    #[test]
    fn draft_overlay_lists_every_checked_figure_above_a_fixed_footer() {
        let r = records();
        for processor in [false, true] {
            let mut app = App::new(&r, State::default());
            if processor {
                app.leaks = crate::detect::scan(&r, &crate::detect::Connected { processor: true });
            }
            for i in 0..app.leaks.len() {
                app.selected = i;
                let l = app.leak().unwrap().clone();
                let d = crate::draft::template(&r, &l);
                let checks = crate::draft::checks(&d, &l).concat();
                app.show_draft(d);
                let out = render(&app, 100, 30);
                for c in &checks {
                    assert!(out.contains(&format!("✓ {}", c.text)), "{} {}:\n{out}", l.id, c.text);
                }
                let label = if checks.is_empty() { "No figures in it to check." } else { "Checked against the records" };
                assert!(out.contains(label), "{}:\n{out}", l.id);
                for fixed in ["To:", "Subject:", "Nothing is sent until you approve it.", "a approve"] {
                    assert!(out.contains(fixed), "{} {fixed}:\n{out}", l.id);
                }
            }
        }
    }

    #[test]
    fn drafting_shows_a_wait_box() {
        let mut app = App::new(&records(), State::default());
        app.mode = Mode::Drafting;
        assert!(render(&app, 100, 30).contains("Drafting..."));
    }

    #[test]
    fn no_leaks_renders() {
        let mut app = App::new(&records(), State::default());
        app.leaks.clear();
        for mode in [Mode::Normal, Mode::Brief] {
            app.mode = mode;
            let out = render(&app, 100, 30);
            assert!(out.contains("No leaks found in these records."), "{out}");
        }
    }

    #[test]
    fn supplier_creep_detail_draws_the_price_chart() {
        let mut app = App::new(&records(), State::default());
        app.selected = app.leaks.iter().position(|l| l.id == "supplier-creep").unwrap();
        let out = render(&app, 100, 30);
        let braille = out.chars().filter(|c| ('\u{2800}'..='\u{28FF}').contains(c)).count();
        assert!(braille > 60, "{out}");
        for label in ["$42.74", "$38.50", "billed", "quoted", "quote expired Apr 1", "Dec", "Oct"] {
            assert!(out.contains(label), "{label}:\n{out}");
        }
        assert!(out.lines().all(|l| l.chars().count() <= 100), "{out}");
    }

    #[test]
    fn a_chart_too_wide_for_the_pane_takes_no_rows() {
        let mut app = App::new(&records(), State::default());
        for id in ["supplier-creep", "card-rate"] {
            app.selected = app.leaks.iter().position(|l| l.id == id).unwrap();
            assert!(detail_parts(&app, 96).iter().any(|p| matches!(p, Part::Chart(..))), "{id}");
            let narrow = detail_parts(&app, 20);
            assert!(!narrow.iter().any(|p| matches!(p, Part::Chart(..))), "{id}");
            // No blank line left where the chart would have gone: the headline runs
            // straight into the next section's blank line and heading.
            let Part::Lines(lines) = &narrow[0] else { panic!("lines first") };
            let text: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            let at = text.iter().position(|t| t == "HOW IT WAS FOUND").unwrap();
            assert!(text[at - 1].is_empty() && !text[at - 2].is_empty(), "{id}: {text:?}");
        }
    }

    #[test]
    fn card_rate_detail_draws_the_step() {
        let mut app = App::new(&records(), State::default());
        app.selected = app.leaks.iter().position(|l| l.id == "card-rate").unwrap();
        let out = render(&app, 100, 30);
        assert!(out.contains("2.6% ██ ██") && out.contains("██ 3.1%"), "{out}");
        assert!(out.contains("estimated from deposits"), "{out}");
    }

    /// The sparkline shows the rate's shape, so the evidence is numbers only.
    #[test]
    fn rate_evidence_has_no_bar_column() {
        let r = records();
        for processor in [false, true] {
            let leaks = crate::detect::scan(&r, &crate::detect::Connected { processor });
            for l in &leaks {
                for e in &l.evidence {
                    assert!(e.headers.iter().all(|h| !h.is_empty()), "{}: {:?}", l.id, e.headers);
                    assert!(e.rows.iter().flatten().all(|c| !c.contains('█')), "{}: {}", l.id, e.title);
                }
            }
            let rate = leaks.iter().find(|l| l.id == "card-rate").unwrap();
            assert_eq!(rate.evidence[0].headers, ["Month", "Card sales", "Fees", "Rate"]);
        }
        // Scrolled so the evidence heading is the pane's first line, wherever the
        // chart above it ends, the table itself draws no blocks.
        let mut app = App::new(&r, State::default());
        app.selected = app.leaks.iter().position(|l| l.id == "card-rate").unwrap();
        let l = app.leak().unwrap();
        let (heading, top) = (l.evidence[0].title.to_uppercase(), format!("#{} {}", app.selected + 1, l.title));
        let tall = render(&app, 100, 120);
        let row = |needle: &str| tall.lines().position(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle}:\n{tall}"));
        app.scroll = (row(&heading) - row(&top)) as u16;
        let out = render(&app, 100, 30);
        let first = out.lines().position(|l| l.contains("Details")).unwrap() + 1;
        assert!(out.lines().nth(first).unwrap().contains(&heading), "{out}");
        assert!(out.contains("2025-12") && !out.contains('█'), "{out}");
    }
}
