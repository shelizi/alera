//! What a Bot reads when a management request failed: the reason of the Host,
//! or that nobody could be asked.

use crate::runtime_host_client::HostRefusal;
use crate::terminal_host::diagnostics::redaction::redact;

pub(crate) const NOT_RUNNING: &str =
    "Alera cannot be reached, so nothing was asked. Try again when it runs.";
const NO_REASON: &str = "Alera refused the request without a reason that can be shown.";
const LOOK_FIRST: &str =
    "Refresh the exact management state before retrying; never assume a proposed action was applied.";
const NO_ANSWER: &str = "Alera did not answer. The request may have been carried out.";
const LONGEST: usize = 400;

pub(crate) fn explain(error: &anyhow::Error) -> String {
    let Some(HostRefusal { reason: message, .. }) = error.downcast_ref() else {
        let text = error.to_string();
        return match text.as_str() {
            NOT_RUNNING | crate::mcp::HOST_LEFT => text,
            _ => format!("{NO_ANSWER} {LOOK_FIRST}"),
        };
    };
    match reason(message) {
        Some(reason) => format!("Alera refused the request: {reason} {LOOK_FIRST}"),
        None => format!("{NO_REASON} {LOOK_FIRST}"),
    }
}

/// The sentence the Host wrote for the caller. Errors of the database, of
/// files and of other programs reach the same field, and stay inside.
pub(crate) fn reason(message: &str) -> Option<String> {
    let message = message.trim();
    let (text, checked) = match message.strip_prefix("FormatException: ") {
        Some(text) => (text, true),
        None => (message, false),
    };
    let sentence = checked || text.starts_with(|first: char| first.is_ascii_uppercase());
    let lower = text.to_ascii_lowercase();
    let inside = text.len() > LONGEST
        || text.contains(['\n', '\\'])
        || [
            "://", ":/", " /", "\"/", "'/", "(/", "::", "database", "sqlite", "os error", "(code:", "panicked",
        ]
        .iter()
        .any(|sign| lower.contains(sign));
    if text.is_empty() || !sentence || inside {
        return None;
    }
    let end = if text.ends_with(['.', '!', '?']) {
        ""
    } else {
        "."
    };
    Some(format!("{}{end}", redact(text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(message: &str) -> String {
        explain(&HostRefusal { reason: message.into(), conflict: None }.into())
    }

    #[test]
    fn the_reason_of_the_host_is_passed_on() {
        let busy = "Another worker is active in this workspace. Choose another one or wait.";
        assert!(refused(busy).contains(busy));
        assert!(refused("Bot not found").contains("refused the request: Bot not found. "));
        let wrong = refused("FormatException: missing field `workspaceId`");
        assert!(wrong.contains("missing field `workspaceId`."));
        assert!(!refused("Wrong token=abcdef123456 here").contains("abcdef123456"));
    }

    #[test]
    fn what_is_inside_the_host_stays_there() {
        for message in [
            "error returned from database: (code: 1) no such table: rooms",
            "Failed to open C:\\Users\\someone\\runtime.sqlite",
            "Failed to read /home/someone/.config",
            "The system cannot find the file specified. (os error 2)",
            "runtime host request failed",
            "Two\nlines",
            "",
        ] {
            let shown = refused(message);
            assert!(shown.starts_with(NO_REASON), "{message}: {shown}");
        }
    }

    #[test]
    fn a_host_that_did_not_answer_refused_nothing() {
        let gone = explain(&anyhow::anyhow!("runtime host closed the connection"));
        assert!(gone.starts_with(NO_ANSWER) && !gone.contains("refused"));
        assert_eq!(explain(&anyhow::anyhow!(NOT_RUNNING)), NOT_RUNNING);
        let left = anyhow::anyhow!(crate::mcp::HOST_LEFT);
        assert_eq!(explain(&left), crate::mcp::HOST_LEFT);
    }
}
