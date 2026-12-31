//! Finds the input of an Agent. Each Agent program has its own file that says
//! what its input looks like.
use super::{agy, claude, codex, copilot, devin, grok};

pub(super) struct Composer {
    /// The first of the rows above the input that are checked for a menu.
    pub(super) guard_top: u16,
    pub(super) top: u16,
    pub(super) prompt_row: u16,
    pub(super) allow_agy_auto_approved: bool,
    pub(super) has_draft: bool,
}

/// None when no input is seen, or when it holds text and `allow_draft` is off.
pub(super) fn find(
    agent: &str,
    screen: &vt100::Screen,
    cols: u16,
    allow_draft: bool,
) -> Option<Composer> {
    match agent {
        "agy" => agy::composer(screen, cols, allow_draft),
        "claude" => claude::composer(screen, cols, allow_draft),
        "codex" => codex::composer(screen, cols, allow_draft),
        "copilot" => copilot::composer(screen, cols, allow_draft),
        "devin" => devin::composer(screen, cols, allow_draft),
        "grok" => grok::composer(screen, cols, allow_draft),
        _ => None,
    }
}

/// An input between two rules, with the row below them.
pub(super) struct Ruled {
    row: u16,
    /// In lower case.
    pub(super) footer: String,
    has_draft: bool,
}

impl Ruled {
    pub(super) fn composer(&self) -> Composer {
        let top = self.row - 1;
        Composer {
            guard_top: top.saturating_sub(2),
            top,
            prompt_row: self.row,
            allow_agy_auto_approved: false,
            has_draft: self.has_draft,
        }
    }
}

pub(super) fn between_rules(
    screen: &vt100::Screen,
    cols: u16,
    glyph: &str,
    allow_placeholder: bool,
    allow_draft: bool,
) -> Option<Ruled> {
    let (row, col) = screen.cursor_position();
    let col_ok = if allow_draft { col >= 2 } else { col == 2 };
    if !col_ok || row == 0 || row.saturating_add(2) >= screen.size().0 {
        return None;
    }
    if !is_rule_row(screen, row - 1, cols) || !is_rule_row(screen, row + 1, cols) {
        return None;
    }
    if screen.cell(row, 0)?.contents() != glyph {
        return None;
    }
    let gap = screen.cell(row, 1)?.contents();
    if !gap.is_empty() && !gap.chars().all(|ch| ch.is_whitespace() || ch == '\u{a0}') {
        return None;
    }
    let has_draft = row_has_non_muted_text(screen, row, cols, 2, allow_placeholder);
    if has_draft && !allow_draft {
        return None;
    }
    if !has_draft && col != 2 {
        return None;
    }
    let footer = screen
        .rows(0, cols)
        .nth(usize::from(row + 2))?
        .trim()
        .to_ascii_lowercase();
    Some(Ruled {
        row,
        footer,
        has_draft,
    })
}

fn is_rule_row(screen: &vt100::Screen, row: u16, cols: u16) -> bool {
    screen
        .rows(0, cols)
        .nth(usize::from(row))
        .is_some_and(|line| is_rule(&line))
}

/// One of the lines Agents draw around their input.
pub(in crate::terminal_host::server) fn is_rule(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.chars().count() >= 20 && trimmed.chars().all(|ch| ch == '─')
}

fn is_muted_placeholder_cell(cell: &vt100::Cell) -> bool {
    cell.dim() || matches!(cell.fgcolor(), vt100::Color::Idx(8 | 238..=248))
}

pub(super) fn row_has_non_muted_text(
    screen: &vt100::Screen,
    row: u16,
    cols: u16,
    start_col: u16,
    allow_placeholder: bool,
) -> bool {
    for c in start_col..cols {
        let Some(cell) = screen.cell(row, c) else {
            continue;
        };
        let text = cell.contents();
        if text.is_empty() || text.chars().all(|ch| ch.is_whitespace() || ch == '\u{a0}') {
            continue;
        }
        if !allow_placeholder || !is_muted_placeholder_cell(cell) {
            return true;
        }
    }
    false
}
