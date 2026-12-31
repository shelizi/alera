use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::working;
use super::super::room_delivery_tests::{post, room};
use super::super::ServerCommand;
use crate::terminal_host::client::ClientHandle;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedReceiver;

fn listen(fixture: &mut Fixture) -> UnboundedReceiver<ServerCommand> {
    let (inbox, commands) = tokio::sync::mpsc::unbounded_channel();
    fixture.actor.inbox = inbox;
    commands
}

/// Handles the notices that wait and returns what a connected app gets.
async fn shown(
    fixture: &mut Fixture,
    commands: &mut UnboundedReceiver<ServerCommand>,
) -> Vec<Value> {
    let (app, mut events) = ClientHandle::test_channels();
    let app = super::super::actor_test_harness::local_client(app);
    fixture.actor.clients.insert(7, app);
    while let Ok(command) = commands.try_recv() {
        if let ServerCommand::RoomNotice(notice) = command {
            fixture.actor.handle_room_notice(*notice).await;
        }
    }
    let mut all = Vec::new();
    while let Ok(frame) = events.try_recv() {
        let frame = frame.as_json().unwrap();
        if frame["event"] == "roomNotice" {
            all.push(frame["payload"].clone());
        }
    }
    all
}

async fn allow_push(fixture: &Fixture) {
    let store = &fixture.actor.runtime_store;
    let mut settings = store.mobile_push_settings().await.unwrap();
    settings.enabled = true;
    settings.attention = true;
    store.set_mobile_push_settings(&settings).await.unwrap();
}

#[tokio::test]
async fn a_lost_worker_is_announced_once_and_a_phone_gets_no_words() {
    let mut fixture = working("codex").await;
    allow_push(&fixture).await;
    let mut commands = listen(&mut fixture);
    fixture.actor.lose_bot_worker("recipient", "exit").await;
    fixture.actor.lose_bot_worker("recipient", "exit").await;
    let notices = shown(&mut fixture, &mut commands).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    let notice = &notices[0];
    assert_eq!(
        (&notice["kind"], &notice["id"]),
        (&json!("lost"), &json!("assignment"))
    );
    assert_eq!(notice["projectName"], "Fixture");
    assert_eq!(notice["sessionId"], "recipient");
    let title = notice["title"].as_str().unwrap().to_owned();
    assert!(!title.is_empty());

    let pushed = &fixture.actor.account_push.pending_events;
    assert_eq!(pushed.len(), 1);
    assert_eq!(
        (&*pushed[0].category, &*pushed[0].event_type),
        ("attention", "room_lost")
    );
    let sent = format!("{} {} {}", pushed[0].title, pushed[0].body, pushed[0].data);
    assert!(!sent.contains(&title), "{sent}");
    assert_eq!(pushed[0].data["kind"], "roomNotice");
}

#[tokio::test]
async fn a_choice_of_a_bot_is_announced_and_pushed_only_when_allowed() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(&mut fixture, "Add storage", bot).await.unwrap();
    let mut commands = listen(&mut fixture);
    let asked = json!({"questions":[{"question":"Which database?","options":[
        {"label":"SQLite"},{"label":"Postgres"}]}]});
    tool(&mut fixture, "alera.ask_user", asked).await.unwrap();
    let notices = shown(&mut fixture, &mut commands).await;
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["kind"], "question");
    assert!(notices[0]["title"]
        .as_str()
        .unwrap()
        .contains("Which database?"));
    assert!(notices[0]["tabId"].is_null());
    assert!(fixture.actor.account_push.pending_events.is_empty());
}
