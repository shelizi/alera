use super::blockers::has_working_phrase;
use super::composer::{row_has_non_muted_text, Composer};
use super::render::{parse, rows_plain};
use regex::Regex;
use std::sync::LazyLock;

/// What Codex shows between its status and the input for messages it holds.
const HELD_BY_CODEX: &[&str] = &["• Messages to be submitted", "• Queued follow-up"];

/// Such as `◦ Compacting context (29s • esc to interrupt)`. Codex removes the
/// row at the end of the turn, and shows a question instead of it.
pub(super) fn works(lines: &[String]) -> bool {
    static STATUS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[•◦] \S.* \((?:\d+h )?(?:\d+m )?\d+s • esc to interrupt\)(?: · .*)?$")
            .unwrap()
    });
    static CHOICE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*› \d+\. ").unwrap());
    let Some(status) = lines.iter().rposition(|line| STATUS.is_match(line)) else {
        return false;
    };
    lines[status + 1..].iter().all(|line| {
        let own = line.is_empty()
            || line.starts_with([' ', '›'])
            || HELD_BY_CODEX.iter().any(|held| line.starts_with(held));
        own && !CHOICE.is_match(line)
    })
}

/// Whether `raw` alone draws a whole empty input.
pub(super) fn redraws_empty_composer(raw: &str, cols: u16, rows: u16) -> bool {
    parse(raw.as_bytes(), (cols, rows))
        .is_some_and(|terminal| composer(terminal.screen(), cols, false).is_some())
}

fn footer_matches(bottom_plain: &str) -> bool {
    static FOOTER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\? for shortcuts(?: ⚠ \d+ warnings? · f2 to view)?$").unwrap()
    });
    FOOTER.is_match(bottom_plain) || has_working_phrase(bottom_plain)
}

pub(super) fn composer(screen: &vt100::Screen, cols: u16, allow_draft: bool) -> Option<Composer> {
    let (row, col) = screen.cursor_position();
    let line = screen.rows(0, cols).nth(usize::from(row))?;
    let trimmed = line.trim();
    let bottom_plain = rows_plain(screen, cols, row, screen.size().0, None);
    if !footer_matches(&bottom_plain) {
        return None;
    }
    let found = |has_draft| Composer {
        guard_top: row.saturating_sub(2),
        top: row,
        prompt_row: row,
        allow_agy_auto_approved: false,
        has_draft,
    };
    if col == 2 && trimmed.eq_ignore_ascii_case("› Ask Codex to do anything") {
        return Some(found(false));
    }
    if !allow_draft || col < 2 || row.saturating_add(1) >= screen.size().0 {
        return None;
    }
    if screen.cell(row, 0)?.contents() != "›" {
        return None;
    }
    let gap = screen.cell(row, 1)?.contents();
    if !gap.is_empty() && !gap.chars().all(|ch| ch.is_whitespace() || ch == '\u{a0}') {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("› Ask Codex to do anything")
        || !row_has_non_muted_text(screen, row, cols, 2, true)
    {
        return None;
    }
    Some(found(true))
}
