//! What the Host decides about a message from how a write or a request went.
//! See the table in `alera-core`, `room_delivery_states`.
#![cfg(test)]

use super::bot_worker_tracking_tests::working;
use super::room_delivery_tests::{call, post, prompts, room, state};
use crate::terminal_host::session::NOT_TYPED;
use alera_core::runtime::{NewRoomMessage, RoomDelivery, RoomTarget, RoomTargetKind, RuntimeStore};
use chrono::Utc;
use serde_json::{json, Value};

use RoomDelivery::{Delivered, Failed, Queued, Sending, Uncertain};

fn writes() -> [(Option<String>, RoomDelivery); 3] {
    [
        (None, Delivered),
        (Some(format!("The write failed: {NOT_TYPED}")), Queued),
        (Some("The write stopped.".to_owned()), Uncertain),
    ]
}

/// A message to the worker that is being typed.
async fn on_its_way(store: &RuntimeStore) -> Value {
    let message = waiting_for(store, "assignment").await;
    let id = message["id"].as_str().unwrap();
    let moved = store.move_room_message(id, Queued, Sending, None);
    assert!(moved.await.unwrap());
    message
}

/// A message that waits for the worker of this assignment.
async fn waiting_for(store: &RuntimeStore, assignment: &str) -> Value {
    let id = uuid::Uuid::new_v4().to_string();
    let message = NewRoomMessage {
        id: id.clone(),
        project_id: Some("project".into()),
        text: "Add a test".into(),
        target: Some(RoomTarget {
            kind: RoomTargetKind::Assignment,
            id: assignment.into(),
            name: "Worker".into(),
        }),
        ..Default::default()
    };
    store.post_room_message(message, Utc::now()).await.unwrap();
    json!({"id":id})
}

#[tokio::test]
async fn a_write_to_a_worker_decides_what_became_of_the_message() {
    let mut fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    for (error, after) in writes() {
        let message = on_its_way(&store).await;
        let id = message["id"].as_str().unwrap();
        let actor = &mut fixture.actor;
        actor.finish_room_worker_message(id, error.clone()).await;
        assert_eq!(state(&fixture, &message).await, Some(after), "{error:?}");
        // Only a message that is being sent is changed.
        let actor = &mut fixture.actor;
        actor.finish_room_worker_message(id, None).await;
        assert_eq!(state(&fixture, &message).await, Some(after), "{error:?}");
    }
}

#[tokio::test]
async fn a_write_of_a_request_to_ignore_decides_what_became_of_it() {
    let fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    for (error, after) in writes() {
        let message = on_its_way(&store).await;
        let id = message["id"].as_str().unwrap();
        assert!(store.ask_to_ignore(id, Utc::now()).await.unwrap());
        let moved = store.move_room_recall(id, Queued, Sending);
        assert!(moved.await.unwrap());
        let finished = fixture.actor.finish_worker_recall(id, error.as_deref());
        finished.await.unwrap();
        let recall: String =
            sqlx::query_scalar("SELECT delivery FROM roomRecalls WHERE messageId=?")
                .bind(id)
                .fetch_one(store.pool())
                .await
                .unwrap();
        assert_eq!(json!(recall), json!(after), "{error:?}");
    }
}

#[tokio::test]
async fn an_uncertain_message_is_not_retried() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let message = post(&mut fixture, "Delete it", bot).await.unwrap();
    let store = fixture.actor.runtime_store.clone();
    let id = message["id"].as_str().unwrap();
    let answering = RoomDelivery::Answering;
    let moved = store.move_room_message(id, answering, Uncertain, None);
    assert!(moved.await.unwrap());
    let sent = prompts(&fixture).len();

    let request = json!({"messageId":id});
    let retried = call(&mut fixture, "retryRoomMessage", request.clone()).await;
    assert!(retried.is_err());
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(state(&fixture, &message).await, Some(Uncertain));
    assert_eq!(prompts(&fixture).len(), sent);

    // One that surely never arrived can be retried.
    let moved = store.move_room_message(id, Uncertain, Failed, None);
    assert!(moved.await.unwrap());
    call(&mut fixture, "retryRoomMessage", request)
        .await
        .unwrap();
    assert_eq!(state(&fixture, &message).await, Some(Queued));
}

#[tokio::test]
async fn a_worker_that_is_gone_fails_the_message() {
    let mut fixture = working("claude").await;
    fixture.actor.rooms.enabled = true;
    let store = fixture.actor.runtime_store.clone();
    let waiting = waiting_for(&store, "missing").await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert_eq!(state(&fixture, &waiting).await, Some(Failed));

    let interrupted = waiting_for(&store, "missing").await;
    let id = interrupted["id"].as_str().unwrap();
    let moved = store.move_room_message(id, Queued, Sending, None);
    assert!(moved.await.unwrap());
    fixture.actor.handle_room_worker_interrupted(id).await;
    assert_eq!(state(&fixture, &interrupted).await, Some(Failed));
}

#[tokio::test]
async fn a_message_that_cannot_be_written_any_more_has_failed() {
    let mut fixture = working("claude").await;
    fixture.actor.rooms.enabled = true;
    let store = fixture.actor.runtime_store.clone();
    let message = on_its_way(&store).await;
    fixture.actor.sessions.remove("recipient");
    let id = message["id"].as_str().unwrap();
    fixture.actor.handle_room_worker_interrupted(id).await;
    assert_eq!(state(&fixture, &message).await, Some(Failed));
}
