use super::composer::Composer;
use super::render::rows_plain;
use regex::Regex;
use std::sync::LazyLock;

pub(super) fn composer(screen: &vt100::Screen, cols: u16, allow_draft: bool) -> Option<Composer> {
    empty(screen, cols).or_else(|| allow_draft.then(|| draft(screen, cols)).flatten())
}

fn draft(screen: &vt100::Screen, cols: u16) -> Option<Composer> {
    static DRAFT_BOX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)┌─+(?:\s+─+)*┐ │ > +(\S.*?) │ └─+(?:\s+─+)* grok \d+\.\d+ \([a-z]+\) · always-approve ─┘ (?:grok build \d+\.\d+\.\d+|esc to interrupt|esc to cancel|starting session|loading:)$").unwrap()
    });
    let (row, col) = screen.cursor_position();
    let rows = screen.size().0;
    if col < 6 || row.saturating_add(5) != rows {
        return None;
    }
    boxed(screen, cols, &DRAFT_BOX, true)
}

fn empty(screen: &vt100::Screen, cols: u16) -> Option<Composer> {
    // A capture can begin midway through a wrapped row. Match the adjacent
    // box edges across wraps, with no typed text between the prompt and edge.
    static BOX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)┌─+(?:\s+─+)*┐ │ > │ └─+(?:\s+─+)* grok \d+\.\d+ \([a-z]+\) · always-approve ─┘ (?:grok build \d+\.\d+\.\d+|esc to interrupt|esc to cancel|starting session|loading:)$").unwrap()
    });
    let (row, col) = screen.cursor_position();
    let rows = screen.size().0;
    if col != 6 || row.saturating_add(5) != rows {
        return None;
    }
    boxed(screen, cols, &BOX, false)
}

fn boxed(screen: &vt100::Screen, cols: u16, pattern: &Regex, has_draft: bool) -> Option<Composer> {
    let (row, _) = screen.cursor_position();
    let rows = screen.size().0;
    let top = (row.saturating_sub(6)..=row).rev().find(|&candidate| {
        screen
            .rows(0, cols)
            .nth(usize::from(candidate))
            .is_some_and(|line| line.contains('┌'))
    })?;
    let box_plain = rows_plain(screen, cols, top, rows, None);
    pattern.is_match(&box_plain).then(|| Composer {
        guard_top: top.saturating_sub(2),
        top,
        prompt_row: row,
        allow_agy_auto_approved: false,
        has_draft,
    })
}
