# Demo spec

This is the source of truth for what the demo shows. Everything runs in the terminal, and it has to look like a finished product. If this file and the PRD disagree, this file wins on look and flow, and the PRD wins on rules.

## Jobs to be done

The core job: when I'm out running jobs all week, I want to know where money is slipping without digging through statements, so I keep more of what I earn.

| # | When I... | I want to... | So I can... | Surface | Command |
|---|---|---|---|---|---|
| 1 | open my email Monday morning | see what's leaking in under a minute | decide what's worth my time this week | Weekly email | `leeks email` |
| 2 | am about to lose money I can still stop | hear about it before it's gone | act in time | Alert | `leeks alert` |
| 3 | see a number that surprises me | see exactly why, with the records behind it | trust it before I act | Leak detail | `leeks show` |
| 4 | believe the finding | have the fix written for me, in my words | fix it in one tap | Drafted fix | `leeks draft`, `leeks approve` |
| 5 | think a finding is wrong | say so in one tap and give a reason | stop hearing about it | Dismiss | `leeks dismiss` |
| 6 | see a finding it isn't sure about | know what would make it sure | decide if it's worth connecting more | Connect | `leeks connect processor` |
| 7 | have approved a few fixes | see what they brought back | know it's worth keeping | Recovered so far | `leeks next-week`, `leeks email` |
| 8 | am deciding how much to trust it | see everything it has done | give it more room, or less | Activity log | `leeks log` |

## Weekly email

Draw it as a rounded card about 64 columns wide, like a phone: an inbox header, a bold subject, and pill buttons in reverse video.

Rules:
- Three leaks at most. Confirmed leaks go first, then the rest by dollars.
- Money owed and yearly amounts never get added together. "To collect" includes credits owed back, like Metro's $3,996. Money owed and credits show to the dollar; yearly estimates round to $10.
- Each leak gets one sentence, its amount, how sure we are, and one button.
- Anything past three becomes one line.
- The footer says what data was read and that nothing goes out without approval.

```
From:    Profit check <check@yourbank.com>
Subject: $18,096 to collect, $6,780 a year to stop

Hi Dan,

Three things this week.

1. Three customers owe you $14,100
   Greenleaf, Sterling Gym and Delmont Dental. The oldest is 75 days late.
   Confirmed                                     [ Send reminders ]

2. Metro Supply is billing above its quote
   11% over quote Q-2026-031 since April, on 181 jobs. $3,996 so far.
   Confirmed                                     [ Ask for a credit ]

3. TrackFleet GPS went up $36 a month
   $180 to $216 in July. $432 a year.
   Confirmed                                     [ Review ]

3 more worth a look, about $12,000 a year.         [ See all ]

Recovered so far: $0. This is your first check.

Read from your account: transactions, bills, invoices, quotes.
Nothing is sent until you approve it.
```

In week two, the subject changes and the recovered total leads the card, right under the greeting (see beat 9).

## Alert

An alert goes out only when all three are true:
1. The finding is confirmed.
2. There's a deadline within 7 days, like a bill due or a payment about to go out.
3. Acting now saves money that waiting would lose.

The demo case is a Metro Supply bill dated the as-of Monday (Nov 30) that's still above the quote and set to pay Friday. The generator has to add it (see data changes). Use whatever the real overcharge on that bill comes out to. The mockup's $212 is only a placeholder.

```
Profit check                                   now
Metro Supply bill B-1802 is $212 over quote.
It's set to pay Friday.

[ Hold and ask for credit ]   [ Pay it ]   [ Why? ]
```

In `leeks ui`, the alert slides in over the screen from the top right. `leeks alert` on its own draws it as a lock-screen-style card.

## Leak detail: three layers

| Layer | Answers | Shows |
|---|---|---|
| 1. What | What's wrong and what's it worth? | One sentence, the amount, the confidence |
| 2. Why | How do you know? | How it was found in 3 or 4 steps, the math, why we're sure or not, and a chart |
| 3. Proof | Show me the records. | Every line behind the number (`leeks show 2 --all`) |

A confirmed leak ends with "Why we're sure." A worth-a-look leak ends with what we can't see and what would confirm it.

Charts:
- Supplier creep: a braille line of the billed unit price over 12 months, with a dashed line at the quoted price and the April jump marked.
- Card rate: a sparkline of the monthly effective rate stepping from 2.6% to 3.1% in June.

## Actions

| Action | What happens |
|---|---|
| Approve | The draft goes out from the owner's own email (simulated). The leak moves to "Waiting on <vendor>" |
| Dismiss | The leak is hidden and the reason is logged |
| Connect | The leak upgrades to Confirmed or drops out, in place |
| Edit | Out of scope for the CLI |

### Approved is not recovered

Keep three numbers apart, everywhere:
- **Recovered so far:** money actually back. A credit on a bill, an overdue invoice paid.
- **Stopped:** recurring costs cut, shown as a yearly figure. Counts once the charge stops showing up in transactions.
- **In progress:** fixes approved and waiting on someone else.

Approving counts toward In progress only. Money moves to Recovered or Stopped only when the records show it.

## The demo, beat by beat

About 3 minutes. `leeks demo` plays the story by itself in the full-screen view, with a caption bar under `--captions`. `leeks demo --cli` plays these beats as a plain walkthrough with a caption before each.

| Beat | Time | Story | On screen | Command |
|---|---|---|---|---|
| 1. Meet Ridgeline | 0:00 | Context | Six-person plumbing shop, $990K a year | `leeks` |
| 2. Monday email | 0:15 | 1 | The email card | `leeks email` |
| 3. Why Metro? | 0:35 | 3 | Leak detail with the price chart | `leeks show 2` |
| 4. Show me | 1:05 | 3 | All 724 lines, and Summit skipped because it re-quoted | `leeks show 2 --all` |
| 5. Fix it | 1:15 | 4 | Claude's draft streams in, the numbers get checked, approve | `leeks draft 2`, `leeks approve 2` |
| 6. Not sure | 1:40 | 6 | Card rate flips from Worth a look to Confirmed | `leeks connect processor` |
| 7. That's wrong | 1:55 | 5 | Dismiss the duplicate tools: "we use both on purpose" | `leeks dismiss 6 --reason` |
| 8. Midweek alert | 2:05 | 2 | The Metro bill alert, then hold | `leeks alert` |
| 9. Next Monday | 2:20 | 7 | Greenleaf paid $6,200, Metro credited $3,996. Recovered so far counts up to $10,196 | `leeks next-week`, `leeks email` |
| 10. The record | 2:45 | 8 | Timeline of every action with its reason | `leeks log` |

## Visual system

- **Color:** three colors, each with one meaning. Green means confirmed or money back, amber means worth a look, and dim gray is secondary. Uses true color, and still reads fine with `NO_COLOR`.
- **Type:** box drawing, block characters and braille only, with no Nerd Font icons.
- **Size:** designed for 100 by 30. Recorded with VHS at a fixed theme, font and padding.
- **Money:** right-aligned. Owed and yearly amounts never share a column.
- **Motion:** only where it carries information. Every animation respects `LEAKS_FAST=1` and skips when output isn't a terminal.

Signature moments:

| Moment | What the viewer sees |
|---|---|
| Scan | Data sources tick in with row counts, then the leaks drop into a ranked list |
| Email | Phone-width card, bold subject, pill buttons |
| Price chart | Braille price line crossing the dashed quote line in April |
| Draft | Claude's draft streams in live. Then each number turns green with a check mark once it matches the records |
| Connect | Badge flips from Worth a look to Confirmed in place |
| Alert | Notification card slides in from the top right |
| Next Monday | "Recovered so far" counts up from $0 to $10,196 in large block digits |
| Log | Vertical timeline, a reason under each action |

Crates: `ratatui` and `crossterm` for the ui, the alert and the email card. `tui-big-text` for the recovered total. ratatui's `Chart` and `Sparkline` for the charts. Drafts stream through the Messages API. Without a key, the template types itself out so the beat still works.

## Data changes

- Add an `owner` column to `business.csv`. Use "Dan" (already in the code).
- Extend `scripts/generate_data.py` so a second week can be applied, either as a `next_week/` overlay or as rows dated Dec 1 to Dec 7. It needs:
  - a Metro Supply bill (B-1802) dated the as-of Monday, still above the quote, with a payment scheduled for Friday of that week, for the alert
  - Greenleaf Apartments paying its $6,200 invoice
  - a $3,996 credit from Metro Supply on a later bill or as a deposit
- `leeks next-week` applies the overlay and moves `as_of` forward 7 days. `leeks reset` puts it back.
- Keep the original 9 tests passing against week one. Add tests for week two.
