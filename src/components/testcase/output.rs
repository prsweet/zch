//! Raw program output: how much of it is kept, where stderr starts, and the
//! temp file that holds what is too large for memory.

use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use ratatui::{
    style::Style,
    text::{Line, Span},
};

use crate::components::theme;

pub(super) const DIFF_MAX_LINES: usize = 300;
const DIFF_MAX_CHARS: usize = 24_000;
/// Inline preview kept in the live UI state. Anything larger is cut as soon
/// as the result arrives, before the redraw loop can store or diff it.
pub(super) const INLINE_PREVIEW_MAX_BYTES: usize = 24_000;
/// Full output is retained in memory for the dialog up to this budget.
/// Larger outputs are spilled to a temp file and read page by page.
pub(super) const DIALOG_SAFE_MAX_BYTES: usize = 10_000_000;
/// A huge number of short lines is just as bad as a huge byte count.
pub(super) const DIALOG_SAFE_MAX_LINES: usize = 20_000;
pub(super) const OUTPUT_TRUNCATED_NOTE: &str = "… output truncated";

/// Separates a case's stdout from the stderr that `helper` appends to it.
pub(crate) const STDERR_MARKER: &str = "\n── stderr ──\n";

static NEXT_GOT_FILE: AtomicU64 = AtomicU64::new(0);

/// Lines the paged Got dialog reads at a time.
pub(crate) const GOT_PAGE_LINES: usize = 512;
/// One checkpoint every N lines, so a page can seek near its start without
/// keeping an offset for every line.
const GOT_INDEX_STRIDE: usize = 1024;
/// A single line wider than this is shown as a prefix; the rest stays on disk.
const GOT_PAGE_LINE_MAX_BYTES: usize = 8_000;

pub(super) struct PageLine {
    pub(super) text: String,
    pub(super) truncated: bool,
}

/// Raw Got output spilled to a temp file when it is too large for the
/// in-memory dialog budget. Only the visible page is ever read.
pub(super) struct GotFile {
    path: PathBuf,
    line_starts: Vec<u64>,
    pub(super) line_count: usize,
    pub(super) stderr_line: Option<usize>,
}

impl GotFile {
    pub(super) fn spill(got: &str) -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "zch-got-{}-{}.txt",
            std::process::id(),
            NEXT_GOT_FILE.fetch_add(1, Ordering::Relaxed)
        ));
        let file = File::create(&path)?;
        let mut writer = BufWriter::new(file);
        if let Err(error) = writer
            .write_all(got.as_bytes())
            .and_then(|_| writer.flush())
        {
            let _ = fs::remove_file(&path);
            return Err(error);
        }

        let mut line_starts = vec![0];
        let mut line = 0;
        for (index, byte) in got.bytes().enumerate() {
            if byte == b'\n' {
                line += 1;
                if line % GOT_INDEX_STRIDE == 0 {
                    line_starts.push((index + 1) as u64);
                }
            }
        }
        let line_count = if got.is_empty() {
            0
        } else {
            line + usize::from(!got.ends_with('\n'))
        };
        let stderr_line = got.find(STDERR_MARKER).map(|position| {
            got[..position]
                .bytes()
                .filter(|&byte| byte == b'\n')
                .count()
                + 1
        });

        Ok(Self {
            path,
            line_starts,
            line_count,
            stderr_line,
        })
    }

    pub(super) fn read_page(&self, start: usize, count: usize) -> io::Result<Vec<PageLine>> {
        if start >= self.line_count || count == 0 {
            return Ok(Vec::new());
        }
        let checkpoint = start / GOT_INDEX_STRIDE;
        let offset = self.line_starts.get(checkpoint).copied().unwrap_or(0);
        let mut reader = BufReader::new(File::open(&self.path)?);
        reader.seek(SeekFrom::Start(offset))?;

        let mut line = checkpoint * GOT_INDEX_STRIDE;
        while line < start {
            if !skip_line(&mut reader)? {
                return Ok(Vec::new());
            }
            line += 1;
        }

        let end = self.line_count.min(start.saturating_add(count));
        let mut page = Vec::with_capacity(end - start);
        for _ in start..end {
            let Some((text, truncated)) = read_line_limited(&mut reader, GOT_PAGE_LINE_MAX_BYTES)?
            else {
                break;
            };
            page.push(PageLine { text, truncated });
        }
        Ok(page)
    }
}

impl Drop for GotFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn skip_line<R: BufRead>(reader: &mut R) -> io::Result<bool> {
    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            return Ok(false);
        }
        if let Some(position) = buffer.iter().position(|&byte| byte == b'\n') {
            reader.consume(position + 1);
            return Ok(true);
        }
        let len = buffer.len();
        reader.consume(len);
    }
}

/// Read one line without letting a single enormous line pull the whole file
/// into memory. The caller gets a prefix plus a truncation flag.
fn read_line_limited<R: BufRead>(reader: &mut R, max: usize) -> io::Result<Option<(String, bool)>> {
    let mut buffer = Vec::new();
    let mut limited = (&mut *reader).take(max as u64);
    let read = limited.read_until(b'\n', &mut buffer)?;
    if read == 0 {
        return Ok(None);
    }

    let mut truncated = false;
    if buffer.last() != Some(&b'\n') {
        let (first, second, empty) = {
            let next = reader.fill_buf()?;
            (next.first().copied(), next.get(1).copied(), next.is_empty())
        };
        if first == Some(b'\n') {
            reader.consume(1);
        } else if first == Some(b'\r') && second == Some(b'\n') {
            reader.consume(2);
        } else if !empty {
            truncated = true;
            skip_line(reader)?;
        }
    }
    if buffer.last() == Some(&b'\n') {
        buffer.pop();
    }
    if buffer.last() == Some(&b'\r') {
        buffer.pop();
    }
    Ok(Some((
        String::from_utf8_lossy(&buffer).to_string(),
        truncated,
    )))
}

/// A note the pane adds about itself (truncation, skipped diff).
pub(super) fn muted(text: String) -> Line<'static> {
    Line::from(Span::styled(text, Style::new().fg(theme::faint())))
}

pub(super) fn split_stderr(got: &str) -> (&str, Option<&str>) {
    match got.split_once(STDERR_MARKER) {
        Some((stdout, stderr)) => (stdout, Some(stderr)),
        None => (got, None),
    }
}

pub(super) fn has_stdout(got: &str) -> bool {
    !split_stderr(got).0.is_empty()
}

/// Takes ownership of the raw output but keeps only a bounded prefix, so a
/// giant WA/RE/AC output cannot sit in the live test-case list.
pub(super) fn retain_output_preview(mut got: String) -> (String, bool) {
    if got.len() <= INLINE_PREVIEW_MAX_BYTES {
        return (got, false);
    }
    let mut end = INLINE_PREVIEW_MAX_BYTES;
    while end > 0 && !got.is_char_boundary(end) {
        end -= 1;
    }
    got.truncate(end);
    (got, true)
}

/// Text after the shared pane budget is applied.
pub(super) struct Capped {
    pub(super) text: String,
    raw_lines: usize,
    shown_lines: usize,
    pub(super) chars_cut: bool,
}

impl Capped {
    pub(super) fn hidden_lines(&self) -> usize {
        self.raw_lines.saturating_sub(self.shown_lines)
    }

    /// Output text capped to `DIFF_MAX_LINES` lines (trailing whitespace
    /// stripped) and `DIFF_MAX_CHARS` characters.
    pub(super) fn new(text: &str) -> Self {
        Self::build(text, false)
    }

    /// Like `new`, but keeps the empty line a textarea shows after `Enter`.
    fn preserving_trailing(text: &str) -> Self {
        Self::build(text, true)
    }

    fn build(text: &str, preserve_trailing: bool) -> Self {
        let raw: Vec<&str> = if preserve_trailing {
            text.split('\n').collect()
        } else {
            text.lines().collect()
        };
        let raw_lines = raw.len();
        let mut capped = raw
            .iter()
            .take(DIFF_MAX_LINES)
            .map(|line| line.trim_end())
            .collect::<Vec<_>>()
            .join("\n");

        let chars_cut = capped.chars().count() > DIFF_MAX_CHARS;
        if chars_cut {
            capped = capped.chars().take(DIFF_MAX_CHARS).collect();
        }

        let shown_lines = if preserve_trailing {
            capped.split('\n').count()
        } else {
            capped.lines().count()
        };

        Self {
            shown_lines,
            text: capped,
            raw_lines,
            chars_cut,
        }
    }
}

/// One muted row telling the user what the pane left out, if anything.
pub(super) fn truncation_note(caps: &[Capped]) -> Option<Line<'static>> {
    let hidden: usize = caps.iter().map(|capped| capped.hidden_lines()).sum();
    let total: usize = caps.iter().map(|capped| capped.raw_lines).sum();
    let chars_cut = caps.iter().any(|capped| capped.chars_cut);

    if hidden > 0 {
        Some(muted(format!(
            "… {hidden} more lines hidden ({total} total)"
        )))
    } else if chars_cut {
        Some(muted(OUTPUT_TRUNCATED_NOTE.to_string()))
    } else {
        None
    }
}

/// Lines an Input/Expected pane shows for `text`, capped with a note when the
/// content would not fit — mirroring what `got_view` does for Got.
pub(super) fn pane_lines(text: &str) -> Vec<Line<'static>> {
    pane_lines_cut(text).0
}

/// [`pane_lines`], and whether the text was capped to fit them.
pub(super) fn pane_lines_cut(text: &str) -> (Vec<Line<'static>>, bool) {
    let capped = Capped::preserving_trailing(text);
    let cut = capped.hidden_lines() > 0 || capped.chars_cut;
    let mut lines: Vec<Line<'static>> = capped
        .text
        .split('\n')
        .map(|line| Line::from(line.to_string()))
        .collect();
    if let Some(note) = truncation_note(std::slice::from_ref(&capped)) {
        lines.push(note);
    }
    (lines, cut)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capped_reports_hidden_lines_and_cut_characters() {
        let many = (0..500)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let capped = Capped::new(&many);
        assert_eq!(capped.raw_lines, 500);
        assert_eq!(capped.shown_lines, DIFF_MAX_LINES);
        assert_eq!(capped.hidden_lines(), 200);
        assert!(!capped.chars_cut);

        let capped = Capped::new(&"x".repeat(DIFF_MAX_CHARS + 10));
        assert!(capped.chars_cut);
        assert_eq!(capped.shown_lines, 1);

        let fits = Capped::new("a\nb");
        assert!(!fits.chars_cut);
        assert_eq!(fits.hidden_lines(), 0);
        assert!(truncation_note(std::slice::from_ref(&fits)).is_none());
    }

    #[test]
    fn pane_lines_add_a_note_only_when_something_is_cut() {
        let small = pane_lines("a\nb");
        assert_eq!(small.len(), 2);

        let many = (0..500)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let capped = pane_lines(&many);
        assert_eq!(capped.len(), DIFF_MAX_LINES + 1);
        assert!(
            capped
                .last()
                .unwrap()
                .to_string()
                .contains("200 more lines hidden")
        );
    }
}
