use super::bot_worker_tracking_tests::{hook, working};
use super::room_attachments_tests::upload;
use super::room_delivery_tests::{add_phone, call, from_phone, let_phone, post, room};
use alera_core::runtime::ManagementMobileAccess;
use serde_json::{json, Value};

fn texts(answer: &Value) -> Vec<String> {
    let messages = answer["messages"].as_array().unwrap().iter();
    messages
        .map(|item| item["text"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn messages_are_found_by_words_author_project_and_time() {
    let mut fixture = working("codex").await;
    fixture.actor.rooms.enabled = true;
    let note = json!({"note":true});
    post(&mut fixture, "Release 100% on Friday", note.clone())
        .await
        .unwrap();
    post(&mut fixture, "Release 1000 later", note.clone())
        .await
        .unwrap();
    let native = uuid::Uuid::new_v4().to_string();
    hook(&mut fixture, "codex", &native, "Stop", "The release is out").await;
    let mut find = async |request: Value| call(&mut fixture, "searchRoomMessages", request).await;

    let found = find(json!({"text":" release "})).await.unwrap();
    assert_eq!(texts(&found).len(), 3);
    assert_eq!(found["hasMore"], false);
    assert_eq!(found["assignments"][0]["id"], "assignment");
    // Signs of a pattern are only signs.
    let found = find(json!({"text":"100%"})).await.unwrap();
    assert_eq!(texts(&found), ["Release 100% on Friday"]);
    for (author, count) in [
        (json!({"kind":"user"}), 2),
        (json!({"kind":"worker"}), 1),
        (json!({"kind":"worker","id":"assignment"}), 1),
        (json!({"kind":"worker","id":"other"}), 0),
        (json!({"kind":"bot"}), 0),
        (json!({"agentType":"codex"}), 1),
        (json!({"agentType":"claude"}), 0),
    ] {
        let request = json!({"text":"release","author":author});
        let found = find(request).await.unwrap();
        assert_eq!(texts(&found).len(), count, "{author}");
    }
    let one = find(json!({"text":"release","limit":1})).await.unwrap();
    assert_eq!((&one["hasMore"], texts(&one).len()), (&json!(true), 1));
    let before = one["messages"][0]["sequence"].clone();
    let request = json!({"text":"release","limit":1,"beforeSequence":before});
    let next = find(request).await.unwrap();
    assert_eq!(texts(&next), ["Release 1000 later"]);
    let past = json!({"until":"2020-01-01T00:00:00Z"});
    assert!(texts(&find(past).await.unwrap()).is_empty());
    let since = json!({"from":"2020-01-01T02:00:00+02:00","projectId":"project"});
    assert!(texts(&find(since).await.unwrap()).len() >= 3);
    let elsewhere = json!({"text":"release","projectId":"other"});
    assert!(texts(&find(elsewhere).await.unwrap()).is_empty());
    for wrong in [
        json!({}),
        json!({"text":"  "}),
        json!({"limit":5}),
        json!({"text":"a","limit":0}),
        json!({"text":"a","from":"yesterday"}),
        json!({"text":"a","author":{"id":"assignment"}}),
        json!({"text":"x".repeat(201)}),
    ] {
        assert!(find(wrong.clone()).await.is_err(), "{wrong}");
    }
}

#[tokio::test]
async fn pinned_messages_stay_at_the_top() {
    let mut fixture = room().await;
    let mut ids = Vec::new();
    for n in 0..21 {
        let text = format!("{n} {}", "x".repeat(400));
        let message = post(&mut fixture, &text, json!({"note":true}))
            .await
            .unwrap();
        ids.push(message["id"].clone());
    }
    let pin = |id: &Value, pinned: bool| json!({"messageId":id,"pinned":pinned});
    for id in &ids[..20] {
        call(&mut fixture, "pinRoomMessage", pin(id, true))
            .await
            .unwrap();
    }
    let error = call(&mut fixture, "pinRoomMessage", pin(&ids[20], true)).await;
    assert!(error.unwrap_err().contains("20 messages"));
    // Pinning again changes nothing, and there is room after unpinning.
    call(&mut fixture, "pinRoomMessage", pin(&ids[0], true))
        .await
        .unwrap();
    call(&mut fixture, "pinRoomMessage", pin(&ids[3], false))
        .await
        .unwrap();
    call(&mut fixture, "pinRoomMessage", pin(&ids[20], true))
        .await
        .unwrap();
    assert!(
        call(&mut fixture, "pinRoomMessage", pin(&json!("gone"), true))
            .await
            .is_err()
    );
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    let pins = rooms["room"]["pins"].as_array().unwrap().clone();
    assert_eq!(pins.len(), 20);
    assert_eq!((&pins[0]["id"], &pins[19]["id"]), (&ids[20], &ids[0]));
    assert_eq!(pins[0]["text"].as_str().unwrap().len(), 300);

    add_phone(&mut fixture).await;
    let_phone(&fixture, ManagementMobileAccess::ReadOnly).await;
    let refused = from_phone(&mut fixture, "pinRoomMessage", pin(&ids[0], false));
    assert!(refused.await.is_err());
    let found = from_phone(&mut fixture, "searchRoomMessages", json!({"text":"20 x"}));
    assert_eq!(found.await.unwrap()["messages"][0]["id"], ids[20]);
    let_phone(&fixture, ManagementMobileAccess::Control).await;
    let id = upload(&fixture, "shot.png");
    let sent = json!({"note":true,"attachments":[{"id":id}]});
    let sent = post(&mut fixture, "With a picture", sent).await.unwrap();
    let unpin = from_phone(&mut fixture, "pinRoomMessage", pin(&ids[0], false));
    unpin.await.unwrap();
    let request = pin(&sent["id"], true);
    from_phone(&mut fixture, "pinRoomMessage", request)
        .await
        .unwrap();
    let rooms = from_phone(&mut fixture, "rooms", json!({})).await.unwrap();
    let first = &rooms["room"]["pins"][0]["attachments"][0];
    assert_eq!(first["name"], "shot.png");
    assert!(first.get("path").is_none());
}
