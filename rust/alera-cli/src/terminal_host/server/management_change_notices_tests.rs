use super::super::room_delivery_tests::{call, post, room};
use super::super::room_questions_tests::{bot_creation_room, propose_bot};
use super::super::ClientState;
use crate::terminal_host::client::{ClientFrame, ClientHandle};
use crate::terminal_host::protocol::event;
use crate::terminal_host::server::actor_test_harness::mobile_client;
use alera_core::management_acp::ManagementProvider;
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
async fn a_confirmed_bot_is_told_even_when_its_chat_is_not_created() {
    for chat_works in [true, false] {
        let (mut fixture, _) = bot_creation_room(true).await;
        let question = propose_bot(&mut fixture, "Review Bot").await["questionId"].clone();
        let store = fixture.actor.runtime_store.clone();
        let asked = store.room_questions(question.as_str().unwrap()).await;
        let draft = asked.unwrap().unwrap().confirm.unwrap().bot_creation;
        if !chat_works {
            // The ID is taken by a conversation with another Agent.
            let chat = draft.unwrap().home_session_id;
            store
                .create_management_session(&chat, ManagementProvider::Claude, "Other", false)
                .await
                .unwrap();
        }
        let id = uuid::Uuid::new_v4().to_string();
        let decision = json!({"messageId":id,"questionId":question,"approved":true});
        let result;
        let told = told!(fixture, app, {
            result = call(&mut fixture, "resolveBotCreationQuestion", decision)
                .await
                .unwrap()
        });
        assert_eq!(result["kind"], "botCreated");
        assert_eq!(result["chatReady"], chat_works);
        assert!(names(&told).contains(&"managementBotsChanged"));
        assert_eq!(store.management_bots().await.unwrap().bots.len(), 2);
    }
}

#[tokio::test]
async fn a_pinned_message_is_told_to_the_group_chat() {
    let mut fixture = room().await;
    let message = post(&mut fixture, "Keep this", json!({})).await.unwrap();
    for pinned in [true, false] {
        let pin = json!({"messageId":message["id"],"pinned":pinned});
        let told = told!(fixture, app, {
            call(&mut fixture, "pinRoomMessage", pin).await.unwrap()
        });
        assert!(names(&told).contains(&"roomsChanged"));
    }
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

#[tokio::test]
async fn favorite_branches_an_agent_changed_reach_the_open_apps() {
    let mut fixture = room().await;
    fixture
        .actor
        .management_agent
        .test_begin_action_turn(&fixture.generation);
    let agent = &fixture.actor.management_agent;
    let lease = agent.search_lease(&fixture.generation, &fixture.token);
    let lease = lease.unwrap();
    let clients: [fn(ClientHandle) -> ClientState; 2] =
        [app, |handle| mobile_client(handle, "phone")];
    for changed in [true, false] {
        let result = json!({"kind":"branchFavorites","changed":changed});
        for client in clients {
            let told = told!(fixture, client, {
                let (lease, result) = (lease.clone(), Ok(result.clone()));
                fixture.actor.finish_management_lookup(2, 1, lease, result)
            });
            assert_eq!(names(&told).contains(&"gitFavoritesChanged"), changed);
        }
    }
}
