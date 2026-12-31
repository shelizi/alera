use super::blockers::has_working_phrase;
use super::composer::{between_rules, Composer};

pub(super) fn composer(screen: &vt100::Screen, cols: u16, allow_draft: bool) -> Option<Composer> {
    let found = between_rules(screen, cols, "❯", true, allow_draft)?;
    let footer = &found.footer;
    (footer.contains("shift+tab to cycle")
        || footer.contains("for agents")
        || has_working_phrase(footer))
    .then(|| found.composer())
}
