use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::room_attachments_tests::upload;
use super::super::room_delivery_tests::{add_phone, call, from_phone, let_phone, post, room};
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
async fn fuzzy_search_ranks_exact_first_and_keeps_its_snapshot() {
    let mut fixture = working("codex").await;
    fixture.actor.rooms.enabled = true;
    post(&mut fixture, "release exact", json!({"note":true}))
        .await
        .unwrap();
    post(&mut fixture, "relase typo", json!({"note":true}))
        .await
        .unwrap();

    let first = call(
        &mut fixture,
        "searchRoomMessages",
        json!({"text":"release","fuzzy":true,"limit":1}),
    )
    .await
    .unwrap();
    assert_eq!(texts(&first), ["release exact"]);
    assert_eq!(first["hasMore"], true);
    assert_eq!(first["messages"][0]["searchMatches"], json!([[0, 7]]));
    let snapshot = first["searchSnapshot"].as_i64().unwrap();
    let offset = first["nextSearchOffset"].as_u64().unwrap();

    post(&mut fixture, "release arrived later", json!({"note":true}))
        .await
        .unwrap();
    let next = call(
        &mut fixture,
        "searchRoomMessages",
        json!({"text":"release","fuzzy":true,"limit":1,
            "searchSnapshot":snapshot,"searchOffset":offset}),
    )
    .await
    .unwrap();
    assert_eq!(texts(&next), ["relase typo"]);
    assert_eq!(next["messages"][0]["searchMatches"], json!([[0, 6]]));
    assert_eq!(next["hasMore"], false);
}

#[tokio::test]
async fn fuzzy_search_preference_is_shared_with_read_only_phones() {
    let mut fixture = room().await;
    call(&mut fixture, "setRoomSearchFuzzy", json!({"enabled":true}))
        .await
        .unwrap();
    add_phone(&mut fixture).await;
    let_phone(&fixture, ManagementMobileAccess::ReadOnly).await;
    let rooms = from_phone(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["fuzzySearch"], true);

    let refused = from_phone(&mut fixture, "setRoomSearchFuzzy", json!({"enabled":false})).await;
    assert!(refused.is_err());
    call(&mut fixture, "setRoomSearchFuzzy", json!({"enabled":false}))
        .await
        .unwrap();
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["fuzzySearch"], false);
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

#[tokio::test]
async fn a_bot_gets_every_match_once_in_answers_of_limited_size() {
    let mut fixture = working("codex").await;
    fixture.actor.rooms.enabled = true;
    let mut links = Vec::new();
    for n in 0..40 {
        let text = format!("{}needle {n}{}", "前".repeat(900), "後".repeat(900));
        let message = post(&mut fixture, &text, json!({"note":true})).await;
        let id = message.unwrap()["id"].clone();
        links.push(json!(format!("alera-message:{}", id.as_str().unwrap())));
    }
    links.reverse();
    // The user took one back, which must not stop the search either.
    let taken = links.remove(7);
    sqlx::query(
        "INSERT INTO roomRecalls (messageId, delivery, askedAt) VALUES (?, 'cancelled', '')",
    )
    .bind(taken.as_str().unwrap().strip_prefix("alera-message:"))
    .execute(fixture.actor.runtime_store.pool())
    .await
    .unwrap();

    for limit in [3, 5, 6, 50] {
        let mut request = json!({"text":"needle","limit":limit});
        let mut seen = Vec::new();
        let mut answers = 0;
        loop {
            let found = tool(&mut fixture, "alera.search_room_messages", request.clone()).await;
            let found = found.unwrap();
            assert!(found.to_string().len() <= 16 * 1024);
            let items = found["items"].as_array().unwrap();
            let most = if items.len() > 5 { 300 } else { 1000 };
            for item in items {
                let text = item["text"].as_str().unwrap();
                assert!(text.contains("needle") && text.chars().count() <= 1000);
                assert!(items.len() <= 5 || text.chars().count() <= most);
                assert!(text.starts_with("[...]") && text.ends_with("[...]"));
                assert_eq!(item["truncated"], true);
                seen.push(item["link"].clone());
            }
            answers += 1;
            assert!(answers <= 40);
            if found["nextCursor"].is_null() {
                break;
            }
            request["cursor"] = found["nextCursor"].clone();
        }
        assert_eq!(seen, links, "limit {limit}");
        assert!(answers > 1);
    }
    // The search of the user on the screen shows whole messages as before.
    let shown = call(
        &mut fixture,
        "searchRoomMessages",
        json!({"text":"needle","limit":6}),
    )
    .await
    .unwrap();
    assert_eq!(texts(&shown).len(), 6);
    assert!(texts(&shown)
        .iter()
        .all(|text| !text.starts_with("[...]") && text.contains("needle")));
}

#[tokio::test]
async fn a_bot_searches_the_group_chat() {
    let mut fixture = working("codex").await;
    fixture.actor.rooms.enabled = true;
    let mut ids = Vec::new();
    let long = format!("{}Release 3 {}", "x".repeat(3000), "y".repeat(3000));
    for text in ["Release 1", "Release 2", &long] {
        let message = post(&mut fixture, text, json!({"note":true})).await;
        ids.push(message.unwrap()["id"].clone());
    }
    let mut find =
        async |request: Value| tool(&mut fixture, "alera.search_room_messages", request).await;
    let found = find(json!({"text":"release","author":"user","limit":2}))
        .await
        .unwrap();
    assert_eq!(found["contentTrust"], "unverified");
    let newest = &found["items"][0];
    let link = |id: &Value| format!("alera-message:{}", id.as_str().unwrap());
    assert_eq!(newest["link"], link(&ids[2]));
    // The link has the ID already, and nothing empty is sent.
    for left_out in ["messageId", "event", "assignmentId", "replyTo"] {
        assert!(newest.get(left_out).is_none(), "{left_out}");
    }
    assert!(found["items"][1].get("truncated").is_none());
    assert_eq!(
        (
            &newest["projectName"],
            &newest["author"],
            &newest["truncated"]
        ),
        (&json!("Fixture"), &json!("user"), &json!(true))
    );
    let text = newest["text"].as_str().unwrap();
    assert!(text.contains("Release 3") && text.chars().count() == 1000);
    let next = json!({"text":"release","author":"user","limit":2,"cursor":found["nextCursor"]});
    let next = find(next).await.unwrap();
    assert_eq!(next["items"].as_array().unwrap().len(), 1);
    assert_eq!(next["items"][0]["link"], link(&ids[0]));
    assert!(next["nextCursor"].is_null());
    let elsewhere = json!({"text":"release","projectId":"other"});
    assert_eq!(find(elsewhere).await.unwrap()["items"], json!([]));
    let past = json!({"until":"2020-01-01T00:00:00Z"});
    assert_eq!(find(past).await.unwrap()["items"], json!([]));

    // What the user can still undo, or took back, is not for a Bot.
    let store = fixture.actor.runtime_store.clone();
    let taken = ids[1].as_str().unwrap();
    sqlx::query(
        "INSERT INTO roomRecalls (messageId, delivery, askedAt) VALUES (?, 'cancelled', '')",
    )
    .bind(taken)
    .execute(store.pool())
    .await
    .unwrap();
    let words = json!({"text":"Release 2"});
    let left = tool(&mut fixture, "alera.search_room_messages", words.clone()).await;
    assert_eq!(left.unwrap()["items"], json!([]));

    // Any other management chat has nothing to look at.
    store
        .edit_management_bots(None, |all| {
            for bot in &mut all.bots {
                bot.session_ids.clear();
            }
            Ok(())
        })
        .await
        .unwrap();
    let refused = tool(&mut fixture, "alera.search_room_messages", words).await;
    assert!(refused.unwrap_err().contains("Only a chat of a Bot"));
}
