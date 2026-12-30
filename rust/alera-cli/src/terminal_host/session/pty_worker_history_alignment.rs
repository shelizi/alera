//! Finds the place in an older PTY Worker's output where saved history ends.
//!
//! Workers used to forward and count ConPTY's startup cursor query, which the
//! Host then removed without counting it. The Host's cursor was 4 bytes short
//! from then on, so a replacement Host received the last 4 bytes twice. New
//! Workers remove the query themselves, but older ones keep running with their
//! terminals and cannot tell which count the saved cursor uses: a Host that
//! already received those 4 bytes twice has the same count as the Worker. Only
//! the output itself can answer that.

use std::io::{self, Read};

const STARTUP_QUERY: &[u8] = b"\x1b[6n";
/// Long enough that ordinary output does not repeat at a distance of 4 bytes.
const MAX_PROBE_BYTES: usize = 4096;
/// Fewer bytes prove nothing.
const MIN_EVIDENCE_BYTES: usize = 8;
pub(super) const MAX_HISTORY_BYTES: usize = MAX_PROBE_BYTES + STARTUP_QUERY.len();

/// How far before the saved cursor to start reading.
pub(super) fn probe_bytes(cursor: u64, history: &[u8]) -> u64 {
    let known = history.len().saturating_sub(STARTUP_QUERY.len());
    cursor.min(known.min(MAX_PROBE_BYTES) as u64)
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Alignment {
    /// Bytes that were read but are not part of the saved history.
    pub(super) unread: Vec<u8>,
    /// The history was found, so the shell got its cursor answer long ago.
    pub(super) found: bool,
}

/// Reads the `overlap` bytes before the saved cursor, and the 4 bytes after it
/// when they are the end of `history` once more. Without proof nothing is
/// skipped: repeated bytes can be repaired by a redraw, lost ones cannot.
pub(super) fn align(
    worker: &mut impl Read,
    history: &[u8],
    overlap: usize,
) -> io::Result<Alignment> {
    let mut bytes = vec![0; overlap];
    worker.read_exact(&mut bytes)?;
    let start = bytes
        .windows(STARTUP_QUERY.len())
        .rposition(|window| window == STARTUP_QUERY)
        .map_or(0, |index| index + STARTUP_QUERY.len());
    let evidence = &bytes[start..];
    if evidence.len() < MIN_EVIDENCE_BYTES {
        return Ok(Alignment::default());
    }
    if history.ends_with(evidence) {
        return Ok(Alignment {
            unread: Vec::new(),
            found: true,
        });
    }
    let (earlier, end) = history.split_at(history.len().saturating_sub(STARTUP_QUERY.len()));
    if !earlier.ends_with(evidence) {
        return Ok(Alignment::default());
    }
    let mut unread = Vec::with_capacity(end.len());
    while unread.len() < end.len() {
        let mut byte = [0];
        match worker.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => unread.push(byte[0]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            // The Worker has nothing more, so these bytes were not repeated.
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                break
            }
            Err(error) => return Err(error),
        }
    }
    let found = unread == end;
    if found {
        unread.clear();
    }
    Ok(Alignment { unread, found })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHELL: &[u8] = b"\x1b[?25l\x1b[2J\x1b[mPS project> \x1b[?25h";

    /// What a Worker started at cursor 0 sends to a Host with this history.
    fn reconnect(raw: &[u8], history: &[u8], cursor: usize) -> (Alignment, Vec<u8>) {
        let start = cursor - probe_bytes(cursor as u64, history) as usize;
        let mut worker = &raw[start..];
        let alignment = align(&mut worker, history, cursor - start).unwrap();
        let mut output = alignment.unread.clone();
        output.extend_from_slice(worker);
        (alignment, output)
    }

    fn raw(output: &[u8]) -> Vec<u8> {
        [STARTUP_QUERY, output].concat()
    }

    #[test]
    fn the_uncounted_query_repeated_the_last_four_bytes_before() {
        // The reported screen: `\x1b[?25h` became visible as `?25h`.
        let raw = raw(SHELL);
        assert_eq!(&raw[SHELL.len()..], b"?25h");

        let (alignment, output) = reconnect(&raw, SHELL, SHELL.len());
        assert!(alignment.found);
        assert_eq!(output, b"");
    }

    #[test]
    fn output_produced_while_no_host_was_connected_follows_exactly_once() {
        let mut stream = raw(SHELL);
        stream.extend_from_slice(b"next line\r\n");
        let (alignment, output) = reconnect(&stream, SHELL, SHELL.len());
        assert!(alignment.found);
        assert_eq!(output, b"next line\r\n");
    }

    #[test]
    fn history_that_already_has_the_repeated_bytes_is_not_skipped_again() {
        let raw = raw(SHELL);
        let mut history = SHELL.to_vec();
        history.extend_from_slice(b"?25h");
        assert_eq!(history.len(), raw.len());

        let mut later = raw.clone();
        later.extend_from_slice(b"more");
        history.extend_from_slice(b"more");
        later.extend_from_slice(b" and new");
        let cursor = history.len();
        // The repeated bytes are recent here, so they prove nothing yet.
        assert_eq!(reconnect(&later, &history, cursor).1, b" and new");

        later.truncate(raw.len());
        later.extend((0..9000u32).flat_map(|n| format!("{n}\r\n").into_bytes()));
        let mut history = [SHELL, b"?25h"].concat();
        history.extend_from_slice(&later[raw.len()..]);
        let cursor = history.len();
        later.extend_from_slice(b"new");
        let (alignment, output) = reconnect(&later, &history, cursor);
        assert!(alignment.found);
        assert_eq!(output, b"new");
    }

    #[test]
    fn long_history_is_aligned_far_from_the_query_and_after_trimming() {
        let output: Vec<u8> = (0..9000u32)
            .flat_map(|n| format!("row {n}\r\n").into_bytes())
            .collect();
        let mut stream = raw(&output);
        stream.extend_from_slice(b"new");
        for keep in [100, 5000, output.len()] {
            let history = &output[output.len() - keep..];
            let (alignment, rest) = reconnect(&stream, history, output.len());
            assert!(alignment.found, "{keep} bytes of history");
            assert_eq!(rest, b"new");
        }
    }

    #[test]
    fn unknown_output_is_never_dropped() {
        let raw = b"completely different output of this worker";
        let (alignment, output) = reconnect(raw, b"history of something else", 25);
        assert!(!alignment.found);
        assert_eq!(output, &raw[25..]);

        // A repeating screen fits both counts. Keeping bytes is the safe side.
        let stream = raw_dots(40);
        let (_, output) = reconnect(&stream, &[b'.'; 36], 36);
        assert_eq!(output, b"....");
    }

    fn raw_dots(count: usize) -> Vec<u8> {
        raw(&vec![b'.'; count - STARTUP_QUERY.len()])
    }

    #[test]
    fn bytes_read_while_looking_are_returned_when_they_do_not_match() {
        // Fits 4 bytes earlier, but continues differently.
        let history = b"abcdefghijklWXYZ";
        let stream = b"abcdefghijkl1234567";
        let mut worker = &stream[4..];
        let alignment = align(&mut worker, history, 8).unwrap();
        assert_eq!(
            alignment,
            Alignment {
                unread: b"1234".to_vec(),
                found: false
            }
        );
        assert_eq!(worker, b"567");
    }

    #[test]
    fn a_worker_without_the_expected_bytes_is_an_error() {
        assert!(align(&mut &b"short"[..], SHELL, 20).is_err());
    }

    #[test]
    fn short_history_is_not_probed() {
        assert_eq!(probe_bytes(100, b"abc"), 0);
        assert_eq!(probe_bytes(2, SHELL), 2);
        assert_eq!(align(&mut &b""[..], b"", 0).unwrap(), Alignment::default());
    }
}
