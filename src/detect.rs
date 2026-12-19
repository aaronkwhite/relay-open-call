//! Leak detectors. Plain rules over the records, so every finding has exact
//! math behind it. No model decides whether a leak exists.

use crate::data::Records;
use crate::model::*;
use chrono::{Datelike, Duration, NaiveDate};
use std::collections::{BTreeMap, HashMap};

/// Sources the owner has connected beyond what the bank already sees.
#[derive(Debug, Clone, Default)]
pub struct Connected {
    pub processor: bool,
}

pub fn scan(r: &Records, c: &Connected) -> Vec<Leak> {
    let mut leaks: Vec<Leak> = [
        supplier_creep(r),
        card_rate(r, c),
        overdue(r),
        stale_pricing(r),
    ]
    .into_iter()
    .flatten()
    .collect();
    leaks.extend(recurring(r));
    leaks.sort_by(|a, b| {
        // Confirmed first, then by dollars.
        (b.confidence == Confidence::Confirmed)
            .cmp(&(a.confidence == Confidence::Confirmed))
            .then(b.weight().total_cmp(&a.weight()))
    });
    leaks
}

fn month(d: NaiveDate) -> String {
    format!("{}-{:02}", d.year(), d.month())
}

fn months_between(a: NaiveDate, b: NaiveDate) -> f64 {
    ((b - a).num_days() as f64 / 30.44).max(1.0)
}

// ---------------------------------------------------------------- supplier

/// A vendor other than `flagged` that raised a price after sending a new quote, as one
/// sentence of the logic: it is the proof that re-quoting isn't flagged.
fn requoted_vendor(r: &Records, flagged: &str) -> Option<String> {
    let mut best: Option<(&crate::data::QuoteLine, f64, &str)> = None;
    for new in r.quotes.iter().filter(|q| q.vendor != flagged) {
        let old = r
            .quotes
            .iter()
            .filter(|o| o.vendor == new.vendor && o.sku == new.sku && o.quote_date < new.quote_date)
            .max_by_key(|o| o.quote_date);
        let Some(old) = old else { continue };
        let rise = new.unit_price / old.unit_price - 1.0;
        // Only a raise that was actually billed at the new price counts.
        let billed = r.bills.iter().any(|b| b.vendor == new.vendor && b.sku == new.sku && b.unit_price > old.unit_price * 1.01);
        if billed && best.is_none_or(|(_, r0, _)| rise > r0) {
            best = Some((new, rise, new.description.split(',').next().unwrap_or(&new.description)));
        }
    }
    let (q, rise, item) = best?;
    Some(format!(
        "{} raised {item} {:.0}% but sent quote {} on {} first, so it isn't flagged.",
        q.vendor,
        rise * 100.0,
        q.quote_id,
        spoken_date(q.quote_date, r.business.as_of)
    ))
}

/// Billed unit price vs the quoted unit price the job was priced from,
/// while the quote was still good. Fixed-price jobs absorb the difference.
pub fn supplier_creep(r: &Records) -> Option<Leak> {
    let quotes: HashMap<(&str, &str, &str), &crate::data::QuoteLine> = r
        .quotes
        .iter()
        .map(|q| ((q.vendor.as_str(), q.sku.as_str(), q.quote_id.as_str()), q))
        .collect();

    struct Hit<'a> {
        vendor: &'a str,
        sku: &'a str,
        desc: &'a str,
        quoted: f64,
        billed: f64,
        qty: f64,
        date: NaiveDate,
        job: &'a str,
        valid_until: NaiveDate,
        quote_id: &'a str,
    }
    let mut hits = vec![];
    for b in &r.bills {
        let Some(job) = r.job(&b.job_id) else { continue };
        let Some(q) = quotes.get(&(b.vendor.as_str(), b.sku.as_str(), job.quote_id.as_str())) else {
            continue;
        };
        let in_force = b.bill_date >= q.quote_date && b.bill_date <= q.valid_until;
        if in_force && b.unit_price > q.unit_price * 1.01 {
            hits.push(Hit {
                vendor: &b.vendor,
                sku: &b.sku,
                desc: &b.description,
                quoted: q.unit_price,
                billed: b.unit_price,
                qty: b.qty,
                date: b.bill_date,
                job: &b.job_id,
                valid_until: q.valid_until,
                quote_id: &q.quote_id,
            });
        }
    }
    if hits.is_empty() {
        return None;
    }
    // Report the vendor with the most overcharge.
    let mut by_vendor: HashMap<&str, f64> = HashMap::new();
    for h in &hits {
        *by_vendor.entry(h.vendor).or_default() += (h.billed - h.quoted) * h.qty;
    }
    let (vendor, total) = by_vendor.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let hits: Vec<_> = hits.into_iter().filter(|h| h.vendor == vendor).collect();
    let first = hits.iter().map(|h| h.date).min()?;
    let span = months_between(first, r.business.as_of);
    let per_month = total / span;
    let annual = per_month * 12.0;
    let jobs: std::collections::BTreeSet<&str> = hits.iter().map(|h| h.job).collect();
    let avg_pct = hits.iter().map(|h| h.billed / h.quoted - 1.0).sum::<f64>() / hits.len() as f64;
    let q = &hits[0];
    // Credits the vendor has already sent back come off what's owed. The yearly
    // estimate stays: they're still billing above the quote.
    let credited: f64 = r
        .transactions
        .iter()
        .filter(|t| t.category == "supplier_credit" && t.counterparty == vendor && t.date <= r.business.as_of)
        .map(|t| t.amount)
        .sum();
    let still = (total - credited).max(0.0);
    let owed = (still >= 0.005).then_some(still);

    // One evidence row per SKU.
    let mut per_sku: BTreeMap<&str, (&str, f64, f64, f64, f64)> = BTreeMap::new();
    for h in &hits {
        let e = per_sku.entry(h.sku).or_insert((h.desc, h.quoted, h.billed, 0.0, 0.0));
        e.2 = h.billed;
        e.3 += h.qty;
        e.4 += (h.billed - h.quoted) * h.qty;
    }
    let sku_rows = per_sku
        .iter()
        .map(|(sku, (desc, quoted, billed, qty, over))| {
            vec![
                sku.to_string(),
                desc.to_string(),
                money(*quoted),
                money(*billed),
                pct(billed / quoted - 1.0),
                count(qty.round() as usize),
                money(*over),
            ]
        })
        .collect();
    // The chart follows the item with the most dollars over quote.
    let top = per_sku.iter().max_by(|a, b| a.1.4.total_cmp(&b.1.4)).map(|(sku, _)| *sku);
    let chart = top
        .and_then(|sku| quotes.get(&(vendor, sku, q.quote_id)))
        .and_then(|quote| crate::chart::price_series(r, quote, per_sku.len()))
        .map(crate::chart::Chart::Price);
    let mut recent: Vec<&Hit> = hits.iter().collect();
    recent.sort_by_key(|h| std::cmp::Reverse(h.date));
    let shown = 6.min(recent.len());
    let line_rows = recent
        .iter()
        .map(|h| {
            vec![
                h.date.to_string(),
                h.job.to_string(),
                h.sku.to_string(),
                format!("{:.0} x {}", h.qty, money(h.billed)),
                format!("quoted {}", money(h.quoted)),
                money((h.billed - h.quoted) * h.qty),
            ]
        })
        .collect();

    Some(Leak {
        id: "supplier-creep".into(),
        kind: Kind::SupplierCreep,
        title: format!("{vendor} is billing above its quote"),
        headline: format!(
            "{vendor} has billed {} above quote {} since {}, across {} jobs.{}",
            pct(avg_pct),
            q.quote_id,
            first.format("%B"),
            jobs.len(),
            if credited > 0.0 { format!(" {} has been credited back.", price(credited.min(total))) } else { String::new() },
        ),
        annual,
        outstanding: None,
        credit: owed,
        confidence: Confidence::Confirmed,
        confidence_reason: format!(
            "Every line matches a signed quote ({}) and a paid bill. The difference is arithmetic.",
            q.quote_id
        ),
        logic: vec![
            format!("Matched {} bill lines to the quote each job was priced from.", count(r.bills.len())),
            format!("Kept lines billed while the quote was still good, through {}.", spoken_date(q.valid_until, r.business.as_of)),
            "Flagged lines where the billed unit price is more than 1% above the quoted price.".into(),
            "Ignored vendors that sent a new quote before raising prices.".into(),
        ]
        .into_iter()
        .chain(requoted_vendor(r, vendor))
        .collect(),
        evidence: vec![
            Evidence {
                title: "Quoted vs billed, by item".into(),
                headers: ["SKU", "Item", "Quoted", "Billed", "Change", "Qty", "Overcharge"]
                    .map(String::from)
                    .to_vec(),
                rows: sku_rows,
                preview: None,
            },
            Evidence {
                title: "Most recent bill lines".into(),
                headers: ["Date", "Job", "SKU", "Billed", "Basis", "Overcharge"].map(String::from).to_vec(),
                rows: line_rows,
                preview: Some(shown),
            },
        ],
        math: {
            let mut m = vec![("Overcharged so far".into(), price(total))];
            if credited > 0.0 {
                m.push(("Credited back".into(), price(credited.min(total))));
                if let Some(o) = owed {
                    m.push(("Still owed".into(), price(o)));
                }
            }
            m.push(("Since".into(), first.format("%b %-d, %Y").to_string()));
            m.push(("Per month".into(), price(per_month)));
            m.push(("Per year if nothing changes".into(), price(annual)));
            m
        },
        next_steps: {
            let mut steps = vec![format!("Send {vendor} a note asking them to honor quote {} or issue a new one.", q.quote_id)];
            match (owed, credited > 0.0) {
                (Some(o), false) => steps.push(format!("Ask for a credit of {} for lines already billed.", price(o))),
                (Some(o), true) => steps.push(format!("Ask for the remaining {} on lines already billed.", price(o))),
                (None, _) => {}
            }
            steps.push("Flag the next bill from them for review before it's paid.".into());
            steps
        },
        fix: Fix::SupplierNote,
        connect_to_confirm: None,
        draft_facts: vec![
            ("vendor".into(), vendor.to_string()),
            ("quote_id".into(), q.quote_id.to_string()),
            ("quote_valid_until".into(), q.valid_until.to_string()),
            ("average_increase".into(), pct(avg_pct)),
            ("overcharge_total".into(), price(total)),
            ("jobs_affected".into(), jobs.len().to_string()),
            ("first_overcharge".into(), first.to_string()),
        ]
        .into_iter()
        .chain((credited > 0.0).then(|| ("credited_back".into(), price(credited.min(total)))))
        .chain(owed.filter(|_| credited > 0.0).map(|o| ("still_owed".into(), price(o))))
        .collect(),
        chart,
    })
}

// ---------------------------------------------------------------- card fees

struct MonthRate {
    month: String,
    gross: f64,
    fees: f64,
}

/// Effective card rate, month over month. Without the processor connected we
/// estimate it from card-paid invoices against the net deposits that landed.
pub fn card_rate(r: &Records, c: &Connected) -> Option<Leak> {
    let months: Vec<MonthRate> = if c.processor && !r.processor.is_empty() {
        r.processor
            .iter()
            .map(|p| MonthRate { month: p.month.clone(), gross: p.gross_card_sales, fees: p.fees })
            .collect()
    } else {
        // Card payments by day, matched to the settlement deposit the next day.
        let mut paid: HashMap<NaiveDate, f64> = HashMap::new();
        for i in r.invoices.iter().filter(|i| i.method == "card") {
            if let Some(p) = i.paid {
                *paid.entry(p).or_default() += i.amount;
            }
        }
        let mut by_month: BTreeMap<String, (f64, f64)> = BTreeMap::new();
        for t in r.transactions.iter().filter(|t| t.category == "card_deposit") {
            let day = t.date - Duration::days(1);
            if let Some(g) = paid.get(&day) {
                let e = by_month.entry(month(day)).or_default();
                e.0 += g;
                e.1 += t.amount;
            }
        }
        by_month
            .into_iter()
            .map(|(m, (g, net))| MonthRate { month: m, gross: g, fees: g - net })
            .collect()
    };
    if months.len() < 6 {
        return None;
    }
    let rate = |m: &MonthRate| m.fees / m.gross;
    let early = &months[..months.len() / 2];
    let late = &months[months.len() - 3..];
    let base = early.iter().map(rate).sum::<f64>() / early.len() as f64;
    let now = late.iter().map(rate).sum::<f64>() / late.len() as f64;
    let delta = now - base;
    if delta < 0.0025 {
        return None;
    }
    let monthly_gross = late.iter().map(|m| m.gross).sum::<f64>() / late.len() as f64;
    let annual = delta * monthly_gross * 12.0;
    let jump = months.windows(2).find(|w| rate(&w[1]) - rate(&w[0]) > 0.0025).map(|w| w[1].month.clone());
    let since = jump.clone().unwrap_or_else(|| late[0].month.clone());
    let confirmed = c.processor && !r.processor.is_empty();
    let new_lines = r
        .processor
        .iter()
        .find(|p| !p.new_fee_lines.is_empty())
        .map(|p| p.new_fee_lines.clone())
        .unwrap_or_default();

    let chart = crate::chart::rate_series(
        &months.iter().map(|m| (m.month.clone(), rate(m))).collect::<Vec<_>>(),
        base,
        now,
        !confirmed,
    )
    .map(crate::chart::Chart::Rate);

    let rows = months
        .iter()
        .map(|m| vec![m.month.clone(), money(m.gross), money(m.fees), pct(rate(m))])
        .collect();

    let mut logic = vec![];
    if confirmed {
        logic.push("Read monthly processor statements: gross card sales and total fees.".into());
    } else {
        logic.push("Matched card-paid invoices to the settlement deposit that landed the next day.".into());
        logic.push("Fees = invoice total minus deposit. Rate = fees / invoice total.".into());
    }
    logic.push(format!("Compared the first half of the year ({}) with the last 3 months ({}).", pct(base), pct(now)));
    logic.push("Flagged because the rate rose more than 0.25 points.".into());

    Some(Leak {
        id: "card-rate".into(),
        kind: Kind::CardRate,
        title: "Your card processing rate went up".into(),
        headline: format!("Your effective card rate rose from {} to {} since {}.", pct(base), pct(now), spoken_month(&since, r.business.as_of)),
        annual,
        outstanding: None,
        credit: None,
        confidence: if confirmed { Confidence::Confirmed } else { Confidence::WorthALook },
        confidence_reason: if confirmed {
            format!("Confirmed from processor statements. New fee lines since {}: {new_lines}.", spoken_month(&since, r.business.as_of))
        } else {
            "Estimated from deposits. Refunds or timing could shift it slightly. Connect your processor to confirm the exact rate and see which fees changed.".into()
        },
        logic,
        evidence: vec![Evidence {
            title: if confirmed { "Effective rate by month (processor statements)".into() } else { "Effective rate by month (estimated from deposits)".into() },
            headers: ["Month", "Card sales", "Fees", "Rate"].map(String::from).to_vec(),
            rows,
            preview: None,
        }],
        math: vec![
            ("Rate before".into(), pct(base)),
            ("Rate now".into(), pct(now)),
            ("Card sales per month".into(), price(monthly_gross)),
            ("Extra fees per year".into(), price(annual)),
        ],
        next_steps: if confirmed {
            vec![
                "Ask your processor to remove the new fee lines or return you to your old rate.".into(),
                "If they won't, compare two processors priced for your card mix.".into(),
            ]
        } else {
            vec!["Connect your processor (read-only) to confirm the rate and see which fees changed.".into()]
        },
        fix: Fix::ProcessorReview,
        connect_to_confirm: if confirmed { None } else { Some("processor".into()) },
        draft_facts: vec![
            ("rate_before".into(), pct(base)),
            ("rate_now".into(), pct(now)),
            ("since".into(), since),
            ("extra_per_year".into(), price(annual)),
            ("new_fee_lines".into(), if confirmed { new_lines } else { "unknown until processor is connected".into() }),
        ],
        chart,
    })
}

// ---------------------------------------------------------------- overdue

/// Every invoice paid by `day`, by id, with the day it was paid: the paid date on the
/// invoice, or a deposit from the same customer for the same amount after it was sent.
/// Each deposit pays one invoice at most, oldest invoice first.
pub fn paid_by(r: &Records, day: NaiveDate) -> HashMap<&str, NaiveDate> {
    let mut paid: HashMap<&str, NaiveDate> = HashMap::new();
    let mut open = Vec::new();
    for i in &r.invoices {
        match i.paid.filter(|p| *p <= day) {
            Some(p) => {
                paid.insert(&i.invoice_id, p);
            }
            None => open.push(i),
        }
    }
    open.sort_by_key(|i| (i.issued, i.invoice_id.as_str()));
    let mut used = vec![false; r.transactions.len()];
    for i in open {
        let hit = r.transactions.iter().enumerate().position(|(n, t)| {
            !used[n]
                && t.category == "customer_payment"
                && t.counterparty == i.customer
                && (t.amount - i.amount).abs() < 0.005
                && t.date >= i.issued
                && t.date <= day
        });
        if let Some(n) = hit {
            used[n] = true;
            paid.insert(&i.invoice_id, r.transactions[n].date);
        }
    }
    paid
}

/// Invoices unpaid on `day` and 30 or more days past due then, oldest first.
pub fn late_invoices(r: &Records, day: NaiveDate) -> Vec<&crate::data::Invoice> {
    let paid = paid_by(r, day);
    let mut late: Vec<_> = r
        .invoices
        .iter()
        .filter(|i| (day - i.due).num_days() >= 30 && !paid.contains_key(i.invoice_id.as_str()))
        .collect();
    late.sort_by_key(|i| i.due);
    late
}

pub fn overdue(r: &Records) -> Option<Leak> {
    let as_of = r.business.as_of;
    let late = late_invoices(r, as_of);
    let paid = paid_by(r, as_of);
    if late.is_empty() {
        return None;
    }
    let total: f64 = late.iter().map(|i| i.amount).sum();
    let watching = r
        .invoices
        .iter()
        .filter(|i| (as_of - i.due).num_days() < 30 && !paid.contains_key(i.invoice_id.as_str()))
        .count();
    let rows = late
        .iter()
        .map(|i| {
            vec![
                i.invoice_id.clone(),
                i.customer.clone(),
                i.issued.to_string(),
                i.due.to_string(),
                format!("{} days", (as_of - i.due).num_days()),
                money(i.amount),
            ]
        })
        .collect();
    let oldest = (as_of - late[0].due).num_days();
    Some(Leak {
        id: "overdue".into(),
        kind: Kind::Overdue,
        title: format!("{} invoices are more than 30 days late", late.len()),
        headline: format!("{} is tied up in {} invoices, the oldest {oldest} days past due.", price(total), late.len()),
        annual: 0.0,
        outstanding: Some(total),
        credit: None,
        confidence: Confidence::Confirmed,
        confidence_reason: "Each invoice was sent and no matching payment has arrived in the account.".into(),
        logic: vec![
            "Matched every invoice to incoming payments by amount and customer.".into(),
            "Kept invoices still unpaid 30 or more days after their due date.".into(),
            format!("Left {watching} newer unpaid invoices alone. They're not late enough to chase yet."),
        ],
        evidence: vec![Evidence {
            title: "Unpaid more than 30 days".into(),
            headers: ["Invoice", "Customer", "Sent", "Due", "Late", "Amount"].map(String::from).to_vec(),
            rows,
            preview: None,
        }],
        math: vec![
            ("Invoices".into(), late.len().to_string()),
            ("Outstanding".into(), price(total)),
            ("Oldest".into(), format!("{oldest} days past due")),
        ],
        next_steps: vec![
            "Send each customer a friendly reminder with the invoice and a pay link.".into(),
            "Follow up in 7 days on any that stay unpaid.".into(),
        ],
        fix: Fix::PaymentReminders,
        connect_to_confirm: None,
        draft_facts: late
            .iter()
            .map(|i| (i.customer.clone(), format!("{} {} due {}", i.invoice_id, price(i.amount), i.due)))
            .collect(),
        chart: None,
    })
}

// ---------------------------------------------------------------- pricing

/// A fee that hasn't moved while the cost of delivering it has.
pub fn stale_pricing(r: &Records) -> Option<Leak> {
    let last = r.fee_history.iter().filter(|f| f.fee_name == "service_call").max_by_key(|f| f.effective_date)?;
    let months_since = months_between(last.effective_date, r.business.as_of);
    if months_since < 18.0 {
        return None;
    }
    let service: Vec<_> = r.jobs.iter().filter(|j| j.kind == "service").collect();
    let start = r.jobs.iter().map(|j| j.date).min()?;
    let end = r.business.as_of;
    let cost = |j: &&crate::data::Job| (j.labor_cost + j.materials_cost) / j.labor_hours.max(0.5);
    let window = |from: NaiveDate, to: NaiveDate| {
        let v: Vec<f64> = service.iter().filter(|j| j.date >= from && j.date < to).map(cost).collect();
        v.iter().sum::<f64>() / v.len().max(1) as f64
    };
    let before = window(start, start + Duration::days(91));
    let after = window(end - Duration::days(91), end);
    let rise = after / before - 1.0;
    if rise < 0.05 {
        return None;
    }
    let fee_jobs = r.jobs.iter().filter(|j| j.service_fee > 0.0).count() as f64;
    // Rounded down to the dollar, so the yearly figure never claims more than the cost rise.
    let suggested = (last.amount * (1.0 + rise)).floor();
    let annual = (suggested - last.amount) * fee_jobs;
    Some(Leak {
        id: "service-fee".into(),
        kind: Kind::StalePricing,
        title: "Your service call fee hasn't kept up with costs".into(),
        headline: format!(
            "Your {} service call fee hasn't changed in {:.0} months. Cost per service hour is up {} this year.",
            price(last.amount),
            months_since,
            pct(rise)
        ),
        annual,
        outstanding: None,
        credit: None,
        confidence: Confidence::WorthALook,
        confidence_reason: "The cost increase is measured from your own jobs, but raising a price is a judgment call. Some customers may push back, and there's no local benchmark yet.".into(),
        logic: vec![
            format!("Found the last service call fee change: {} on {}.", price(last.amount), spoken_date(last.effective_date, r.business.as_of)),
            "Measured labor and materials cost per hour on service calls.".into(),
            format!("Compared the first 3 months of the year ({}/hr) with the last 3 ({}/hr).", price(before), price(after)),
            format!("Suggested fee stays within the cost rise: {}, rounded down to the dollar.", price(suggested)),
        ],
        evidence: vec![Evidence {
            title: "Service call cost per hour".into(),
            headers: ["Period", "Service calls", "Cost per hour"].map(String::from).to_vec(),
            rows: vec![
                vec![
                    format!("{} to {}", start, start + Duration::days(90)),
                    service.iter().filter(|j| j.date < start + Duration::days(91)).count().to_string(),
                    money(before),
                ],
                vec![
                    format!("{} to {}", end - Duration::days(91), end - Duration::days(1)),
                    service.iter().filter(|j| j.date >= end - Duration::days(91)).count().to_string(),
                    money(after),
                ],
            ],
            preview: None,
        }],
        math: vec![
            ("Current fee".into(), price(last.amount)),
            ("Suggested fee".into(), price(suggested)),
            ("Jobs with the fee per year".into(), count(fee_jobs as usize)),
            ("Added per year".into(), price(annual)),
        ],
        next_steps: vec![
            format!("Send customers a short notice that the service call fee moves to {} next month.", price(suggested)),
            "Update the fee in your booking and invoicing tools on that date.".into(),
        ],
        fix: Fix::PriceNotice,
        connect_to_confirm: None,
        draft_facts: vec![
            ("current_fee".into(), price(last.amount)),
            ("new_fee".into(), price(suggested)),
            ("months_unchanged".into(), format!("{months_since:.0}")),
            ("cost_increase".into(), pct(rise)),
        ],
        chart: None,
    })
}

// ---------------------------------------------------------------- recurring

pub fn recurring(r: &Records) -> Vec<Leak> {
    let mut by_merchant: BTreeMap<&str, Vec<&crate::data::Transaction>> = BTreeMap::new();
    for t in r.transactions.iter().filter(|t| t.category.starts_with("subscription:")) {
        by_merchant.entry(t.counterparty.as_str()).or_default().push(t);
    }
    let mut out = vec![];

    // Price creep: a step up that held for 3+ months, not normal wobble.
    for (name, txns) in &by_merchant {
        let amounts: Vec<f64> = txns.iter().map(|t| -t.amount).collect();
        if amounts.len() < 6 {
            continue;
        }
        let first = amounts[0];
        let Some(step) = amounts.iter().position(|a| *a > first * 1.05) else { continue };
        let after = &amounts[step..];
        let stable = after.len() >= 3 && after.iter().all(|a| (a - after[0]).abs() < 0.01);
        if !stable {
            continue;
        }
        let new = after[0];
        let annual = (new - first) * 12.0;
        let since = txns[step].date;
        out.push(Leak {
            id: format!("price-{}", name.to_lowercase().replace(' ', "-")),
            kind: Kind::RecurringCreep,
            title: format!("{name} raised its price"),
            headline: format!("{name} went from {} to {} a month in {}.", price(first), price(new), since.format("%B")),
            annual,
            outstanding: None,
            credit: None,
            confidence: Confidence::Confirmed,
            confidence_reason: "Same merchant, same billing date, a higher amount every month since.".into(),
            logic: vec![
                "Grouped recurring charges by merchant.".into(),
                "Flagged a step up of more than 5% that held for at least 3 months.".into(),
                "Ignored charges that only wobble month to month, like a phone bill.".into(),
            ],
            evidence: vec![Evidence {
                title: format!("{name} charges"),
                headers: ["Date", "Amount"].map(String::from).to_vec(),
                rows: txns.iter().map(|t| vec![t.date.to_string(), money(-t.amount)]).collect(),
                preview: None,
            }],
            math: vec![
                ("Was".into(), price(first)),
                ("Now".into(), price(new)),
                ("Extra per year".into(), price(annual)),
            ],
            next_steps: vec![format!("Ask {name} to restore the old price, or compare alternatives before renewal.")],
            fix: Fix::CancelOrRenegotiate,
            connect_to_confirm: None,
            draft_facts: vec![
                ("merchant".into(), name.to_string()),
                ("old_price".into(), price(first)),
                ("new_price".into(), price(new)),
                ("since".into(), since.to_string()),
            ],
            chart: None,
        });
    }

    // Two active tools in the same category.
    let mut by_cat: BTreeMap<String, Vec<(&str, f64)>> = BTreeMap::new();
    for (name, txns) in &by_merchant {
        let last = txns.last().unwrap();
        if (r.business.as_of - last.date).num_days() > 40 {
            continue; // no longer billing
        }
        by_cat.entry(last.category.clone()).or_default().push((name, -last.amount));
    }
    for (cat, tools) in by_cat {
        if tools.len() < 2 {
            continue;
        }
        let label = cat.trim_start_matches("subscription:").to_string();
        let cheapest = tools.iter().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t.0).collect();
        out.push(Leak {
            id: format!("duplicate-{label}"),
            kind: Kind::DuplicateTool,
            title: format!("You're paying for two {label} tools"),
            headline: format!("You pay for both {} for {label}.", names.join(" and ")),
            annual: cheapest.1 * 12.0,
            outstanding: None,
            credit: None,
            confidence: Confidence::WorthALook,
            confidence_reason: "Both are billing every month, but only you know if both are in use.".into(),
            logic: vec![
                "Grouped recurring charges by what the merchant does.".into(),
                format!("Found {} active tools in the same category: {label}.", tools.len()),
                "Savings assume you keep the more expensive one.".into(),
            ],
            evidence: vec![Evidence {
                title: format!("Active {label} subscriptions"),
                headers: ["Tool", "Per month"].map(String::from).to_vec(),
                rows: tools.iter().map(|t| vec![t.0.to_string(), money(t.1)]).collect(),
                preview: None,
            }],
            math: vec![("If you cancel".into(), cheapest.0.to_string()), ("Saved per year".into(), price(cheapest.1 * 12.0))],
            next_steps: vec![format!("Confirm which tool the team uses, then cancel {}.", cheapest.0)],
            fix: Fix::CancelOrRenegotiate,
            connect_to_confirm: None,
            draft_facts: vec![
                ("tools".into(), names.join(", ")),
                ("cancel".into(), cheapest.0.to_string()),
                ("category".into(), label.clone()),
            ],
            chart: None,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    //! Checks against the sample business. Expected figures were worked out by
    //! hand from the CSVs (see README), not copied from this code's output.
    use super::*;
    use std::path::Path;

    fn records() -> Records {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        Records::load(&dir, 1).expect("sample data loads")
    }

    fn find<'a>(leaks: &'a [Leak], id: &str) -> &'a Leak {
        leaks.iter().find(|l| l.id == id).unwrap_or_else(|| panic!("missing leak {id}"))
    }

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn whole_dollar_prices_read_without_cents() {
        let leaks = scan(&records(), &Connected::default());
        assert_eq!(find(&leaks, "price-trackfleet-gps").headline, "TrackFleet GPS went from $180 to $216 a month in July.");
        assert!(find(&leaks, "service-fee").headline.starts_with("Your $89 service call fee"), "{}", find(&leaks, "service-fee").headline);
        // The records themselves keep their cents, in the tables.
        let rows = &find(&leaks, "supplier-creep").evidence[0].rows;
        assert!(rows.iter().any(|r| r.contains(&"$4.66".to_string())), "{rows:?}");
        let all: Vec<String> = leaks.iter().flat_map(|l| [l.headline.clone()].into_iter().chain(l.logic.clone()).chain(l.next_steps.clone())).collect();
        assert!(all.iter().all(|t| !t.contains(".00")), "{all:#?}");
    }

    #[test]
    fn finds_every_planted_leak_and_nothing_else() {
        let leaks = scan(&records(), &Connected::default());
        let mut ids: Vec<&str> = leaks.iter().map(|l| l.id.as_str()).collect();
        ids.sort();
        assert_eq!(
            ids,
            [
                "card-rate",
                "duplicate-scheduling",
                "overdue",
                "price-trackfleet-gps",
                "service-fee",
                "supplier-creep",
            ]
        );
    }

    #[test]
    fn supplier_creep_matches_hand_math() {
        let l = supplier_creep(&records()).expect("Metro Supply flagged");
        assert_eq!(l.confidence, Confidence::Confirmed);
        assert!(l.headline.contains("Metro Supply"));
        // 724 bill lines on 181 jobs, $3,996.44 over quote Q-2026-031.
        assert!(l.headline.contains("181 jobs"));
        let so_far = l.draft_facts.iter().find(|(k, _)| k == "overcharge_total").map(|(_, v)| v.clone());
        assert_eq!(so_far.as_deref(), Some("$3,996"));
    }

    #[test]
    fn supplier_with_new_quote_is_not_flagged() {
        // Summit raised PEX 6% but sent quote Q-2026-077 first. That's fair.
        let l = supplier_creep(&records()).unwrap();
        assert!(!l.headline.contains("Summit"));
        assert!(l.evidence.iter().all(|e| e.rows.iter().all(|r| !r.iter().any(|c| c.starts_with("PEX")))));
    }

    #[test]
    fn summit_is_named_in_the_logic_with_its_quote() {
        let l = supplier_creep(&records()).unwrap();
        assert!(
            l.logic.iter().any(|s| s == "Summit Pipe & Valve raised 3/4in PEX 6% but sent quote Q-2026-077 on July 25 first, so it isn't flagged."),
            "{:?}",
            l.logic
        );
    }

    #[test]
    fn supplier_evidence_keeps_every_bill_line() {
        let l = supplier_creep(&records()).unwrap();
        assert_eq!(l.evidence[1].rows.len(), 724);
        assert_eq!(l.evidence[1].visible(false).0.len(), 6);
        assert_eq!(l.evidence[1].visible(true).0.len(), 724);
    }

    #[test]
    fn overdue_is_the_three_planted_invoices() {
        let l = overdue(&records()).unwrap();
        assert_eq!(l.outstanding, Some(14_100.0));
        let names: Vec<&str> = l.evidence[0].rows.iter().map(|r| r[1].as_str()).collect();
        for who in ["Greenleaf Apartments", "Sterling Gym", "Delmont Dental"] {
            assert!(names.iter().any(|n| n.contains(who)), "{who} missing");
        }
        assert_eq!(l.evidence[0].rows.len(), 3, "recent unpaid invoices must not count");
    }

    #[test]
    fn card_rate_needs_processor_to_confirm() {
        let r = records();
        let est = card_rate(&r, &Connected::default()).unwrap();
        assert_eq!(est.confidence, Confidence::WorthALook);
        assert!(est.connect_to_confirm.is_some());

        let con = card_rate(&r, &Connected { processor: true }).unwrap();
        assert_eq!(con.confidence, Confidence::Confirmed);
        // 0.5 points on the last 3 months of card sales, annualized:
        // (59,411.42 + 49,055.31 + 55,955.01) x 4 x 0.005 = $3,288.43
        assert!(close(con.annual, 3_288.43, 5.0), "got {}", con.annual);
    }

    #[test]
    fn stable_subscriptions_are_not_flagged() {
        let leaks = recurring(&records());
        let ids: Vec<&str> = leaks.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids.len(), 2, "got {ids:?}");
        let gps = find(&leaks, "price-trackfleet-gps");
        // $36 a month more, 12 months.
        assert!(close(gps.annual, 432.0, 0.01));
        let dup = find(&leaks, "duplicate-scheduling");
        // Keep one tool; the cheaper one, DispatchPro at $79, is the one to cut.
        assert!(close(dup.annual, 79.0 * 12.0, 0.01));
    }

    #[test]
    fn service_fee_is_a_judgment_call() {
        let l = stale_pricing(&records()).unwrap();
        assert_eq!(l.confidence, Confidence::WorthALook);
        // $89 x 1.0525 = $93.67, rounded down to $93: $4 more on 1,324 jobs with the fee.
        assert!(l.math.contains(&("Suggested fee".to_string(), "$93".to_string())), "{:?}", l.math);
        assert!(close(l.annual, 4.0 * 1_324.0, 0.01), "{}", l.annual);
    }

    #[test]
    fn confirmed_leaks_rank_first() {
        let leaks = scan(&records(), &Connected::default());
        let first_maybe = leaks.iter().position(|l| l.confidence == Confidence::WorthALook).unwrap();
        assert!(leaks[first_maybe..].iter().all(|l| l.confidence == Confidence::WorthALook));
    }

    #[test]
    fn brief_top_three_totals_match_hand_math() {
        let leaks = scan(&records(), &Connected { processor: false });
        let top: Vec<&Leak> = leaks.iter().take(3).collect();
        let t = crate::model::totals(top);
        assert!(close(t.collect, 14_100.0 + 3_996.44, 0.01));
        assert!(close(t.per_year, 6_346.52 + 432.0, 5.0));
    }

    #[test]
    fn approving_two_leaks_puts_both_in_progress() {
        let r = records();
        let leaks = scan(&r, &Connected { processor: false });
        let mut st = crate::state::State::default();
        crate::actions::approve(&mut st, find(&leaks, "overdue"), &r.business);
        crate::actions::approve(&mut st, find(&leaks, "supplier-creep"), &r.business);
        let books = crate::ledger::ledger(&r, &leaks, &st);
        assert!(close(books.in_progress, 14_100.0 + 3_996.44, 0.01));
        assert_eq!(books.recovered, 0.0, "approved is not recovered");
        assert_eq!(books.stopped_per_year, 0.0);
    }

    #[test]
    fn week_two_overdue_is_two_invoices() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let l = overdue(&Records::load(&dir, 2).unwrap()).unwrap();
        // Greenleaf Apartments paid its $6,200.00 on December 4.
        assert_eq!(l.outstanding, Some(7_900.0));
        let names: Vec<&str> = l.evidence[0].rows.iter().map(|r| r[1].as_str()).collect();
        assert_eq!(names, ["Sterling Gym", "Delmont Dental"]);
    }

    #[test]
    fn week_two_supplier_credit_is_settled() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let r = Records::load(&dir, 2).unwrap();
        let l = supplier_creep(&r).unwrap();
        // Metro credited the whole $3,996.44 on December 7. It's still billing above quote.
        assert_eq!(l.credit, None);
        assert!(l.annual > 6_000.0, "{}", l.annual);
        let math = |k: &str| l.math.iter().find(|(label, _)| label == k).map(|(_, v)| v.clone());
        assert_eq!(math("Overcharged so far").as_deref(), Some("$3,996"));
        assert_eq!(math("Credited back").as_deref(), Some("$3,996"));
        assert_eq!(math("Still owed"), None, "nothing left owed, so no line for it");
        assert!(l.headline.contains("credited back"), "{}", l.headline);
        assert!(l.next_steps.iter().all(|s| !s.contains("Ask for a credit")), "{:?}", l.next_steps);
        // To collect is only the two late invoices now.
        let leaks = scan(&r, &Connected::default());
        assert!(close(crate::model::totals(&leaks).collect, 7_900.0, 0.01));
        assert_eq!(crate::ui::impact(find(&leaks, "supplier-creep")), "$6,160/yr");
    }

    #[test]
    fn week_one_supplier_math_has_no_credit_lines() {
        let l = supplier_creep(&records()).unwrap();
        assert!(close(l.credit.unwrap(), 3_996.44, 0.01));
        assert!(l.math.iter().all(|(k, _)| k != "Credited back" && k != "Still owed"));
        assert!(l.next_steps.iter().any(|s| s == "Ask for a credit of $3,996 for lines already billed."));
    }

    #[test]
    fn one_payment_pays_one_invoice() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let mut r = Records::load(&dir, 2).unwrap();
        // A second Greenleaf invoice for the same $6,200, also unpaid. Its one deposit pays only one.
        let mut twin = r.invoices.iter().find(|i| i.customer == "Greenleaf Apartments" && i.paid.is_none()).unwrap().clone();
        twin.invoice_id = "INV-9999".into();
        r.invoices.push(twin);
        let l = overdue(&r).unwrap();
        assert_eq!(l.outstanding, Some(7_900.0 + 6_200.0));
        assert_eq!(l.evidence[0].rows.len(), 3);
    }

    #[test]
    fn scheduled_bill_leaves_supplier_creep_alone() {
        let mut r = records();
        assert!(!r.scheduled.is_empty());
        let with = supplier_creep(&r).unwrap();
        r.scheduled.clear();
        let without = supplier_creep(&r).unwrap();
        assert_eq!(with.credit, without.credit);
        assert_eq!(with.annual, without.annual);
        assert_eq!(with.headline, without.headline);
    }

    /// True when the text holds a record-style date like 2026-04 or 2026-04-14.
    fn has_iso_date(s: &str) -> bool {
        let b = s.as_bytes();
        b.windows(7).any(|w| w[..4].iter().all(u8::is_ascii_digit) && w[4] == b'-' && w[5..].iter().all(u8::is_ascii_digit))
    }

    #[test]
    fn owner_facing_text_reads_dates_like_a_person() {
        for processor in [false, true] {
            for l in scan(&records(), &Connected { processor }) {
                let mut text = vec![l.headline.clone(), l.confidence_reason.clone()];
                text.extend(l.logic.iter().cloned());
                text.extend(l.next_steps.iter().cloned());
                for t in text.iter().map(|t| t.replace("Q-2026-", "Q-")) {
                    assert!(!has_iso_date(&t), "{}: {t}", l.id);
                }
            }
        }
        let open = scan(&records(), &Connected { processor: false });
        assert!(find(&open, "card-rate").headline.ends_with("since June."), "{}", find(&open, "card-rate").headline);
        assert!(find(&open, "supplier-creep").logic.contains(&"Kept lines billed while the quote was still good, through December 31.".to_string()));
        assert!(find(&open, "service-fee").logic[0].ends_with("on December 1, 2024."), "{}", find(&open, "service-fee").logic[0]);
        let confirmed = scan(&records(), &Connected { processor: true });
        assert!(find(&confirmed, "card-rate").confidence_reason.contains("New fee lines since June:"));
    }
}
