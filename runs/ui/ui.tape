# Walks through `leaks ui` at 100 by 30 and saves a screenshot after each step.
# Run from the repo root after `cargo build --release`:  vhs runs/ui/ui.tape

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
Type "unset ANTHROPIC_API_KEY; clear"
Enter
Show

Type "LEAKS_FAST=1 ./target/release/leaks reset; ./target/release/leaks ui"
Enter
Sleep 1s
Screenshot runs/ui/01-main.png

Type "d"
Sleep 600ms
Screenshot runs/ui/12-overdue-draft.png
Escape
Sleep 300ms

Down
Sleep 400ms
Screenshot runs/ui/02-metro-supply.png

Enter
Down 14
Sleep 400ms
Screenshot runs/ui/03-detail-scrolled.png

Escape
Type "d"
Sleep 600ms
Screenshot runs/ui/04-draft.png

Type "a"
Sleep 400ms
Screenshot runs/ui/05-approve-confirm.png

Type "y"
Sleep 400ms
Screenshot runs/ui/06-approved.png

Down 3
Sleep 400ms
Screenshot runs/ui/07-card-rate.png

Type "c"
Sleep 400ms
Screenshot runs/ui/08-connected.png

Down 3
Type "x"
Type "We use both. JobFlow runs the office."
Sleep 400ms
Screenshot runs/ui/09-dismiss-reason.png

Enter
Sleep 400ms
Screenshot runs/ui/10-dismissed.png

Type "b"
Sleep 400ms
Screenshot runs/ui/11-brief.png

Escape
Type "q"
Sleep 300ms

Hide
Type "LEAKS_FAST=1 ./target/release/leaks reset"
Enter
Sleep 300ms
