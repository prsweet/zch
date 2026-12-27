//! The row between the submissions and the console, in three versions to
//! choose from with `ZCH_GAP`. Goes away once one is chosen.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::helper) enum Gap {
    /// A row of the list's ground with a line through it.
    Line,
    /// The same row without the line.
    Empty,
    /// The last submission is right above the console.
    None,
}

impl Gap {
    pub(in crate::helper) fn from_env() -> Self {
        match std::env::var("ZCH_GAP").as_deref() {
            Ok("empty") => Gap::Empty,
            Ok("none") => Gap::None,
            _ => Gap::Line,
        }
    }

    pub(super) fn rows(self) -> u16 {
        u16::from(self != Gap::None)
    }

    /// `row` is empty where there is nothing to draw.
    pub(super) fn draw(self, frame: &mut Frame, row: Rect) {
        ui::fill(frame, row, theme::submissions());
        if self == Gap::Line {
            let line = inset(row);
            frame.render_widget(
                Span::styled(
                    "─".repeat(line.width as usize),
                    Style::new().fg(theme::border()),
                ),
                line,
            );
        }
    }
}
