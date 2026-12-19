[![Watch the Profit Leaks demo video (2:21, narrated)](assets/demo-video.jpg)](https://youtu.be/DMGUj_6Lbuw)

# leeks

**[Watch the demo video](https://youtu.be/DMGUj_6Lbuw)** (2:21, narrated).

A tiny weekly profit check for small businesses. It reads the records a business already has and finds where money is quietly leaking out, shows the proof, and drafts the fix. The owner decides what gets sent.

It runs in the terminal on a year of sample records for Ridgeline Plumbing, a made-up six-person shop owned by Dan Ortiz (also made up). The email greets Dan, and the drafts sign off as Dan.

## Why

Most owners know roughly what they earn. They don't know what they're losing. It slips out in ways that never show up as a line on a statement: customers paying late, a supplier billing above the price they quoted, card fees creeping up, a service fee that hasn't moved in two years while costs have.

The AI tools built to help them still need setup owners have no time for. The platforms that already move a business's money, like its bank or accounting software, already see supplier bills, customer invoices, card spending and processor deposits. So this starts from the records that are already there and brings the owner three things worth fixing, with the math.

I built it for Relay's open call: "What problem might a small business owner face, and how would you solve it?" I used AI throughout for research, analysis and building. The framing and decisions are mine.

## Try it

You need Rust (https://rustup.rs).

```sh
cargo run --release -- demo
```

That plays Dan's week in the full-screen view, about 3 minutes, with every key press shown at the bottom left. It's the real app running itself. Every number on screen comes from the records. The data is clean again after. `--pace 0.5` runs it twice as fast, `--pace 2` gives you twice as long on each step, `--captions` adds a line of story at the bottom, and `--cli` plays a plain step-by-step version instead. The video above is this demo, edited and narrated.

If `ANTHROPIC_API_KEY` is set, the drafts make paid Claude calls. Without it, they come from templates.

### Dan's week

1. **The shop.** Ridgeline Plumbing: six people, about $990K a year. Dan knows what he earns, not what he's losing.
2. **Monday 7:02 AM.** The email: $18,096 to collect, $6,780 a year to stop, and the three things worth his time.
3. **Why Metro?** Metro's copper pipe price jumps above the quote in April. Below that sit the bill lines behind the number, and the supplier that was left alone because it re-quoted first.
4. **Fix it.** The reminders and the note to Metro, each figure checked against the records as it's written, then approved. Sending is simulated. In progress climbs to $18,096.
5. **Not sure, and that's wrong.** The card rate is a guess from deposits until the processor's statements confirm it, and Dan dismisses the two scheduling tools with a reason.
6. **Wednesday 2:15 PM.** A Metro bill $202 over quote is set to pay Friday. The alert slides in and Dan holds it.
7. **Next Monday.** Greenleaf pays, Metro credits $3,996, and recovered counts up to $10,196.
8. **The record.** Every action on a timeline, with Dan's reasons.

### Install it

It installs locally, for your user only:

```sh
cargo install --path .
```

That puts `leeks` in `~/.cargo/bin`, which rustup already adds to your PATH. It's `leeks` with two e's, because macOS already has a `leaks` command (Apple's memory checker).

It reads the sample records from this folder, so keep the folder where it is, or point it at other records with `--data <folder>`.

### Remove it

```sh
cargo uninstall leeks
```

Anything you did in the demo or the app is saved in `data/ridgeline/.leaks/`, inside this folder. `leeks reset` clears it, and deleting the folder removes the rest.

### Poke around

```sh
leeks        # what it does and the commands to try
leeks ui
```

| Key | Does |
|---|---|
| `↑` `↓` | move between leaks |
| `enter` | open the details |
| `d` | draft the fix |
| `a` | approve it (asks first) |
| `x` | dismiss it, with a reason |
| `c` | connect the card processor |
| `e` | the Monday email |
| `b` | the weekly brief |
| `l` | the log |
| `n` | jump to next week |
| `h` `p` `w` | answer the bill alert: hold it, pay it, or see why |
| `q` | quit |

Or one command at a time:

```sh
leeks email                    # the Monday email
leeks scan                     # everything found, ranked
leeks brief                    # this week's top three
leeks show supplier-creep      # one leak: how it was found, the records, the math
leeks show supplier-creep --all  # every record behind the number
leeks draft supplier-creep     # the drafted fix, checked against the records
leeks approve supplier-creep   # the owner says yes (sending is simulated)
leeks connect processor        # adds processor statements, card rate becomes confirmed
leeks dismiss duplicate-scheduling --reason "We use both on purpose."
leeks alert                    # a bill about to pay too much, if there is one
leeks alert --hold             # hold it (also --pay, --why)
leeks next-week                # a week later: payments and credits arrive
leeks log                      # everything that happened, on a timeline
leeks reset                    # back to week one, a clean slate
leeks scan --json              # the same findings, machine readable
```

`show`, `draft`, `approve` and `dismiss` take an id like `supplier-creep` or a rank number from the last scan. Ids don't shift when the ranking changes, so scripts should use them.

## How it finds leaks

Plain rules, not a model. Every finding comes from comparing two things in the records, and the exact rows behind it are shown.

| Leak | What it compares | When it says "confirmed" |
|---|---|---|
| Supplier price creep | billed unit price against the quoted price, per item, while the quote is still good | when a matching quote exists |
| Card rate creep | fees against gross card sales, month over month | once the processor is connected; before that, "worth a look" from deposits alone |
| Overdue invoices | due date against the records' as-of date, per customer | always |
| Stale pricing | change in the service fee against change in costs over the same stretch | never, it's a judgment call, so it ranks below the confirmed ones |
| Subscription price rises | same merchant, same cadence, higher amount | always |
| Duplicate tools | two active tools in the same category | never, the owner may want both |

Confirmed findings rank above judgment calls. The email shows the top three open ones.

Money owed back ("to collect") and money lost every year ("a year to stop") are never added together. Money owed shows to the dollar. Yearly figures are estimates, so they round to $10.

## Approved isn't recovered

Approving a fix doesn't count as money back. Three numbers stay apart:

- **Recovered so far:** money that actually came back, as the records show it. A late invoice paid, a credit from a supplier.
- **In progress:** fixes approved and waiting on someone else.
- **Stopped:** recurring costs cut, once the charge stops showing up.

So in week one, approving the reminders and the Metro note puts $18,096 in progress and nothing in recovered. After `leeks next-week`, Greenleaf has paid $6,200 and Metro has credited $3,996, so recovered is $10,196 and $7,900 is still in progress.

## Rules it follows

- **Show the work.** Every finding comes with the logic, the records and the math, and a chart where one helps.
- **Say how sure it is, and why.** "Confirmed" or "worth a look", with the reason and what would confirm it.
- **Never act alone.** Nothing goes out and no money moves until the owner approves. In this prototype, sending is simulated.
- **Dismissing is as easy as approving,** and the reason is kept.
- **Ask for more data only when there's a dollar reason.** The card rate finding names the one connection that would confirm it, and what it's worth.
- **Interrupt only when it's worth it.** The alert fires only for a confirmed leak, a payment due within a week, and money that waiting would lose.
- **Everything is on record.** `leeks log` shows every approval, dismissal, connection and alert answer.

## Where Claude comes in

Claude only writes the drafts, like the note to a supplier or a payment reminder. It never decides whether a leak exists.

The draft streams onto the screen as Claude writes it. Then each dollar amount (written with a $), percentage, specific date and quote or invoice number in it is checked against the records, one at a time, and turns green when it matches. It also has to be 120 words or fewer, with no em or en dashes, and Claude can't stop partway or refuse. If anything fails, the owner gets the template with a one-line note saying why. A draft cut off partway is wiped first.

With no key set, the template appears word by word and nothing goes over the network. To use Claude (a paid API call per draft):

```sh
export ANTHROPIC_API_KEY=...
leeks draft supplier-creep
```

The key is read from the environment only. It's never written to disk or printed, and `.env` files are git-ignored. `LEAKS_MODEL` picks the model.

## The sample business

`data/ridgeline` holds 12 months of records: about $990K in revenue, 1,418 jobs, 1,585 bank transactions and 1,718 supplier bill lines. `scheduled.csv` holds bills waiting to pay, and `week2/` holds the next week's transactions. `scripts/generate_data.py` builds all of it from a fixed seed. Every name in it, suppliers included, is invented.

Planted leaks, and the figures the tests check against:

| Leak | What happened | Figure |
|---|---|---|
| Supplier creep | Metro Supply billed 11% over quote Q-2026-031 while the quote was still good | $3,996.44 over 724 lines, 181 jobs |
| Card rate | Processor rate went from 2.6% to 3.1% in June | $3,288.43/yr at current volume |
| Overdue | Three commercial invoices more than 30 days late | $14,100 |
| Stale pricing | $89 service fee unchanged since Dec 2024 while costs rose | judgment call |
| Price increase | TrackFleet GPS went from $180 to $216 a month | $432/yr |
| Duplicate tools | Paying for DispatchPro and JobFlow | $948/yr |
| The alert | Metro bill B-1802, set to pay Friday Dec 4 | $202.00 over quote |

On screen the yearly ones show as $3,290, $430 and $950. "To collect" in week one is $18,096: the $14,100 in late invoices plus the $3,996 supplier credit.

`week2/` adds Greenleaf Apartments paying its $6,200 invoice and a $3,996.44 credit from Metro Supply.

Planted noise that must not be flagged: Summit Pipe raised PEX 6% but sent a new quote first, the phone bill moves a little each month, and some invoices are unpaid but not late yet.

## Tests

```sh
cargo test
```

They check that every planted leak is found and nothing else is, and that the figures match the table above. They also cover:

- owed and yearly money never mixing, and every headline adding up to the lines under it, in both weeks
- recovered counting only money that came back on approved fixes
- the alert firing only for a bill over quote that's due within a week, and not once it's answered or dismissed
- partial, refused or wrong Claude drafts falling back to the template, using sample streams
- the full-screen view's keys on each screen, and no crashes in tiny or oversized windows
- every demo screen fitting in 100 by 30
- output piped to a file, or run with `NO_COLOR`, having no color codes

No test calls the network.

## What's not real

No real bank, processor or accounting connection. "Connect processor" switches on the sample processor statements already in the folder. "Next week" swaps in a second week of sample records. Nothing is ever sent.

## Layout

```
src/data.rs     load the CSVs, week one or two
src/detect.rs   the rules, plus tests
src/model.rs    what a leak is, and the totals
src/ledger.rs   recovered, in progress and stopped, from the records
src/verify.rs   checks Claude's drafts against the records
src/draft.rs    template or streamed Claude drafts
src/actions.rs  approve, dismiss, connect, alerts, next week, reset
src/state.rs    what the owner did and the log, kept in data/<biz>/.leaks/
src/cards.rs    the email and the alert
src/chart.rs    the price chart and the rate bars
src/ui.rs       terminal output
src/tui/        leeks ui, and story.rs: leeks demo, the app playing Dan's week
src/demo.rs     leeks demo --cli, the plain walkthrough
src/main.rs     commands and help text
tests/          runs the built binary
```
