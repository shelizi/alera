#![cfg(test)]

use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working};
use super::room_delivery_tests::{
    add_phone, from_phone, let_phone, page, post, prompts, room, state,
};
use crate::management_bot_instructions::conversation_folder;
use alera_core::runtime::{ManagementMobileAccess, RoomDelivery};
use chrono::Utc;
use serde_json::{json, Value};

fn file(fixture: &Fixture, name: &str) -> String {
    let path = fixture.dir.path().join(name);
    std::fs::write(&path, "hi").unwrap();
    path.to_str().unwrap().to_owned()
}

fn without_references(files: &Value) -> Value {
    let mut files = files.clone();
    for file in files.as_array_mut().unwrap() {
        let reference = file.as_object_mut().unwrap().remove("ref");
        assert_eq!(reference.unwrap().as_str().unwrap().len(), 32);
    }
    files
}

pub(super) fn upload(fixture: &Fixture, name: &str) -> String {
    let id = uuid::Uuid::new_v4().to_string();
    let folder = conversation_folder(&fixture.actor.runtime_dir, &fixture.chat);
    crate::management_agent::attachments::upload(&folder, &fixture.chat, &id, name, 0, "YQ==")
        .unwrap();
    id
}

#[tokio::test]
async fn a_bot_gets_files_like_in_its_own_chat_and_in_a_turn_of_their_own() {
    let mut fixture = room().await;
    let bot = json!({"kind":"bot","id":fixture.bot});
    let first = post(&mut fixture, "Begin", json!({"target":bot}))
        .await
        .unwrap();
    fixture
        .actor
        .management_agent
        .test_connect_native(&fixture.generation);
    let (path, id) = (file(&fixture, "notes.txt"), upload(&fixture, "shot.png"));
    let files = json!([{"path":path},{"id":id}]);
    let with_files = json!({"target":bot,"attachments":files});
    let second = post(&mut fixture, "", with_files).await.unwrap();
    assert_eq!(second["attachments"][0]["name"], "notes.txt");
    assert_eq!(second["attachments"][0]["path"], json!(path));
    assert_eq!(second["attachments"][1]["id"], json!(id));
    assert_eq!(second["attachments"][1]["image"], true);
    let third = post(&mut fixture, "Go on", json!({"target":bot}))
        .await
        .unwrap();
    // The program takes both at once, and in this order.
    for waiting in [&first, &second, &third] {
        assert_eq!(
            state(&fixture, waiting).await,
            Some(RoomDelivery::Answering)
        );
    }
    fixture
        .actor
        .management_agent
        .test_join(&fixture.generation);
    let sent = prompts(&fixture);
    let last = sent.last().unwrap();
    assert_eq!(last["message"], second["id"]);
    let shown = without_references(&second["attachments"]);
    assert_eq!(last["attachments"], shown);
    assert!(last["text"].as_str().unwrap().contains("Only files"));

    let reply = json!({"note":true,"replyTo":second["id"]});
    let reply = post(&mut fixture, "Which one?", reply).await.unwrap();
    assert_eq!(reply["quote"]["text"], "notes.txt");
    let page = page(&mut fixture).await;
    assert_eq!(page["messages"][1]["attachments"], second["attachments"]);
    assert!(page["messages"][0].get("attachments").is_none());
}

#[tokio::test]
async fn a_worker_reads_where_the_files_are() {
    let mut fixture = working("claude").await;
    let native = uuid::Uuid::new_v4().to_string();
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    fixture.actor.rooms.enabled = true;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let path = file(&fixture, "plan.md");
    let target = json!({"kind":"assignment","id":"assignment"});
    let more = json!({"target":target,"attachments":[{"path":path}]});
    let sent = post(&mut fixture, "Follow this", more).await.unwrap();
    assert_eq!(sent["text"], "Follow this");
    let shown = page(&mut fixture).await;
    let (text, _) = typed().unwrap_or_else(|| panic!("nothing was typed: {shown}"));
    let text = String::from_utf8(text).unwrap();
    assert!(
        text.contains(&format!("Follow this\n\nAttached files:\n- {path}")),
        "{text}"
    );
    // The places count for the length.
    let more = json!({"target":target,"attachments":[{"path":path}]});
    assert!(post(&mut fixture, &"x".repeat(4090), more).await.is_err());
}

#[tokio::test]
async fn files_must_be_there_and_a_phone_names_no_place() {
    let mut fixture = room().await;
    let note = |files: Value| json!({"note":true,"attachments":files});
    let gone = fixture.dir.path().join("gone.txt");
    for wrong in [
        json!([{"path":gone}]),
        json!([{"path":"notes.txt"}]),
        json!([{"id":uuid::Uuid::new_v4().to_string()}]),
        json!([{}]),
        json!("notes.txt"),
    ] {
        assert!(post(&mut fixture, "Look", note(wrong)).await.is_err());
    }
    assert!(post(&mut fixture, "", note(json!([]))).await.is_err());

    add_phone(&mut fixture).await;
    let_phone(&fixture, ManagementMobileAccess::Control).await;
    let (path, id) = (file(&fixture, "notes.txt"), upload(&fixture, "shot.png"));
    let request = |files: Value| {
        json!({"messageId":uuid::Uuid::new_v4().to_string(),"projectId":"project",
            "text":"","note":true,"attachments":files})
    };
    let refused = from_phone(
        &mut fixture,
        "postRoomMessage",
        request(json!([{"path":path}])),
    );
    assert!(refused.await.is_err());
    let sent = from_phone(&mut fixture, "postRoomMessage", request(json!([{"id":id}])));
    let sent = sent.await.unwrap()["message"].clone();
    let shown = json!([{"id":id,"name":"shot.png","image":true}]);
    assert_eq!(without_references(&sent["attachments"]), shown);
    let page = from_phone(&mut fixture, "roomMessages", json!({}))
        .await
        .unwrap();
    assert_eq!(page["messages"][0]["attachments"], sent["attachments"]);
    let rooms = from_phone(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(
        rooms["room"]["features"],
        json!([
            "attachments",
            "attachmentContent",
            "board",
            "commands",
            "stopAnswer",
            "remoteModelChoice",
            "remoteResults",
            "changes",
            "search",
            "fuzzySearch",
            "pins",
            "undo",
            "recall",
            "wakesADay",
            "reportDelay",
            "reminder",
            "workerLimit",
            "dispatchOrder",
            "leadOrder",
            "reportFormat",
            "quotaAutoResume",
            "quotaHandover",
            "dispatchOrderMode",
            "diskSpaceThresholds",
            "keepWarm",
            "ensureLead",
            "recheckLead",
            "accept",
            "stopWork",
            "updates",
            "followAgents",
            "ownAnswers",
            "severalBots",
            "review",
            "waiting",
            "botCreationPreview",
            "todos"
        ])
    );
    // A message without files is stored as before.
    let store = fixture.actor.runtime_store.clone();
    let id = sent["id"].as_str().unwrap();
    assert_eq!(store.room_message(id).await.unwrap().unwrap().text, "");
    fixture.actor.handle_room_tick(Utc::now()).await;
}
