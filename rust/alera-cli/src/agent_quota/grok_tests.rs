use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[test]
fn auth_xai_entry_precedes_other_cached_logins() {
    let entries = serde_json::from_value::<Value>(json!({
        "cursor::session": {},
        "https://auth.x.ai::session": {},
        "https://auth.x.ai": {},
        "https://auth.x.ai.evil": {},
    }))
    .unwrap();
    let ordered = ordered_grok_auth_entries(entries.as_object().unwrap());

    assert_eq!(ordered[0].0, "https://auth.x.ai::session");
    assert!(is_xai_issuer("https://auth.x.ai"));
    assert!(is_xai_issuer("https://auth.x.ai::session"));
    assert!(!is_xai_issuer("https://auth.x.ai.evil"));
}

#[test]
fn a_still_valid_auth_token_is_not_considered_expired() {
    let auth = GrokAuth {
        issuer_key: "https://auth.x.ai".to_string(),
        access_token: String::new(),
        user_id: None,
        refresh_token: None,
        oidc_issuer: None,
        oidc_client_id: None,
        expires_at: Some(chrono::Utc::now() + chrono::Duration::seconds(1)),
    };

    assert!(!auth.expired());
}

#[tokio::test]
async fn auth_file_read_accepts_complete_json_when_lock_is_busy() {
    let directory = tempfile::tempdir().unwrap();
    let auth_path = directory.path().join("auth.json");
    let contents = r#"{"https://auth.x.ai":{"key":"fixture-access"}}"#;
    std::fs::write(&auth_path, contents).unwrap();
    let lock = crate::grok_auth_lock::GrokAuthFileLock::acquire(&auth_path).unwrap();

    assert_eq!(read_grok_auth_file(&auth_path).await.unwrap(), contents);
    drop(lock);
    assert_eq!(read_grok_auth_file(&auth_path).await.unwrap(), contents);
}

fn fixture_auth_json(issuer: &str) -> Value {
    json!({
        "https://auth.x.ai": {
            "key": "fixture-access-old",
            "refresh_token": "fixture-refresh-old",
            "oidc_issuer": issuer,
            "oidc_client_id": "fixture-client",
            "expires_at": "2001-01-01T00:00:00Z"
        }
    })
}

async fn fixture_refresh_listener() -> (tokio::net::TcpListener, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    (listener, format!("http://{address}"))
}

async fn assert_no_refresh_request(listener: tokio::net::TcpListener) {
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), listener.accept())
            .await
            .is_err(),
        "refresh endpoint must not receive a request when refresh is skipped"
    );
}

#[tokio::test]
async fn refresh_does_not_send_a_token_when_auth_lock_is_busy() {
    let directory = tempfile::tempdir().unwrap();
    let auth_path = directory.path().join("auth.json");
    let (listener, issuer) = fixture_refresh_listener().await;
    let contents = fixture_auth_json(&issuer);
    std::fs::write(&auth_path, serde_json::to_vec(&contents).unwrap()).unwrap();
    let mut auth = select_grok_auth(&contents).unwrap();
    let lock = crate::grok_auth_lock::GrokAuthFileLock::acquire(&auth_path).unwrap();

    let outcome = refresh_grok_auth(
        &reqwest::Client::new(),
        &auth_path,
        &mut auth,
        false,
        || false,
    )
    .await
    .unwrap();

    assert_eq!(outcome, GrokRefreshOutcome::SkippedLocked);
    drop(lock);
    assert_no_refresh_request(listener).await;
}

#[tokio::test]
async fn refresh_does_not_send_a_token_while_grok_is_running() {
    let directory = tempfile::tempdir().unwrap();
    let auth_path = directory.path().join("auth.json");
    let (listener, issuer) = fixture_refresh_listener().await;
    let contents = fixture_auth_json(&issuer);
    std::fs::write(&auth_path, serde_json::to_vec(&contents).unwrap()).unwrap();
    let mut auth = select_grok_auth(&contents).unwrap();

    let outcome = refresh_grok_auth(
        &reqwest::Client::new(),
        &auth_path,
        &mut auth,
        false,
        || true,
    )
    .await
    .unwrap();

    assert_eq!(outcome, GrokRefreshOutcome::SkippedWhileRunning);
    assert_no_refresh_request(listener).await;
}

#[tokio::test]
async fn refresh_persists_rotated_auth_while_holding_the_auth_lock() {
    let directory = tempfile::tempdir().unwrap();
    let auth_path = directory.path().join("auth.json");
    let (listener, issuer) = fixture_refresh_listener().await;
    let contents = fixture_auth_json(&issuer);
    std::fs::write(&auth_path, serde_json::to_vec(&contents).unwrap()).unwrap();
    let mut auth = select_grok_auth(&contents).unwrap();
    let response_body = r#"{"access_token":"fixture-access-new","refresh_token":"fixture-refresh-new","expires_in":3600}"#;
    let server_auth_path = auth_path.clone();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        assert!(matches!(
            crate::grok_auth_lock::GrokAuthFileLock::acquire(&server_auth_path),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock
        ));
        let mut request = [0_u8; 2048];
        let _ = socket.read(&mut request).await.unwrap();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response_body.len(),
            response_body
        );
        socket.write_all(response.as_bytes()).await.unwrap();
    });

    let outcome = refresh_grok_auth(
        &reqwest::Client::new(),
        &auth_path,
        &mut auth,
        false,
        || false,
    )
    .await
    .unwrap();
    server.await.unwrap();

    assert_eq!(outcome, GrokRefreshOutcome::Updated);
    let persisted: Value = serde_json::from_slice(&std::fs::read(&auth_path).unwrap()).unwrap();
    let entry = persisted.get("https://auth.x.ai").unwrap();
    assert_eq!(
        entry.get("key").and_then(Value::as_str),
        Some("fixture-access-new")
    );
    assert_eq!(
        entry.get("refresh_token").and_then(Value::as_str),
        Some("fixture-refresh-new")
    );
    assert_eq!(auth.access_token, "fixture-access-new");
}

#[test]
fn running_grok_is_matched_to_its_installation_path() {
    let directory = tempfile::tempdir().unwrap();
    let installation = directory.path().join("grok_portable").join("current");
    let executable = installation.join("grok.exe");
    let other_executable = directory.path().join("other_grok").join("grok.exe");
    std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
    std::fs::write(&executable, "fixture").unwrap();
    std::fs::create_dir_all(other_executable.parent().unwrap()).unwrap();
    std::fs::write(&other_executable, "fixture").unwrap();

    assert!(grok_process_matches_installation(
        "grok.exe",
        Some(&executable),
        &[],
        Some(&installation)
    ));
    assert!(!grok_process_matches_installation(
        "grok.exe",
        Some(&other_executable),
        &[],
        Some(&installation)
    ));
    assert!(grok_process_matches_installation(
        "grok.exe",
        None,
        &[],
        Some(&installation)
    ));
}

#[test]
fn the_copy_a_portable_grok_updated_in_its_home_counts_as_running() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path().join("persist").join(".grok");
    let executable = home.join("bin").join("grok.exe");
    std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
    std::fs::write(&executable, "fixture").unwrap();

    assert!(grok_runs_from_home(&executable, &home));
    assert!(!grok_runs_from_home(
        &executable,
        &directory.path().join("other")
    ));
    assert!(!grok_runs_from_home(
        &home.join("bin").join("rg.exe"),
        &home
    ));
}
