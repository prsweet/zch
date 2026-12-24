//! The Got lines: the bounded view on the card, and the full or paged view
//! in the dialog.

use ratatui::{
    style::Style,
    text::{Line, Span},
};

use super::{
    CaseVerdict, RunState, TestCase,
    diff::{diff_fits, highlight_got, highlight_got_full, highlight_got_inner},
    output::{
        Capped, GOT_PAGE_LINES, OUTPUT_TRUNCATED_NOTE, has_stdout, muted, split_stderr,
        truncation_note,
    },
};
use crate::components::theme;

const LARGE_OUTPUT_WARNING: &str = "Output is too large to show fully. Showing a bounded preview.";
pub(crate) const PAGED_OUTPUT_NOTE: &str = "Large output · paged view · diff is computed per page";
const DIFF_SKIPPED_NOTE: &str = "… diff skipped for large output";

fn stderr_rule() -> Line<'static> {
    Line::from(Span::styled("── stderr", Style::new().fg(theme::faint())))
}

impl TestCase {
    pub fn got_is_paged(&self) -> bool {
        self.got_file.is_some()
    }

    pub fn got_line_count(&self) -> usize {
        self.got_file.as_ref().map_or(0, |file| file.line_count)
    }

    pub fn got_version(&self) -> u64 {
        self.got_version
    }

    pub fn got_page_lines(&self, start: usize, count: usize) -> Vec<Line<'static>> {
        let Some(file) = &self.got_file else {
            return Vec::new();
        };
        let Ok(page) = file.read_page(start, count) else {
            return Vec::new();
        };
        let expected = self.exp_content.lines();
        let diff = matches!(self.verdict, CaseVerdict::WA { .. });

        page.into_iter()
            .enumerate()
            .map(|(offset, line)| {
                let index = start + offset;
                let after_stderr = file.stderr_line.is_some_and(|stderr| index > stderr);
                let mut rendered = if file.stderr_line == Some(index) {
                    stderr_rule()
                } else if diff && !after_stderr {
                    let expected = expected.get(index).map(String::as_str).unwrap_or("");
                    highlight_got_inner(expected, &line.text, false)
                        .into_iter()
                        .next()
                        .unwrap_or_default()
                } else if after_stderr {
                    Line::styled(line.text, self.stderr_style())
                } else {
                    Line::styled(line.text, self.stdout_style(file.stderr_line.is_some()))
                };
                if line.truncated {
                    rendered
                        .spans
                        .push(Span::styled("…", Style::new().fg(theme::faint())));
                }
                rendered
            })
            .collect()
    }

    /// Whether the inline preview is shorter than the output that arrived.
    pub fn got_truncated(&self) -> bool {
        self.got_truncated
    }

    /// Got lines for the expand dialog.
    ///
    /// Output that fits the safety budget is shown in full, diff included.
    /// Output past that budget reuses the inline preview and, when there is
    /// stdout to show, a warning. Skipping the inline diff is not a reason
    /// to warn: empty and stderr-only results have nothing to compare.
    pub fn got_dialog_view(&self) -> (Vec<Line<'static>>, Option<&'static str>) {
        if self.got_is_paged() {
            return (
                self.got_page_lines(0, GOT_PAGE_LINES),
                Some(PAGED_OUTPUT_NOTE),
            );
        }
        if self.output_too_large {
            let warning = self
                .got_content
                .as_deref()
                .is_some_and(has_stdout)
                .then_some(LARGE_OUTPUT_WARNING);
            return (self.got_view(RunState::Idle), warning);
        }
        let Some(got) = self.dialog_source() else {
            return (self.got_view(RunState::Idle), None);
        };
        if got.is_empty() {
            return (self.got_view(RunState::Idle), None);
        }
        (self.full_got_lines(got), None)
    }

    /// Raw output for the dialog: the retained full string, or the preview
    /// when that preview already is the whole output.
    fn dialog_source(&self) -> Option<&str> {
        self.dialog_got.as_deref().or(self.got_content.as_deref())
    }

    /// Uncapped Got lines. Called once, when the dialog opens.
    fn full_got_lines(&self, got: &str) -> Vec<Line<'static>> {
        let (stdout, stderr) = split_stderr(got);
        let mut lines = if matches!(self.verdict, CaseVerdict::WA { .. }) && !stdout.is_empty() {
            highlight_got_full(&self.expected_text(), stdout)
        } else {
            let style = self.stdout_style(stderr.is_some());
            let mut lines: Vec<Line<'static>> = stdout
                .lines()
                .map(|line| Line::styled(line.to_string(), style))
                .collect();
            if lines.is_empty() {
                lines.push(Line::default());
            }
            lines
        };
        if let Some(stderr) = stderr {
            lines.push(stderr_rule());
            let style = self.stderr_style();
            lines.extend(
                stderr
                    .lines()
                    .map(|line| Line::styled(line.to_string(), style)),
            );
        }
        lines
    }

    /// Whether this verdict's output explains a failure (RE, CE, TLE, OLE).
    fn reports_error(&self) -> bool {
        matches!(
            self.verdict,
            CaseVerdict::RE | CaseVerdict::CE | CaseVerdict::Tle | CaseVerdict::Ole
        )
    }

    /// stdout is the answer, so it stays in the reading colour, unless an
    /// error verdict has no separate stderr and the text *is* the error.
    fn stdout_style(&self, has_stderr: bool) -> Style {
        if self.reports_error() && !has_stderr {
            Style::new().fg(theme::error())
        } else {
            Style::new()
        }
    }

    /// stderr: the error itself on a failing verdict, debug notes otherwise.
    fn stderr_style(&self) -> Style {
        if self.reports_error() {
            Style::new().fg(theme::error())
        } else {
            Style::new().fg(theme::muted())
        }
    }

    fn wa_diff_active(&self) -> bool {
        if !matches!(self.verdict, CaseVerdict::WA { .. }) || self.got_truncated() {
            return false;
        }
        self.got_content.as_deref().is_some_and(|got| {
            let (stdout, _) = split_stderr(got);
            !stdout.is_empty() && diff_fits(stdout)
        })
    }

    /// The Got pane's rendered lines — the output capped to the pane budget,
    /// ending with a muted note whenever something had to be left out.
    ///
    /// Large WA outputs take the plain preview path: diffing even the capped
    /// preview on every redraw is not worth it, and the user still sees the
    /// first screenful plus a clear truncation note.
    pub(super) fn got_view(&self, state: RunState) -> Vec<Line<'static>> {
        self.got_view_cut(state).0
    }

    /// [`Self::got_view`], and whether the output was capped to fit it.
    pub(super) fn got_view_cut(&self, state: RunState) -> (Vec<Line<'static>>, bool) {
        let Some(got) = &self.got_content else {
            let hint = match state {
                RunState::Running => "running…",
                RunState::Queued => "waiting for its turn",
                RunState::Idle => "not run yet",
            };
            return (
                vec![Line::from(Span::styled(
                    hint,
                    Style::new().fg(theme::faint()),
                ))],
                false,
            );
        };

        if got.is_empty() {
            return (
                vec![Line::from(Span::styled(
                    "no output",
                    Style::new().fg(theme::faint()),
                ))],
                false,
            );
        }

        let (stdout, stderr) = split_stderr(got);
        let stdout = Capped::new(stdout);
        let stderr = stderr.map(Capped::new);
        let diffed = self.wa_diff_active();

        let mut lines = if diffed {
            let expected = self.expected_text();
            highlight_got(&expected, &stdout.text)
        } else {
            // With no stderr section, an error verdict's whole text is the
            // error (a compiler message, the time-limit report).
            let style = self.stdout_style(stderr.is_some());
            let mut lines: Vec<Line<'static>> = stdout
                .text
                .lines()
                .map(|line| Line::styled(line.to_string(), style))
                .collect();
            if lines.is_empty() {
                lines.push(Line::default());
            }
            lines
        };

        if let Some(stderr) = &stderr {
            // stdout is the answer; stderr is commentary, kept visibly apart.
            if stdout.text.is_empty() && lines.len() == 1 && lines[0].width() == 0 {
                lines.clear();
            }
            lines.push(stderr_rule());
            let style = self.stderr_style();
            lines.extend(
                stderr
                    .text
                    .lines()
                    .map(|line| Line::styled(line.to_string(), style)),
            );
        }

        let skipped_diff =
            matches!(self.verdict, CaseVerdict::WA { .. }) && !diffed && !stdout.text.is_empty();
        let capped = self.got_truncated
            || std::iter::once(&stdout)
                .chain(stderr.as_ref())
                .any(|capped| capped.hidden_lines() > 0 || capped.chars_cut);
        if self.got_truncated {
            lines.push(muted(OUTPUT_TRUNCATED_NOTE.to_string()));
        } else if skipped_diff {
            lines.push(muted(DIFF_SKIPPED_NOTE.to_string()));
        } else {
            let mut caps = vec![stdout];
            if let Some(stderr) = stderr {
                caps.push(stderr);
            }
            if let Some(note) = truncation_note(&caps) {
                lines.push(note);
            }
        }
        (lines, capped)
    }
}

#[cfg(test)]
mod tests {
    use super::super::diff::WA_DIFF_MAX_CHARS;
    use super::super::{
        PaneKind,
        output::{
            DIALOG_SAFE_MAX_BYTES, DIALOG_SAFE_MAX_LINES, DIFF_MAX_LINES, INLINE_PREVIEW_MAX_BYTES,
            STDERR_MARKER,
        },
        test_util::red_spans,
    };
    use super::*;

    #[test]
    fn huge_wa_output_is_cut_on_arrival_and_never_diffed() {
        let mut tc = TestCase::new("1", "1");
        let huge = "9".repeat(2_000_000);
        tc.set_result(CaseVerdict::WA { ms: 7 }, huge);

        assert!(tc.got_truncated());
        assert!(tc.got_content.as_ref().unwrap().len() <= INLINE_PREVIEW_MAX_BYTES);
        assert!(tc.pane_text(PaneKind::Got).len() <= INLINE_PREVIEW_MAX_BYTES);
        assert!(
            !tc.wa_diff_active(),
            "huge WA output must bypass the diff path"
        );

        let view = tc.got_view(RunState::Idle);
        assert!(view.len() <= DIFF_MAX_LINES + 2);
        assert!(view.iter().all(|line| red_spans(line).is_empty()));
        assert!(
            view.last()
                .unwrap()
                .to_string()
                .contains("output truncated")
        );

        // Repeated redraws walk only the retained 24 KB preview, never the
        // original 2 MB string.
        for _ in 0..20 {
            assert_eq!(tc.got_view(RunState::Idle).len(), view.len());
        }
    }

    #[test]
    fn wa_previews_over_the_diff_budget_are_plain_not_diffed() {
        let mut tc = TestCase::new("x", "y");
        tc.set_result(
            CaseVerdict::WA { ms: 1 },
            "a".repeat(WA_DIFF_MAX_CHARS + 10),
        );

        assert!(!tc.got_truncated(), "the retention cap was not reached");
        assert!(!tc.wa_diff_active(), "large previews must not be diffed");
        let view = tc.got_view(RunState::Idle);
        assert!(view.iter().all(|line| red_spans(line).is_empty()));
        assert!(view.last().unwrap().to_string().contains("diff skipped"));
    }

    #[test]
    fn safe_large_output_is_retained_for_the_dialog_but_not_the_live_pane() {
        let mut tc = TestCase::new("x", "y");
        let line = "A".repeat(60);
        let output = (0..600)
            .map(|_| line.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(output.len() > INLINE_PREVIEW_MAX_BYTES);
        assert!(output.len() <= DIALOG_SAFE_MAX_BYTES);
        tc.set_result(CaseVerdict::WA { ms: 1 }, output);

        assert!(tc.got_truncated());
        assert!(!tc.output_too_large);
        assert!(tc.got_content.as_ref().unwrap().len() <= INLINE_PREVIEW_MAX_BYTES);
        assert!(
            tc.got_view(RunState::Idle)
                .last()
                .unwrap()
                .to_string()
                .contains("output truncated")
        );

        let (lines, warning) = tc.got_dialog_view();
        assert!(warning.is_none(), "safe output must not warn");
        assert_eq!(lines.len(), 600, "the dialog keeps the full output");
        assert!(
            !red_spans(&lines[0]).is_empty(),
            "the dialog keeps the full WA diff"
        );
    }

    #[test]
    fn output_over_the_line_budget_is_paged_instead_of_dropped() {
        let mut tc = TestCase::new("x", "y");
        let output = (0..=DIALOG_SAFE_MAX_LINES)
            .map(|_| "A")
            .collect::<Vec<_>>()
            .join("\n");
        assert!(output.len() < DIALOG_SAFE_MAX_BYTES);
        tc.set_result(CaseVerdict::WA { ms: 1 }, output);

        assert!(tc.got_truncated());
        assert!(!tc.output_too_large);
        assert!(tc.got_is_paged());
        assert_eq!(tc.got_line_count(), DIALOG_SAFE_MAX_LINES + 1);

        let (lines, warning) = tc.got_dialog_view();
        assert_eq!(warning, Some(PAGED_OUTPUT_NOTE));
        assert_eq!(
            lines.len(),
            GOT_PAGE_LINES,
            "the dialog reads one page at a time"
        );
        assert!(
            !red_spans(&lines[0]).is_empty(),
            "paged WA output still diffs"
        );
    }

    #[test]
    fn one_e7_output_stays_in_memory_with_a_full_dialog_diff() {
        let mut tc = TestCase::new("x", "y");
        let output = "A".repeat(DIALOG_SAFE_MAX_BYTES);
        tc.set_result(CaseVerdict::WA { ms: 1 }, output);

        assert!(!tc.got_is_paged());
        assert!(!tc.output_too_large);
        let (lines, warning) = tc.got_dialog_view();
        assert!(warning.is_none());
        assert_eq!(lines.len(), 1);
        assert!(!red_spans(&lines[0]).is_empty());
    }

    #[test]
    fn empty_or_stderr_only_huge_output_does_not_warn() {
        let mut tc = TestCase::new("x", "y");
        tc.set_result(CaseVerdict::WA { ms: 1 }, String::new());
        assert!(tc.got_dialog_view().1.is_none());

        let mut tc = TestCase::new("x", "y");
        let stderr = format!(
            "{}{}",
            STDERR_MARKER,
            (0..=DIALOG_SAFE_MAX_LINES)
                .map(|_| "e")
                .collect::<Vec<_>>()
                .join("\n")
        );
        tc.set_result(CaseVerdict::WA { ms: 1 }, stderr);
        assert!(tc.got_is_paged());
        assert!(
            tc.got_dialog_view().1 != Some(LARGE_OUTPUT_WARNING),
            "stderr-only output has no stdout to warn about"
        );
    }
}
