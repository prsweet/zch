# Editor support

zch opens each new problem's file in an editor and expects two keys from that editor: run and submit. Zed and Suzuri work today; this file tracks what is left to support other editors.

## What works now

- **The `editor` setting** in `~/.zch/config.json` names the command that opens a new problem's file. It is a program on your `PATH`, or a path to one. The default is `zed`.
- **zch chooses the arguments**, so the setting is the program only. In `editor_command` (`src/core/mod.rs`), `zed` and `suzuri` get `-a`, which adds the file to the window that is already open. Any other program gets just the file.
- **A failure is shown.** If the program can not be run, the console says "cannot run `<program>`" instead of failing silently.
- **It is in the config sheet** (`c`) as the `editor` field, with a line under it showing the arguments zch adds.
- **The setting is read for every problem**, so a change applies to the next one without restarting zch.
- **Run and submit from the editor** use `zch send r <file>` and `zch send s <file>`, which talk to a running zch. In Zed they are tasks in `tasks.json`, bound to keys in `keymap.json` (see the README). Any editor that can run a command can do the same.

## What is left

1. **One table of editors.** `editor_command` knows two names. Grow it into a table: program name, the arguments that add a file to the open window, and the arguments that open at a line. Unknown programs keep getting just the file. Check each editor's real command line before adding it. Candidates: `code` (VS Code), `cursor`, `subl`, `hx`, and `nvim`/`vim` (a different model, since they run in a terminal).
2. **Run and submit keys for each editor.** Zed uses `tasks.json` and `keymap.json`. Every other editor needs the same two bindings in its own format. Write one short setup per editor under `docs/` and link them from the README (for example VS Code `tasks.json` and `keybindings.json`, a Sublime build system, Neovim mappings).
3. **A side pane for the dashboard.** In Zed one key opens zch in a terminal split beside the code. Find what each editor offers for a side terminal.
4. **A list of supported editors**, in the README or a `zch editors` command, so it does not live only in code.
