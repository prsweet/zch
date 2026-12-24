//! The card under the header: the whole problem name and folder path, each
//! with a button that copies it.
//!
//! Resting the pointer on either opens it, and so does a click, for
//! terminals that only report clicks. It needs nothing but standard mouse
//! reports, and no keyboard focus. A terminal never says that the pointer
//! left it, so the card also closes by itself once the pointer stops moving.

use ratatui::{Frame, crossterm::event::MouseEvent};

use super::*;
use crate::components::ui;

/// How long the pointer rests before the card opens, so that passing over
/// the header does not flash it.
const OPEN_AFTER: Duration = Duration::from_millis(200);
/// How long an open card stays once the pointer stops moving.
const CLOSE_AFTER: Duration = Duration::from_secs(6);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HeaderItem {
    Problem,
    Folder,
}

pub(super) struct HeaderCard {
    /// When it opens.
    pub(super) opens_at: Instant,
    pub(super) moved_at: Instant,
    pub(super) pointer: Position,
    /// The button pressed last, which says so.
    pub(super) copied: Option<HeaderItem>,
    /// Where it was drawn last frame.
    pub(super) area: Rect,
    pub(super) buttons: Vec<(HeaderItem, Rect)>,
}

impl HeaderCard {
    fn new(pointer: Position, now: Instant) -> Self {
        Self {
            opens_at: now + OPEN_AFTER,
            moved_at: now,
            pointer,
            copied: None,
            area: Rect::default(),
            buttons: Vec::new(),
        }
    }

    pub(super) fn open(&self, now: Instant) -> bool {
        now >= self.opens_at
    }

    pub(super) fn expired(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.moved_at) >= CLOSE_AFTER
    }

    /// How soon it changes by itself: opening, or closing.
    pub(super) fn wakes_in(&self, now: Instant) -> Duration {
        let at = if self.open(now) && !self.area.is_empty() {
            self.moved_at + CLOSE_AFTER
        } else {
            // Due, or not on screen yet.
            self.opens_at
        };
        at.saturating_duration_since(now)
    }
}

impl Helper {
    /// Opens, keeps or closes the card as the pointer moves, and presses its
    /// buttons. Returns whether the event was used up.
    pub(super) fn track_header_card(&mut self, mouse: &MouseEvent) -> bool {
        if self.open_sheet().is_some() {
            self.header_card = None;
            return false;
        }
        let now = Instant::now();
        let position = Position::new(mouse.column, mouse.row);
        let on_text = self.header_text.iter().any(|area| area.contains(position));
        let open = self.header_card.as_ref().filter(|card| card.open(now));
        let on_card = open.is_some_and(|card| card.area.contains(position));
        match mouse.kind {
            // Between the text and the card is still on the way to it.
            MouseEventKind::Moved
                if on_text
                    || on_card
                    || (open.is_some() && self.header_area.contains(position)) =>
            {
                let card = self
                    .header_card
                    .get_or_insert_with(|| HeaderCard::new(position, now));
                card.pointer = position;
                card.moved_at = now;
                false
            }
            MouseEventKind::Down(MouseButton::Left) if on_card => {
                let pressed = open.and_then(|card| {
                    let hit = |(_, area): &&(HeaderItem, Rect)| area.contains(position);
                    card.buttons.iter().find(hit).map(|(item, _)| *item)
                });
                if let Some(item) = pressed {
                    self.copy_header_item(item);
                }
                true
            }
            MouseEventKind::Down(MouseButton::Left) if on_text => {
                let card = self
                    .header_card
                    .get_or_insert_with(|| HeaderCard::new(position, now));
                card.opens_at = card.opens_at.min(now);
                card.moved_at = now;
                false
            }
            // The button coming back up after either press.
            MouseEventKind::Up(_) if on_card || on_text => false,
            _ => {
                self.header_card = None;
                false
            }
        }
    }

    /// The text a header item copies: the folder as a full path, which works
    /// anywhere it is pasted.
    pub(super) fn header_item_text(&self, item: HeaderItem) -> Option<String> {
        match item {
            HeaderItem::Problem => self.active_problem.as_ref().map(|p| p.name.clone()),
            HeaderItem::Folder => Some(self.dir_terminal.cur_dir.display().to_string()),
        }
    }

    fn copy_header_item(&mut self, item: HeaderItem) {
        let Some(text) = self.header_item_text(item) else {
            return;
        };
        if !copy_to_clipboard(&text) {
            self.status.error(NO_CLIPBOARD);
            return;
        }
        self.status.success(match item {
            HeaderItem::Problem => "copied the problem name",
            HeaderItem::Folder => "copied the folder path",
        });
        if let Some(card) = &mut self.header_card {
            card.copied = Some(item);
            card.moved_at = Instant::now();
        }
    }

    /// Draws the card right under the header, over whatever is there.
    pub(super) fn draw_header_card(&mut self, frame: &mut Frame, now: Instant) {
        if self
            .header_card
            .as_ref()
            .is_some_and(|card| card.expired(now))
        {
            self.header_card = None;
        }
        let Some(card) = self.header_card.as_ref().filter(|card| card.open(now)) else {
            return;
        };
        const LABEL: u16 = 10;
        const BUTTON: u16 = 8;
        let screen = frame.area();
        let below = self.header_area.bottom();
        let width = screen.width.saturating_sub(ui::GUTTER * 2);
        let text_width = width.saturating_sub(ui::GUTTER * 2 + LABEL + BUTTON + 2);
        if text_width == 0 {
            return;
        }

        let rows: Vec<(HeaderItem, &str, Vec<String>)> = [
            (HeaderItem::Problem, "problem"),
            (HeaderItem::Folder, "folder"),
        ]
        .into_iter()
        .filter_map(|(item, label)| {
            let text = self.header_item_text(item)?;
            Some((item, label, ui::wrap_cells(&text, text_width as usize)))
        })
        .collect();
        let height = rows
            .iter()
            .map(|(_, _, lines)| lines.len() as u16 + 1)
            .sum::<u16>()
            + 1;
        // The console stays readable.
        let area = Rect {
            x: screen.x + ui::GUTTER,
            y: below,
            width,
            height: height.min(screen.bottom().saturating_sub(below + 1)),
        };
        frame.render_widget(ratatui::widgets::Clear, area);
        ui::fill(frame, area, theme::card());

        let mut buttons = Vec::new();
        let mut y = area.y + 1;
        for (item, label, lines) in rows {
            let row = Rect {
                x: area.x + ui::GUTTER,
                y,
                width: area.width - ui::GUTTER * 2,
                height: 1,
            };
            for (index, line) in lines.iter().enumerate() {
                let row = Rect {
                    y: y + index as u16,
                    ..row
                };
                if row.y >= area.bottom() {
                    break;
                }
                let label = if index == 0 { label } else { "" };
                frame.render_widget(
                    Line::from(vec![
                        Span::styled(
                            format!("{label:<width$}", width = LABEL as usize),
                            Style::new().fg(theme::muted()),
                        ),
                        Span::styled(line.clone(), Style::new().fg(theme::text())),
                    ]),
                    row,
                );
            }
            if y < area.bottom() {
                let button = Rect {
                    x: row.right() - BUTTON,
                    width: BUTTON,
                    ..row
                };
                let style = if button.contains(card.pointer) {
                    Style::new().fg(theme::bg()).bg(theme::accent()).bold()
                } else {
                    Style::new().fg(theme::accent()).bg(theme::surface())
                };
                let text = if card.copied == Some(item) {
                    "copied"
                } else {
                    "copy"
                };
                let width = BUTTON as usize;
                frame.render_widget(Span::styled(format!("{text:^width$}"), style), button);
                buttons.push((item, button));
            }
            y += lines.len() as u16 + 1;
        }
        if let Some(card) = &mut self.header_card {
            card.area = area;
            card.buttons = buttons;
        }
    }
}
