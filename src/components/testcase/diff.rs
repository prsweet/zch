//! Wrong-answer highlighting: the program's output with the characters that
//! differ from the expected answer marked.

use ratatui::{
    style::Style,
    text::{Line, Span},
};

use super::output::{Capped, STDERR_MARKER};
use crate::components::theme;

/// A WA diff is only useful on a screenful. Larger previews are shown plain.
pub(super) const WA_DIFF_MAX_CHARS: usize = 8_000;

/// The WA diff path is bounded independently of the retention cap: once the
/// preview is larger than a screenful, plain rendering is both faster and
/// easier to read.
pub(super) fn diff_fits(text: &str) -> bool {
    text.chars().take(WA_DIFF_MAX_CHARS + 1).count() <= WA_DIFF_MAX_CHARS
}

/// Characters that differ from the expected answer: red on a dark red wash,
/// so the mismatch is visible even where the glyph is a space.
pub(super) fn extra_style() -> Style {
    Style::new().fg(theme::error()).bg(theme::diff())
}

/// The Got pane on WA: the program's output, exactly as printed. Each line is
/// compared with the expected line at the same index; within a line, a
/// character is painted red when it differs at that position. Missing
/// characters are never invented.
pub(super) fn highlight_got(expected: &str, got: &str) -> Vec<Line<'static>> {
    highlight_got_inner(expected, got, true)
}

/// The dialog variant: no pane cap, so a safe output keeps its complete diff.
pub(super) fn highlight_got_full(expected: &str, got: &str) -> Vec<Line<'static>> {
    highlight_got_inner(expected, got, false)
}

pub(super) fn highlight_got_inner(expected: &str, got: &str, capped: bool) -> Vec<Line<'static>> {
    let got = got.split(STDERR_MARKER).next().unwrap_or(got);
    let expected = if capped {
        Capped::new(expected).text
    } else {
        expected.to_string()
    };
    let got = if capped {
        Capped::new(got).text
    } else {
        got.to_string()
    };

    let expected_lines: Vec<&str> = expected.lines().collect();
    let got_lines: Vec<&str> = got.lines().collect();

    let mut lines = Vec::with_capacity(got_lines.len().max(1));
    for (index, got_line) in got_lines.iter().enumerate() {
        lines.push(match expected_lines.get(index) {
            Some(expected_line) => line_from_runs(line_runs(expected_line, got_line)),
            None => {
                let text = got_line.trim_end();
                if text.is_empty() {
                    Line::default()
                } else {
                    line_from_runs(vec![(true, text.to_string())])
                }
            }
        });
    }
    if lines.is_empty() {
        lines.push(Line::default());
    }
    lines
}

fn line_runs(expected: &str, got: &str) -> Vec<(bool, String)> {
    let expected: Vec<char> = expected.trim_end().chars().collect();
    let got: Vec<char> = got.trim_end().chars().collect();
    let mut matched = vec![false; got.len()];

    // Align characters within the already-aligned line. This prevents one
    // insertion from painting the entire suffix red, while the size guard
    // keeps pathological single lines out of an O(n*m) diff.
    if expected.len().saturating_mul(got.len()) <= 40_000 {
        let mut dp = vec![vec![0usize; got.len() + 1]; expected.len() + 1];
        for i in (0..expected.len()).rev() {
            for j in (0..got.len()).rev() {
                dp[i][j] = if expected[i] == got[j] {
                    dp[i + 1][j + 1] + 1
                } else {
                    dp[i + 1][j].max(dp[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < expected.len() && j < got.len() {
            if expected[i] == got[j] {
                matched[j] = true;
                i += 1;
                j += 1;
            } else if dp[i + 1][j] >= dp[i][j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    } else {
        for (index, ch) in got.iter().enumerate() {
            matched[index] = expected.get(index) == Some(ch);
        }
    }

    let mut runs: Vec<(bool, String)> = Vec::new();
    for (index, ch) in got.into_iter().enumerate() {
        let red = !matched[index];
        match runs.last_mut() {
            Some((last_red, text)) if *last_red == red => text.push(ch),
            _ => runs.push((red, String::from(ch))),
        }
    }
    runs
}

fn line_from_runs(runs: Vec<(bool, String)>) -> Line<'static> {
    let spans: Vec<Span<'static>> = runs
        .into_iter()
        .map(|(red, text)| Span::styled(text, if red { extra_style() } else { Style::new() }))
        .collect();
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::super::test_util::{contents, red_spans};
    use super::*;

    #[test]
    fn diff_marks_got_chars_out_of_place() {
        let got = highlight_got("3 4 5", "3 9 7");
        assert_eq!(got.len(), 1);
        assert_eq!(contents(&got[0]), vec!["3 ", "9", " ", "7"]);
        assert_eq!(red_spans(&got[0]), vec!["9", "7"]);
        for span in &got[0].spans {
            let differs = span.style.fg == Some(theme::error());
            assert_eq!(
                span.style.bg,
                differs.then(theme::diff),
                "only differing characters get the dark red wash: {span:?}"
            );
        }
    }

    #[test]
    fn diff_marks_the_shifted_tail_after_a_missing_newline() {
        // With the line break missing, every following character sits one
        // place off — so all of it is marked.
        let got = highlight_got(
            "hi there\nthis is kushal goyal",
            "hi therethis is kushal goyal",
        );
        assert_eq!(got.len(), 1);
        assert_eq!(contents(&got[0]), vec!["hi there", "this is kushal goyal"]);
        assert_eq!(red_spans(&got[0]), vec!["this is kushal goyal"]);
    }

    #[test]
    fn diff_never_invents_missing_characters() {
        // expected "lskdjf" vs got "lkej": l, k, and j can be aligned; the
        // missing s/d/f never appear in the pane, and e stays red.
        let got = highlight_got("lskdjf", "lkej");
        assert_eq!(got.len(), 1);
        assert_eq!(contents(&got[0]), vec!["lk", "e", "j"]);
        assert_eq!(red_spans(&got[0]), vec!["e"]);

        // expected "lskjf" vs got "lkej": the trailing j lands correctly, so
        // only e is red.
        let got = highlight_got("lskjf", "lkej");
        assert_eq!(contents(&got[0]), vec!["lk", "e", "j"]);
        assert_eq!(red_spans(&got[0]), vec!["e"]);
    }

    #[test]
    fn diff_is_positional_across_lines() {
        let got = highlight_got("a\nb\nc", "a\nx\nb\nc");
        assert_eq!(got.len(), 4);
        assert!(red_spans(&got[0]).is_empty());
        assert_eq!(red_spans(&got[1]), vec!["x"]);
        assert_eq!(red_spans(&got[2]), vec!["b"]);
        assert_eq!(red_spans(&got[3]), vec!["c"]);

        let got = highlight_got("a\nb\nc", "a\nc");
        assert_eq!(got.len(), 2);
        assert!(red_spans(&got[0]).is_empty());
        assert_eq!(red_spans(&got[1]), vec!["c"]);
    }

    #[test]
    fn diff_does_not_shift_identical_lines() {
        let got = highlight_got("abc\n144\ntail", "abcdef\n144\ntail");
        assert_eq!(got.len(), 3);
        assert_eq!(red_spans(&got[0]), vec!["def"]);
        assert!(
            red_spans(&got[1]).is_empty(),
            "the identical 144 line stays plain"
        );
        assert!(red_spans(&got[2]).is_empty());
    }

    #[test]
    fn diff_matches_characters_within_each_line() {
        let got = highlight_got("1\n2\n0\n3", "0 1\n2 1\n1 0\n5 3");
        assert_eq!(contents(&got[0]), vec!["0 ", "1"]);
        assert_eq!(red_spans(&got[0]), vec!["0 "]);
        assert_eq!(contents(&got[1]), vec!["2", " 1"]);
        assert_eq!(red_spans(&got[1]), vec![" 1"]);
        assert_eq!(contents(&got[2]), vec!["1 ", "0"]);
        assert_eq!(red_spans(&got[2]), vec!["1 "]);
        assert_eq!(contents(&got[3]), vec!["5 ", "3"]);
        assert_eq!(red_spans(&got[3]), vec!["5 "]);
    }

    #[test]
    fn diff_ignores_trailing_whitespace() {
        let got = highlight_got("3  \n4", "3\n4");
        assert!(got.iter().all(|line| red_spans(line).is_empty()));
    }
}
