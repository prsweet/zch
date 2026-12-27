use std::collections::HashMap;

use ratatui::{
    Frame,
    crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph, ScrollbarOrientation, ScrollbarState},
};
use ratatui_textarea::{CursorMove, TextArea};

use crate::{
    components::{
        ScrollbarDrag, icons, scroll_to_show, scrollbar, step_wrapped,
        theme::{self, ThemeName},
        ui,
    },
    core::{Language, UserConfig, std_from_flag},
};

/// The flags list is a normal fixed-height list box: adding tags never
/// resizes the sheet, and the wheel scrolls the viewport instead of walking
/// the selection.
const FLAG_ROWS: usize = 6;
/// Fixed content rows in the sheet body: language, compile flags label, add
/// row, theme, compact, editor, its explanation line, and the Codeforces line.
const FIXED_ROWS: usize = 8;
/// Blank rows between the six groups when the sheet has full height.
const GAP_ROWS: usize = 5;
/// Ideal body height: one blank row between fields and all flag rows visible.
const BODY_ROWS: u16 = (FIXED_ROWS + GAP_ROWS + FLAG_ROWS) as u16;

/// Row positions inside the config sheet body for a given height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SheetRows {
    language: u16,
    flags_label: u16,
    list: u16,
    list_height: usize,
    add: u16,
    error: u16,
    theme: u16,
    compact: u16,
    editor: u16,
    submits: u16,
}

/// Lay out the config sheet inside `body`. Blank rows give way before the
/// flag list shrinks, while an active error always keeps its row under the
/// add row so it never overlaps `theme`.
fn sheet_rows(body: Rect, has_error: bool) -> SheetRows {
    let height = body.height as usize;
    let min_after_add = usize::from(has_error);
    let list_height = height
        .saturating_sub(FIXED_ROWS + min_after_add)
        .min(FLAG_ROWS);
    let mut blanks = height.saturating_sub(FIXED_ROWS + list_height + min_after_add);
    let mut take_gap = || {
        if blanks > 0 {
            blanks -= 1;
            1
        } else {
            0
        }
    };
    // Spend gaps so the error row stays in place whenever there is room.
    let after_add = if has_error { 1 } else { take_gap() };
    let after_lang = take_gap();
    let after_editor = take_gap();
    let after_compact = take_gap();
    let after_theme = take_gap();

    let mut y = body.y;
    let language = y;
    y = y.saturating_add(1 + after_lang);
    let flags_label = y;
    y = y.saturating_add(1);
    let list = y;
    y = y.saturating_add(list_height as u16);
    let add = y;
    y = y.saturating_add(1);
    let error = y;
    y = y.saturating_add(after_add);
    let theme = y;
    y = y.saturating_add(1 + after_theme);
    let compact = y;
    y = y.saturating_add(1 + after_compact);
    let editor = y;
    y = y.saturating_add(2 + after_editor);
    let submits = y;

    SheetRows {
        language,
        flags_label,
        list,
        list_height,
        add,
        error,
        theme,
        compact,
        editor,
        submits,
    }
}

pub struct ConfigMenu {
    pub language: Language,
    pub flags: Vec<String>,
    pub flags_by_language: HashMap<Language, Vec<String>>,
    pub draft: TextArea<'static>,
    pub active_field: usize,
    pub error: Option<String>,
    pub flag_cursor: usize,
    flag_scroll: usize,
    manual_scroll: bool,
    flags_area: ratatui::layout::Rect,
    flags_scrollbar_area: ratatui::layout::Rect,
    flags_scroll_drag: Option<ScrollbarDrag>,
    /// Asking whether to remove the flag at `flag_cursor`.
    confirming: bool,
    /// What a click does where, as drawn last; later ones are on top.
    clicks: Vec<(Rect, Click)>,
    pub theme: ThemeName,
    pub compact: bool,
    /// The editor command, one line.
    editor: TextArea<'static>,
    /// The config the menu was opened with.
    base: UserConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Click {
    /// Go to a field.
    Field(usize),
    /// Go to a field and press an arrow on it.
    Step(usize, KeyCode),
    /// Ask about removing a flag.
    Remove(usize),
    /// The blank cell before a button: a click there missed it.
    Missed,
}

/// Fields in Tab order: language, compile flags, theme, compact, editor.
const FIELDS: usize = 5;
const THEME_FIELD: usize = 2;
const COMPACT_FIELD: usize = 3;
const EDITOR_FIELD: usize = 4;

/// The colour the config sheet and its console badge share.
fn sheet_tone() -> theme::Rgb {
    theme::p().warning
}

impl ConfigMenu {
    pub fn new(config: &UserConfig) -> Self {
        let mut flags_by_language = config.flags_by_language.clone();
        let flags = flags_by_language
            .entry(config.language)
            .or_insert_with(|| config.extra_flags.clone())
            .clone();
        let mut editor = TextArea::new(vec![config.editor.clone()]);
        editor.move_cursor(CursorMove::End);
        Self {
            language: config.language,
            flag_cursor: flags.len().saturating_sub(1),
            flags,
            flags_by_language,
            draft: TextArea::default(),
            active_field: 0,
            error: None,
            flag_scroll: 0,
            manual_scroll: false,
            flags_area: ratatui::layout::Rect::default(),
            flags_scrollbar_area: ratatui::layout::Rect::default(),
            flags_scroll_drag: None,
            confirming: false,
            clicks: Vec::new(),
            theme: config.theme,
            compact: config.compact,
            editor,
            base: config.clone(),
        }
    }

    /// What is typed in the editor field, or the default when it is blank.
    fn editor_text(&self) -> String {
        match self.editor.lines().join("").trim() {
            "" => crate::core::DEFAULT_EDITOR.to_string(),
            command => command.to_string(),
        }
    }

    pub fn to_config(&self) -> UserConfig {
        let mut flags_by_language = self.flags_by_language.clone();
        flags_by_language.insert(self.language, self.flags.clone());
        UserConfig {
            language: self.language,
            extra_flags: self.flags.clone(),
            flags_by_language,
            theme: self.theme,
            compact: self.compact,
            editor: self.editor_text(),
            // Settings the menu does not edit are kept as they were.
            ..self.base.clone()
        }
    }

    /// Undo the live previews: back to the look the menu was opened with.
    pub fn revert_preview(&mut self) {
        theme::set(self.base.theme);
        self.compact = self.base.compact;
    }

    /// Whether the compact layout field currently owns keyboard arrows.
    pub fn on_compact_field(&self) -> bool {
        self.active_field == COMPACT_FIELD && !self.confirming
    }

    /// Forget last frame's mouse areas (for example while the terminal is too
    /// small to draw the sheet).
    pub fn clear_clicks(&mut self) {
        self.clicks.clear();
        self.flags_area = Rect::default();
        self.flags_scrollbar_area = Rect::default();
        self.flags_scroll_drag = None;
    }

    fn switch_language(&mut self, language: Language) {
        if language == self.language {
            return;
        }
        if !self.draft.is_empty() && !self.commit_draft() {
            return;
        }
        self.flags_by_language
            .insert(self.language, self.flags.clone());
        self.language = language;
        self.flags = self
            .flags_by_language
            .get(&language)
            .cloned()
            .unwrap_or_default();
        self.flag_cursor = self.flags.len().saturating_sub(1);
        self.flag_scroll = 0;
        self.manual_scroll = false;
        self.draft = TextArea::default();
        self.error = None;
        self.confirming = false;
    }

    /// The visible rows of the flags list. Falls back to the designed height
    /// before the first draw.
    fn flag_viewport(&self) -> usize {
        if self.flags_area.height > 0 {
            self.flags_area.height as usize
        } else {
            FLAG_ROWS
        }
    }

    fn ensure_flag_visible_with(&mut self, visible: usize) {
        if self.flags.is_empty() {
            self.flag_cursor = 0;
            self.flag_scroll = 0;
            return;
        }
        self.flag_cursor = self.flag_cursor.min(self.flags.len() - 1);
        self.flag_scroll = scroll_to_show(
            self.flag_cursor,
            self.flag_scroll,
            visible.max(1),
            self.flags.len(),
        );
    }

    /// A flag that takes a value owns the bare tag right after it; deleting
    /// either one removes the pair, never a dangling flag.
    fn flag_delete_range(&self, index: usize) -> (usize, usize) {
        if !self.flags[index].starts_with('-') {
            if index > 0 && takes_value(&self.flags[index - 1]) {
                return (index - 1, index + 1);
            }
            return (index, index + 1);
        }
        if takes_value(&self.flags[index])
            && index + 1 < self.flags.len()
            && !self.flags[index + 1].starts_with('-')
        {
            return (index, index + 2);
        }
        (index, index + 1)
    }

    fn remove_selected_flag(&mut self) {
        if self.flags.is_empty() {
            self.confirming = false;
            return;
        }
        let index = self.flag_cursor.min(self.flags.len() - 1);
        let (start, end) = self.flag_delete_range(index);
        self.flags.drain(start..end);
        self.flag_cursor = start.min(self.flags.len().saturating_sub(1));
        self.confirming = false;
        self.error = None;
        self.manual_scroll = false;
        self.ensure_flag_visible_with(self.flag_viewport());
    }

    /// The keys the console bar shows while the config menu owns the input.
    pub fn key_hints(&self) -> &'static [(&'static str, &'static str)] {
        const REMOVE: (&str, &str) = ("×", "click to remove a flag");
        const FIELD: (&str, &str) = ("Tab", "field");
        const CLOSE: (&str, &str) = ("Esc", "close");
        if self.confirming {
            return &[("Enter", "remove"), ("Esc", "cancel")];
        }
        match self.active_field {
            0 => &[("←→", "language"), FIELD, REMOVE, CLOSE],
            THEME_FIELD => &[("←→", "theme"), FIELD, REMOVE, CLOSE],
            COMPACT_FIELD => &[("←→", "on/off"), FIELD, REMOVE, CLOSE],
            EDITOR_FIELD => &[("type", "command"), FIELD, REMOVE, CLOSE],
            _ => &[("Enter", "add"), FIELD, REMOVE, CLOSE],
        }
    }

    /// ```text
    /// ▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔
    ///    Config                         close
    ///
    ///    language        ‹ C++ ›
    ///
    ///    compile flags                3 flags
    ///      -std=c++20
    ///      -O2
    ///    ❯ add a flag
    ///
    ///    theme           ‹ prsweet ›  ●●●●●
    ///
    ///    compact         ‹ off ›
    ///
    ///    editor          zed
    ///    opens problems with zed -a <file>
    ///
    ///    submits as Codeforces language 89
    /// ```
    pub fn draw(&mut self, frame: &mut Frame, area: Rect, opened: f32) {
        // While it asks about a flag, the answers are the buttons there.
        let esc = if self.confirming { "" } else { "close" };
        self.clicks.clear();
        let tone = sheet_tone();
        let focus = theme::paint(tone);
        let body = ui::sheet(frame, area, "Config", tone, esc, BODY_ROWS, opened);
        if body.height < 3 || body.width < 24 {
            return;
        }

        let rows = sheet_rows(body, self.error.is_some());
        let list_height = rows.list_height;
        if list_height > 0 {
            self.flag_scroll = self
                .flag_scroll
                .min(self.flags.len().saturating_sub(list_height));
            if !self.manual_scroll {
                self.ensure_flag_visible_with(list_height);
            }
        }

        let rail = |frame: &mut Frame, y: u16, height: u16, color: Color| {
            for row in y..y.saturating_add(height).min(body.bottom()) {
                frame.buffer_mut()[(body.x, row)]
                    .set_symbol(icons::RAIL)
                    .set_style(Style::new().fg(color));
            }
        };
        let label = |active: bool, color: Color| {
            if active {
                Style::new().fg(color).bold()
            } else {
                Style::new().fg(theme::muted())
            }
        };
        let inner = |y: u16| Rect {
            x: body.x + 2,
            y,
            width: body.width.saturating_sub(2),
            height: 1,
        };

        // Language.
        let y = rows.language;
        let lang_active = self.active_field == 0;
        if lang_active {
            rail(frame, y, 1, focus);
        }
        self.clicks.push((inner(y), Click::Field(0)));
        frame.render_widget(
            Paragraph::new(Line::from(vec![Span::styled(
                format!("{:<16}", "language"),
                label(lang_active, focus),
            )])),
            inner(y),
        );
        let value_area = Rect {
            x: body.x + 18,
            width: body.width.saturating_sub(18),
            ..inner(y)
        };
        self.stepper(frame, value_area, 0, self.language.label());

        // Flags: label, list, add row.
        let y = rows.flags_label;
        let flags_active = self.active_field == 1;
        let confirming = self.confirming;
        let flags_color = if confirming { theme::error() } else { focus };
        if flags_active {
            rail(frame, y, 2 + list_height as u16, flags_color);
        }
        let count = match (confirming, self.flags.len()) {
            (true, _) => "remove it?".to_string(),
            (_, 0) => String::new(),
            (_, 1) => "1 flag".to_string(),
            (_, n) => format!("{n} flags"),
        };
        ui::row(
            frame,
            inner(y),
            Line::from(Span::styled(
                "compile flags",
                label(flags_active || confirming, flags_color),
            )),
            Line::from(Span::styled(
                count,
                Style::new().fg(if confirming {
                    theme::error()
                } else {
                    theme::faint()
                }),
            )),
        );

        let list_area = Rect {
            x: body.x + 2,
            y: rows.list,
            width: body.width.saturating_sub(2),
            height: list_height as u16,
        };
        self.flags_area = list_area;
        self.clicks.push((
            Rect {
                y: rows.flags_label,
                height: list_area.height + 2,
                ..list_area
            }
            .intersection(body),
            Click::Field(1),
        ));
        self.flags_scrollbar_area = Rect::default();
        if list_height > 0 {
            if self.flags.is_empty() {
                frame.render_widget(
                    Paragraph::new(Span::styled(
                        "  none — nothing is added behind your back",
                        Style::new().fg(theme::faint()),
                    )),
                    Rect {
                        height: 1,
                        ..list_area
                    },
                );
            } else {
                let needs_scrollbar = self.flags.len() > list_height;
                let width = list_area.width.saturating_sub(u16::from(needs_scrollbar));
                let rows = Rect { width, ..list_area };
                let end = (self.flag_scroll + list_height).min(self.flags.len());
                for index in self.flag_scroll..end {
                    let selected = index == self.flag_cursor;
                    let (marker, style) = if confirming && selected {
                        ("✗ ", Style::new().fg(theme::error()).bold())
                    } else {
                        ("  ", Style::new().fg(theme::text()))
                    };
                    // A value that belongs to the flag above reads as its argument.
                    let value = !self.flags[index].starts_with('-');
                    let indent = if value { "    " } else { "" };
                    let line = Line::from(vec![
                        Span::styled(marker, style),
                        Span::raw(indent),
                        Span::styled(
                            self.flags[index].clone(),
                            if value && !selected {
                                Style::new().fg(theme::muted())
                            } else {
                                style
                            },
                        ),
                    ]);
                    let row = Rect {
                        y: rows.y + (index - self.flag_scroll) as u16,
                        height: 1,
                        ..rows
                    };
                    // The way to remove it.
                    let cross = Rect {
                        x: row.right().saturating_sub(3),
                        width: 3.min(row.width),
                        ..row
                    };
                    if confirming {
                        ui::row(frame, row, line, Line::default());
                        continue;
                    }
                    // The flag ends before the button and its blank cell.
                    let bar = ui::icon_bar(cross);
                    let text = Rect {
                        width: bar.x.saturating_sub(row.x),
                        ..row
                    };
                    ui::row(frame, text, line, Line::default());
                    ui::word_button(
                        frame.buffer_mut(),
                        cross,
                        "×",
                        theme::error(),
                        theme::surface(),
                        ("remove this flag", ""),
                    );
                    self.clicks.push((bar, Click::Missed));
                    self.clicks.push((cross, Click::Remove(index)));
                }

                if needs_scrollbar {
                    let scrollbar_area = Rect {
                        x: list_area.right().saturating_sub(1),
                        width: 1,
                        ..list_area
                    };
                    self.flags_scrollbar_area = scrollbar_area;
                    let mut state = ScrollbarState::new(self.flags.len() - list_height)
                        .position(self.flag_scroll);
                    frame.render_stateful_widget(
                        scrollbar(ScrollbarOrientation::VerticalRight),
                        scrollbar_area,
                        &mut state,
                    );
                } else {
                    self.flags_scroll_drag = None;
                }
            }
        } else {
            self.flags_scroll_drag = None;
        }

        let y = rows.add;
        if y < body.bottom() && confirming {
            let ask = ui::Ask {
                title: "",
                tone: theme::p().error,
                cancel: "Cancel",
                action: "Remove",
            };
            ui::ask_buttons(frame, inner(y), &ask);
        } else if y < body.bottom() {
            let typing = flags_active && !confirming;
            frame.render_widget(
                Paragraph::new(Span::styled(
                    format!("{} ", icons::PROMPT),
                    Style::new().fg(if typing { focus } else { theme::faint() }),
                )),
                Rect {
                    width: 2,
                    ..inner(y)
                },
            );
            // Clear of the button that adds what is typed.
            let add = if typing && !self.draft.is_empty() {
                ui::button_width("Add") + ui::BUTTON_GAP
            } else {
                0
            };
            let text_area = Rect {
                x: body.x + 4,
                width: body.width.saturating_sub(4 + add),
                ..inner(y)
            };
            self.draft.set_style(Style::new().fg(theme::text()));
            self.draft.set_block(Block::default());
            self.draft.set_cursor_line_style(Style::new());
            self.draft
                .set_selection_style(Style::new().fg(theme::text()).bg(ui::hover()));
            self.draft
                .set_placeholder_text("add a flag, e.g. -O2 or -std=c++20");
            self.draft
                .set_placeholder_style(Style::new().fg(theme::faint()));
            self.draft.set_cursor_style(if typing {
                Style::new().add_modifier(Modifier::REVERSED)
            } else {
                Style::new()
            });
            frame.render_widget(&self.draft, text_area);
            if typing && !self.draft.is_empty() {
                let add = ui::button(frame, inner(y), "Enter", "Add", focus);
                self.clicks.push((ui::icon_bar(add), Click::Missed));
            }
        }
        // A rejected draft says why right under it, where it cannot be
        // clipped off a short sheet.
        if let Some(error) = &self.error
            && rows.error < body.bottom()
        {
            let row = Rect {
                x: body.x + 4,
                width: body.width.saturating_sub(4),
                ..inner(rows.error)
            };
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled("✗ ", Style::new().fg(theme::error()).bold()),
                    Span::styled(
                        ui::truncate_revealing(
                            error,
                            body.width.saturating_sub(6) as usize,
                            row,
                            "Error",
                        ),
                        Style::new().fg(theme::error()),
                    ),
                ])),
                row,
            );
        }

        // Theme, previewed live: the whole screen is already in it.
        let y = rows.theme;
        if y < body.bottom() {
            let theme_active = self.active_field == THEME_FIELD;
            if theme_active {
                rail(frame, y, 1, focus);
            }
            frame.render_widget(
                Paragraph::new(Span::styled(
                    format!("{:<16}", "theme"),
                    label(theme_active, focus),
                )),
                inner(y),
            );
            self.clicks.push((inner(y), Click::Field(THEME_FIELD)));
            let value_area = Rect {
                x: body.x + 18,
                width: body.width.saturating_sub(18),
                ..inner(y)
            };
            let end = self.stepper(frame, value_area, THEME_FIELD, self.theme.label());
            // A swatch of the theme's own colours.
            let mut swatch = vec![Span::raw("   ")];
            let palette = theme::p();
            for rgb in [
                palette.accent,
                palette.success,
                palette.error,
                palette.warning,
                palette.purple,
            ] {
                swatch.push(Span::styled("●", Style::new().fg(theme::paint(rgb))));
            }
            frame.render_widget(
                Line::from(swatch),
                Rect {
                    x: end,
                    width: value_area.right().saturating_sub(end),
                    ..value_area
                },
            );
        }

        // Compact layout, previewed live right after the theme.
        let y = rows.compact;
        if y < body.bottom() {
            let compact_active = self.active_field == COMPACT_FIELD;
            if compact_active {
                rail(frame, y, 1, focus);
            }
            frame.render_widget(
                Paragraph::new(Span::styled(
                    format!("{:<16}", "compact"),
                    label(compact_active, focus),
                )),
                inner(y),
            );
            self.clicks.push((inner(y), Click::Field(COMPACT_FIELD)));
            let value_area = Rect {
                x: body.x + 18,
                width: body.width.saturating_sub(18),
                ..inner(y)
            };
            let state = if self.compact { "on" } else { "off" };
            self.stepper(frame, value_area, COMPACT_FIELD, state);
        }

        // The editor command: what opens a new problem's file.
        let y = rows.editor;
        if y < body.bottom() {
            let editor_active = self.active_field == EDITOR_FIELD;
            let editor = Rect {
                height: 2,
                ..inner(y)
            };
            self.clicks
                .push((editor.intersection(body), Click::Field(EDITOR_FIELD)));
            if editor_active {
                rail(frame, y, 2, focus);
            }
            frame.render_widget(
                Paragraph::new(Span::styled(
                    format!("{:<16}", "editor"),
                    label(editor_active, focus),
                )),
                inner(y),
            );
            self.editor.set_style(Style::new().fg(theme::text()));
            self.editor.set_block(Block::default());
            self.editor.set_cursor_line_style(Style::new());
            self.editor
                .set_selection_style(Style::new().fg(theme::text()).bg(ui::hover()));
            self.editor
                .set_placeholder_text(crate::core::DEFAULT_EDITOR);
            self.editor
                .set_placeholder_style(Style::new().fg(theme::faint()));
            self.editor.set_cursor_style(if editor_active {
                Style::new().add_modifier(Modifier::REVERSED)
            } else {
                Style::new()
            });
            frame.render_widget(
                &self.editor,
                Rect {
                    x: body.x + 18,
                    width: body.width.saturating_sub(18),
                    ..inner(y)
                },
            );
            if y + 1 < body.bottom() {
                let (program, args) = self.preview().editor_command();
                let opens = format!("opens problems with {program} {} <file>", args.join(" "));
                frame.render_widget(
                    Paragraph::new(Span::styled(
                        ui::truncate(
                            opens.replace("  ", " ").as_str(),
                            body.width.saturating_sub(2) as usize,
                        ),
                        Style::new().fg(theme::faint()),
                    )),
                    inner(y + 1),
                );
            }
        }

        let y = rows.submits;
        if y < body.bottom() {
            let hint = Line::from(vec![
                Span::styled(
                    "submits as Codeforces language ",
                    Style::new().fg(theme::faint()),
                ),
                Span::styled(
                    self.base.cf_id(&crate::core::Toolchain {
                        language: self.language,
                        flags: self.flags.clone(),
                    }),
                    Style::new().fg(theme::muted()),
                ),
            ]);
            frame.render_widget(Paragraph::new(hint), inner(y));
        }
    }

    /// The config as it would be saved now, for previews.
    fn preview(&self) -> UserConfig {
        UserConfig {
            editor: self.editor_text(),
            ..self.base.clone()
        }
    }

    fn click(&mut self, click: Click) {
        match click {
            // The question comes first.
            _ if self.confirming => {}
            Click::Missed => {}
            Click::Field(field) => {
                self.active_field = field;
                self.error = None;
            }
            Click::Step(field, arrow) => {
                self.active_field = field;
                self.error = None;
                self.handle_key(Event::Key(arrow.into()));
            }
            Click::Remove(index) => {
                self.active_field = 1;
                self.error = None;
                self.flag_cursor = index;
                self.confirming = true;
            }
        }
    }

    /// `‹ value ›`: a click on an arrow steps that way, on the value forward.
    fn stepper(&mut self, frame: &mut Frame, area: Rect, field: usize, value: &str) -> u16 {
        let active = self.active_field == field;
        let mut x = area.x;
        for (text, arrow) in [
            ("‹ ", KeyCode::Left),
            (value, KeyCode::Right),
            (" ›", KeyCode::Right),
        ] {
            let part = Rect {
                x,
                width: Span::raw(text).width() as u16,
                ..area
            }
            .intersection(area);
            let style = if text == value {
                let style = Style::new().fg(theme::text());
                if active { style.bold() } else { style }
            } else if ui::hovered(part) {
                Style::new().fg(theme::paint(sheet_tone())).bold()
            } else {
                Style::new().fg(theme::faint())
            };
            frame.render_widget(Span::styled(text, style), part);
            self.clicks.push((part, Click::Step(field, arrow)));
            x += part.width;
        }
        x
    }

    /// Clicks on the fields, the wheel and scrollbar dragging. Returns true when the event was
    /// consumed so the caller does not pass it to the test-case list.
    pub fn handle_mouse(&mut self, mouse: &MouseEvent) -> bool {
        let position = Position::new(mouse.column, mouse.row);
        if matches!(mouse.kind, MouseEventKind::Up(MouseButton::Left)) {
            self.flags_scroll_drag = None;
        }
        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left))
            && !self.flags_scrollbar_area.contains(position)
        {
            self.flags_scroll_drag = None;
        }
        if matches!(mouse.kind, MouseEventKind::Down(MouseButton::Left))
            && !self.flags_scrollbar_area.contains(position)
        {
            let mut clicks = self.clicks.iter().rev();
            let hit = clicks.find(|(area, _)| area.contains(position));
            if let Some((_, click)) = hit.copied() {
                self.click(click);
                return true;
            }
        }
        if self.flags_scrollbar_area.contains(position) {
            match mouse.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    let max_scroll = self
                        .flags
                        .len()
                        .saturating_sub(self.flags_area.height as usize);
                    if let Some((drag, scroll)) = ScrollbarDrag::begin(
                        self.flags_scrollbar_area,
                        true,
                        max_scroll,
                        self.flag_scroll,
                        position,
                    ) {
                        self.flags_scroll_drag = Some(drag);
                        self.manual_scroll = true;
                        self.set_flag_scroll(scroll);
                    }
                }
                MouseEventKind::Drag(MouseButton::Left) => {
                    if let Some(drag) = self.flags_scroll_drag {
                        let scroll = drag.scroll_at(position);
                        self.manual_scroll = true;
                        self.set_flag_scroll(scroll);
                    }
                }
                MouseEventKind::Up(MouseButton::Left) => self.flags_scroll_drag = None,
                MouseEventKind::ScrollDown => {
                    self.manual_scroll = true;
                    self.set_flag_scroll(self.flag_scroll.saturating_add(1));
                }
                MouseEventKind::ScrollUp => {
                    self.manual_scroll = true;
                    self.set_flag_scroll(self.flag_scroll.saturating_sub(1));
                }
                _ => {}
            }
            return true;
        }

        if self.flags_area.contains(position) {
            match mouse.kind {
                MouseEventKind::ScrollDown => {
                    self.manual_scroll = true;
                    self.set_flag_scroll(self.flag_scroll.saturating_add(1));
                }
                MouseEventKind::ScrollUp => {
                    self.manual_scroll = true;
                    self.set_flag_scroll(self.flag_scroll.saturating_sub(1));
                }
                _ => {}
            }
            return true;
        }
        false
    }

    /// Whether the flag list's scrollbar is being dragged.
    pub fn is_dragging(&self) -> bool {
        self.flags_scroll_drag.is_some()
    }

    fn set_flag_scroll(&mut self, scroll: usize) {
        let visible = self.flags_area.height as usize;
        let max_scroll = self.flags.len().saturating_sub(visible.max(1));
        self.flag_scroll = scroll.min(max_scroll);
    }

    pub fn handle_key(&mut self, event: Event) -> bool {
        let Event::Key(key) = event else { return false };

        // The question about a flag owns every key while it is open.
        if self.confirming {
            match key.code {
                KeyCode::Enter => self.remove_selected_flag(),
                KeyCode::Esc | KeyCode::Backspace => self.confirming = false,
                _ => {}
            }
            return false;
        }

        match key.code {
            KeyCode::Tab | KeyCode::BackTab => {
                let backwards =
                    key.code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT);
                self.active_field = step_wrapped(self.active_field, FIELDS, backwards);
                self.error = None;
            }
            KeyCode::Left if self.active_field == 0 => {
                self.switch_language(self.language.prev());
            }
            KeyCode::Right if self.active_field == 0 => {
                self.switch_language(self.language.next());
            }
            KeyCode::Left if self.active_field == THEME_FIELD => {
                self.theme = self.theme.prev();
                theme::set(self.theme);
            }
            KeyCode::Right if self.active_field == THEME_FIELD => {
                self.theme = self.theme.next();
                theme::set(self.theme);
            }
            KeyCode::Left | KeyCode::Right if self.active_field == COMPACT_FIELD => {
                self.compact = !self.compact;
            }
            KeyCode::Enter if self.active_field == 1 => {
                self.commit_draft();
            }
            KeyCode::Esc => {
                if self.active_field == 1 && !self.draft.is_empty() && !self.commit_draft() {
                    return false;
                }
                return true;
            }
            // The editor is one line: Enter has nothing to add.
            KeyCode::Enter if self.active_field == EDITOR_FIELD => {}
            _ => {
                if self.active_field == 1 {
                    self.draft.input(key);
                    self.error = None;
                } else if self.active_field == EDITOR_FIELD {
                    self.editor.input(key);
                }
            }
        }
        false
    }

    /// Turn the draft into tags, one per whitespace-separated flag. Rejects
    /// anything that is not flag-shaped instead of silently passing it to the
    /// compiler later. A bare value is only accepted directly after a flag
    /// that takes one (e.g. `-include-pch /path/to/stdc++.h.pch`).
    fn commit_draft(&mut self) -> bool {
        let raw = self.draft.lines().join(" ");
        let mut pending: Vec<String> = Vec::new();
        let mut previous = self.flags.last().cloned();

        for token in raw.split_whitespace() {
            let is_value = !token.starts_with('-');
            if is_value {
                if self.flags.iter().chain(&pending).any(|flag| flag == token) {
                    self.error = Some(format!("{token} is already in the list"));
                    return false;
                }
                if !previous.as_deref().is_some_and(takes_value) {
                    // g++ would read a stray value as another source file.
                    let after = previous.as_deref().unwrap_or("nothing");
                    self.error = Some(format!(
                        "{token} must come right after the flag it belongs to (not {after}) — add both at once, e.g. -include-pch <path>"
                    ));
                    return false;
                }
            } else {
                let lower = token.to_ascii_lowercase();
                if self.flags.iter().any(|flag| flag == token)
                    || pending.iter().any(|flag| flag == token)
                {
                    self.error = Some(format!("{token} is already in the list"));
                    return false;
                }
                if lower == "-std" || lower == "--std" {
                    self.error =
                        Some("write the standard as -std=c++20, without a space".to_string());
                    return false;
                }
                if (lower.starts_with("-std=") || lower.starts_with("--std="))
                    && std_from_flag(token).is_none()
                {
                    self.error = Some(format!("unknown standard — {token} (try -std=c++20)"));
                    return false;
                }
            }
            pending.push(token.to_string());
            previous = Some(token.to_string());
        }

        if !pending.is_empty() {
            self.flags.extend(pending);
            self.flag_cursor = self.flags.len() - 1;
            self.manual_scroll = false;
            self.ensure_flag_visible_with(self.flag_viewport());
            self.draft = TextArea::default();
            self.error = None;
        }
        true
    }
}

/// Flags whose value is a separate argument rather than joined with `=`.
fn takes_value(flag: &str) -> bool {
    matches!(
        flag,
        "-include-pch" | "-include" | "-isystem" | "-I" | "-D" | "-U" | "-L" | "-x" | "-MF" | "-MT"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{
        Terminal,
        backend::TestBackend,
        crossterm::event::{KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    };

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn screen(menu: &mut ConfigMenu, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| menu.draw(frame, frame.area(), 1.0))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let screen = (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        if std::env::var("ZCH_DUMP").is_ok() {
            println!("{screen}");
        }
        screen
    }

    fn type_text(menu: &mut ConfigMenu, text: &str) {
        for c in text.chars() {
            menu.handle_key(key(KeyCode::Char(c)));
        }
    }

    fn menu_with(flags: &[&str]) -> ConfigMenu {
        ConfigMenu::new(&UserConfig {
            language: Language::Cpp,
            extra_flags: flags.iter().map(|flag| flag.to_string()).collect(),
            ..Default::default()
        })
    }

    #[test]
    fn shift_tab_cycles_fields_backwards() {
        let mut menu = menu_with(&[]);
        menu.handle_key(key(KeyCode::Tab));
        assert_eq!(menu.active_field, 1);
        menu.handle_key(Event::Key(KeyEvent::new(
            KeyCode::BackTab,
            KeyModifiers::SHIFT,
        )));
        assert_eq!(menu.active_field, 0);
        menu.handle_key(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT)));
        assert_eq!(
            menu.active_field, EDITOR_FIELD,
            "a terminal that reports Shift+Tab as Tab must still go back"
        );
    }

    #[test]
    fn the_theme_field_cycles_and_is_saved() {
        let mut menu = menu_with(&[]);
        let opened = screen(&mut menu, 80, 30);
        assert!(opened.contains("theme"), "{opened}");
        assert!(opened.contains("prsweet"), "{opened}");

        menu.handle_key(key(KeyCode::Tab));
        menu.handle_key(key(KeyCode::Tab));
        assert_eq!(menu.active_field, THEME_FIELD);
        menu.handle_key(key(KeyCode::Right));
        assert_eq!(menu.theme, ThemeName::Catppuccin);
        assert_eq!(theme::active(), ThemeName::Catppuccin, "previewed live");
        menu.handle_key(key(KeyCode::Right));
        assert_eq!(menu.to_config().theme, ThemeName::Obsidian);
        menu.handle_key(key(KeyCode::Right));
        assert_eq!(menu.theme, ThemeName::Daylight);
        menu.handle_key(key(KeyCode::Right));
        assert_eq!(menu.theme, ThemeName::Prsweet);
        theme::set(ThemeName::Prsweet);
        menu.handle_key(key(KeyCode::Tab));
        assert_eq!(menu.active_field, COMPACT_FIELD);
        menu.handle_key(key(KeyCode::Tab));
        assert_eq!(menu.active_field, EDITOR_FIELD);
        menu.handle_key(key(KeyCode::Tab));
        assert_eq!(menu.active_field, 0, "tab wraps to language");
    }

    #[test]
    fn compact_setting_toggles_with_keys_and_mouse_and_uses_sheet_colour() {
        let mut menu = menu_with(&[]);
        let opened = screen(&mut menu, 80, 30);
        assert!(opened.contains("compact"), "{opened}");
        assert!(opened.contains("‹ off ›"), "{opened}");
        assert!(!menu.compact);

        menu.handle_key(key(KeyCode::Tab));
        menu.handle_key(key(KeyCode::Tab));
        menu.handle_key(key(KeyCode::Tab));
        assert_eq!(menu.active_field, COMPACT_FIELD);
        assert!(menu.key_hints().iter().any(|(k, _)| *k == "←→"));

        menu.handle_key(key(KeyCode::Right));
        assert!(menu.compact);
        assert!(menu.to_config().compact);
        assert!(screen(&mut menu, 80, 30).contains("‹ on ›"));

        menu.handle_key(key(KeyCode::Left));
        assert!(!menu.compact);
        assert!(!menu.to_config().compact);

        menu.handle_key(key(KeyCode::BackTab));
        assert_eq!(menu.active_field, THEME_FIELD);
        menu.handle_key(key(KeyCode::Tab));
        assert_eq!(menu.active_field, COMPACT_FIELD);

        // Label focuses without toggling; arrows and value toggle.
        menu.active_field = 0;
        let find_on_row = |buffer: &ratatui::buffer::Buffer, needle: &str| {
            (0..buffer.area.height)
                .find_map(|y| {
                    let row: String = (0..buffer.area.width)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect();
                    row.find(needle).map(|x| {
                        let col = row[..x].chars().count() as u16;
                        (col, y)
                    })
                })
                .unwrap_or_else(|| panic!("{needle:?} not found"))
        };
        let draw_buf = |menu: &mut ConfigMenu| {
            let mut terminal = Terminal::new(TestBackend::new(80, 30)).unwrap();
            terminal
                .draw(|frame| menu.draw(frame, frame.area(), 1.0))
                .unwrap();
            terminal.backend().buffer().clone()
        };

        let buf = draw_buf(&mut menu);
        let (lx, ly) = find_on_row(&buf, "compact");
        assert!(menu.handle_mouse(&mouse(MouseEventKind::Down(MouseButton::Left), lx, ly)));
        assert_eq!(menu.active_field, COMPACT_FIELD);
        assert!(!menu.compact, "clicking the label only focuses");

        for offset in [0, 2, 5] {
            let before = menu.compact;
            let buf = draw_buf(&mut menu);
            let value = if before { "‹ on ›" } else { "‹ off ›" };
            let (tx, ty) = find_on_row(&buf, value);
            let click_x = if offset == 5 {
                tx + value.chars().count() as u16 - 1
            } else {
                tx + offset
            };
            assert!(menu.handle_mouse(&mouse(
                MouseEventKind::Down(MouseButton::Left),
                click_x,
                ty
            )));
            assert_eq!(menu.active_field, COMPACT_FIELD);
            assert_eq!(
                menu.compact, !before,
                "clicking {value:?} +{offset} toggles"
            );
        }

        // Focused label uses sheet_tone(), never accent.
        for theme in ThemeName::ALL {
            menu.theme = theme;
            theme::set(theme);
            let expected = theme::paint(sheet_tone());
            let accent = theme::accent();
            let buf = draw_buf(&mut menu);
            let (lx, ly) = find_on_row(&buf, "compact");
            assert_eq!(buf[(2, ly)].fg, expected, "{} rail", theme.label());
            for x in lx..lx + "compact".len() as u16 {
                let fg = buf[(x, ly)].fg;
                assert_eq!(fg, expected, "{} label cell {x}", theme.label());
                assert_ne!(fg, accent, "{} label must not use accent", theme.label());
            }
        }
        theme::set(ThemeName::Prsweet);
    }

    #[test]
    fn compact_setting_fits_all_fields_in_twelve_body_rows() {
        let mut menu = menu_with(&["-O2", "-Wall", "-std=c++20", "-DLOCAL"]);
        let required = [
            "language",
            "compile flags",
            "add a flag",
            "theme",
            "compact",
            "editor",
            "opens problems with",
            "submits as Codeforces language",
        ];

        // 16 rows total = 4 sheet chrome rows + 12 body rows.
        for with_error in [false, true] {
            menu.error = with_error.then(|| "bad flag".to_string());
            let shown = screen(&mut menu, 80, 16);
            let lines: Vec<&str> = shown.lines().collect();
            let row_of = |needle: &str| {
                lines
                    .iter()
                    .position(|line| line.contains(needle))
                    .unwrap_or_else(|| panic!("{needle:?} missing (error={with_error}):\n{shown}"))
            };

            for item in required {
                let _ = row_of(item);
            }
            assert!(
                lines.iter().any(|line| line.contains("-DLOCAL")),
                "at least one flag row must be visible (error={with_error}):\n{shown}"
            );
            let add_row = row_of("add a flag");
            let theme_row = row_of("theme");
            if with_error {
                let err_row = row_of("bad flag");
                assert_eq!(err_row, add_row + 1, "error sits right under add:\n{shown}");
                assert!(
                    err_row < theme_row,
                    "error must not overlap theme:\n{shown}"
                );
            }
            assert!(row_of("language") < row_of("compile flags"));
            assert!(row_of("compile flags") < add_row);
            assert!(add_row < theme_row);
            assert!(theme_row < row_of("compact"));
            assert!(row_of("compact") < row_of("editor"));
            assert!(row_of("editor") < row_of("opens problems with"));
            assert!(row_of("opens problems with") < row_of("submits as Codeforces language"));

            // Click targets match what is drawn even at 12 body rows.
            let click_text = |menu: &mut ConfigMenu, needle: &str| {
                let buf_screen = screen(menu, 80, 16);
                let (y, x) = buf_screen
                    .lines()
                    .enumerate()
                    .find_map(|(y, line)| {
                        line.find(needle)
                            .map(|byte| (y as u16, line[..byte].chars().count() as u16))
                    })
                    .unwrap_or_else(|| panic!("{needle:?} missing:\n{buf_screen}"));
                assert!(menu.handle_mouse(&mouse(MouseEventKind::Down(MouseButton::Left), x, y)));
            };
            click_text(&mut menu, "compact");
            assert_eq!(menu.active_field, COMPACT_FIELD);
            let was = menu.compact;
            menu.active_field = 0;
            let buf_screen = screen(&mut menu, 80, 16);
            let compact_y = buf_screen
                .lines()
                .position(|line| line.contains("compact"))
                .unwrap() as u16;
            let compact_line = buf_screen.lines().nth(compact_y as usize).unwrap();
            let arrow_x = compact_line
                .find('‹')
                .map(|byte| compact_line[..byte].chars().count() as u16)
                .unwrap();
            assert!(menu.handle_mouse(&mouse(
                MouseEventKind::Down(MouseButton::Left),
                arrow_x,
                compact_y
            )));
            assert_eq!(menu.active_field, COMPACT_FIELD);
            assert_eq!(
                menu.compact, !was,
                "clicking compact arrow toggles at 12 rows"
            );
            menu.compact = was;
            click_text(&mut menu, "theme");
            assert_eq!(menu.active_field, THEME_FIELD);
            click_text(&mut menu, "editor");
            assert_eq!(menu.active_field, EDITOR_FIELD);
        }

        // Tall terminal keeps full 6 flag rows and one blank row between fields,
        // and showing an error does not shift the fields below it.
        menu.error = None;
        let tall = screen(&mut menu, 80, 30);
        let tall_lines: Vec<&str> = tall.lines().collect();
        let tall_row = |lines: &[&str], needle: &str| {
            lines
                .iter()
                .position(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("{needle:?} missing:\n{}", lines.join("\n")))
        };
        assert_eq!(menu.flags_area.height as usize, FLAG_ROWS);
        assert_eq!(
            tall_row(&tall_lines, "compile flags"),
            tall_row(&tall_lines, "language") + 2
        );
        assert_eq!(
            tall_row(&tall_lines, "theme"),
            tall_row(&tall_lines, "add a flag") + 2
        );
        assert_eq!(
            tall_row(&tall_lines, "compact"),
            tall_row(&tall_lines, "theme") + 2
        );
        assert_eq!(
            tall_row(&tall_lines, "editor"),
            tall_row(&tall_lines, "compact") + 2
        );
        assert_eq!(
            tall_row(&tall_lines, "submits as Codeforces language"),
            tall_row(&tall_lines, "opens problems with") + 2
        );

        menu.error = Some("bad flag".to_string());
        let tall_err = screen(&mut menu, 80, 30);
        let err_lines: Vec<&str> = tall_err.lines().collect();
        assert_eq!(
            tall_row(&err_lines, "bad flag"),
            tall_row(&err_lines, "add a flag") + 1
        );
        assert_eq!(
            tall_row(&err_lines, "theme"),
            tall_row(&tall_lines, "theme"),
            "error must not shift theme on a tall sheet"
        );
    }

    #[test]
    fn the_editor_field_takes_a_command_and_is_saved() {
        let mut menu = menu_with(&["-O2"]);
        let opened = screen(&mut menu, 80, 30);
        assert!(opened.contains("editor"), "{opened}");
        assert!(
            opened.contains("opens problems with zed -a <file>"),
            "{opened}"
        );

        menu.handle_key(key(KeyCode::BackTab));
        assert_eq!(menu.active_field, EDITOR_FIELD);
        // Keys that mean something elsewhere are plain letters here.
        for _ in 0..3 {
            menu.handle_key(key(KeyCode::Backspace));
        }
        menu.handle_key(key(KeyCode::Enter));
        type_text(&mut menu, "suzuri");
        assert_eq!(menu.editor_text(), "suzuri");
        assert_eq!(
            menu.flags,
            vec!["-O2"],
            "x and Enter did not touch the flags"
        );
        assert_eq!(menu.to_config().editor, "suzuri");
        let typed = screen(&mut menu, 80, 30);
        assert!(
            typed.contains("opens problems with suzuri -a <file>"),
            "{typed}"
        );

        type_text(&mut menu, "x");
        assert_eq!(menu.editor_text(), "suzurix", "x types an x");
        assert!(!menu.confirming);

        for _ in 0..20 {
            menu.handle_key(key(KeyCode::Backspace));
        }
        assert_eq!(menu.to_config().editor, "zed", "blank is the default");
    }

    #[test]
    fn adds_flag_tags_and_derives_the_cf_language_id() {
        let mut menu = menu_with(&[]);
        menu.handle_key(key(KeyCode::Tab));
        assert_eq!(menu.active_field, 1);

        type_text(&mut menu, "-O2");
        menu.handle_key(key(KeyCode::Enter));
        type_text(&mut menu, "-std=c++20");
        menu.handle_key(key(KeyCode::Enter));

        assert_eq!(menu.flags, vec!["-O2", "-std=c++20"]);
        assert_eq!(menu.language.cf_id(&menu.flags), "89");
        assert_eq!(menu.to_config().extra_flags, menu.flags);
        assert!(menu.draft.is_empty());
    }

    #[test]
    fn flags_follow_the_selected_language() {
        let mut menu = menu_with(&["-O2"]);

        menu.handle_key(key(KeyCode::Right));
        assert_eq!(menu.language, Language::Python);
        assert!(menu.flags.is_empty());

        menu.handle_key(key(KeyCode::Tab));
        type_text(&mut menu, "-u");
        menu.handle_key(key(KeyCode::Enter));
        menu.handle_key(key(KeyCode::BackTab));

        menu.handle_key(key(KeyCode::Left));
        assert_eq!(menu.language, Language::Cpp);
        assert_eq!(menu.flags, ["-O2"]);

        menu.handle_key(key(KeyCode::Right));
        assert_eq!(menu.language, Language::Python);
        assert_eq!(menu.flags, ["-u"]);

        let config = menu.to_config();
        assert_eq!(config.extra_flags, ["-u"]);
        assert_eq!(config.flags_by_language[&Language::Cpp], ["-O2"]);
        assert_eq!(config.flags_by_language[&Language::Python], ["-u"]);
    }

    #[test]
    fn switching_language_commits_a_pending_draft_first() {
        let mut menu = menu_with(&[]);
        menu.handle_key(key(KeyCode::Tab));
        type_text(&mut menu, "-O2");
        menu.handle_key(key(KeyCode::BackTab));

        menu.handle_key(key(KeyCode::Right));
        assert_eq!(menu.language, Language::Python);
        assert!(menu.flags.is_empty());

        menu.handle_key(key(KeyCode::Left));
        assert_eq!(menu.language, Language::Cpp);
        assert_eq!(menu.flags, ["-O2"]);
    }

    #[test]
    fn a_value_is_refused_after_the_wrong_flag_and_says_why() {
        let pch = "/usr/local/include/bits/stdc++.h.pch";
        let mut menu = menu_with(&["-include-pch", pch, "-O0"]);
        menu.handle_key(key(KeyCode::Tab));

        // The path is already there, after -include-pch.
        type_text(&mut menu, pch);
        menu.handle_key(key(KeyCode::Enter));
        assert_eq!(
            menu.error.as_deref(),
            Some(format!("{pch} is already in the list").as_str())
        );

        // A new value after -O0 would reach g++ as a stray source file.
        menu.draft = TextArea::default();
        type_text(&mut menu, "/tmp/other.pch");
        menu.handle_key(key(KeyCode::Enter));
        let error = menu.error.clone().unwrap_or_default();
        assert!(error.contains("not -O0"), "{error}");

        // The error shows right under the input, even on a short sheet.
        let shown = screen(&mut menu, 80, 22);
        assert!(shown.contains("must come right after"), "{shown}");
    }

    #[test]
    fn rejects_non_flags_and_duplicates() {
        let mut menu = menu_with(&["-O2"]);
        menu.handle_key(key(KeyCode::Tab));

        type_text(&mut menu, "O2");
        menu.handle_key(key(KeyCode::Enter));
        assert!(
            menu.error
                .as_deref()
                .unwrap_or_default()
                .contains("must come right after the flag")
        );
        assert_eq!(menu.flags, vec!["-O2"]);

        menu.draft = TextArea::default();
        type_text(&mut menu, "-O2");
        menu.handle_key(key(KeyCode::Enter));
        assert!(
            menu.error
                .as_deref()
                .unwrap_or_default()
                .contains("already")
        );
        assert_eq!(menu.flags, vec!["-O2"]);
    }

    #[test]
    fn rejects_unknown_std_versions() {
        let mut menu = menu_with(&[]);
        menu.handle_key(key(KeyCode::Tab));

        type_text(&mut menu, "-std=c++1000");
        menu.handle_key(key(KeyCode::Enter));
        assert!(
            menu.error
                .as_deref()
                .unwrap_or_default()
                .contains("unknown standard")
        );
        assert!(menu.flags.is_empty());
        assert_eq!(menu.draft.lines().join(""), "-std=c++1000");

        menu.draft = TextArea::default();
        type_text(&mut menu, "-std");
        menu.handle_key(key(KeyCode::Enter));
        assert!(
            menu.error
                .as_deref()
                .unwrap_or_default()
                .contains("without a space")
        );
        assert!(menu.flags.is_empty());
    }

    #[test]
    fn backspace_only_edits_the_draft() {
        let mut menu = menu_with(&["-O2", "-Wall"]);
        menu.handle_key(key(KeyCode::Tab));

        // Deleting tags goes through `x`; Backspace never removes one.
        menu.handle_key(key(KeyCode::Backspace));
        assert_eq!(menu.flags, vec!["-O2", "-Wall"]);

        type_text(&mut menu, "-DDEBUG");
        menu.handle_key(key(KeyCode::Backspace));
        assert_eq!(menu.flags, vec!["-O2", "-Wall"]);
        assert_eq!(menu.draft.lines().join(""), "-DDEBU");
    }

    #[test]
    fn only_the_cross_removes_a_flag_after_asking() {
        let mut menu = menu_with(&["-O2", "-Wall", "-std=c++20"]);
        // No key starts it, in any field.
        for _ in 0..FIELDS {
            menu.handle_key(key(KeyCode::Char('x')));
            assert!(!menu.confirming);
            menu.handle_key(key(KeyCode::Tab));
        }
        assert!(menu.key_hints().iter().all(|(key, _)| *key != "x"));

        menu.click(Click::Remove(1));
        assert!(menu.confirming);
        menu.handle_key(key(KeyCode::Char('x')));
        menu.click(Click::Remove(0));
        assert_eq!((menu.confirming, menu.flag_cursor), (true, 1));
        menu.handle_key(key(KeyCode::Esc));
        assert!(!menu.confirming);
        assert_eq!(menu.flags.len(), 3, "cancelling removes nothing");

        menu.click(Click::Remove(1));
        menu.handle_key(key(KeyCode::Enter));
        assert_eq!(menu.flags, ["-O2", "-std=c++20"]);
        assert!(!menu.confirming);
    }

    #[test]
    fn removing_a_flag_removes_its_value_too() {
        // From the value or from the flag.
        for index in [1, 2] {
            let mut menu = menu_with(&["-O2", "-include-pch", "/tmp/stdc++.h.pch"]);
            menu.click(Click::Remove(index));
            menu.handle_key(key(KeyCode::Enter));
            assert_eq!(menu.flags, ["-O2"]);
        }
    }

    #[test]
    fn every_flag_is_reachable_in_the_scrolling_list() {
        let flags: Vec<String> = (0..10).map(|i| format!("-DOPT{i}")).collect();
        let mut menu = ConfigMenu::new(&UserConfig {
            language: Language::Cpp,
            extra_flags: flags,
            ..Default::default()
        });

        // The list auto-scrolls to the selected (newest) flag: six rows are
        // visible at once, the rest stay reachable with the scrollbar.
        let initial = screen(&mut menu, 100, 30);
        assert!(initial.contains("-DOPT9"));
        assert!(!initial.contains("-DOPT0"));
        assert_eq!(menu.flags_area.height as usize, FLAG_ROWS);

        menu.set_flag_scroll(0);
        menu.manual_scroll = true;
        let top = screen(&mut menu, 100, 30);
        assert!(top.contains("-DOPT0"));
        assert!(!top.contains("-DOPT9"));
    }

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    #[test]
    fn scrollbar_drag_and_wheel_move_the_flag_list() {
        let flags: Vec<String> = (0..20).map(|i| format!("-DOPT{i}")).collect();
        let mut menu = ConfigMenu::new(&UserConfig {
            language: Language::Cpp,
            extra_flags: flags,
            ..Default::default()
        });
        menu.flag_scroll = 0;
        menu.flag_cursor = 0;
        let _ = screen(&mut menu, 100, 30);

        let area = menu.flags_scrollbar_area;
        assert!(area.height > 2, "the flag list must expose a scrollbar");
        let bottom = area.y + area.height - 2;

        menu.handle_mouse(&mouse(
            MouseEventKind::Down(MouseButton::Left),
            area.x,
            bottom,
        ));
        let clicked = menu.flag_scroll;
        assert!(clicked > 0, "clicking the track must seek down");

        menu.handle_mouse(&mouse(
            MouseEventKind::Drag(MouseButton::Left),
            area.x,
            bottom - 2,
        ));
        let dragged = menu.flag_scroll;
        assert!(dragged < clicked, "dragging up must scroll back");
        assert!(dragged > 0, "a short drag must not jump to the top");

        menu.handle_mouse(&mouse(
            MouseEventKind::Up(MouseButton::Left),
            area.x,
            bottom - 2,
        ));
        assert!(menu.flags_scroll_drag.is_none());

        menu.flag_cursor = 0;
        menu.flag_scroll = 0;
        let _ = screen(&mut menu, 100, 30);
        let row = menu.flags_area.y;
        menu.handle_mouse(&mouse(
            MouseEventKind::ScrollDown,
            menu.flags_area.x + 1,
            row,
        ));
        assert_eq!(menu.flag_scroll, 1, "the wheel scrolls the list");
        assert_eq!(menu.flag_cursor, 0, "the wheel keeps the selection put");
        menu.handle_mouse(&mouse(MouseEventKind::ScrollUp, menu.flags_area.x + 1, row));
        assert_eq!(menu.flag_scroll, 0);
    }

    #[test]
    fn flags_panel_keeps_one_fixed_height() {
        let mut few = menu_with(&["-O2"]);
        let _ = screen(&mut few, 100, 30);
        let flags: Vec<String> = (0..12).map(|i| format!("-DOPT{i}")).collect();
        let mut many = ConfigMenu::new(&UserConfig {
            language: Language::Cpp,
            extra_flags: flags,
            ..Default::default()
        });
        let _ = screen(&mut many, 100, 30);

        assert_eq!(few.flags_area.height as usize, FLAG_ROWS);
        assert_eq!(many.flags_area.height as usize, FLAG_ROWS);
        assert_eq!(
            few.flags_area.y, many.flags_area.y,
            "adding flags must not resize or move the sheet"
        );
    }

    #[test]
    fn accepts_a_value_after_a_flag_that_takes_one() {
        let mut menu = menu_with(&[]);
        menu.handle_key(key(KeyCode::Tab));

        type_text(&mut menu, "-include-pch");
        menu.handle_key(key(KeyCode::Enter));
        type_text(&mut menu, "/tmp/stdc++.h.pch");
        menu.handle_key(key(KeyCode::Enter));
        assert_eq!(menu.flags, ["-include-pch", "/tmp/stdc++.h.pch"]);

        // A bare path after a flag that takes no value is rejected.
        type_text(&mut menu, "/tmp/other.pch");
        menu.handle_key(key(KeyCode::Enter));
        assert!(menu.error.is_some());
        assert_eq!(menu.flags, ["-include-pch", "/tmp/stdc++.h.pch"]);
    }

    #[test]
    fn esc_commits_a_pending_draft_before_closing() {
        let mut menu = menu_with(&[]);
        menu.handle_key(key(KeyCode::Tab));
        type_text(&mut menu, "-O2");

        assert!(menu.handle_key(key(KeyCode::Esc)));
        assert_eq!(menu.flags, vec!["-O2"]);
    }

    #[test]
    fn the_config_sheet_wears_only_its_own_colour() {
        const LABELS: [&str; FIELDS] = ["language", "compile flags", "theme", "compact", "editor"];
        const WIDTH: u16 = 80;
        const HEIGHT: u16 = 30;

        let mut menu = menu_with(&["-O2"]);
        menu.handle_key(key(KeyCode::Tab));
        type_text(&mut menu, "-Wall");
        let shift_left = Event::Key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
        menu.handle_key(shift_left.clone());
        menu.handle_key(shift_left.clone());
        menu.active_field = EDITOR_FIELD;
        menu.handle_key(shift_left.clone());
        menu.handle_key(shift_left);

        for theme in ThemeName::ALL {
            menu.theme = theme;
            theme::set(theme);
            let accent = theme::accent();
            let warning = theme::warning();
            let selection_bg = ui::hover();

            for (field, label) in LABELS.iter().enumerate() {
                menu.active_field = field;
                let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap();
                terminal
                    .draw(|frame| menu.draw(frame, frame.area(), 1.0))
                    .unwrap();
                let buffer = terminal.backend().buffer();

                let mut saw_swatch = false;
                let mut saw_add = false;
                let mut saw_selection = false;
                let mut found_label = false;

                for y in 0..HEIGHT {
                    let row: String = (0..WIDTH).map(|x| buffer[(x, y)].symbol()).collect();
                    if row.contains("Add") {
                        saw_add = true;
                    }
                    if let Some(after_rail) = row.strip_prefix(&format!("  {} ", icons::RAIL))
                        && after_rail.starts_with(label)
                    {
                        found_label = true;
                        assert_eq!(
                            buffer[(2, y)].fg,
                            warning,
                            "{} field {field} rail",
                            theme.label()
                        );
                        for x in 4..4 + label.len() as u16 {
                            assert_eq!(
                                buffer[(x, y)].fg,
                                warning,
                                "{} field {field} ({label}) cell ({x}, {y})",
                                theme.label()
                            );
                        }
                    }
                    for x in 0..WIDTH {
                        let cell = &buffer[(x, y)];
                        if cell.bg == selection_bg {
                            saw_selection = true;
                        }
                        assert_ne!(
                            cell.bg,
                            Color::LightBlue,
                            "{} field {field} ({label}) cell ({x}, {y}) {:?} used default LightBlue selection bg",
                            theme.label(),
                            cell.symbol()
                        );
                        if cell.symbol() == "●" {
                            saw_swatch = true;
                            continue;
                        }
                        assert_ne!(
                            cell.fg,
                            accent,
                            "{} field {field} ({label}) cell ({x}, {y}) {:?} used accent fg",
                            theme.label(),
                            cell.symbol()
                        );
                        assert_ne!(
                            cell.bg,
                            accent,
                            "{} field {field} ({label}) cell ({x}, {y}) {:?} used accent bg",
                            theme.label(),
                            cell.symbol()
                        );
                    }
                }

                assert!(
                    found_label,
                    "{} field {field} ({label}) not found",
                    theme.label()
                );
                assert!(saw_swatch, "{} swatch dots missing", theme.label());
                if field == 1 {
                    assert!(saw_add, "{} Add button missing", theme.label());
                }
                if field == 1 || field == EDITOR_FIELD {
                    assert!(
                        saw_selection,
                        "{} field {field} ({label}) selection missing",
                        theme.label()
                    );
                }
            }
        }
        theme::set(ThemeName::Prsweet);
    }
}
