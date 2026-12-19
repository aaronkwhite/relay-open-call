# PRD: Profit Leaks CLI

Status: working prototype, building toward the demo
Owner: A-A-Ron
Deadline: Relay open call submission, Dec 20, 2026, 10:00 PM ET. Code should be finished by the evening of Dec 19 so there's time to record the Loom.

## Why this exists

This is the demo for a job application. The prompt is "What problem might a small business owner face, and how would you solve it?" The answer is profit leaks: money a small business loses quietly every month through supplier price creep, card fee creep, late invoices, stale pricing and subscriptions nobody checks.

The proposed product is a weekly check. It finds leaks in records the business already has, shows its work, drafts the fix, and acts only after the owner approves.

The CLI has three jobs:
1. Show real technical ability. Clean Rust, real tests, sound detection logic.
2. Look great from a product and design point of view. It should feel like a product, not a script.
3. Make the product idea concrete. A reviewer should understand the whole idea within 2 minutes of watching it.

## Who sees it

- **Relay reviewers.** Product, design and engineering people at a small business banking company. They'll watch a Loom and might clone the repo. Some aren't technical.
- **The imagined user.** A small business owner (Ridgeline Plumbing in the sample data). They never touch a terminal. The CLI stands in for screens they'd see in an app or a weekly email. The copy should read like it's talking to them.

## Product principles

The detection logic and the copy have to follow these. They're the core of the pitch.

1. **Show the work.** Every finding shows the logic that found it, the records behind it, and the math.
2. **Trust, but verify.** The confidence level is stated and the reason is given. When something is uncertain, say why and what would confirm it.
3. **Start with provable leaks.** Confirmed findings rank above judgment calls.
4. **Never act alone.** Nothing is sent without approval. Make that obvious.
5. **Earn autonomy.** Approval history is recorded so trust could build over time.
6. **One-tap dismiss.** Saying "that's wrong" is as easy as approving, and the reason is kept.
7. **Owner's voice.** Drafts sound like the owner wrote them: short, plain, specific.
8. **Clear data use.** Say what data was read. Ask for a new connection only when there's a dollar reason.

## What exists today

Repo: https://github.com/aaronkwhite/relay-open-call. Read `README.md` first.

- `leeks scan | brief | show | draft | approve | dismiss | connect processor | reset`, plus `scan --json`
- 6 rule-based detectors in `src/detect.rs`, and 9 tests that check every planted leak is found, the noise isn't flagged, and the dollar figures match hand math
- The sample business in `data/ridgeline`, built by `scripts/generate_data.py` (fixed seed)
- Claude drafting in `src/draft.rs` (needs `ANTHROPIC_API_KEY`), with a template fallback
- State in `data/<biz>/.leaks/state.json`

Hard rules:
- Detection stays deterministic. The LLM is only used to write drafts.
- `cargo test` has to pass after every change. Don't change a dollar figure without redoing the hand math in the README.
- No em dashes in any copy the user sees. Keep sentences short.
- Never commit secrets. API keys come from the environment only.

## Scope for this round

**`docs/DEMO.md` is the spec for what the demo shows and how it looks.** Read it before planning. Everything is demoed in the terminal, and it has to look like a finished product. Motion and color always carry meaning. They're never decoration.

These are listed in priority order. If work is already underway, finish the current item, then rebase the plan onto this list.

### P0. Brief headline split

Money owed and yearly amounts are never added together. The headline reads "$18,096 to collect, $6,780 a year to stop." Use the same split in the `scan` footer. Add a test.

### P0. Approved is not recovered

Replace any "recovered = approved amounts" logic. Track three totals: Recovered so far (money actually back, as the records show), Stopped (recurring costs that no longer appear in transactions), and In progress (approved, waiting on someone else). See "Approved is not recovered" in DEMO.md. Add tests.

### P0. Week two data and `leeks next-week`

Make the data changes listed in DEMO.md: an owner name, a December Metro bill for the alert, Greenleaf paying, and the Metro credit. `next-week` applies them and moves `as_of` forward 7 days. `reset` restores week one. The original tests keep passing against week one.

### P0. Verify Claude's drafts, live

Stream Claude's draft as it's written. Then check every dollar amount, percentage, date and quote id against the leak's `draft_facts`, turning each one green with a check mark as it passes. Also reject em dashes and drafts over 120 words. If any check fails, show the template draft with a one-line note saying why. Without a key, the template types itself out. Test with canned output. No network calls in tests.

### P1. `leeks email` and `leeks alert`

The phone-width email card and the alert card, exactly as mocked in DEMO.md and drawn from live data. The email changes in week two to show the recovered totals. The alert only fires when its three conditions are true.

### P1. Leak detail charts and `--all`

The braille price chart for supplier creep, the rate sparkline for card fees, and `show --all` for every line behind the number.

### P1. `leeks ui`

The ratatui app. Leak list on the left, detail on the right, the email and log reachable by key, and the alert sliding in from the top right after `next-week`. Keys: arrows to move, `d` draft, `a` approve, `x` dismiss with a reason, `c` connect, `e` email, `l` log, `n` next week, `q` quit. It has to look right at 100 by 30.

### P1. `leeks log`

A vertical timeline of every approval, dismissal and connection, with the time, the amount and the reason.

### P1. `leeks demo` and the GIF

Plays Dan's week in the full-screen view (DEMO.md), with `--captions` for a story line and `--cli` for the plain 10-beat walkthrough, using `--pace` (default 1.0). It resets state first and leaves things clean afterward. Add a `story.tape` for VHS that records to `assets/demo.gif`, and embed the GIF at the top of the README.

### P2. Polish

- `leeks` with no arguments shows a welcome and three commands to try
- `--help` text in the product's voice
- Output reads well with `NO_COLOR` and when piped
- `cargo clippy -- -D warnings` passes clean

## Out of scope

- Real bank, processor or accounting integrations
- A web or mobile UI
- Actually sending email or payment reminders
- Turning on auto-approval
- More detectors. The 6 we have tell the story.

## Done means

- Every P0 and P1 item is shipped, tests pass, and clippy is clean.
- `leeks demo` plays Dan's week end to end, and `leeks demo --cli` plays the 10 beats in DEMO.md.
- A fresh clone runs `cargo run --release -- demo` with nothing else set up.
- The README has the GIF, the demo steps and the hand-checked figures.
- The output has been read on screen for typos, alignment and wrapping. Paste a sample into `runs/latest.txt`.

## How to work

- Use superpowers. Start from this PRD with `writing-plans`, which skips brainstorming because the scope is set. Then use `executing-plans` or `subagent-driven-development`, with `test-driven-development` for each item and `verification-before-completion` before calling anything done.
- One branch per P item. Use small commits. Merge to `main` when its tests pass.
- After each merge, write the output of `scan`, `brief` and the relevant command to `runs/latest.txt` and commit it, so the work can be checked from the repo.
- If a principle and a feature conflict, the principle wins. Ask before making a product call this doc doesn't cover.
