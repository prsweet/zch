# The demo in the README. Record it with docs/demo.sh, which prepares the
# temporary home this needs; `vhs docs/demo.tape` alone does not work.
Output docs/demo.gif

Set Shell bash
Set Width 1280
Set Height 760
Set Padding 0
Set FontFamily "Liga SFMono Nerd Font"
Set FontSize 16
Set LineHeight 1.0
Set Framerate 20
Set CursorBlink false
Set TypingSpeed 0
Set Theme { "background": "#000000", "foreground": "#ffffff", "cursor": "#000000" }

Hide
Type "${DEMO:?run docs/demo.sh}/play"
Enter
Wait+Screen /listening on/
Show

# A problem arrives by itself
Wait+Screen /Advantage/
Sleep 2.5s

# One wrong answer
Type "r"
Wait+Screen /wrong answer/
Sleep 1.5s
Screenshot docs/sample.png
Sleep 3s

# The fixed source passes all three
Type "r"
Wait+Screen /all 3 passed/
Sleep 3s

# The submit dialog, closed again: never press Enter here
Type "s"
Sleep 3s
Escape
Sleep 1.5s

# Config: through the four themes and back to the first
Type "c"
Sleep 1.5s
Tab
Sleep 300ms
Tab
Sleep 1s
Right
Sleep 1.5s
Right
Sleep 1.5s
Right
Sleep 1.5s
Right
Sleep 1.5s
Escape
Sleep 1.5s

Hide
Type "q"
Sleep 500ms
