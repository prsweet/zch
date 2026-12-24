//! Shared by the test modules here: reading back a rendered line.

use ratatui::text::Line;

use crate::components::theme;

pub(super) fn red_spans(line: &Line<'static>) -> Vec<String> {
    line.spans
        .iter()
        .filter(|span| span.style.fg == Some(theme::error()))
        .map(|span| span.content.to_string())
        .collect()
}

pub(super) fn contents<'a>(line: &'a Line<'static>) -> Vec<&'a str> {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}
