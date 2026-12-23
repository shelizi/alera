//! Conservative restart points for line-oriented recordings. A raw ANSI
//! suffix is NOT a general VT checkpoint. Certify only printable ASCII,
//! CRLF, and bounded SGR sequences with default rendition at every cut.
//! Everything else must retain the original complete snapshot contract.
use super::*;
use std::collections::VecDeque;

const MAX_BYTES: usize = 10 * 1024 * 1024;
const MIN_BYTES: usize = 512 * 1024;
const MAX_PAGE_BYTES: usize = 128 * 1024;
const HISTORY_ROWS: usize = 40_000;
const INITIAL_ROWS: usize = 300;
const PAGE_ROWS: usize = 500;

/// Each completed line occupies exactly one row at the recording width.
/// State at its following CRLF is ground, column zero, default rendition.
fn certified_boundaries(
    data: impl Iterator<Item = u8>,
    cols: u16,
) -> Option<(VecDeque<usize>, usize)> {
    let mut boundaries = VecDeque::from([0]);
    let mut width = 0usize;
    let mut state = 0u8; // ground, CR, ESC, CSI
    let mut sgr = Vec::with_capacity(32);
    let mut styled = false;
    let mut length = 0;
    let mut last_printable = None;
    for byte in data {
        length += 1;
        match state {
            0 => match byte {
                b' '..=b'~' => {
                    width += 1;
                    // Avoid pending-wrap and width-dependent row boundaries.
                    if width >= usize::from(cols) {
                        return None;
                    }
                    last_printable = Some(length);
                }
                b'\r' if !styled => state = 1,
                0x1b => state = 2,
                _ => return None,
            },
            1 if byte == b'\n' => {
                state = 0;
                width = 0;
                boundaries.push_back(length);
                if boundaries.len() > HISTORY_ROWS {
                    boundaries.pop_front();
                }
            }
            2 if byte == b'[' => {
                state = 3;
                sgr.clear();
            }
            3 if byte.is_ascii_digit() || byte == b';' => {
                if sgr.len() >= 64 {
                    return None;
                }
                sgr.push(byte);
            }
            3 if byte == b'm' => {
                if !sgr.is_empty()
                    && !sgr.split(|b| *b == b';').all(|part| {
                        !part.is_empty()
                            && part.len() <= 3
                            && std::str::from_utf8(part)
                                .ok()
                                .and_then(|p| p.parse::<u16>().ok())
                                .is_some_and(|n| n <= 255)
                    })
                {
                    return None;
                }
                // Only a standalone reset proves default rendition. Color
                // groups can contain a zero component, so don't infer reset
                // from a zero appearing elsewhere in the parameter list.
                styled = !(sgr.is_empty() || sgr.as_slice() == b"0");
                state = 0;
            }
            _ => return None,
        }
    }
    if state != 0 {
        return None;
    }
    Some((boundaries, last_printable.unwrap_or(0)))
}

impl Session {
    /// No new parser dependency and no full snapshot copy. All omitted rows
    /// are independently replayable. Complex TUI streams fail closed.
    pub(in crate::terminal_host) fn mobile_line_checkpoint(
        &self,
        restore_bytes: usize,
    ) -> Option<Value> {
        let (first, second) = self.buffer.tail_slices(restore_bytes);
        let length = first.len() + second.len();
        let start_cursor = self.output_stream_bytes.saturating_sub(length as u64);
        if !self.mode_tracker.modes_at(start_cursor).is_default() {
            return None;
        }
        let (cols, rows) = self.current_dims;
        if !(MIN_BYTES..=MAX_BYTES).contains(&length)
            || !(20..=240).contains(&cols)
            || !(1..=120).contains(&rows)
        {
            return None;
        }
        let (bounds, last_printable) =
            certified_boundaries(first.iter().chain(second).copied(), cols)?;
        if bounds.len() <= INITIAL_ROWS + 1 {
            return None;
        }
        let cut = bounds[bounds.len() - INITIAL_ROWS];
        // REP and a subsequent combining character can depend on the most
        // recently printed character; it must belong to the retained tail.
        if last_printable <= cut || length - cut > MAX_PAGE_BYTES {
            return None;
        }
        let end = self.output_stream_range().1;
        let base = end.checked_sub(length as u64)?;
        let start = base + cut as u64;
        let ring_offset = self.buffer.len() - length;
        let (a, b) = self
            .buffer
            .range_slices(ring_offset + cut, self.buffer.len());
        let mut payload = self.attachment_metadata(false);
        payload["snapshotMode"] = json!("linePagedV1");
        payload["snapshotBase64"] = json!(encode_byte_slices(a, b));
        payload["lineHistory"] = json!({
            "instanceId": self.instance_id, "startCursor": base + bounds[0] as u64,
            "endCursor": end, "beforeCursor": start,
            "cols": cols, "rows": rows,
        });
        Some(payload)
    }

    pub(in crate::terminal_host) fn mobile_line_history_page(
        &self,
        client_id: u64,
        restore_bytes: usize,
        payload: &Value,
    ) -> HostResult<Value> {
        if !self.clients.contains(&client_id)
            || payload.get("sessionId").and_then(Value::as_str) != Some(self.id.as_str())
            || payload.get("tabId").and_then(Value::as_str) != Some(self.tab_id.as_str())
            || payload.get("workspaceId").and_then(Value::as_str)
                != Some(self.workspace_id.as_str())
        {
            return Err(HostError::state("Terminal history attachment unavailable"));
        }
        let invalid = || HostError::state("Terminal line history expired or invalid");
        let window = payload
            .get("window")
            .and_then(Value::as_object)
            .ok_or_else(invalid)?;
        let number = |key: &str| window.get(key).and_then(Value::as_u64).ok_or_else(invalid);
        let instance = number("instanceId")?;
        let start = number("startCursor")?;
        let end = number("endCursor")?;
        let cols = u16::try_from(number("cols")?).map_err(|_| invalid())?;
        let rows = number("rows")?;
        let before = payload
            .get("beforeCursor")
            .and_then(Value::as_u64)
            .ok_or_else(invalid)?;
        let (base, now) = self.output_stream_range();
        let (a, b) = self.buffer.tail_slices(restore_bytes);
        let available_start = now.saturating_sub((a.len() + b.len()) as u64);
        if instance != self.instance_id
            || start < base
            || start < available_start
            || start >= before
            || before >= end
            || end > now
            || end - start > MAX_BYTES as u64
            || !(20..=240).contains(&cols)
            || !(1..=120).contains(&rows)
        {
            return Err(invalid());
        }
        // Recording geometry is fixed at attachment, not the current PTY
        // size: the phone may resize after mounting its initial screen.
        let upper = (before - base) as usize;
        let lower = (start - base) as usize;
        let mut cut = upper;
        let mut lines = 0;
        while cut > lower && upper - cut < MAX_PAGE_BYTES {
            cut -= 1;
            if self.buffer.byte_at(cut) == Some(b'\n') {
                lines += 1;
                if lines > PAGE_ROWS {
                    cut += 1;
                    break;
                }
            }
        }
        if cut > lower && self.buffer.byte_at(cut - 1) != Some(b'\n') {
            while cut < upper && self.buffer.byte_at(cut) != Some(b'\n') {
                cut += 1;
            }
            cut += 1;
        }
        if cut >= upper || self.buffer.byte_at(upper - 1) != Some(b'\n') {
            return Err(invalid());
        }
        let (a, b) = self.buffer.range_slices(cut, upper);
        let (bounds, _) =
            certified_boundaries(a.iter().chain(b).copied(), cols).ok_or_else(invalid)?;
        if bounds.back().copied() != Some(upper - cut) || bounds.len() <= 1 {
            return Err(invalid());
        }
        let cursor = base + cut as u64;
        Ok(json!({
            "sessionId": self.id, "workspaceId": self.workspace_id, "tabId": self.tab_id,
            "window": window, "startCursor": cursor, "endCursor": before,
            "rowCount": bounds.len()-1, "hasEarlier": cursor > start,
            "encoding": "isolatedLinesV1", "dataBase64": encode_byte_slices(a,b),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scan(text: &[u8], cols: u16) -> bool {
        certified_boundaries(text.iter().copied(), cols).is_some()
    }
    #[test]
    fn only_independent_lines_are_certified() {
        assert!(scan(b"abc\r\n\x1b[31mred\x1b[0m\r\nlast", 80));
        for bad in [
            b"abc\n".as_slice(),
            b"abc\rnext",
            b"\x1b[2J",
            b"\x1b[?1049h",
            b"\x1b[31mred\r\n",
            b"\x1b[38;2;0;0;0mred\r\n",
            b"\x1b]52;c;aaa\x07",
            b"\x1b[",
            b"\xff",
        ] {
            assert!(!scan(bad, 80));
        }
        assert!(!scan(b"1234567890\r\n", 10));
    }
}
