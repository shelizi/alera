//! What a command printed: read from its pipe, cut into lines, masked and kept.

use std::time::Duration;

use tokio::sync::watch;

use super::masking::Masker;

/// The newest output of one command that is kept.
pub(super) const MAX_KEPT: usize = 1024 * 1024;
pub(super) const MAX_PIECE: usize = 48 * 1024;
/// A line is masked whole, so that a key is never cut in two. Beyond this the
/// rest of the line is dropped.
const MAX_LINE: usize = 256 * 1024;
/// Not shown from the end of a line that was cut: a key that reaches the cut
/// could be there in part.
const CUT_MARGIN: usize = 4 * 1024;
const CUT_NOTE: &str = " [rest of a long line left out]";

#[derive(Default)]
pub(super) struct Output {
    text: String,
    /// Bytes that were dropped from the start.
    dropped: u64,
}

pub(super) struct Piece {
    pub(super) text: String,
    pub(super) next: u64,
    pub(super) more: bool,
    pub(super) skipped: bool,
}

impl Output {
    pub(super) fn push(&mut self, line: &str) {
        self.text.push_str(line);
        self.text.push('\n');
        if self.text.len() > MAX_KEPT {
            let mut cut = self.text.len() - MAX_KEPT / 2;
            while !self.text.is_char_boundary(cut) {
                cut += 1;
            }
            self.text.drain(..cut);
            self.dropped += cut as u64;
        }
    }

    pub(super) fn piece(&self, offset: u64) -> Piece {
        let end = self.dropped + self.text.len() as u64;
        let from = offset.clamp(self.dropped, end);
        let mut start = (from - self.dropped) as usize;
        while !self.text.is_char_boundary(start) {
            start -= 1;
        }
        let mut stop = (start + MAX_PIECE).min(self.text.len());
        while !self.text.is_char_boundary(stop) {
            stop -= 1;
        }
        Piece {
            text: self.text[start..stop].to_owned(),
            next: self.dropped + stop as u64,
            more: stop < self.text.len(),
            skipped: offset < self.dropped,
        }
    }
}

/// Cuts a stream into masked lines. A carriage return ends a line too, so that
/// progress that is drawn over itself can be read while it runs.
#[derive(Default)]
pub(super) struct Lines {
    masker: Masker,
    line: Vec<u8>,
    after_return: bool,
    /// The rest of a line that was too long is not kept.
    cut: bool,
}

impl Lines {
    pub(super) fn feed(&mut self, bytes: &[u8], mut emit: impl FnMut(&str)) {
        for &byte in bytes {
            let after_return = std::mem::replace(&mut self.after_return, byte == b'\r');
            match byte {
                b'\n' if after_return => {}
                b'\n' => self.end(&mut emit),
                b'\r' if self.line.is_empty() && !self.cut => {}
                b'\r' => self.end(&mut emit),
                _ if self.cut => {}
                _ => {
                    self.line.push(byte);
                    if self.line.len() >= MAX_LINE {
                        let mut masked = self.masked();
                        let mut keep = masked.len().saturating_sub(CUT_MARGIN);
                        while !masked.is_char_boundary(keep) {
                            keep -= 1;
                        }
                        masked.truncate(keep);
                        masked.push_str(CUT_NOTE);
                        emit(&masked);
                        self.line.clear();
                        self.cut = true;
                    }
                }
            }
        }
    }

    /// The last line, which may have no end.
    pub(super) fn finish(&mut self, mut emit: impl FnMut(&str)) {
        if !self.line.is_empty() {
            self.end(&mut emit);
        }
    }

    fn end(&mut self, emit: &mut impl FnMut(&str)) {
        if !std::mem::take(&mut self.cut) {
            emit(&self.masked());
        }
        self.line.clear();
    }

    fn masked(&mut self) -> String {
        self.masker.line(&String::from_utf8_lossy(&self.line))
    }
}

/// One end of a pipe of a command. On Windows a blocking read of it cannot be
/// cancelled, and a process outside the job may hold the other end for good,
/// so it is read only when something is there.
#[cfg(windows)]
pub(super) struct Pipe(std::fs::File);

#[cfg(windows)]
impl Pipe {
    pub(super) fn new(handle: std::os::windows::io::OwnedHandle) -> Self {
        Self(handle.into())
    }

    /// Zero at the end. Safe to drop while it waits.
    async fn read(&mut self, buffer: &mut [u8]) -> usize {
        use std::io::Read;
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Pipes::PeekNamedPipe;
        loop {
            let mut there = 0_u32;
            let handle = HANDLE(self.0.as_raw_handle());
            let peeked = unsafe { PeekNamedPipe(handle, None, 0, None, Some(&mut there), None) };
            if peeked.is_err() {
                return 0;
            }
            if there > 0 {
                let length = buffer.len().min(there as usize);
                return self.0.read(&mut buffer[..length]).unwrap_or(0);
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }
}

#[cfg(not(windows))]
pub(super) struct Pipe(Box<dyn tokio::io::AsyncRead + Send + Unpin>);

#[cfg(not(windows))]
impl Pipe {
    pub(super) fn new(from: impl tokio::io::AsyncRead + Send + Unpin + 'static) -> Self {
        Self(Box::new(from))
    }

    async fn read(&mut self, buffer: &mut [u8]) -> usize {
        use tokio::io::AsyncReadExt;
        self.0.read(buffer).await.unwrap_or(0)
    }
}

/// Reads until the pipe ends or `give_up` is set, and gives every line to
/// `emit`. The pipe is closed on return.
pub(super) async fn collect(
    mut from: Pipe,
    mut give_up: watch::Receiver<bool>,
    mut emit: impl FnMut(&str),
) {
    let mut lines = Lines::default();
    let mut buffer = [0u8; 8192];
    loop {
        let length = tokio::select! {
            biased;
            _ = give_up.changed() => break,
            length = from.read(&mut buffer) => length,
        };
        if length == 0 {
            break;
        }
        lines.feed(&buffer[..length], &mut emit);
    }
    lines.finish(&mut emit);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(parts: &[&[u8]]) -> Vec<String> {
        let mut lines = Lines::default();
        let mut got = Vec::new();
        for part in parts {
            lines.feed(part, |line| got.push(line.to_owned()));
        }
        lines.finish(|line| got.push(line.to_owned()));
        got
    }

    #[test]
    fn progress_drawn_over_itself_is_read_line_by_line() {
        assert_eq!(lines(&[b"\r10%\r", b"20%\r"]), ["10%", "20%"]);
        assert_eq!(lines(&[b"a\r", b"\nb\n\nc"]), ["a", "b", "", "c"]);
    }

    #[test]
    fn a_key_stays_masked_in_a_very_long_line() {
        let key = format!("ghp_{}", "a".repeat(36));
        // Across the old cut at 16 KiB, and across the present one.
        for before in [16 * 1024 - 10, MAX_LINE - 10] {
            let long = format!("{} {key} {}\nnext\n", "x".repeat(before), "y".repeat(100));
            let got = lines(&[long.as_bytes()]);
            assert!(got.iter().all(|line| !line.contains("aaaaaaaa")));
            assert_eq!(got.last().map(String::as_str), Some("next"));
        }
    }

    #[test]
    fn too_much_output_keeps_the_end_and_is_read_in_pieces() {
        let mut output = Output::default();
        let line = "x".repeat(1000);
        for _ in 0..3000 {
            output.push(&line);
        }
        assert!(output.text.len() <= MAX_KEPT);
        let first = output.piece(0);
        assert!(first.skipped && first.more && first.text.len() <= MAX_PIECE);
        let second = output.piece(first.next);
        assert!(!second.skipped && second.next > first.next);
        // The same place gives the same text again.
        assert_eq!(output.piece(first.next).text, second.text);
    }
}
