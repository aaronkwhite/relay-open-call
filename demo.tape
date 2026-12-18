# Records `leaks demo` for the README at 100 by 30, and saves a still of each beat to runs/demo/.
# Run from the repo root:  vhs demo.tape
#
# The GIF plays at --pace 0.6, faster than the narration pace (1.0), so the README loop
# stays short. Every beat starts on a cleared screen, so each still is taken once the
# beat's last line is on screen, after its caption.

Output assets/demo.gif

Require cargo

Set Shell zsh
Set FontSize 14
Set Width 970
Set Height 535
Set Padding 20
Set Theme "Catppuccin Mocha"
Set TypingSpeed 60ms
Set WaitTimeout 60s

# Drafts in this recording use the template, never the API.
Hide
Type "unset ANTHROPIC_API_KEY; cargo build --release --quiet && export PATH=$PWD/target/release:$PATH && clear"
Enter
Wait@180s
Show

Sleep 800ms
Type "leaks demo --pace 0.6"
Sleep 600ms
Enter

Wait+Screen /1 of 10 · Meet Ridgeline/
Wait+Screen /Every command: leaks --help/
Sleep 400ms
Screenshot runs/demo/01-welcome.png

Wait+Screen /2 of 10 · Monday email/
Wait+Screen /Nothing is sent until you approve it/
Sleep 400ms
Screenshot runs/demo/02-email.png

Wait+Screen /3 of 10 · Why Metro\?/
Wait+Screen /difference is arithmetic/
Sleep 400ms
Screenshot runs/demo/03-why.png

Wait+Screen /4 of 10 · Show me/
Wait+Screen /All 736 lines/
Sleep 400ms
Screenshot runs/demo/04-proof.png

Wait+Screen /5 of 10 · Fix it/
Wait+Screen /Nothing is sent until you approve it/
Sleep 400ms
Screenshot runs/demo/05-draft.png

Wait+Screen /Approve it, and the overdue/
Wait+Screen /Approved is not recovered/
Sleep 400ms
Screenshot runs/demo/06-approve.png

Wait+Screen /6 of 10 · Not sure/
Wait+Screen /by month, from processor/
Sleep 400ms
Screenshot runs/demo/07-connect.png

Wait+Screen /7 of 10 · That's wrong/
Wait+Screen /Inspect one:/
Sleep 400ms
Screenshot runs/demo/08-dismiss.png

Wait+Screen /8 of 10 · Midweek alert/
Wait+Screen /Held B-1802/
Sleep 400ms
Screenshot runs/demo/09-alert.png

Wait+Screen /9 of 10 · Next Monday/
Wait+Screen /In progress: \$7,900/
Sleep 400ms
Screenshot runs/demo/10-recovered.png

Wait+Screen /leads with what came back/
Wait+Screen /Nothing is sent until you approve it/
Sleep 400ms
Screenshot runs/demo/11-email-week-two.png

Wait+Screen /10 of 10 · The record/
Wait+Screen /Demo data is fictional/
Sleep 400ms
Screenshot runs/demo/12-log.png

Sleep 3s
