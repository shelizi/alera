//! Pure rules: parameters, scopes, redirect addresses and lifetimes.
use std::collections::HashMap;
use url::{Host, Url};

pub(super) const SCOPE_READ: &str = "alera.read";
pub(super) const SCOPE_WRITE: &str = "alera.write";
pub(super) const SCOPE_OFFLINE: &str = "offline_access";

pub(super) const REQUEST_SECONDS: i64 = 10 * 60;
pub(super) const CODE_SECONDS: i64 = 5 * 60;
pub(super) const REFRESH_IDLE_SECONDS: i64 = 30 * 86400;
pub(super) const GRANT_ABSOLUTE_SECONDS: i64 = 365 * 86400;

const MAX_PARAMETERS: usize = 24;
const MAX_VALUE: usize = 2048;
const MAX_REDIRECTS: usize = 5;

/// A repeated parameter would let two parsers see two different requests.
pub(super) fn parameters(raw: &[u8]) -> Option<HashMap<String, String>> {
    let mut result = HashMap::new();
    for (name, value) in url::form_urlencoded::parse(raw) {
        if result.len() >= MAX_PARAMETERS || name.len() > 64 || value.len() > MAX_VALUE {
            return None;
        }
        if result
            .insert(name.into_owned(), value.into_owned())
            .is_some()
        {
            return None;
        }
    }
    Some(result)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Scope {
    pub(super) write: bool,
}
impl Scope {
    /// Writing includes reading, so a grant is one of two scope strings.
    pub(super) fn as_str(self) -> &'static str {
        if self.write {
            "alera.read alera.write"
        } else {
            SCOPE_READ
        }
    }
}

/// An absent scope means read only. Unknown scopes are refused.
pub(super) fn parse_scope(value: Option<&str>) -> Option<Scope> {
    let mut write = false;
    for scope in value.unwrap_or_default().split(' ') {
        match scope {
            "" | SCOPE_READ | SCOPE_OFFLINE => {}
            SCOPE_WRITE => write = true,
            _ => return None,
        }
    }
    Some(Scope { write })
}

/// HTTPS, or HTTP on this computer for tests. Compared later as exact text.
pub(super) fn valid_redirect_uri(value: &str) -> bool {
    if value.len() > 512 || value.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    let loopback = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(host)) => host == "localhost",
        None => false,
    };
    url.host().is_some()
        && (url.scheme() == "https" || (url.scheme() == "http" && loopback))
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

pub(super) fn valid_redirect_list(values: &[String]) -> bool {
    !values.is_empty()
        && values.len() <= MAX_REDIRECTS
        && values.iter().all(|value| valid_redirect_uri(value))
}

pub(super) fn valid_client_name(value: &str) -> bool {
    !value.trim().is_empty()
        && value.trim() == value
        && value.len() <= 80
        && !value.chars().any(char::is_control)
}

/// Adds the answer of the authorization server to a registered redirect URI.
pub(super) fn redirect_target(uri: &str, answer: &[(&str, Option<&str>)]) -> Option<String> {
    let mut url = Url::parse(uri).ok()?;
    {
        let mut query = url.query_pairs_mut();
        for (name, value) in answer {
            if let Some(value) = value {
                query.append_pair(name, value);
            }
        }
    }
    Some(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_parameters_are_refused() {
        assert!(parameters(b"a=1&b=2").is_some());
        assert!(parameters(b"client_id=a&client_id=b").is_none());
    }

    #[test]
    fn scopes_are_read_or_write() {
        assert_eq!(parse_scope(None), Some(Scope { write: false }));
        assert_eq!(
            parse_scope(Some("alera.write offline_access")),
            Some(Scope { write: true })
        );
        assert_eq!(parse_scope(Some("alera.read admin")), None);
    }

    #[test]
    fn redirect_addresses_are_https_or_loopback() {
        assert!(valid_redirect_uri(
            "https://chatgpt.com/connector_platform_oauth_redirect"
        ));
        assert!(valid_redirect_uri("http://127.0.0.1:4000/callback"));
        for value in [
            "http://example.com/callback",
            "https://user@example.com/",
            "https://example.com/#fragment",
            "custom://callback",
            "https://example.com/a b",
        ] {
            assert!(!valid_redirect_uri(value), "{value}");
        }
    }
}
