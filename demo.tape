# Records `leaks demo` for the README at 100 by 30, and saves stills to runs/demo/.
# Run from the repo root:  vhs demo.tape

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
Type "leaks demo"
Sleep 600ms
Enter

# Each still is taken as the next caption appears, so it shows the end of the step before it.
Wait+Screen /The weekly brief:/
Screenshot runs/demo/01-scan.png
Wait+Screen /Open one\./
Screenshot runs/demo/02-brief.png
Wait+Screen /Ignored vendors/
Screenshot runs/demo/03-show-top.png
Wait+Screen /Draft the fix\./
Screenshot runs/demo/04-show-end.png
Wait+Screen /Approve it\./
Screenshot runs/demo/05-draft.png
Wait+Screen /Connect the card/
Screenshot runs/demo/06-approve.png
Wait+Screen /scheduling tools on purpose/
Screenshot runs/demo/07-connect.png
Wait+Screen /The brief again/
Screenshot runs/demo/08-dismiss.png
Wait+Screen /Demo data is fictional/
Screenshot runs/demo/09-final.png

Sleep 7s
