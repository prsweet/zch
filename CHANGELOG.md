# Changelog

## Unreleased

- A compact layout for small splits: turn on `compact` in the config sheet (`c`). It drops the blank rows, so a small case takes 6 rows instead of 11 and folded cases stack.
- If the config can't be saved, the previewed theme goes back to the saved one.
- The directory console (`d`) leaves a blank row between the command line and its output.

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
