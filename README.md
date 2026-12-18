![leaks demo](assets/demo.gif)

# leaks

A weekly profit check for small businesses, as a CLI prototype.

It reads the records a business already has (bank transactions, supplier bills, invoices, quotes) and finds where money is leaking. Each finding shows its work. Nothing goes out until the owner approves it.

Detection is plain rules you can check line by line. An LLM is used only to draft the fix in the owner's voice, and that step is optional.

## Run it

Requires Rust (https://rustup.rs).

```sh
cargo run --release -- scan
```

Or install it once and use `leaks` directly:

```sh
cargo install --path .
leaks scan
```

To watch the whole loop with a caption before each step:

```sh
leaks demo             # about a minute, starts and ends on a clean slate
leaks demo --pace 0    # same steps, no pauses
```

## Demo script

```sh
leaks reset                    # clean slate
leaks scan                     # everything found, ranked
leaks brief                    # the weekly message an owner would get
leaks show 2                   # one leak: logic, evidence, math, confidence
leaks draft 2                  # the drafted fix
leaks approve 2                # owner says yes
leaks connect processor        # adds statements, card rate moves to confirmed
leaks dismiss 6 --reason "we use both on purpose"
leaks brief                    # "Recovered so far" and "a year stopped" update
leaks scan --json              # same findings, machine readable
```

`show`, `draft`, `approve` and `dismiss` take a rank number or an id like `supplier-creep`.

## Drafting with Claude

```sh
export ANTHROPIC_API_KEY=...
leaks draft 2
```

Without a key it falls back to a template. Set `LEAKS_MODEL` to change the model.

## The sample business

`data/ridgeline` is Ridgeline Plumbing, a fictional six-person shop. It has 12 months of records, about $990K in revenue, 1,424 jobs and 1,578 bank transactions. `scripts/generate_data.py` builds it from a fixed seed.

Planted leaks:

| Leak | What happened | Hand-checked figure |
|---|---|---|
| Supplier creep | Metro Supply billed 11% over quote Q-2026-031 after it expired | $4,089.08 over 736 lines, 184 jobs |
| Card rate | Processor rate went from 2.6% to 3.1% in June | $3,322.88/yr at current volume |
| Overdue | Three commercial invoices more than 30 days late | $14,100 |
| Stale pricing | $89 service fee unchanged since Dec 2024 while costs rose | judgment call |
| Price increase | TrackFleet GPS went from $180 to $216 a month | $432/yr |
| Duplicate tools | Paying for DispatchPro and JobFlow | $948/yr |

"To collect" in the brief and scan is money owed back: the $14,100 of late invoices plus the $4,089.08 supplier credit. "A year" figures are kept separate and never added to it. Approving a fix moves its numbers into "Recovered so far". Dismissing one removes it from the open totals.

Planted noise that should not be flagged: Summit Pipe raised PEX 6% but sent a new quote first, the phone bill moves a little each month, and some invoices are recently unpaid but not late.

## Tests

```sh
cargo test
```

The tests check that every planted leak is found, nothing else is, and the dollar figures match the hand math above.

## Layout

```
src/data.rs     load the CSVs
src/detect.rs   the rules, plus tests
src/model.rs    what a leak is
src/draft.rs    template or Claude drafts
src/actions.rs  approve, dismiss, connect, reset (shared by every surface)
src/state.rs    approvals, dismissals and an event log, kept in data/<biz>/.leaks/
src/ui.rs       terminal output
src/demo.rs     leaks demo, the captioned walkthrough
src/main.rs     commands
```
