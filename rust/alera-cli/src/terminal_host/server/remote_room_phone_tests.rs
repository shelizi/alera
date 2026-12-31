#![cfg(test)]
//! What a paired phone may do to give work to another computer.
use super::remote_room_work_tests::{actor, command, messages, pair_phone, request};
use super::{ServerActor, ServerCommand};
use alera_core::runtime::{ManagementMobileAccess, RuntimeStore};
use serde_json::{json, Value};

const START: &str = "mobile.management.startRemoteRoomWorker";

async fn with_phone() -> (tempfile::TempDir, ServerActor, RuntimeStore) {
    let (dir, mut actor) = actor(true).await;
    pair_phone(&mut actor).await;
    let store = actor.runtime_store.clone();
    (dir, actor, store)
}

async fn phone(actor: &mut ServerActor, name: &str, payload: Value) -> Result<Value, String> {
    let method = format!("mobile.management.{name}");
    let answer = Box::pin(actor.handle_mobile_management_request(2, &method, &payload)).await;
    answer.map_err(|error| error.to_string())
}

async fn allow_phones(store: &RuntimeStore, mode: ManagementMobileAccess) {
    let mut settings = store.management_preferences().await.unwrap();
    settings.preferences.mobile_access = mode;
    store
        .compare_and_set_management_preferences(settings.revision, settings.preferences)
        .await
        .unwrap();
}

/// A file as a phone names it, by its upload.
fn upload(dir: &tempfile::TempDir) -> Value {
    let id = command();
    let folder = dir.path().join("none").join("attachments");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(format!("{id}-notes.txt")), b"text").unwrap();
    json!([{"id": id}])
}

#[tokio::test]
async fn a_phone_sees_the_other_computers_and_gives_work_once() {
    let (_dir, mut actor, store) = with_phone().await;
    let rooms = phone(&mut actor, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["peers"][1]["name"], "Studio");
    let hosts = phone(&mut actor, "remoteProjects", json!({})).await;
    assert_eq!(hosts.unwrap()["hosts"][1]["projects"][0]["name"], "website");
    let id = command();
    for _ in 0..2 {
        let sent = phone(&mut actor, "startRemoteRoomWorker", request(&id)).await;
        assert_eq!(sent.unwrap()["message"]["id"], id.as_str());
    }
    assert_eq!(messages(&mut actor).await, 1);
    let work = store.remote_room_work(&id).await.unwrap().unwrap();
    assert!(work.bot_id.is_none());
    // Nothing lets a phone speak for a lead or name a source.
    for field in ["origin", "lead", "by"] {
        let mut claimed = request(&command());
        claimed[field] = json!("lead");
        let refused = phone(&mut actor, "startRemoteRoomWorker", claimed).await;
        assert!(refused.unwrap_err().contains("request field"));
    }
    let mut named = request(&command());
    named["attachments"] = json!([{"path": "C:/notes.txt"}]);
    let refused = phone(&mut actor, "startRemoteRoomWorker", named.clone()).await;
    assert!(refused.unwrap_err().contains("not authorized"));
    let held = actor.try_start_deferred_request(2, 1, START, &named);
    assert!(Box::pin(held).await.is_err());
}

#[tokio::test]
async fn a_phone_that_may_only_read_gives_no_work() {
    let (_dir, mut actor, store) = with_phone().await;
    allow_phones(&store, ManagementMobileAccess::ReadOnly).await;
    let rooms = phone(&mut actor, "rooms", json!({})).await.unwrap();
    assert!(rooms["room"].get("peers").is_none());
    for (name, payload) in [
        ("remoteProjects", json!({})),
        ("startRemoteRoomWorker", request(&command())),
        ("takeOverPeerWork", json!({"assignmentId":command()})),
    ] {
        assert!(phone(&mut actor, name, payload).await.is_err(), "{name}");
    }
}

#[tokio::test]
async fn a_phone_that_was_never_approved_or_was_revoked_gives_no_work() {
    let (_dir, mut actor, store) = with_phone().await;
    let (client, _output) = super::ClientHandle::test_channels();
    let stranger = super::actor_test_harness::mobile_client(client, "stranger");
    actor.clients.insert(3, stranger);
    let id = command();
    let asked = request(&id);
    let refused = actor.handle_mobile_management_request(3, START, &asked);
    assert!(Box::pin(refused).await.is_err());
    store.revoke_mobile_device("phone").await.unwrap();
    let refused = phone(&mut actor, "startRemoteRoomWorker", request(&id)).await;
    assert!(refused.is_err());
    assert!(store.room_message(&id).await.unwrap().is_none());
}

#[tokio::test]
async fn files_of_a_phone_are_read_beside_the_host_and_the_phone_is_asked_again() {
    let (dir, mut actor, store) = with_phone().await;
    let feature = crate::terminal_host::peer_access::PEER_FILES_FEATURE.to_owned();
    store
        .save_peer_target_features("account", "1a2b-studio", "key", &[feature])
        .await
        .unwrap();
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;
    for revoked in [false, true] {
        let id = command();
        let mut sent = request(&id);
        sent["attachments"] = upload(&dir);
        let held = actor.try_start_deferred_request(2, 1, START, &sent);
        assert!(Box::pin(held).await.unwrap());
        assert!(store.room_message(&id).await.unwrap().is_none());
        let (read, from, prepared) = loop {
            if let Some(ServerCommand::RemoteFilesPrepared {
                request,
                phone,
                prepared,
                ..
            }) = commands.recv().await
            {
                break (request, phone, prepared);
            }
        };
        if revoked {
            store.revoke_mobile_device("phone").await.unwrap();
        }
        let answer = Box::pin(actor.finish_remote_files(2, from, *read, prepared)).await;
        assert_eq!(answer.is_ok(), !revoked);
        assert_eq!(store.room_message(&id).await.unwrap().is_some(), !revoked);
        if let Ok(shown) = answer {
            let folder = dir.path().file_name().unwrap().to_string_lossy();
            assert!(!shown.to_string().contains(folder.as_ref()), "{shown}");
        }
    }
}
