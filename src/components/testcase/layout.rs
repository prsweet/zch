//! The card's spacing, and everything measured from it: how tall a case is
//! and where its boxes and hit areas are.

use ratatui::layout::Rect;

use super::{RunState, TestCase, output::pane_lines};
use crate::components::VisualState;

// ---------------------------------------------------------------------------
// Spacing: every layout constant of the card lives in this block.
// ---------------------------------------------------------------------------

/// A collapsed case is its header on the card background and the gap row
/// that keeps it apart from the next case.
const COLLAPSED_HEIGHT: usize = 2;
/// Space between the expected and got boxes.
pub(super) const BOX_GAP: u16 = 1;
/// Padding inside each box, left and right of the text: twice the rows,
/// since a cell is about twice as tall as it is wide.
pub(super) const BOX_PAD_X: u16 = 2;
/// Padding inside each box, above and below the text.
pub(super) const BOX_PAD_Y: u16 = 1;
/// Blank rows between a case's header and its first box.
pub(super) const HEADER_GAP: u16 = 1;

/// The header and the gap under it, the floor and padding of the input box
/// and of the expected/got boxes, and the gap after the card.
pub(super) const CARD_CHROME_ROWS: usize =
    1 + HEADER_GAP as usize + 2 * (1 + 2 * BOX_PAD_Y as usize) + 1;
/// The rail, then a cell, then the case number and the boxes' left edge,
/// each box naming itself in its top row:
///
/// ```text
/// ▎  01           wrong answer            4 ms -
/// ▎
/// ▎ ▐                                     inp
/// ▎ ▐  5
/// ▎ ▐
/// ▎ ▝▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀
/// ```
pub(super) const LABEL_START: u16 = 2;
/// Wide enough for a three-digit case number.
pub(super) const LABEL_COLUMN: u16 = 2;
/// Between the case number and the verdict.
pub(super) const COLUMN_GAP: u16 = 2;
/// Room right of the boxes, matching the room left of them.
pub(super) const CARD_PAD_RIGHT: u16 = LABEL_START;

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
        CARD_CHROME_ROWS + self.input_lines() + self.output_rows()
    }

    /// While editing, the active case may not grow taller than the list
    /// viewport. Pane heights are split from the content itself, never from
    /// which pane has focus, so pressing Tab does not make Input shrink.
    /// Both panes scroll internally when they need more rows.
    pub fn fit_to_height(&mut self, viewport: usize) {
        let budget = viewport.saturating_sub(CARD_CHROME_ROWS).max(1);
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

    /// The case grows to fit its content: title row + input pane + (expected|got) pane.
    /// Collapsed cases keep one blank row below the title so stacked collapsed
    /// cases do not touch.
    pub fn row_height(&self) -> usize {
        if self.collapsed {
            COLLAPSED_HEIGHT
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
    }

    pub(super) fn output_rows(&self) -> usize {
        self.expected_lines().max(self.got_lines())
    }

    /// Where each pane's text was drawn last frame (input, expected, got),
    /// without the labels: what a mouse selection in that pane may cover.
    pub fn text_regions(&self) -> [Rect; 3] {
        // Right of the left edge, above the floor, inside the padding.
        let inner = |rect: Rect| {
            if rect.width <= 1 + BOX_PAD_X * 2 || rect.height <= 1 + BOX_PAD_Y * 2 {
                return Rect::default();
            }
            Rect {
                x: rect.x + 1 + BOX_PAD_X,
                y: rect.y + BOX_PAD_Y,
                width: rect.width - 1 - BOX_PAD_X * 2,
                height: rect.height - 1 - BOX_PAD_Y * 2,
            }
        };
        [
            inner(self.input_box.rect),
            inner(self.expected_box.rect),
            inner(self.got_box.rect),
        ]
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
