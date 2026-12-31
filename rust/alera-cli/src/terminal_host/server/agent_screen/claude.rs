use super::blockers::has_working_phrase;
use super::composer::{between_rules, is_rule, Composer};

const STOP_KEY: &str = "esc to interrupt";

/// The last row of Claude Code is its own, below the input. A question takes
/// the place of both.
pub(super) fn works(lines: &[String]) -> bool {
    let Some(last) = lines.iter().rposition(|line| !line.is_empty()) else {
        return false;
    };
    let below_input = last
        .checked_sub(1)
        .is_some_and(|above| lines[above].is_empty() || is_rule(&lines[above]));
    below_input && lines[last].split(" · ").any(|part| part.trim() == STOP_KEY)
}

pub(super) fn composer(screen: &vt100::Screen, cols: u16, allow_draft: bool) -> Option<Composer> {
    let found = between_rules(screen, cols, "❯", true, allow_draft)?;
    let footer = &found.footer;
    (footer.contains("shift+tab to cycle")
        || footer.contains("for agents")
        || has_working_phrase(footer))
    .then(|| found.composer())
}
