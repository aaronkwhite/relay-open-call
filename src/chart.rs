//! Charts in the leak detail. The data is built from the records once, at scan
//! time, so it can be tested on its own. `render` draws it into a ratatui buffer,
//! which `leeks ui` shows in place and `leeks show` prints line by line.

use crate::data::{QuoteLine, Records};
use crate::model::{money, pct};
use chrono::{Datelike, NaiveDate};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::Marker;
use ratatui::widgets::canvas::{Canvas, Points};
use ratatui::widgets::{Sparkline, SparklineBar, Widget};

/// What a leak's chart shows.
#[derive(Debug, Clone)]
pub enum Chart {
    Price(PriceSeries),
    Rate(RateSeries),
}

/// One item's billed unit price over time, against the price it was quoted at.
#[derive(Debug, Clone)]
pub struct PriceSeries {
    pub caption: String,
    /// One point per bill date: the unit price billed that day, oldest first.
    pub points: Vec<(NaiveDate, f64)>,
    pub quoted: f64,
    /// The latest billed price.
    pub billed: f64,
    /// The last day the quote is good for.
    pub valid_until: NaiveDate,
    /// The first bill above the quote, where the line jumps.
    pub first_over: NaiveDate,
    /// The report year the chart spans: `start` up to, not including, `end`.
    pub start: NaiveDate,
    pub end: NaiveDate,
}

/// The effective card rate, month by month.
#[derive(Debug, Clone)]
pub struct RateSeries {
    pub caption: String,
    /// Months like "2026-06", oldest first, with the rate for each.
    pub months: Vec<String>,
    pub rates: Vec<f64>,
    /// Index of the first month at the higher rate.
    pub step: Option<usize>,
    /// The rate before and after, as the leak's math states them.
    pub before: f64,
    pub after: f64,
}

/// The billed price of `quote`'s item from its vendor, every day it was billed in
/// the 12 months to `as_of`. `items` is how many items were overcharged in all,
/// for the caption.
pub fn price_series(r: &Records, quote: &QuoteLine, items: usize) -> Option<PriceSeries> {
    let end = r.business.as_of;
    let start = end.checked_sub_months(chrono::Months::new(12))?;
    let mut lines: Vec<(NaiveDate, f64)> = r
        .bills
        .iter()
        .filter(|b| b.vendor == quote.vendor && b.sku == quote.sku)
        .filter(|b| b.bill_date >= start && b.bill_date < end)
        .map(|b| (b.bill_date, b.unit_price))
        .collect();
    // By date; on a day with more than one line, the highest price billed.
    lines.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut points: Vec<(NaiveDate, f64)> = Vec::new();
    for (day, price) in lines {
        match points.last_mut() {
            Some(last) if last.0 == day => last.1 = price,
            _ => points.push((day, price)),
        }
    }
    let first_over = points
        .iter()
        .find(|(day, price)| (quote.quote_date..=quote.valid_until).contains(day) && *price > quote.unit_price * 1.01)?
        .0;
    let billed = points.last()?.1;
    // "3/4in type L copper pipe, 10ft" reads "3/4in type L copper pipe, price per 10ft length".
    let what = match quote.description.rsplit_once(", ") {
        Some((name, size)) => format!("{name}, price per {size} length"),
        None => format!("{}, price each", quote.description),
    };
    let caption = if items > 1 { format!("{what} (the largest of {items} items over quote)") } else { what };
    Some(PriceSeries { caption, points, quoted: quote.unit_price, billed, valid_until: quote.valid_until, first_over, start, end })
}

/// `months` pairs a month like "2026-06" with its effective rate.
pub fn rate_series(months: &[(String, f64)], before: f64, after: f64, estimated: bool) -> Option<RateSeries> {
    if months.len() < 2 {
        return None;
    }
    let rates: Vec<f64> = months.iter().map(|m| m.1).collect();
    // The same rule the detector uses: a rise of more than a quarter point.
    let step = rates.windows(2).position(|w| w[1] - w[0] > 0.0025).map(|i| i + 1);
    let caption = if estimated {
        "Effective card rate by month, estimated from deposits"
    } else {
        "Effective card rate by month, from processor statements"
    };
    Some(RateSeries {
        caption: caption.into(),
        months: months.iter().map(|m| m.0.clone()).collect(),
        rates,
        step,
        before,
        after,
    })
}

// ---------------------------------------------------------------- drawing

const AXIS: Color = Color::DarkGray;
/// Rows of braille between the billed and quoted prices.
const PLOT_H: u16 = 5;
/// Rows the rate bars stand in.
const BARS_H: u16 = 2;

fn dim() -> Style {
    Style::new().add_modifier(Modifier::DIM)
}

impl Chart {
    /// Rows the chart takes at `width`, caption included. 0 when it can't be drawn
    /// that narrow, so nothing is set aside for it.
    pub fn height(&self, width: u16) -> u16 {
        match self {
            // Caption, plot, axis, month labels.
            Chart::Price(p) if price_layout(p, width).is_some() => 1 + PLOT_H + 2,
            // Caption, bars, month labels.
            Chart::Rate(s) if rate_layout(s, width).is_some() => 1 + BARS_H + 1,
            _ => 0,
        }
    }

    /// Draws into `area`. `tone` is the leak's confidence color. Draws nothing
    /// when `area` is smaller than `height` asks for.
    pub fn render(&self, area: Rect, buf: &mut Buffer, tone: Color) {
        let h = self.height(area.width);
        if h == 0 || area.height < h {
            return;
        }
        match self {
            Chart::Price(p) => price(p, area, buf, tone),
            Chart::Rate(s) => rate(s, area, buf, tone),
        }
    }
}

fn month_name(d: NaiveDate) -> String {
    d.format("%b").to_string()
}

fn short_date(d: NaiveDate) -> String {
    d.format("%b %-d").to_string()
}

/// Columns for the price labels on the left and the line names on the right,
/// or None when the plot would be too narrow to read.
fn price_layout(p: &PriceSeries, width: u16) -> Option<(u16, u16)> {
    p.points.first()?;
    let gutter = money(p.billed).chars().count().max(money(p.quoted).chars().count()) as u16 + 2;
    let names: &[&str] = if same_row(p) { &[SAME_NAME] } else { &[HI_NAME, LO_NAME] };
    let right = names.iter().map(|n| n.len()).max().unwrap_or(0) as u16 + 1;
    (width > gutter + right + 30).then_some((gutter, right))
}

/// Dots from the bottom of the plot for the lowest and highest line.
const BOTTOM_DOT: f64 = 2.0;
const TOP_DOT: f64 = PLOT_H as f64 * 4.0 - 2.0;

/// Where `v` sits, in dots up from the bottom of the plot. The scale covers every
/// price on the chart, the quote included, so nothing lands outside it.
fn y_dot(p: &PriceSeries, v: f64) -> f64 {
    let prices = p.points.iter().map(|pt| pt.1).chain([p.quoted, p.billed]);
    let (mut lo, mut hi) = prices.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
    if hi - lo < 0.01 {
        // One price throughout: a flat line halfway up.
        (lo, hi) = (lo - 1.0, hi + 1.0);
    }
    (BOTTOM_DOT + (v - lo) / (hi - lo) * (TOP_DOT - BOTTOM_DOT)).round().clamp(BOTTOM_DOT, TOP_DOT)
}

/// Plot row (0 at the top) a dot height falls in.
fn row_from_top(y: f64) -> u16 {
    (PLOT_H - 1).saturating_sub(y as u16 / 4)
}

/// The billed and quoted lines fall on the same row, so they share one label.
fn same_row(p: &PriceSeries) -> bool {
    row_from_top(y_dot(p, p.billed)) == row_from_top(y_dot(p, p.quoted))
}

const HI_NAME: &str = " billed";
const LO_NAME: &str = " quoted";
/// Both lines on one row: the price billed is the quoted one.
const SAME_NAME: &str = " at quote";

/// A braille step line of the billed price, a dashed line at the quote, and a
/// note where the line jumps.
fn price(p: &PriceSeries, area: Rect, buf: &mut Buffer, tone: Color) {
    let Some((gutter, right)) = price_layout(p, area.width) else { return };
    let plot = Rect::new(area.x + gutter, area.y + 1, area.width - gutter - right, PLOT_H);
    buf.set_string(area.x, area.y, &p.caption, dim());

    // Work in dots so every point lands where it is meant to: x across the report
    // year, y across every price on the chart, the highest on the top row.
    let (dots_w, dots_h) = (plot.width as f64 * 2.0, plot.height as f64 * 4.0);
    let (start, end) = (p.start.min(p.points[0].0), p.end.max(p.points[p.points.len() - 1].0));
    let days = (end - start).num_days().max(1) as f64;
    let x_of = |d: NaiveDate| ((d - start).num_days() as f64 / days * (dots_w - 1.0)).round().clamp(0.0, dots_w - 1.0);
    let y_of = |v: f64| y_dot(p, v);

    // Lines two dots thick: one-dot braille reads too faint on screen. Every y
    // drawn is between BOTTOM_DOT - 1 and TOP_DOT, inside the plot.
    let mut dashes = Vec::new();
    let quote_y = y_of(p.quoted);
    for x in 0..dots_w as usize {
        if (x / 2) % 3 != 2 {
            dashes.extend([(x as f64, quote_y), (x as f64, quote_y - 1.0)]);
        }
    }
    // Each price holds until the next bill, so the line steps.
    let mut line = Vec::new();
    for (i, (day, price)) in p.points.iter().enumerate() {
        let (x0, y0) = (x_of(*day) as usize, y_of(*price));
        let next = p.points.get(i + 1);
        let x1 = next.map_or(x0, |n| x_of(n.0) as usize).max(x0);
        for x in x0..=x1 {
            line.extend([(x as f64, y0), (x as f64, y0 - 1.0)]);
        }
        if let Some(n) = next {
            let y1 = y_of(n.1);
            let (a, b) = ((y0.min(y1) as usize).saturating_sub(1), y0.max(y1) as usize);
            // Both dot columns of the cell, so the riser is as heavy as the line.
            let left = x1 - x1 % 2;
            let cols = [left, (left + 1).min(dots_w as usize - 1)];
            for y in a..=b {
                line.extend(cols.map(|x| (x as f64, y as f64)));
            }
        }
    }
    Canvas::default()
        .marker(Marker::Braille)
        .x_bounds([0.0, dots_w - 1.0])
        .y_bounds([0.0, dots_h - 1.0])
        .paint(|ctx| {
            ctx.draw(&Points { coords: &dashes, color: AXIS });
            ctx.draw(&Points { coords: &line, color: tone });
        })
        .render(plot, buf);

    // Axis, price labels on the left, names on the right.
    let axis_x = plot.x - 1;
    let row_of = |y: f64| plot.y + row_from_top(y);
    for row in plot.y..plot.y + plot.height {
        buf.set_string(axis_x, row, "│", Style::new().fg(AXIS));
    }
    let label = |buf: &mut Buffer, row: u16, txt: &str, style: Style| {
        let x = axis_x.saturating_sub(1 + txt.chars().count() as u16).max(area.x);
        buf.set_string(x, row, txt, style);
        buf.set_string(axis_x, row, "┤", Style::new().fg(AXIS));
    };
    let end_x = plot.x + plot.width;
    let (hi_row, lo_row) = (row_of(y_of(p.billed)), row_of(quote_y));
    if same_row(p) {
        label(buf, hi_row, &money(p.billed), Style::new().fg(tone));
        buf.set_string(end_x, hi_row, SAME_NAME, Style::new().fg(tone));
    } else {
        label(buf, hi_row, &money(p.billed), Style::new().fg(tone));
        label(buf, lo_row, &money(p.quoted), dim());
        buf.set_string(end_x, hi_row, HI_NAME, Style::new().fg(tone));
        buf.set_string(end_x, lo_row, LO_NAME, dim());
    }

    let axis_row = plot.y + plot.height;
    buf.set_string(axis_x, axis_row, format!("└{}", "─".repeat(plot.width as usize)), Style::new().fg(AXIS));

    // Every other month along the bottom, from the first full month.
    let labels_row = axis_row + 1;
    let mut m = NaiveDate::from_ymd_opt(start.year(), start.month(), 1).unwrap_or(start);
    if m < start {
        m = m.checked_add_months(chrono::Months::new(1)).unwrap_or(end);
    }
    while m < end {
        let col = plot.x + (x_of(m) / 2.0) as u16;
        let txt = month_name(m);
        if col + txt.len() as u16 <= end_x {
            buf.set_string(col, labels_row, &txt, dim());
            buf.set_string(col, axis_row, "┴", Style::new().fg(AXIS));
        }
        m = m.checked_add_months(chrono::Months::new(2)).unwrap_or(end);
    }

    // Name the jump beside it, on a row between the two lines, when there is one
    // and the note fits on either side.
    if lo_row < hi_row + 2 {
        return;
    }
    let jump_col = plot.x + (x_of(p.first_over) / 2.0) as u16;
    let change = p.billed / p.quoted - 1.0;
    let note = format!(
        "{}{} from {} · quote good to {}",
        if change >= 0.0 { "+" } else { "" },
        pct(change),
        short_date(p.first_over),
        short_date(p.valid_until)
    );
    let w = note.chars().count() as u16;
    let mid = (hi_row + lo_row) / 2;
    if jump_col + 2 + w <= end_x {
        buf.set_string(jump_col + 2, mid, &note, dim());
    } else if jump_col >= plot.x + w + 2 {
        buf.set_string(jump_col - 2 - w, mid, &note, dim());
    }
}

/// The left gutter for the rate bars, or None when they don't fit in `width`.
fn rate_layout(s: &RateSeries, width: u16) -> Option<u16> {
    let n = s.rates.len();
    if n == 0 {
        return None;
    }
    let gutter = pct(s.before).chars().count() as u16 + 1;
    let bars_w = (n * (BAR_W + BAR_GAP) - BAR_GAP) as u16;
    (gutter + bars_w + (pct(s.after).chars().count() as u16) < width).then_some(gutter)
}

const BAR_W: usize = 2;
const BAR_GAP: usize = 1;

/// One bar per month, the months before the step dim and the rest in the
/// leak's color, with the old and new rates at the ends.
fn rate(s: &RateSeries, area: Rect, buf: &mut Buffer, tone: Color) {
    let Some(gutter) = rate_layout(s, area.width) else { return };
    let n = s.rates.len();
    let (lo_label, hi_label) = (pct(s.before), pct(s.after));
    let (bar_w, gap) = (BAR_W, BAR_GAP);
    let bars_w = (n * (bar_w + gap) - gap) as u16;
    buf.set_string(area.x, area.y, &s.caption, dim());

    // Bars measured from a floor below the lowest rate, so the low months stand half as
    // tall as the highest and a half-point step still shows.
    let min = s.rates.iter().copied().fold(f64::INFINITY, f64::min);
    let max = s.rates.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let floor = min - (max - min).max(0.001);
    let scale = |r: f64| ((r - floor) * 100_000.0).round().max(1.0) as u64;
    let step = s.step.unwrap_or(n);
    let mut data: Vec<SparklineBar> = Vec::new();
    for (i, r) in s.rates.iter().enumerate() {
        let style = if i >= step { Style::new().fg(tone) } else { Style::new().fg(AXIS) };
        for _ in 0..bar_w {
            data.push(SparklineBar::from(scale(*r)).style(style));
        }
        if i + 1 < n {
            data.push(SparklineBar::from(None::<u64>));
        }
    }
    let bars = Rect::new(area.x + gutter, area.y + 1, bars_w, BARS_H);
    Sparkline::default().data(data).max(scale(max)).render(bars, buf);

    let low_row = bars.y + bars.height - 1;
    buf.set_string(area.x, low_row, &lo_label, dim());
    buf.set_string(bars.x + bars.width + 1, bars.y, &hi_label, Style::new().fg(tone));

    // First month, the step, and the last month under their bars.
    let labels_row = bars.y + bars.height;
    let mut marks = vec![0, n - 1];
    if let Some(i) = s.step {
        marks.insert(1, i);
    }
    for i in marks {
        let txt = NaiveDate::parse_from_str(&format!("{}-01", s.months[i]), "%Y-%m-%d")
            .map(month_name)
            .unwrap_or_else(|_| s.months[i].clone());
        let style = if Some(i) == s.step { Style::new().fg(tone) } else { dim() };
        buf.set_string(bars.x + (i * (bar_w + gap)) as u16, labels_row, &txt, style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::{scan, Connected};
    use std::path::Path;

    fn records() -> Records {
        Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), 1).unwrap()
    }

    fn chart(processor: bool, id: &str) -> Chart {
        let leaks = scan(&records(), &Connected { processor });
        leaks.into_iter().find(|l| l.id == id).and_then(|l| l.chart).expect("leak has a chart")
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.005
    }

    #[test]
    fn price_chart_is_metro_copper_pipe_over_the_year() {
        let Chart::Price(p) = chart(false, "supplier-creep") else { panic!("price chart") };
        assert!(p.caption.starts_with("3/4in type L copper pipe"), "{}", p.caption);
        // The 12 months the header names, Nov 30, 2025 up to Nov 30, 2026. The few
        // November 2025 bills before that are left out.
        let (start, end) = (date(2025, 11, 30), date(2026, 11, 30));
        assert_eq!((p.start, p.end), (start, end));
        let r = records();
        let mut billed_months: Vec<String> = r
            .bills
            .iter()
            .filter(|b| b.vendor == "Metro Supply" && b.sku == "CU-PIPE-10")
            .filter(|b| b.bill_date >= start && b.bill_date < end)
            .map(|b| b.bill_date.format("%Y-%m").to_string())
            .collect();
        billed_months.sort();
        billed_months.dedup();
        let mut months: Vec<String> = p.points.iter().map(|(d, _)| d.format("%Y-%m").to_string()).collect();
        months.dedup();
        assert_eq!(months, billed_months);
        // Nov 30, 2025 is inside the window, so its bills start the chart.
        assert_eq!(months.len(), 13);
        assert_eq!(months.first().map(String::as_str), Some("2025-11"));
        assert!(p.points.windows(2).all(|w| w[0].0 < w[1].0), "one point per day, in order");
    }

    #[test]
    fn price_jumps_from_the_quote_in_april() {
        let Chart::Price(p) = chart(false, "supplier-creep") else { panic!("price chart") };
        let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
        assert!(close(p.quoted, 38.50));
        assert!(close(p.billed, 42.74));
        assert_eq!(p.valid_until, d(12, 31));
        assert_eq!(p.first_over, d(4, 14));
        for (day, price) in &p.points {
            if *day < p.first_over {
                assert!(close(*price, 38.50), "{day} {price}");
            }
            if *day >= p.first_over {
                assert!(close(*price, 42.74), "{day} {price}");
            }
        }
        assert!(p.points.iter().filter(|(day, _)| *day >= p.first_over).count() > 100);
    }

    #[test]
    fn rate_steps_up_in_june() {
        for processor in [false, true] {
            let Chart::Rate(s) = chart(processor, "card-rate") else { panic!("rate chart") };
            assert_eq!(s.months.len(), s.rates.len());
            assert_eq!(s.months.first().map(String::as_str), Some("2025-12"));
            assert_eq!(s.months.last().map(String::as_str), Some("2026-11"));
            let step = s.step.expect("a step");
            assert_eq!(s.months[step], "2026-06", "processor {processor}");
            assert!((s.before - 0.026).abs() < 0.0005 && (s.after - 0.031).abs() < 0.0005, "{} {}", s.before, s.after);
            // Within a twentieth of a point: deposits carry rounding, statements don't.
            let near = |a: f64, b: f64| (a - b).abs() < 0.0005;
            assert!(s.rates[..step].iter().all(|r| near(*r, 0.026)), "{:?}", s.rates);
            assert!(s.rates[step..].iter().all(|r| near(*r, 0.031)), "{:?}", s.rates);
        }
        let Chart::Rate(est) = chart(false, "card-rate") else { panic!() };
        assert!(est.caption.contains("estimated from deposits"), "{}", est.caption);
        let Chart::Rate(con) = chart(true, "card-rate") else { panic!() };
        assert!(con.caption.contains("processor statements"), "{}", con.caption);
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn metro_pipe(r: &Records) -> QuoteLine {
        r.quotes.iter().find(|q| q.quote_id == "Q-2026-031" && q.sku == "CU-PIPE-10").unwrap().clone()
    }

    /// A copper pipe bill line from Metro Supply on `day` at `price`.
    fn pipe_bill(r: &Records, day: NaiveDate, price: f64) -> crate::data::BillLine {
        let mut b = r.bills.iter().find(|b| b.sku == "CU-PIPE-10" && b.vendor == "Metro Supply").unwrap().clone();
        b.bill_date = day;
        b.unit_price = price;
        b
    }

    /// A series over the report year with the given (date, price) points.
    fn series(points: &[(NaiveDate, f64)], quoted: f64, billed: f64) -> PriceSeries {
        PriceSeries {
            caption: "Test pipe, price per 10ft length".into(),
            points: points.to_vec(),
            quoted,
            billed,
            valid_until: date(2026, 12, 31),
            first_over: date(2026, 4, 14),
            start: date(2025, 12, 1),
            end: date(2026, 12, 1),
        }
    }

    /// Draws `c` at `area` inside a larger buffer and returns it.
    fn draw(c: &Chart, area: Rect) -> Buffer {
        let outer = Rect::new(0, 0, area.right() + 4, area.bottom() + 4);
        let mut buf = Buffer::empty(outer);
        c.render(area, &mut buf, Color::Green);
        buf
    }

    fn rows(buf: &Buffer) -> Vec<String> {
        let a = buf.area;
        (a.top()..a.bottom()).map(|y| (a.left()..a.right()).map(|x| buf[(x, y)].symbol()).collect()).collect()
    }

    fn is_braille(s: &str) -> bool {
        s.chars().any(|c| ('\u{2801}'..='\u{28FF}').contains(&c))
    }

    /// Every braille cell lies inside the plot: below the caption, above the axis.
    fn braille_inside(buf: &Buffer, area: Rect) -> usize {
        let mut n = 0;
        for y in buf.area.top()..buf.area.bottom() {
            for x in buf.area.left()..buf.area.right() {
                if is_braille(buf[(x, y)].symbol()) {
                    assert!(x >= area.x && x < area.right() && y > area.y && y < area.y + 1 + PLOT_H, "braille at {x},{y}");
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn same_day_lines_make_one_point_at_the_highest_price() {
        let mut r = records();
        let day = date(2026, 6, 10);
        r.bills.push(pipe_bill(&r, day, 40.00));
        r.bills.push(pipe_bill(&r, day, 44.10));
        let p = price_series(&r, &metro_pipe(&r), 1).unwrap();
        let on_day: Vec<f64> = p.points.iter().filter(|(d, _)| *d == day).map(|(_, v)| *v).collect();
        assert_eq!(on_day.len(), 1);
        assert!(close(on_day[0], 44.10), "{on_day:?}");
        assert!(p.points.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn a_month_with_no_bills_still_draws() {
        let mut r = records();
        r.bills.retain(|b| !(b.sku == "CU-PIPE-10" && b.bill_date.format("%Y-%m").to_string() == "2026-08"));
        let p = price_series(&r, &metro_pipe(&r), 1).unwrap();
        let mut months: Vec<String> = p.points.iter().map(|(d, _)| d.format("%Y-%m").to_string()).collect();
        months.dedup();
        assert_eq!(months.len(), 12);
        assert!(!months.contains(&"2026-08".to_string()));
        let area = Rect::new(2, 1, 96, Chart::Price(p.clone()).height(96));
        let buf = draw(&Chart::Price(p), area);
        assert!(braille_inside(&buf, area) > 60);
        // The price holds through August, so the billed line has no hole on its row.
        let top = &rows(&buf)[area.y as usize + 1];
        let line: String = top.chars().skip_while(|c| !is_braille(&c.to_string())).take_while(|c| is_braille(&c.to_string())).collect();
        assert!(line.chars().count() > 40, "{top}");
    }

    #[test]
    fn prices_off_the_quote_and_latest_bill_stay_inside() {
        // One line billed below the quote, one above the latest price.
        let mut r = records();
        r.bills.push(pipe_bill(&r, date(2026, 2, 3), 30.00));
        r.bills.push(pipe_bill(&r, date(2026, 7, 8), 55.00));
        let p = price_series(&r, &metro_pipe(&r), 1).unwrap();
        let c = Chart::Price(p);
        let area = Rect::new(3, 2, 96, c.height(96));
        let buf = draw(&c, area);
        assert!(braille_inside(&buf, area) > 60);
        // The low point reaches the bottom row of the plot, the high one the top row.
        let rows = rows(&buf);
        assert!(is_braille(&rows[area.y as usize + 1]), "{}", rows.join("\n"));
        assert!(is_braille(&rows[(area.y + PLOT_H) as usize]), "{}", rows.join("\n"));
    }

    #[test]
    fn billed_at_the_quote_gets_one_label() {
        let flat = series(&[(date(2025, 12, 2), 38.5), (date(2026, 6, 1), 38.5), (date(2026, 11, 30), 38.5)], 38.5, 38.5);
        let c = Chart::Price(flat);
        let area = Rect::new(0, 0, 96, c.height(96));
        let buf = draw(&c, area);
        let rows = rows(&buf);
        assert!(rows.iter().all(|r| !(r.contains("billed") && r.contains("quoted"))), "{}", rows.join("\n"));
        assert_eq!(rows.iter().filter(|r| r.contains("$38.50")).count(), 1, "{}", rows.join("\n"));
        assert!(rows.iter().any(|r| r.contains("at quote")), "{}", rows.join("\n"));
        assert!(braille_inside(&buf, area) > 40, "{}", rows.join("\n"));
    }

    #[test]
    fn a_single_point_draws() {
        let one = series(&[(date(2026, 5, 5), 42.74)], 38.5, 42.74);
        let c = Chart::Price(one);
        let area = Rect::new(0, 0, 96, c.height(96));
        let buf = draw(&c, area);
        assert!(braille_inside(&buf, area) > 0);
    }

    #[test]
    fn small_areas_draw_nothing_and_take_no_rows() {
        let charts = [chart(false, "supplier-creep"), chart(false, "card-rate")];
        for c in &charts {
            assert!(c.height(96) > 0);
            for w in [0u16, 1, 10, 20] {
                assert_eq!(c.height(w), 0, "width {w}");
            }
            for area in [Rect::new(0, 0, 0, 0), Rect::new(0, 0, 1, 1), Rect::new(0, 0, 20, 8), Rect::new(0, 0, 96, 2), Rect::new(1, 1, 30, 3)] {
                let buf = draw(c, area);
                assert!(rows(&buf).iter().all(|r| r.trim().is_empty()), "{area:?}");
            }
        }
    }

    #[test]
    fn other_leaks_have_no_chart() {
        for l in scan(&records(), &Connected::default()) {
            assert_eq!(l.chart.is_some(), l.id == "supplier-creep" || l.id == "card-rate", "{}", l.id);
        }
    }
}
