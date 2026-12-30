use super::*;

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
async fn auth_file_read_respects_the_existing_grok_lock() {
    let directory = tempfile::tempdir().unwrap();
    let auth_path = directory.path().join("auth.json");
    std::fs::write(&auth_path, "{}").unwrap();
    let lock = crate::grok_auth_lock::GrokAuthFileLock::acquire(&auth_path).unwrap();

    assert!(read_grok_auth_file(&auth_path).await.is_err());
    drop(lock);
    assert_eq!(read_grok_auth_file(&auth_path).await.unwrap(), "{}");
}
