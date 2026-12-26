//! Sheets: help, the directory list, the message log, submit, delete, revert, quit and the pane viewer.

use super::*;
use crate::components::{
    dir_list::{COLUMN_GAP, ICON_CELLS},
    dir_terminal::{COUNT_LIMIT, file_icon},
};

impl Helper {
    /// Help for what is open right now: only that mode's keys, under the
    /// mode's name, so the sheet never lists keys that do nothing here.
    pub(in crate::helper) fn draw_help(&self, frame: &mut Frame, area: Rect, opened: f32) -> Rect {
        let (mode, _) = self.mode_name();
        let mut keys = self.mode_keys();
        // Its key is on no button, so it is written here.
        keys.push((super::chrome::HELP_KEY, "this help"));
        let key_width = keys
            .iter()
            .map(|(key, _)| ui::key(key).width())
            .max()
            .unwrap_or(0);
        let body = ui::sheet(
            frame,
            area,
            &format!("Keys · {}", mode.to_lowercase()),
            theme::p().accent,
            "close",
            keys.len() as u16,
            opened,
        );

        let lines: Vec<Line> = keys
            .iter()
            .map(|(key, label)| {
                let cap = ui::key(key);
                let pad = key_width.saturating_sub(cap.width()) + 3;
                Line::from(vec![
                    cap,
                    Span::raw(" ".repeat(pad)),
                    Span::styled((*label).to_string(), Style::new().fg(theme::text())),
                ])
            })
            .collect();
        // The rows work as a menu too.
        for (row, (key, _)) in body.rows().zip(&keys) {
            let own = [super::chrome::HELP_KEY, "Esc"].contains(key);
            if let Some(key) = ui::hinted_key(key).filter(|_| !own) {
                if ui::hovered(row) {
                    ui::fill(frame, row, ui::hover());
                }
                ui::press_area(row, key);
            }
        }
        frame.render_widget(Paragraph::new(lines), body);
        body
    }

    pub(in crate::helper) fn draw_log(
        &self,
        frame: &mut Frame,
        area: Rect,
        opened: f32,
        now: Instant,
    ) -> Rect {
        let count = self.status.log().len();
        let body = ui::sheet(
            frame,
            area,
            "Messages",
            theme::p().accent,
            "close",
            count.max(1) as u16,
            opened,
        );
        if count == 0 {
            frame.render_widget(
                Paragraph::new(Span::styled(
                    "nothing yet — messages from this session collect here",
                    Style::new().fg(theme::faint()),
                )),
                body,
            );
            return body;
        }
        let visible = body.height as usize;
        for (row, notice) in self
            .status
            .log()
            .rev()
            .take(visible)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .enumerate()
        {
            let age = format!(
                "{} ago",
                format_elapsed(now.saturating_duration_since(notice.at))
            );
            let room = (body.width as usize).saturating_sub(age.len() + 4);
            let glyph = match notice.tone {
                Tone::Progress => "·",
                tone => tone.glyph(self.motion.epoch, now),
            };
            let line = Rect {
                y: body.y + row as u16,
                height: 1,
                ..body
            };
            ui::row(
                frame,
                line,
                Line::from(vec![
                    Span::styled(
                        format!("{glyph} "),
                        Style::new().fg(notice.tone.color()).bold(),
                    ),
                    Span::styled(
                        ui::truncate_revealing(&notice.text, room, line, "Message"),
                        Style::new().fg(theme::text()),
                    ),
                ]),
                Line::from(Span::styled(age, Style::new().fg(theme::faint()))),
            );
        }
        body
    }

    pub(in crate::helper) fn draw_submit_sheet(
        &self,
        frame: &mut Frame,
        area: Rect,
        opened: f32,
    ) -> Rect {
        let Some(pending) = &self.pending_submit else {
            return Rect::default();
        };
        let info = &pending.info;
        let ask = ui::Ask {
            title: "Submit",
            tone: theme::p().purple,
            cancel: "Cancel",
            action: "Submit",
        };
        let body = ui::ask_sheet(frame, area, &ask, 9, opened);
        let width = body.width.saturating_sub(12) as usize;
        // Each field sits on its own row of the body: a cut value is a
        // double-click away there.
        let shown = |row: u16, label: &str, text: &str| {
            let line = Rect {
                y: body.y + row,
                height: 1,
                ..body
            };
            ui::truncate_revealing(text, width, line.intersection(body), label)
        };
        let value = |row: u16, label: &str, text: String| {
            vec![Span::styled(
                shown(row, label, &text),
                Style::new().fg(theme::text()),
            )]
        };
        let quiet = |row: u16, label: &str, text: String| {
            vec![Span::styled(
                shown(row, label, &text),
                Style::new().fg(theme::muted()),
            )]
        };

        let problem = self
            .active_problem
            .as_ref()
            .map(|problem| problem.name.clone())
            .unwrap_or_default();
        let (tone, tests) = match &pending.tests {
            LocalTests::Passed { total } => (Tone::Success, format!("{total} of {total} passed")),
            LocalTests::Failed { failed, total } => (
                Tone::Error,
                format!("{failed} of {total} failed on the last run"),
            ),
            LocalTests::CompileError => {
                (Tone::Error, "did not compile on the last run".to_string())
            }
            LocalTests::Stale => (
                Tone::Warning,
                "the file changed since the last run".to_string(),
            ),
            LocalTests::NotRun { total } => (
                Tone::Warning,
                format!(
                    "not run yet · {total} case{}",
                    if *total == 1 { "" } else { "s" }
                ),
            ),
            LocalTests::NoCases => (Tone::Info, "no local cases".to_string()),
        };
        let browser = if info.safari_available {
            quiet(
                9,
                "Browser",
                format!("{} · opens in the background", info.browser),
            )
        } else {
            vec![
                Span::styled("✗ ", Style::new().fg(theme::error()).bold()),
                Span::styled(
                    format!("{} is not installed", info.browser),
                    Style::new().fg(theme::text()),
                ),
            ]
        };
        let mut tests_spans = vec![Span::styled(
            format!("{} ", tone.glyph(self.motion.epoch, Instant::now())),
            Style::new().fg(tone.color()).bold(),
        )];
        tests_spans.push(Span::styled(tests, Style::new().fg(theme::text())));

        let lines = vec![
            ui::field("problem", 12, value(0, "Problem", problem)),
            ui::field(
                "target",
                12,
                value(
                    1,
                    "Target",
                    format!("{} · {}", info.platform, info.problem_code),
                ),
            ),
            ui::field("page", 12, quiet(2, "Page", info.submit_url.clone())),
            ui::field("file", 12, value(3, "File", info.file_name.clone())),
            ui::field(
                "language",
                12,
                value(
                    4,
                    "Language",
                    format!("{} · id {}", info.language, info.language_id),
                ),
            ),
            ui::field(
                "time limit",
                12,
                quiet(5, "Time limit", format_ms(u128::from(pending.time_limit))),
            ),
            Line::default(),
            ui::field("local tests", 12, tests_spans),
            ui::field("browser", 12, browser),
        ];
        frame.render_widget(Paragraph::new(lines), body);
        body
    }

    pub(in crate::helper) fn draw_delete_sheet(
        &self,
        frame: &mut Frame,
        area: Rect,
        opened: f32,
    ) -> Rect {
        let index = self.tc_list.active_area;
        let Some(tc) = self.tc_list.testcases.get(index) else {
            return Rect::default();
        };
        let ask = ui::Ask {
            title: &format!("Delete case {}", index + 1),
            tone: theme::p().error,
            cancel: "Cancel",
            action: "Delete",
        };
        let body = ui::ask_sheet(frame, area, &ask, 4, opened);
        let width = body.width.saturating_sub(10) as usize;
        let preview = |row: u16, label: &str, text: String| -> Vec<Span<'static>> {
            let mut lines = text.lines();
            let first = lines.next().unwrap_or("").trim().to_string();
            let more = lines.count();
            if first.is_empty() && more == 0 {
                return vec![Span::styled("empty", Style::new().fg(theme::faint()))];
            }
            let line = Rect {
                y: body.y + row,
                height: 1,
                ..body
            }
            .intersection(body);
            let shown = ui::truncate(&first, width.saturating_sub(12));
            if more > 0 || shown != first {
                ui::reveal(line, label, &text);
            }
            let mut spans = vec![Span::styled(shown, Style::new().fg(theme::text()))];
            if more > 0 {
                spans.push(Span::styled(
                    format!("  +{more} line{}", if more == 1 { "" } else { "s" }),
                    Style::new().fg(theme::faint()),
                ));
            }
            spans
        };
        let lines = vec![
            ui::field(
                "input",
                10,
                preview(0, "Input", tc.inp_content.lines().join("\n")),
            ),
            ui::field(
                "expected",
                10,
                preview(1, "Expected", tc.exp_content.lines().join("\n")),
            ),
            Line::default(),
            Line::from(Span::styled(
                "this can't be undone",
                Style::new().fg(theme::muted()),
            )),
        ];
        frame.render_widget(Paragraph::new(lines), body);
        body
    }

    /// `o`: how many of the user's cases the original samples replace.
    pub(in crate::helper) fn draw_revert_sheet(
        &self,
        frame: &mut Frame,
        area: Rect,
        opened: f32,
    ) -> Rect {
        let Some(originals) = self.originals_to_restore() else {
            return Rect::default();
        };
        let cases = self.tc_list.testcases.len();
        let text = match (originals.len(), cases) {
            (0, _) => format!(
                "the original has no samples; your {cases} case{} removed",
                if cases == 1 { " is" } else { "s are" }
            ),
            (1, 0) => "1 original sample comes back".to_string(),
            (n, 0) => format!("{n} original samples come back"),
            (n, _) => format!(
                "{n} original sample{} your {cases} case{}",
                if n == 1 { " replaces" } else { "s replace" },
                if cases == 1 { "" } else { "s" }
            ),
        };
        let ask = ui::Ask {
            title: "Original samples",
            tone: theme::p().warning,
            cancel: "Keep mine",
            action: "Replace",
        };
        let body = ui::ask_sheet(frame, area, &ask, 2, opened);
        let lines = vec![
            Line::from(vec![
                Span::styled("! ", Style::new().fg(theme::warning()).bold()),
                Span::styled(text, Style::new().fg(theme::text())),
            ]),
            Line::from(Span::styled(
                "this can't be undone",
                Style::new().fg(theme::muted()),
            )),
        ];
        frame.render_widget(Paragraph::new(lines), body);
        body
    }

    /// `rm` on a folder: what goes, how much is inside, and that it is for
    /// good.
    pub(in crate::helper) fn draw_remove_sheet(
        &self,
        frame: &mut Frame,
        area: Rect,
        opened: f32,
    ) -> Rect {
        const SHOWN: usize = 4;
        let Some(targets) = self.dir_terminal.removal() else {
            return Rect::default();
        };
        let title = match targets {
            [target] if target.is_dir => format!("Remove {}/", target.name),
            [target] => format!("Remove {}", target.name),
            _ => format!("Remove {} items", targets.len()),
        };
        let rows = targets.len().min(SHOWN) + usize::from(targets.len() > SHOWN);
        let ask = ui::Ask {
            title: &title,
            tone: theme::p().error,
            cancel: "Cancel",
            action: "Remove",
        };
        let body = ui::ask_sheet(frame, area, &ask, 2 + rows as u16, opened);
        let width = body.width as usize;
        let mut lines: Vec<Line> = targets
            .iter()
            .take(SHOWN)
            .enumerate()
            .map(|(row, target)| {
                let (icon, _) = file_icon(target.is_dir, &target.name);
                let inside = match (target.is_dir, target.inside) {
                    (false, _) => String::new(),
                    (true, 0) => "empty".to_string(),
                    (true, 1) => "1 item inside".to_string(),
                    (true, n) if n >= COUNT_LIMIT => {
                        format!("{}+ items inside", COUNT_LIMIT)
                    }
                    (true, n) => format!("{n} items inside"),
                };
                let slash = if target.is_dir { "/" } else { "" };
                let name = format!("{}{slash}", target.name);
                let line = Rect {
                    y: body.y + row as u16,
                    height: 1,
                    ..body
                }
                .intersection(body);
                let room = width.saturating_sub(inside.width() + 6);
                Line::from(vec![
                    Span::styled(format!("{icon} "), Style::new().fg(theme::muted())),
                    Span::styled(
                        ui::truncate_revealing(&name, room, line, "Path"),
                        Style::new().fg(theme::text()),
                    ),
                    Span::styled(format!("  {inside}"), Style::new().fg(theme::faint())),
                ])
            })
            .collect();
        if targets.len() > SHOWN {
            lines.push(Line::from(Span::styled(
                format!("+{} more", targets.len() - SHOWN),
                Style::new().fg(theme::faint()),
            )));
        }
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            "deleted for good — nothing goes to the Trash",
            Style::new().fg(theme::muted()),
        )));
        frame.render_widget(Paragraph::new(lines), body);
        body
    }

    /// What `ls` or `Tab` found, in columns. Only what a click can type
    /// lights up under the pointer; the entry `Tab` chose has a ground.
    pub(in crate::helper) fn draw_list_sheet(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        opened: f32,
    ) -> Rect {
        let (_, tone) = self.mode_name();
        let Some(mut list) = self.dir_terminal.listing.take() else {
            return Rect::default();
        };
        let width = area.width.saturating_sub(ui::GUTTER * 2);
        let room = area.height.saturating_sub(ui::SHEET_ROWS);
        let grid = list.lay_out(width as usize, room as usize);

        // The count and the end of the path stay clear of the button.
        let count = format!(" · {}", list.count());
        let button = ui::button_width(KeyCode::Esc, "close") as usize + 2;
        let title_room = (width as usize).saturating_sub(count.width() + button);
        let title = format!("{}{count}", ui::truncate_start(&list.folder, title_room));
        let body = ui::sheet(frame, area, &title, tone, "close", grid.rows as u16, opened);

        for (slot, index) in list.shown().enumerate() {
            let entry = &list.entries[index];
            let cell = Rect {
                x: body.x + ((slot % grid.columns) * (grid.cell + COLUMN_GAP)) as u16,
                y: body.y + (slot / grid.columns) as u16,
                width: grid.cell as u16,
                height: 1,
            }
            .intersection(body);
            let clickable = self.dir_terminal.can_choose(entry);
            let picked = list.pick == Some(index);
            if clickable && ui::hovered(cell) {
                ui::fill(frame, cell, ui::hover());
            } else if picked {
                ui::fill(frame, cell, theme::blend(theme::p().surface, tone, 0.3));
            }
            if clickable {
                ui::entry_area(cell, index);
            }

            let (icon, _) = file_icon(entry.is_dir, &entry.name);
            let (icon_color, name_color, slash) = if entry.is_dir {
                (theme::paint(tone), theme::text(), "/")
            } else {
                (theme::muted(), theme::muted(), "")
            };
            let room = grid.cell.saturating_sub(ICON_CELLS + slash.len());
            let name = ui::truncate_revealing(&entry.name, room, cell, "Name");
            let mut line = Line::from(vec![
                Span::styled(format!("{icon} "), Style::new().fg(icon_color)),
                Span::styled(format!("{name}{slash}"), Style::new().fg(name_color)),
            ]);
            if picked {
                line = line.patch_style(Style::new().bold());
            }
            frame.render_widget(line, cell);
        }
        self.dir_terminal.listing = Some(list);
        body
    }

    pub(in crate::helper) fn draw_quit_sheet(
        &self,
        frame: &mut Frame,
        area: Rect,
        opened: f32,
    ) -> Rect {
        let pending = self.submissions.iter().filter(|s| !s.done()).count();
        let ask = ui::Ask {
            title: "Quit?",
            tone: theme::p().warning,
            cancel: "Stay",
            action: "Quit anyway",
        };
        let body = ui::ask_sheet(frame, area, &ask, 2, opened);
        let lines = vec![
            Line::from(vec![
                Span::styled("! ", Style::new().fg(theme::warning()).bold()),
                Span::styled(
                    format!(
                        "{pending} submission{} still being judged",
                        if pending == 1 { " is" } else { "s are" }
                    ),
                    Style::new().fg(theme::text()),
                ),
            ]),
            Line::from(Span::styled(
                "zch loses the verdict; Safari keeps the page",
                Style::new().fg(theme::muted()),
            )),
        ];
        frame.render_widget(Paragraph::new(lines), body);
        body
    }

    pub(in crate::helper) fn draw_pane_dialog(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        opened: f32,
    ) -> Rect {
        let Helper {
            pane_dialog,
            tc_list,
            ..
        } = self;
        let Some(dialog) = pane_dialog.as_mut() else {
            return Rect::default();
        };

        // As tall as it can be: this is for reading.
        let body = ui::sheet(
            frame,
            area,
            &dialog.title,
            theme::p().accent,
            "close",
            area.height,
            opened,
        );
        if body.height == 0 || body.width == 0 {
            return Rect::default();
        }

        if let DialogContent::Paged {
            case_index,
            version,
            line_count,
            page_start,
            warning,
            ..
        } = &mut dialog.content
            && let Some(tc) = tc_list.testcases.get(*case_index)
            && tc.got_version() != *version
        {
            *version = tc.got_version();
            *line_count = tc.got_line_count();
            *warning = tc.got_is_paged();
            *page_start = usize::MAX;
        }

        let total_lines = dialog.content.total_lines();
        dialog.scroll = dialog
            .scroll
            .min(total_lines.saturating_sub(body.height as usize));
        sync_paged_page(&mut dialog.content, tc_list, dialog.scroll);

        let content_width = dialog.content_width();
        let mut vscroll = total_lines > body.height as usize;
        let mut usable_width = body.width.saturating_sub(u16::from(vscroll) * 2);
        let mut hscroll = content_width > usable_width as usize;
        let mut content_height = body.height.saturating_sub(u16::from(hscroll) * 2);
        vscroll = total_lines > content_height as usize;
        usable_width = body.width.saturating_sub(u16::from(vscroll) * 2);
        if !hscroll && content_width > usable_width as usize {
            hscroll = true;
            content_height = body.height.saturating_sub(2);
            vscroll = total_lines > content_height as usize;
            usable_width = body.width.saturating_sub(u16::from(vscroll) * 2);
        }
        dialog.viewport = content_height.max(1);
        dialog.viewport_width = usable_width.max(1);
        dialog.h_scroll = dialog
            .h_scroll
            .min(content_width.saturating_sub(usable_width as usize));

        let max_scroll = total_lines.saturating_sub(dialog.viewport as usize);
        dialog.scroll = dialog.scroll.min(max_scroll);

        let scroll = dialog.scroll;
        let h_scroll = dialog.h_scroll;
        sync_paged_page(&mut dialog.content, tc_list, scroll);
        let display_lines = dialog.visible(scroll, content_height as usize);

        let content_area = Rect {
            width: usable_width,
            height: content_height,
            ..body
        };
        frame.render_widget(
            Paragraph::new(Text::from(display_lines))
                .style(Style::new().fg(theme::text()))
                .scroll((0, h_scroll.min(u16::MAX as usize) as u16)),
            content_area,
        );

        dialog.v_scroll_area = Rect::default();
        if vscroll {
            let mut state =
                ScrollbarState::new(total_lines - dialog.viewport as usize).position(dialog.scroll);
            let scroll_area = Rect {
                x: body.right().saturating_sub(1),
                y: content_area.y,
                width: 1,
                height: content_height.max(1),
            };
            dialog.v_scroll_area = scroll_area;
            frame.render_stateful_widget(
                scrollbar(ScrollbarOrientation::VerticalRight),
                scroll_area,
                &mut state,
            );
        } else {
            dialog.v_scroll_drag = None;
        }

        dialog.h_scroll_area = Rect::default();
        if hscroll {
            let max_h_scroll = content_width.saturating_sub(usable_width as usize);
            let mut state = ScrollbarState::new(max_h_scroll).position(dialog.h_scroll);
            let scroll_area = Rect {
                x: body.x,
                y: body.bottom().saturating_sub(1),
                width: usable_width,
                height: 1,
            };
            dialog.h_scroll_area = scroll_area;
            frame.render_stateful_widget(
                scrollbar(ScrollbarOrientation::HorizontalBottom),
                scroll_area,
                &mut state,
            );
        } else {
            dialog.h_scroll_drag = None;
        }
        content_area
    }
}
