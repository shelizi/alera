use super::blockers::has_working_phrase;
use super::composer::{between_rules, Composer};

pub(super) fn composer(screen: &vt100::Screen, cols: u16, allow_draft: bool) -> Option<Composer> {
    let found = between_rules(screen, cols, ">", true, allow_draft)?;
    let footer = &found.footer;
    ((footer.starts_with("? for shortcuts") && footer.contains(" · "))
        || has_working_phrase(footer))
    .then(|| Composer {
        allow_agy_auto_approved: true,
        ..found.composer()
    })
}
