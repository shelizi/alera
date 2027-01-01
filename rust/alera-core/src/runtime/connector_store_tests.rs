use super::*;

fn key(attempt: i64) -> ConnectorSendKey {
    ConnectorSendKey {
        assignment_id: "work".into(),
        connector_id: "slack".into(),
        kind: "wake".into(),
        attempt,
    }
}

#[tokio::test]
async fn a_send_happens_once_and_an_interrupted_one_is_uncertain() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let now = Utc::now();
    assert!(store.add_connector_send(&key(1), true).await.unwrap());
    assert!(!store.add_connector_send(&key(1), true).await.unwrap());
    assert!(store.start_connector_send(&key(1)).await.unwrap());
    assert!(!store.start_connector_send(&key(1)).await.unwrap());
    store.add_connector_send(&key(2), true).await.unwrap();
    store.start_connector_send(&key(2)).await.unwrap();
    store
        .finish_connector_send(&key(2), "sent", Some("1.2"), None, None, now)
        .await
        .unwrap();
    store.interrupt_connector_sends().await.unwrap();
    let first = store.connector_send(&key(1)).await.unwrap().unwrap();
    assert_eq!((first.state.as_str(), first.tries), ("uncertain", 1));
    let second = store.connector_send(&key(2)).await.unwrap().unwrap();
    assert_eq!(second.state, "sent");
    assert!(store.due_connector_sends(now).await.unwrap().is_empty());
}

#[tokio::test]
async fn removing_the_token_turns_a_connector_off() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let saved = Connector {
        id: "slack".into(),
        kind: "slack".into(),
        name: "Slack".into(),
        enabled: true,
        projects: vec!["project".into()],
        config: SlackConfig {
            use_subagents: false,
            ..SlackConfig::default()
        },
        token_ref: None,
        webhook_ref: None,
        problem: None,
        notify_problem: None,
    };
    store.save_connector(&saved, Utc::now()).await.unwrap();
    assert!(!store.external_uses_subagents().await.unwrap());
    store
        .set_connector_token_ref("slack", Some("ref"))
        .await
        .unwrap();
    assert!(store.connector("slack").await.unwrap().unwrap().enabled);
    store.set_connector_token_ref("slack", None).await.unwrap();
    assert!(!store.connector("slack").await.unwrap().unwrap().enabled);
    // A connector that is off still says how the Agent works.
    assert!(!store.external_uses_subagents().await.unwrap());

    store
        .stop_connector_notices("slack", "secret_unavailable")
        .await
        .unwrap();
    store.save_connector(&saved, Utc::now()).await.unwrap();
    let connector = store.connector("slack").await.unwrap().unwrap();
    assert_eq!(connector.notify_problem, None);
}
