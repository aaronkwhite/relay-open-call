//! Charts in the leak detail. The data is built from the records once, at scan
//! time, so it can be tested on its own. `render` draws it into a ratatui buffer,
//! which `leaks ui` shows in place and `leaks show` prints line by line.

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
    /// The day the quote stopped being valid.
    pub expired: NaiveDate,
    /// The first bill above the quote, where the line jumps.
    pub first_over: NaiveDate,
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

/// The billed price of `quote`'s item from its vendor, every day it was billed.
/// `items` is how many items were overcharged in all, for the caption.
pub fn price_series(r: &Records, quote: &QuoteLine, items: usize) -> Option<PriceSeries> {
    let mut lines: Vec<(NaiveDate, f64)> = r
        .bills
        .iter()
        .filter(|b| b.vendor == quote.vendor && b.sku == quote.sku)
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
        .find(|(day, price)| *day > quote.valid_until && *price > quote.unit_price * 1.01)?
        .0;
    let billed = points.last()?.1;
    // "3/4in type L copper pipe, 10ft" reads "3/4in type L copper pipe, price per 10ft length".
    let what = match quote.description.rsplit_once(", ") {
        Some((name, size)) => format!("{name}, price per {size} length"),
        None => format!("{}, price each", quote.description),
    };
    let caption = if items > 1 { format!("{what} (the largest of {items} items over quote)") } else { what };
    Some(PriceSeries { caption, points, quoted: quote.unit_price, billed, expired: quote.valid_until, first_over })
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
    /// Rows the chart takes, caption included.
    pub fn height(&self) -> u16 {
        match self {
            // Caption, plot, axis, month labels.
            Chart::Price(_) => 1 + PLOT_H + 2,
            // Caption, bars, month labels.
            Chart::Rate(_) => 1 + BARS_H + 1,
        }
    }

    /// Draws into `area`. `tone` is the leak's confidence color.
    pub fn render(&self, area: Rect, buf: &mut Buffer, tone: Color) {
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

/// A braille step line of the billed price, a dashed line at the quote, and a
/// note where the line jumps.
fn price(p: &PriceSeries, area: Rect, buf: &mut Buffer, tone: Color) {
    let (Some(first), Some(last)) = (p.points.first(), p.points.last()) else { return };
    let hi_label = money(p.billed);
    let lo_label = money(p.quoted);
    let gutter = hi_label.chars().count().max(lo_label.chars().count()) as u16 + 2;
    let (hi_name, lo_name) = (" billed", " quoted");
    let right = hi_name.len().max(lo_name.len()) as u16 + 1;
    if area.width <= gutter + right + 10 || area.height < 1 + PLOT_H + 2 {
        return;
    }
    let plot = Rect::new(area.x + gutter, area.y + 1, area.width - gutter - right, PLOT_H);
    buf.set_string(area.x, area.y, &p.caption, dim());

    // Work in dots so every point lands where it is meant to: x across the days,
    // y with the billed price on the top row and the quote on the bottom row.
    let (dots_w, dots_h) = (plot.width as f64 * 2.0, plot.height as f64 * 4.0);
    let days = (last.0 - first.0).num_days().max(1) as f64;
    let x_of = |d: NaiveDate| ((d - first.0).num_days() as f64 / days * (dots_w - 1.0)).round();
    let (top_dot, bottom_dot) = (dots_h - 2.0, 2.0);
    let (lo, hi) = (p.quoted.min(p.billed), p.quoted.max(p.billed));
    let y_of = |v: f64| {
        if hi - lo < 1e-9 { bottom_dot } else { (bottom_dot + (v - lo) / (hi - lo) * (top_dot - bottom_dot)).round() }
    };

    // Lines two dots thick: one-dot braille reads too faint on screen.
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
        let (x0, y0) = (x_of(*day), y_of(*price));
        let x1 = p.points.get(i + 1).map_or(x0, |n| x_of(n.0));
        for x in x0 as usize..=x1 as usize {
            line.extend([(x as f64, y0), (x as f64, y0 - 1.0)]);
        }
        if let Some(n) = p.points.get(i + 1) {
            let y1 = y_of(n.1);
            let (a, b) = (y0.min(y1) as usize - 1, y0.max(y1) as usize);
            // Both dot columns of the cell, so the riser is as heavy as the line.
            let left = x1 - x1 % 2.0;
            for y in a..=b {
                line.extend([(left, y as f64), (left + 1.0, y as f64)]);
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
    let row_of = |y: f64| plot.y + plot.height - 1 - (y as u16) / 4;
    for row in plot.y..plot.y + plot.height {
        buf.set_string(axis_x, row, "│", Style::new().fg(AXIS));
    }
    let (hi_row, lo_row) = (row_of(y_of(p.billed)), row_of(quote_y));
    let label = |buf: &mut Buffer, row: u16, txt: &str, style: Style| {
        let x = axis_x - 1 - txt.chars().count() as u16;
        buf.set_string(x, row, txt, style);
        buf.set_string(axis_x, row, "┤", Style::new().fg(AXIS));
    };
    label(buf, hi_row, &hi_label, Style::new().fg(tone));
    label(buf, lo_row, &lo_label, dim());
    let end = plot.x + plot.width;
    buf.set_string(end, hi_row, hi_name, Style::new().fg(tone));
    buf.set_string(end, lo_row, lo_name, dim());

    let axis_row = plot.y + plot.height;
    buf.set_string(axis_x, axis_row, format!("└{}", "─".repeat(plot.width as usize)), Style::new().fg(AXIS));

    // Every other month along the bottom, from the first full month.
    let labels_row = axis_row + 1;
    let mut m = NaiveDate::from_ymd_opt(first.0.year(), first.0.month(), 1).unwrap_or(first.0);
    if m < first.0 {
        m = m.checked_add_months(chrono::Months::new(1)).unwrap_or(m);
    }
    while m <= last.0 {
        let col = plot.x + (x_of(m) / 2.0) as u16;
        let txt = month_name(m);
        if col + txt.len() as u16 <= end {
            buf.set_string(col, labels_row, &txt, dim());
            buf.set_string(col, axis_row, "┴", Style::new().fg(AXIS));
        }
        m = m.checked_add_months(chrono::Months::new(2)).unwrap_or(last.0 + chrono::Days::new(1));
    }

    // Name the jump beside it, halfway up.
    let jump_col = plot.x + (x_of(p.first_over) / 2.0) as u16;
    let note = format!(
        "quote expired {} · +{} from {}",
        short_date(p.expired),
        pct(p.billed / p.quoted - 1.0),
        short_date(p.first_over)
    );
    let w = note.chars().count() as u16;
    let mid = plot.y + plot.height / 2;
    if jump_col + 2 + w <= end {
        buf.set_string(jump_col + 2, mid, &note, dim());
    } else if jump_col >= plot.x + w + 2 {
        buf.set_string(jump_col - 2 - w, mid, &note, dim());
    }
}

/// One bar per month, the months before the step dim and the rest in the
/// leak's color, with the old and new rates at the ends.
fn rate(s: &RateSeries, area: Rect, buf: &mut Buffer, tone: Color) {
    let n = s.rates.len();
    if n == 0 || area.height < 1 + BARS_H + 1 {
        return;
    }
    let (lo_label, hi_label) = (pct(s.before), pct(s.after));
    let gutter = lo_label.chars().count() as u16 + 1;
    let (bar_w, gap) = (2usize, 1usize);
    let bars_w = (n * (bar_w + gap) - gap) as u16;
    if gutter + bars_w + hi_label.len() as u16 + 1 > area.width {
        return;
    }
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
        Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline")).unwrap()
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
        // Every month Metro billed copper pipe: Nov 2025 (from the 27th) through Nov 2026.
        let r = records();
        let mut billed_months: Vec<String> = r
            .bills
            .iter()
            .filter(|b| b.vendor == "Metro Supply" && b.sku == "CU-PIPE-10")
            .map(|b| b.bill_date.format("%Y-%m").to_string())
            .collect();
        billed_months.sort();
        billed_months.dedup();
        let mut months: Vec<String> = p.points.iter().map(|(d, _)| d.format("%Y-%m").to_string()).collect();
        months.dedup();
        assert_eq!(months, billed_months);
        assert_eq!(months.len(), 13);
        assert!(p.points.windows(2).all(|w| w[0].0 < w[1].0), "one point per day, in order");
    }

    #[test]
    fn price_jumps_from_the_quote_in_april() {
        let Chart::Price(p) = chart(false, "supplier-creep") else { panic!("price chart") };
        let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
        assert!(close(p.quoted, 38.50));
        assert!(close(p.billed, 42.74));
        assert_eq!(p.expired, d(4, 1));
        assert_eq!(p.first_over, d(4, 14));
        for (day, price) in &p.points {
            if *day <= p.expired {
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

    #[test]
    fn other_leaks_have_no_chart() {
        for l in scan(&records(), &Connected::default()) {
            assert_eq!(l.chart.is_some(), l.id == "supplier-creep" || l.id == "card-rate", "{}", l.id);
        }
    }
}
