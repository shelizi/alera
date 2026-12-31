//! A looser reading for a model switch: only the line with the cursor, the same
//! for every Agent.
use super::composer::row_has_non_muted_text;
use super::render::parse;
use super::AgentScreen;

const KNOWN_PLACEHOLDERS: &[&str] = &[
    "ask codex to do anything",
    "type a message",
    "write a message",
    "send a message",
    "type /help",
    "try \"",
    "ask anything",
    "enter a prompt",
    "ask devin to",
];

fn extract_prompt_text(line: &str) -> Option<&str> {
    // A box around the input, like the one of Grok, may begin in any column.
    let inner = line.trim();
    let inner = inner.strip_prefix('│').unwrap_or(inner);
    let inner = inner.strip_suffix('│').unwrap_or(inner).trim();
    // Devin has a mark of its own.
    for marker in ["❯", "›", ">", "❭"] {
        if let Some(rest) = inner.strip_prefix(marker) {
            // Require whitespace after marker (or end of line) so HTML/quotes
            // are not mistaken for a composer prompt.
            if rest.is_empty() {
                return Some("");
            }
            if rest.starts_with(char::is_whitespace) {
                return Some(rest.trim());
            }
        }
    }
    None
}

/// Whether all that follows the input mark is drawn grey, as Agents draw their
/// placeholders. False when that cannot be told.
fn is_grey_after_mark(screen: &vt100::Screen, row: u16, cols: u16) -> bool {
    let written = |col: u16| {
        screen
            .cell(row, col)
            .map(|cell| cell.contents())
            .filter(|text| !text.trim().is_empty())
    };
    let Some(mark) = (0..cols).find(|&col| written(col).is_some_and(|text| text != "│")) else {
        return false;
    };
    // The right edge of a box around the input is not part of what it holds.
    let end = (0..cols)
        .rev()
        .find(|&col| written(col).is_some())
        .filter(|&col| written(col) == Some("│"))
        .unwrap_or(cols);
    !row_has_non_muted_text(screen, row, end, mark + 1, true)
}

/// `EmptyComposer`, `UserText`, or `Unknown` when no input is seen there.
pub(in crate::terminal_host::server) fn cursor_line_input(
    raw: &[u8],
    dims: (u16, u16),
) -> AgentScreen {
    let Some(parser) = parse(raw, dims) else {
        return AgentScreen::Unknown;
    };
    let screen = parser.screen();
    let (cursor_row, _) = screen.cursor_position();
    let Some(line) = screen.rows(0, dims.0).nth(usize::from(cursor_row)) else {
        return AgentScreen::Unknown;
    };
    let Some(content) = extract_prompt_text(&line) else {
        return AgentScreen::Unknown;
    };
    let lower = content.to_ascii_lowercase();
    // The user can type the words a placeholder begins with. Only the grey
    // drawing tells the two apart, so anything else counts as typed.
    let placeholder = || {
        KNOWN_PLACEHOLDERS.iter().any(|p| lower.starts_with(p))
            && is_grey_after_mark(screen, cursor_row, dims.0)
    };
    if content.is_empty() || placeholder() {
        AgentScreen::EmptyComposer
    } else {
        AgentScreen::UserText
    }
}
