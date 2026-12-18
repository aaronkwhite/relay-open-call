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

- `leaks scan | brief | show | draft | approve | dismiss | connect processor | reset`, plus `scan --json`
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

Listed in priority order. Ship each one before starting the next.

### P0. Fix the brief headline

Today it adds money already owed to yearly leak amounts and calls the total "about $21,000." That mixes two different kinds of money. Show them apart, something like "$14,100 to collect · $6,900 a year to stop." Use the same split in the `scan` footer.

Acceptance: no line anywhere adds outstanding money to annual money. Add a test.

### P0. Recovered so far

After approvals, the brief shows what's been addressed: "Recovered so far: $X" for credits and collections, and "$Y a year stopped" for recurring fixes. Each figure comes from the approved leaks' own amounts.

Acceptance: approve 2 leaks and the brief shows both totals correctly. Dismissed leaks drop out of the brief and show in `scan` as dismissed, with the reason.

### P0. Verify Claude's drafts

Trust, but verify, applied to the drafts themselves. Before showing a Claude draft, check that every dollar amount, percentage, date and quote id in it appears in the leak's `draft_facts`. Also check it has no em dashes and is under 120 words. If any check fails, show the template draft instead with a one-line note, like "Claude's draft mentioned $4,200, which isn't in the records. Showing the template."

Acceptance: unit tests use canned LLM output (good and bad). No network calls in tests.

### P1. Interactive view: `leaks ui`

A ratatui app, and the centerpiece of the Loom.
- Left: the list of leaks, with rank, title, impact, confidence badge and status.
- Right: the selected leak's detail (summary, how it was found, evidence table, math, confidence).
- Keys: `↑↓` to move, `enter` or `tab` to switch focus, `d` for draft, `a` to approve (with a confirm step), `x` to dismiss (asks for a reason), `c` to connect the processor (the card rate badge changes to confirmed live), `b` for the brief, `q` to quit.
- The footer always shows the two totals from P0.
- Same color logic as the current UI: green means confirmed, amber means worth a look, dim for dismissed.
- Writes to the same state file as the other commands.

Acceptance: the whole demo can be done inside `leaks ui` without dropping back to the shell. It looks right at 100 by 30. Split rendering from state so the state changes can be unit tested.

### P1. Scripted demo: `leaks demo`

A guided walkthrough that runs on its own for recording. Steps: scanning, the brief, open the Metro Supply leak, show the draft, approve, connect the processor (card rate becomes confirmed), dismiss the duplicate tool with a reason, then the final brief with the recovered totals. A short caption appears before each step. Pauses come from `--pace` (default 1.0). It must reset state first and leave the data clean afterward.

Also add a `demo.tape` file for VHS (https://github.com/charmbracelet/vhs) that records `leaks demo` to `assets/demo.gif`, and embed the GIF at the top of the README.

### P1. Activity log: `leaks log`

Shows every approval, dismissal and connection with a timestamp, the amount and the reason. This is how "earn autonomy" shows up in the demo. End it with one line like "3 supplier notes approved, 0 dismissed." Keep it factual and don't suggest auto-approving anything.

### P2. Polish

- `leaks` with no arguments shows a short welcome and the three commands to try.
- Use the owner name from `business.csv` in the brief greeting and to sign drafts.
- Use `--help` text in the product's voice.
- Make sure the output reads fine without color (`NO_COLOR`) and when piped.
- `cargo clippy -- -D warnings` passes clean.

## Out of scope

- Real bank, processor or accounting integrations
- A web or mobile UI
- Actually sending email or payment reminders
- Turning on auto-approval
- More detectors. The 6 we have tell the story.

## Done means

- Every item above P2 is shipped, tests pass, and clippy is clean.
- A fresh clone runs `cargo run --release -- demo` with nothing else set up.
- The README has the GIF, the demo steps and the hand-checked figures.
- The output has been read on screen for typos, alignment and wrapping. Paste a sample into `runs/latest.txt`.

## How to work

- Use superpowers. Start from this PRD with `writing-plans`, which skips brainstorming because the scope is set. Then use `executing-plans` or `subagent-driven-development`, with `test-driven-development` for each item and `verification-before-completion` before calling anything done.
- One branch per P item. Use small commits. Merge to `main` when its tests pass.
- After each merge, write the output of `scan`, `brief` and the relevant command to `runs/latest.txt` and commit it, so the work can be checked from the repo.
- If a principle and a feature conflict, the principle wins. Ask before making a product call this doc doesn't cover.
