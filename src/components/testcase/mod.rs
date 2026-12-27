//! One test case: its input, expected answer and result, and its card.
//!
//! `TestCase` is the state; the files here split what is done with it:
//!
//! | module   | owns                                                       |
//! |----------|------------------------------------------------------------|
//! | `output` | raw program output: size limits, stderr, spilling, paging  |
//! | `got`    | the Got lines shown on the card and in the dialog          |
//! | `diff`   | marking a wrong answer against the expected one            |
//! | `layout` | every spacing constant, card heights, where boxes land     |
//! | `draw`   | painting the card                                          |

use std::time::Instant;

use ratatui::{
    crossterm::event::{MouseButton, MouseEvent, MouseEventKind},
    layout::{Position, Rect},
};
use ratatui_textarea::TextArea;

use crate::components::{VisualState, motion, theme, ui};

mod diff;
mod draw;
mod got;
mod layout;
mod output;
#[cfg(test)]
mod test_util;

pub(crate) use got::PAGED_OUTPUT_NOTE;
pub(crate) use output::{GOT_PAGE_LINES, STDERR_MARKER};

use output::{
    DIALOG_SAFE_MAX_BYTES, DIALOG_SAFE_MAX_LINES, GotFile, INLINE_PREVIEW_MAX_BYTES,
    retain_output_preview,
};

/// Where a case stands in the current run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Idle,
    Queued,
    Running,
}

/// Everything a case needs to know to draw itself this frame.
pub struct CaseView {
    pub number: usize,
    pub focus: CaseFocus,
    pub active_box: ActiveBox,
    pub state: RunState,
    /// Whether the case shows its icons. Their cells stay free either way.
    pub icons: bool,
    pub epoch: Instant,
    pub now: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveBox {
    Input,
    Expected,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneKind {
    Input,
    Expected,
    Got,
}

/// How a case is focused right now: being edited, being picked for deletion,
/// or not focused at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseFocus {
    None,
    Edit,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseVerdict {
    Pending,
    AC {
        ms: u128,
    },
    WA {
        ms: u128,
    },
    Tle,
    RE,
    /// Output limit exceeded.
    Ole,
    CE,
}

impl CaseVerdict {
    pub fn rgb(&self) -> theme::Rgb {
        match self {
            CaseVerdict::Pending => theme::p().muted,
            CaseVerdict::AC { .. } => theme::p().success,
            CaseVerdict::WA { .. } | CaseVerdict::RE | CaseVerdict::Ole => theme::p().error,
            CaseVerdict::Tle => theme::p().warning,
            CaseVerdict::CE => theme::p().modified,
        }
    }

    /// The one word for this verdict, used on the card, in the status line
    /// and in the run summary alike. `compact` is for narrow cards.
    pub fn label(&self, compact: bool) -> &'static str {
        match (self, compact) {
            (CaseVerdict::Pending, _) => "",
            (CaseVerdict::AC { .. }, false) => "accepted",
            (CaseVerdict::AC { .. }, true) => "ac",
            (CaseVerdict::WA { .. }, false) => "wrong answer",
            (CaseVerdict::WA { .. }, true) => "wa",
            (CaseVerdict::Tle, false) => "time limit exceeded",
            (CaseVerdict::Tle, true) => "tle",
            (CaseVerdict::RE, false) => "runtime error",
            (CaseVerdict::RE, true) => "re",
            (CaseVerdict::Ole, false) => "output limit exceeded",
            (CaseVerdict::Ole, true) => "ole",
            (CaseVerdict::CE, false) => "compilation error",
            (CaseVerdict::CE, true) => "ce",
        }
    }

    pub fn time_ms(&self) -> Option<u128> {
        match self {
            CaseVerdict::AC { ms } | CaseVerdict::WA { ms } => Some(*ms),
            _ => None,
        }
    }

    pub fn is_ac(&self) -> bool {
        matches!(self, CaseVerdict::AC { .. })
    }

    pub fn is_failed(&self) -> bool {
        matches!(
            self,
            CaseVerdict::WA { .. }
                | CaseVerdict::Tle
                | CaseVerdict::RE
                | CaseVerdict::Ole
                | CaseVerdict::CE
        )
    }
}

pub struct TestCase {
    pub inp_content: TextArea<'static>,
    pub exp_content: TextArea<'static>,
    /// Inline preview only. The redraw loop never sees more than this.
    pub got_content: Option<String>,
    /// Full raw output, kept only when it fits the dialog safety budget.
    /// Absent when the output was small enough to live in `got_content`, and
    /// absent when it was too large to keep at all. Draw never reads it.
    dialog_got: Option<String>,
    /// The inline preview is shorter than the output that arrived.
    got_truncated: bool,
    /// The raw output exceeded the dialog safety budget and could not be
    /// spilled to disk, so only the preview remains.
    output_too_large: bool,
    /// Raw output on disk for the paged dialog. Dropping this removes the file.
    got_file: Option<GotFile>,
    /// Bumped whenever the result changes, so an open paged dialog reloads.
    got_version: u64,
    pub input_box: VisualState,
    pub expected_box: VisualState,
    pub got_box: VisualState,
    /// The text inside each box (input, expected, got), as drawn last frame.
    text_areas: [Rect; 3],
    pub collapse_toggle_area: VisualState,
    /// The icons after the number, in the order of `CaseAction::ALL`.
    pub icon_areas: [Rect; 3],
    pub area: VisualState,
    pub verdict: CaseVerdict,
    /// Peak memory of the last run, when the platform reports it.
    pub memory_kb: Option<u64>,
    /// When the current verdict arrived, for its colour-in.
    revealed_at: Option<Instant>,
    pub collapsed: bool,
    input_cap: Option<usize>,
    output_cap: Option<usize>,
    /// Which boxes (input, expected, got) could not show all of their
    /// content last frame: only those open whole on a double-click.
    clipped: [bool; 3],
}

impl TestCase {
    pub fn new(input_str: &str, expected_str: &str) -> Self {
        let mut inp_content = TextArea::default();
        inp_content.insert_str(input_str);

        let mut exp_content = TextArea::default();
        exp_content.insert_str(expected_str);

        Self {
            inp_content,
            exp_content,
            got_content: None,
            dialog_got: None,
            got_truncated: false,
            output_too_large: false,
            got_file: None,
            got_version: 0,
            got_box: VisualState::new(),
            expected_box: VisualState::new(),
            input_box: VisualState::new(),
            text_areas: [Rect::default(); 3],
            collapse_toggle_area: VisualState::new(),
            icon_areas: [Rect::default(); 3],
            area: VisualState::new(),
            verdict: CaseVerdict::Pending,
            memory_kb: None,
            revealed_at: None,
            collapsed: false,
            input_cap: None,
            output_cap: None,
            clipped: [false; 3],
        }
    }

    fn input_text(&self) -> String {
        self.inp_content.lines().join("\n")
    }

    fn expected_text(&self) -> String {
        self.exp_content.lines().join("\n")
    }

    pub fn pane_text(&self, pane: PaneKind) -> String {
        match pane {
            PaneKind::Input => self.input_text(),
            PaneKind::Expected => self.expected_text(),
            PaneKind::Got => self.got_content.clone().unwrap_or_default(),
        }
    }

    pub fn reset_result(&mut self) {
        self.got_content = None;
        self.dialog_got = None;
        self.got_truncated = false;
        self.output_too_large = false;
        self.got_file = None;
        self.got_version = self.got_version.wrapping_add(1);
        self.verdict = CaseVerdict::Pending;
        self.memory_kb = None;
        self.revealed_at = None;
    }

    pub fn set_result(&mut self, verdict: CaseVerdict, got: String) {
        // Keep up to 1e7 bytes in memory for the full dialog diff. Anything
        // larger (or too many lines) is spilled so the live case never owns it.
        let raw_len = got.len();
        let line_count = got.lines().count();
        let expected = self.exp_content.lines();
        let expected_bytes: usize = expected.iter().map(|line| line.len() + 1).sum();
        let paged = raw_len > DIALOG_SAFE_MAX_BYTES
            || line_count > DIALOG_SAFE_MAX_LINES
            || expected_bytes > DIALOG_SAFE_MAX_BYTES
            || expected.len() > DIALOG_SAFE_MAX_LINES;
        let preview_cut = raw_len > INLINE_PREVIEW_MAX_BYTES;
        let (dialog_got, got_file, output_too_large) = if paged {
            match GotFile::spill(&got) {
                Ok(file) => (None, Some(file), false),
                Err(_) => (None, None, true),
            }
        } else if preview_cut {
            (Some(got.clone()), None, false)
        } else {
            (None, None, false)
        };
        let (preview, got_truncated) = retain_output_preview(got);
        self.got_content = Some(preview);
        self.dialog_got = dialog_got;
        self.got_file = got_file;
        self.got_truncated = got_truncated;
        self.output_too_large = output_too_large;
        self.got_version = self.got_version.wrapping_add(1);
        self.verdict = verdict;
        self.revealed_at = Some(Instant::now());
        self.collapsed = verdict.is_ac();
    }

    /// Whether the verdict is still colouring in.
    pub fn revealing(&self, now: Instant) -> bool {
        self.revealed_at
            .is_some_and(|at| motion::active(at, motion::REVEAL, now))
    }

    /// Whether `pane` was drawn cut last frame.
    pub fn pane_clipped(&self, pane: PaneKind) -> bool {
        let index = match pane {
            PaneKind::Input => 0,
            PaneKind::Expected => 1,
            PaneKind::Got => 2,
        };
        self.clipped[index]
    }

    pub fn handle_mouse(&mut self, mouse: &MouseEvent) -> bool {
        // The blank cell before an icon does nothing: a click there missed it.
        let position = Position::new(mouse.column, mouse.row);
        let mut icons = self.icon_areas.iter().filter(|area| !area.is_empty());
        if icons.any(|area| ui::icon_bar(*area).contains(position)) {
            return false;
        }
        if let MouseEventKind::Down(MouseButton::Left) = mouse.kind
            && self.collapse_toggle_area.check_hover(mouse)
        {
            self.collapsed = !self.collapsed;
            return true;
        }

        self.area.check_hover(mouse)
    }
}
