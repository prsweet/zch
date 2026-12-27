# Changelog

## Unreleased

- Each folder keeps its own cases. Files with the same name in different folders no longer share cases or a URL, so a submission cannot go to the wrong problem.
- Importing a problem again keeps the cases you added or edited. It opens the file and loads what you saved, whichever link you opened the problem from (`/problem/h`, `/problem/H`, the problemset).
- When two contests have a problem with the same name, the second file is named after its contest instead of a random code.
- `o` goes back to the original samples, after asking.
- A problem you already have in another folder starts from its original samples when you open its file.
- `zch sync [folder]` finds your cases again after a folder was moved or renamed, and converts cases saved by older versions.
- `zch send` for the file that is already open keeps unsaved edits and the verdicts on screen, and `zch send r` runs what is on screen.
- Every test case has three small icons after its number: run, edit and delete. Each acts on that case alone, and `r`, `e` and `x` work as before.
- A single case can run on its own; the others keep their verdict, output and time. The submit dialog counts it only while the source is the one of the last full run, and it no longer says that all cases passed when one has no verdict.
- The bottom is a single row, the console: the mode, the message, and icons for run all, submit, add and help on the right. Resting the pointer on an icon shows its name and key. During a run the first one is stop. What has no icon is in the help, also during a run or an interactive session.
- The submissions extend the bottom bar upwards: a title bar with their count, and the list on a ground of its own. Without any, there is nothing above the console. The names of finished submissions are quieter.
- Two layouts: full (the default) keeps the app bar and folder path on their own rows, and compact is switched on with `compact` in the config sheet (`c`), previewed live. Everything below the header is the same in both.
- In compact layout, the header is one line: the folder next to `zch`, and the problem on the right. The version stays in the full header and on the `n` sheet.
- Rest the pointer on the folder or the problem name in the header to see it in full, and click to copy it.
- Dialogs rise from the bottom bar over the full width, so the header and, for the short ones, your cases stay in view.
- Dialogs work with the mouse alone: buttons to answer a question, arrows and fields in the config, `×` to remove a flag. The keys are in the help (`Ctrl-H`), whose lines can be clicked.
- Buttons in words look and fill like the icons: bold in their own colour, with no brackets and no key on them. While the pointer is on one, the console shows its name and key.
- The header is one row shorter than in 3.2.0: the rule sits in the padding row under the folder, giving the cases one more row (compact drops two more).
- The line above the cases touches the header, with no gap between.
- If the config can't be saved, the previewed theme and layout go back to the saved ones.
- In the directory console (`d`), `ls` and `Tab` open what they find as a list over the cases: click a folder to put its path in the command line. Messages go to the bottom console, and a command that failed stays to be corrected.
- The directory console takes `cd ~`, `ls [-a] [folder]`, and names with spaces in quotes or with `\ `, in `rm` too. `rm` also refuses the folders above your home folder.
- Dialogs use only their own colour, the one of the mode in the console.
- Below the cases there is one blank row, the same as above them. The smallest window is `48 × 21` in the full layout and `48 × 19` in compact.
- Codeforces submissions only follow the tab zch opened, catch post-submit errors, CAPTCHAs and shared-problem rows, and stop with the tab left open if no submission appears within about 40 seconds.

## 3.2.0

- A "what's new" sheet: press `n` to read the changelog, scrolling with the arrow keys, `PgUp`/`PgDn` or the wheel. It also opens once the first time you run a new version, and never on a fresh install.
- The config sheet (`c`) has an `editor` field for the command that opens new problems, with a line showing the arguments zch adds.

## 3.1.1

- New problems open with the `zed` command on your `PATH`, and a failure now says so in the console instead of passing silently.
- An `editor` setting in the config names the command that opens new problems (default `zed`). zch picks the arguments, so the setting is the program only.

## 3.1.0

- `mkdir <path>` in the directory console (`d`), with parents created as needed and `Tab` completion.
- `rm [-r] [-f] <path>…` in the directory console: folders ask on a sheet first, and the current folder's parents and your home folder are refused.
- The directory console colours the command word as you type: the theme's colour for a known command, its red when not.
- Help is `Ctrl-H` only; the undocumented `F1` alias is gone.
- Shorter package description, so the Homebrew formula passes `brew style`.
- A demo GIF at the top of the README.

## 3.0.0

A redesign of the whole interface, and a faster, sturdier core.

### Interface

- Four themes, up from two — prsweet (default), catppuccin, obsidian and daylight, the first light theme — switched live from the config sheet. Every text colour is checked for legible contrast.
- Test cases show input, expected and got in their own padded boxes, the verdict centred in the header and the got box framed in the verdict's colour. Accepted cases fold away; `+` / `-` folds any case.
- Double-click now opens anything that was cut short, not just case boxes: errors, messages, submissions and file listings too. Text that fits opens nothing.
- A big braille ZCH on the empty screen, with a continuous shimmer.
- Dialogs open as a sheet with a bar across the top instead of a full border.
- `Ctrl-H` shows the keys for the current mode; `m` opens the message history.

### Running and checking

- Judge-style checkers: tokens (default), lines, case-insensitive, floating-point and custom testlib-style checkers, globally or per problem.
- Live sessions for interactive problems, on a real pseudo-terminal.
- Peak memory for every case, and a time-limit multiplier for slower machines.
- The expanded output viewer draws only the rows on screen, so scrolling a long output stays smooth.

### Submitting

- A Codeforces 403 or 429 page is reported as *blocked* instead of polling forever.

### Project

- MIT licensed.
- Documentation split into a short README and pages under `docs/`.
