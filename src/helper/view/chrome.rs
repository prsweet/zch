//! The frame around the work: header, progress rule, footer line, submissions,
//! console.

use super::*;
use crate::components::icons;

/// Opens help from anywhere: Ctrl-H is never text. Option-H works too,
/// where the terminal delivers it.
pub(in crate::helper) const HELP_KEY: &str = "Ctrl-H";

/// Nerd Font powerline arrow: closes the mode segment into the console.
const SEGMENT_END: &str = "\u{e0b0}";

/// Keys and what they do, as buttons and the help name them.
type Keys = &'static [(&'static str, &'static str)];

/// A button in words in the console: its key, its label and its colour.
type Word = (&'static str, &'static str, Color);

// What the console has an icon or a button for. The help lists it first.
const CASE_KEYS: Keys = &[("r", "run all"), ("s", "submit"), ("a", "add")];
/// Without cases the program runs live.
const EMPTY_KEYS: Keys = &[("r", "run"), ("s", "submit"), ("a", "add")];
const RUNNING_KEYS: Keys = &[("Esc", "cancel run")];
const SESSION_KEYS: Keys = &[("Enter", "type"), ("Esc", "stop"), ("r", "restart")];
const DELETE_KEYS: Keys = &[("Enter", "confirm"), ("Esc", "cancel")];
/// What works in Normal mode with or without a problem: only in the help.
const GENERAL_KEYS: Keys = &[
    ("d", "directory"),
    ("c", "config"),
    ("m", "messages"),
    ("n", "what's new"),
    ("q", "quit"),
];

/// An icon of the console, and its name under the pointer.
struct ConsoleIcon {
    icon: &'static str,
    color: fn() -> Color,
    key: &'static str,
    name: &'static str,
}

const fn console_icon(
    icon: &'static str,
    color: fn() -> Color,
    key: &'static str,
    name: &'static str,
) -> ConsoleIcon {
    ConsoleIcon {
        icon,
        color,
        key,
        name,
    }
}

const RUN_ALL: ConsoleIcon = console_icon(icons::RUN_ALL, theme::accent, "r", "run all");
/// Without cases.
const RUN: ConsoleIcon = console_icon(icons::RUN, theme::accent, "r", "run");
const STOP: ConsoleIcon = console_icon(icons::STOP, theme::error, "Esc", "cancel run");
const SUBMIT: ConsoleIcon = console_icon(icons::SUBMIT, theme::purple, "s", "submit");
const ADD: ConsoleIcon = console_icon(icons::ADD, theme::accent, "a", "add a case");
const HELP: ConsoleIcon = console_icon(icons::HELP, theme::accent, HELP_KEY, "help");

impl Helper {
    /// The header on the raised surface. Full puts the app bar above the
    /// folder path, and `d` turns the folder row into the directory console;
    /// compact shares one row between them, and `d` takes that row over.
    pub(in crate::helper) fn draw_header(&mut self, frame: &mut Frame, area: Rect, now: Instant) {
        let layout = frame_layout(self.config_menu.compact);
        ui::fill(frame, area, theme::surface());
        // An eighth of the row above belongs to the canvas, as an eighth of
        // the one below belongs to the rule.
        frame.render_widget(
            Span::styled(
                ui::TOP_RULE.repeat(area.width as usize),
                Style::new().fg(theme::bg()),
            ),
            Rect { height: 1, ..area },
        );
        self.header_area = area;
        self.header_text.clear();
        let area = inset(area);
        let top = Rect {
            y: area.y + HEADER_PAD,
            height: 1,
            ..area
        };
        let path_row = Rect {
            y: top.y + layout.app_bar_rows,
            ..top
        };
        let directory = self.input_mode == InputMode::Directory;
        if layout.app_bar_rows > 0 {
            self.draw_full_app_bar(frame, top, now);
            self.dir_terminal.draw_path(frame, path_row, directory, now);
            if !directory {
                let folder = Rect {
                    width: path_row.width.min(self.dir_terminal.path_width() as u16),
                    ..path_row
                };
                self.header_text.push((HeaderItem::Folder, folder));
            }
            self.text_regions.push(top);
        } else if directory {
            self.dir_terminal.draw_path(frame, path_row, true, now);
        } else {
            self.draw_app_bar(frame, path_row, now);
        }
        self.text_regions.push(path_row);
    }

    /// Full layout's top row: `zch  v3.5.0` on the left, the loaded problem
    /// on the right. The folder path has its own row below, so the two never
    /// compete for width.
    fn draw_full_app_bar(&mut self, frame: &mut Frame, row: Rect, now: Instant) {
        let mut left = wordmark();
        left.push(Span::styled(
            format!("  v{}", env!("CARGO_PKG_VERSION")),
            Style::new().fg(theme::faint()),
        ));
        let left = Line::from(left);
        let right = self.problem_label(row, left.width(), now);
        let label = right.width() as u16;
        ui::row(frame, row, left, right);
        if self.active_problem.is_some() {
            let label = Rect {
                x: row.right().saturating_sub(label),
                width: label,
                ..row
            };
            self.header_text.push((HeaderItem::Problem, label));
        }
    }

    /// `zch   ~ › cp › round912` on the left, the loaded problem on the right.
    /// The current folder always shows: its parents go first, then the end
    /// of the problem's name. Only a folder name wider than half the row is
    /// cut too, so the problem keeps some room. Resting on either shows it
    /// whole.
    fn draw_app_bar(&mut self, frame: &mut Frame, row: Rect, now: Instant) {
        const GAP: u16 = 3;
        let left = Line::from(wordmark());
        let mark = left.width() as u16;
        let reserved = self.dir_terminal.folder_width().min(row.width as usize / 2);
        // The label keeps two cells clear by itself; the rest of the gap
        // is taken here.
        let taken = (mark + GAP * 2 - 2) as usize + reserved;
        let right = self.problem_label(row, taken, now);
        let label = right.width() as u16;
        let room = row.width.saturating_sub(mark + GAP * 2 + label);
        let folder = Rect {
            x: row.x + mark + GAP,
            width: room.min(self.dir_terminal.path_width() as u16),
            ..row
        };
        ui::row(frame, row, left, right);
        self.dir_terminal.draw_path(frame, folder, false, now);
        self.header_text.push((HeaderItem::Folder, folder));
        if self.active_problem.is_some() {
            let label = Rect {
                x: row.right().saturating_sub(label),
                width: label,
                ..row
            };
            self.header_text.push((HeaderItem::Problem, label));
        }
    }

    /// The loaded problem for the right end of `row`, clear of the `taken`
    /// cells on its left, with a dot that lights up once there is one. A new
    /// problem's name fades in.
    fn problem_label(&self, row: Rect, taken: usize, now: Instant) -> Line<'static> {
        let room = (row.width as usize).saturating_sub(taken + 4);
        match &self.active_problem {
            Some(problem) => {
                let arrive = self
                    .motion
                    .problem_at
                    .map_or(1.0, |at| anim::ease_out(at, anim::REVEAL, now));
                let p = theme::p();
                Line::from(vec![
                    Span::styled(
                        "● ",
                        Style::new().fg(theme::blend(p.faint, p.success, arrive)),
                    ),
                    Span::styled(
                        ui::truncate_revealing(
                            &problem.name,
                            room,
                            Rect {
                                x: row.right().saturating_sub(room as u16 + 2),
                                width: (room as u16 + 2).min(row.width),
                                ..row
                            },
                            "Problem",
                        ),
                        Style::new()
                            .fg(theme::blend(p.faint, p.text, arrive))
                            .bold(),
                    ),
                ])
            }
            None => Line::from(Span::styled(
                "no problem loaded",
                Style::new().fg(theme::faint()),
            )),
        }
    }

    /// The rule under the header doubles as the run's progress bar: it
    /// fills in the accent as cases finish (a soft shimmer while compiling),
    /// then flashes the outcome's colour and fades back to a plain line.
    pub(in crate::helper) fn draw_rule(&self, frame: &mut Frame, row: Rect, now: Instant) {
        let width = row.width as usize;
        let p = theme::p();
        let buf = frame.buffer_mut();
        let mut paint = |index: usize, color: ratatui::style::Color| {
            buf[(row.x + index as u16, row.y)]
                .set_symbol(ui::BOTTOM_RULE)
                .set_style(Style::new().fg(color).bg(theme::surface()));
        };

        if self.running {
            let filled = (self.motion.progress * width as f32).round() as usize;
            for index in 0..width {
                if index < filled {
                    paint(index, theme::accent());
                } else {
                    paint(index, theme::border());
                }
            }
            let compiling = self.run_progress.current.is_none() && self.run_progress.done == 0;
            if compiling && anim::enabled() {
                // A short band sweeping across while there is nothing to count.
                let t = (now
                    .saturating_duration_since(self.motion.epoch)
                    .as_secs_f32()
                    / 1.4)
                    .fract();
                let band = (width as f32 * 0.18).max(6.0);
                let center = -band + t * (width as f32 + band * 2.0);
                for index in 0..width {
                    let strength = 1.0 - ((index as f32 - center).abs() / band).min(1.0);
                    if strength > 0.05 {
                        paint(index, theme::blend(p.border, p.accent, strength));
                    }
                }
            }
            return;
        }

        if let Some((tone, since)) = self.motion.flash
            && anim::active(since, anim::FLASH, now)
        {
            let t = anim::ease_out(since, anim::FLASH, now);
            let color = theme::blend(tone.rgb(), p.border, t);
            for index in 0..width {
                paint(index, color);
            }
            return;
        }
        for index in 0..width {
            paint(index, theme::border());
        }
    }

    pub(in crate::helper) fn submissions_viewport(&self) -> usize {
        match self.submissions_area.height {
            0 => SUBMISSION_VIEWPORT,
            // Without the title bar.
            rows => rows as usize - 1,
        }
    }

    fn submissions_max_scroll(&self) -> usize {
        self.submissions
            .len()
            .saturating_sub(self.submissions_viewport())
    }

    /// Wheel scrolling inside the submissions rows (hovered area only).
    pub(in crate::helper) fn scroll_submissions(&mut self, down: bool) {
        let max_scroll = self.submissions_max_scroll();
        if down {
            self.submission_scroll = (self.submission_scroll + 1).min(max_scroll);
        } else {
            self.submission_scroll = self.submission_scroll.saturating_sub(1);
        }
        self.submissions_scrollbar_drag = None;
    }

    pub(in crate::helper) fn begin_submissions_scrollbar_drag(&mut self, position: Position) {
        if let Some((drag, scroll)) = ScrollbarDrag::begin(
            self.submissions_scrollbar_area,
            true,
            self.submissions_max_scroll(),
            self.submission_scroll,
            position,
        ) {
            self.submissions_scrollbar_drag = Some(drag);
            self.submission_scroll = scroll;
        }
    }

    /// What can be done now, as the help lists it first.
    fn action_keys(&self) -> Keys {
        match self.input_mode {
            InputMode::DeleteSelect => DELETE_KEYS,
            InputMode::Normal if self.running => RUNNING_KEYS,
            InputMode::Normal if self.active_problem.is_none() => &[],
            InputMode::Normal if self.session_waits() => SESSION_KEYS,
            InputMode::Normal if self.tc_list.testcases.is_empty() => EMPTY_KEYS,
            InputMode::Normal => CASE_KEYS,
            _ => &[],
        }
    }

    /// Whether an interactive program is running that can be typed to.
    fn session_waits(&self) -> bool {
        self.tc_list.testcases.is_empty()
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.alive && !s.stopping)
    }

    /// The footer goes on upwards: a title bar that says how many are still
    /// out, then on a quieter ground one row per submission, newest first: its state glyph and problem, what the judge
    /// says, and how long so far while it is out.
    pub(in crate::helper) fn draw_submissions(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        now: Instant,
    ) {
        self.submissions_area = area;
        self.submissions_scrollbar_area = Rect::default();
        if area.is_empty() {
            self.submissions_scrollbar_drag = None;
            return;
        }

        let total = self.submissions.len();
        let judging = self.submissions.iter().filter(|s| !s.done()).count();
        let count = match judging {
            0 => format!("{total} done"),
            n => format!("{n} judging · {} done", total - n),
        };
        let title_bar = Rect { height: 1, ..area };
        ui::fill(frame, title_bar, theme::surface());
        ui::row(
            frame,
            inset(title_bar),
            Line::styled("Submissions", Style::new().fg(theme::muted()).bold()),
            Line::styled(count, Style::new().fg(theme::faint())),
        );

        let area = Rect {
            y: area.y + 1,
            height: area.height - 1,
            ..area
        };
        ui::fill(frame, area, theme::submissions());
        let rows = inset(area);
        self.text_regions.push(rows);
        let max_scroll = self.submissions_max_scroll();
        self.submission_scroll = self.submission_scroll.min(max_scroll);
        let labels = self.submissions.iter().map(|s| s.label.width());
        let label_width = labels.max().unwrap_or(0).min(rows.width as usize / 3);
        let shown = self.submissions.iter().rev().skip(self.submission_scroll);
        for (row, submission) in rows.rows().zip(shown) {
            self.draw_submission(frame, row, submission, label_width, now);
        }

        if max_scroll > 0 {
            // At the edge of the screen, like the cases' own.
            let scrollbar_area = Rect {
                x: area.right() - 1,
                width: 1,
                ..area
            };
            self.submissions_scrollbar_area = scrollbar_area;
            let mut state = ScrollbarState::new(max_scroll).position(self.submission_scroll);
            frame.render_stateful_widget(
                scrollbar(ScrollbarOrientation::VerticalRight),
                scrollbar_area,
                &mut state,
            );
        } else {
            self.submissions_scrollbar_drag = None;
        }
    }

    /// The name in a column of `label_width`, the status in the next, and the
    /// clock at the right end. Once it is judged, only the glyph and the
    /// verdict keep their colour. What had to be cut is a double-click away.
    fn draw_submission(
        &self,
        frame: &mut Frame,
        row: Rect,
        submission: &Submission,
        label_width: usize,
        now: Instant,
    ) {
        let (name_color, status_color, clock) = if submission.done() {
            (theme::muted(), submission.tone.color(), String::new())
        } else {
            let elapsed = now.saturating_duration_since(submission.started);
            (theme::text(), theme::muted(), format_elapsed(elapsed))
        };
        let name = ui::truncate(&submission.label, label_width);
        let pad = " ".repeat(label_width.saturating_sub(name.width()));
        let clock_room = match clock.width() {
            0 => 0,
            width => width + 2,
        };
        // Besides them: the glyph and a space, and the gap between the columns.
        let room = (row.width as usize).saturating_sub(2 + label_width + 3 + clock_room);
        let status = ui::truncate(&submission.message, room);
        if name != submission.label || status != submission.message {
            ui::reveal(
                row,
                "Submission",
                &format!("{}\n{}", submission.label, submission.message),
            );
        }
        let left = Line::from(vec![
            Span::styled(
                format!("{} ", submission.tone.glyph(self.motion.epoch, now)),
                Style::new().fg(submission.tone.color()).bold(),
            ),
            Span::styled(format!("{name}{pad}   "), Style::new().fg(name_color)),
            Span::styled(status, Style::new().fg(status_color)),
        ]);
        let right = Line::from(Span::styled(clock, Style::new().fg(theme::faint())));
        ui::row(frame, row, left, right);
    }

    /// The console: a segment in the mode's colour, the latest message, and
    /// on the right the icons, with the buttons in words before them. While
    /// the pointer is on one of them, or on a button anywhere else, its name
    /// is in the message's place.
    pub(in crate::helper) fn draw_console(&mut self, frame: &mut Frame, row: Rect, now: Instant) {
        ui::fill(frame, row, theme::surface());
        let (mode, mode_rgb) = self.mode_badge();
        let mode_color = theme::paint(mode_rgb);
        let mut left = vec![
            Span::styled(
                format!(" {mode} "),
                Style::new().fg(theme::bg()).bg(mode_color).bold(),
            ),
            Span::styled(
                SEGMENT_END,
                Style::new().fg(mode_color).bg(theme::surface()),
            ),
            Span::raw(" "),
        ];
        let prefix: usize = left.iter().map(Span::width).sum();

        let icons = self.console_icons();
        let icons_width = icons.len() as u16 * (ui::ICON_WIDTH + ui::ICON_GAP);
        // The last icon itself is in line with the page, so the blank cell
        // after it reaches into the gutter.
        let icons_area = Rect {
            x: row.right().saturating_sub(icons_width + ui::GUTTER - 1),
            width: icons_width,
            ..row
        };
        let room = (icons_area.x - row.x).saturating_sub(prefix as u16);
        let words = self.console_words();
        let words = fit_words(&words, room as usize);
        let words_width = words_width(words) as u16;
        let words_area = Rect {
            x: icons_area.x - words_width,
            width: words_width,
            ..row
        };
        draw_words(frame, words_area, words);
        draw_icons(frame, icons_area, &icons);

        // The message has whatever they leave, but for the blank cell before
        // the first of them.
        let message_room = room.saturating_sub(words_width + 1) as usize;
        let left_area = Rect {
            width: prefix as u16 + message_room as u16,
            ..row
        };
        // A selection that is being dragged goes on over the message.
        if let Some(name) = ui::pointed_name(message_room).filter(|_| self.text_selection.is_none())
        {
            left.push(Span::styled(name, Style::new().fg(theme::muted())));
            frame.render_widget(Line::from(left), left_area);
            return;
        }
        let (message, elapsed) = self.status.line(message_room, self.motion.epoch, now);
        let mut message_width = message.width();
        // The text is the span after the glyph; when it was cut, the whole
        // message is a double-click away.
        if let Some(notice) = self.status.current()
            && message
                .spans
                .get(1)
                .is_some_and(|text| text.content != notice.text)
        {
            ui::reveal(
                Rect {
                    x: row.x + prefix as u16,
                    width: message_width as u16,
                    ..row
                },
                "Message",
                &notice.text,
            );
        }
        left.extend(message.spans);
        if !elapsed.spans.is_empty() {
            message_width += 2 + elapsed.width();
            left.push(Span::raw("  "));
            left.extend(elapsed.spans);
        }

        frame.render_widget(Line::from(left), left_area);
        self.text_regions.push(Rect {
            x: row.x + prefix as u16,
            width: message_width as u16,
            ..row
        });
    }

    fn mode_badge(&self) -> (String, theme::Rgb) {
        if self.show_help {
            return ("HELP".to_string(), theme::p().accent);
        }
        self.mode_name()
    }

    /// The mode under any help sheet: its name and colour.
    pub(in crate::helper) fn mode_name(&self) -> (String, theme::Rgb) {
        let p = theme::p();
        if self.pane_dialog.is_some() {
            return ("VIEW".to_string(), p.accent);
        }
        if self.show_changelog {
            return ("WHAT'S NEW".to_string(), p.accent);
        }
        if self.show_log {
            return ("MESSAGES".to_string(), p.accent);
        }
        let position = || {
            format!(
                "{}/{}",
                self.tc_list.active_area + 1,
                self.tc_list.testcases.len()
            )
        };
        match self.input_mode {
            InputMode::Normal => ("NORMAL".to_string(), p.accent),
            InputMode::Editing => (format!("EDIT {}", position()), p.success),
            InputMode::DeleteSelect => (format!("DELETE {}", position()), p.error),
            InputMode::ConfirmDelete => ("DELETE".to_string(), p.error),
            InputMode::ConfirmRevert => ("ORIGINALS".to_string(), p.warning),
            InputMode::Directory if self.dir_terminal.removal().is_some() => {
                ("REMOVE".to_string(), p.error)
            }
            InputMode::Directory => ("CONSOLE".to_string(), p.info),
            InputMode::Config => ("CONFIG".to_string(), p.warning),
            InputMode::ConfirmSubmit => ("SUBMIT".to_string(), p.purple),
            InputMode::ConfirmQuit => ("QUIT".to_string(), p.warning),
            InputMode::Session => ("SESSION".to_string(), p.info),
        }
    }

    /// The icons at the right end of the console, help last unless it is
    /// open. `None` keeps the cells of one free, so that nothing shifts.
    fn console_icons(&self) -> Vec<Option<ConsoleIcon>> {
        let mut icons = Vec::new();
        if self.input_mode == InputMode::Normal
            && self.open_sheet().is_none()
            && self.active_problem.is_some()
            && !self.session_waits()
        {
            icons.extend(if self.running {
                [Some(STOP), None, None]
            } else if self.tc_list.testcases.is_empty() {
                [Some(RUN), Some(SUBMIT), Some(ADD)]
            } else {
                [Some(RUN_ALL), Some(SUBMIT), Some(ADD)]
            });
        }
        if !self.show_help {
            icons.push(Some(HELP));
        }
        icons
    }

    /// What has no icon: the way out of a mode where letters are text, and
    /// the buttons of deleting and of a live session.
    fn console_words(&self) -> Vec<Word> {
        let quiet = theme::button();
        if let Some(exit) = self.typing_exit() {
            return vec![("Esc", exit, quiet)];
        }
        if self.open_sheet().is_some() {
            return Vec::new();
        }
        let (keys, colors): (Keys, &[Color]) = match self.input_mode {
            InputMode::DeleteSelect => (DELETE_KEYS, &[theme::error(), quiet]),
            InputMode::Normal if self.session_waits() => (
                SESSION_KEYS,
                &[theme::accent(), theme::error(), theme::accent()],
            ),
            _ => return Vec::new(),
        };
        keys.iter()
            .zip(colors)
            .map(|(&(key, label), &color)| (key, label, color))
            .collect()
    }

    /// How to leave a mode where letters are text.
    fn typing_exit(&self) -> Option<&'static str> {
        // The command line goes on under its list, a step further from Esc.
        if self.open_sheet().is_some_and(|sheet| sheet != Sheet::List) {
            return None;
        }
        match self.input_mode {
            InputMode::Editing => Some("Esc to save"),
            InputMode::Directory => Some("Esc to close"),
            InputMode::Session => Some("Esc to go back"),
            _ => None,
        }
    }

    /// The keys of the mode under any help sheet: what the help sheet lists.
    pub(in crate::helper) fn mode_keys(&self) -> Vec<(&'static str, &'static str)> {
        if self.pane_dialog.is_some() {
            return vec![
                ("↑↓", "scroll"),
                ("←→", "pan"),
                ("PgUp/PgDn", "page"),
                ("Esc", "close"),
            ];
        }
        if self.show_changelog {
            return vec![("↑↓", "scroll"), ("PgUp/PgDn", "page"), ("Esc", "close")];
        }
        if self.show_log {
            return vec![("Esc", "close")];
        }
        match self.input_mode {
            InputMode::Normal => {
                let mut keys = self.action_keys().to_vec();
                if self.active_problem.is_some() && !self.running && !self.session_waits() {
                    keys.extend([("e", "edit"), ("x", "delete")]);
                    if self.originals_to_restore().is_some() {
                        keys.push(("o", "originals"));
                    }
                }
                keys.extend(GENERAL_KEYS);
                keys
            }
            InputMode::Editing if self.adding_case => {
                vec![("Tab", "input ⇄ expected"), ("Esc", "save")]
            }
            InputMode::Editing => vec![("Tab/⇧Tab", "pane"), ("Esc", "save")],
            InputMode::DeleteSelect => {
                let mut keys = vec![("Tab/⇧Tab", "select")];
                keys.extend(DELETE_KEYS);
                keys
            }
            InputMode::ConfirmDelete => vec![("Enter", "delete"), ("Esc", "back")],
            InputMode::ConfirmRevert => vec![("Enter", "replace"), ("Esc", "keep")],
            InputMode::Directory if self.dir_terminal.removal().is_some() => {
                vec![("Enter", "remove"), ("Esc", "keep")]
            }
            InputMode::Directory if self.dir_terminal.listing.is_some() => vec![
                ("Enter", "run"),
                ("Tab", "complete"),
                ("↑↓", "history"),
                ("PgUp/PgDn", "page"),
                ("Esc", "close list"),
            ],
            InputMode::Directory => vec![
                ("Enter", "run"),
                ("Tab", "complete"),
                ("↑↓", "history"),
                ("Esc", "close"),
            ],
            InputMode::Config => self.config_menu.key_hints().to_vec(),
            InputMode::ConfirmSubmit => vec![("Enter", "submit"), ("Esc", "cancel")],
            InputMode::ConfirmQuit => vec![("Enter", "quit anyway"), ("Esc", "stay")],
            InputMode::Session => vec![
                ("Enter", "send"),
                ("Ctrl-D", "EOF"),
                ("Ctrl-C", "interrupt"),
                ("PgUp/PgDn", "scroll"),
                ("Esc", "back"),
            ],
        }
    }
}

/// The line that sits on the footer, always plain. The rest of its row is the
/// blank canvas below the cases.
pub(super) fn draw_footer_rule(frame: &mut Frame, row: Rect) {
    frame.render_widget(
        Span::styled(
            ui::BOTTOM_RULE.repeat(row.width as usize),
            Style::new().fg(theme::border()).bg(theme::bg()),
        ),
        row,
    );
}

/// The cells `words` take as a row of buttons.
fn words_width(words: &[Word]) -> usize {
    let buttons = words.iter().map(|(_, label, _)| ui::button_width(label));
    let gaps = words.len().saturating_sub(1) * ui::BUTTON_GAP as usize;
    buttons.map(usize::from).sum::<usize>() + gaps
}

/// The words that fit in `width`: they drop from the right, and there may be
/// none left.
fn fit_words(words: &[Word], width: usize) -> &[Word] {
    let fits = |count: &usize| words_width(&words[..*count]) <= width;
    let count = (0..=words.len()).rev().find(fits).unwrap_or(0);
    &words[..count]
}

/// ` confirm    cancel `, each pressing its key.
fn draw_words(frame: &mut Frame, row: Rect, words: &[Word]) {
    let mut x = row.x;
    for (key, label, color) in words {
        let area = Rect {
            x,
            width: ui::button_width(label),
            ..row
        }
        .intersection(row);
        ui::key_button(frame, area, key, label, *color);
        x += area.width + ui::BUTTON_GAP;
    }
}

/// The icons from the left end of `row`, each after a blank cell and pressing
/// its key.
fn draw_icons(frame: &mut Frame, row: Rect, icons: &[Option<ConsoleIcon>]) {
    let pitch = (ui::ICON_GAP + ui::ICON_WIDTH) as usize;
    for (x, icon) in (row.x + ui::ICON_GAP..).step_by(pitch).zip(icons) {
        let Some(icon) = icon else { continue };
        let area = Rect {
            x,
            width: ui::ICON_WIDTH,
            ..row
        };
        let lit = ui::hovered(area);
        let (color, ground) = ((icon.color)(), theme::surface());
        ui::icon(frame.buffer_mut(), area, icon.icon, color, ground, lit);
        if let Some(press) = ui::hinted_key(icon.key) {
            ui::press_area(area, press);
        }
        if lit {
            ui::set_pointed_name(icon.name, icon.key);
            // The paper plane is wider than the other icons, so its box goes
            // on for half a cell to keep it in the middle. The fill is the
            // background, as in the box, so that no seam shows between them.
            if icon.icon == icons::SUBMIT {
                let after = Rect {
                    x: area.right(),
                    width: ui::ICON_GAP,
                    ..area
                };
                let edge = Span::styled("▐", Style::new().fg(ground).bg(color));
                frame.render_widget(edge, after);
            }
        }
    }
}

/// The header's wordmark: `zch` on a pill tinted with the theme's signature
/// colour, each letter taking its own stop of the splash gradient. It echoes
/// the splash logo in one row.
fn wordmark() -> Vec<Span<'static>> {
    let p = theme::p();
    let pill = theme::paint(theme::mix(p.surface, p.signature[0], 0.22));
    let mut spans = vec![
        Span::styled("", Style::new().fg(pill)),
        Span::styled(" ", Style::new().bg(pill)),
    ];
    for (index, letter) in ["z", "c", "h"].into_iter().enumerate() {
        let color = theme::gradient(&p.signature, index as f32 / 2.0);
        spans.push(Span::styled(
            letter,
            Style::new().fg(theme::paint(color)).bg(pill).bold(),
        ));
    }
    spans.push(Span::styled(" ", Style::new().bg(pill)));
    spans.push(Span::styled("", Style::new().fg(pill)));
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_drop_from_the_right_and_can_vanish() {
        let word = |key, label| (key, label, Color::Reset);
        let words = [word("r", "run"), word("s", "submit"), word("e", "edit")];
        // " run    submit "
        assert_eq!(fit_words(&words, 200), words);
        assert_eq!(words_width(&words[..2]), 15);
        assert_eq!(fit_words(&words, 15), &words[..2]);
        assert_eq!(fit_words(&words, 14), &words[..1]);
        assert!(fit_words(&words, 4).is_empty());
    }
}
