use anyhow::{anyhow, Result};
use url::{Host, Url};

pub(crate) const DEFAULT_ORIGIN: &str = "https://api.alera.build";
pub(crate) const SERVER_ORIGIN_KEY: &str = "cloud.server.origin.v1";
pub(crate) const PRIVATE_CLOUD_CONSENT_KEY: &str = "cloud.private.consent-origin.v1";

/// Legacy remote-access settings never imply consent to connect to a cloud.
pub(crate) fn private_cloud_allowed(origin: &str, consent: Option<&str>) -> bool {
    consent == Some(origin) && is_private_cloud_origin(origin)
}

pub(crate) fn is_private_cloud_origin(origin: &str) -> bool {
    normalize_cloud_origin(origin).is_ok_and(|canonical| canonical == origin)
        && Url::parse(origin).is_ok_and(|url| !is_upstream(&url))
}

/// Canonical origin, not an arbitrary URL/path. Use the same value for
/// credential namespace, HTTP requests and Relay issuer/JWKS selection.
pub(crate) fn normalize_cloud_origin(value: &str) -> Result<String> {
    let value = value.trim();
    anyhow::ensure!(
        value.len() <= 2048
            && !value
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || c == '\\'),
        "invalid cloud server URL"
    );
    let url = Url::parse(value).map_err(|_| anyhow!("Cloud server must be an absolute URL"))?;
    // Normalization also accepts the disabled upstream sentinel for local
    // settings. Network transports must use the private-only validator below.
    anyhow::ensure!(
        url.scheme() == "https" || (url.scheme() == "http" && is_loopback(&url)),
        "Cloud server must use HTTPS or loopback HTTP"
    );
    anyhow::ensure!(
        url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && !value.split_once("://").is_some_and(|(_, tail)| tail
                .split('/')
                .next()
                .is_some_and(|authority| authority.contains('@')))
            && url.query().is_none()
            && url.fragment().is_none()
            && url.path() == "/"
            && url.port_or_known_default().is_some_and(|p| p != 0),
        "Cloud server must be an origin without credentials, path, query or fragment"
    );
    Ok(url.origin().ascii_serialization())
}

pub(crate) fn configured_cloud_origin(
    saved: Option<&str>,
    environment: Option<&str>,
) -> Result<String> {
    normalize_cloud_origin(environment.or(saved).unwrap_or(DEFAULT_ORIGIN))
}

fn is_loopback(parsed: &Url) -> bool {
    match parsed.host() {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

fn is_upstream(parsed: &Url) -> bool {
    let host = parsed.host_str().unwrap_or("").trim_end_matches('.').to_ascii_lowercase();
    host == "alera.build" || host.ends_with(".alera.build")
}

/// An explicit HTTPS deployment (or loopback for local development) is
/// required. Never permit the upstream Cloud, URL credentials, or fragments.
pub(crate) fn validate_cloud_base_url(base_url: &str) -> Result<()> {
    let parsed = Url::parse(base_url)
        .map_err(|_| anyhow!("ALERA_CLOUD_URL must be an absolute URL"))?;
    anyhow::ensure!(
        parsed.host().is_some() && !is_upstream(&parsed)
            && parsed.username().is_empty() && parsed.password().is_none()
            && parsed.query().is_none() && parsed.fragment().is_none(),
        "A self-hosted Cloud endpoint is required; upstream Cloud and embedded credentials are disabled"
    );
    match parsed.scheme() {
        "https" => Ok(()),
        "http" if is_loopback(&parsed) => Ok(()),
        _ => Err(anyhow!("ALERA_CLOUD_URL must use HTTPS or a loopback HTTP origin")),
    }
}

pub(crate) fn canonical_cloud_base_url(base_url: &str) -> Result<String> {
    validate_cloud_base_url(base_url)?;
    normalize_cloud_origin(base_url)
}

/// Missing or rejected deployment settings must never prevent local startup.
pub(crate) fn configured_cloud_base_url() -> Option<String> {
    let configured = std::env::var("ALERA_CLOUD_URL").ok()?;
    if configured.trim().is_empty() {
        return None;
    }
    match canonical_cloud_base_url(configured.trim()) {
        Ok(url) => Some(url),
        Err(_) => {
            tracing::warn!("Cloud disabled: ALERA_CLOUD_URL is not an allowed self-hosted endpoint");
            None
        }
    }
}

pub(crate) fn relay_matches_cloud_origin(base_url: &str, relay_url: &str) -> Result<()> {
    validate_cloud_base_url(base_url)?;
    let base = Url::parse(base_url)?;
    let relay = Url::parse(relay_url)?;
    let expected_scheme = if base.scheme() == "https" { "wss" } else { "ws" };
    anyhow::ensure!(
        relay.scheme() == expected_scheme
            && relay.host() == base.host()
            && relay.port_or_known_default() == base.port_or_known_default()
            && !is_upstream(&relay)
            && relay.username().is_empty() && relay.password().is_none()
            && relay.query().is_none() && relay.fragment().is_none(),
        "Relay grant must use the configured self-hosted Cloud origin"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_origin_normalization_and_precedence() {
        assert_eq!(
            normalize_cloud_origin(" HTTPS://EXAMPLE.TEST:443/ ").unwrap(),
            "https://example.test"
        );
        assert_eq!(
            normalize_cloud_origin("http://[::1]:6769/").unwrap(),
            "http://[::1]:6769"
        );
        for value in [
            "https://example.test/api",
            "https://user@example.test",
            "https://@example.test",
            "https://example.test/?x=1",
            "https://example.test/#x",
            "http://192.168.1.10",
            "https://example.test:0",
            "https://example.test\\evil",
        ] {
            assert!(normalize_cloud_origin(value).is_err(), "{value}");
        }
        assert_eq!(configured_cloud_origin(None, None).unwrap(), DEFAULT_ORIGIN);
        assert_eq!(
            configured_cloud_origin(Some("https://a.test"), Some("https://b.test/")).unwrap(),
            "https://b.test"
        );
        assert!(configured_cloud_origin(Some("https://a.test"), Some("invalid")).is_err());
    }

    #[test]
    fn self_hosted_cloud_rejects_upstream_and_ambiguous_origins() {
        for base_url in [
            "", "http://localhost.example.com", "http://127.0.0.1.example.com",
            "https://api.alera.build", "https://api.alera.build.",
            "https://relay.alera.build", "https://alera.build", "ftp://localhost",
            "https://user:secret@self.example", "https://self.example/?x=1",
            "https://self.example/#fragment", "not a url",
        ] {
            assert!(validate_cloud_base_url(base_url).is_err());
        }
    }

    #[test]
    fn self_hosted_cloud_accepts_https_and_real_loopback() {
        for base_url in [
            "https://self.example", "https://self.example:8443",
            "http://localhost:8787", "http://127.0.0.1:8787", "http://[::1]:8787",
        ] {
            assert!(validate_cloud_base_url(base_url).is_ok());
        }
        assert_eq!(canonical_cloud_base_url("https://SELF.example:443/").unwrap(), "https://self.example");
    }

    #[test]
    fn self_hosted_relay_grants_cannot_redirect_to_another_origin() {
        let base = "https://self.example:8443";
        assert!(relay_matches_cloud_origin(base, "wss://self.example:8443/v1/relay").is_ok());
        for relay in [
            "wss://api.alera.build/v1/relay", "wss://other.example:8443/v1/relay",
            "wss://self.example/v1/relay", "ws://self.example:8443/v1/relay",
            "wss://user@self.example:8443/v1/relay",
        ] {
            assert!(relay_matches_cloud_origin(base, relay).is_err());
        }
        assert!(relay_matches_cloud_origin("http://127.0.0.1:8787", "ws://127.0.0.1:8787/relay").is_ok());
    }
}
