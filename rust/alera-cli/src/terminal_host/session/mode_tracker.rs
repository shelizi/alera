use std::collections::VecDeque;

use memchr::{memchr, memchr2};

const MAX_CSI_PARAMS: usize = 16;
const MAX_MODE_TRANSITIONS: usize = 4096;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MouseTrackingMode {
    #[default]
    None,
    ClickOnly,
    UpDownScroll,
    UpDownScrollDrag,
    UpDownScrollMove,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MouseReportEncoding {
    #[default]
    Normal,
    Utf,
    Sgr,
    Urxvt,
    SgrPixels,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TerminalModes {
    pub(super) alt_screen: bool,
    pub(super) cursor_keys_app: bool,
    pub(super) alt_scroll: bool,
    pub(super) bracketed_paste: bool,
    pub(super) mouse_mode: MouseTrackingMode,
    pub(super) mouse_report: MouseReportEncoding,
}

impl TerminalModes {
    pub(super) fn is_default(self) -> bool {
        self == Self::default()
    }

    /// Encode active non-default modes as DECSET sequences for prepending ahead
    /// of a truncated snapshot tail. Every emitted mode belongs to the mobile
    /// replay safety allowlist and xterm2's DECSET parser.
    pub(super) fn encode_restore_prefix(self) -> Vec<u8> {
        if self.is_default() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(48);
        if self.alt_screen {
            out.extend_from_slice(b"\x1b[?1049h");
        }
        if self.cursor_keys_app {
            out.extend_from_slice(b"\x1b[?1h");
        }
        if self.alt_scroll {
            out.extend_from_slice(b"\x1b[?1007h");
        }
        if self.bracketed_paste {
            out.extend_from_slice(b"\x1b[?2004h");
        }
        match self.mouse_mode {
            MouseTrackingMode::None => {}
            MouseTrackingMode::ClickOnly => out.extend_from_slice(b"\x1b[?9h"),
            MouseTrackingMode::UpDownScroll => out.extend_from_slice(b"\x1b[?1000h"),
            MouseTrackingMode::UpDownScrollDrag => out.extend_from_slice(b"\x1b[?1002h"),
            MouseTrackingMode::UpDownScrollMove => out.extend_from_slice(b"\x1b[?1003h"),
        }
        match self.mouse_report {
            MouseReportEncoding::Normal => {}
            MouseReportEncoding::Utf => out.extend_from_slice(b"\x1b[?1005h"),
            MouseReportEncoding::Sgr => out.extend_from_slice(b"\x1b[?1006h"),
            MouseReportEncoding::Urxvt => out.extend_from_slice(b"\x1b[?1015h"),
            MouseReportEncoding::SgrPixels => out.extend_from_slice(b"\x1b[?1016h"),
        }
        out
    }

    fn apply_dec_mode(&mut self, mode: u16, enabled: bool) {
        match mode {
            1 => self.cursor_keys_app = enabled,
            9 => {
                self.mouse_mode = if enabled {
                    MouseTrackingMode::ClickOnly
                } else {
                    MouseTrackingMode::None
                };
            }
            47 | 1047 | 1049 => self.alt_screen = enabled,
            1000 => {
                self.mouse_mode = if enabled {
                    MouseTrackingMode::UpDownScroll
                } else {
                    MouseTrackingMode::None
                };
            }
            1002 => {
                self.mouse_mode = if enabled {
                    MouseTrackingMode::UpDownScrollDrag
                } else {
                    MouseTrackingMode::None
                };
            }
            1003 => {
                self.mouse_mode = if enabled {
                    MouseTrackingMode::UpDownScrollMove
                } else {
                    MouseTrackingMode::None
                };
            }
            1005 => {
                self.mouse_report = if enabled {
                    MouseReportEncoding::Utf
                } else {
                    MouseReportEncoding::Normal
                };
            }
            1006 => {
                self.mouse_report = if enabled {
                    MouseReportEncoding::Sgr
                } else {
                    MouseReportEncoding::Normal
                };
            }
            1007 => self.alt_scroll = enabled,
            1015 => {
                self.mouse_report = if enabled {
                    MouseReportEncoding::Urxvt
                } else {
                    MouseReportEncoding::Normal
                };
            }
            1016 => {
                self.mouse_report = if enabled {
                    MouseReportEncoding::SgrPixels
                } else {
                    MouseReportEncoding::Normal
                };
            }
            2004 => self.bracketed_paste = enabled,
            _ => {}
        }
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
enum ParserState {
    #[default]
    Ground,
    Escape,
    CsiEntry,
    DecPrivateParams,
    CsiDiscard,
    Osc,
    OscEscape,
    StringDiscard,
    StringEscape,
}

/// Tracks active interactive VT modes by stream byte offset so truncated
/// snapshots can restore alternate-screen and mouse-reporting state that fell
/// off the front of the bounded scrollback ring.
#[derive(Default)]
pub(super) struct TerminalModeTracker {
    state: ParserState,
    seq_start: u64,
    params: [u16; MAX_CSI_PARAMS],
    param_count: usize,
    current_param: u16,
    has_digit: bool,
    params_overflowed: bool,
    base_modes: TerminalModes,
    current_modes: TerminalModes,
    transitions: VecDeque<(u64, TerminalModes)>,
}

impl TerminalModeTracker {
    pub(super) fn feed(&mut self, start_offset: u64, mut data: &[u8]) {
        let mut cursor = start_offset;
        while !data.is_empty() {
            let skip = match self.state {
                ParserState::Ground => memchr(0x1b, data),
                ParserState::Osc => memchr2(0x07, 0x1b, data),
                ParserState::StringDiscard => memchr(0x1b, data),
                _ => Some(0),
            };
            let Some(offset) = skip else { break };
            cursor = cursor.saturating_add(offset as u64);
            let byte = data[offset];
            self.feed_byte(cursor, byte);
            cursor = cursor.saturating_add(1);
            data = &data[offset + 1..];
        }
    }

    pub(super) fn prune_before(&mut self, base_cursor: u64) {
        while self
            .transitions
            .front()
            .is_some_and(|(offset, _)| *offset < base_cursor)
        {
            if let Some((_, modes)) = self.transitions.pop_front() {
                self.base_modes = modes;
            }
        }
    }

    pub(super) fn modes_at(&self, start_cursor: u64) -> TerminalModes {
        if start_cursor == 0 {
            return TerminalModes::default();
        }
        let mut modes = self.base_modes;
        for &(offset, next) in &self.transitions {
            if offset < start_cursor {
                modes = next;
            } else {
                break;
            }
        }
        modes
    }

    pub(super) fn restore_prefix_at(&self, start_cursor: u64) -> Vec<u8> {
        self.modes_at(start_cursor).encode_restore_prefix()
    }

    fn record_modes(&mut self, next: TerminalModes) {
        if next == self.current_modes {
            return;
        }
        self.current_modes = next;
        if let Some(last) = self.transitions.back_mut() {
            if last.0 == self.seq_start {
                last.1 = next;
                return;
            }
        }
        if self.transitions.len() >= MAX_MODE_TRANSITIONS {
            if let Some((_, oldest)) = self.transitions.pop_front() {
                self.base_modes = oldest;
            }
        }
        self.transitions.push_back((self.seq_start, next));
    }

    fn reset_params(&mut self) {
        self.param_count = 0;
        self.current_param = 0;
        self.has_digit = false;
        self.params_overflowed = false;
    }

    fn push_current_param(&mut self) {
        if !self.has_digit {
            return;
        }
        if self.param_count < MAX_CSI_PARAMS {
            self.params[self.param_count] = self.current_param;
            self.param_count += 1;
        } else {
            self.params_overflowed = true;
        }
        self.current_param = 0;
        self.has_digit = false;
    }

    fn feed_byte(&mut self, offset: u64, byte: u8) {
        match self.state {
            ParserState::Ground => {
                if byte == 0x1b {
                    self.seq_start = offset;
                    self.state = ParserState::Escape;
                }
            }
            ParserState::Escape => match byte {
                0x1b => {
                    self.seq_start = offset;
                }
                b'[' => {
                    self.reset_params();
                    self.state = ParserState::CsiEntry;
                }
                b']' => {
                    self.state = ParserState::Osc;
                }
                b'P' | b'X' | b'^' | b'_' => {
                    self.state = ParserState::StringDiscard;
                }
                b'c' => {
                    self.record_modes(TerminalModes::default());
                    self.state = ParserState::Ground;
                }
                _ => {
                    self.state = ParserState::Ground;
                }
            },
            ParserState::CsiEntry => match byte {
                0x1b => {
                    self.seq_start = offset;
                    self.state = ParserState::Escape;
                }
                0x18 | 0x1a => {
                    self.state = ParserState::Ground;
                }
                b'?' => {
                    self.reset_params();
                    self.state = ParserState::DecPrivateParams;
                }
                0x40..=0x7e => {
                    self.state = ParserState::Ground;
                }
                0x20..=0x3f => {
                    self.state = ParserState::CsiDiscard;
                }
                _ => {}
            },
            ParserState::DecPrivateParams => match byte {
                0x1b => {
                    self.seq_start = offset;
                    self.state = ParserState::Escape;
                }
                0x18 | 0x1a => {
                    self.state = ParserState::Ground;
                }
                b'0'..=b'9' => {
                    self.has_digit = true;
                    self.current_param = self
                        .current_param
                        .saturating_mul(10)
                        .saturating_add(u16::from(byte - b'0'));
                }
                b';' => {
                    self.push_current_param();
                }
                b'h' | b'l' => {
                    self.push_current_param();
                    if !self.params_overflowed && self.param_count > 0 {
                        let enabled = byte == b'h';
                        let mut next = self.current_modes;
                        for &mode in &self.params[..self.param_count] {
                            next.apply_dec_mode(mode, enabled);
                        }
                        self.record_modes(next);
                    }
                    self.state = ParserState::Ground;
                }
                0x40..=0x7e => {
                    self.state = ParserState::Ground;
                }
                0x20..=0x3f => {
                    self.state = ParserState::CsiDiscard;
                }
                _ => {}
            },
            ParserState::CsiDiscard => match byte {
                0x1b => {
                    self.seq_start = offset;
                    self.state = ParserState::Escape;
                }
                0x18 | 0x1a | 0x40..=0x7e => {
                    self.state = ParserState::Ground;
                }
                _ => {}
            },
            ParserState::Osc => match byte {
                0x07 | 0x18 | 0x1a => {
                    self.state = ParserState::Ground;
                }
                0x1b => {
                    self.state = ParserState::OscEscape;
                }
                _ => {}
            },
            ParserState::OscEscape => match byte {
                b'\\' => {
                    self.state = ParserState::Ground;
                }
                0x1b => {
                    self.seq_start = offset;
                    self.state = ParserState::Escape;
                }
                _ => {
                    self.state = ParserState::Ground;
                }
            },
            ParserState::StringDiscard => match byte {
                0x18 | 0x1a => {
                    self.state = ParserState::Ground;
                }
                0x1b => {
                    self.state = ParserState::StringEscape;
                }
                _ => {}
            },
            ParserState::StringEscape => match byte {
                b'\\' => {
                    self.state = ParserState::Ground;
                }
                0x1b => {
                    self.seq_start = offset;
                    self.state = ParserState::Escape;
                }
                _ => {
                    self.state = ParserState::StringDiscard;
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_grok_combined_alt_screen_and_sgr_mouse_modes_by_offset() {
        let mut tracker = TerminalModeTracker::default();
        let startup = b"\x1b[?1049h\x1b[?1003;1006h\x1b[?2004h";
        tracker.feed(0, startup);
        let body = b"frame redraw\r\n";
        tracker.feed(startup.len() as u64, body);

        assert!(tracker.restore_prefix_at(0).is_empty());
        assert_eq!(
            tracker.restore_prefix_at(startup.len() as u64),
            b"\x1b[?1049h\x1b[?2004h\x1b[?1003h\x1b[?1006h"
        );
    }

    #[test]
    fn resolves_exact_modes_at_truncation_boundary_before_and_after_exit() {
        let mut tracker = TerminalModeTracker::default();
        let mut stream = Vec::new();
        stream.extend_from_slice(b"shell prompt\r\n");
        let enter_offset = stream.len() as u64;
        stream.extend_from_slice(b"\x1b[?1049h\x1b[?1003;1006h");
        let mid_offset = stream.len() as u64;
        stream.extend_from_slice(b"tui body\r\n");
        let exit_offset = stream.len() as u64;
        stream.extend_from_slice(b"\x1b[?1003l\x1b[?1006l\x1b[?1049l");
        let after_exit = stream.len() as u64;
        stream.extend_from_slice(b"back to shell\r\n");

        tracker.feed(0, &stream);

        // Before entering TUI: no prefix.
        assert!(tracker.restore_prefix_at(enter_offset).is_empty());
        // Mid-TUI truncation: restores alt-screen and SGR mouse before the tail.
        assert_eq!(
            tracker.restore_prefix_at(mid_offset),
            b"\x1b[?1049h\x1b[?1003h\x1b[?1006h"
        );
        // Truncated right at exit sequence: still active before exit runs.
        assert_eq!(
            tracker.restore_prefix_at(exit_offset),
            b"\x1b[?1049h\x1b[?1003h\x1b[?1006h"
        );
        // After TUI exited: back to default, no prefix.
        assert!(tracker.restore_prefix_at(after_exit).is_empty());
    }

    #[test]
    fn preserves_modes_after_pruning_evicted_transitions_and_across_chunk_splits() {
        let data = b"hello\x1b[?1049h\x1b[?1003;1006h\x1b[?1049$p\x1b]0;title\x1b[?1049l\x07body";
        for chunk_size in [1, 2, 3, 5, 11, data.len()] {
            let mut tracker = TerminalModeTracker::default();
            let mut offset = 0u64;
            for chunk in data.chunks(chunk_size) {
                tracker.feed(offset, chunk);
                offset += chunk.len() as u64;
            }
            tracker.prune_before(offset);
            let modes = tracker.modes_at(offset);
            assert!(modes.alt_screen, "chunk_size={chunk_size}");
            assert_eq!(modes.mouse_mode, MouseTrackingMode::UpDownScrollMove);
            assert_eq!(modes.mouse_report, MouseReportEncoding::Sgr);
        }
    }

    #[test]
    fn full_reset_clears_tracked_modes() {
        let mut tracker = TerminalModeTracker::default();
        let data = b"\x1b[?1049h\x1b[?1003;1006h\x1bcplain";
        tracker.feed(0, data);
        assert!(tracker.restore_prefix_at(data.len() as u64).is_empty());
    }
}
