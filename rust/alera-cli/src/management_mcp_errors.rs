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
    let inside = text.contains(['\n', '\\'])
        || [
            "://", ":/", " /", "\"/", "'/", "(/", "::", "database", "sqlite", "os error", "(code:", "panicked",
        ]
        .iter()
        .any(|sign| lower.contains(sign));
    if text.is_empty() || !sentence || inside {
        return None;
    }
    let safe = redact(text);
    let terminated = safe.ends_with(['.', '!', '?']);
    let limit = if terminated { LONGEST } else { LONGEST - 1 };
    let truncated = safe.chars().count() > limit;
    let visible = if truncated {
        let mut visible: String = safe.chars().take(LONGEST - 1).collect();
        visible.push('…');
        visible
    } else {
        safe
    };
    let end = if truncated || visible.ends_with(['.', '!', '?']) {
        ""
    } else {
        "."
    };
    Some(format!("{visible}{end}"))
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
    fn a_long_safe_reason_is_shortened_and_still_shown() {
        let prefix = "The Agent refused this request: ";
        let long = format!(
            "{prefix}{}",
            "x".repeat(LONGEST + 2 - prefix.chars().count())
        );
        let shown = reason(&long).unwrap();
        assert!(shown.chars().count() <= LONGEST);
        assert!(shown.ends_with('…'));
        assert!(!refused(&long).starts_with(NO_REASON));

        let exact = format!(
            "{prefix}{}",
            "x".repeat(LONGEST - prefix.chars().count())
        );
        let exact = reason(&exact).unwrap();
        assert!(exact.chars().count() <= LONGEST);
        assert!(exact.ends_with('…'));
    }

    #[test]
    fn sensitive_content_after_the_visible_limit_stays_hidden() {
        let long = format!(
            "The Agent refused this request: {} database details",
            "safe reason ".repeat(50)
        );
        assert!(reason(&long).is_none());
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
