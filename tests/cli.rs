//! Errors the owner can hit from the command line, and what they say.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A private copy of the sample data, so the real state file is never touched.
fn data_copy(name: &str) -> PathBuf {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
    let tmp = std::env::temp_dir().join(format!("leaks-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    for f in std::fs::read_dir(&src).unwrap() {
        let p = f.unwrap().path();
        if p.is_file() && p.extension().is_some_and(|e| e == "csv") {
            std::fs::copy(&p, tmp.join(p.file_name().unwrap())).unwrap();
        }
    }
    std::fs::create_dir_all(tmp.join("week2")).unwrap();
    std::fs::copy(src.join("week2/transactions.csv"), tmp.join("week2/transactions.csv")).unwrap();
    tmp
}

fn leaks(data: Option<&Path>, cwd: &Path, args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_leeks"));
    cmd.args(args)
        .current_dir(cwd)
        .env("LEAKS_FAST", "1")
        .env("NO_COLOR", "1")
        .env_remove("LEAKS_DATA")
        .env_remove("ANTHROPIC_API_KEY");
    if let Some(d) = data {
        cmd.env("LEAKS_DATA", d);
    }
    cmd.output().expect("leeks runs")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn dismiss_needs_a_reason() {
    let data = data_copy("dismiss");
    let missing = leaks(Some(&data), &data, &["dismiss", "1"]);
    let blank = leaks(Some(&data), &data, &["dismiss", "1", "--reason", "   "]);
    let kept = leaks(Some(&data), &data, &["dismiss", "1", "--reason", "Paid last week."]);
    let saved = data.join(".leaks/state.json");
    let state = std::fs::read_to_string(&saved).unwrap_or_default();
    std::fs::remove_dir_all(&data).unwrap();

    assert!(!missing.status.success());
    assert!(text(&missing.stderr).contains("--reason"), "{}", text(&missing.stderr));
    assert!(!blank.status.success());
    assert!(text(&blank.stderr).contains("Say why, so it's on record: --reason \"...\""), "{}", text(&blank.stderr));
    assert!(kept.status.success(), "{}", text(&kept.stderr));
    assert!(text(&kept.stdout).contains("Logged with your reason."));
    assert!(state.contains("Paid last week."), "{state}");
}

#[test]
fn missing_records_say_how_to_point_at_them() {
    let tmp = std::env::temp_dir().join(format!("leaks-cli-empty-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let gone = tmp.join("nowhere");
    let out = leaks(None, &tmp, &["--data", gone.to_str().unwrap(), "scan"]);
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(!out.status.success());
    let err = text(&out.stderr);
    assert!(
        err.contains(&format!("Couldn't read records in {}. Pass --data <folder> or set LEAKS_DATA.", gone.display())),
        "{err}"
    );
}

#[test]
fn finds_the_sample_records_from_any_folder() {
    // No --data and no LEAKS_DATA, run from somewhere other than the repo.
    let out = leaks(None, &std::env::temp_dir(), &["brief"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("Ridgeline Plumbing"));
}

#[test]
fn broken_state_file_is_recoverable() {
    let data = data_copy("broken-state");
    std::fs::create_dir_all(data.join(".leaks")).unwrap();
    let state = data.join(".leaks/state.json");
    std::fs::write(&state, "{ not json").unwrap();

    let scan = leaks(Some(&data), &data, &["scan"]);
    let demo = leaks(Some(&data), &data, &["demo", "--pace", "0"]);
    std::fs::write(&state, "{ not json").unwrap();
    let reset = leaks(Some(&data), &data, &["reset"]);
    let after = leaks(Some(&data), &data, &["scan"]);
    std::fs::remove_dir_all(&data).unwrap();

    assert!(!scan.status.success());
    assert!(text(&scan.stderr).contains("Couldn't read the saved state. Run leeks reset."), "{}", text(&scan.stderr));
    assert!(!text(&scan.stderr).contains("line 1"), "no raw parser error: {}", text(&scan.stderr));
    assert!(demo.status.success(), "{}", text(&demo.stderr));
    assert!(reset.status.success(), "{}", text(&reset.stderr));
    assert!(after.status.success(), "{}", text(&after.stderr));
}

#[test]
fn next_week_counts_what_came_back_and_reset_goes_back() {
    let data = data_copy("next-week");
    let run = |args: &[&str]| {
        let out = leaks(Some(&data), &data, args);
        assert!(out.status.success(), "{args:?}: {}", text(&out.stderr));
        text(&out.stdout)
    };
    run(&["approve", "overdue"]);
    run(&["approve", "supplier-creep"]);
    let week_one = run(&["brief"]);
    let moved = run(&["next-week"]);
    let again = run(&["next-week"]);
    // Approving again in week two changes nothing: the money that came back still counts.
    let reapproved = run(&["approve", "supplier-creep"]);
    run(&["approve", "overdue"]);
    let week_two = run(&["brief"]);
    let scan = run(&["scan"]);
    let show = run(&["show", "supplier-creep"]);
    let log = run(&["log"]);
    run(&["reset"]);
    let after_reset = run(&["brief"]);
    std::fs::remove_dir_all(&data).unwrap();

    assert!(week_one.contains("In progress: $18,096"), "{week_one}");
    assert!(!week_one.contains("Recovered so far"), "approved is not recovered: {week_one}");
    assert!(moved.contains("Moved to the week of Dec 7."), "{moved}");
    assert!(moved.contains("Greenleaf Apartments paid $6,200. Metro Supply credited $3,996."), "{moved}");
    assert!(moved.contains("Recovered so far: $10,196 · In progress: $7,900"), "{moved}");
    assert!(again.contains("It's already week two."), "{again}");
    assert!(reapproved.contains("Already approved in the week of Nov 30. Waiting on Metro Supply."), "{reapproved}");
    assert!(!reapproved.contains("simulated"), "nothing is sent again: {reapproved}");
    assert!(show.contains("Fix approved in the week of Nov 30, sent (simulated). Waiting on Metro Supply."), "{show}");
    let firsts: Vec<&str> = log.lines().filter(|l| l.contains('●')).map(str::trim).collect();
    assert_eq!(firsts, ["●  Week of Nov 30  Approved", "●  Week of Nov 30  Approved", "●  Week of Dec 7  Next week"], "{log}");
    assert!(log.contains("\"Sent from dan@ridgelineplumbing.com (simulated). Waiting on customers.\""), "{log}");
    assert!(week_two.contains("Recovered so far: $10,196 · In progress: $7,900"), "{week_two}");
    assert!(week_two.contains("week of Dec 7"), "{week_two}");
    assert!(scan.contains("#1 approved, waiting on customers"), "{scan}");
    assert!(scan.contains("#2 approved, waiting on Metro Supply"), "{scan}");
    assert!(scan.lines().all(|l| l.chars().count() <= 100), "{scan}");
    assert!(scan.contains("2 invoices are more than 30 days late"), "{scan}");
    assert!(after_reset.contains("week of Nov 30") && after_reset.contains("Nothing approved yet"), "{after_reset}");
}

#[test]
fn alert_answers_and_the_email_counts_what_came_back() {
    let data = data_copy("cards");
    let run = |args: &[&str]| {
        let out = leaks(Some(&data), &data, args);
        assert!(out.status.success(), "{args:?}: {}", text(&out.stderr));
        text(&out.stdout)
    };
    let first = run(&["email"]);
    let alert = run(&["alert"]);
    let why = run(&["alert", "--why"]);
    let held = run(&["alert", "--hold"]);
    let after_hold = run(&["alert"]);
    let why_after_hold = run(&["alert", "--why"]);
    run(&["reset"]);
    let paid = run(&["alert", "--pay"]);
    let after_pay = run(&["alert"]);
    let scan_after_pay = run(&["scan"]);
    run(&["reset"]);
    run(&["approve", "overdue"]);
    run(&["approve", "supplier-creep"]);
    run(&["next-week"]);
    let week_two_alert = run(&["alert"]);
    let second = run(&["email"]);
    let log = run(&["log"]);
    run(&["reset"]);
    let both = leaks(Some(&data), &data, &["alert", "--hold", "--pay"]);
    std::fs::remove_dir_all(&data).unwrap();

    assert!(first.contains("Subject: $18,096 to collect, $6,780 a year to stop"), "{first}");
    assert!(first.contains("Recovered so far: $0. This is your first check."), "{first}");
    assert!(alert.contains("Metro Supply bill B-1802 is $202 over quote.") && alert.contains("It's set to pay Friday."), "{alert}");
    assert!(why.contains("Metro Supply is billing above its quote") && why.contains("HOW IT WAS FOUND"), "{why}");
    assert!(held.contains("Held B-1802 (simulated). It won't pay Friday. Waiting on Metro Supply."), "{held}");
    assert!(after_hold.contains("No alerts. Nothing needs you before Monday."), "{after_hold}");
    assert!(why_after_hold.contains("Metro Supply is billing above its quote") && why_after_hold.contains("HOW IT WAS FOUND"), "{why_after_hold}");
    assert!(paid.contains("B-1802 pays Friday as planned (simulated)."), "{paid}");
    assert!(after_pay.contains("No alerts."), "{after_pay}");
    assert!(scan_after_pay.contains("Metro Supply is billing above its quote") && !scan_after_pay.contains("#2 approved"), "{scan_after_pay}");
    assert!(week_two_alert.contains("No alerts."), "{week_two_alert}");
    assert!(second.contains("Subject: $10,196 back so far. $7,900 still to collect."), "{second}");
    assert!(second.contains("Recovered so far: $10,196. Greenleaf Apartments paid $6,200"), "{second}");
    assert!(log.contains("Next week"), "{log}");
    assert!(!both.status.success(), "--hold and --pay can't both be given");
    for out in [&first, &second, &alert] {
        assert!(out.lines().all(|l| l.chars().count() <= 100), "{out}");
        assert!(!out.contains('\u{2014}') && !out.contains('\u{2013}'), "{out}");
    }
}
