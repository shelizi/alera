//! Taking a file from a computer that only answers in this process.
use super::super::actor_test_harness::test_actor;
use super::super::remote_result_files::{local_state, read_here, received_base, Fetches, Place};
use super::super::remote_result_transfer::transfer;
use super::*;
use crate::terminal_host::peer_access::connection::FakeAnswers;
use alera_core::runtime::LocalAleraAccount;
use base64::Engine as _;
use chrono::{Duration as Span, Utc};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;

const CONTENT: &[u8] = b"one result made of two parts";

/// Its own folder and key, so that no other test reaches this computer. The
/// line breaks once after the first part.
async fn there(
    features: &'static [&'static str],
) -> (tempfile::TempDir, Source, Place, Arc<Mutex<Vec<u64>>>) {
    let dir = tempfile::tempdir().unwrap();
    let actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
    let store = actor.runtime_store.clone();
    let now = Utc::now();
    let account = LocalAleraAccount {
        account_id: "account".into(),
        email: "peer@example.test".into(),
        providers: Vec::new(),
        runtime_id: "laptop".into(),
        cloud_base_url: "http://127.0.0.1:9".into(),
        signed_in_at: now,
        access_token_expires_at: now + Span::hours(1),
        push_subscription_count: 0,
    };
    store.set_alera_account(&account).await.unwrap();
    let pinned = uuid::Uuid::new_v4().to_string();
    store
        .confirm_peer_target("account", "studio", "Studio", &pinned)
        .await
        .unwrap();
    let place = Place {
        base: received_base(dir.path(), &pinned),
        command: uuid::Uuid::new_v4().to_string(),
        result: uuid::Uuid::new_v4().to_string(),
    };
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (noted, result) = (asked.clone(), place.result.clone());
    let answers: FakeAnswers = Arc::new(move |kind, body: Value| {
        if kind == "peer.hello" {
            return Ok(json!({"state":"allowed","features":features}));
        }
        let offset = body["offset"].as_u64().unwrap_or_default();
        let mut asked = noted.lock().unwrap();
        asked.push(offset);
        if asked.len() == 2 {
            return Err(PeerError::Offline);
        }
        let end = CONTENT.len().min(offset as usize + 10);
        let data = base64::engine::general_purpose::STANDARD.encode(&CONTENT[offset as usize..end]);
        let mut told = json!({"resultId":result,"name":"result.txt","size":CONTENT.len(),
            "offset":offset,"data":data});
        if body["hash"] == true {
            told["sha256"] = json!(hex::encode(Sha256::digest(CONTENT)));
        }
        Ok(told)
    });
    PeerConnection::fake("account", &pinned, answers);
    let source = Source {
        service: actor.account_push.service.clone(),
        target: store.peer_targets("account").await.unwrap().remove(0),
        store,
        account: "account".into(),
    };
    (dir, source, place, asked)
}

#[tokio::test]
async fn a_transfer_goes_on_after_the_line_broke() {
    let (_dir, source, place, asked) = there(&[PEER_RESULTS_FEATURE]).await;
    let fetches = Fetches::default();
    transfer(&source, &place, &fetches).await.unwrap();
    let (path, size) = place.finished().unwrap();
    assert_eq!(std::fs::read(path).unwrap(), CONTENT);
    assert_eq!(size, CONTENT.len() as u64);
    // The second connection asks from where the first one stopped.
    assert_eq!(*asked.lock().unwrap(), [0, 10, 10, 20]);
    assert_eq!(local_state(&place, &fetches, true)["path"], Value::Null);
    assert_eq!(read_here(&place, 0).unwrap()["size"], CONTENT.len());
}

#[tokio::test]
async fn an_older_computer_is_told_apart_and_nothing_is_stored() {
    let (_dir, source, place, asked) = there(&[]).await;
    let refused = transfer(&source, &place, &Fetches::default()).await;
    assert_eq!(
        refused.unwrap_err().error_code(),
        Some("results_not_supported")
    );
    assert!(asked.lock().unwrap().is_empty());
    assert!(place.finished().is_none());
}

#[test]
fn only_what_is_expected_of_another_computer_is_shown() {
    let id = uuid::Uuid::new_v4().to_string();
    let told = json!({"id":id,"name":"a\u{202e}.txt","path":"x","from":"other","size":3,
        "problem":"C:/secret","token":"t"});
    let shown = clean_entry(&told).unwrap();
    assert_eq!(shown["name"], "a.txt");
    assert_eq!(shown["runnable"], false);
    let program = clean_entry(&json!({"id":id,"name":"Setup.EXE"})).unwrap();
    assert_eq!(program["runnable"], true);
    assert_eq!(
        (&shown["from"], &shown["problem"]),
        (&json!("named"), &json!("unavailable"))
    );
    assert!(shown.get("token").is_none());
    assert!(clean_entry(&json!({"id":"../x"})).is_none());
    let secret = clean_entry(&json!({"id":id,"name":".env"})).unwrap();
    assert_eq!(secret["problem"], "secret_file");
}
