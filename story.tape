# Records `leeks demo` for the README at 100 by 30, and saves stills of each step to runs/demo/.
# Run from the repo root:  vhs story.tape
#
# The GIF plays with captions at --pace 0.7, a little quicker than the narration pace (1.0),
# so the README loop stays short. It works on a copy of the sample records, so the real
# ones are never touched. Each still is taken once its step has finished drawing.

Output assets/demo.gif

Require cargo

Set Shell zsh
Set FontSize 14
Set Width 970
Set Height 535
Set Padding 20
Set Theme "Catppuccin Mocha"
Set Framerate 24
Set TypingSpeed 40ms
Set WaitTimeout 60s

# Drafts in this recording use the template, never the API.
Hide
Type "unset ANTHROPIC_API_KEY; cargo build --release --quiet && export PATH=$PWD/target/release:$PATH; export LEAKS_DATA=$(mktemp -d)/ridgeline; cp -R data/ridgeline $LEAKS_DATA; clear"
Enter
Wait@180s
Type "leeks demo --captions --pace 0.7"
Enter
Wait+Screen /PROFIT LEAKS/
Show

# 0. Cold open.
Wait+Screen /Dan knows what he earns/
Sleep 700ms
Screenshot runs/demo/01-cold-open.png

# 1. Monday's email.
Wait+Screen /Subject: \$18,189 to collect/
Sleep 1500ms
Screenshot runs/demo/02-monday-email.png

# 2. Why Metro: the chart, how it was found, the bill lines.
Wait+Screen /Why Metro\?/
Wait+Screen /quote expired Apr 1/
Sleep 2s
Screenshot runs/demo/03-metro-chart.png
Wait+Screen /isn't flagged/
Sleep 2500ms
Screenshot runs/demo/04-how-it-was-found.png
Wait+Screen /730 more lines/
Sleep 1500ms
Screenshot runs/demo/05-bill-lines.png

# 3. The drafts type themselves out, then Dan approves.
Wait+Screen /Friendly reminder: invoice past due/
Sleep 500ms
Screenshot runs/demo/06-draft-typing.png
Wait+Screen /Waiting on customers/
Sleep 800ms
Screenshot runs/demo/07-reminders-sent.png
Wait+Screen /Pricing on quote Q-2026-031/
Wait+Screen /✓ \$4,089/
Sleep 800ms
Screenshot runs/demo/08-metro-draft-checked.png
Wait+Screen /In progress: \$18,189/
Sleep 1500ms
Screenshot runs/demo/09-in-progress.png

# 4. Not sure, then wrong.
Wait+Screen /Processor connected/
Sleep 1500ms
Screenshot runs/demo/10-connected.png
Wait+Screen /We use both on purpose\./
Sleep 300ms
Screenshot runs/demo/11-dismiss-reason.png

# 5. Midweek: the alert slides in, Dan holds the bill.
Wait+Screen /Wednesday/
Wait+Screen /Profit check/
Screenshot runs/demo/12-alert-sliding.png
Wait+Screen /Hold and ask for credit/
Sleep 1500ms
Screenshot runs/demo/13-alert.png
Wait+Screen /Held B-1802/
Sleep 800ms
Screenshot runs/demo/14-held.png

# 6. Next Monday: the count-up, then the week-two email.
Wait+Screen /RECOVERED SO FAR/
Sleep 700ms
Screenshot runs/demo/15-count-up.png
Wait+Screen /Recovered so far: \$10,289 · In progress/
Sleep 1500ms
Screenshot runs/demo/16-recovered.png
Wait+Screen /\$10,289 back so far/
Sleep 1500ms
Screenshot runs/demo/17-week-two-email.png

# 7. The record, and the end card.
Wait+Screen /source connected\./
Sleep 1500ms
Screenshot runs/demo/18-log.png
Sleep 4500ms
Screenshot runs/demo/19-log-top.png
Wait+Screen /Demo data is fictional/
Sleep 1500ms
Screenshot runs/demo/20-end-card.png
# Stop while the end card is still up, so the loop ends on it.
Sleep 2s
Hide
Sleep 3s

# Without --captions, the default: no caption bar. One still of the email to show it.
Type "clear; leeks demo --pace 0.5"
Enter
Wait+Screen /Subject: \$18,189 to collect/
Sleep 1s
Screenshot runs/demo/21-no-captions.png
Type "q"
Sleep 500ms
Type "rm -rf $(dirname $LEAKS_DATA); unset LEAKS_DATA; clear"
Enter
Sleep 300ms
