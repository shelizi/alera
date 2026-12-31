use super::blockers::has_working_phrase;
use super::composer::{between_rules, Composer};

pub(super) fn composer(screen: &vt100::Screen, cols: u16, allow_draft: bool) -> Option<Composer> {
    // Its placeholder is not told apart from typed text.
    let found = between_rules(screen, cols, "❯", false, allow_draft)?;
    let footer = &found.footer;
    ((footer.contains("open sidebar") || footer.contains("/ commands"))
        || has_working_phrase(footer))
    .then(|| found.composer())
}
