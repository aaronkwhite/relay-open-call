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
    tmp
}

fn leaks(data: Option<&Path>, cwd: &Path, args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_leaks"));
    cmd.args(args)
        .current_dir(cwd)
        .env("LEAKS_FAST", "1")
        .env("NO_COLOR", "1")
        .env_remove("LEAKS_DATA")
        .env_remove("ANTHROPIC_API_KEY");
    if let Some(d) = data {
        cmd.env("LEAKS_DATA", d);
    }
    cmd.output().expect("leaks runs")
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
    assert!(text(&scan.stderr).contains("Couldn't read the saved state. Run leaks reset."), "{}", text(&scan.stderr));
    assert!(!text(&scan.stderr).contains("line 1"), "no raw parser error: {}", text(&scan.stderr));
    assert!(demo.status.success(), "{}", text(&demo.stderr));
    assert!(reset.status.success(), "{}", text(&reset.stderr));
    assert!(after.status.success(), "{}", text(&after.stderr));
}
