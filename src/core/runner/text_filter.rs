//! Turns the raw bytes of a pseudo-terminal into text the UI can render.

/// Removes terminal control sequences and normalises CR/CRLF to LF. The UI
/// renders text, not a terminal, so escape sequences would otherwise show up
/// as garbage. State is kept between reads, so a sequence split across a
/// 4 KiB read boundary is still removed.
#[derive(Default)]
pub(super) struct ControlFilter {
    state: FilterState,
    skip_lf: bool,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum FilterState {
    #[default]
    Normal,
    Escape,
    Csi,
    Osc,
    OscEscape,
}

impl ControlFilter {
    pub(super) fn push(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(bytes.len());
        for &byte in bytes {
            if self.skip_lf {
                self.skip_lf = false;
                if byte == b'\n' {
                    continue;
                }
            }
            match self.state {
                FilterState::Normal => match byte {
                    0x1b => self.state = FilterState::Escape,
                    b'\r' => {
                        out.push(b'\n');
                        self.skip_lf = true;
                    }
                    b'\n' | b'\t' => out.push(byte),
                    0x00..=0x08 | 0x0b | 0x0c | 0x0e..=0x1f | 0x7f => {}
                    _ => out.push(byte),
                },
                FilterState::Escape => match byte {
                    b'[' => self.state = FilterState::Csi,
                    b']' | b'P' | b'X' | b'^' | b'_' => self.state = FilterState::Osc,
                    _ => self.state = FilterState::Normal,
                },
                FilterState::Csi => {
                    if (0x40..=0x7e).contains(&byte) {
                        self.state = FilterState::Normal;
                    }
                }
                FilterState::Osc => match byte {
                    0x07 => self.state = FilterState::Normal,
                    0x1b => self.state = FilterState::OscEscape,
                    _ => {}
                },
                FilterState::OscEscape => {
                    self.state = if byte == b'\\' {
                        FilterState::Normal
                    } else {
                        FilterState::Osc
                    };
                }
            }
        }
        out
    }
}

/// Incremental UTF-8 decoder: a multi-byte character can be split across two
/// PTY reads, and `from_utf8_lossy` per chunk would replace it with U+FFFD.
#[derive(Default)]
pub(super) struct Utf8Decoder {
    pending: Vec<u8>,
}

impl Utf8Decoder {
    pub(super) fn push(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        let mut out = String::new();
        loop {
            match std::str::from_utf8(&self.pending) {
                Ok(text) => {
                    out.push_str(text);
                    self.pending.clear();
                    break;
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    if valid > 0 {
                        out.push_str(std::str::from_utf8(&self.pending[..valid]).unwrap());
                        self.pending.drain(..valid);
                    }
                    match error.error_len() {
                        Some(len) => {
                            out.push('\u{fffd}');
                            self.pending.drain(..len);
                        }
                        None => break,
                    }
                }
            }
        }
        out
    }

    pub(super) fn finish(&mut self) -> String {
        let text = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending.clear();
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_filter_strips_ansi_and_normalises_newlines() {
        let mut filter = ControlFilter::default();
        assert_eq!(
            filter.push(b"a\r\nb\x1b[31mc\x1b[0m\r\nd"),
            b"a\nbc\nd".to_vec()
        );
        // A sequence split across reads is still removed.
        assert_eq!(filter.push(b"x\x1b[3"), b"x".to_vec());
        assert_eq!(filter.push(b"1my"), b"y".to_vec());
        // OSC titles are removed too.
        assert_eq!(filter.push(b"\x1b]0;title\x07ok"), b"ok".to_vec());
    }

    #[test]
    fn utf8_decoder_handles_split_characters() {
        let mut decoder = Utf8Decoder::default();
        let bytes = "héllo".as_bytes();
        assert_eq!(decoder.push(&bytes[..2]), "h");
        assert_eq!(decoder.push(&bytes[2..]), "éllo");
        assert_eq!(decoder.finish(), "");
    }
}
