# Profit Leaks Demo Build Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Take the `leaks` CLI from working prototype to recordable demo: honest totals, verified drafts, an interactive view, a scripted demo, an activity log and polish.

**Architecture:** Owner actions (approve, dismiss, connect) move out of `main.rs` into one module that every surface calls: the plain commands, `leaks ui` and `leaks demo`. State grows an append-only event log. Totals are one pure function in `model.rs` so no surface can add owed money to yearly money. The TUI keeps all state changes in an `App` struct that is tested without a terminal; drawing is separate.

**Tech Stack:** Rust 2024, clap, comfy-table, owo-colors, ratatui + crossterm (new, P1), VHS for the GIF.

**Spec:** `docs/PRD.md`

## Global Constraints

- Detection stays deterministic. The LLM is only used to write drafts.
- `cargo test` passes after every change. No dollar figure changes without redoing the README hand math.
- No em dashes or en dashes in any copy the user sees, including drafts, help text, README and captions. Short sentences.
- Never commit secrets. API keys come from the environment only. Never print a key, including in error messages. Tests make no network calls.
- Green = confirmed, amber/yellow = worth a look, dim = dismissed.
- Nothing is sent. Copy says "approved", never "sent".
- One branch per P item (`p0-totals`, `p0-recovered`, `p0-verify-drafts`, `p1-ui`, `p1-demo`, `p1-log`, `p2-polish`), small commits, merge to `main` when tests pass, then push `main` to origin after a secret scan (`git log -p origin/main..main | grep -Ei 'sk-ant-api[0-9]|api[_-]?key *[:=] *["\x27][^"\x27]{8,}|PRIVATE[ ]KEY|gh[p]_|AKI[A]'` must print nothing).
- No paid API calls while building or testing. Never set `ANTHROPIC_API_KEY`. Claude drafts in tests are canned strings written in the test file.
- After each merge, write `scan`, `brief` and the relevant command's output to `runs/latest.txt` (run with `NO_COLOR=1 LEAKS_FAST=1`, after `leaks reset`) and commit it.
- Commits end with the attribution lines from the session.

## Review Focus

1. **A state file written by the current version** (no new fields) must still load after every task. Test: `old_state_file_loads` in Task 2.
2. **Piped or `NO_COLOR` output** must contain no `\x1b` escape bytes, including comfy-table cell colors. Test: `no_color_output_has_no_escapes` in Task 7.
3. **A Claude draft that formats a true number differently** (`$4,089.08` vs `$4,089`, `11%` vs `11.0%`, `April 14` vs `2026-04-14`) must pass; a wrong number must fail. Tests in Task 3.
4. **A terminal smaller than 100 by 30** must not panic `leaks ui`; it shows a "make the window bigger" line instead. Test: `tiny_terminal_does_not_panic` in Task 4.
5. **Acting twice on the same leak** (approve then dismiss, or approve twice) must not double count recovered totals; the latest action wins for totals, the log keeps both. Test: `latest_action_wins_for_totals` in Task 2.

---

### Task 1: P0 Honest totals (branch `p0-totals`)

The brief headline and scan footer stop adding money owed to yearly money.

**Decision:** "to collect" = `outstanding` + the new `credit` (Task 2 adds `credit`; in this task it is `outstanding` only). With the current top three that is `$14,100 to collect · $6,900 a year to stop`.

**Files:**
- Modify: `src/model.rs` (add `Totals`, `totals`)
- Modify: `src/ui.rs` (`brief` headline, `scan_table` footer, `brief` "Fixes sent" line becomes "Fixes approved", scan status cell "fix sent" becomes "approved")
- Modify: `src/detect.rs:~if` (the clippy collapsible-if, so clippy can gate later tasks)

**Interfaces:**
- Produces: `pub struct Totals { pub collect: f64, pub per_year: f64 }`, `pub fn totals<'a>(leaks: impl IntoIterator<Item = &'a Leak>) -> Totals`, `impl Totals { pub fn line(&self) -> String }` returning e.g. `"$14,100 to collect · $6,900 a year to stop"`. When one side is zero, omit it (`"$6,900 a year to stop"`). When both are zero, `"Nothing open"`.

- [ ] **Step 1: Write failing tests in `src/model.rs` tests**

```rust
#[test]
fn totals_keep_owed_and_yearly_apart() {
    // build two Leaks with a helper: one outstanding 14_100, annual 0; one annual 6_470
    let t = totals([&owed, &yearly]);
    assert_eq!(t.collect, 14_100.0);
    assert_eq!(t.per_year, 6_470.0);
    assert_eq!(t.line(), "$14,100 to collect · $6,470 a year to stop");
}
#[test]
fn totals_line_drops_empty_side() { /* only yearly -> "$430 a year to stop"; none -> "Nothing open" */ }
```

And in `src/detect.rs` tests:

```rust
#[test]
fn brief_top_three_totals_match_hand_math() {
    let leaks = scan(&records(), &Connected { processor: false });
    let top: Vec<&Leak> = leaks.iter().take(3).collect();
    let t = crate::model::totals(top);
    assert!(close(t.collect, 14_100.0, 0.01));
    assert!(close(t.per_year, 6_466.0 + 432.0, 5.0));
}
```

- [ ] **Step 2: Run** `cargo test totals` → FAIL (`totals` not defined).
- [ ] **Step 3: Implement** `Totals`, `totals`, `Totals::line` (uses `money_round`). Use `line()` in the `brief` title (`"3 leaks this week: {line}"`) and the `scan_table` footer (`"Σ {line}"` over open, non-dismissed leaks). Rename "Fixes sent" and "fix sent". Collapse the clippy `if`.
- [ ] **Step 4: Run** `cargo test && cargo clippy --release -- -D warnings` → all pass, no warnings. Run `NO_COLOR=1 LEAKS_FAST=1 ./target/release/leaks brief` and read it: no line adds the two kinds of money; the box border still lines up.
- [ ] **Step 5: Commit**, merge to `main`, write `runs/latest.txt`, commit.

---

### Task 2: P0 Recovered so far, dismissals, event log (branch `p0-recovered`)

**Files:**
- Modify: `src/model.rs` (add `credit` to `Leak`, `fn recoverable(&self) -> f64`)
- Modify: `src/detect.rs` (supplier creep sets `credit: Some(total)`, others `None`)
- Modify: `src/state.rs` (event log, totals per action, serde defaults)
- Create: `src/actions.rs` (approve, dismiss, connect, reset shared by every surface)
- Modify: `src/main.rs` (commands call `actions`), `src/ui.rs` (brief recovered lines, scan dismissed reason)

**Interfaces:**
- Consumes: `Totals`, `totals` from Task 1.
- Produces:
  - `Leak.credit: Option<f64>` (money already overbilled that can be asked back). `Leak::recoverable(&self) -> f64` = `outstanding.unwrap_or(0) + credit.unwrap_or(0)`. `totals` now uses `recoverable()` for `collect`.
  - `state::Action` gains `#[serde(default)] collect: f64` and `#[serde(default)] per_year: f64` (keep `amount` for compatibility).
  - `state::Event { at: DateTime<Local>, kind: EventKind, leak_id: Option<String>, title: String, collect: f64, per_year: f64, reason: String }`, `EventKind { Approved, Dismissed, Connected }`, `State.log: Vec<Event>` with `#[serde(default)]`.
  - `State::recovered(&self) -> Totals`: sums `collect`/`per_year` over `actions` whose status is `Approved` (one entry per leak id, so repeats never double count).
  - `actions::approve(st: &mut State, l: &Leak)`, `actions::dismiss(st: &mut State, l: &Leak, reason: &str)`, `actions::connect(st: &mut State, source: &str) -> bool` (false if already connected), `actions::reset(st: &mut State)`. Each updates `actions`/`connected` and appends to `log`. They do not save; callers save.

- [ ] **Step 1: Write failing tests** in `src/state.rs` tests:

```rust
#[test]
fn old_state_file_loads() {
    let json = r#"{"connected":["processor"],"actions":{"supplier-creep":{"status":"approved","at":"2026-12-18T11:00:00-05:00","note":"","amount":6466.0}}}"#;
    let st: State = serde_json::from_str(json).unwrap();
    assert!(st.log.is_empty());
    assert_eq!(st.actions["supplier-creep"].per_year, 0.0);
}
#[test]
fn latest_action_wins_for_totals() { /* approve leak A twice, then approve B, dismiss B: recovered == A only; log.len() == 4 */ }
```

In `src/detect.rs` tests:

```rust
#[test]
fn approving_two_leaks_shows_both_totals() {
    let leaks = scan(&records(), &Connected { processor: false });
    let mut st = State::default();
    actions::approve(&mut st, find(&leaks, "overdue"));
    actions::approve(&mut st, find(&leaks, "supplier-creep"));
    let r = st.recovered();
    assert!(close(r.collect, 14_100.0 + 4_089.08, 0.01));
    assert!(close(r.per_year, 6_466.0, 5.0));
}
```

- [ ] **Step 2: Run** `cargo test` → FAIL (missing fields/modules).
- [ ] **Step 3: Implement.** In the brief, after the leaks, two lines: `Recovered so far: $X` (credits and collections approved) and `$Y a year stopped` (yearly fixes approved). Hide a line when its value is zero; when nothing is approved show `Nothing approved yet`. `scan_table` shows dismissed rows dim with status `dismissed: <reason>` (reason truncated to 30 chars). The brief already skips non-open leaks; keep that.
- [ ] **Step 4: Run** `cargo test && cargo clippy --release -- -D warnings`. Then the README demo script with `NO_COLOR=1 LEAKS_FAST=1`, reading `brief` after `approve 2` and `dismiss`: the totals match the hand math in the test, the dismissed tool shows its reason in `scan`.
- [ ] **Step 5: Commit**, merge, `runs/latest.txt`, commit.

---

### Task 3: P0 Verify Claude's drafts (branch `p0-verify-drafts`)

**Files:**
- Create: `src/verify.rs`
- Modify: `src/draft.rs` (run the check on Claude output; fall back to the template with a note)

**Interfaces:**
- Produces: `pub fn check(body: &str, facts: &[(String, String)]) -> Result<(), String>` where the `Err` is the one-line note shown to the owner, e.g. `"Claude's draft mentioned $4,200, which isn't in the records. Showing the template."`
- `draft::draft` keeps its signature. Split the HTTP call so `fn finish(base: Draft, claude: Result<String>, leak: &Leak) -> Draft` is testable with canned text. `Draft.source` carries the note when it falls back.

**Rules the check applies, in this order, first failure wins:**
1. Contains `—` or `–` → `"Claude's draft used a dash we don't allow. Showing the template."`
2. More than 120 words (split on whitespace) → `"Claude's draft ran over 120 words. Showing the template."`
3. Every money amount, percentage, date and id in the body appears in some fact value:
   - money `$1,234.56` / `$1,234`: equal to a fact amount after rounding both to whole dollars;
   - percent `11%` / `11.0%`: equal to a fact percent within 0.05;
   - dates `2026-04-14`, `Apr 14`, `April 14`, `April 14, 2026`: month and day match a fact ISO date (year too when given); a bare month name is not checked;
   - ids matching `[A-Z]{1,4}-\d[\d-]*` (e.g. `Q-2026-031`, `INV-1420`): exact substring of a fact value.
   Fails with `"Claude's draft mentioned {token}, which isn't in the records. Showing the template."`
No new crate needed; a small hand tokenizer is fine.

- [ ] **Step 1: Write failing tests** in `src/verify.rs` with the supplier facts (`quote_id Q-2026-031`, `overcharge_total $4,089`, `average_increase 11.0%`, `first_overcharge 2026-04-14`, `jobs_affected 184`):

```rust
#[test] fn good_draft_passes() { assert!(check("Since April 14 we've paid about 11% over quote Q-2026-031, $4,089.08 so far.", &f).is_ok()); }
#[test] fn invented_amount_fails() { assert_eq!(check("That's $4,200 so far.", &f).unwrap_err(), "Claude's draft mentioned $4,200, which isn't in the records. Showing the template."); }
#[test] fn wrong_quote_id_fails() { assert!(check("Quote Q-2026-099", &f).is_err()); }
#[test] fn wrong_date_fails() { assert!(check("since May 2", &f).is_err()); }
#[test] fn em_dash_fails() { assert!(check("Hi — quick note", &f).is_err()); }
#[test] fn long_draft_fails() { assert!(check(&"word ".repeat(121), &f).is_err()); }
```

In `src/draft.rs`: `finish` with `Ok(bad text)` returns the template body and a `source` containing the note; with `Ok(good text)` returns the Claude body; with `Err(..)` returns the template and a note that never contains the key.

- [ ] **Step 2: Run** `cargo test verify draft` → FAIL.
- [ ] **Step 3: Implement** `check` and `finish`. The template drafts themselves must pass `check` against their own facts (add a test that runs `check` on every template body from the sample data, so the fallback is never worse than what it replaces).
- [ ] **Step 4: Run** `cargo test && cargo clippy --release -- -D warnings`. Run `leaks draft 2` with no key and read it.
- [ ] **Step 5: Commit**, merge, `runs/latest.txt`, commit.

---

### Task 4: P1 Interactive view `leaks ui` (branch `p1-ui`)

The centerpiece of the Loom. Design work: stays on the session model, not a cheaper one.

**Files:**
- Modify: `Cargo.toml` (add `ratatui`, `crossterm`; latest versions)
- Create: `src/tui/mod.rs` (terminal setup/teardown, event loop), `src/tui/app.rs` (state and key handling, no terminal), `src/tui/view.rs` (drawing)
- Modify: `src/main.rs` (`Ui` subcommand)

**Interfaces:**
- Consumes: `actions::{approve, dismiss, connect}`, `State::recovered`, `totals`, `draft::draft`, `detect::scan`.
- Produces: `pub struct App { leaks: Vec<Leak>, st: State, selected: usize, focus: Focus, mode: Mode, quit: bool }`, `enum Focus { List, Detail }`, `enum Mode { Normal, ConfirmApprove, DismissReason(String), Draft(Draft), Brief }`, `impl App { pub fn new(records: &Records, st: State) -> Self; pub fn on_key(&mut self, records: &Records, key: KeyCode) -> bool /* true when state changed and must be saved */ }`.

**Behavior (from the PRD):** left list (rank, title, impact, confidence badge, status); right detail (headline, how it was found, evidence table, math, confidence). `↑↓` move, `enter`/`tab` switch focus (detail scrolls when focused), `d` draft, `a` approve then `y` to confirm or `esc`, `x` dismiss asks for a reason (`enter` with an empty reason does nothing), `c` connect processor and rescan so the card rate badge turns green while selection stays on the same leak id, `b` brief, `q`/`esc` quit or close the overlay. Footer always shows `totals(open).line()` and `st.recovered()`. Saves the same state file after every change. Under 100 by 30 it draws one centered line: `Make the window at least 100 by 30.`

- [ ] **Step 1: Write failing tests** in `src/tui/app.rs`:

```rust
#[test] fn approve_needs_confirm() { /* 'a' -> mode ConfirmApprove, status unchanged; 'y' -> Approved */ }
#[test] fn dismiss_needs_a_reason() { /* 'x', enter with "" -> still DismissReason; type "dup", enter -> Dismissed with note "dup" */ }
#[test] fn connect_turns_card_rate_confirmed_and_keeps_selection() { /* select card-rate, 'c' -> its confidence Confirmed, selected leak id still card-rate */ }
#[test] fn quit_closes_overlay_before_app() { /* 'b' then 'q' -> mode Normal, quit false; 'q' -> quit true */ }
```

In `src/tui/view.rs` with `ratatui::backend::TestBackend`:

```rust
#[test] fn renders_at_100_by_30() { /* draw; buffer contains "Metro Supply" and "to collect" */ }
#[test] fn tiny_terminal_does_not_panic() { /* 40x10 draw; buffer contains "Make the window" */ }
```

- [ ] **Step 2: Run** `cargo test tui` → FAIL.
- [ ] **Step 3: Implement** `App`, then `view::draw(f: &mut Frame, app: &App)`, then the loop in `tui::run(data: &Path) -> Result<()>` (restore the terminal on error and on panic).
- [ ] **Step 4: Verify.** `cargo test && cargo clippy --release -- -D warnings`. Then look at it: record a VHS tape at 100x30 with `Screenshot` after each step (list, detail, draft, approve confirm, connect, dismiss, brief) to `runs/ui/*.png`, open each PNG at full size, fix alignment or wrapping, repeat. Run the whole demo inside `leaks ui` once without leaving it.
- [ ] **Step 5: Commit**, merge, `runs/latest.txt` (scan, brief, plus the TestBackend render of the main screen as text), commit.

---

### Task 5: P1 Scripted demo `leaks demo` + GIF (branch `p1-demo`)

**Files:**
- Create: `src/demo.rs`
- Modify: `src/main.rs` (`Demo { #[arg(long, default_value_t = 1.0)] pace: f64 }`), `src/ui.rs` (`pause` scales by a global pace; `pace 0` means no sleeps)
- Create: `demo.tape`, `assets/demo.gif`
- Modify: `README.md` (GIF at the top, `leaks demo` in Run it)

**Interfaces:**
- Consumes: `actions::*`, all `ui::` renderers.
- Produces: `pub fn run(records: &Records, data: &Path, pace: f64) -> Result<()>`.

**Steps of the walkthrough, each preceded by a one-line caption:** reset; scan; brief; show `supplier-creep`; draft `supplier-creep`; approve it; connect processor (caption says the card rate is now confirmed); dismiss `duplicate-scheduling` with reason `We use both on purpose.`; final brief with recovered totals. Use leak ids, never rank numbers. Reset state at the start and at the end (also on error).

- [ ] **Step 1: Write failing test** `demo_runs_and_leaves_state_clean`: copy `data/ridgeline` to a temp dir, `demo::run(.., pace 0.0)`, assert `Ok` and `State::load(tmp)` has no actions, no connections, empty log.
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.**
- [ ] **Step 4: Verify.** `brew install vhs` if missing (free). `vhs demo.tape` writes `assets/demo.gif` at about 100x30. Open frames, check captions, wrapping, nothing cut off. `cargo test && cargo clippy --release -- -D warnings`.
- [ ] **Step 5: Commit**, merge, `runs/latest.txt` (demo output with `--pace 0`), commit.

---

### Task 6: P1 Activity log `leaks log` (branch `p1-log`)

**Files:** Modify `src/ui.rs` (`log`), `src/main.rs` (`Log` subcommand).

**Interfaces:** Consumes `State.log`, `Event`, `EventKind` from Task 2. Produces `pub fn log(st: &State)` and `pub fn log_summary(st: &State) -> String`.

Table: time (`Dec 18 14:02`), what (`Approved` / `Dismissed` / `Connected`), leak title or source, amount (`$4,089 + $6,470/yr` style using `collect`/`per_year`), reason. Last line from `log_summary`, factual, no suggestion to auto-approve: `"2 fixes approved, 1 dismissed, 1 source connected."` (pluralized correctly). Empty log: `"Nothing on record yet."`

- [ ] **Step 1: Failing tests:** `log_summary_counts_and_pluralizes` (1 approve, 1 connect → `"1 fix approved, 0 dismissed, 1 source connected."`), `empty_log_says_so`.
- [ ] **Steps 2 to 4:** run → fail, implement, `cargo test && cargo clippy`, read `leaks log` after the demo script (before reset).
- [ ] **Step 5: Commit**, merge, `runs/latest.txt`, commit.

---

### Task 7: P2 Polish (branch `p2-polish`)

**Files:** `src/main.rs`, `src/ui.rs`, `src/draft.rs`, `src/data.rs`, `data/ridgeline/business.csv`, `scripts/generate_data.py`, `README.md`.

- **Welcome:** `leaks` with no subcommand prints the header, one line on what it does, and three commands: `leaks scan`, `leaks brief`, `leaks ui` (plus `leaks demo` for a walkthrough). Make the subcommand `Option<Cmd>`.
- **Owner name:** add `owner` column (`Dana Ortiz`, fictional) to `business.csv` and to the generator's `business.csv` write. Confirm the generator still produces byte-identical other CSVs (run it to a temp dir and `diff -r`). Brief greeting `Morning, Dana.` above the box; drafts sign `Thanks,\nDana\nRidgeline Plumbing`; Claude prompt signs the same way. `Business.owner: String`.
- **Help text** in the product's voice: about line and every subcommand doc comment, short, plain, no dashes.
- **NO_COLOR and pipes:** at start of `run`, if stdout is not a terminal or `NO_COLOR` is set, call `owo_colors::set_override(false)` (enable the `supports-colors` feature if needed) and force comfy-table to plain (`force_no_tty()`). TUI refuses to start when stdout is not a terminal, with a plain message.
- **clippy** clean.

- [ ] **Step 1: Failing tests:** `no_color_output_has_no_escapes` (run the built binary via `std::process::Command` with `NO_COLOR=1 LEAKS_FAST=1` for `scan`, `brief`, `show supplier-creep`, `log`; assert no `\x1b` in stdout), `business_has_owner` (`records().business.owner == "Dana Ortiz"`), `drafts_sign_with_owner`.
- [ ] **Steps 2 to 4:** run → fail, implement, `cargo test && cargo clippy --release -- -D warnings`, re-record `assets/demo.gif`, read every command's output on screen for typos, alignment and wrapping.
- [ ] **Step 5: Commit**, merge, final `runs/latest.txt`, commit.

---

### Task 8: Done check

- [ ] Fresh clone of local `main` into a temp dir: `cargo run --release -- demo` works with nothing else set up.
- [ ] `cargo test`, `cargo clippy --release -- -D warnings` clean.
- [ ] README has the GIF, demo steps, hand-checked figures (updated for `credit` and totals wording).
- [ ] Secret scan of full history: no keys, no `.env`.
- [ ] Whole-branch review by a separate agent.
- [ ] Push, then report to the owner.
