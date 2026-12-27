# Using zch

Back to the [README](../README.md).

## Keys

The icons at the right end of the bottom row are what you need most: run all, submit, add a case and help. Rest the pointer on one to see its name and key in place of the message. During a run the first is stop, which cancels it. What has no icon is a button in words there, such as `Esc to save` while editing, or the ones of an interactive session or of deleting. Those, and the buttons of a dialog, fill with their colour under the pointer and show their name and key in the same place; where there is no room for both, only the key. `Ctrl-H` or a click on the question mark lists all keys for the mode you are in; click a line there to do what it says.

| Key | Action |
| --- | --- |
| `r` | compile (cached when unchanged) and run every case, or start an interactive session when the problem has no samples |
| `a` | add a case |
| `e` | edit cases |
| `x` | choose a case and delete it |
| `o` | go back to the original samples; asks first |
| `s` | submit to Codeforces |
| `n` | what's new: the changelog, also shown once after an upgrade |
| `d` | directory console: `cd <path>`, `ls [-a] [folder]`, `pwd`, `mkdir <path>`, `rm [-r] [-f] <path>` |
| `c` | config: language, compile flags, theme, compact, editor |
| `m` | messages: everything the console said this session |
| `Esc` | cancel a running test |
| `Ctrl-H` | keys for the current mode |
| `q` | quit (asks first while a submission is still being judged) |

## Layouts

zch has two layouts; everything below the header is the same in both.

- **Full** (default) — the app bar (`zch`, the version and the problem) sits on one row, and the folder path sits on its own row below. Pressing `d` turns the folder row into the directory console. Needs at least `48 × 22`.
- **Compact** — a slim one-line header puts `zch`, the folder path and the problem on the same row (the version is on the `n` sheet). Parent folders give way first so the current folder stays visible, then the end of the problem name; only a folder name wider than half the row is cut. Pressing `d` takes over the header row. Needs at least `48 × 20`.

Turn **Compact** on or off in the config sheet (`c`); it previews live.

## Cases

Each case has a header with its number, the run, edit and delete icons, the verdict in the middle, and time and memory on the right. Below it sit three boxes: **input**, **expected** and **got**. The got box is framed in the verdict's colour, and for a wrong answer the characters that differ from the expected output are marked.

Accepted cases fold to their header; click `+` / `-` on a header to fold or unfold it by hand.

### One case at a time

The icons after a case's number act on that case alone: the play icon runs it, the pencil edits it and the trash can deletes it. They show in Normal mode, and fill with their colour under the pointer.

- **Run** compiles if the source changed and runs just that case, with what is on screen. The other cases keep their verdict, output and time. `r` still runs all of them.
- **Edit** starts in that case's input box; `e` starts at the first case.
- **Delete** asks about that case right away. `Esc` goes back to the cases.

The submit dialog says that all cases passed only when every one was judged against the source as it is now. While the source has not changed since the last full run, running one case updates that result; after a change, run all of them again.

### Editing

- `e` edits the existing cases and `a` adds a new one. `Tab` / `Shift+Tab` move between the input and expected boxes, and on to the next case while editing.
- `Esc` saves.
- Only the box being typed into scrolls. The others show their content and end a line that runs past the edge with `…`. Box heights follow the content, never the focus, so `Tab` does not make the layout jump.

### Deleting

`x` expands every case and marks the selected one in red. `Tab` / `Shift+Tab` choose the case, `Enter` opens a confirmation showing its input and expected output, and `Enter` again deletes it. `Backspace` goes back and `Esc` cancels.

The delete icon of a case goes straight to the confirmation, and leaves the other cases folded.

### Original samples

zch keeps the samples as they were received beside your own cases. `o` replaces your cases with those samples, after a sheet that says how many of each there are: `Enter` replaces, `Esc` keeps. The key is only offered when your cases differ from the samples.

For cases saved by an older version the originals are unknown. Import the problem again to fill them in; your cases stay.

### Where cases belong

Cases are saved per folder and file name, so two files named `A.cpp` in different folders are two problems.

- Importing a problem again opens its file and loads your saved cases. If the site's samples have changed, the console says so and your cases stay.
- Opening a file that has no cases yet uses the ones an older version saved under its name. If there are none, it looks for another folder with the same `// URL:` and starts from the original samples there.

## Submissions

Submissions show above the bottom row, with the newest at the top, under a title bar that says how many are still being judged. Without any, there is no title bar. Each has its problem and status, and a clock while it is being judged. At most four show at once, fewer in a low window; the wheel scrolls to older ones. A long name or status is cut: double-click to read all of it.

## Mouse

- **Rest the pointer** on the folder or the problem name in the header, or click it, to see it in full. Click the card to copy it; the folder is copied as a full path. zch does not need keyboard focus for this, as long as the terminal reports mouse movement to it.
- **Click an icon** of a case or in the bottom row, a button there or on a dialog, or a line in the help. It acts when you let go, so sliding off is a way out. Dialogs need nothing but the mouse: a question has its buttons at the bottom right, the others close at the top right, and in the config you click a field, an arrow, or the `×` of a flag to remove it. Every icon and button has a key that does the same; only removing a flag and running a single case need the mouse.
- **Double-click** anything shown cut short to read it whole: a case box whose content does not fit, a capped output, a config error, a console message, a submission or a file listing. Text that already fits opens nothing.
- In that viewer, scroll with the wheel, `↑` / `↓`, `←` / `→` and `PgUp` / `PgDn`, or drag either scrollbar. `Esc` closes it.
- **Drag** across text inside a panel to select it; releasing copies it to the clipboard.
- The **wheel** scrolls whatever is under the pointer, and every scrollbar can be dragged.

## Large output

- A result is cut to a 24 KB preview as soon as it arrives.
- A box shows at most 300 lines or 24,000 characters, ending with a note such as `… 812 more lines hidden`.
- The double-click viewer keeps the full output, with the full diff for a wrong answer, up to 10 MB or 20,000 lines.
- Anything larger is written to a temporary file and read page by page, with the diff recomputed for each page.
- A program is stopped once it writes 64 MB.

## Interactive problems

`r` on a problem with no saved cases starts the program live on a pseudo-terminal, so it behaves as it would in a real terminal and prompts appear immediately.

| Key | Action |
| --- | --- |
| `Enter` | start typing, then send the line |
| `Ctrl-D` | end of input |
| `Ctrl-C` | interrupt the program |
| `PgUp` / `PgDn` | scroll the transcript |
| `Esc` | stop typing; press again to stop the program and keep the transcript |
| `r` | restart |

The transcript keeps the last 2,000 lines (8 MB in total, 8 KB per line), and escape sequences are stripped so a program that prints colours cannot break the screen.

Only one run is active at a time. Editing, deleting or receiving a new problem cancels it and stops the whole process group.

## Directory console

`d` opens a one-line console for `cd <path>`, `ls [-a] [folder]`, `pwd`, `mkdir <path>` (which creates missing parents too, and stays in the current folder) and `rm [-r] [-f] <path>…`.

`rm` deletes for good; nothing goes to the Trash. Files go at once. A folder needs `-r`, and then a sheet shows what will go and how many items are inside: `Enter` removes, `Esc` keeps. `rm` refuses your home folder and any folder that holds the current one (`.`, `..`, `/`), and if any path is wrong it removes nothing; `-f` skips missing paths instead.

As you type, the command word takes the theme's colour when the console knows it and its red when it doesn't, like the fish shell. `Tab` completes and cycles through matches, and `↑` / `↓` recall earlier commands. Messages show in the bottom console, and a command that failed stays in the line so you can correct it. New problems are saved in the current directory.

`ls`, and `Tab` with several matches, open a list over the cases while you go on typing. Click a folder to put its path in the command line, then add to it, press `Tab` or press `Enter`; files can be clicked after `rm`. The wheel and `PgUp` / `PgDn` scroll a long list. `Esc` closes the list, and a second `Esc` the console.

Names with spaces work in quotes or with `\ `, as in a shell: `rm "My Folder"`, `cd My\ Folder`. `cd`, `ls` and `mkdir` also take them as they are (`cd My Folder`); to `rm`, words without quotes are separate paths. `~` is your home folder.

Problems in one folder whose names clean up to the same filename (`A. Sum` exists in every contest) are told apart by contest: the second one becomes `A__Sum__<contest>.cpp`. Importing the same problem again opens the file you have, whichever link you used. In different folders both keep the plain name.

## From Zed or a script

```bash
zch send r /path/to/Problem.cpp   # load the file and run it
zch send s /path/to/Problem.cpp   # load the file and open the submit confirmation
```

`zch send` talks to the running dashboard and prints the real result, or the reason it was refused.

If the file is already open in zch, `zch send` keeps what is on screen, unsaved edits included, and runs that. Sending `r` while it runs starts the run over.

## After moving a folder

Saved cases are tied to the folder a file is in. After you move or rename a folder, link them again:

```bash
zch sync            # the current folder and everything in it
zch sync ~/cp       # another folder
```

```
linked 12 · already fine 40 · skipped 1
  /Users/me/cp/scratch.cpp — no URL
```

- Files are matched by their `// URL:` header, never by name.
- Cases you edited at the new place are never replaced.
- When several old copies of a problem have different cases, zch skips it and lists it.
- Cases saved by older versions are converted. The old files stay.
- Hidden folders, `Library`, `node_modules`, `target` and symlinked folders are not searched.

A zch that is already running does not see the change for the problem it has open. Quit it before you sync, or open another file and come back.
