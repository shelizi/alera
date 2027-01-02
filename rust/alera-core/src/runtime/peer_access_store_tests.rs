use super::super::*;
use chrono::{Duration, Utc};
use serde_json::json;
use std::collections::BTreeSet;

async fn store() -> (tempfile::TempDir, RuntimeStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    (dir, store)
}

#[tokio::test]
async fn nothing_is_open_until_the_user_turns_it_on() {
    let (_dir, store) = store().await;
    let mut settings = store.peer_access_settings().await.unwrap();
    assert_eq!(settings, PeerAccessSettings::default());
    assert!(!settings.is_open());
    assert_eq!((settings.max_concurrent, settings.daily_limit), (2, 100));
    assert!(settings.all_projects && settings.all_agents);
    settings.enabled = true;
    assert!(settings.is_open());
    store.set_peer_access_settings(&settings).await.unwrap();
    assert!(store.peer_access_settings().await.unwrap().is_open());
    settings.daily_limit = 1001;
    assert!(store.set_peer_access_settings(&settings).await.is_err());
    settings.daily_limit = 0;
    assert!(store.set_peer_access_settings(&settings).await.is_err());
    // What was saved before keeps meaning only what was chosen.
    store
        .set_metadata(
            "peerAccess.settings",
            r#"{"enabled":true,"projectIds":["p"],"profiles":{},"maxConcurrent":2,"dailyLimit":20}"#,
        )
        .await
        .unwrap();
    let before = store.peer_access_settings().await.unwrap();
    assert!(!before.all_projects && !before.all_agents);
    assert!(before.offers_project("p") && !before.offers_project("q"));
    assert_eq!(before.daily_limit, 20);
    // Settings that cannot be read are an error and not the default.
    store
        .set_metadata("peerAccess.settings", "{\"enabled\":true}")
        .await
        .unwrap();
    assert!(store.peer_access_settings().await.is_err());
}

#[tokio::test]
async fn an_older_host_reads_the_settings_and_what_it_changes_stays() {
    let (_dir, store) = store().await;
    let open = PeerAccessSettings {
        enabled: true,
        ..Default::default()
    };
    store.set_peer_access_settings(&open).await.unwrap();
    assert_eq!(store.peer_access_settings().await.unwrap(), open);
    // Up to 1.39 an unknown field made the settings unreadable.
    let key = "peerAccess.settings";
    let text = store.get_metadata(key).await.unwrap().unwrap();
    assert!(!text.contains("allProjects") && !text.contains("allAgents"));
    // What an older Host saved is not widened by what was open before it.
    let narrowed = text.replace("\"dailyLimit\":100", "\"dailyLimit\":20");
    store.set_metadata(key, &narrowed).await.unwrap();
    let read = store.peer_access_settings().await.unwrap();
    assert!(!read.all_projects && !read.all_agents);
}

#[tokio::test]
async fn an_approval_is_for_one_key_of_one_account() {
    let (_dir, store) = store().await;
    let look = |account: &'static str, key: &'static str| {
        let store = store.clone();
        async move {
            let found = store.peer_source_with_key(account, "a", key).await.unwrap();
            found.map(|source| source.state)
        }
    };
    assert_eq!(look("me", "k1").await, None);
    store
        .approve_peer_source("me", "a", "A", "k1")
        .await
        .unwrap();
    assert_eq!(look("me", "k1").await, Some(PeerSourceState::Allowed));
    assert_eq!(look("other", "k1").await, None);
    let only = BTreeSet::from(["p".to_string()]);
    assert!(store
        .limit_peer_source("me", "a", Some(&only), None)
        .await
        .unwrap());

    assert_eq!(look("me", "k2").await, Some(PeerSourceState::KeyChanged));
    // The old key does not bring the approval back.
    assert_eq!(look("me", "k1").await, Some(PeerSourceState::KeyChanged));
    store
        .approve_peer_source("me", "a", "A", "k2")
        .await
        .unwrap();
    assert_eq!(look("me", "k2").await, Some(PeerSourceState::Allowed));
    let kept = &store.peer_sources("me").await.unwrap()[0];
    assert_eq!(kept.project_ids.as_ref(), Some(&only));

    assert!(store.revoke_peer_source("me", "a").await.unwrap());
    assert_eq!(look("me", "k2").await, Some(PeerSourceState::Revoked));
    assert_eq!(look("me", "k3").await, Some(PeerSourceState::Revoked));
    assert!(store.forget_peer_source("me", "a").await.unwrap());
    assert_eq!(look("me", "k2").await, None);
}

#[tokio::test]
async fn the_record_is_bounded_by_time_and_per_computer() {
    let (_dir, store) = store().await;
    let entry = |host: &str, outcome: &str, work: Option<String>| PeerAuditEntry {
        runtime_id: host.into(),
        name: host.into(),
        action: "peer.stop".into(),
        work_id: work,
        outcome: outcome.into(),
        reason: Some("closed".into()),
    };
    let now = Utc::now();
    let old = now - Duration::days(91);
    store
        .record_peer_audit(&entry("old", "ok", None), old)
        .await
        .unwrap();
    for _ in 0..3 {
        store
            .record_peer_audit(&entry("a", "refused", None), now)
            .await
            .unwrap();
        store
            .record_peer_audit(&entry("b", "ok", None), now)
            .await
            .unwrap();
    }
    let hosts = |all: &[PeerAuditRecord], host: &str| {
        all.iter().filter(|r| r.entry.runtime_id == host).count()
    };
    let all = store.peer_audit(100).await.unwrap();
    assert_eq!(
        [hosts(&all, "old"), hosts(&all, "a"), hosts(&all, "b")],
        [0, 1, 3]
    );

    sqlx::query("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2100) INSERT INTO peerAudit(at,runtimeId,name,action,outcome) SELECT ?,'b','b','peer.stop','ok' FROM n")
        .bind(super::super::store::format_timestamp(now)).execute(store.pool()).await.unwrap();
    store
        .record_peer_audit(&entry("b", "ok", None), now)
        .await
        .unwrap();
    let all = store.peer_audit(5000).await.unwrap();
    assert_eq!([hosts(&all, "a"), hosts(&all, "b")], [1, 2000]);
}

#[tokio::test]
async fn what_a_computer_offered_belongs_to_its_key() {
    let (_dir, store) = store().await;
    store
        .confirm_peer_target("me", "b", "B", "k1")
        .await
        .unwrap();
    let catalog = json!({"projects":[]});
    store
        .save_peer_catalog("me", "b", "k1", Some(&catalog))
        .await
        .unwrap();
    store
        .save_peer_catalog("me", "b", "k2", None)
        .await
        .unwrap();
    store
        .confirm_peer_target("me", "b", "B", "k1")
        .await
        .unwrap();
    assert_eq!(
        store.peer_targets("me").await.unwrap()[0].catalog,
        Some(catalog)
    );
    store
        .confirm_peer_target("me", "b", "B", "k2")
        .await
        .unwrap();
    let target = &store.peer_targets("me").await.unwrap()[0];
    assert_eq!((&target.catalog, target.public_key.as_str()), (&None, "k2"));
    let until = chrono::DateTime::parse_from_rfc3339("2027-01-02T10:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    store
        .confirm_peer_pairing("me", "b", "B", "k2", Some(until))
        .await
        .unwrap();
    let kept = store.peer_targets("me").await.unwrap();
    assert_eq!(kept[0].pairing_expires_at, Some(until));
    store
        .confirm_peer_target("me", "b", "B", "k2")
        .await
        .unwrap();
    let again = store.peer_targets("me").await.unwrap();
    assert_eq!(again[0].pairing_expires_at, None);
    assert!(store.forget_peer_target("me", "b").await.unwrap());
}

#[tokio::test]
async fn a_computer_cannot_push_its_own_work_out_of_the_record() {
    let (_dir, store) = store().await;
    let entry = |action: &str, work: &str, outcome: &str| PeerAuditEntry {
        runtime_id: "a".into(),
        name: "A".into(),
        action: action.into(),
        work_id: (!work.is_empty()).then(|| work.into()),
        outcome: outcome.into(),
        reason: None,
    };
    let start = Utc::now();
    let greeting = entry("peer.hello", "", "ok");
    // It greets with every look, and asks for the same work again.
    for minute in 0..5 {
        let now = start + Duration::minutes(minute);
        for entry in [&greeting, &entry("peer.dispatch", "w1", "ok")] {
            store.record_peer_audit(entry, now).await.unwrap();
        }
    }
    let actions = |all: Vec<PeerAuditRecord>| -> Vec<String> {
        all.into_iter().map(|record| record.entry.action).collect()
    };
    let all = store.peer_audit(100).await.unwrap();
    assert_eq!(actions(all), ["peer.dispatch", "peer.hello"]);
    let next = start + Duration::days(1) + Duration::minutes(1);
    store.record_peer_audit(&greeting, next).await.unwrap();
    assert_eq!(store.peer_audit(100).await.unwrap().len(), 3);

    // Every refusal names other work, so none repeats another.
    sqlx::query("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2100) INSERT INTO peerAudit(at,runtimeId,name,action,workId,outcome) SELECT ?,'a','A','peer.dispatch','r'||i,'refused' FROM n")
        .bind(super::super::store::format_timestamp(next)).execute(store.pool()).await.unwrap();
    let refused = entry("peer.dispatch", "last", "refused");
    store.record_peer_audit(&refused, next).await.unwrap();
    let all = store.peer_audit(5000).await.unwrap();
    assert_eq!(all.len(), 2003);
    assert!(all
        .iter()
        .any(|record| record.entry == entry("peer.dispatch", "w1", "ok")));
}

#[tokio::test]
async fn an_older_host_that_saves_the_same_text_keeps_only_the_chosen_ones() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let open = PeerAccessSettings {
        enabled: true,
        ..PeerAccessSettings::default()
    };
    store.set_peer_access_settings(&open).await.unwrap();
    assert!(store.peer_access_settings().await.unwrap().all_projects);
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let text = store
        .get_metadata("peerAccess.settings")
        .await
        .unwrap()
        .unwrap();
    store
        .set_metadata("peerAccess.settings", &text)
        .await
        .unwrap();
    let saved = store.peer_access_settings().await.unwrap();
    assert!(!saved.all_projects && !saved.all_agents);
}

#[tokio::test]
async fn an_expiry_counts_only_for_its_own_confirmation_and_names_need_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let until = Utc::now() + chrono::Duration::minutes(5);
    store
        .confirm_peer_pairing("me", "b", "B", "k1", Some(until))
        .await
        .unwrap();
    assert!(store.peer_targets("me").await.unwrap()[0]
        .pairing_expires_at
        .is_some());
    // As a Host does that does not know the expiry.
    sqlx::query("UPDATE peerTargets SET confirmedAt='2030-01-01T00:00:00.000Z'")
        .execute(store.pool())
        .await
        .unwrap();
    assert!(store.peer_targets("me").await.unwrap()[0]
        .pairing_expires_at
        .is_none());
    assert!(!store
        .rename_peer_target("me", "b", "k2", "X")
        .await
        .unwrap());
    assert!(store
        .rename_peer_target("me", "b", "k1", "X")
        .await
        .unwrap());
}
