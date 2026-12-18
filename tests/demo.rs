//! `leeks demo` piped: every beat in order, the figures that carry the story, plain
//! text only, and each beat short enough to fit a 30-row screen when it's recorded.

use std::path::{Path, PathBuf};
use std::process::Command;

/// A private copy of the sample data and its second week, so the real state file is never touched.
fn data_copy(name: &str) -> PathBuf {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
    let tmp = std::env::temp_dir().join(format!("leaks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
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

/// The demo, piped, with color allowed: being piped alone must keep it plain.
fn demo(name: &str) -> String {
    demo_with(name, &[])
}

fn demo_with(name: &str, flags: &[&str]) -> String {
    let data = data_copy(name);
    let out = Command::new(env!("CARGO_BIN_EXE_leeks"))
        .args(["demo", "--pace", "0"])
        .args(flags)
        .env("LEAKS_DATA", &data)
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("NO_COLOR")
        .env_remove("LEAKS_FAST")
        .output()
        .expect("leeks runs");
    std::fs::remove_dir_all(&data).unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).expect("utf-8 output")
}

const RULE: &str = "  ────────────────────────────────────────────────────────────────────────────────────────────────";

#[test]
fn piped_demo_plays_every_beat_in_order() {
    let out = demo("demo-order");
    assert!(!out.contains('\x1b'), "escape bytes in the piped demo:\n{out}");
    let beats = [
        "1 of 10 · Meet Ridgeline",
        "2 of 10 · Monday email",
        "3 of 10 · Why Metro?",
        "4 of 10 · Show me",
        "5 of 10 · Fix it",
        "6 of 10 · Not sure",
        "7 of 10 · That's wrong",
        "8 of 10 · Midweek alert",
        "9 of 10 · Next Monday",
        "10 of 10 · The record",
        "Demo data is fictional. Run `leeks ui` to explore it yourself.",
    ];
    let mut from = 0;
    for b in beats {
        let at = out[from..].find(b).unwrap_or_else(|| panic!("{b:?} missing or out of order:\n{out}"));
        from += at + b.len();
    }
    // Each caption line sits right under its beat.
    let captions = out.lines().filter(|l| l.starts_with("  ▸ ")).count();
    assert_eq!(captions, out.matches(" of 10 · ").count(), "{out}");
    for figure in ["$18,189", "$202", "$10,289", "736 lines in all", "Summit Pipe & Valve", "We use both on purpose."] {
        assert!(out.contains(figure), "{figure} missing:\n{out}");
    }
    assert!(out.contains("▸ Ridgeline Plumbing: six people, about $990K a year."), "{out}");
    // Connecting flips the card rate's badge; its number stays the one on screen.
    let six = &out[out.find("6 of 10").unwrap()..out.find("7 of 10").unwrap()];
    assert_eq!(six.matches("#5 Your card processing rate went up").count(), 3, "{six}");
    assert!(!six.contains("#3"), "{six}");
    assert!(six.contains("CONFIRMED"), "{six}");
    // Money that came back is said in whole dollars.
    assert!(out.contains("Greenleaf Apartments paid $6,200. Metro Supply credited $4,089."), "{out}");
    assert!(out.contains("Held B-1802 (simulated)."), "{out}");
}

#[test]
fn every_beat_fits_a_30_row_screen() {
    let out = demo("demo-rows");
    // A beat starts under its rule and ends at the blank line before the next one.
    // 29 lines at most: on a 30-row screen the last row holds the cursor.
    let beats: Vec<&str> = out.split(&format!("\n{RULE}\n")).skip(1).collect();
    assert_eq!(beats.len(), 12, "two beats take two screens each:\n{out}");
    for beat in beats {
        let shown = beat.strip_suffix('\n').unwrap_or(beat);
        let rows = shown.matches('\n').count() + 1;
        assert!(rows <= 29, "{rows} rows:\n{beat}");
        assert!(shown.lines().all(|l| l.chars().count() <= 100), "wider than 100 columns:\n{beat}");
    }
}

/// The full-screen story needs a terminal. Piped, whatever the flags, `leeks demo` plays
/// the plain walkthrough instead, and `--cli` asks for it outright.
#[test]
fn piped_demo_falls_back_to_the_walkthrough() {
    for flags in [&["--captions"][..], &["--cli"][..]] {
        let out = demo_with(&format!("demo-fallback{}", flags[0]), flags);
        assert!(out.contains("1 of 10 · Meet Ridgeline") && out.contains("10 of 10 · The record"), "{flags:?}:\n{out}");
        assert!(!out.contains('\x1b'), "{flags:?}");
    }
}
