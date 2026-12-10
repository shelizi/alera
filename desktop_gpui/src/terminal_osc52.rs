//! Strict, bounded OSC 52 clipboard-write recognizer. Rendering and Host
//! history always remain independent of local clipboard side effects.
use base64::{engine::general_purpose::STANDARD, Engine};

const MAX_PAYLOAD: usize = 128 * 1024;
const MAX_SELECTOR: usize = 64;

#[derive(Default)]
enum State {
    #[default]
    Ground,
    Escape(bool),
    Osc { permitted: bool, bytes: Vec<u8>, escape: bool },
    // Do not interpret nested OSC inside DCS/APC/PM/SOS or malformed OSC.
    IgnoreString { escape: bool },
}

#[derive(Default)]
pub struct Osc52Probe {
    state: State,
}

impl Osc52Probe {
    /// Losing visibility, consent or live-stream provenance invalidates
    /// the whole partially received request, not just its final chunk.
    pub fn invalidate(&mut self) {
        match &mut self.state {
            State::Escape(permitted) => *permitted = false,
            State::Osc { permitted, bytes, .. } => {
                *permitted = false;
                *bytes = Vec::new();
            }
            _ => {}
        }
    }

    /// Return at most the last fully validated write per frame. There is
    /// deliberately no query response or clipboard-read path.
    pub fn feed(&mut self, input: &[u8], permitted: bool) -> Option<String> {
        if !permitted { self.invalidate(); }
        let mut result = None;
        for &byte in input {
            self.state = match std::mem::take(&mut self.state) {
                State::Ground => match byte {
                    0x1b => State::Escape(permitted),
                    _ => State::Ground,
                },
                State::Escape(start_allowed) => match byte {
                    b']' => State::Osc { permitted: start_allowed && permitted, bytes: Vec::new(), escape: false },
                    b'P' | b'X' | b'^' | b'_' => State::IgnoreString { escape: false },
                    0x1b => State::Escape(permitted),
                    _ => State::Ground,
                },
                State::Osc { permitted: allowed, mut bytes, escape } => {
                    let allowed = allowed && permitted;
                    if byte == 0x18 || byte == 0x1a {
                        State::Ground
                    } else if (escape && byte == b'\\') || (!escape && byte == 0x07) {
                        if allowed {
                            if let Some(text) = decode_write(&bytes) { result = Some(text); }
                        }
                        State::Ground
                    } else if escape {
                        // Malformed string; never reinterpret the interior
                        // as another clipboard command.
                        State::IgnoreString { escape: false }
                    } else if byte == 0x1b {
                        State::Osc { permitted: allowed, bytes, escape: true }
                    } else if !allowed {
                        State::Osc { permitted: false, bytes: Vec::new(), escape: false }
                    } else if bytes.len() >= MAX_PAYLOAD + MAX_SELECTOR + 4 {
                        State::Osc { permitted: false, bytes: Vec::new(), escape: false }
                    } else {
                        bytes.push(byte);
                        // Reject non-52 OSC early without keeping the payload.
                        let valid_prefix = match bytes.len() {
                            1 => byte == b'5', 2 => byte == b'2', 3 => byte == b';', _ => true,
                        };
                        State::Osc { permitted: valid_prefix, bytes: if valid_prefix { bytes } else { Vec::new() }, escape: false }
                    }
                }
                State::IgnoreString { escape } => {
                    if byte == 0x18 || byte == 0x1a || (escape && byte == b'\\') {
                        State::Ground
                    } else {
                        // ESC ESC is escaped by tmux passthrough. Do not
                        // mistake the second ESC for the DCS terminator.
                        State::IgnoreString { escape: !escape && byte == 0x1b }
                    }
                }
            };
        }
        result
    }
}

fn decode_write(bytes: &[u8]) -> Option<String> {
    let body = bytes.strip_prefix(b"52;")?;
    let separator = body.iter().position(|&byte| byte == b';')?;
    let selector = &body[..separator];
    let payload = &body[separator+1..];
    if selector.is_empty() || selector.len() > MAX_SELECTOR
        || !selector.iter().all(|byte| b"cpqs01234567".contains(byte))
        || payload.len() > MAX_PAYLOAD || payload == b"?"
    {
        return None;
    }
    let normalized: Vec<u8> = payload.iter().copied().filter(|byte| !byte.is_ascii_whitespace()).collect();
    if normalized.len() % 4 != 0 { return None; }
    String::from_utf8(STANDARD.decode(normalized).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc52_split_bel_st_and_unicode_write() {
        let mut parser = Osc52Probe::default();
        assert_eq!(parser.feed(b"before\x1b]52;c;", true), None);
        assert_eq!(parser.feed(b"aGVs", true), None);
        assert_eq!(parser.feed(b"bG8=\x07after", true), Some("hello".into()));
        assert_eq!(parser.feed(b"\x1b]52;p;5Lit5paH\x1b", true), None);
        assert_eq!(parser.feed(b"\\", true), Some("中文".into()));
    }

    #[test]
    fn osc52_denied_replay_and_consent_boundaries_never_write() {
        let mut parser = Osc52Probe::default();
        assert_eq!(parser.feed(b"\x1b]52;c;aGVsbG8=\x07", false), None);
        assert_eq!(parser.feed(b"\x1b]52;c;", false), None);
        assert_eq!(parser.feed(b"aGVsbG8=\x07", true), None);
        assert_eq!(parser.feed(b"\x1b]52;c;", true), None);
        parser.invalidate();
        assert_eq!(parser.feed(b"aGVsbG8=\x07", true), None);
        assert_eq!(parser.feed(b"\x1b]52;c;aGVsbG8=\x07", true), Some("hello".into()));
    }

    #[test]
    fn osc52_queries_invalid_targets_nested_controls_and_oversized_payloads_do_not_write() {
        let mut parser = Osc52Probe::default();
        for input in [
            b"\x1b]52;c;?\x07".as_slice(),
            b"\x1b]52;;aGVsbG8=\x07",
            b"\x1b]52;bad;aGVsbG8=\x07",
            b"\x1b]52;c;!!!!\x07",
            b"\x1b]52;c;/w==\x07",
            b"\x1bPtmux;\x1b\x1b]52;c;aGVsbG8=\x07\x1b\\",
            b"\x1b]0;title\x1b]52;c;aGVsbG8=\x1b\\",
            b"\x1b]52;c;aGVsbG8=\x18",
        ] {
            assert_eq!(parser.feed(input, true), None);
        }
        let mut huge = b"\x1b]52;c;".to_vec();
        huge.extend(std::iter::repeat_n(b'A', MAX_PAYLOAD+1));
        huge.push(0x07);
        assert_eq!(parser.feed(&huge, true), None);
        assert_eq!(parser.feed(b"\x1b]52;c;bmV3\x07", true), Some("new".into()));
    }
}
