//! Painting a case's card: rail, header, and the three boxes. Spacing comes
//! from `layout`.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Widget},
};
use ratatui_textarea::TextArea;
use unicode_width::UnicodeWidthStr;

use super::{
    ActiveBox, CaseFocus, CaseVerdict, CaseView, RunState, TestCase,
    layout::{
        BOX_EDGE, BOX_FRAME_ROWS, BOX_GAP, BOX_PAD_X, CARD_GAP, CARD_PAD_RIGHT, HEADER_GAP,
        HEADER_ROWS, ICON_GAP, ICON_WIDTH, LABEL_COLUMN, LABEL_START, text_area,
    },
    output::{pane_lines, pane_lines_cut},
};
use crate::components::{icons, motion, status, theme, ui, ui::CaseAction};

/// The glyphs of a pane's left edge and floor.
const FRAME: ratatui::widgets::BorderType = ratatui::widgets::BorderType::QuadrantInside;

impl TestCase {
    /// One case. Pane labels sit in the gutter under the case number, so the
    /// content starts on the row right below the header:
    ///
    /// ```text
    /// ▎ 02  R  E  D       wrong answer               9 ms · 3.0 MB -
    ///    in  5
    ///        6
    ///    exp  10                       ░ 0 ░░░░░░░░░░   (got: a tinted panel)
    /// ```
    ///
    /// R, E and D are the run, edit and delete icons.
    /// The rail marks focus only (selected, editing, delete target); the
    /// verdict is a word in its colour, which colours in as it arrives.
    pub fn draw_tc(&mut self, buf: &mut Buffer, area: Rect, view: &CaseView) {
        self.clipped = [false; 3];
        self.area.rect = area;
        self.collapse_toggle_area.rect = Rect { height: 1, ..area };
        self.input_box.rect = Rect::default();
        self.expected_box.rect = Rect::default();
        self.got_box.rect = Rect::default();
        self.text_areas = [Rect::default(); 3];
        self.icon_areas = [Rect::default(); 3];
        if area.width < 12 || area.height == 0 {
            return;
        }

        // The card is every row but the trailing gap that keeps cases
        // apart. It sits on the canvas: only the got box is filled.
        let card = Rect {
            height: area.height.saturating_sub(CARD_GAP).max(1),
            ..area
        };

        // Every card has a rail, quiet as the box frames; the case your
        // keys act on lights its own (the accent while editing, red when
        // picked for deletion). It is always there, so nothing shifts when
        // the mode changes.
        let rail = match view.focus {
            CaseFocus::Edit => theme::accent(),
            CaseFocus::Delete => theme::error(),
            CaseFocus::None => theme::border(),
        };
        // Exactly as tall as the card: never into the gap below it.
        for y in card.top()..card.bottom() {
            buf[(area.x, y)]
                .set_symbol(icons::RAIL)
                .set_style(Style::new().fg(rail));
        }

        self.draw_header(buf, Rect { height: 1, ..area }, view);
        if self.collapsed {
            return;
        }

        let input_rows = self.input_lines() as u16;
        let output_rows = self.output_rows() as u16;
        let box_x = area.x + LABEL_START;
        let box_width = area.width.saturating_sub(LABEL_START + CARD_PAD_RIGHT);
        let half = box_width.saturating_sub(BOX_GAP) / 2;

        // Each pane is open at the top and right: a left edge and a floor
        // frame it. Expected and got share a row of boxes.
        self.input_box.rect = Rect {
            x: box_x,
            y: area.y + HEADER_ROWS + HEADER_GAP,
            width: box_width,
            height: input_rows + BOX_FRAME_ROWS,
        };
        let output_y = self.input_box.rect.bottom();
        self.expected_box.rect = Rect {
            x: box_x,
            y: output_y,
            width: half,
            height: output_rows + BOX_FRAME_ROWS,
        };
        self.got_box.rect = Rect {
            x: box_x + half + BOX_GAP,
            y: output_y,
            width: box_width.saturating_sub(half + BOX_GAP),
            height: output_rows + BOX_FRAME_ROWS,
        };
        // Boxes may run past a partially scrolled card; draw what fits.
        let input_box = self.input_box.rect.intersection(area);
        let expected_box = self.expected_box.rect.intersection(area);
        let got_box = self.got_box.rect.intersection(area);

        let editing = view.focus == CaseFocus::Edit;
        let input_active = editing && view.active_box == ActiveBox::Input;
        let expected_active = editing && view.active_box == ActiveBox::Expected;
        pane_box(buf, input_box, frame_for(input_active), None);
        pane_box(buf, expected_box, frame_for(expected_active), None);
        // Got is the one filled box, framed in its verdict's colour.
        let got_frame = match self.verdict {
            CaseVerdict::Pending => frame_for(false),
            verdict => theme::paint(verdict.rgb()),
        };
        pane_box(buf, got_box, got_frame, Some(theme::got()));
        // Got needs no name: its fill and verdict-coloured frame say it.
        let boxes = [
            (self.input_box.rect, "inp", input_active),
            (self.expected_box.rect, "exp", expected_active),
        ];
        for (rect, label, active) in boxes {
            box_label(buf, rect, area, label, active);
        }

        self.text_areas =
            [&self.input_box, &self.expected_box, &self.got_box].map(|pane| text_area(pane.rect));
        let [input_text, expected_text, got_text] = self.text_areas;
        // A box being typed into scrolls instead; the rest are cut when their
        // lines run past the box, or the content was capped before drawing.
        let (input_lines, input_capped) = pane_lines_cut(&self.input_text());
        let (expected_lines, expected_capped) = pane_lines_cut(&self.expected_text());
        let (got_view, got_capped) = self.got_view_cut(view.state);
        self.clipped = [
            !input_active && (input_capped || overflows(&input_lines, input_text)),
            !expected_active && (expected_capped || overflows(&expected_lines, expected_text)),
            got_capped || self.got_is_paged() || overflows(&got_view, got_text),
        ];
        Self::render_pane(
            buf,
            &mut self.inp_content,
            input_text.intersection(area),
            input_active,
            editing,
            "type the input",
        );
        Self::render_pane(
            buf,
            &mut self.exp_content,
            expected_text.intersection(area),
            expected_active,
            editing,
            "type the expected output",
        );
        let got = got_text.intersection(area);
        if got.width > 0 {
            let got_lines: Vec<Line<'static>> = got_view
                .into_iter()
                .map(|line| clip_line(line, got.width as usize))
                .collect();
            Paragraph::new(Text::from(got_lines))
                .style(Style::new().fg(theme::text()))
                .render(got, buf);
        }
    }

    fn draw_header(&mut self, buf: &mut Buffer, row: Rect, view: &CaseView) {
        let number_style = match view.focus {
            CaseFocus::Delete => Style::new().fg(theme::error()).bold(),
            CaseFocus::Edit => Style::new().fg(theme::text()).bold(),
            CaseFocus::None => Style::new().fg(theme::muted()),
        };
        let chevron = if self.collapsed {
            icons::COLLAPSED
        } else {
            icons::EXPANDED
        };
        let compact = row.width < 56;
        let number = format!("{:02}", view.number);
        let left = Span::styled(
            format!("{number:>width$}", width = LABEL_COLUMN as usize),
            number_style,
        );
        let mut verdict_spans = vec![];
        match (self.verdict, view.state) {
            (CaseVerdict::Pending, RunState::Running) => {
                verdict_spans.push(Span::styled(
                    format!("{} ", motion::spinner(view.epoch, view.now)),
                    Style::new().fg(theme::accent()),
                ));
                verdict_spans.push(Span::styled("running", Style::new().fg(theme::muted())));
            }
            (CaseVerdict::Pending, RunState::Queued) => {
                verdict_spans.push(Span::styled("queued", Style::new().fg(theme::faint())));
            }
            (CaseVerdict::Pending, RunState::Idle) => {}
            (verdict, _) => {
                let reveal = self
                    .revealed_at
                    .map_or(1.0, |at| motion::ease_out(at, motion::REVEAL, view.now));
                verdict_spans.push(Span::styled(
                    verdict.label(compact),
                    Style::new()
                        .fg(theme::blend(theme::p().muted, verdict.rgb(), reveal))
                        .bold(),
                ));
            }
        }

        let verdict = Line::from(verdict_spans);
        let width = verdict.width() as u16;

        let region = Rect {
            x: row.x + LABEL_START,
            // Ends where the boxes do.
            width: row.width.saturating_sub(LABEL_START + CARD_PAD_RIGHT),
            ..row
        };
        // The icons follow the number. Their cells are kept without them
        // too, so nothing shifts when the mode changes.
        let icons_x = region.x + (left.width() as u16).max(LABEL_COLUMN + 1);
        let start = icons_x + ICON_WIDTH * CaseAction::ALL.len() as u16 + ICON_GAP;

        let mut right = vec![];
        if view.focus == CaseFocus::Delete {
            right.push(Span::styled(
                "delete?",
                Style::new().fg(theme::error()).bold(),
            ));
        } else {
            let mut facts = Vec::new();
            if let Some(ms) = self.verdict.time_ms() {
                facts.push(status::format_ms(ms));
            }
            if let Some(kb) = self.memory_kb
                && !compact
            {
                facts.push(format_memory(kb));
            }
            // On a row too tight for everything the facts go first. After
            // them come a space and the chevron.
            let room = region.right().saturating_sub(start + width + 1 + 2);
            while !facts.is_empty() && facts.join(" · ").width() > room as usize {
                facts.pop();
            }
            right.push(Span::styled(
                facts.join(" · "),
                Style::new().fg(theme::faint()),
            ));
        };
        right.push(Span::styled(
            format!(" {chevron}"),
            Style::new().fg(theme::faint()),
        ));
        let right = Line::from(right);
        let right_width = right.width() as u16;
        ui::row_buf(buf, region, Line::from(left), right);
        if view.icons {
            for (index, action) in CaseAction::ALL.into_iter().enumerate() {
                let area = Rect {
                    x: icons_x + index as u16 * ICON_WIDTH,
                    width: ICON_WIDTH,
                    ..row
                }
                .intersection(region);
                let icon = Span::styled(
                    format!(" {} ", action.icon()),
                    Style::new().fg(theme::faint()),
                );
                icon.render(area, buf);
                self.icon_areas[index] = area;
            }
        }

        // The verdict sits in the middle of the row, clear of the icons
        // and the facts; on a row too tight for that, it truncates.
        let end = region.right().saturating_sub(right_width + 1);
        if width == 0 || end <= start {
            return;
        }
        let x = (region.x + region.width.saturating_sub(width) / 2)
            .max(start)
            .min(end.saturating_sub(width).max(start));
        buf.set_line(x, row.y, &verdict, end - x);
    }

    fn render_pane(
        buf: &mut Buffer,
        textarea: &mut TextArea<'static>,
        content: Rect,
        is_active: bool,
        is_editing: bool,
        placeholder: &str,
    ) {
        if content.width == 0 || content.height == 0 {
            return;
        }

        // Only the box being edited is rendered as a TextArea — ratatui-textarea
        // positions the terminal cursor on render, so rendering another TextArea
        // after it would steal the cursor.
        if is_editing && is_active {
            textarea.set_style(Style::new().fg(theme::text()));
            textarea.set_cursor_style(Style::new().add_modifier(Modifier::REVERSED));
            textarea.set_cursor_line_style(Style::new());
            textarea.set_placeholder_text(placeholder);
            textarea.set_placeholder_style(Style::new().fg(theme::faint()));
            textarea.set_block(Block::default());
            textarea.render(content, buf);
        } else {
            let text = textarea.lines().join("\n");
            let panel = if text.trim().is_empty() {
                Paragraph::new(Span::styled("empty", Style::new().fg(theme::faint())))
            } else {
                let width = content.width as usize;
                let lines: Vec<Line<'static>> = pane_lines(&text)
                    .into_iter()
                    .map(|line| clip_line(line, width))
                    .collect();
                Paragraph::new(Text::from(lines)).style(Style::new().fg(theme::text()))
            };
            panel.render(content, buf);
        }
    }
}

/// A pane's frame colour: the accent while it is being edited.
fn frame_for(active: bool) -> Color {
    if active {
        theme::accent()
    } else {
        theme::border()
    }
}

/// A pane: a left edge and a floor in `frame`, and inside them `fill`, if
/// any, which square corners let sit flush in the box.
fn pane_box(buf: &mut Buffer, rect: Rect, frame: Color, fill: Option<Color>) {
    if rect.width < 2 || rect.height < 2 {
        return;
    }
    Block::new()
        .borders(Borders::LEFT | Borders::BOTTOM)
        .border_style(Style::new().fg(frame))
        .border_type(FRAME)
        .render(rect, buf);
    if let Some(fill) = fill {
        ui::fill_buf(
            buf,
            Rect {
                x: rect.x + 1,
                width: rect.width - 1,
                height: rect.height - 1,
                ..rect
            },
            fill,
        );
    }
}

/// A box's name in its top padding row, against its right edge, in the accent
/// while the box is being edited; skipped when that row is outside `visible`.
fn box_label(buf: &mut Buffer, rect: Rect, visible: Rect, label: &str, active: bool) {
    let style = if active {
        Style::new().fg(theme::accent()).bold()
    } else {
        Style::new().fg(theme::faint())
    };
    let row = Rect {
        x: rect.x + BOX_EDGE + BOX_PAD_X,
        width: rect.width.saturating_sub(BOX_EDGE + BOX_PAD_X * 2),
        height: 1,
        ..rect
    };
    if row.width == 0 || row.intersection(visible) != row {
        return;
    }
    Paragraph::new(Span::styled(label.to_string(), style))
        .alignment(ratatui::layout::Alignment::Right)
        .render(row, buf);
}

/// `812 KB`, `3.4 MB`, `256 MB`.
fn format_memory(kb: u64) -> String {
    if kb < 1024 {
        format!("{kb} KB")
    } else if kb < 100 * 1024 {
        format!("{:.1} MB", kb as f64 / 1024.0)
    } else {
        format!("{} MB", kb / 1024)
    }
}

/// Whether `lines` run past `region`, down or across.
fn overflows(lines: &[Line<'static>], region: Rect) -> bool {
    lines.len() > region.height as usize
        || lines
            .iter()
            .any(|line| line.width() > region.width as usize)
}

/// Cuts a rendered line to `max_width` columns, ending with a muted `…` when
/// the content continues past the pane edge.
fn clip_line(line: Line<'static>, max_width: usize) -> Line<'static> {
    if max_width == 0 || line.width() <= max_width {
        return line;
    }

    let budget = max_width - 1;
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut used = 0;
    for grapheme in line.styled_graphemes(Style::default()) {
        let width = Span::raw(grapheme.symbol).width();
        if used + width > budget {
            break;
        }
        used += width;
        match spans.last_mut() {
            Some(last) if last.style == grapheme.style => {
                last.content.to_mut().push_str(grapheme.symbol)
            }
            _ => spans.push(Span::styled(grapheme.symbol.to_string(), grapheme.style)),
        }
    }
    spans.push(Span::styled("…", Style::new().fg(theme::faint())));
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::{
        diff::extra_style,
        layout::CARD_CHROME_ROWS,
        output::INLINE_PREVIEW_MAX_BYTES,
        test_util::{contents, red_spans},
    };
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    fn view(focus: CaseFocus, active_box: ActiveBox, state: RunState) -> CaseView {
        // A reveal that finished long ago: colours are at rest.
        let now = Instant::now() + std::time::Duration::from_secs(5);
        CaseView {
            number: 1,
            focus,
            active_box,
            state,
            icons: true,
            epoch: now,
            now,
        }
    }

    fn draw(tc: &mut TestCase, view: &CaseView) -> (Buffer, String) {
        let area = Rect::new(0, 0, 80, tc.row_height() as u16);
        let mut buffer = Buffer::empty(area);
        tc.draw_tc(&mut buffer, area, view);
        let title: String = (0..area.width).map(|x| buffer[(x, 0)].symbol()).collect();
        (buffer, title)
    }

    #[test]
    fn the_rail_marks_focus_only() {
        let mut tc = TestCase::new("1", "2");
        tc.set_result(CaseVerdict::WA { ms: 1 }, "0".into());
        tc.collapsed = false;

        let (buffer, _) = draw(
            &mut tc,
            &view(CaseFocus::None, ActiveBox::None, RunState::Idle),
        );
        assert_eq!(buffer[(0, 0)].symbol(), icons::RAIL);
        assert_eq!(
            buffer[(0, 0)].fg,
            theme::border(),
            "in Normal mode every rail is quiet"
        );
        assert_eq!(
            tc.input_box.rect.x, LABEL_START,
            "the boxes keep their place with or without the rail"
        );

        let (buffer, _) = draw(
            &mut tc,
            &view(CaseFocus::Edit, ActiveBox::Input, RunState::Idle),
        );
        assert_eq!(buffer[(0, 0)].symbol(), icons::RAIL);
        assert_eq!(buffer[(0, 0)].fg, theme::accent(), "editing is the accent");

        let (buffer, title) = draw(
            &mut tc,
            &view(CaseFocus::Delete, ActiveBox::None, RunState::Idle),
        );
        assert_eq!(
            buffer[(0, 0)].fg,
            theme::error(),
            "the delete target is red"
        );
        assert!(title.contains("delete?"), "{title}");
        let height = tc.row_height() as u16;
        assert_eq!(
            buffer[(0, height - 2)].symbol(),
            icons::RAIL,
            "an expanded card's rail runs its full height"
        );
        assert_eq!(
            buffer[(0, height - 1)].symbol(),
            " ",
            "but not into the gap below it"
        );
    }

    #[test]
    fn each_verdict_is_one_word_in_its_colour() {
        for (verdict, word, rgb) in [
            (CaseVerdict::AC { ms: 4 }, "accepted", theme::p().success),
            (CaseVerdict::WA { ms: 4 }, "wrong answer", theme::p().error),
            (CaseVerdict::Tle, "time limit", theme::p().warning),
            (CaseVerdict::RE, "runtime error", theme::p().error),
            (CaseVerdict::Ole, "output limit", theme::p().error),
            (CaseVerdict::CE, "compilation error", theme::p().modified),
        ] {
            let mut tc = TestCase::new("1", "2");
            tc.set_result(verdict, "0".into());
            let (buffer, title) = draw(
                &mut tc,
                &view(CaseFocus::None, ActiveBox::None, RunState::Idle),
            );
            let at = title
                .find(word)
                .unwrap_or_else(|| panic!("{word} in {title}"));
            let x = title[..at].chars().count() as u16;
            assert_eq!(buffer[(x, 0)].fg, theme::paint(rgb), "{verdict:?}");
            if verdict.time_ms().is_some() {
                assert!(title.contains("4 ms"), "{title}");
            }
        }
    }

    /// At every width: the number, the icons, the verdict and the facts keep
    /// clear of each other, and the time goes before the verdict does.
    #[test]
    fn nothing_overlaps_in_a_header() {
        use crate::components::ui::GUTTER;
        let row = |tc: &mut TestCase, width: u16, look: &CaseView| {
            let area = Rect::new(0, 0, width, 1);
            let mut buffer = Buffer::empty(area);
            tc.draw_tc(&mut buffer, area, look);
            (0..width)
                .map(|x| buffer[(x, 0)].symbol())
                .collect::<String>()
        };
        let smallest = crate::components::splash::MIN_WIDTH - GUTTER * 2;
        for verdict in [
            CaseVerdict::AC { ms: 123_450 },
            CaseVerdict::WA { ms: 123_450 },
            CaseVerdict::Tle,
            CaseVerdict::Ole,
        ] {
            for number in [1, 100] {
                let mut tc = TestCase::new("1", "2");
                tc.set_result(verdict, "0".into());
                tc.memory_kb = Some(200 * 1024);
                let look = CaseView {
                    number,
                    ..view(CaseFocus::None, ActiveBox::None, RunState::Idle)
                };
                for width in 26..120 {
                    let title = row(&mut tc, width, &look);
                    let words = verdict.label(width < 56);
                    let icons = format!(
                        "{number:02}{} {}  {}  {} ",
                        " ".repeat(usize::from(number < 100)),
                        icons::RUN,
                        icons::EDIT,
                        icons::DELETE
                    );
                    assert!(title.contains(&icons), "{width}: {title}");
                    assert!(title.contains(&format!("  {words} ")), "{width}: {title}");
                    assert!(
                        title
                            .trim_end()
                            .ends_with(if tc.collapsed { " +" } else { " -" }),
                        "{width}: {title}"
                    );
                    if width >= smallest && verdict.time_ms().is_some() {
                        assert!(title.contains("123.45 s"), "{width}: {title}");
                    }

                    // Without icons nothing else moves.
                    let hidden = row(
                        &mut tc,
                        width,
                        &CaseView {
                            icons: false,
                            ..look
                        },
                    );
                    let blank = title
                        .replace(icons::RUN, " ")
                        .replace(icons::EDIT, " ")
                        .replace(icons::DELETE, " ");
                    assert_eq!(hidden, blank);
                    assert!(tc.icon_areas.iter().all(|area| area.is_empty()));
                }
            }
        }
    }

    #[test]
    fn a_fresh_verdict_colours_in() {
        let mut tc = TestCase::new("1", "2");
        tc.set_result(CaseVerdict::WA { ms: 1 }, "0".into());
        tc.collapsed = false;
        let now = Instant::now();
        let fresh = CaseView {
            now,
            epoch: now,
            ..view(CaseFocus::None, ActiveBox::None, RunState::Idle)
        };
        let (buffer, title) = draw(&mut tc, &fresh);
        let at = title.find("wrong answer").unwrap();
        let x = title[..at].chars().count() as u16;
        if motion::enabled() {
            assert_ne!(buffer[(x, 0)].fg, theme::error(), "starts from muted");
        }
        assert!(tc.revealing(now) || !motion::enabled());
        assert!(!tc.revealing(now + motion::REVEAL));
    }

    #[test]
    fn running_and_queued_cases_say_so() {
        let mut tc = TestCase::new("1", "2");
        let (_, title) = draw(
            &mut tc,
            &view(CaseFocus::None, ActiveBox::None, RunState::Running),
        );
        assert!(title.contains("running"), "{title}");
        let (_, title) = draw(
            &mut tc,
            &view(CaseFocus::None, ActiveBox::None, RunState::Queued),
        );
        assert!(title.contains("queued"), "{title}");
        let (_, title) = draw(
            &mut tc,
            &view(CaseFocus::None, ActiveBox::None, RunState::Idle),
        );
        assert!(
            !title.contains("running") && !title.contains("queued"),
            "{title}"
        );
    }

    #[test]
    fn editing_marks_the_active_pane() {
        let mut tc = TestCase::new("1", "2");
        tc.set_result(CaseVerdict::WA { ms: 1 }, "0".into());
        tc.collapsed = false;
        let (buffer, _) = draw(
            &mut tc,
            &view(CaseFocus::Edit, ActiveBox::Input, RunState::Idle),
        );
        // Each label sits inside its box, in the top row, against the
        // right edge of its text.
        let input = tc.input_box.rect;
        let [input_text, expected_text, got_text] = tc.text_regions();
        let label_at = |text: Rect, y: u16, label: &str| (text.right() - label.len() as u16, y);
        let at = label_at(input_text, input.y, "inp");
        assert_eq!(buffer[at].symbol(), "i");
        assert_eq!(
            buffer[at].fg,
            theme::accent(),
            "the active pane's label is the accent"
        );
        let expected = tc.expected_box.rect;
        let at = label_at(expected_text, expected.y, "exp");
        assert_eq!(buffer[at].symbol(), "e");
        assert_eq!(buffer[at].fg, theme::faint());
        let got_row = got_text.right() - 3..got_text.right();
        assert!(
            got_row
                .into_iter()
                .all(|x| buffer[(x, tc.got_box.rect.y)].symbol() == " "),
            "got has no label"
        );
        let frame = FRAME.to_border_set();
        let floor = input.bottom() - 1;
        assert_eq!(
            buffer[(input.x, floor)].fg,
            theme::accent(),
            "the box being edited has an accent border"
        );
        assert_eq!(buffer[(input.x, floor)].symbol(), frame.bottom_left);
        assert_eq!(
            buffer[(input.right() - 1, floor)].symbol(),
            frame.horizontal_bottom,
            "open right"
        );
        assert_eq!(
            buffer[(input.x, input.y)].symbol(),
            frame.vertical_left,
            "open top"
        );
    }

    #[test]
    fn panes_are_labelled_and_divided() {
        let mut tc = TestCase::new("5", "10");
        tc.set_result(CaseVerdict::WA { ms: 9 }, "0".into());
        tc.collapsed = false;
        let (buffer, _) = draw(
            &mut tc,
            &view(CaseFocus::None, ActiveBox::None, RunState::Idle),
        );
        let screen: Vec<String> = (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect()
            })
            .collect();
        let text = screen.join("\n");
        let edge = FRAME.to_border_set().vertical_left;
        for word in [
            "inp".to_string(),
            format!("{edge}  5"),
            "exp".to_string(),
            format!("{edge}  10"),
            " 01 ".to_string(),
        ] {
            assert!(text.contains(&word), "{word} missing:\n{text}");
        }
        // The verdict is centred in the header row.
        let header = &screen[0];
        let at = header.find("wrong answer").expect("verdict");
        let at = header[..at].chars().count() as i32;
        let centre = (header.chars().count() as i32 - "wrong answer".len() as i32) / 2;
        assert!((at - centre).abs() <= 2, "{header}");
        assert!(!text.contains('╭') && !text.contains('╰'), "{text}");
        let (got, expected) = (tc.got_box.rect, tc.expected_box.rect);
        assert_eq!(buffer[(got.x + 1, got.y)].bg, theme::got(), "got is tinted");
        assert_eq!(buffer[(got.x, got.y)].fg, theme::error(), "framed as WA");
        assert_ne!(
            buffer[(got.x, got.y)].bg,
            theme::got(),
            "the frame is not filled"
        );
        assert_ne!(
            buffer[(expected.x + 1, expected.y)].bg,
            theme::got(),
            "only got is filled"
        );
        let [_, _, got_text] = tc.text_regions();
        assert_eq!(buffer[(got_text.x, got_text.y)].symbol(), "0");
        assert_eq!(
            tc.text_regions()[0].x,
            LABEL_START + BOX_EDGE + BOX_PAD_X,
            "text starts inside the box border and its padding"
        );
    }

    #[test]
    fn clip_line_marks_what_does_not_fit() {
        let line = Line::from(vec![
            Span::styled("abcd", extra_style()),
            Span::styled("ef", Style::new()),
        ]);
        let clipped = clip_line(line, 5);
        assert_eq!(clipped.width(), 5);
        assert_eq!(contents(&clipped), vec!["abcd", "…"]);
        assert_eq!(red_spans(&clipped), vec!["abcd"]);

        let fits = clip_line(Line::from("abc"), 3);
        assert_eq!(contents(&fits), vec!["abc"], "no marker when the line fits");
    }

    fn screen_of(terminal: &Terminal<TestBackend>) -> String {
        let buffer = terminal.backend().buffer();
        let area = buffer.area;
        (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn giant_output_is_sized_to_the_capped_pane() {
        // The reproduction from a real run: n=1000 prints 1000 lines of 2000
        // characters. The case must stay small — the pane shows a bounded
        // preview plus a note, not 1000 mostly-empty rows.
        let mut tc = TestCase::new("1", "");
        let line = format!("A{}0", " ".repeat(1998));
        tc.set_result(CaseVerdict::WA { ms: 7 }, vec![line; 1000].join("\n"));

        assert!(tc.got_truncated());
        assert!(tc.got_content.as_ref().unwrap().len() <= INLINE_PREVIEW_MAX_BYTES);
        let rows = tc.got_lines();
        assert!(
            rows < 20,
            "huge output must not inflate the pane: {rows} rows"
        );
        assert_eq!(tc.row_height(), CARD_CHROME_ROWS + 1 + rows);
        assert!(
            tc.got_view(RunState::Idle)
                .last()
                .unwrap()
                .to_string()
                .contains("output truncated")
        );

        let mut terminal = Terminal::new(TestBackend::new(80, 40)).unwrap();
        let area = Rect::new(0, 0, 80, tc.row_height() as u16);
        let look = view(CaseFocus::None, ActiveBox::None, RunState::Idle);
        terminal
            .draw(|frame| tc.draw_tc(frame.buffer_mut(), area, &look))
            .unwrap();

        let screen = screen_of(&terminal);
        if std::env::var("ZCH_DUMP").is_ok() {
            println!("{screen}");
        }
        assert!(screen.contains("output truncated"), "screen:\n{screen}");
    }
}
