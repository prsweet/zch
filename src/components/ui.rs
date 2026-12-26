//! Shared visual language.
//!
//! The canvas is pure black, like the editor beside it. Structure comes from
//! whitespace first, and a single hairline where two regions meet, a sheet
//! included — never boxes inside boxes. Text carries
//! three weights: `text` for what you read, `muted` for labels, `faint` for
//! metadata. Colour marks exceptions (a verdict, the focus), not structure.

use std::cell::{Cell, RefCell};

use ratatui::{
    Frame,
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::{Alignment, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Widget},
};
use unicode_width::UnicodeWidthStr;

use super::{icons, theme};

/// Horizontal page gutter.
pub const GUTTER: u16 = 2;

pub fn canvas(frame: &mut Frame, area: Rect) {
    frame.render_widget(Block::default().style(Style::new().bg(theme::bg())), area);
}

pub fn fill(frame: &mut Frame, area: Rect, color: Color) {
    frame.render_widget(Block::default().style(Style::new().bg(color)), area);
}

pub fn fill_buf(buf: &mut Buffer, area: Rect, color: Color) {
    buf.set_style(area, Style::new().bg(color));
}

/// A rule drawn on the top edge of its row, touching the block above it. A
/// line through the middle (`─`) would leave half a row of canvas between.
pub const TOP_RULE: &str = "▔";
/// The same on the bottom edge, touching the block below.
pub const BOTTOM_RULE: &str = "▁";

/// `text` broken into lines of at most `width` cells, wherever they fill up:
/// for paths and names, which have no words to break at.
pub fn wrap_cells(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    let mut used = 0;
    for ch in text.chars() {
        let cells = UnicodeWidthStr::width(ch.to_string().as_str());
        if used + cells > width && used > 0 {
            lines.push(String::new());
            used = 0;
        }
        used += cells;
        if let Some(line) = lines.last_mut() {
            line.push(ch);
        }
    }
    lines
}

/// `left` and `right` on one row, pinned to opposite edges. The right side
/// wins a collision, so status stays readable.
pub fn row(frame: &mut Frame, area: Rect, left: Line<'static>, right: Line<'static>) {
    row_buf(frame.buffer_mut(), area, left, right);
}

pub fn row_buf(buf: &mut Buffer, area: Rect, left: Line<'static>, right: Line<'static>) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let right_width = right.width().min(area.width as usize) as u16;
    if right_width > 0 {
        Paragraph::new(right).alignment(Alignment::Right).render(
            Rect {
                x: area.x + area.width - right_width,
                width: right_width,
                height: 1,
                ..area
            },
            buf,
        );
    }
    if area.width > right_width {
        let gap = if right_width > 0 {
            2.min(area.width - right_width)
        } else {
            0
        };
        Paragraph::new(left).render(
            Rect {
                width: area.width - right_width - gap,
                height: 1,
                ..area
            },
            buf,
        );
    }
}

/// The name of a key, as the help lists it. Brackets are for buttons.
pub fn key(key: &str) -> Span<'static> {
    Span::styled(key.to_string(), Style::new().fg(theme::accent()).bold())
}

/// Truncates to `max` display cells, keeping the start.
pub fn truncate(text: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    if text.width() <= max {
        return text.to_string();
    }
    let budget = max.saturating_sub(1);
    let mut used = 0;
    let mut out = String::new();
    for ch in text.chars() {
        let width = UnicodeWidthStr::width(ch.to_string().as_str());
        if used + width > budget {
            break;
        }
        used += width;
        out.push(ch);
    }
    out.push('…');
    out
}

/// Truncates to `max` display cells, keeping the end: for a path, whose last
/// folder says the most.
pub fn truncate_start(text: &str, max: usize) -> String {
    if text.width() <= max {
        return text.to_string();
    }
    let mut start = text.len();
    for (at, _) in text.char_indices().rev() {
        if text[at..].width() + 1 > max {
            break;
        }
        start = at;
    }
    if max == 0 {
        return String::new();
    }
    format!("…{}", &text[start..])
}

/// Text the screen had to cut short, and where it was drawn: a double-click
/// there opens it whole. Only cut text registers, so a double-click on text
/// that fits does nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reveal {
    pub area: Rect,
    pub title: String,
    pub text: String,
}

// Rebuilt every frame by whatever draws; one per thread so parallel tests
// never see each other's.
thread_local! {
    static REVEALS: RefCell<Vec<Reveal>> = const { RefCell::new(Vec::new()) };
}

/// Forget last frame's cut text: call before drawing, and again before a
/// sheet so nothing under it stays clickable.
pub fn clear_reveals() {
    REVEALS.with(|reveals| reveals.borrow_mut().clear());
}

/// Offers `text` whole at `area`, where it was drawn cut.
pub fn reveal(area: Rect, title: &str, text: &str) {
    if area.is_empty() {
        return;
    }
    REVEALS.with(|reveals| {
        reveals.borrow_mut().push(Reveal {
            area,
            title: title.to_string(),
            text: text.to_string(),
        });
    });
}

/// The cut text drawn at `position`, topmost first.
pub fn reveal_at(position: Position) -> Option<Reveal> {
    REVEALS.with(|reveals| {
        reveals
            .borrow()
            .iter()
            .rev()
            .find(|reveal| reveal.area.contains(position))
            .cloned()
    })
}

/// [`truncate`], offering the whole text at `area` when it had to be cut.
pub fn truncate_revealing(text: &str, max: usize, area: Rect, title: &str) -> String {
    let shown = truncate(text, max);
    if shown != text {
        reveal(area, title, text);
    }
    shown
}

/// Dim everything already drawn: the backdrop behind a sheet. Dimming is
/// a courtesy, not the cue — the border and the hint row say "dialog".
pub fn dim(frame: &mut Frame, area: Rect) {
    let buf = frame.buffer_mut();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buf[(x, y)];
            cell.modifier.insert(Modifier::DIM);
        }
    }
}

/// Rows a sheet takes around its body: the rule, the title, a blank row
/// under it and one under the body.
pub const SHEET_ROWS: u16 = 4;
/// Rows the buttons of an asking sheet add: their own and the blank one
/// that keeps them apart from the body.
const BUTTON_ROWS: u16 = 2;

/// A sheet: it rises from the console over the full width of `area`, the
/// screen between the header and the console, `body_rows` tall if there is
/// room. It wears the console's colour under a rule. What it does not cover
/// steps back.
///
/// This one is for reading and settings, so all it has is a way out, where a
/// window has it: a button at the top right that says what `Esc` does here
/// (`esc`, left out when empty). A sheet that asks something is an [`ask_sheet`].
///
/// `opened` is the open transition in `[0, 1]`: the rule and title fade up
/// so a sheet arrives instead of popping.
pub fn sheet(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    tone: theme::Rgb,
    esc: &str,
    body_rows: u16,
    opened: f32,
) -> Rect {
    let height = body_rows + SHEET_ROWS;
    let sheet = sheet_frame(frame, area, title, tone, height, opened);
    let title_row = sheet_row(sheet, 1);
    if !esc.is_empty() && button_width(KeyCode::Esc, esc) < title_row.width {
        button(frame, title_row, KeyCode::Esc, esc, None);
    }
    Rect {
        height: sheet.height.saturating_sub(SHEET_ROWS),
        ..sheet_row(sheet, 3)
    }
}

/// What an [`ask_sheet`] asks: its colour, and its two buttons.
pub struct Ask<'a> {
    pub title: &'a str,
    pub tone: theme::Rgb,
    /// The button that leaves things as they are: `Esc`.
    pub cancel: &'a str,
    /// The button that goes ahead: `Enter`.
    pub action: &'a str,
}

/// A [`sheet`] with a question, answered by two buttons at the bottom right,
/// the one that goes ahead last.
pub fn ask_sheet(frame: &mut Frame, area: Rect, ask: &Ask, body_rows: u16, opened: f32) -> Rect {
    let height = body_rows + SHEET_ROWS + BUTTON_ROWS;
    let sheet = sheet_frame(frame, area, ask.title, ask.tone, height, opened);
    ask_buttons(frame, sheet_row(sheet, sheet.height.saturating_sub(2)), ask);
    Rect {
        height: sheet.height.saturating_sub(SHEET_ROWS + BUTTON_ROWS),
        ..sheet_row(sheet, 3)
    }
}

/// The two buttons of `ask` at the right end of `row`.
pub fn ask_buttons(frame: &mut Frame, row: Rect, ask: &Ask) {
    let action = button(frame, row, KeyCode::Enter, ask.action, Some(ask.tone));
    let rest = Rect {
        width: action.x.saturating_sub(row.x + BUTTON_GAP),
        ..row
    };
    button(frame, rest, KeyCode::Esc, ask.cancel, None);
}

/// The cells between two buttons.
pub const BUTTON_GAP: u16 = 2;

/// A button at the right end of `row` that presses `code`. Returns where it
/// is.
pub fn button(
    frame: &mut Frame,
    row: Rect,
    code: KeyCode,
    label: &str,
    tone: Option<theme::Rgb>,
) -> Rect {
    let width = button_width(code, label).min(row.width);
    let area = Rect {
        x: row.right() - width,
        width,
        height: 1,
        ..row
    };
    button_at(frame, area, code.into(), label, tone);
    area
}

/// How wide the button that presses `code` is.
pub fn button_width(code: KeyCode, label: &str) -> u16 {
    let hint = key_hint(code, label);
    let gap = usize::from(!hint.is_empty());
    (Span::raw(label).width() + gap + Span::raw(hint).width() + 2) as u16
}

/// The key a button names after its label; a letter is marked in the label
/// instead. Esc has a symbol too, but few people know it and some fonts
/// lack it.
fn key_hint(code: KeyCode, label: &str) -> &'static str {
    match code {
        KeyCode::Enter => "⏎",
        KeyCode::Tab => "tab",
        KeyCode::Esc if !label.contains("Esc") => "esc",
        _ => "",
    }
}

/// `[label key]`: every button is quiet text, in `tone` when it is the main
/// one, and gets a ground of its own only under the pointer. Its key is
/// dimmer than the label, or marked in it when it is part of it.
pub fn button_at(
    frame: &mut Frame,
    area: Rect,
    press: KeyEvent,
    label: &str,
    tone: Option<theme::Rgb>,
) {
    let lit = hovered(area);
    let p = theme::p();
    let accent = Style::new().fg(theme::accent()).bold();
    // The brackets, the label, a letter marked in it, and the key after it.
    let (brackets, style, mark, hint_style) = match (tone, lit) {
        (Some(tone), true) => {
            let style = Style::new().fg(theme::bg()).bg(theme::paint(tone)).bold();
            (style, style, style, style.fg(theme::blend(p.bg, tone, 0.3)))
        }
        (Some(tone), false) => {
            let style = Style::new().fg(theme::paint(tone)).bold();
            let dim = Style::new().fg(theme::blend(tone, p.surface, 0.4));
            (style, style, style, dim)
        }
        (None, true) => {
            let style = Style::new().fg(theme::text()).bg(hover());
            (style, style, accent.bg(hover()), style.fg(theme::muted()))
        }
        (None, false) => {
            let faint = Style::new().fg(theme::faint());
            (faint, Style::new().fg(theme::muted()), accent, faint)
        }
    };
    let mut spans = vec![Span::styled("[", brackets)];
    spans.extend(label_spans(press, label, style, mark, hint_style));
    spans.push(Span::styled("]", brackets));
    // Over whatever is there, such as a long title.
    frame.render_widget(Clear, area);
    fill(frame, area, theme::surface());
    frame.render_widget(Line::from(spans), area);
    press_area(area, press);
}

/// The label of a button that presses `press`, and its key: marked in the
/// label when it is part of it, after it otherwise.
fn label_spans(
    press: KeyEvent,
    label: &str,
    style: Style,
    mark: Style,
    hint_style: Style,
) -> [Span<'static>; 4] {
    let marked = match press.code {
        KeyCode::Char(letter) if press.modifiers.is_empty() => {
            label.find(letter).map(|at| at..at + letter.len_utf8())
        }
        KeyCode::Esc => label.find("Esc").map(|at| at..at + 3),
        _ => None,
    }
    .unwrap_or(label.len()..label.len());
    let mut hint = key_hint(press.code, label).to_string();
    if !hint.is_empty() {
        hint.insert(0, ' ');
    }
    [
        Span::styled(label[..marked.start].to_string(), style),
        Span::styled(label[marked.clone()].to_string(), mark),
        Span::styled(label[marked.end..].to_string(), style),
        Span::styled(hint, hint_style),
    ]
}

/// The cells of ground left and right of a chip's label.
const CHIP_PAD: u16 = 2;

/// How wide the chip that presses `code` is: padding instead of brackets.
pub fn chip_width(code: KeyCode, label: &str) -> u16 {
    button_width(code, label) - 2 + CHIP_PAD * 2
}

/// A button that floats on the canvas: only its own ground sets it apart,
/// and that lights up under the pointer.
pub fn chip(frame: &mut Frame, area: Rect, press: KeyEvent, label: &str) {
    let lit = hovered(area);
    let (text, hint) = if lit {
        (theme::text(), theme::muted())
    } else {
        (theme::muted(), theme::faint())
    };
    let style = Style::new().fg(text);
    let mark = Style::new().fg(theme::accent()).bold();
    fill(frame, area, chip_ground(lit));
    let label_area = Rect {
        x: area.x + CHIP_PAD,
        ..area
    }
    .intersection(area);
    let spans = label_spans(press, label, style, mark, Style::new().fg(hint));
    frame.render_widget(Line::from(spans.to_vec()), label_area);
    press_area(area, press);
}

/// A chip's ground: the surface, blended a little towards the text, as the
/// surface alone is hard to tell from the canvas.
pub fn chip_ground(lit: bool) -> Color {
    let p = theme::p();
    theme::blend(p.surface, p.text, if lit { 0.24 } else { 0.08 })
}

/// `[×]`: a button of one glyph in its own colour, which fills all of it
/// when it is `lit`.
pub fn glyph_button(buf: &mut Buffer, area: Rect, glyph: &str, color: Color, lit: bool) {
    let style = if lit {
        Style::new().fg(theme::bg()).bg(color).bold()
    } else {
        Style::new().fg(color)
    };
    Span::styled(format!("[{glyph}]"), style).render(area, buf);
}

/// An icon after a case's number, in the middle of its 3 cells and in its own
/// colour, which fills them when it is `lit`. A Nerd Font icon is wider than
/// its cell and reaches to the right, so the ground starts a quarter cell
/// late to keep the icon in its middle.
pub fn case_icon(buf: &mut Buffer, area: Rect, action: CaseAction, lit: bool) {
    let (icon, color) = (action.icon(), action.color());
    let line = if lit {
        let ground = Style::new().fg(theme::bg()).bg(color);
        Line::from(vec![
            Span::styled("▎", ground),
            Span::styled(format!("{icon} "), ground.bold()),
        ])
    } else {
        Line::styled(format!(" {icon} "), Style::new().fg(color))
    };
    line.render(area, buf);
}

/// The ground of what is under the pointer: a soft neutral grey.
pub fn hover() -> Color {
    let p = theme::p();
    theme::blend(p.surface, p.text, 0.16)
}

/// Draws the empty sheet with its title and returns all of it.
fn sheet_frame(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    tone: theme::Rgb,
    height: u16,
    opened: f32,
) -> Rect {
    dim(frame, area);
    let height = height.min(area.height);
    let sheet = Rect {
        y: area.bottom() - height,
        height,
        ..area
    };
    let p = theme::p();
    frame.render_widget(Clear, sheet);
    frame.render_widget(
        Block::new().style(Style::new().bg(theme::surface()).fg(theme::text())),
        sheet,
    );
    light_rule(frame, sheet, area.y, theme::blend(p.border, tone, opened));
    let title_row = sheet_row(sheet, 1);
    frame.render_widget(
        Span::styled(
            truncate(title, title_row.width as usize),
            Style::new()
                .fg(theme::blend(p.faint, p.text, opened))
                .bold(),
        ),
        title_row,
    );
    sheet
}

/// The rule along the top of `panel`. One that reaches up to `header`, the
/// first row under the header's own rule, lights that instead: two lines
/// would touch.
pub fn light_rule(frame: &mut Frame, panel: Rect, header: u16, color: Color) {
    let style = Style::new().fg(color);
    if panel.y == header && header > 0 {
        let above = Rect {
            y: header - 1,
            height: 1,
            ..panel
        };
        frame.buffer_mut().set_style(above, style);
    } else {
        let line = TOP_RULE.repeat(panel.width as usize);
        frame.render_widget(Span::styled(line, style), Rect { height: 1, ..panel });
    }
}

/// A row of a sheet, inside the page gutter.
fn sheet_row(sheet: Rect, offset: u16) -> Rect {
    Rect {
        x: sheet.x + GUTTER,
        y: sheet.y + offset,
        width: sheet.width.saturating_sub(GUTTER * 2),
        height: 1,
    }
    .intersection(sheet)
}

/// What a click does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Anything that shows a key presses that key, so the mouse and the
    /// keyboard can never do different things.
    Key(KeyEvent),
    /// An entry of the directory list, by its index, types its path.
    Entry(usize),
    /// An icon of a test case, by its index, acts on that case alone.
    Case(usize, CaseAction),
}

/// What the icons after a case's number do, in the order they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseAction {
    Run,
    Edit,
    Delete,
}

impl CaseAction {
    pub const ALL: [CaseAction; 3] = [CaseAction::Run, CaseAction::Edit, CaseAction::Delete];

    pub fn icon(self) -> &'static str {
        match self {
            CaseAction::Run => icons::RUN,
            CaseAction::Edit => icons::EDIT,
            CaseAction::Delete => icons::DELETE,
        }
    }

    pub fn color(self) -> Color {
        match self {
            CaseAction::Run | CaseAction::Edit => theme::accent(),
            CaseAction::Delete => theme::error(),
        }
    }
}

// Rebuilt every frame, like the cut text above.
thread_local! {
    static PRESS_AREAS: RefCell<Vec<(Rect, Press)>> = const { RefCell::new(Vec::new()) };
    static POINTER: Cell<Option<Position>> = const { Cell::new(None) };
}

/// Forget last frame's buttons: call before drawing, and again before a
/// sheet so nothing under it can be pressed.
pub fn clear_press_areas() {
    PRESS_AREAS.with(|areas| areas.borrow_mut().clear());
}

/// A click on `area` presses `key`.
pub fn press_area(area: Rect, key: impl Into<KeyEvent>) {
    add_press(area, Press::Key(key.into()));
}

/// A click on `area` chooses entry `index` of the directory list.
pub fn entry_area(area: Rect, index: usize) {
    add_press(area, Press::Entry(index));
}

/// A click on `area` does `action` to test case `index`.
pub fn case_area(area: Rect, index: usize, action: CaseAction) {
    add_press(area, Press::Case(index, action));
}

/// Something is drawn over `area`: what it touches can't be pressed.
pub fn cover_press_areas(area: Rect) {
    PRESS_AREAS.with(|areas| {
        areas
            .borrow_mut()
            .retain(|(under, _)| !under.intersects(area))
    });
}

fn add_press(area: Rect, press: Press) {
    PRESS_AREAS.with(|areas| areas.borrow_mut().push((area, press)));
}

/// What a click at `position` does.
pub fn press_at(position: Position) -> Option<Press> {
    PRESS_AREAS.with(|areas| {
        let areas = areas.borrow();
        let hit = areas.iter().rev().find(|(area, _)| area.contains(position));
        hit.map(|(_, press)| *press)
    })
}

pub fn set_pointer(position: Position) {
    POINTER.set(Some(position));
}

/// Whether the pointer, where it was last seen, is on `area`.
pub fn hovered(area: Rect) -> bool {
    POINTER.get().is_some_and(|pointer| area.contains(pointer))
}

/// The key a hint such as `Esc`, `r`, `Ctrl-H` or `Tab/⇧Tab` (its first)
/// stands for; `None` for one that is a direction, like `↑↓`.
pub fn hinted_key(hint: &str) -> Option<KeyEvent> {
    let first = hint.split('/').next().unwrap_or(hint);
    if let Some(letter) = first.strip_prefix("Ctrl-") {
        let letter = letter.chars().next()?.to_ascii_lowercase();
        return Some(KeyEvent::new(KeyCode::Char(letter), KeyModifiers::CONTROL));
    }
    let code = match first {
        "Esc" => KeyCode::Esc,
        "Enter" => KeyCode::Enter,
        "Tab" => KeyCode::Tab,
        "PgUp" => KeyCode::PageUp,
        _ => {
            let mut letters = first.chars();
            let letter = letters.next().filter(char::is_ascii_alphanumeric)?;
            if letters.next().is_some() {
                return None;
            }
            KeyCode::Char(letter)
        }
    };
    Some(code.into())
}

/// A label/value row in a sheet: `label` muted in a fixed column.
pub fn field(label: &str, label_width: usize, value: Vec<Span<'static>>) -> Line<'static> {
    let mut spans = vec![Span::styled(
        format!("{label:<label_width$}"),
        Style::new().fg(theme::muted()),
    )];
    spans.extend(value);
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_case_icon_is_one_cell_wide() {
        for action in CaseAction::ALL {
            assert_eq!(action.icon().width(), 1, "{action:?}");
        }
    }

    /// Without a line around it, a chip is only its ground.
    #[test]
    fn a_chip_stands_out_in_every_theme() {
        let luminance = |color: Color| match color {
            Color::Rgb(r, g, b) => [(r, 0.2126), (g, 0.7152), (b, 0.0722)]
                .into_iter()
                .map(|(part, weight)| (part as f64 / 255.0).powf(2.2) * weight)
                .sum::<f64>(),
            // A terminal with 256 colours: different ones are all there is.
            _ => f64::NAN,
        };
        for name in theme::ThemeName::ALL {
            theme::set(name);
            for (under, over) in [
                (theme::bg(), chip_ground(false)),
                (chip_ground(false), chip_ground(true)),
            ] {
                assert_ne!(under, over, "{name:?}");
                let (a, b) = (luminance(under) + 0.05, luminance(over) + 0.05);
                assert!(a.is_nan() || a.max(b) / a.min(b) > 1.2, "{name:?}");
            }
        }
    }

    #[test]
    fn only_cut_text_can_be_revealed() {
        clear_reveals();
        let area = Rect::new(4, 2, 10, 1);
        assert_eq!(truncate_revealing("fits", 10, area, "Error"), "fits");
        assert_eq!(reveal_at(Position::new(5, 2)), None, "nothing was cut");

        let long = "this one does not fit";
        assert_eq!(truncate_revealing(long, 10, area, "Error"), "this one …");
        let reveal = reveal_at(Position::new(5, 2)).expect("cut text is offered");
        assert_eq!(
            (reveal.title.as_str(), reveal.text.as_str()),
            ("Error", long)
        );
        assert_eq!(
            reveal_at(Position::new(5, 3)),
            None,
            "only where it was drawn"
        );
        clear_reveals();
        assert_eq!(reveal_at(Position::new(5, 2)), None);
    }

    #[test]
    fn truncation_never_exceeds_display_cells() {
        for text in ["hello", "コンテスト", "aコンテストb", "👩‍💻 code"] {
            for max in 1..12 {
                let short = truncate(text, max);
                assert!(
                    short.width() <= max,
                    "{text:?} at {max} produced {short:?} ({} cells)",
                    short.width()
                );
                let end = truncate_start(text, max);
                assert!(end.width() <= max, "{text:?} at {max}: {end:?}");
            }
        }
    }
}
