//! `leaks demo`: a scripted walkthrough of the whole loop, with a caption before each step.
//! It works on the real data folder, and the state is reset before, after, and on error.

use crate::actions;
use crate::data::Records;
use crate::detect::{self, Connected};
use crate::draft::Draft;
use crate::model::Leak;
use crate::state::State;
use crate::ui;
use anyhow::Result;
use std::path::Path;

pub fn run(records: &Records, data: &Path, pace: f64) -> Result<()> {
    run_with(records, data, pace, crate::draft::draft)
}

/// `run`, with the drafter passed in so tests never reach the network.
fn run_with(records: &Records, data: &Path, pace: f64, draft: fn(&Records, &Leak) -> Draft) -> Result<()> {
    ui::set_pace(pace);
    // A clean slate, the same as `leaks reset`.
    State::default().save(data)?;
    let walked = walk(records, data, draft);
    let cleared = State::default().save(data);
    walked.and(cleared)?;
    println!();
    ui::note("Demo data is fictional. Run `leaks ui` to explore it yourself.");
    println!();
    Ok(())
}

fn walk(r: &Records, data: &Path, draft: fn(&Records, &Leak) -> Draft) -> Result<()> {
    let mut st = State::default();
    let mut leaks = detect::scan(r, &Connected::default());
    ui::header(r);

    ui::caption(&format!("Scan a year of records for {}.", r.business.name));
    ui::scanning(r, &st);
    ui::scan_table(&leaks, &st, &crate::ledger::ledger(r, &leaks, &st));
    ui::hold(6000);

    ui::caption("The weekly brief: the top three leaks, in dollars.");
    ui::brief(r, &leaks, &st);
    ui::hold(6000);

    ui::caption("Open one. Every finding shows its work.");
    let (n, l) = crate::find(&leaks, "supplier-creep")?;
    ui::show_with(n, l, &st, true, false);
    ui::hold(6000);

    ui::caption("Draft the fix. Nothing is sent without approval.");
    ui::draft(n, l, &draft(r, l));
    ui::hold(7000);

    ui::caption("Approve it.");
    actions::approve(&mut st, l);
    st.save(data)?;
    ui::approved(n, l);
    println!();
    ui::hold(3500);

    ui::caption("Connect the card processor to confirm the card rate.");
    actions::connect(&mut st, "processor");
    st.save(data)?;
    leaks = detect::scan(r, &Connected { processor: true });
    ui::connected("processor", r.processor.len(), &leaks);
    println!();
    ui::hold(4500);

    ui::caption("The shop uses both scheduling tools on purpose. Dismiss that one, with a reason.");
    let (n, l) = crate::find(&leaks, "duplicate-scheduling")?;
    actions::dismiss(&mut st, l, "We use both on purpose.");
    st.save(data)?;
    ui::dismissed(n, l);
    println!();
    ui::hold(3500);

    ui::caption("The brief again. An approved fix stays in progress until the money arrives.");
    ui::brief_box(r, &leaks, &st);
    ui::hold(5000);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A private copy of the sample data, so tests never touch the real state file.
    fn copy_data(name: &str) -> std::path::PathBuf {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let tmp = std::env::temp_dir().join(format!("leaks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        for f in std::fs::read_dir(&src).unwrap() {
            let p = f.unwrap().path();
            if p.is_file() && p.extension().is_some_and(|e| e == "csv") {
                std::fs::copy(&p, tmp.join(p.file_name().unwrap())).unwrap();
            }
        }
        tmp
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

        let result = run_with(&records, &tmp, 0.0, crate::draft::template);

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

        let result = run_with(&records, &tmp, 0.0, crate::draft::template);

        let st = State::load(&tmp).unwrap();
        std::fs::remove_dir_all(&tmp).unwrap();
        assert!(result.is_ok(), "{result:?}");
        assert!(st.actions.is_empty());
        assert!(st.connected.is_empty());
        assert!(st.log.is_empty());
    }
}
