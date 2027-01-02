// Background quota probes must not initiate Google sign-in. Check the
// current OS user's local credential, never an OAuth/API endpoint.
#[cfg(any(windows, test))]
const AGY_MINIMUM_TOKEN_LIFETIME_SECONDS: i64 = 120;
type AgyCredentialFingerprint = [u8; 32];

/// The last start of the CLI that did not give a reading. Starting it can
/// lead to a sign-in window when the login was revoked, so the same login is
/// tried again only after a growing wait.
struct AgyFailedStart {
    credential: AgyCredentialFingerprint,
    failures: u32,
    retry_at: std::time::Instant,
}

static AGY_FAILED_START: tokio::sync::Mutex<Option<AgyFailedStart>> =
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
    // Without a login there is no one whose earlier reading may be shown.
    if matches!(
        message,
        "AGY is not signed in locally"
            | "AGY local access token is missing"
            | "Non-interactive AGY local credential verification is not supported on this platform"
    ) {
        let mut snapshot = QuotaSnapshot::unavailable("agy", "default", "Antigravity", message);
        snapshot.data_quality = Some("identity-unverified".into());
        if message == "AGY is not signed in locally" {
            return snapshot.without_setup();
        }
        return snapshot;
    }
    // An expired token or a busy credential store passes, so the earlier
    // reading stays and the Host looks again.
    QuotaSnapshot::error("agy", "default", "Antigravity", message)
}

async fn fetch_agy_tui_with<P, PF, F, FF>(
    failed: &tokio::sync::Mutex<Option<AgyFailedStart>>,
    manual: bool,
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
    let earlier = failed
        .as_ref()
        .filter(|start| start.credential == fingerprint);
    if !manual && earlier.is_some_and(|start| std::time::Instant::now() < start.retry_at) {
        return QuotaSnapshot::error(
            "agy",
            "default",
            "Antigravity",
            "AGY did not report its quota. Alera tries again later.",
        );
    }
    let failures = earlier.map_or(0, |start| start.failures);
    let snapshot = fetch().await;
    if snapshot.status == "ok" {
        *failed = None;
        return snapshot;
    }
    // A try the user asked for does not lengthen the wait.
    let failures = if manual {
        failures.max(1)
    } else {
        failures.saturating_add(1)
    };
    *failed = Some(AgyFailedStart {
        credential: fingerprint,
        failures,
        retry_at: std::time::Instant::now() + quota_retry_delay(failures),
    });
    let cause = snapshot.error.unwrap_or_else(|| "no figures".to_string());
    QuotaSnapshot::error(
        "agy",
        "default",
        "Antigravity",
        format!("AGY did not report its quota: {cause}"),
    )
}

async fn fetch_agy_tui(manual: bool) -> QuotaSnapshot {
    fetch_agy_tui_with(
        &AGY_FAILED_START,
        manual,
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
            false,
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

    fn failure() -> QuotaSnapshot {
        QuotaSnapshot::error("agy", "default", "Antigravity", "synthetic failure")
    }

    fn success() -> QuotaSnapshot {
        QuotaSnapshot::ok("agy", "default", "Antigravity", Vec::new(), Vec::new())
    }

    #[tokio::test]
    async fn agy_failed_start_waits_but_a_user_or_a_new_login_does_not() {
        let failed = tokio::sync::Mutex::new(None);
        let first = fetch_agy_tui_with(
            &failed,
            false,
            || async { Ok([1; 32]) },
            || async { failure() },
        )
        .await;
        assert_eq!(first.status, "error");
        assert_eq!(first.data_quality, None);
        assert!(first.error.unwrap().contains("synthetic failure"));
        let early = fetch_agy_tui_with(
            &failed,
            false,
            || async { Ok([1; 32]) },
            || async { panic!("must wait before the next try") },
        )
        .await;
        assert_eq!(early.status, "error");
        let asked = fetch_agy_tui_with(
            &failed,
            true,
            || async { Ok([1; 32]) },
            || async { failure() },
        )
        .await;
        assert_eq!(asked.status, "error");
        assert_eq!(failed.lock().await.as_ref().unwrap().failures, 1);
        let renewed = fetch_agy_tui_with(
            &failed,
            false,
            || async { Ok([2; 32]) },
            || async { success() },
        )
        .await;
        assert_eq!(renewed.status, "ok");
        assert!(failed.lock().await.is_none());
    }

    #[tokio::test]
    async fn agy_failed_start_is_tried_again_once_the_wait_is_over() {
        let failed = tokio::sync::Mutex::new(Some(AgyFailedStart {
            credential: [1; 32],
            failures: 2,
            retry_at: std::time::Instant::now(),
        }));
        let snapshot = fetch_agy_tui_with(
            &failed,
            false,
            || async { Ok([1; 32]) },
            || async { success() },
        )
        .await;
        assert_eq!(snapshot.status, "ok");
    }

    #[test]
    fn an_expired_token_keeps_the_earlier_reading() {
        let snapshot = agy_auth_unavailable(
            "AGY local access token is expired or close to expiry; sign in or refresh in AGY manually",
        );
        assert_eq!(snapshot.status, "error");
        assert_eq!(snapshot.data_quality, None);
    }
}
