use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::room_delivery_tests::{call, room};
use serde_json::{json, Value};

async fn row(fixture: &mut Fixture, chat: &str) -> Value {
    let rows = call(fixture, "sessions", json!({"includeArchived":true})).await;
    let rows = rows.unwrap();
    let mut items = rows["items"].as_array().unwrap().iter();
    items.find(|row| row["record"]["id"] == chat).unwrap().clone()
}

async fn rename(fixture: &mut Fixture, chat: &str, title: &str) -> Result<Value, String> {
    let known = row(fixture, chat).await;
    let payload = json!({"managementSessionId":chat,"title":title,"pinned":false,
        "expectedRevision":known["record"]["revision"],"archived":false});
    let answer = call(fixture, "updateSession", payload).await;
    answer.map_err(|error| format!("{error:?}"))
}

#[tokio::test]
async fn the_main_chat_and_its_bot_share_one_name() {
    let mut fixture = room().await;
    let (bot, home) = (fixture.bot.clone(), fixture.chat.clone());
    let known = row(&mut fixture, &home).await;
    let name = known["bot"]["name"].clone();
    assert_eq!((&known["bot"]["id"], &known["bot"]["home"]), (&json!(bot), &json!(true)));
    assert_eq!((&known["record"]["title"], &known["bot"]["lead"]), (&name, &json!(false)));

    let saved = rename(&mut fixture, &home, "Release Lead").await.unwrap();
    assert_eq!(saved["record"]["title"], "Release Lead");
    let mut bots = call(&mut fixture, "bots", json!({})).await.unwrap();
    assert_eq!(bots["bots"][0]["name"], "Release Lead");
    assert!(rename(&mut fixture, &home, &"n".repeat(81)).await.is_err());

    // A second chat keeps its own name, except for the default one.
    let other = uuid::Uuid::new_v4().to_string();
    let group = uuid::Uuid::new_v4().to_string();
    for (id, title) in [(&other, "Fix CI"), (&group, "Release Lead in Group Chat")] {
        let create = json!({"botId":bot,"managementSessionId":id,"provider":"codex","title":title});
        call(&mut fixture, "createBotSession", create).await.unwrap();
    }
    let before = row(&mut fixture, &home).await["record"]["revision"].clone();
    bots = call(&mut fixture, "bots", json!({})).await.unwrap();
    bots["bots"][0]["name"] = json!("Scout Updated");
    let save = json!({"expectedRevision":bots["revision"],"bots":bots["bots"]});
    call(&mut fixture, "saveBots", save).await.unwrap();
    let now = row(&mut fixture, &home).await;
    assert_eq!(now["record"]["title"], "Scout");
    // An app that still shows the old name cannot bring it back.
    assert_ne!(now["record"]["revision"], before);
    assert_eq!(row(&mut fixture, &group).await["record"]["title"], "Scout in Group Chat");
    let kept = row(&mut fixture, &other).await;
    assert_eq!((&kept["record"]["title"], &kept["bot"]["home"]), (&json!("Fix CI"), &json!(false)));

    rename(&mut fixture, &other, "Fix the Build").await.unwrap();
    let bots = call(&mut fixture, "bots", json!({})).await.unwrap();
    assert_eq!(bots["bots"][0]["name"], "Scout");
}

#[tokio::test]
async fn a_pinned_chat_comes_first_and_a_main_chat_is_pinned_with_its_bot() {
    let mut fixture = room().await;
    let (bot, home) = (fixture.bot.clone(), fixture.chat.clone());
    let other = uuid::Uuid::new_v4().to_string();
    let create = json!({"botId":bot,"managementSessionId":other,"provider":"codex","title":"Fix CI"});
    call(&mut fixture, "createBotSession", create).await.unwrap();
    pin(&mut fixture, &other, true).await;
    assert_eq!(first(&mut fixture).await, other);
    let bots = call(&mut fixture, "bots", json!({})).await.unwrap();
    assert!(bots["bots"][0]["pinned"] != true);

    pin(&mut fixture, &other, false).await;
    pin(&mut fixture, &home, true).await;
    assert_eq!(first(&mut fixture).await, home);
    let mut bots = call(&mut fixture, "bots", json!({})).await.unwrap();
    assert_eq!(bots["bots"][0]["pinned"], true);
    bots["bots"][0]["pinned"] = json!(false);
    let save = json!({"expectedRevision":bots["revision"],"bots":bots["bots"]});
    call(&mut fixture, "saveBots", save).await.unwrap();
    assert_eq!(row(&mut fixture, &home).await["record"]["pinned"], false);
}

/// The chats an app was told about, once each.
async fn told(fixture: &mut Fixture, saves: Value) -> std::collections::BTreeSet<String> {
    use crate::terminal_host::client::{ClientFrame, ClientHandle};
    let (app, mut heard) = ClientHandle::test_channels();
    let app = super::super::ClientState::local(app, true);
    fixture.actor.clients.insert(99, app);
    call(fixture, "saveBots", saves).await.unwrap();
    fixture.actor.clients.remove(&99);
    let mut chats = std::collections::BTreeSet::new();
    while let Ok(frame) = heard.try_recv() {
        let frame = match frame {
            ClientFrame::OrderedControl { frame, .. } => *frame,
            other => other,
        };
        let value = match frame {
            ClientFrame::SharedJson(shared) => shared.value().clone(),
            ClientFrame::Json(value) => value,
            _ => continue,
        };
        if value["event"] == "managementSessionChanged" {
            let chat = value["payload"]["managementSessionId"].as_str();
            chats.insert(chat.unwrap().to_owned());
        }
    }
    chats
}

#[tokio::test]
async fn apps_are_told_when_a_bot_renames_its_chats() {
    let mut fixture = room().await;
    let home = fixture.chat.clone();
    let mut bots = call(&mut fixture, "bots", json!({})).await.unwrap();
    bots["bots"][0]["purpose"] = json!("Another purpose");
    let save = json!({"expectedRevision":bots["revision"],"bots":bots["bots"]});
    assert!(!told(&mut fixture, save).await.contains(&home));
    let mut bots = call(&mut fixture, "bots", json!({})).await.unwrap();
    bots["bots"][0]["name"] = json!("Scout");
    let save = json!({"expectedRevision":bots["revision"],"bots":bots["bots"]});
    assert!(told(&mut fixture, save).await.contains(&home));
}

async fn pin(fixture: &mut Fixture, chat: &str, pinned: bool) {
    let record = row(fixture, chat).await["record"].clone();
    let payload = json!({"managementSessionId":chat,"title":record["title"],"pinned":pinned,
        "expectedRevision":record["revision"],"archived":false});
    call(fixture, "updateSession", payload).await.unwrap();
}

async fn first(fixture: &mut Fixture) -> String {
    let rows = call(fixture, "sessions", json!({})).await.unwrap();
    rows["items"][0]["record"]["id"].as_str().unwrap().to_owned()
}
