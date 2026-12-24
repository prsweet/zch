//! The card that drops from the header: the problem name or the folder,
//! whichever the pointer rests on, in full. Clicking it copies the text.
//!
//! A click on the header opens it too, for terminals that only report
//! clicks. It needs nothing but standard mouse reports, and no keyboard
//! focus. A terminal never says that the pointer left it, so the card also
//! closes by itself once the pointer stops moving.

use ratatui::{Frame, crossterm::event::MouseEvent};
use unicode_width::UnicodeWidthStr;

use super::*;
use crate::components::{dir_terminal::home_relative, icons, ui};

/// How long the pointer rests before the card opens, so that passing over
/// the header does not flash it.
const OPEN_AFTER: Duration = Duration::from_millis(200);
/// How long an open card stays once the pointer stops moving.
const CLOSE_AFTER: Duration = Duration::from_secs(6);

/// Inside the card, left and right.
const PAD: u16 = 2;
/// Between the text and the button.
const GAP: u16 = 3;
const COPY: &str = "[copy]";
const COPIED: &str = "copied";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HeaderItem {
    Problem,
    Folder,
}

pub(super) struct HeaderCard {
    pub(super) item: HeaderItem,
    pub(super) opens_at: Instant,
    pub(super) moved_at: Instant,
    pub(super) pointer: Position,
    pub(super) copied: bool,
    /// Where it was drawn last frame.
    pub(super) area: Rect,
}

impl HeaderCard {
    pub(super) fn open(&self, now: Instant) -> bool {
        now >= self.opens_at
    }

    fn expired(&self, now: Instant) -> bool {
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

    /// Whether the pointer is on the card, or on the header's bottom edge on
    /// its way there.
    fn reached_by(&self, position: Position, header: Rect) -> bool {
        let reach = Rect {
            y: header.bottom().saturating_sub(1),
            height: self.area.height + 1,
            ..self.area
        };
        !self.area.is_empty() && reach.contains(position)
    }
}

impl Helper {
    /// Opens, keeps or closes the card as the pointer moves, and copies when
    /// it is clicked. Returns whether the event was used up.
    pub(super) fn track_header_card(&mut self, mouse: &MouseEvent) -> bool {
        if self.open_sheet().is_some() {
            self.header_card = None;
            return false;
        }
        let now = Instant::now();
        let position = Position::new(mouse.column, mouse.row);
        let item = self
            .header_text
            .iter()
            .find(|(_, area)| area.contains(position))
            .map(|(item, _)| *item);
        let open = self.header_card.as_ref().is_some_and(|card| card.open(now));
        let on_card = self
            .header_card
            .as_ref()
            .is_some_and(|card| open && card.reached_by(position, self.header_area));
        match (mouse.kind, item) {
            (MouseEventKind::Moved, Some(item)) => {
                // From one to the other there is nothing more to wait for.
                self.show_header_card(item, position, if open { now } else { now + OPEN_AFTER });
                false
            }
            (MouseEventKind::Down(MouseButton::Left), Some(item)) => {
                self.show_header_card(item, position, now);
                false
            }
            (MouseEventKind::Moved, None) if on_card => {
                if let Some(card) = &mut self.header_card {
                    card.pointer = position;
                    card.moved_at = now;
                }
                false
            }
            (MouseEventKind::Down(MouseButton::Left), None) if on_card => {
                self.copy_header_item();
                true
            }
            // The button coming back up after either press.
            (MouseEventKind::Up(_), _) if on_card || item.is_some() => false,
            _ => {
                self.header_card = None;
                false
            }
        }
    }

    /// Points the card at `item`, keeping the one that is there already.
    fn show_header_card(&mut self, item: HeaderItem, pointer: Position, opens_at: Instant) {
        let now = Instant::now();
        match &mut self.header_card {
            Some(card) if card.item == item => {
                card.pointer = pointer;
                card.moved_at = now;
                card.opens_at = card.opens_at.min(opens_at);
            }
            card => {
                *card = Some(HeaderCard {
                    item,
                    opens_at,
                    moved_at: now,
                    pointer,
                    copied: false,
                    area: Rect::default(),
                });
            }
        }
    }

    /// What clicking the card copies: the folder as a full path, which works
    /// anywhere it is pasted.
    pub(super) fn header_item_text(&self, item: HeaderItem) -> Option<String> {
        match item {
            HeaderItem::Problem => self.active_problem.as_ref().map(|p| p.name.clone()),
            HeaderItem::Folder => Some(self.dir_terminal.cur_dir.display().to_string()),
        }
    }

    fn copy_header_item(&mut self) {
        let Some(item) = self.header_card.as_ref().map(|card| card.item) else {
            return;
        };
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
            card.copied = true;
            card.moved_at = Instant::now();
        }
    }

    /// Draws the card hanging from the header, its text lined up with the
    /// text it completes: the folder from the left, the problem from the
    /// right. It wears the sheets' card colour, under the header's own rule in
    /// the accent.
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
        let anchor = self
            .header_text
            .iter()
            .find(|(item, _)| *item == card.item)
            .map(|(_, area)| *area);
        let (Some(anchor), Some(copies)) = (anchor, self.header_item_text(card.item)) else {
            self.header_card = None;
            return;
        };
        let text = match card.item {
            HeaderItem::Problem => copies,
            HeaderItem::Folder => home_relative(&self.dir_terminal.cur_dir),
        };

        let screen = frame.area();
        let button = COPY.width() as u16;
        let around = PAD * 2 + GAP + button;
        let room = screen.width.saturating_sub(around).max(1);
        let lines = ui::wrap_cells(&text, room as usize);
        let text_width = lines.iter().map(|line| line.width()).max().unwrap_or(0) as u16;
        let width = (text_width + around).min(screen.width);
        let x = match card.item {
            HeaderItem::Folder => {
                let icon = icons::FOLDER_OPEN.width() as u16 + 2;
                (anchor.x + icon).saturating_sub(PAD)
            }
            HeaderItem::Problem => (anchor.right() + PAD).saturating_sub(width),
        };
        let y = self.header_area.bottom();
        // The rule, the text and a blank row; the console stays readable.
        let area = Rect {
            x: x.min(screen.right().saturating_sub(width)),
            y,
            width,
            height: (lines.len() as u16 + 2).min(screen.bottom().saturating_sub(y + 1)),
        };
        frame.render_widget(ratatui::widgets::Clear, area);
        ui::fill(frame, area, theme::card());
        // The header's rule goes on across the card, lit.
        frame.render_widget(
            Span::styled(
                ui::TOP_RULE.repeat(area.width as usize),
                Style::new().fg(theme::accent()),
            ),
            Rect { height: 1, ..area },
        );

        // The parents of a folder are quieter than its name, as above.
        let name_at = match card.item {
            HeaderItem::Problem => 0,
            HeaderItem::Folder => text.rfind('/').map_or(0, |slash| slash + 1),
        };
        let mut start = 0;
        for (index, line) in lines.iter().enumerate() {
            let row = Rect {
                x: area.x + PAD,
                y: area.y + 1 + index as u16,
                width: area.width.saturating_sub(PAD * 2),
                height: 1,
            };
            if row.y >= area.bottom() {
                break;
            }
            let (parents, name) = line.split_at(name_at.saturating_sub(start).min(line.len()));
            start += line.len();
            frame.render_widget(
                Line::from(vec![
                    Span::styled(parents, Style::new().fg(theme::muted())),
                    Span::styled(name, Style::new().fg(theme::text()).bold()),
                ]),
                row,
            );
            if index == 0 {
                let (label, style) = if card.copied {
                    (COPIED, Style::new().fg(Tone::Success.color()).bold())
                } else if area.contains(card.pointer) {
                    let lit = Style::new().fg(theme::card()).bg(theme::accent());
                    (COPY, lit.bold())
                } else {
                    (COPY, Style::new().fg(theme::accent()).bold())
                };
                frame.render_widget(
                    Span::styled(label, style),
                    Rect {
                        x: row.right().saturating_sub(button),
                        width: button.min(row.width),
                        ..row
                    },
                );
            }
        }
        if let Some(card) = &mut self.header_card {
            card.area = area;
        }
    }
}
