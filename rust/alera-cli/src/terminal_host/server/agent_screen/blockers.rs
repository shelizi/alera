//! Words on the screen that mean the Agent waits for the user or works.
use super::{AgentScreen, Question};
use crate::terminal_host::server::quota_screen::has_quota_menu;

pub(in crate::terminal_host::server) const HOOK_REVIEW_PHRASES: &[&str] = &[
    "hooks need review",
    "hooks are new or changed",
    "review hooks",
];
pub(in crate::terminal_host::server) const TRUST_PHRASES: &[&str] = &[
    "trust this",
    "trust the contents",
    "trust the authors",
    "trust files",
    "trust the files",
    "folder trust",
];
pub(in crate::terminal_host::server) const LOGIN_PHRASES: &[&str] = &[
    "sign in",
    "sign-in",
    "log in",
    "login",
    "authenticate",
    "authentication",
    "api key",
    "authorize",
];
pub(in crate::terminal_host::server) const CONFIRM_PHRASES: &[&str] = &[
    "confirm",
    "permission required",
    "grant permission",
    "allow ",
    "do you ",
    "would you ",
    "press enter",
    "yes/no",
    "y/n",
    "accept ",
    "continue?",
    "select an option",
];

const WORKING_PHRASES: &[&str] = &[
    "esc to interrupt",
    "esc to cancel",
    "starting session",
    "loading:",
];

const ADJACENT_MENU_PHRASES: &[&str] = &[
    "↑/↓",
    "↑↓",
    "enter confirm",
    "enter to confirm",
    "enter to select",
    "select an option",
    "yes/no",
    "y/n",
    "› 1.",
    "> 1.",
    "❯ 1.",
    "permission required",
    "grant permission",
];

pub(super) fn has_working_phrase(plain: &str) -> bool {
    WORKING_PHRASES.iter().any(|word| plain.contains(word))
}

/// The question or menu that `plain` names.
pub(super) fn scan(agent: &str, plain: &str, allow_agy_auto_approved: bool) -> Option<AgentScreen> {
    let has = |words: &[&str]| words.iter().any(|word| plain.contains(word));
    if has(HOOK_REVIEW_PHRASES) {
        return Some(AgentScreen::Asking(Question::HooksReview));
    }
    if has(TRUST_PHRASES) {
        return Some(AgentScreen::Asking(Question::Trust));
    }
    if has(LOGIN_PHRASES) {
        return Some(AgentScreen::Asking(Question::SignIn));
    }
    if has_quota_menu(plain) {
        return Some(AgentScreen::QuotaMenu);
    }
    let approve_text = if agent == "agy" && allow_agy_auto_approved {
        plain
            .replace("always-approve", "")
            .replace("auto-approved", "")
    } else {
        plain.replace("always-approve", "")
    };
    (has(CONFIRM_PHRASES) || approve_text.contains("approve"))
        .then_some(AgentScreen::Asking(Question::Confirm))
}

// Guard the two rows immediately above a verified composer without blocking
// ordinary prior conversation prose that mentions `?`, `approve`, `sign in`,
// `rate limit`, `trust this`, code box borders, or non-English text.
pub(super) fn scan_adjacent(plain: &str) -> Option<AgentScreen> {
    if HOOK_REVIEW_PHRASES.iter().any(|word| plain.contains(word)) {
        return Some(AgentScreen::Asking(Question::HooksReview));
    }
    if has_quota_menu(plain) {
        return Some(AgentScreen::QuotaMenu);
    }
    if ADJACENT_MENU_PHRASES
        .iter()
        .any(|word| plain.contains(word))
    {
        return Some(AgentScreen::Asking(Question::Confirm));
    }
    has_working_phrase(plain).then_some(AgentScreen::Working)
}
