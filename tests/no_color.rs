//! Output with NO_COLOR, or piped to another program, must be plain text:
//! no escape bytes anywhere, including table cell colors.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A private copy of the sample data, so the real state file is never touched.
fn data_copy(name: &str) -> PathBuf {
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

fn leaks(data: &Path, args: &[&str], no_color: bool) -> String {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_leeks"));
    cmd.args(args)
        .env("LEAKS_DATA", data)
        .env("LEAKS_FAST", "1")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("NO_COLOR");
    if no_color {
        cmd.env("NO_COLOR", "1");
    }
    let out = cmd.output().expect("leeks runs");
    assert!(out.status.success(), "leeks {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).expect("utf-8 output")
}

#[test]
fn no_color_output_has_no_escapes() {
    let data = data_copy("no-color");
    // An approval first, so the log has a colored table row to strip.
    leaks(&data, &["approve", "supplier-creep"], true);
    let runs: &[&[&str]] = &[&[], &["scan"], &["brief"], &["show", "supplier-creep"], &["show", "card-rate"], &["log"], &["draft", "supplier-creep"], &["email"], &["alert"]];
    let mut outputs = Vec::new();
    for args in runs {
        outputs.push((args.to_vec(), leaks(&data, args, true)));
    }
    let piped = leaks(&data, &["scan"], false);
    let cards: Vec<String> = [&["email"][..], &["alert"]].iter().map(|a| leaks(&data, a, false)).collect();
    std::fs::remove_dir_all(&data).unwrap();
    for card in &cards {
        assert!(card.contains('╭') && !card.contains('\x1b'), "piped card:\n{card}");
    }
    // Buttons read as brackets without reverse video.
    assert!(cards[0].contains("[ Send reminders ]") && cards[1].contains("[ Hold and ask for credit ]"), "{cards:?}");
    for (args, out) in outputs {
        assert!(!out.is_empty(), "leeks {args:?} printed nothing");
        assert!(!out.contains('\x1b'), "leeks {args:?} with NO_COLOR:\n{out}");
    }
    assert!(piped.contains("Metro Supply"), "{piped}");
    assert!(!piped.contains('\x1b'), "leeks scan piped:\n{piped}");
}

#[test]
fn welcome_and_brief_read_right() {
    let data = data_copy("welcome");
    let welcome = leaks(&data, &[], true);
    let brief = leaks(&data, &["brief"], true);
    let draft = leaks(&data, &["draft", "supplier-creep"], true);
    std::fs::remove_dir_all(&data).unwrap();
    for cmd in ["leeks demo", "leeks ui", "leeks scan", "leeks brief"] {
        assert!(welcome.contains(cmd), "{welcome}");
    }
    let greeting = brief.find("Morning, Dan.").expect("greeting");
    assert!(greeting < brief.find('╭').unwrap(), "greeting sits above the box:\n{brief}");
    assert!(draft.contains("Drafted from a template\n"), "{draft}");
    assert!(!draft.contains("ANTHROPIC_API_KEY"), "{draft}");
}

#[test]
fn help_says_when_claude_is_used() {
    for cmd in ["draft", "demo", "ui"] {
        let out = Command::new(env!("CARGO_BIN_EXE_leeks")).args([cmd, "--help"]).env_remove("ANTHROPIC_API_KEY").output().unwrap();
        let help = String::from_utf8(out.stdout).unwrap();
        assert!(help.contains("ANTHROPIC_API_KEY"), "{cmd}: {help}");
        assert!(help.contains("paid API call"), "{cmd}: {help}");
        assert!(!help.contains('—') && !help.contains('–'), "{cmd}: {help}");
    }
}

#[test]
fn draft_lists_its_checks_and_approve_says_where_it_went() {
    let data = data_copy("draft-checks");
    let draft = leaks(&data, &["draft", "supplier-creep"], true);
    let overdue = leaks(&data, &["draft", "overdue"], true);
    let approve = leaks(&data, &["approve", "supplier-creep"], true);
    let team = leaks(&data, &["approve", "duplicate-scheduling"], true);
    std::fs::remove_dir_all(&data).unwrap();
    let checked = draft.lines().find(|l| l.contains("Checked against the records")).expect(&draft);
    for figure in ["✓ Q-2026-031", "✓ April 14", "✓ 11.0%", "✓ $3,996"] {
        assert!(checked.contains(figure), "{checked}");
    }
    assert!(draft.find("Checked against").unwrap() < draft.find("Nothing is sent until you approve it.").unwrap(), "{draft}");
    assert!(overdue.contains("✓ INV-1414") && overdue.contains("✓ $6,200"), "{overdue}");
    assert!(approve.contains("Sent from dan@ridgelineplumbing.com (simulated). Waiting on Metro Supply."), "{approve}");
    assert!(team.contains("Saved for your team (simulated)."), "{team}");
    assert!(!team.contains("Waiting on"), "an internal note waits on no one: {team}");
}
