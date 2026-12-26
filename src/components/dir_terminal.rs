//! The working-directory console (`d`): `cd`, `ls`, `pwd`, `mkdir`, `rm`.
//!
//! It lives in the header, under the app bar: the folder breadcrumb turns
//! into a command line in place, always one row. What `ls` finds, and `Tab`
//! with several matches, opens as a list on a sheet ([`Listing`]) while the
//! command line keeps the keyboard; clicking a folder there types its path.
//! Everything that fits on one line (`pwd`, errors, what `mkdir` and `rm`
//! did) is a notice for the bottom console, like "config saved".

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent},
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use ratatui_textarea::TextArea;
use unicode_width::UnicodeWidthStr;

use crate::components::{
    dir_args::{PathArg, Word, joined, path_slot, split_options, split_words},
    dir_list::{Entry, Listing, sort},
    icons, motion,
    status::Tone,
    theme, ui,
};

const HISTORY_LIMIT: usize = 200;
/// How long the path acknowledges a directory change.
pub const PATH_GLOW: Duration = Duration::from_millis(1200);

/// Why a command did not work: what the console says about it.
type Refusal = (Tone, String);

/// An `rm` of a folder, waiting for `Enter` before anything is deleted.
struct PendingRemoval {
    targets: Vec<RemovalTarget>,
    /// What the console reports once they are gone.
    done: String,
}

/// One path an `rm` is waiting to delete, as the confirmation shows it.
pub struct RemovalTarget {
    path: PathBuf,
    /// As typed, without a trailing `/`.
    pub name: String,
    pub is_dir: bool,
    /// Files and folders inside, up to [`COUNT_LIMIT`].
    pub inside: usize,
}

/// The commands the console runs, so the command word can be coloured as
/// it is typed.
const COMMANDS: [&str; 5] = ["cd", "ls", "pwd", "mkdir", "rm"];
const PLACEHOLDER: &str = "cd <path>   ls [folder]   pwd   mkdir <name>   rm [-r] <path>";

pub struct DirTerminal {
    pub cur_dir: PathBuf,
    pub input_area: TextArea<'static>,
    /// The list on the sheet, from `ls` or `Tab`.
    pub listing: Option<Listing>,
    /// When the directory last changed, so the header can acknowledge it.
    pub changed_at: Option<Instant>,
    /// A result for the console, collected with [`DirTerminal::take_notice`].
    notice: Option<(Tone, String)>,
    removal: Option<PendingRemoval>,
    history: Vec<String>,
    history_cursor: Option<usize>,
}

impl DirTerminal {
    pub fn new(initial_dir: PathBuf) -> Self {
        Self {
            cur_dir: initial_dir,
            input_area: TextArea::default(),
            listing: None,
            changed_at: None,
            notice: None,
            removal: None,
            history: Vec::new(),
            history_cursor: None,
        }
    }

    fn notify(&mut self, tone: Tone, text: impl Into<String>) {
        self.notice = Some((tone, text.into()));
    }

    /// The last command's console notice, if it left one.
    pub fn take_notice(&mut self) -> Option<(Tone, String)> {
        self.notice.take()
    }

    pub fn close_list(&mut self) {
        self.listing = None;
    }

    fn text(&self) -> String {
        self.input_area.lines().join(" ")
    }

    /// The path row of the header. Idle, it is a breadcrumb of the folder
    /// new problems are saved to (`~ › cp › round912`, the current folder
    /// brightest); with `d` it becomes a command line in place, the
    /// breadcrumb pinned to the right.
    pub fn draw_path(&self, frame: &mut Frame, row: Rect, is_active: bool, now: Instant) {
        if row.is_empty() {
            return;
        }
        // A directory change is acknowledged by the folder glowing and settling.
        let glow = self
            .changed_at
            .map_or(1.0, |at| motion::ease_out(at, PATH_GLOW, now));

        if is_active {
            let crumbs = breadcrumb(&self.cur_dir, (row.width / 3) as usize, glow);
            let crumbs_width = crumbs.width() as u16;
            frame.render_widget(
                Paragraph::new(crumbs).alignment(ratatui::layout::Alignment::Right),
                Rect {
                    x: row.right().saturating_sub(crumbs_width),
                    width: crumbs_width,
                    ..row
                },
            );
            frame.render_widget(
                Paragraph::new(Span::styled(
                    format!("{} ", icons::PROMPT),
                    Style::new().fg(theme::accent()).bold(),
                )),
                Rect { width: 2, ..row },
            );
            let input = Rect {
                x: row.x + 2,
                width: row.width.saturating_sub(crumbs_width + 4),
                ..row
            };
            if input.width > 0 {
                frame.render_widget(
                    Paragraph::new(self.command_line(input.width as usize)),
                    input,
                );
            }
        } else {
            frame.render_widget(
                Paragraph::new(breadcrumb(&self.cur_dir, row.width as usize, glow)),
                row,
            );
        }
    }

    /// Cells the path row needs to show the current folder's whole name.
    pub fn folder_width(&self) -> usize {
        let line = breadcrumb(&self.cur_dir, 0, 1.0);
        let icon = line.spans.first().map_or(0, Span::width);
        let name = self
            .cur_dir
            .file_name()
            .map_or(1, |name| name.to_string_lossy().width());
        icon + name
    }

    /// Cells the path row needs to show the whole path.
    pub fn path_width(&self) -> usize {
        breadcrumb(&self.cur_dir, usize::MAX, 1.0).width()
    }

    /// The typed command, coloured like fish: the command word in the
    /// theme's command colour when the console knows it and its error red
    /// when it does not, the rest in the reading
    /// colour, the cursor a reversed cell. A line wider than the box scrolls
    /// to keep the cursor in view.
    fn command_line(&self, width: usize) -> Line<'static> {
        let cursor_style = Style::new().add_modifier(Modifier::REVERSED);
        let text: Vec<char> = self
            .input_area
            .lines()
            .first()
            .map(|line| line.chars().collect())
            .unwrap_or_default();
        if text.is_empty() {
            let placeholder = ui::truncate(PLACEHOLDER, width);
            let mut chars = placeholder.chars();
            let first = chars.next().map(String::from).unwrap_or_default();
            return Line::from(vec![
                Span::styled(first, cursor_style.fg(theme::faint())),
                Span::styled(chars.collect::<String>(), Style::new().fg(theme::faint())),
            ]);
        }

        let word_end = text
            .iter()
            .position(|c| c.is_whitespace())
            .unwrap_or(text.len());
        let word: String = text[..word_end].iter().collect();
        let word_style = Style::new().fg(if COMMANDS.contains(&word.as_str()) {
            theme::command()
        } else {
            theme::error()
        });
        let rest_style = Style::new().fg(theme::text());

        let cursor = self.input_area.cursor().1;
        let start = (cursor + 1).saturating_sub(width);
        let spans: Vec<Span<'static>> = (start..text.len().max(cursor + 1))
            .take(width)
            .map(|index| {
                let style = if index < word_end {
                    word_style
                } else {
                    rest_style
                };
                let style = if index == cursor {
                    style.add_modifier(Modifier::REVERSED)
                } else {
                    style
                };
                Span::styled(text.get(index).copied().unwrap_or(' ').to_string(), style)
            })
            .collect();
        Line::from(spans)
    }

    /// What an `rm` waiting for confirmation would delete.
    pub fn removal(&self) -> Option<&[RemovalTarget]> {
        self.removal
            .as_ref()
            .map(|removal| removal.targets.as_slice())
    }

    pub fn handle_event(&mut self, key: KeyEvent) -> bool {
        // A folder removal waits on its sheet: Enter deletes, Esc keeps.
        // Esc only cancels, so it does not also close the console.
        if let Some(removal) = self.removal.take() {
            match key.code {
                KeyCode::Enter => {
                    let paths: Vec<PathBuf> =
                        removal.targets.iter().map(|t| t.path.clone()).collect();
                    if let Err((tone, text)) = self.remove(&paths, &removal.done) {
                        self.notify(tone, text);
                    }
                }
                KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('n') => {
                    self.notify(Tone::Info, "nothing removed");
                }
                _ => self.removal = Some(removal),
            }
            return false;
        }
        match key.code {
            KeyCode::Enter => {
                self.execute();
                self.history_cursor = None;
            }
            KeyCode::Tab => self.autocomplete(),
            KeyCode::Up => self.history_up(),
            KeyCode::Down => self.history_down(),
            // Esc steps back one layer: the list, then the console.
            KeyCode::Esc => return self.listing.take().is_none(),
            KeyCode::PageUp | KeyCode::PageDown if self.listing.is_some() => {
                if let Some(list) = &mut self.listing {
                    list.page(key.code == KeyCode::PageDown);
                }
            }
            _ => {
                let before = self.text();
                self.input_area.input(key);
                self.history_cursor = None;
                self.stop_cycling();
                if self.text() != before {
                    self.close_list();
                }
            }
        }
        false
    }

    /// Runs the line. One that worked is cleared; one that did not stays, to
    /// be corrected.
    fn execute(&mut self) {
        let line = self.text();
        let cmd = line.trim().to_string();
        if cmd.is_empty() {
            self.set_input("");
            return;
        }
        self.close_list();

        if self.history.last() != Some(&cmd) {
            self.history.push(cmd.clone());
            if self.history.len() > HISTORY_LIMIT {
                self.history.remove(0);
            }
        }

        match self.run(&line) {
            Ok(()) => self.set_input(""),
            Err((tone, text)) => {
                self.set_input(&line);
                self.notify(tone, text);
            }
        }
    }

    fn run(&mut self, line: &str) -> Result<(), Refusal> {
        let (words, open) = split_words(line);
        match open {
            Some('\\') => {
                return Err((
                    Tone::Error,
                    "nothing follows the last \\ — nothing was run".to_string(),
                ));
            }
            Some(quote) => {
                return Err((
                    Tone::Error,
                    format!("the quote {quote} is not closed — nothing was run"),
                ));
            }
            None => {}
        }
        let Some((command, args)) = words.split_first() else {
            return Ok(());
        };
        match command.text.as_str() {
            "cd" => self.change_dir(one_path("cd", line, args)?),
            "ls" => {
                let (options, path) = split_options(args);
                self.list_dir(&options, one_path("ls", line, path)?)
            }
            "pwd" if args.is_empty() => {
                self.notify(Tone::Info, self.cur_dir.display().to_string());
                Ok(())
            }
            "pwd" => Err((Tone::Warning, "pwd takes no path".to_string())),
            "mkdir" => self.make_dir(one_path("mkdir", line, args)?),
            "rm" => self.remove_command(args),
            _ => Err((
                Tone::Warning,
                format!(
                    "unknown command — {} (try cd, ls, pwd, mkdir or rm)",
                    line.trim()
                ),
            )),
        }
    }

    /// `cd [path]`: without one, to the home folder.
    fn change_dir(&mut self, target: PathArg) -> Result<(), Refusal> {
        let path = if target.text.is_empty() {
            home_dir().unwrap_or_else(|| self.cur_dir.clone())
        } else {
            self.resolve(&target)
        };
        let folder = existing_folder(&path, &target)?;
        if folder != self.cur_dir {
            self.changed_at = Some(Instant::now());
        }
        self.cur_dir = folder;
        Ok(())
    }

    /// `ls [-a] [folder]`: opens the list. `-a` includes the names that
    /// start with a dot.
    fn list_dir(&mut self, options: &[&Word], target: PathArg) -> Result<(), Refusal> {
        let mut all = false;
        for flag in options
            .iter()
            .flat_map(|option| option.text.chars().skip(1))
        {
            if flag != 'a' {
                return Err((
                    Tone::Warning,
                    format!("unknown option -{flag} — ls takes -a"),
                ));
            }
            all = true;
        }
        let folder = existing_folder(&self.resolve(&target), &target)?;
        let mut entries = read_entries(&folder).map_err(|e| {
            let name = if target.text.is_empty() {
                "this directory"
            } else {
                &target.text
            };
            (Tone::Error, format!("cannot list {name} — {e}"))
        })?;
        entries.retain(|entry| all || !entry.name.starts_with('.'));
        if entries.is_empty() {
            self.notify(Tone::Info, "empty directory");
            return Ok(());
        }
        sort(&mut entries);
        let base = if target.text.is_empty() || target.text.ends_with('/') {
            target
        } else {
            target.with("/")
        };
        self.listing = Some(Listing::new(home_relative(&folder), base, entries));
        Ok(())
    }

    /// `rm [-r] [-f] <path>…`: files go at once; a folder needs `-r` and an
    /// `Enter` to confirm, since nothing here goes to the Trash. A folder
    /// that holds the current one, the home folder, and any folder above it
    /// are refused. If any path is wrong, nothing is removed.
    fn remove_command(&mut self, args: &[Word]) -> Result<(), Refusal> {
        let (mut recursive, mut force) = (false, false);
        let mut targets = Vec::new();
        for arg in args {
            if !arg.is_option() {
                targets.push(arg);
                continue;
            }
            for flag in arg.text.chars().skip(1) {
                match flag {
                    'r' | 'R' => recursive = true,
                    'f' => force = true,
                    other => {
                        return Err((
                            Tone::Warning,
                            format!("unknown option -{other} — rm takes -r and -f"),
                        ));
                    }
                }
            }
        }
        if targets.is_empty() {
            return Err((
                Tone::Warning,
                "rm needs a path — rm [-r] <path>".to_string(),
            ));
        }

        let home = home_dir().and_then(|home| fs::canonicalize(home).ok());
        let current = fs::canonicalize(&self.cur_dir).unwrap_or_else(|_| self.cur_dir.clone());
        let mut found = Vec::new();
        for target in targets {
            let path = self.resolve(&target.path());
            let target = &target.text;
            let Ok(meta) = fs::symlink_metadata(&path) else {
                if force {
                    continue;
                }
                return Err((Tone::Error, format!("no such file or folder — {target}")));
            };
            // A link is removed itself, never what it points to.
            let is_dir = meta.is_dir();
            if is_dir {
                if !recursive {
                    return Err((Tone::Error, format!("{target} is a folder — use rm -r")));
                }
                let canonical = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                if home.as_ref() == Some(&canonical) {
                    return Err((
                        Tone::Error,
                        "refusing to remove your home folder".to_string(),
                    ));
                }
                if current.starts_with(&canonical) {
                    return Err((
                        Tone::Error,
                        format!("refusing to remove {target} — it holds the current folder"),
                    ));
                }
                if home
                    .as_ref()
                    .is_some_and(|home| home.starts_with(&canonical))
                {
                    return Err((
                        Tone::Error,
                        format!("refusing to remove {target} — it holds your home folder"),
                    ));
                }
            }
            found.push(RemovalTarget {
                name: target.trim_end_matches('/').to_string(),
                is_dir,
                inside: if is_dir { count_entries(&path) } else { 0 },
                path,
            });
        }

        let done = match found.as_slice() {
            [] => {
                self.notify(Tone::Info, "nothing to remove");
                return Ok(());
            }
            [target] if target.is_dir => format!("removed {}/", target.name),
            [target] => format!("removed {}", args_name(&target.path)),
            _ => format!("removed {} items", found.len()),
        };
        if found.iter().any(|target| target.is_dir) {
            self.removal = Some(PendingRemoval {
                targets: found,
                done,
            });
            return Ok(());
        }
        let paths: Vec<PathBuf> = found.into_iter().map(|target| target.path).collect();
        self.remove(&paths, &done)
    }

    fn remove(&mut self, paths: &[PathBuf], done: &str) -> Result<(), Refusal> {
        for path in paths {
            let is_dir = fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());
            let removed = if is_dir {
                fs::remove_dir_all(path)
            } else {
                fs::remove_file(path)
            };
            removed.map_err(|e| {
                (
                    Tone::Error,
                    format!("cannot remove {} — {e}", args_name(path)),
                )
            })?;
        }
        self.notify(Tone::Success, done);
        Ok(())
    }

    /// `mkdir <path>`: creates the folder and any missing parents, like
    /// `mkdir -p`, but refuses one that already exists so a typo can't pass
    /// silently. It stays in the current folder; `cd` moves.
    fn make_dir(&mut self, target: PathArg) -> Result<(), Refusal> {
        let path = self.resolve(&target);
        let target = target.text;
        if target.is_empty() {
            return Err((
                Tone::Warning,
                "mkdir needs a name — mkdir <path>".to_string(),
            ));
        }
        if path.exists() {
            let what = if path.is_dir() { "folder" } else { "file" };
            return Err((Tone::Error, format!("a {what} already exists — {target}")));
        }
        fs::create_dir_all(&path)
            .map_err(|e| (Tone::Error, format!("cannot create {target} — {e}")))?;
        self.notify(Tone::Success, format!("created {target}"));
        Ok(())
    }

    /// A typed path, against the current folder unless it is absolute or
    /// starts at `~`.
    fn resolve(&self, target: &PathArg) -> PathBuf {
        if target.home
            && let Some(home) = home_dir()
        {
            let rest = target.text[1..].trim_start_matches('/');
            return if rest.is_empty() {
                home
            } else {
                home.join(rest)
            };
        }
        self.cur_dir.join(&target.text)
    }

    /// `Tab`: completes the path being typed up to where its matches differ
    /// and lists them; pressing it again goes through them one by one.
    fn autocomplete(&mut self) {
        if let Some(list) = &mut self.listing
            && let Some(head) = list.cycling.clone()
        {
            let pick = list.pick_next();
            let line = head + &list.typed_path(pick);
            self.set_input(&line);
            return;
        }

        // `cd`, `ls` and `mkdir` complete folders; `rm` files too, in
        // whichever of its arguments is last.
        let Some(slot) = path_slot(&self.text()).filter(|slot| slot.begun) else {
            return;
        };
        if slot.typed.home && slot.typed.text == "~" {
            self.set_input(&format!("{}~/", slot.head));
            self.history_cursor = None;
            self.close_list();
            return;
        }

        // Split the typed path into the directory to search and the fragment
        // being completed: "cp/qu" → ("cp/", "qu"); "quis" → ("", "quis").
        let split = slot.typed.text.rfind('/').map_or(0, |index| index + 1);
        let (dir_part, fragment) = slot.typed.text.split_at(split);
        let base = PathArg {
            text: dir_part.to_string(),
            home: slot.typed.home,
        };
        let search_dir = self.resolve(&base);
        let Ok(mut matches) = read_entries(&search_dir) else {
            return;
        };
        let needle = fragment.to_lowercase();
        matches.retain(|entry| {
            (entry.is_dir || slot.with_files)
                && entry.typeable()
                && entry.name.to_lowercase().starts_with(&needle)
                && (!entry.name.starts_with('.') || fragment.starts_with('.'))
        });
        if matches.is_empty() {
            return;
        }
        sort(&mut matches);

        let names: Vec<String> = matches.iter().map(|entry| entry.name.clone()).collect();
        let mut completed = base.with(&common_extension(&names));
        self.history_cursor = None;
        if let [only] = matches.as_slice() {
            if only.is_dir {
                completed.text.push('/');
            }
            self.close_list();
        } else {
            let folder = fs::canonicalize(&search_dir).unwrap_or(search_dir);
            let mut list = Listing::new(home_relative(&folder), base, matches);
            list.cycling = Some(slot.head.clone());
            self.listing = Some(list);
        }
        self.set_input(&format!("{}{}", slot.head, completed.typed()));
    }

    fn stop_cycling(&mut self) {
        if let Some(list) = &mut self.listing {
            list.stop_cycling();
        }
    }

    /// Whether a click on a listed entry types its path: folders always,
    /// files only after `rm`, the one command that takes them.
    pub fn can_choose(&self, entry: &Entry) -> bool {
        let takes_files = || {
            let (words, _) = split_words(&self.text());
            words.first().is_some_and(|command| command.text == "rm")
        };
        entry.typeable() && (entry.is_dir || takes_files())
    }

    /// A click on a listed entry: its path takes the place of the one being
    /// typed, or starts a `cd`. It only types; `Enter` is the user's.
    pub fn choose(&mut self, index: usize) {
        let Some(list) = &self.listing else {
            return;
        };
        let clickable = |entry: &&Entry| self.can_choose(entry);
        if list.entries.get(index).filter(clickable).is_none() {
            return;
        }
        let head = path_slot(&self.text()).map_or("cd ".to_string(), |slot| slot.head);
        let line = head + &list.typed_path(index);
        self.set_input(&line);
        self.history_cursor = None;
        self.stop_cycling();
    }

    fn set_input(&mut self, text: &str) {
        self.input_area = TextArea::default();
        if !text.is_empty() {
            self.input_area.insert_str(text);
        }
    }

    fn history_up(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let index = match self.history_cursor {
            Some(0) => 0,
            Some(index) => index - 1,
            None => self.history.len() - 1,
        };
        self.history_cursor = Some(index);
        self.set_input(&self.history[index].clone());
        self.stop_cycling();
    }

    fn history_down(&mut self) {
        let Some(index) = self.history_cursor else {
            return;
        };
        if index + 1 < self.history.len() {
            self.history_cursor = Some(index + 1);
            self.set_input(&self.history[index + 1].clone());
        } else {
            self.history_cursor = None;
            self.set_input("");
        }
        self.stop_cycling();
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// The one path `command` takes. Several plain words are one name with
/// spaces; when some of them are quoted, that is no longer a safe guess.
fn one_path(command: &str, line: &str, words: &[Word]) -> Result<PathArg, Refusal> {
    if words.len() > 1 && words.iter().any(|word| word.quoted) {
        return Err((
            Tone::Warning,
            format!("{command} takes one path — quote all of it"),
        ));
    }
    Ok(joined(line, words))
}

/// `path` without links and `..`, or why it is no folder.
fn existing_folder(path: &Path, typed: &PathArg) -> Result<PathBuf, Refusal> {
    match path.canonicalize() {
        Ok(folder) if folder.is_dir() => Ok(folder),
        Ok(_) => Err((Tone::Error, format!("not a directory — {}", typed.text))),
        Err(_) => Err((Tone::Error, format!("no such directory — {}", typed.text))),
    }
}

fn read_entries(folder: &Path) -> std::io::Result<Vec<Entry>> {
    let entries = fs::read_dir(folder)?.flatten().map(|entry| Entry {
        is_dir: entry.path().is_dir(),
        name: entry.file_name().to_string_lossy().to_string(),
    });
    Ok(entries.collect())
}

/// The path with the home folder as `~`.
pub fn home_relative(path: &Path) -> String {
    let shown = path.display().to_string();
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && shown.starts_with(&home) => {
            format!("~{}", &shown[home.len()..])
        }
        _ => shown,
    }
}

/// `  ~ › cp › round912`: a folder icon, then the path as segments with the
/// current folder in the reading colour and its parents muted. When the
/// path is too long, leading segments give way to `…`. `glow` (0 → 1)
/// brings the current folder in from the accent after a `cd`.
fn breadcrumb(path: &Path, width: usize, glow: f32) -> Line<'static> {
    let shown = home_relative(path);
    let mut segments: Vec<String> = shown
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(str::to_string)
        .collect();
    if shown.starts_with('/') {
        segments.insert(0, "/".to_string());
    }

    const SEPARATOR: &str = " › ";
    let icon = format!("{}  ", icons::FOLDER_OPEN);
    let budget = width.saturating_sub(icon.width());
    let mut dropped = false;
    let total = |segments: &[String], dropped: bool| {
        segments.iter().map(|s| s.width()).sum::<usize>()
            + SEPARATOR.width() * segments.len().saturating_sub(1)
            + if dropped { 1 + SEPARATOR.width() } else { 0 }
    };
    while segments.len() > 1 && total(&segments, dropped) > budget {
        segments.remove(0);
        dropped = true;
    }
    // The current folder's own name matters more than the sign that it has
    // parents.
    if total(&segments, dropped) > budget {
        dropped = false;
    }

    let p = theme::p();
    let mut spans = vec![Span::styled(icon, Style::new().fg(theme::accent()))];
    if dropped {
        spans.push(Span::styled("…", Style::new().fg(theme::faint())));
        spans.push(Span::styled(SEPARATOR, Style::new().fg(theme::faint())));
    }
    let last = segments.len().saturating_sub(1);
    for (index, segment) in segments.into_iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled(SEPARATOR, Style::new().fg(theme::faint())));
        }
        let style = if index == last {
            Style::new().fg(theme::blend(p.accent, p.text, glow)).bold()
        } else {
            Style::new().fg(theme::muted())
        };
        let budget = budget.max(1);
        spans.push(Span::styled(ui::truncate(&segment, budget), style));
    }
    Line::from(spans)
}

/// A file's icon and colour, by what kind of file it is.
pub fn file_icon(is_dir: bool, name: &str) -> (&'static str, ratatui::style::Color) {
    if is_dir {
        return (icons::FOLDER, theme::accent());
    }
    let extension = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase());
    match extension.as_deref() {
        Some("cpp" | "cc" | "cxx" | "c" | "h" | "hpp") => (icons::CPP, theme::info()),
        Some("py") => (icons::PYTHON, theme::warning()),
        Some("java") => (icons::JAVA, theme::error()),
        Some("rs") => (icons::RUST, theme::warning()),
        Some("json") => (icons::JSON, theme::warning()),
        Some("md" | "txt") => (icons::TEXT, theme::muted()),
        Some("in" | "out" | "ans") => (icons::DATA, theme::purple()),
        _ => (icons::FILE, theme::faint()),
    }
}

/// How many folder confirmations count up to before saying "N+".
pub const COUNT_LIMIT: usize = 10_000;

/// Files and folders under `path`, stopping at [`COUNT_LIMIT`].
fn count_entries(path: &Path) -> usize {
    let mut count = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            count += 1;
            if count >= COUNT_LIMIT {
                return count;
            }
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                stack.push(entry.path());
            }
        }
    }
    count
}

/// A path as the console names it: its last component.
fn args_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().to_string(),
    )
}

/// The longest prefix shared by every match (case-insensitively), rendered
/// with the casing of the first match: ["Questions", "Quiz"] → "Qu".
fn common_extension(matches: &[String]) -> String {
    let lowered: Vec<String> = matches.iter().map(|name| name.to_lowercase()).collect();
    let mut shared = lowered[0].chars().count();
    for name in &lowered[1..] {
        shared = shared.min(
            lowered[0]
                .chars()
                .zip(name.chars())
                .take_while(|(left, right)| left == right)
                .count(),
        );
    }
    matches[0].chars().take(shared).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::{KeyEvent, KeyModifiers};

    fn tab() -> KeyEvent {
        KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn temp_dir(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("zch_complete_{}_{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn typed(terminal: &DirTerminal) -> String {
        terminal.input_area.lines().join("")
    }

    fn run(dir: &mut DirTerminal, command: &str) {
        dir.set_input(command);
        dir.handle_event(key(KeyCode::Enter));
    }

    /// The names on the list, folders with a `/`.
    fn listed(dir: &DirTerminal) -> Vec<String> {
        let list = dir.listing.as_ref().expect("the list is open");
        let slash = |entry: &Entry| if entry.is_dir { "/" } else { "" };
        list.entries
            .iter()
            .map(|entry| format!("{}{}", entry.name, slash(entry)))
            .collect()
    }

    /// Clicks the entry called `name`, as [`listed`] writes it.
    fn choose(dir: &mut DirTerminal, name: &str) {
        let index = listed(dir).iter().position(|entry| entry == name);
        dir.choose(index.expect(name));
    }

    #[test]
    fn listing_puts_folders_first_and_hides_dotfiles() {
        let root = temp_dir("ls");
        fs::create_dir_all(root.join("round912")).unwrap();
        fs::write(root.join("A.cpp"), "").unwrap();
        fs::write(root.join(".hidden"), "").unwrap();
        let mut dir = DirTerminal::new(root.clone());

        run(&mut dir, "ls");
        assert_eq!(listed(&dir), ["round912/", "A.cpp"]);
        assert_eq!(dir.take_notice(), None);

        run(&mut dir, "ls -a");
        assert_eq!(listed(&dir), ["round912/", ".hidden", "A.cpp"]);

        fs::write(root.join("round912/B.cpp"), "").unwrap();
        fs::write(root.join("round912/.git"), "").unwrap();
        for command in ["ls -a round912", "ls round912/ -a", "ls -a 'round912'"] {
            run(&mut dir, command);
            assert_eq!(listed(&dir), [".git", "B.cpp"], "{command}");
            assert_eq!(dir.cur_dir, root, "ls does not move");
        }

        for (command, tone, text) in [
            ("ls -l", Tone::Warning, "unknown option -l — ls takes -a"),
            ("ls cp", Tone::Error, "no such directory — cp"),
            ("ls A.cpp", Tone::Error, "not a directory — A.cpp"),
        ] {
            run(&mut dir, command);
            assert!(dir.listing.is_none(), "{command}");
            assert_eq!(dir.take_notice(), Some((tone, text.to_string())));
            assert_eq!(typed(&dir), command, "it stays to be corrected");
        }

        fs::create_dir_all(root.join("empty")).unwrap();
        run(&mut dir, "ls empty");
        assert!(dir.listing.is_none());
        let empty = "empty directory".to_string();
        assert_eq!(dir.take_notice(), Some((Tone::Info, empty)));
        assert_eq!(typed(&dir), "");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cd_moves_and_errors_say_what_went_wrong() {
        let root = temp_dir("cd");
        fs::create_dir_all(root.join("round912")).unwrap();
        let mut dir = DirTerminal::new(root.clone());

        run(&mut dir, "cd round912");
        assert!(dir.cur_dir.ends_with("round912"));
        assert!(dir.changed_at.is_some());
        assert!(dir.take_notice().is_none(), "a successful cd is silent");

        run(&mut dir, "cd nowhere");
        assert_eq!(
            dir.take_notice(),
            Some((Tone::Error, "no such directory — nowhere".to_string()))
        );
        assert_eq!(typed(&dir), "cd nowhere");
        assert_eq!(dir.input_area.cursor(), (0, 10), "the cursor is at the end");

        run(&mut dir, "frobnicate");
        assert_eq!(dir.take_notice().map(|(tone, _)| tone), Some(Tone::Warning));
        assert_eq!(typed(&dir), "frobnicate");

        run(&mut dir, "pwd");
        let here = dir.cur_dir.display().to_string();
        assert_eq!(dir.take_notice(), Some((Tone::Info, here)));
        assert_eq!(typed(&dir), "");

        // Nothing but the folder's name is read from the real home.
        let home = home_dir().unwrap().canonicalize().unwrap();
        for command in ["cd ~", "cd ~/", "cd"] {
            dir.cur_dir = root.clone();
            run(&mut dir, command);
            assert_eq!(dir.cur_dir, home, "{command}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mkdir_creates_nested_folders_and_refuses_existing_ones() {
        let root = temp_dir("mkdir");
        fs::write(root.join("A.cpp"), "").unwrap();
        let mut dir = DirTerminal::new(root.clone());

        run(&mut dir, "mkdir round912/div2");
        assert!(root.join("round912/div2").is_dir());
        assert_eq!(
            dir.take_notice(),
            Some((Tone::Success, "created round912/div2".to_string()))
        );
        assert_eq!(dir.cur_dir, root, "mkdir does not move");

        run(&mut dir, "mkdir round912");
        assert_eq!(
            dir.take_notice(),
            Some((
                Tone::Error,
                "a folder already exists — round912".to_string()
            ))
        );

        run(&mut dir, "mkdir A.cpp");
        assert_eq!(
            dir.take_notice(),
            Some((Tone::Error, "a file already exists — A.cpp".to_string()))
        );

        run(&mut dir, "mkdir");
        assert_eq!(dir.take_notice().map(|(tone, _)| tone), Some(Tone::Warning));

        dir.set_input("mkdir rou");
        dir.handle_event(tab());
        assert_eq!(typed(&dir), "mkdir round912/", "mkdir completes parents");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rm_removes_files_at_once_and_folders_after_enter() {
        let root = temp_dir("rm");
        fs::write(root.join("A.cpp"), "").unwrap();
        fs::write(root.join("B.cpp"), "").unwrap();
        fs::create_dir_all(root.join("round912/div2")).unwrap();
        fs::write(root.join("round912/C.cpp"), "").unwrap();
        let mut dir = DirTerminal::new(root.clone());

        run(&mut dir, "rm A.cpp");
        assert!(!root.join("A.cpp").exists());
        assert_eq!(
            dir.take_notice(),
            Some((Tone::Success, "removed A.cpp".to_string()))
        );

        run(&mut dir, "rm round912");
        assert_eq!(
            dir.take_notice(),
            Some((Tone::Error, "round912 is a folder — use rm -r".to_string()))
        );

        run(&mut dir, "rm -rf round912/");
        assert!(root.join("round912").exists(), "a folder waits for Enter");
        let targets = dir.removal().expect("the sheet is waiting");
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].name, "round912");
        assert!(targets[0].is_dir);
        assert_eq!(targets[0].inside, 2);
        dir.handle_event(key(KeyCode::Char('x')));
        assert!(dir.removal().is_some(), "other keys leave the sheet open");
        assert!(
            !dir.handle_event(key(KeyCode::Esc)),
            "Esc keeps the console open"
        );
        assert!(dir.removal().is_none());
        assert!(root.join("round912").exists());
        assert_eq!(
            dir.take_notice(),
            Some((Tone::Info, "nothing removed".to_string()))
        );

        run(&mut dir, "rm -rf round912");
        dir.handle_event(key(KeyCode::Enter));
        assert!(!root.join("round912").exists());
        assert_eq!(
            dir.take_notice(),
            Some((Tone::Success, "removed round912/".to_string()))
        );

        run(&mut dir, "rm B.cpp nowhere.cpp");
        assert!(
            root.join("B.cpp").exists(),
            "one wrong path removes nothing"
        );
        assert_eq!(dir.take_notice().map(|(tone, _)| tone), Some(Tone::Error));
        run(&mut dir, "rm -f B.cpp nowhere.cpp");
        assert!(!root.join("B.cpp").exists(), "-f skips missing paths");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn command_word_takes_the_theme_colour_when_known_and_red_when_not() {
        let mut dir = DirTerminal::new(std::env::temp_dir());
        let color = |dir: &DirTerminal| dir.command_line(40).spans[0].style.fg;

        dir.input_area.insert_str("mkdir round912");
        assert_eq!(color(&dir), Some(theme::command()));
        dir.set_input("mkdi");
        assert_eq!(color(&dir), Some(theme::error()), "half a command is red");
        dir.set_input("rmdir x");
        assert_eq!(color(&dir), Some(theme::error()));

        let shown: String = dir
            .command_line(40)
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert_eq!(shown, "rmdir x ", "the cursor cell follows the text");
    }

    #[test]
    fn rm_refuses_the_folders_holding_the_current_one() {
        let root = temp_dir("rm_guard");
        fs::create_dir_all(root.join("cp")).unwrap();
        let mut dir = DirTerminal::new(root.join("cp").canonicalize().unwrap());

        for command in ["rm -rf .", "rm -rf ..", "rm -rf /", "rm -r '..'"] {
            run(&mut dir, command);
            let (tone, text) = dir.take_notice().unwrap();
            assert_eq!(tone, Tone::Error, "{command}");
            assert!(
                text.contains("holds the current folder"),
                "{command}: {text}"
            );
        }
        assert!(root.join("cp").exists());

        for command in ["rm -r ~", "rm -rf ~/", "rm -r ~/."] {
            run(&mut dir, command);
            let (tone, text) = dir.take_notice().unwrap();
            assert_eq!(tone, Tone::Error, "{command}");
            assert!(text.contains("your home folder"), "{command}: {text}");
            assert!(dir.removal().is_none(), "{command}");
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rm_refuses_the_folders_above_home() {
        let Some(home) = home_dir().and_then(|home| fs::canonicalize(home).ok()) else {
            return;
        };
        let Some(parent) = home.parent() else {
            return;
        };
        let root = temp_dir("rm_above_home");
        let file = root.join("note.txt");
        fs::write(&file, "keep").unwrap();
        let mut dir = DirTerminal::new(root.canonicalize().unwrap());

        for command in [
            format!("rm -r \"{}\"", parent.display()),
            format!("rm -rf \"{}/\"", parent.display()),
            format!("rm -rf \"{}/..\"", home.display()),
            format!("rm -r note.txt \"{}\"", parent.display()),
        ] {
            run(&mut dir, &command);
            assert!(dir.removal().is_none(), "{command}");
            let (tone, text) = dir.take_notice().unwrap();
            assert_eq!(tone, Tone::Error, "{command}");
            assert!(
                text.contains("holds your home folder")
                    || text.contains("holds the current folder"),
                "{command}: {text}"
            );
            assert!(file.exists(), "{command}");
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rm_completes_files_as_well_as_folders() {
        let root = temp_dir("rm_complete");
        fs::write(root.join("Alpha.cpp"), "").unwrap();
        fs::create_dir_all(root.join("round912")).unwrap();
        let mut dir = DirTerminal::new(root.clone());

        dir.input_area.insert_str("rm -r round912 Al");
        dir.handle_event(tab());
        assert_eq!(typed(&dir), "rm -r round912 Alpha.cpp");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn completes_nested_directories_level_by_level() {
        let root = temp_dir("nested");
        fs::create_dir_all(root.join("cp/questions")).unwrap();
        let mut dir = DirTerminal::new(root.clone());

        dir.input_area.insert_str("cd c");
        dir.handle_event(tab());
        assert_eq!(typed(&dir), "cd cp/");

        dir.input_area.insert_str("q");
        dir.handle_event(tab());
        assert_eq!(typed(&dir), "cd cp/questions/");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn completes_common_prefix_and_lists_ambiguous_matches() {
        let root = temp_dir("ambiguous");
        fs::create_dir_all(root.join("cp/questions")).unwrap();
        fs::create_dir_all(root.join("cp/quiz")).unwrap();
        let mut dir = DirTerminal::new(root.clone());

        dir.input_area.insert_str("cd cp/q");
        dir.handle_event(tab());
        assert_eq!(typed(&dir), "cd cp/qu");

        assert_eq!(listed(&dir), ["questions/", "quiz/"], "only the names");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn completes_from_home_prefix() {
        let root = temp_dir("home");
        fs::create_dir_all(root.join("projects")).unwrap();
        let mut dir = DirTerminal::new(root.clone());

        dir.input_area
            .insert_str(format!("cd {}/pro", root.display()));
        dir.handle_event(tab());
        assert_eq!(typed(&dir), format!("cd {}/projects/", root.display()));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tab_cycles_through_ambiguous_matches() {
        let root = temp_dir("cycle");
        fs::create_dir_all(root.join("cp/questions")).unwrap();
        fs::create_dir_all(root.join("cp/quiz")).unwrap();
        let mut dir = DirTerminal::new(root.clone());

        dir.input_area.insert_str("cd cp/q");
        dir.handle_event(tab());
        assert_eq!(typed(&dir), "cd cp/qu");

        dir.handle_event(tab());
        assert_eq!(typed(&dir), "cd cp/questions/");
        dir.handle_event(tab());
        assert_eq!(typed(&dir), "cd cp/quiz/");
        dir.handle_event(tab());
        assert_eq!(typed(&dir), "cd cp/questions/", "cycling wraps around");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn paths_with_spaces_work_in_every_command() {
        let root = temp_dir("spaces").canonicalize().unwrap();
        let mut dir = DirTerminal::new(root.clone());

        run(&mut dir, "mkdir My Folder");
        run(&mut dir, r#"mkdir "My Folder/a b""#);
        run(&mut dir, r"mkdir My\ Folder/c\'d");
        assert!(root.join("My Folder/a b").is_dir());
        assert!(root.join("My Folder/c'd").is_dir());

        for command in [
            "cd My Folder",
            "cd 'My Folder'",
            "cd \"My Folder\"",
            r"cd My\ Folder/",
        ] {
            dir.cur_dir = root.clone();
            run(&mut dir, command);
            assert_eq!(dir.cur_dir, root.join("My Folder"), "{command}");
        }
        dir.cur_dir = root.clone();
        for command in ["ls My Folder", "ls -a 'My Folder'"] {
            run(&mut dir, command);
            assert_eq!(listed(&dir), ["a b/", "c'd/"], "{command}");
        }

        for command in ["mkdir \"a b", "mkdir Tom's", "mkdir x\\"] {
            dir.take_notice();
            run(&mut dir, command);
            let (tone, text) = dir.take_notice().unwrap();
            assert_eq!(tone, Tone::Error, "{command}");
            assert!(text.contains("nothing was run"), "{command}: {text}");
            assert_eq!(typed(&dir), command);
        }
        run(&mut dir, r#"mkdir "a b" c"#);
        assert_eq!(dir.take_notice().map(|(tone, _)| tone), Some(Tone::Warning));
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1, "nothing was made");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rm_joins_words_only_when_they_are_quoted() {
        let root = temp_dir("rm_quotes");
        let all = ["My Folder", "My", "Folder"];
        let mut dir = DirTerminal::new(root.clone());
        for command in [
            r#"rm -r "My Folder""#,
            "rm -r 'My Folder'",
            r"rm -r My\ Folder",
        ] {
            for name in all {
                fs::create_dir_all(root.join(name)).unwrap();
            }
            run(&mut dir, command);
            let names: Vec<_> = dir.removal().unwrap().iter().map(|t| &t.name).collect();
            assert_eq!(names, ["My Folder"], "{command}");
            assert_eq!(typed(&dir), "", "opening the sheet counts as worked");
            dir.handle_event(key(KeyCode::Enter));
            assert!(!root.join("My Folder").exists(), "{command}");
            assert!(root.join("My").exists() && root.join("Folder").exists());
        }

        run(&mut dir, "rm -r My Folder");
        assert_eq!(dir.removal().unwrap().len(), 2, "two paths, as ever");
        dir.handle_event(key(KeyCode::Esc));

        dir.take_notice();
        for command in ["rm -r \"My", "rm -r My 'My Folder'", "rm My"] {
            run(&mut dir, command);
            assert!(dir.removal().is_none(), "{command}");
            assert_eq!(dir.take_notice().unwrap().0, Tone::Error, "{command}");
            assert_eq!(typed(&dir), command);
            assert!(root.join("My").exists(), "{command}");
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tab_reads_quotes_and_writes_backslashes() {
        let root = temp_dir("tab_quotes");
        fs::create_dir_all(root.join("My Folder/Sub One")).unwrap();
        fs::write(root.join("My Folder/it's.txt"), "").unwrap();
        let mut dir = DirTerminal::new(root.clone());
        let mut complete = |line: &str| {
            dir.set_input(line);
            dir.handle_event(tab());
            typed(&dir)
        };

        for line in [
            "cd M",
            "cd My Fo",
            r"cd My\ Fo",
            r"cd My\ ",
            "cd \"My F",
            "cd 'My ",
        ] {
            assert_eq!(complete(line), r"cd My\ Folder/", "{line}");
        }
        assert_eq!(complete("ls "), r"ls My\ Folder/");
        assert_eq!(complete("ls -a m"), r"ls -a My\ Folder/");
        let nested = r"cd My\ Folder/Sub\ One/";
        for line in [r"cd My\ Folder/s", "cd \"My Folder/Su", "cd My Folder/S"] {
            assert_eq!(complete(line), nested, "{line}");
        }
        assert_eq!(
            complete("rm x.cpp 'My Folder/i"),
            r"rm x.cpp My\ Folder/it\'s.txt"
        );
        assert_eq!(complete("cd ~"), "cd ~/");
        assert_eq!(complete("rm -r"), "rm -r", "nothing to complete yet");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_click_replaces_the_path_being_typed() {
        let root = temp_dir("choose");
        for folder in ["cp/round912", "My Folder", "~", "-x"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(root.join("A.cpp"), "").unwrap();
        let mut dir = DirTerminal::new(root.clone());

        for (line, chosen) in [
            ("", "cd cp/"),
            ("cd", "cd cp/"),
            ("cd ro", "cd cp/"),
            ("cd My Fo", "cd cp/"),
            ("cd \"My Fo", "cd cp/"),
            ("ls -a", "ls -a cp/"),
            ("ls -a ro", "ls -a cp/"),
            ("mkdir ro", "mkdir cp/"),
            ("rm -r", "rm -r cp/"),
            ("rm -r a ro", "rm -r a cp/"),
            (r"rm -r a\ b ro", r"rm -r a\ b cp/"),
            ("rm -r a ", "rm -r a cp/"),
            ("pwd", "cd cp/"),
            ("frobnicate x", "cd cp/"),
        ] {
            run(&mut dir, "ls");
            dir.set_input(line);
            choose(&mut dir, "cp/");
            assert_eq!(typed(&dir), chosen, "{line}");
            // Another one takes its place.
            choose(&mut dir, "My Folder/");
            assert_eq!(typed(&dir), chosen.replace("cp/", r"My\ Folder/"), "{line}");
            assert_eq!(dir.cur_dir, root, "nothing ran");
        }

        // Names that would mean something else are written so that they
        // don't.
        for (name, chosen) in [("~/", r"cd \~/"), ("-x/", "cd ./-x/")] {
            dir.cur_dir = root.clone();
            run(&mut dir, "ls");
            choose(&mut dir, name);
            assert_eq!(typed(&dir), chosen);
            dir.handle_event(key(KeyCode::Enter));
            assert_eq!(dir.cur_dir, root.join(name).canonicalize().unwrap());
        }

        // A file is only ever a path for `rm`.
        dir.cur_dir = root.clone();
        run(&mut dir, "ls");
        choose(&mut dir, "A.cpp");
        assert_eq!(typed(&dir), "");
        dir.set_input("rm x ");
        choose(&mut dir, "A.cpp");
        assert_eq!(typed(&dir), "rm x A.cpp");

        run(&mut dir, "ls cp");
        choose(&mut dir, "round912/");
        assert_eq!(typed(&dir), "cd cp/round912/");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn up_and_down_recall_command_history() {
        let root = temp_dir("history");
        let mut dir = DirTerminal::new(root.clone());

        run(&mut dir, "ls");
        run(&mut dir, "pwd");

        dir.handle_event(key(KeyCode::Up));
        assert_eq!(typed(&dir), "pwd");
        dir.handle_event(key(KeyCode::Up));
        assert_eq!(typed(&dir), "ls");
        dir.handle_event(key(KeyCode::Up));
        assert_eq!(typed(&dir), "ls", "oldest entry stays put");

        dir.handle_event(key(KeyCode::Down));
        assert_eq!(typed(&dir), "pwd");
        dir.handle_event(key(KeyCode::Down));
        assert_eq!(typed(&dir), "", "past the newest entry clears the box");

        // Typing after recalling leaves history traversal.
        dir.handle_event(key(KeyCode::Up));
        dir.handle_event(key(KeyCode::Char('x')));
        assert_eq!(typed(&dir), "pwdx");

        let _ = fs::remove_dir_all(&root);
    }
}
