//! `leeks demo --cli`, and `leeks demo` when it isn't on a terminal: the 10 beats of
//! docs/DEMO.md, played on their own with a caption before each, paced for a voiceover. Each beat starts on a cleared screen and fits
//! in 30 rows, so a recording cuts cleanly between them. It works on the real data
//! folder, and the state is reset before, after, and on error.

use crate::actions;
use crate::cards;
use crate::data::Records;
use crate::detect::{self, Connected};
use crate::ledger;
use crate::state::{AlertAction, State};
use crate::ui::{self, hold};
use anyhow::{Context, Result};
use std::path::Path;

/// How many beats there are, for "3 of 10".
const BEATS: usize = 10;

pub fn run(records: &Records, data: &Path, pace: f64) -> Result<()> {
    run_with(records, data, pace, crate::draft::draft_live)
}

/// `run`, with the drafter passed in so tests never reach the network.
fn run_with(records: &Records, data: &Path, pace: f64, draft: ui::Drafter) -> Result<()> {
    ui::set_pace(pace);
    // A clean slate, the same as `leeks reset`.
    State::default().save(data)?;
    let walked = walk(records, data, draft);
    let cleared = State::default().save(data);
    walked.and(cleared)?;
    println!();
    ui::note("Demo data is fictional. Run `leeks ui` to explore it yourself.");
    println!();
    hold(5000);
    Ok(())
}

/// Beat 1's caption, from the records: "Ridgeline Plumbing: six people, about $990K a
/// year. A year of records, already in the bank." Revenue is the year's invoices,
/// rounded to $10K.
fn meet(r: &Records) -> String {
    let b = &r.business;
    let billed: f64 = r.invoices.iter().map(|i| i.amount).sum();
    let thousands = ((billed / 10_000.0).round() * 10.0) as usize;
    format!(
        "{}: {} people, about ${}K a year. A year of records, already in the bank.",
        b.name,
        cards::number_word(b.employees as usize),
        crate::model::count(thousands)
    )
}

fn beat(n: usize, name: &str, caption: &str) {
    ui::beat(&format!("{n} of {BEATS} · {name}"), caption);
}

fn walk(r: &Records, data: &Path, draft: ui::Drafter) -> Result<()> {
    let mut st = State::default();
    let mut leaks = detect::scan(r, &Connected::default());

    beat(1, "Meet Ridgeline", &meet(r));
    ui::header(r);
    ui::welcome();
    hold(11000);

    beat(2, "Monday email", "Monday morning, one email: what's leaking, and what to do about it.");
    println!();
    ui::email_card(&cards::Email::build(r, &leaks, &st));
    hold(17000);

    let (n, l) = crate::find(&leaks, "supplier-creep")?;
    beat(3, "Why Metro?", "Every finding shows its work, starting with the price on the bills.");
    println!();
    ui::print_lines(&ui::head_lines(n, l, true));
    hold(9000);
    ui::found(l, 4);
    hold(8000);
    ui::sure(l);
    hold(7000);

    beat(4, "Show me", "The records behind the number, down to the bill line.");
    println!();
    ui::proof(n, l, 12, 4);
    hold(10000);

    beat(5, "Fix it", "The note to Metro is written for Dan, then every figure is checked.");
    println!();
    ui::draft(n, l, r, draft, false);
    hold(7000);

    beat(5, "Fix it", "Approve it, and the overdue reminders too. Nothing goes out without Dan.");
    println!();
    actions::approve(&mut st, l, &r.business);
    st.save(data)?;
    ui::approved(n, l, r);
    println!();
    hold(3500);
    let (n, l) = crate::find(&leaks, "overdue")?;
    actions::approve(&mut st, l, &r.business);
    st.save(data)?;
    ui::approved(n, l, r);
    println!();
    println!("  {}", ui::ledger_line(&ledger::ledger(r, &leaks, &st)));
    ui::note("Approved is not recovered. It counts once the money shows up in the records.");
    hold(7000);

    let (n, l) = crate::find(&leaks, "card-rate")?;
    beat(6, "Not sure", "The card rate is a guess from deposits. The processor's statements settle it.");
    println!();
    let before = ui::head_lines(n, l, true);
    ui::print_lines(&before);
    hold(5000);
    actions::connect(&mut st, "processor");
    st.save(data)?;
    leaks = detect::scan(r, &Connected { processor: true });
    // Same number as before connecting, in the note and the redraw: only the badge flips, in place.
    let (_, l) = crate::find(&leaks, "card-rate")?;
    let mut connected = vec![String::new()];
    connected.extend(ui::connected_lines("processor", r.processor.len(), Some((n, l))));
    ui::print_lines(&connected);
    hold(2500);
    ui::redraw(before.len() + connected.len(), &ui::head_lines(n, l, true), &connected);
    hold(6500);

    let (n, l) = crate::find(&leaks, "duplicate-scheduling")?;
    beat(7, "That's wrong", "Dan uses both scheduling tools on purpose. Dismiss it, with the reason.");
    println!();
    ui::print_lines(&ui::head_lines(n, l, false));
    hold(3000);
    actions::dismiss(&mut st, l, "We use both on purpose.");
    st.save(data)?;
    println!();
    ui::dismissed(n, l);
    hold(2000);
    println!();
    ui::scan_table(&leaks, &st, &ledger::ledger(r, &leaks, &st));
    hold(5000);

    beat(8, "Midweek alert", "Midweek, a Metro bill is about to pay too much. Hold it.");
    println!();
    let a = cards::alert(r, &leaks, &st).context("no alert to show: the Metro bill should be due this week")?;
    ui::alert_arrives(&a);
    hold(6000);
    actions::alert(&mut st, &a, AlertAction::Held);
    st.save(data)?;
    println!();
    ui::ok(&a.held());
    hold(4500);

    beat(9, "Next Monday", "A week later, the money starts coming back.");
    println!();
    actions::next_week(&mut st);
    st.save(data)?;
    let r2 = Records::load(data, 2)?;
    let leaks2 = detect::scan(&r2, &Connected { processor: true });
    let books = ledger::ledger(&r2, &leaks2, &st);
    ui::next_week_arrived(&r2, &ledger::arrivals(&r2, r.business.as_of));
    hold(3500);
    println!();
    ui::recovered_big(books.recovered);
    println!();
    // The big digits already say what came back; this says what's still on its way.
    println!("  {}", ui::ledger_line(&ledger::Ledger { recovered: 0.0, ..books }));
    hold(6000);

    beat(9, "Next Monday", "And Monday's email leads with what came back.");
    println!();
    ui::email_card(&cards::Email::build(&r2, &leaks2, &st));
    hold(12000);

    beat(10, "The record", "Every action on record, with its reason.");
    println!();
    ui::log(&st, r2.business.as_of);
    hold(9000);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A private copy of the sample data and its second week, so tests never touch the
    /// real state file.
    fn copy_data(name: &str) -> std::path::PathBuf {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let tmp = std::env::temp_dir().join(format!("leaks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        for dir in ["", "week2"] {
            std::fs::create_dir_all(tmp.join(dir)).unwrap();
            for f in std::fs::read_dir(src.join(dir)).unwrap() {
                let p = f.unwrap().path();
                if p.is_file() && p.extension().is_some_and(|e| e == "csv") {
                    std::fs::copy(&p, tmp.join(dir).join(p.file_name().unwrap())).unwrap();
                }
            }
        }
        tmp
    }

    #[test]
    fn the_first_caption_says_what_the_business_takes_in() {
        let r = Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), 1).unwrap();
        assert_eq!(meet(&r), "Ridgeline Plumbing: six people, about $990K a year. A year of records, already in the bank.");
    }

    #[test]
    fn demo_resets_state_when_a_step_fails() {
        let tmp = copy_data("demo-fail");
        let mut records = Records::load(&tmp, 1).unwrap();
        // Without DispatchPro there is no duplicate-scheduling leak, so the dismiss step
        // fails after the approve and connect steps have already saved state.
        records.transactions.retain(|t| t.counterparty != "DispatchPro");
        let mut dirty = State::default();
        crate::actions::connect(&mut dirty, "processor");
        dirty.save(&tmp).unwrap();

        let result = run_with(&records, &tmp, 0.0, |r, l, _| crate::draft::template(r, l));

        let st = State::load(&tmp).unwrap();
        std::fs::remove_dir_all(&tmp).unwrap();
        let err = result.expect_err("the dismiss step should fail");
        assert!(err.to_string().contains("duplicate-scheduling"), "{err}");
        assert!(st.actions.is_empty(), "{:?}", st.actions);
        assert!(st.connected.is_empty());
        assert!(st.log.is_empty());
    }

    #[test]
    fn demo_runs_and_leaves_state_clean() {
        let tmp = copy_data("demo-test");
        let records = Records::load(&tmp, 1).unwrap();
        // Leave something behind first, so a demo that never resets fails.
        let mut dirty = State::default();
        crate::actions::connect(&mut dirty, "processor");
        dirty.save(&tmp).unwrap();

        let result = run_with(&records, &tmp, 0.0, |r, l, _| crate::draft::template(r, l));

        let st = State::load(&tmp).unwrap();
        std::fs::remove_dir_all(&tmp).unwrap();
        assert!(result.is_ok(), "{result:?}");
        assert!(st.actions.is_empty());
        assert!(st.connected.is_empty());
        assert!(st.log.is_empty());
    }
}
