use regex::Regex;
use std::sync::LazyLock;

const MAX_CELLS: usize = 128 * 1024;

/// The screen that `raw` draws. None when the size cannot be read, which never
/// means an empty screen.
pub(in crate::terminal_host::server) fn parse(
    raw: &[u8],
    (cols, rows): (u16, u16),
) -> Option<vt100::Parser> {
    if cols == 0 || rows == 0 || usize::from(cols) * usize::from(rows) > MAX_CELLS {
        return None;
    }
    let mut terminal = vt100::Parser::new(rows, cols, 0);
    terminal.process(raw);
    Some(terminal)
}

/// The rows from `start` to before `end_exclusive` as one line of lower case
/// words.
pub(in crate::terminal_host::server) fn rows_plain(
    screen: &vt100::Screen,
    cols: u16,
    start: u16,
    end_exclusive: u16,
    skip_row: Option<u16>,
) -> String {
    if start >= end_exclusive {
        return String::new();
    }
    screen
        .rows(0, cols)
        .enumerate()
        .skip(usize::from(start))
        .take(usize::from(end_exclusive - start))
        .filter(|(idx, _)| skip_row.map(usize::from) != Some(*idx))
        .map(|(_, line)| line)
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether `raw` ends in the middle of a sequence or of a synchronized paint.
pub(in crate::terminal_host::server) fn incomplete_paint(raw: &str) -> bool {
    static PARTIAL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\x1b(?:\[[0-?]*[ -/]*|\][^\x07\x1b]*)?\z").unwrap());
    PARTIAL.is_match(raw)
        || raw
            .rsplit_once("\x1b[?2026h")
            .is_some_and(|(_, tail)| !tail.contains("\x1b[?2026l"))
}
