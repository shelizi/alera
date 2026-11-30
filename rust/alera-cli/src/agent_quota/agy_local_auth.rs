// Background quota probes must not initiate Google sign-in. Check the
// current OS user's local credential, never an OAuth/API endpoint.
#[cfg(any(windows, test))]
const AGY_MINIMUM_TOKEN_LIFETIME_SECONDS: i64 = 120;
type AgyCredentialFingerprint = [u8; 32];

static AGY_FAILED_CREDENTIAL: tokio::sync::Mutex<Option<AgyCredentialFingerprint>> =
    tokio::sync::Mutex::const_new(None);

#[cfg(any(windows, test))]
#[derive(Deserialize)]
struct AgyLocalCredential<'a> {
    #[serde(borrow)]
    token: AgyLocalToken<'a>,
}

#[cfg(any(windows, test))]
#[derive(Deserialize)]
struct AgyLocalToken<'a> {
    access_token: &'a str,
    expiry: &'a str,
}

// Verified Windows AGY credential: UTF-8 JSON, token.access_token,
// token.expiry (RFC3339). Never use the refresh token or log secrets.
#[cfg(any(windows, test))]
fn agy_local_credential_fingerprint(
    blob: &[u8],
    now: chrono::DateTime<chrono::Utc>,
) -> Result<AgyCredentialFingerprint, &'static str> {
    let credential: AgyLocalCredential<'_> = serde_json::from_slice(blob)
        .map_err(|_| "AGY local credential format is not recognized")?;
    if credential.token.access_token.trim().is_empty() {
        return Err("AGY local access token is missing");
    }
    let expiry = chrono::DateTime::parse_from_rfc3339(credential.token.expiry)
        .map_err(|_| "AGY local token expiry is not recognized")?;
    if expiry.with_timezone(&chrono::Utc)
        <= now + chrono::Duration::seconds(AGY_MINIMUM_TOKEN_LIFETIME_SECONDS)
    {
        return Err("AGY local access token is expired or close to expiry; sign in or refresh in AGY manually");
    }
    Ok(Sha256::digest(blob).into())
}

#[cfg(windows)]
fn agy_local_auth_probe() -> Result<AgyCredentialFingerprint, &'static str> {
    // Read the exact Credential Manager item without AGY, browser, or HTTP.
    let entry = keyring::Entry::new_with_target("gemini:antigravity", "gemini", "antigravity")
        .map_err(|_| "AGY local credential store is unavailable")?;
    let blob = zeroize::Zeroizing::new(entry.get_secret().map_err(|error| match error {
        keyring::Error::NoEntry => "AGY is not signed in locally",
        _ => "AGY local credential could not be read",
    })?);
    agy_local_credential_fingerprint(blob.as_slice(), chrono::Utc::now())
}

#[cfg(not(windows))]
fn agy_local_auth_probe() -> Result<AgyCredentialFingerprint, &'static str> {
    // Do not invoke an unverified Keychain/Secret Service probe that may
    // prompt to unlock the desktop keyring. Fail closed until certified.
    Err("Non-interactive AGY local credential verification is not supported on this platform")
}

fn agy_auth_unavailable(message: &str) -> QuotaSnapshot {
    let mut snapshot = QuotaSnapshot::unavailable("agy", "default", "Antigravity", message);
    // Do not revive stale quota readings for an unverified login.
    snapshot.data_quality = Some("identity-unverified".into());
    snapshot
}

async fn fetch_agy_tui_with<P, PF, F, FF>(
    failed: &tokio::sync::Mutex<Option<AgyCredentialFingerprint>>,
    probe: P,
    fetch: F,
) -> QuotaSnapshot
where
    P: FnOnce() -> PF,
    PF: std::future::Future<Output = Result<AgyCredentialFingerprint, &'static str>>,
    F: FnOnce() -> FF,
    FF: std::future::Future<Output = QuotaSnapshot>,
{
    // Serialize checks and launches across full and partial quota requests.
    let mut failed = failed.lock().await;
    let fingerprint = match probe().await {
        Ok(fingerprint) => fingerprint,
        Err(message) => return agy_auth_unavailable(message),
    };
    if *failed == Some(fingerprint) {
        return agy_auth_unavailable(
            "AGY quota startup previously failed for this local credential; refresh the login in AGY manually",
        );
    }
    let snapshot = fetch().await;
    if snapshot.status == "ok" {
        *failed = None;
        snapshot
    } else {
        // Local metadata cannot detect remote revocation. Do not repeatedly
        // launch an interactive CLI for the same failed local credential.
        *failed = Some(fingerprint);
        agy_auth_unavailable(
            "AGY quota startup did not complete; automatic retry is paused until the local login changes",
        )
    }
}

async fn fetch_agy_tui() -> QuotaSnapshot {
    fetch_agy_tui_with(
        &AGY_FAILED_CREDENTIAL,
        || async {
            tokio::task::spawn_blocking(agy_local_auth_probe)
                .await
                .unwrap_or(Err("AGY local credential probe failed"))
        },
        || fetch_tui_provider("agy", "Antigravity", "agy", "/usage"),
    )
    .await
}

#[cfg(test)]
mod agy_local_auth_tests {
    use super::*;

    #[test]
    fn agy_local_auth_requires_recognized_unexpired_access_token() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-11-30T00:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        for invalid in [
            br#"{}"#.as_slice(),
            br#"{"token":{"access_token":"","expiry":"2026-12-01T00:00:00Z"}}"#,
            br#"{"token":{"refresh_token":"synthetic","expiry":"2026-12-01T00:00:00Z"}}"#,
            br#"{"token":{"access_token":"synthetic","expiry":"unknown"}}"#,
            br#"{"token":{"access_token":"synthetic","expiry":"2026-11-29T00:00:00Z"}}"#,
            br#"{"token":{"access_token":"synthetic","expiry":"2026-11-30T00:02:00Z"}}"#,
        ] {
            assert!(agy_local_credential_fingerprint(invalid, now).is_err());
        }
        let valid = br#"{"token":{"access_token":"synthetic","expiry":"2026-11-30T00:02:01Z"},"auth_method":"synthetic"}"#;
        assert!(agy_local_credential_fingerprint(valid, now).is_ok());
    }

    #[tokio::test]
    async fn agy_local_auth_never_launches_without_valid_credential() {
        let failed = tokio::sync::Mutex::new(None);
        let snapshot = fetch_agy_tui_with(
            &failed,
            || async { Err("AGY is not signed in locally") },
            || async { panic!("must not launch AGY") },
        )
        .await;
        assert_eq!(snapshot.status, "unavailable");
        assert_eq!(
            snapshot.data_quality.as_deref(),
            Some("identity-unverified")
        );
    }

    #[tokio::test]
    async fn agy_local_auth_failed_login_does_not_retry_until_credential_changes() {
        let failed = tokio::sync::Mutex::new(None);
        let first = fetch_agy_tui_with(
            &failed,
            || async { Ok([1; 32]) },
            || async { QuotaSnapshot::error("agy", "default", "Antigravity", "synthetic failure") },
        )
        .await;
        assert_eq!(first.status, "unavailable");
        let repeat = fetch_agy_tui_with(
            &failed,
            || async { Ok([1; 32]) },
            || async { panic!("must not retry failed local credential") },
        )
        .await;
        assert_eq!(repeat.status, "unavailable");
        let renewed = fetch_agy_tui_with(
            &failed,
            || async { Ok([2; 32]) },
            || async { QuotaSnapshot::ok("agy", "default", "Antigravity", Vec::new(), Vec::new()) },
        )
        .await;
        assert_eq!(renewed.status, "ok");
        assert!(failed.lock().await.is_none());
    }
}
