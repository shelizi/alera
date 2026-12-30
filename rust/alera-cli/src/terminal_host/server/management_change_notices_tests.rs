use super::super::room_delivery_tests::{call, room};
use super::super::ClientState;
use crate::terminal_host::client::{ClientFrame, ClientHandle};
use crate::terminal_host::protocol::event;
use crate::terminal_host::server::actor_test_harness::mobile_client;
use serde_json::{json, Value};

/// The events an app or a phone gets while `client` is connected.
macro_rules! told {
    ($fixture:expr, $client:expr, $change:expr) => {{
        let (handle, mut heard) = ClientHandle::test_channels();
        $fixture.actor.clients.insert(99, $client(handle));
        $change;
        $fixture.actor.clients.remove(&99);
        let mut told = Vec::<Value>::new();
        while let Ok(frame) = heard.try_recv() {
            let frame = match frame {
                ClientFrame::OrderedControl { frame, .. } => *frame,
                other => other,
            };
            match frame {
                ClientFrame::SharedJson(shared) => told.push(shared.value().clone()),
                ClientFrame::Json(value) => told.push(value),
                _ => {}
            }
        }
        told
    }};
}

fn app(handle: ClientHandle) -> ClientState {
    ClientState::local(handle, true)
}

fn names(told: &[Value]) -> Vec<&str> {
    told.iter()
        .filter_map(|one| one["event"].as_str())
        .collect()
}

#[tokio::test]
async fn a_saved_bot_is_told_without_its_content() {
    let mut fixture = room().await;
    let mut bots = call(&mut fixture, "bots", json!({})).await.unwrap();
    assert_eq!(bots["changesAnnounced"], true);
    bots["bots"][0]["purpose"] = json!("Another purpose");
    let save = json!({"expectedRevision":bots["revision"],"bots":bots["bots"]});
    let told = told!(fixture, app, {
        call(&mut fixture, "saveBots", save).await.unwrap()
    });
    let changed: Vec<_> = told
        .iter()
        .filter(|one| one["event"] == "managementBotsChanged")
        .collect();
    assert_eq!(changed.len(), 1);
    let fields = changed[0]["payload"].as_object().unwrap();
    assert_eq!(fields.keys().collect::<Vec<_>>(), ["revision"]);
    assert!(names(&told).contains(&"roomsChanged"), "it names Bots");
}

#[tokio::test]
async fn another_lead_is_told_to_the_bot_list() {
    let mut fixture = room().await;
    let bot = fixture.bot.clone();
    let told = told!(fixture, app, {
        call(&mut fixture, "setRoomLead", json!({"botId":bot}))
            .await
            .unwrap()
    });
    assert!(names(&told).contains(&"managementBotsChanged"));
}

#[tokio::test]
async fn a_phone_without_access_hears_nothing_about_bots() {
    let mut fixture = room().await;
    // Access from the phone is off until the user turns it on.
    let phone = |handle| mobile_client(handle, "phone");
    let told = told!(fixture, phone, fixture.actor.notice_lead().await);
    assert!(!names(&told).contains(&"managementBotsChanged"));
}

#[tokio::test]
async fn the_group_chat_follows_its_agents_and_what_work_starts_with() {
    let mut fixture = room().await;
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["changesAnnounced"], true);
    let chat = fixture.chat.clone();
    let told = told!(fixture, app, fixture.actor.notice_room_of(&chat).await);
    assert_eq!(names(&told), ["roomsChanged"]);
    let told = told!(fixture, app, fixture.actor.notice_room_of("other").await);
    assert!(told.is_empty());
    for (name, shown) in [
        ("workspacesChanged", true),
        ("agentProfilesChanged", true),
        ("gitFavoritesChanged", false),
    ] {
        let told = told!(fixture, app, {
            fixture
                .actor
                .broadcast_authenticated(event(name, json!({})))
        });
        assert_eq!(names(&told).contains(&"roomsChanged"), shown, "{name}");
    }
}
