# Walks through `leaks ui` at 100 by 30 and saves a screenshot after each step.
# Run from the repo root after `cargo build --release`:  vhs runs/ui/ui.tape
# It works on a copy of the sample records, so the real ones are never touched.

Output runs/ui/ui.gif

Set Shell zsh
Set FontSize 14
Set Width 970
Set Height 535
Set Padding 20
Set Theme "Catppuccin Mocha"
Set TypingSpeed 40ms

# Drafts in this walkthrough use the template, never the API.
Hide
Type "unset ANTHROPIC_API_KEY; export LEAKS_DATA=$(mktemp -d)/ridgeline; cp -R data/ridgeline $LEAKS_DATA; LEAKS_FAST=1 ./target/release/leaks reset >/dev/null; clear"
Enter
Sleep 500ms
Show

# The bill alert waits a moment, then slides in from the top right.
Type "./target/release/leaks ui"
Enter
Sleep 600ms
Screenshot runs/ui/01-alert-sliding.png
Sleep 1s
Screenshot runs/ui/02-alert.png

Type "h"
Sleep 400ms
Screenshot runs/ui/03-held.png

Type "d"
Sleep 600ms
Screenshot runs/ui/04-overdue-draft.png
Type "a"
Type "y"
Sleep 300ms

Down
Sleep 400ms
Screenshot runs/ui/05-metro-supply.png

Enter
Down 14
Sleep 400ms
Screenshot runs/ui/06-detail-scrolled.png

Escape
Type "d"
Sleep 600ms
Screenshot runs/ui/07-draft.png

Type "a"
Sleep 400ms
Screenshot runs/ui/08-approve-confirm.png

Type "y"
Sleep 400ms
Screenshot runs/ui/09-approved.png

Down 3
Sleep 400ms
Screenshot runs/ui/10-card-rate.png

Type "c"
Sleep 400ms
Screenshot runs/ui/11-connected.png

Down 3
Type "x"
Type "We use both. JobFlow runs the office."
Sleep 400ms
Screenshot runs/ui/12-dismiss-reason.png

Enter
Sleep 400ms
Screenshot runs/ui/13-dismissed.png

Type "b"
Sleep 400ms
Screenshot runs/ui/14-brief.png
Escape

Type "e"
Sleep 400ms
Screenshot runs/ui/15-email.png
Escape

Type "l"
Sleep 400ms
Screenshot runs/ui/16-log.png
Escape

Type "n"
Sleep 400ms
Screenshot runs/ui/17-next-week.png

Type "e"
Sleep 400ms
Screenshot runs/ui/18-email-week-two.png
Escape

Type "q"
Sleep 300ms

Hide
Type "rm -rf $(dirname $LEAKS_DATA); unset LEAKS_DATA"
Enter
Sleep 300ms
