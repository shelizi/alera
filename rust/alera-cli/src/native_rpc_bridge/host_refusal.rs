//! Why the Host refused, for the few pages that show it. Every other request of
//! the relay gets fixed words, never what the Host wrote.
use super::external_agent_methods;
use crate::runtime_host_client::MultiplexError;

const MAX_ERROR_CHARS: usize = 600;

/// The Host words why another computer could not be reached, or why a change of
/// external access was refused, and nothing else says which reason it was. A
/// secret is taken out of the words, in case the Host ever quotes what it was
/// given.
pub(super) fn shown(method: &str, secret: Option<&str>, error: &MultiplexError) -> Option<String> {
    if !method.starts_with("peerHosts.") && external_agent_methods::method_name(method).is_none() {
        return None;
    }
    let MultiplexError::HostRejected { message, .. } = error else {
        return None;
    };
    let message = match secret {
        Some(secret) if !secret.is_empty() => message.replace(secret, "…"),
        _ => message.clone(),
    };
    Some(message.chars().take(MAX_ERROR_CHARS).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rejected(message: &str) -> MultiplexError {
        MultiplexError::HostRejected {
            message: message.into(),
            code: None,
            elapsed_ms: 0,
        }
    }

    #[test]
    fn a_refusal_never_repeats_a_secret() {
        let error = rejected("bad value fake-secret");
        assert_eq!(
            shown("connector.setSecret", Some("fake-secret"), &error).as_deref(),
            Some("bad value …")
        );
    }

    #[test]
    fn only_the_pairing_and_external_agent_pages_see_the_words_of_the_host() {
        let error = rejected("why");
        for method in ["peerHosts.connect", "external.setAccess", "connector.test"] {
            assert_eq!(shown(method, None, &error).as_deref(), Some("why"));
        }
        for method in ["peerAccess.status", "project.list", "account.status"] {
            assert_eq!(shown(method, None, &error), None);
        }
        let timeout = MultiplexError::Timeout { elapsed_ms: 1 };
        assert_eq!(shown("peerHosts.connect", None, &timeout), None);
    }
}
