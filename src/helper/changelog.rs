//! "What's new": `CHANGELOG.md` as a sheet, opened with `n` and once after an
//! upgrade.

use ratatui::{
    Frame,
    widgets::{Paragraph, ScrollbarOrientation, ScrollbarState},
};

use super::*;
use crate::components::{scrollbar, ui};

/// The changelog the binary was built with.
const CHANGELOG: &str = include_str!("../../CHANGELOG.md");

/// Rows one wheel notch moves the sheet.
const WHEEL_ROWS: usize = 3;

/// One release: its heading (`3.1.1`, `Unreleased`) and what it lists.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Release {
    pub version: String,
    pub items: Vec<Item>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Item {
    /// A sentence under the heading.
    Note(String),
    /// A `- ` list entry, joined across its continuation lines.
    Bullet(String),
}

/// The releases in a changelog, in file order (newest first).
pub(super) fn parse(text: &str) -> Vec<Release> {
    let mut releases: Vec<Release> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if let Some(version) = line.strip_prefix("## ") {
            releases.push(Release {
                version: version.trim().to_string(),
                items: Vec::new(),
            });
            continue;
        }
        let Some(release) = releases.last_mut() else {
            continue;
        };
        if let Some(bullet) = line.strip_prefix("- ") {
            release.items.push(Item::Bullet(bullet.trim().to_string()));
        } else if line.starts_with("  ")
            && let Some(Item::Bullet(text)) = release.items.last_mut()
        {
            text.push(' ');
            text.push_str(line.trim());
        } else if !line.trim().is_empty() {
            release.items.push(Item::Note(line.trim().to_string()));
        }
    }
    releases
}

/// A run of text with no space inside it, as styled parts: `` `PATH`, ``
/// is one unit (code, then a comma) and never breaks between them.
type Unit = Vec<(String, bool)>;

/// The units of a line of markdown. A part is marked when it is `code`.
fn units(text: &str) -> Vec<Unit> {
    let mut units = Vec::new();
    let mut current: Unit = Vec::new();
    for (index, segment) in text.split('`').enumerate() {
        if index % 2 == 1 {
            if !segment.is_empty() {
                current.push((segment.to_string(), true));
            }
            continue;
        }
        if segment.starts_with(char::is_whitespace) && !current.is_empty() {
            units.push(std::mem::take(&mut current));
        }
        for (word_index, word) in segment.split_whitespace().enumerate() {
            if word_index > 0 && !current.is_empty() {
                units.push(std::mem::take(&mut current));
            }
            current.push((word.to_string(), false));
        }
        if segment.ends_with(char::is_whitespace) && !current.is_empty() {
            units.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        units.push(current);
    }
    units
}

/// `text` broken into lines of at most `width` columns. A unit is never
/// split unless it alone is wider than a line.
pub(super) fn wrap(text: &str, width: usize) -> Vec<Vec<Unit>> {
    let width = width.max(1);
    let mut lines: Vec<Vec<Unit>> = vec![Vec::new()];
    let mut used = 0;
    for unit in units(text) {
        let size: usize = unit.iter().map(|(part, _)| part.width()).sum();
        let line = lines.last_mut().expect("there is always a line");
        let gap = usize::from(!line.is_empty());
        if !line.is_empty() && used + gap + size > width {
            lines.push(vec![unit]);
            used = size;
        } else {
            used += gap + size;
            line.push(unit);
        }
    }
    lines
}

impl Helper {
    /// Opens the sheet at the newest release.
    pub(in crate::helper) fn open_changelog(&mut self) {
        self.show_changelog = true;
        self.changelog_scroll = 0;
    }

    /// Opens the sheet once after an upgrade (and for an existing user's
    /// first run of this feature), never on a fresh install.
    pub fn show_whats_new_after_upgrade(&mut self) {
        if self.fs_ops.upgraded_to(env!("CARGO_PKG_VERSION")) {
            self.open_changelog();
        }
    }

    pub(in crate::helper) fn handle_changelog_event(&mut self, event: &Event) {
        let (max, page) = self.changelog_limits;
        let to = |scroll: usize| scroll.min(max);
        match event {
            Event::Key(key) => match key.code {
                KeyCode::Esc | KeyCode::Char('q' | 'n') => self.show_changelog = false,
                KeyCode::Up | KeyCode::Char('k') => {
                    self.changelog_scroll = self.changelog_scroll.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.changelog_scroll = to(self.changelog_scroll + 1);
                }
                KeyCode::PageUp => {
                    self.changelog_scroll = self.changelog_scroll.saturating_sub(page);
                }
                KeyCode::PageDown | KeyCode::Char(' ') => {
                    self.changelog_scroll = to(self.changelog_scroll + page);
                }
                KeyCode::Home | KeyCode::Char('g') => self.changelog_scroll = 0,
                KeyCode::End | KeyCode::Char('G') => self.changelog_scroll = max,
                _ => {}
            },
            Event::Mouse(mouse) => match mouse.kind {
                MouseEventKind::ScrollUp => {
                    self.changelog_scroll = self.changelog_scroll.saturating_sub(WHEEL_ROWS);
                }
                MouseEventKind::ScrollDown => {
                    self.changelog_scroll = to(self.changelog_scroll + WHEEL_ROWS);
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Every line of the changelog laid out for `width` columns.
    fn changelog_lines(width: usize) -> Vec<Line<'static>> {
        let current = env!("CARGO_PKG_VERSION");
        let mut lines = Vec::new();
        for (index, release) in parse(CHANGELOG).iter().enumerate() {
            if index > 0 {
                lines.push(Line::default());
            }
            let mut heading = vec![Span::styled(
                release.version.clone(),
                Style::new().fg(theme::accent()).bold(),
            )];
            if release.version == current {
                heading.push(Span::styled("  installed", Style::new().fg(theme::faint())));
            }
            lines.push(Line::from(heading));
            for item in &release.items {
                let (marker, text, indent, body) = match item {
                    Item::Bullet(text) => ("• ", text, "  ", theme::text()),
                    Item::Note(text) => ("", text, "", theme::muted()),
                };
                for (row, line) in wrap(text, width.saturating_sub(indent.len()))
                    .iter()
                    .enumerate()
                {
                    let mut spans = vec![if row == 0 {
                        Span::styled(marker, Style::new().fg(theme::faint()))
                    } else {
                        Span::raw(indent)
                    }];
                    for (unit_index, unit) in line.iter().enumerate() {
                        if unit_index > 0 {
                            spans.push(Span::raw(" "));
                        }
                        for (part, code) in unit {
                            spans.push(Span::styled(
                                part.clone(),
                                Style::new().fg(if *code { theme::command() } else { body }),
                            ));
                        }
                    }
                    lines.push(Line::from(spans));
                }
            }
        }
        lines
    }

    pub(in crate::helper) fn draw_changelog(
        &mut self,
        frame: &mut Frame,
        area: Rect,
        opened: f32,
    ) -> Rect {
        let width = (area.width * 8 / 10).clamp(46, 84).min(area.width);
        let height = area.height.saturating_sub(4).clamp(8, 32).min(area.height);
        let body = ui::sheet(frame, area, "What's new", width, height, opened);
        if body.height == 0 || body.width < 8 {
            return Rect::default();
        }

        // One column on the right is left for the scrollbar.
        let lines = Self::changelog_lines(body.width.saturating_sub(2) as usize);
        let rows = body.height as usize;
        let max = lines.len().saturating_sub(rows);
        self.changelog_limits = (max, rows.saturating_sub(1).max(1));
        self.changelog_scroll = self.changelog_scroll.min(max);

        let shown: Vec<Line> = lines
            .iter()
            .skip(self.changelog_scroll)
            .take(rows)
            .cloned()
            .collect();
        frame.render_widget(
            Paragraph::new(shown),
            Rect {
                width: body.width.saturating_sub(2),
                ..body
            },
        );
        if max > 0 {
            let bar = Rect {
                x: body.right().saturating_sub(1),
                width: 1,
                ..body
            };
            let mut state = ScrollbarState::new(max).position(self.changelog_scroll);
            frame.render_stateful_widget(
                scrollbar(ScrollbarOrientation::VerticalRight),
                bar,
                &mut state,
            );
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_changelog_starts_with_the_version_being_built() {
        let releases = parse(CHANGELOG);
        let newest = &releases.first().expect("a release").version;
        assert!(
            newest == env!("CARGO_PKG_VERSION") || newest == "Unreleased",
            "CHANGELOG.md must list {} first, not {newest}",
            env!("CARGO_PKG_VERSION")
        );
        assert!(releases.iter().all(|release| !release.items.is_empty()));
    }

    #[test]
    fn parses_notes_bullets_and_continuations() {
        let releases = parse("# Changelog\n\n## 2.0\n\nA sentence.\n\n- one\n  more\n- two\n");
        assert_eq!(
            releases,
            [Release {
                version: "2.0".into(),
                items: vec![
                    Item::Note("A sentence.".into()),
                    Item::Bullet("one more".into()),
                    Item::Bullet("two".into()),
                ],
            }]
        );
    }

    #[test]
    fn wraps_on_words_keeping_punctuation_on_its_code() {
        let text_of = |lines: &[Vec<Unit>]| -> Vec<String> {
            lines
                .iter()
                .map(|line| {
                    line.iter()
                        .map(|unit| {
                            unit.iter()
                                .map(|(part, _)| part.as_str())
                                .collect::<String>()
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect()
        };
        let lines = wrap("press `Ctrl-H` for the keys", 12);
        assert_eq!(text_of(&lines), ["press Ctrl-H", "for the keys"]);
        assert!(lines[0][1][0].1, "Ctrl-H is code");
        assert!(!lines[0][0][0].1);

        let glued = wrap("the `zed` command (default `zed`), done", 80);
        assert_eq!(text_of(&glued), ["the zed command (default zed), done"]);
        assert_eq!(
            wrap("unbroken", 3)[0][0][0].0,
            "unbroken",
            "a long word stays whole"
        );
    }
}
