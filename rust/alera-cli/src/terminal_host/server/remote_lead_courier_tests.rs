//! Sending to another computer, against one that only answers in this process.
use super::super::actor_test_harness::{local_client, test_actor};
use super::super::remote_files::prepare_outgoing_manifest;
use super::super::{ClientHandle, ServerActor};
use super::{key, Courier, UPDATE_THERE};
use crate::terminal_host::peer_access::connection::{FakeAnswers, PeerConnection, PeerError};
use crate::terminal_host::peer_access::{PEER_FILES_FEATURE, PEER_LEAD_WORK_FEATURE};
use alera_core::runtime::{
    LocalAleraAccount, NewRemoteMessage, NewRemoteRoomWork, NewRoomMessage, RemoteOrder,
    RoomAttachment, RoomDelivery, RoomTarget, RoomTargetKind,
};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// What arrived over there, in order: the request and the message it names.
type Seen = Arc<Mutex<Vec<(String, String)>>>;

struct There {
    _dir: tempfile::TempDir,
    _actor: ServerActor,
    courier: Courier,
    seen: Seen,
    work: String,
}

/// `lost` requests fail first, as when the line breaks before an answer.
async fn there(features: &'static [&'static str], lost: usize) -> There {
    let dir = tempfile::tempdir().unwrap();
    let (client, _output) = ClientHandle::test_channels();
    let clients = HashMap::from([(1, local_client(client))]);
    let mut actor = test_actor(&dir, clients, HashMap::new()).await;
    actor.account_push.private_cloud_enabled = true;
    let store = actor.runtime_store.clone();
    let now = Utc::now();
    let account = LocalAleraAccount {
        account_id: "account".into(),
        email: "peer@example.test".into(),
        providers: Vec::new(),
        runtime_id: "laptop".into(),
        cloud_base_url: "http://127.0.0.1:9".into(),
        signed_in_at: now,
        access_token_expires_at: now + Duration::hours(1),
        push_subscription_count: 0,
    };
    store.set_alera_account(&account).await.unwrap();
    // Its own key, so that no other test reaches this computer.
    let pinned = uuid::Uuid::new_v4().to_string();
    store
        .confirm_peer_target("account", "studio", "Studio", &pinned)
        .await
        .unwrap();
    let seen = Seen::default();
    let (noted, lost) = (seen.clone(), Mutex::new(lost));
    let answers: FakeAnswers = Arc::new(move |kind, payload: Value| {
        if kind == "peer.hello" {
            return Ok(json!({"state":"allowed","features":features}));
        }
        let message = payload["messageId"].as_str().unwrap_or_default();
        noted.lock().unwrap().push((kind.into(), message.into()));
        let mut lost = lost.lock().unwrap();
        if *lost > 0 {
            *lost -= 1;
            return Err(PeerError::Offline);
        }
        match kind {
            // The line is too bad for any file.
            "peer.file" => Err(PeerError::Told("unavailable".into())),
            "peer.control" => Ok(json!({"cancelled":true})),
            // Nothing new happened there.
            "peer.events" => Ok(json!({"events":[],"version":1})),
            _ => Ok(json!({"arrived":true,"files":[]})),
        }
    });
    PeerConnection::fake("account", &pinned, answers);

    let target = store.peer_targets("account").await.unwrap().remove(0);
    let target_key = key("account", &target);
    let work = uuid::Uuid::new_v4().to_string();
    let new = NewRemoteRoomWork {
        message_id: work.clone(),
        target: target_key.clone(),
        runtime_id: "studio".into(),
        project_id: "p1".into(),
        host_name: "Studio".into(),
        project_name: "website".into(),
        workspace_name: "main".into(),
        profile_name: "Codex".into(),
        agent_type: "codex".into(),
        text: "Fix the page".into(),
        body: json!({"commandId":work,"origin":"user"}).to_string(),
        lead: None,
    };
    store.begin_remote_room_work(&new, now).await.unwrap();
    let running = json!({"seq":1,"state":"running","report":null,"truncated":false,
        "at":"2026-12-30T10:00:00Z","age":0});
    store
        .save_remote_events(&target_key, &work, 0, &[running])
        .await
        .unwrap();
    let courier = Courier {
        service: actor.account_push.service.clone(),
        store,
        runtime_dir: dir.path().to_path_buf(),
        account: "account".into(),
        target,
        target_key,
        inbox: actor.inbox.downgrade(),
    };
    There {
        _dir: dir,
        _actor: actor,
        courier,
        seen,
        work,
    }
}

impl There {
    async fn write(&self, files: Vec<RoomAttachment>) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        let (_, outgoing) = match files.is_empty() {
            true => Default::default(),
            false => {
                let runtime_dir = self.courier.runtime_dir.clone();
                prepare_outgoing_manifest(runtime_dir, id.clone(), files.clone())
                    .await
                    .unwrap()
            }
        };
        let new = NewRemoteMessage {
            command: self.work.clone(),
            lead: None,
            body: json!({"by":"user","text":"Make it blue"}),
            message: NewRoomMessage {
                id: id.clone(),
                text: "Make it blue".into(),
                target: Some(RoomTarget {
                    kind: RoomTargetKind::Assignment,
                    id: self.work.clone(),
                    name: "Codex".into(),
                }),
                attachments: files,
                ..Default::default()
            },
            files: outgoing,
        };
        self.courier
            .store
            .add_remote_message(new, None, Utc::now())
            .await
            .unwrap();
        id
    }

    async fn delivery(&self, id: &str) -> (Option<RoomDelivery>, Option<String>) {
        let message = self.courier.store.room_message(id).await.unwrap().unwrap();
        (message.delivery, message.problem)
    }

    fn seen(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.seen.lock().unwrap())
    }
}

fn sent(kind: &str, id: &str) -> (String, String) {
    (kind.into(), id.into())
}

#[tokio::test]
async fn messages_leave_in_the_order_they_were_written() {
    let there = there(&[PEER_LEAD_WORK_FEATURE], 0).await;
    let first = there.write(Vec::new()).await;
    let second = there.write(Vec::new()).await;
    there.courier.run().await;
    let order = [sent("peer.message", &first), sent("peer.message", &second)];
    assert_eq!(there.seen(), order);
}

#[tokio::test]
async fn after_a_lost_line_the_same_message_goes_once_more() {
    let there = there(&[PEER_LEAD_WORK_FEATURE], 1).await;
    let id = there.write(Vec::new()).await;
    there.courier.run().await;
    assert_eq!(there.delivery(&id).await.0, Some(RoomDelivery::Sending));
    there.courier.run().await;
    // Under the same ID, so the other computer knows it.
    let twice = [sent("peer.message", &id), sent("peer.message", &id)];
    assert_eq!(there.seen(), twice);
    there.courier.run().await;
    assert!(there.seen().is_empty());
}

#[tokio::test]
async fn an_older_computer_gets_nothing_and_it_is_said() {
    let there = there(&[], 0).await;
    let id = there.write(Vec::new()).await;
    there.courier.run().await;
    assert!(there.seen().is_empty());
    let (delivery, problem) = there.delivery(&id).await;
    assert_eq!(delivery, Some(RoomDelivery::Failed));
    assert_eq!(problem.as_deref(), Some(UPDATE_THERE));
}

#[tokio::test]
async fn after_a_message_with_files_is_given_up_the_next_one_goes() {
    let there = there(&[PEER_LEAD_WORK_FEATURE, PEER_FILES_FEATURE], 0).await;
    // The default prefix starts with a dot, and a hidden folder counts as secret.
    let folder = tempfile::Builder::new().prefix("alera").tempdir().unwrap();
    let path = folder.path().join("notes.txt");
    std::fs::write(&path, b"text").unwrap();
    let file = RoomAttachment {
        id: None,
        name: "notes.txt".into(),
        path: path.to_string_lossy().into_owned(),
        image: false,
        deleted: false,
    };
    let first = there.write(vec![file]).await;
    there.courier.run().await;
    assert_eq!(there.delivery(&first).await.0, Some(RoomDelivery::Sending));
    there.seen();

    let store = &there.courier.store;
    assert!(store.give_up_remote_message(&first).await.unwrap());
    let second = there.write(Vec::new()).await;
    there.courier.run().await;
    // Dropped there first, or the next one would wait behind it.
    let after = [sent("peer.control", &first), sent("peer.message", &second)];
    assert_eq!(there.seen(), after);
    assert_eq!(
        there.delivery(&first).await.0,
        Some(RoomDelivery::Cancelled)
    );

    // What was taken back is no message of the chat any more for a Bot.
    let refused = there._actor.chat_files(&first).await.unwrap_err();
    let unknown = there._actor.chat_files(&second).await.unwrap_err();
    assert_ne!(refused.to_string(), unknown.to_string());
    let never = uuid::Uuid::new_v4().to_string();
    let never = there._actor.chat_files(&never).await.unwrap_err();
    assert_eq!(refused.to_string(), never.to_string());
}

#[tokio::test]
async fn an_order_nobody_noted_is_looked_up_and_called_unsure_not_sent_again() {
    let mut there = there(&[PEER_LEAD_WORK_FEATURE], 1).await;
    let store = there.courier.store.clone();
    // As a Host leaves it that closed before the answer.
    let order = RemoteOrder {
        command: there.work.clone(),
        kind: "peer.accept".into(),
        by_lead: false,
        version: 1,
        stamp: "lost".into(),
    };
    store.begin_remote_order(&order).await.unwrap();
    // The first look cannot reach the computer.
    look(&mut there).await;
    assert_eq!(there.seen().len(), 1);
    // The card does not show a check, and the next look waits.
    look(&mut there).await;
    assert!(there.seen().is_empty());
    let waiting = store.remote_room_work(&there.work).await.unwrap().unwrap();
    assert!(waiting.contact_problem.is_some() && waiting.stop_problem.is_none());
    // Something else reached it, so it is asked again at once.
    let reached = store.set_remote_room_contact(&there.work, None, None);
    reached.await.unwrap();
    look(&mut there).await;
    assert!(store.remote_orders().await.unwrap().is_empty());
    let work = store.remote_room_work(&there.work).await.unwrap().unwrap();
    let problem = work.stop_problem.unwrap();
    assert!(problem.contains("not certain"), "{problem}");
    let kinds: Vec<String> = there.seen().into_iter().map(|(kind, _)| kind).collect();
    assert_eq!(kinds, ["peer.events"]);
}

/// One round of looking for lost orders, until it is over.
async fn look(there: &mut There) {
    there._actor.settle_lost_orders().await;
    assert!(there._actor.rooms.remote_checks.all().is_empty());
    for _ in 0..200 {
        if !there._actor.rooms.lost_orders.asking() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn an_older_look_does_not_settle_a_newer_order() {
    let there = there(&[PEER_LEAD_WORK_FEATURE], 0).await;
    let store = &there.courier.store;
    let mut order = RemoteOrder {
        command: there.work.clone(),
        kind: "peer.accept".into(),
        by_lead: false,
        version: 1,
        stamp: "older".into(),
    };
    store.begin_remote_order(&order).await.unwrap();
    order.stamp = "newer".into();
    store.begin_remote_order(&order).await.unwrap();
    let late = store.settle_remote_order(&there.work, "older", Some("unsure"));
    assert!(!late.await.unwrap());
    assert_eq!(store.remote_orders().await.unwrap(), [order]);
    let work = store.remote_room_work(&there.work).await.unwrap().unwrap();
    assert_eq!(work.stop_problem, None);
}
