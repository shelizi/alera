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
        && Url::parse(origin)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .is_some_and(|host| {
                let host = host.trim_end_matches('.');
                host != "alera.build" && !host.ends_with(".alera.build")
            })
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
    validate_cloud_base_url(value)?;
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

/// Cleartext HTTP is accepted only for a literal loopback origin. A prefix match is
/// not enough: `http://localhost.example.com` starts with `http://localhost` while
/// resolving to a remote host, which would put bearer tokens on the wire in the clear.
pub(crate) fn validate_cloud_base_url(base_url: &str) -> Result<()> {
    let parsed =
        Url::parse(base_url).map_err(|_| anyhow!("ALERA_CLOUD_URL must be an absolute URL"))?;
    anyhow::ensure!(
        parsed.host().is_some() && parsed.username().is_empty() && parsed.password().is_none(),
        "invalid cloud URL authority"
    );
    let loopback = match parsed.host() {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    };
    match parsed.scheme() {
        "https" => Ok(()),
        "http" if loopback => Ok(()),
        _ => Err(anyhow!(
            "ALERA_CLOUD_URL must use HTTPS or a loopback HTTP origin"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        configured_cloud_origin, normalize_cloud_origin, validate_cloud_base_url, DEFAULT_ORIGIN,
    };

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
    fn loopback_lookalike_hosts_are_rejected() {
        for base_url in [
            "http://localhost.example.com",
            "http://127.0.0.1.example.com",
            "http://api.alera.build",
            "ftp://localhost",
            "not a url",
        ] {
            assert!(
                validate_cloud_base_url(base_url).is_err(),
                "{base_url} must be rejected"
            );
        }
    }

    #[test]
    fn https_and_real_loopback_origins_are_accepted() {
        for base_url in [
            "https://api.alera.build",
            "http://localhost:8787",
            "http://127.0.0.1:8787",
            "http://[::1]:8787",
        ] {
            assert!(
                validate_cloud_base_url(base_url).is_ok(),
                "{base_url} must be accepted"
            );
        }
    }
}
