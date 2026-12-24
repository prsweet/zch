//! The card's spacing, and everything measured from it: how tall a case is
//! and where its boxes and hit areas are.

use ratatui::layout::Rect;

use super::{RunState, TestCase, output::pane_lines};
use crate::components::{VisualState, density};

// ---------------------------------------------------------------------------
// Spacing: every layout constant of the card lives in this block.
// ---------------------------------------------------------------------------

/// The part of the card's spacing that depends on the density setting.
/// [`spacing`] is the one in use.
///
/// Normal, each box naming itself in its top padding row:
///
/// ```text
/// ▎  01           wrong answer            4 ms -
/// ▎
/// ▎ ▐                                     inp
/// ▎ ▐  5
/// ▎ ▐
/// ▎ ▝▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀
/// ```
///
/// Compact, with no padding rows, so the names move onto the floors:
///
/// ```text
/// ▎  01            wrong answer             4 ms -
/// ▎ ▐ 5
/// ▎ ▝▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀ inp
/// ```
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Spacing {
    /// Blank rows between a case's header and its first box.
    pub(super) header_gap: u16,
    /// Padding inside each box, left and right of the text.
    pub(super) box_pad_x: u16,
    /// Padding inside each box, above and below the text. At 0 there is no
    /// row to spare for the box's name, which then goes on the floor.
    pub(super) box_pad_y: u16,
    /// Room right of the boxes, inside the list's own gutter.
    pub(super) card_pad_right: u16,
    /// Blank rows between an open case and the next one.
    pub(super) open_gap: u16,
    /// Blank rows between a collapsed case and the next one.
    pub(super) collapsed_gap: u16,
}

const NORMAL: Spacing = Spacing {
    header_gap: 1,
    // Twice the rows, since a cell is about twice as tall as it is wide.
    box_pad_x: 2,
    box_pad_y: 1,
    // Matches the room left of the boxes.
    card_pad_right: LABEL_START,
    open_gap: 1,
    collapsed_gap: 1,
};

const COMPACT: Spacing = Spacing {
    header_gap: 0,
    box_pad_x: 1,
    box_pad_y: 0,
    // The boxes end where the header's text does.
    card_pad_right: 0,
    // Open cases stay apart: with everything else gone, this gap is what
    // says where one ends.
    open_gap: 1,
    collapsed_gap: 0,
};

/// The spacing the card is laid out with now.
pub(super) fn spacing() -> &'static Spacing {
    density::pick(&NORMAL, &COMPACT)
}

/// A case's header row.
pub(super) const HEADER_ROWS: u16 = 1;
/// The left edge of a box, and its floor: one cell each.
pub(super) const BOX_EDGE: u16 = 1;
/// Space between the expected and got boxes.
pub(super) const BOX_GAP: u16 = 1;
/// The rail, then a cell, then the case number and the boxes' left edge.
pub(super) const LABEL_START: u16 = 2;
/// Wide enough for a three-digit case number.
pub(super) const LABEL_COLUMN: u16 = 2;
/// Between the case number and the verdict.
pub(super) const COLUMN_GAP: u16 = 2;

impl Spacing {
    /// The rows a box takes around its text: padding and the floor.
    pub(super) const fn box_frame_rows(&self) -> u16 {
        self.box_pad_y * 2 + BOX_EDGE
    }

    /// Every row of an open card that is not text: the header and the gap
    /// under it, the frames of the input box and of the expected/got boxes,
    /// and the gap after the card.
    pub(super) const fn card_chrome_rows(&self) -> usize {
        (HEADER_ROWS + self.header_gap + 2 * self.box_frame_rows() + self.open_gap) as usize
    }
}

// ---------------------------------------------------------------------------

impl TestCase {
    /// Pane heights follow `pane_lines`/`got_view` — the very lines that get
    /// drawn — so a case can never grow past what its panes can show.
    fn input_lines_uncapped(&self) -> usize {
        pane_lines(&self.input_text()).len().max(1)
    }

    fn expected_lines_uncapped(&self) -> usize {
        pane_lines(&self.expected_text()).len().max(1)
    }

    fn got_lines_uncapped(&self) -> usize {
        self.got_view(RunState::Idle).len().max(1)
    }

    pub(super) fn input_lines(&self) -> usize {
        self.input_lines_uncapped()
            .min(self.input_cap.unwrap_or(usize::MAX))
    }

    fn expected_lines(&self) -> usize {
        self.expected_lines_uncapped()
            .min(self.output_cap.unwrap_or(usize::MAX))
    }

    pub(super) fn got_lines(&self) -> usize {
        self.got_lines_uncapped()
            .min(self.output_cap.unwrap_or(usize::MAX))
    }

    fn output_rows_uncapped(&self) -> usize {
        self.expected_lines_uncapped()
            .max(self.got_lines_uncapped())
    }

    /// Header, the input label and lines, a gap, the expected/got labels and
    /// lines, and a gap after the card.
    fn full_height(&self) -> usize {
        spacing().card_chrome_rows() + self.input_lines() + self.output_rows()
    }

    /// While editing, the active case may not grow taller than the list
    /// viewport. Pane heights are split from the content itself, never from
    /// which pane has focus, so pressing Tab does not make Input shrink.
    /// Both panes scroll internally when they need more rows.
    pub fn fit_to_height(&mut self, viewport: usize) {
        let budget = viewport.saturating_sub(spacing().card_chrome_rows()).max(1);
        let input_want = self.input_lines_uncapped();
        let output_want = self.output_rows_uncapped();
        let wanted = input_want.saturating_add(output_want);

        let (input, output) = if wanted <= budget {
            (input_want, output_want)
        } else {
            let input = input_want
                .saturating_mul(budget)
                .checked_div(wanted)
                .unwrap_or(0)
                .clamp(1, budget.saturating_sub(1).max(1));
            (input, budget.saturating_sub(input).max(1))
        };

        self.input_cap = Some(input);
        self.output_cap = Some(output);
    }

    pub fn clear_height_caps(&mut self) {
        self.input_cap = None;
        self.output_cap = None;
    }

    /// Blank rows below this case, part of its height.
    pub(super) fn gap_below(&self) -> u16 {
        if self.collapsed {
            spacing().collapsed_gap
        } else {
            spacing().open_gap
        }
    }

    /// The case grows to fit its content: title row + input pane + (expected|got) pane.
    /// A collapsed case is its header and the gap below it.
    pub fn row_height(&self) -> usize {
        if self.collapsed {
            (HEADER_ROWS + self.gap_below()) as usize
        } else {
            self.full_height()
        }
    }

    pub fn clear_hit_areas(&mut self) {
        self.area.rect = Rect::default();
        self.collapse_toggle_area.rect = Rect::default();
        self.input_box.rect = Rect::default();
        self.expected_box.rect = Rect::default();
        self.got_box.rect = Rect::default();
        self.text_areas = [Rect::default(); 3];
    }

    pub(super) fn output_rows(&self) -> usize {
        self.expected_lines().max(self.got_lines())
    }

    /// Where each pane's text was drawn last frame (input, expected, got),
    /// without the labels: what a mouse selection in that pane may cover.
    pub fn text_regions(&self) -> [Rect; 3] {
        self.text_areas
    }

    /// Places the hit areas where this case's rows landed on screen and clips
    /// the ones scrolled out of view, after `tc_list` blitted a partial case.
    pub fn relocate_hit_areas(&mut self, dx: i32, dy: i32, visible: Rect) {
        let relocate = |state: &mut VisualState| {
            state.rect = offset_rect(state.rect, dx, dy).intersection(visible);
        };
        relocate(&mut self.area);
        relocate(&mut self.collapse_toggle_area);
        relocate(&mut self.input_box);
        relocate(&mut self.expected_box);
        relocate(&mut self.got_box);
        for text in &mut self.text_areas {
            *text = offset_rect(*text, dx, dy).intersection(visible);
        }
    }
}

/// The text inside a whole box: right of its left edge, above its floor,
/// within the padding.
pub(super) fn text_area(rect: Rect) -> Rect {
    let spacing = spacing();
    let (pad_x, pad_y) = (spacing.box_pad_x, spacing.box_pad_y);
    if rect.width <= BOX_EDGE + pad_x * 2 || rect.height <= BOX_EDGE + pad_y * 2 {
        return Rect::default();
    }
    Rect {
        x: rect.x + BOX_EDGE + pad_x,
        y: rect.y + pad_y,
        width: rect.width - BOX_EDGE - pad_x * 2,
        height: rect.height - BOX_EDGE - pad_y * 2,
    }
}

fn offset_rect(rect: Rect, dx: i32, dy: i32) -> Rect {
    let x = rect.x as i32 + dx;
    let y = rect.y as i32 + dy;
    if x < 0 || y < 0 {
        return Rect::default();
    }
    Rect {
        x: x as u16,
        y: y as u16,
        ..rect
    }
}

#[cfg(test)]
mod tests {
    use super::super::CaseVerdict;
    use super::*;

    #[test]
    fn height_tracks_content_and_collapse() {
        let mut tc = TestCase::new("1 2", "3");
        // Header and a blank row, an input line padded above and below
        // and its floor, the same for an output line, a gap.
        assert_eq!(tc.row_height(), 11);

        tc.inp_content.insert_str("\n4 5");
        assert_eq!(tc.row_height(), 12);

        tc.set_result(CaseVerdict::WA { ms: 1 }, "0\n1\n2".into());
        assert_eq!(tc.row_height(), 14);

        // An accepted case folds to its header and the gap below it.
        tc.set_result(CaseVerdict::AC { ms: 1 }, "3".into());
        assert!(tc.collapsed);
        assert_eq!(tc.row_height(), 2);
    }

    #[test]
    fn compact_cards_are_shorter_and_collapsed_ones_stack() {
        density::set_compact(true);
        // Header, a line and a floor for each row of boxes, a gap.
        let mut tc = TestCase::new("1 2", "3");
        assert_eq!(tc.row_height(), 6);
        tc.set_result(CaseVerdict::AC { ms: 1 }, "3".into());
        assert_eq!(tc.row_height(), 1, "nothing between collapsed cases");

        // A case capped to the viewport fills it, no more and no less.
        let mut tall = TestCase::new(&"1\n".repeat(50), &"2\n".repeat(50));
        tall.fit_to_height(14);
        assert_eq!(tall.row_height(), 14);
    }

    #[test]
    fn editing_caps_a_tall_case_to_the_viewport() {
        let input = (0..100)
            .map(|i| format!("line-{i:03}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut tc = TestCase::new(&input, "ok");
        let full = tc.row_height();
        assert!(full > 14);

        tc.fit_to_height(14);
        assert!(
            tc.row_height() <= 14,
            "the active case must fit the list viewport"
        );
        tc.clear_height_caps();
        assert_eq!(tc.row_height(), full);
    }

    #[test]
    fn a_single_enter_grows_the_input_pane() {
        let mut tc = TestCase::new("1", "");
        let before = tc.row_height();
        tc.inp_content.insert_newline();
        assert_eq!(
            tc.row_height(),
            before + 1,
            "the empty line under the cursor must count"
        );
    }
}
