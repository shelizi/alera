use chrono::{Duration, Utc};

use super::super::*;

#[tokio::test]
async fn local_account_roundtrips_without_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let account = LocalAleraAccount {
        account_id: "account-1".to_string(),
        email: "person@example.com".to_string(),
        providers: vec!["google".to_string(), "github".to_string()],
        runtime_id: "runtime-1".to_string(),
        cloud_base_url: "https://api.alera.build".to_string(),
        signed_in_at: Utc::now(),
        access_token_expires_at: Utc::now() + Duration::minutes(15),
        push_subscription_count: 2,
    };

    store.set_alera_account(&account).await.unwrap();
    let saved = store.alera_account().await.unwrap().unwrap();

    assert_eq!(saved.account_id, account.account_id);
    assert_eq!(saved.providers, account.providers);
    assert_eq!(saved.push_subscription_count, 2);
    store.clear_alera_account().await.unwrap();
    assert!(store.alera_account().await.unwrap().is_none());
}

#[tokio::test]
async fn a_late_answer_of_an_earlier_server_replaces_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let account = |id: &str, server: &str| LocalAleraAccount {
        account_id: id.into(),
        email: String::new(),
        providers: Vec::new(),
        runtime_id: "runtime".into(),
        cloud_base_url: server.into(),
        signed_in_at: Utc::now(),
        access_token_expires_at: Utc::now(),
        push_subscription_count: 0,
    };
    store
        .set_alera_account(&account("new", "https://b.test"))
        .await
        .unwrap();
    let late = account("old", "https://a.test");
    assert!(!store
        .replace_alera_account(&late, Some("old"), || true)
        .await
        .unwrap());
    let fresh = account("new", "https://b.test");
    assert!(!store
        .replace_alera_account(&fresh, Some("new"), || false)
        .await
        .unwrap());
    assert!(store
        .replace_alera_account(&fresh, Some("new"), || true)
        .await
        .unwrap());
    assert_eq!(
        store.alera_account().await.unwrap().unwrap().account_id,
        "new"
    );
}
