//! Reads what the screen of an Agent terminal shows, for everyone who wants to
//! type into one. There is one kind of answer, and `Unknown` never allows
//! typing.

mod agy;
mod blockers;
mod claude;
mod codex;
mod composer;
mod copilot;
mod cursor_line;
mod devin;
mod grok;
mod reading;
mod render;
mod status;

pub(super) use blockers::{CONFIRM_PHRASES, HOOK_REVIEW_PHRASES, LOGIN_PHRASES, TRUST_PHRASES};
pub(super) use composer::is_rule;
pub(super) use cursor_line::cursor_line_input;
pub(super) use reading::{blocker, idle_prompt, stopped_worker, work};
#[cfg(test)]
pub(super) use render::incomplete_paint;
pub(super) use render::{parse, rows_plain};
pub(super) use status::latest_status;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AgentScreen {
    EmptyComposer,
    UserText,
    Working,
    Asking(Question),
    QuotaMenu,
    /// It cannot be told. Nothing may be typed.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Question {
    HooksReview,
    Trust,
    SignIn,
    Confirm,
}

#[cfg(test)]
mod tests;
