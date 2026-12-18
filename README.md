![leaks demo](assets/demo.gif)

# leaks

A tiny weekly profit check for small businesses. It reads the records a business already has and finds where money is quietly leaking out, shows the proof, and drafts the fix. The owner decides what gets sent.

It runs in the terminal on a year of sample records for Ridgeline Plumbing, a made-up six-person shop owned by Dana Ortiz (also made up). The brief greets Dana, and the drafts sign off as Dana.

## Why

Most owners know roughly what they earn. They don't know what they're losing. It slips out in ways that never show up as a line on a statement: customers paying late, a supplier billing above the price they quoted, card fees creeping up, a service fee that hasn't moved in two years while costs have.

The AI tools built to help them still need setup owners have no time for. The platforms that already move a business's money, like its bank or accounting software, already see supplier bills, customer invoices, card spending and processor deposits. So this starts from the records that are already there and brings the owner three things worth fixing, with the math.

I built it for Relay's open call: "What problem might a small business owner face, and how would you solve it?" I used AI throughout for research, analysis and building. The framing and decisions are mine.

## Try it

You need Rust (https://rustup.rs).

```sh
cargo run --release -- demo
```

That walks through the whole loop with a caption before each step, about a minute, and leaves the data clean after. If `ANTHROPIC_API_KEY` is set, the draft step makes one paid Claude call. Without it, the draft comes from a template.

To poke around yourself:

```sh
cargo install --path .
leaks        # what it does and the commands to try
leaks ui
```

It reads the sample records from this repo, so keep the folder where it is, or point it at other records with `--data <folder>`.

| Key | Does |
|---|---|
| `↑` `↓` | move between leaks |
| `enter` | read the details |
| `d` | draft the fix |
| `a` | approve it (asks first) |
| `x` | dismiss it, with a reason |
| `c` | connect the card processor |
| `b` | the weekly brief |
| `q` | quit |

Or one command at a time:

```sh
leaks scan                     # everything found, ranked
leaks brief                    # the weekly message an owner would get
leaks show supplier-creep      # one leak: how it was found, the records, the math
leaks draft supplier-creep     # the drafted fix
leaks approve supplier-creep   # the owner says yes
leaks connect processor        # adds processor statements, card rate becomes confirmed
leaks dismiss duplicate-scheduling --reason "We use both on purpose."
leaks log                      # everything the owner has done, with times and reasons
leaks reset                    # back to a clean slate
leaks scan --json              # the same findings, machine readable
```

`show`, `draft`, `approve` and `dismiss` take an id like `supplier-creep` or a rank number from the last scan. Ids don't shift when the ranking changes, so scripts should use them.

## How it finds leaks

Plain rules, not a model. Every finding comes from comparing two things in the records, and the exact rows behind it are shown.

| Leak | What it compares | When it says "confirmed" |
|---|---|---|
| Supplier price creep | billed unit price against the quoted price, per item, after the quote expired | when a matching quote exists |
| Card rate creep | fees against gross card sales, month over month | once the processor is connected; before that, "worth a look" from deposits alone |
| Overdue invoices | due date against the records' as-of date, per customer | always |
| Stale pricing | change in the service fee against change in costs over the same stretch | never, it's a judgment call, so it ranks below the confirmed ones |
| Subscription price rises | same merchant, same cadence, higher amount | always |
| Duplicate tools | two active tools in the same category | never, the owner may want both |

Confirmed findings rank above judgment calls. The brief shows the top three open ones.

Money owed back ("to collect") is kept apart from money lost every year ("a year to stop") and never added to it.

## Rules it follows

- **Show the work.** Every finding comes with the logic, the records and the math.
- **Say how sure it is, and why.** "Confirmed" or "worth a look", with the reason and what would confirm it.
- **Never act alone.** Approving records the owner's yes. Nothing is sent, no money moves.
- **Dismissing is as easy as approving,** and the reason is kept.
- **Ask for more data only when there's a dollar reason.** The card rate finding names the one connection that would confirm it, and what it's worth.
- **Everything is on record.** `leaks log` lists every approval, dismissal and connection.

## Where Claude comes in

Claude only writes the drafts, like the note to a supplier or a payment reminder. It never decides whether a leak exists.

Every Claude draft is checked before the owner sees it. Each dollar amount (written with a $), percentage, specific date and quote or invoice number in it has to match the records, it has to be 120 words or fewer, with no em or en dashes. If anything fails, the owner gets the template instead, with a one-line note saying why.

With no key set, drafts come from templates and nothing goes over the network. To use Claude (a paid API call per draft):

```sh
export ANTHROPIC_API_KEY=...
leaks draft supplier-creep
```

The key is read from the environment only. It's never written to disk or printed, and `.env` files are git-ignored. `LEAKS_MODEL` picks the model.

## The sample business

`data/ridgeline` holds 12 months of records: about $990K in revenue, 1,424 jobs, 1,578 bank transactions and 1,730 supplier bill lines. `scripts/generate_data.py` builds it from a fixed seed. Every name in it, suppliers included, is invented.

Planted leaks, and the figures the tests check against:

| Leak | What happened | Hand-checked figure |
|---|---|---|
| Supplier creep | Metro Supply billed 11% over quote Q-2026-031 after it expired | $4,089.08 over 736 lines, 184 jobs |
| Card rate | Processor rate went from 2.6% to 3.1% in June | $3,322.88/yr at current volume |
| Overdue | Three commercial invoices more than 30 days late | $14,100 |
| Stale pricing | $89 service fee unchanged since Dec 2024 while costs rose | judgment call |
| Price increase | TrackFleet GPS went from $180 to $216 a month | $432/yr |
| Duplicate tools | Paying for DispatchPro and JobFlow | $948/yr |

"To collect" is the $14,100 in late invoices plus the $4,089.08 supplier credit.

Planted noise that must not be flagged: Summit Pipe raised PEX 6% but sent a new quote first, the phone bill moves a little each month, and some invoices are unpaid but not late yet.

## Tests

```sh
cargo test
```

They check that every planted leak is found and nothing else is, that the dollar figures match the table above, that owed and yearly money never mix, that bad Claude drafts fall back to the template, that keys in the full-screen view do the right thing on each screen, and that output piped to a file or run with `NO_COLOR` has no color codes. No test calls the network.

## What's not real

No real bank, processor or accounting connection. "Connect processor" switches on the sample processor statements already in the folder. Nothing is ever sent.

## Layout

```
src/data.rs     load the CSVs
src/detect.rs   the rules, plus tests
src/model.rs    what a leak is, and the totals
src/verify.rs   checks Claude's drafts against the records
src/draft.rs    template or Claude drafts
src/actions.rs  approve, dismiss, connect, reset (shared by every screen)
src/state.rs    approvals, dismissals and the log, kept in data/<biz>/.leaks/
src/ui.rs       terminal output
src/tui/        leaks ui
src/demo.rs     leaks demo
src/main.rs     commands and help text
tests/          runs the built binary
```
