use super::super::actor_test_harness::local_client;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::room_delivery_tests::{call, room};
use super::*;
use crate::terminal_host::client::ClientHandle;
use serde_json::json;
use tokio::sync::mpsc;

async fn led() -> Fixture {
    let mut fixture = room().await;
    let bot = json!({"projectId":"project","botId":fixture.bot});
    call(&mut fixture, "setRoomLead", bot).await.unwrap();
    fixture
}

fn connect(fixture: &mut Fixture) {
    let (control, _) = mpsc::unbounded_channel();
    let (terminal, _) = mpsc::channel(8);
    let handle = ClientHandle::new(control, terminal);
    let id = 4242;
    fixture.actor.clients.insert(id, local_client(handle));
}

#[test]
fn a_lead_that_cannot_start_is_tried_less_and_less() {
    let now = Instant::now();
    let mut presence = LeadPresence::default();
    presence.started(now);
    assert!(presence.starting);
    let mut last = Duration::ZERO;
    for _ in 0..3 {
        presence.failed(now);
        let wait = presence.not_before.unwrap() - now;
        assert!(!presence.starting && wait > last);
        last = wait;
    }
    presence.failed(now);
    assert_eq!(presence.not_before.unwrap() - now, last);
    presence.forget_failures();
    assert!(presence.not_before.is_none() && presence.failures == 0);
}

#[tokio::test]
async fn the_lead_stays_online_only_while_someone_is_connected() {
    let mut fixture = led().await;
    let chat = fixture.chat.clone();
    fixture.actor.clients.clear();
    fixture.actor.keep_lead_online().await;
    assert!(!fixture.actor.management_agent.is_kept_online(&chat));

    connect(&mut fixture);
    fixture.actor.rooms.lead.starting = true;
    fixture.actor.keep_lead_online().await;
    assert!(fixture.actor.management_agent.is_kept_online(&chat));
    // It is ready, so there is nothing left to wait for.
    assert!(!fixture.actor.rooms.lead.starting);
    assert!(fixture.actor.rooms.lead.timer.is_none());
    // Being ready is no work that keeps an app from closing the Host.
    assert_eq!(fixture.actor.management_agent.working_count(), 0);
    assert_eq!(fixture.actor.management_agent.active_count(), 1);

    fixture.actor.clients.clear();
    fixture.actor.keep_lead_online().await;
    assert!(!fixture.actor.management_agent.is_kept_online(&chat));
}

#[tokio::test]
async fn a_lead_whose_conversation_is_gone_gets_a_new_one() {
    let mut fixture = led().await;
    let chat = fixture.chat.clone();
    fixture.actor.management_agent = Default::default();
    let store = fixture.actor.runtime_store.clone();
    // The fixture launched its Agent, but none ever told its conversation.
    let launched = store.management_session(&chat).await.unwrap().unwrap();
    let generation = launched.last_generation.unwrap();
    store
        .bind_management_native_session(&chat, &generation, "gone", true)
        .await
        .unwrap();
    let before = store.management_session(&chat).await.unwrap().unwrap();
    fixture.actor.renew_lead_conversation(&chat).await.unwrap();
    let after = store.management_session(&chat).await.unwrap().unwrap();
    assert_eq!(after.provider, before.provider);
    assert!(after.native_session_id.is_none() && !after.launch_attempted);
    let refused = crate::management_acp_transport::AcpError::Remote(-32002);
    assert!(is_refusal(&refused.to_string()));
    assert!(!is_refusal("ACP adapter ended"));
}

#[tokio::test]
async fn a_lead_that_ended_too_early_waits_before_it_starts_again() {
    let mut fixture = led().await;
    connect(&mut fixture);
    fixture.actor.management_agent = Default::default();
    fixture.actor.rooms.lead.starting = true;
    fixture.actor.keep_lead_online().await;
    assert_eq!(fixture.actor.rooms.lead.failures, 1);
    assert_eq!(fixture.actor.management_agent.active_count(), 0);
    assert!(fixture.actor.rooms.lead.timer.is_some());
}

/// How often an app was told since the last question.
fn told(events: &mut mpsc::UnboundedReceiver<crate::terminal_host::client::ClientFrame>) -> usize {
    let mut count = 0;
    while let Ok(frame) = events.try_recv() {
        count += usize::from(format!("{frame:?}").contains("roomsChanged"));
    }
    count
}

#[tokio::test]
async fn every_app_hears_of_a_change_that_was_confirmed_later() {
    let mut fixture = led().await;
    let (control, mut events) = mpsc::unbounded_channel();
    let (terminal, _) = mpsc::channel(8);
    let handle = ClientHandle::new(control, terminal);
    fixture.actor.clients.insert(4242, local_client(handle));
    fixture.actor.show_lead_changes().await;
    told(&mut events);
    fixture.actor.show_lead_changes().await;
    assert_eq!(told(&mut events), 0);

    let chat = fixture.chat.clone();
    let option = |now: &str| {
        serde_json::from_value(json!([{"id":"model","name":"Model","category":"model",
            "currentValue":now,"options":[{"value":"m1","name":"First"},
            {"value":"m2","name":"Second"}]}]))
        .unwrap()
    };
    let agent = &fixture.actor.management_agent;
    agent.offer_for_test(&chat, option("m1"), true);
    fixture.actor.keep_lead_online().await;
    assert_eq!(told(&mut events), 1);
    // Not confirmed yet, so it is looked at again.
    assert!(fixture.actor.rooms.lead.timer.is_some());
    let agent = &fixture.actor.management_agent;
    agent.offer_for_test(&chat, option("m2"), false);
    fixture.actor.keep_lead_online().await;
    assert_eq!(told(&mut events), 1);
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["lead"]["modelName"], "Second");
    assert!(rooms["room"]["lead"]["usage"]["used"].is_null());

    let agent = &fixture.actor.management_agent;
    agent.use_context_for_test(&chat, 50_000, 200_000);
    fixture.actor.show_lead_changes().await;
    fixture.actor.show_lead_changes().await;
    assert_eq!(told(&mut events), 1);
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(
        rooms["room"]["lead"]["usage"],
        json!({"used":50_000,"size":200_000})
    );
}

#[tokio::test]
async fn a_lead_without_an_account_shows_no_model_and_looks_again() {
    let mut fixture = led().await;
    connect(&mut fixture);
    let chat = fixture.chat.clone();
    let options = json!([{"id":"model","name":"Model","category":"model","currentValue":"m1",
        "options":[{"value":"m1","name":"First"}]}]);
    let options = serde_json::from_value(options).unwrap();
    let agent = &fixture.actor.management_agent;
    agent.offer_for_test(&chat, options, false);
    agent.sign_out_for_test(&chat);
    fixture.actor.keep_lead_online().await;
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    let lead = &rooms["room"]["lead"];
    assert_eq!(lead["signedOut"], true);
    assert!(lead["modelName"].is_null());
    let provider = lead["provider"].clone();
    let ask = json!({"provider":provider});
    let offered = call(&mut fixture, "roomLeadOptions", ask).await.unwrap();
    assert_eq!(offered["signedOut"], true);
    assert_eq!(offered["configOptions"], json!([]));

    // Too early for another look, which would start the Agent again.
    let lead = &fixture.actor.rooms.lead;
    assert!(lead.look_for_account.is_some() && lead.account_looks == 0);
    assert_eq!(fixture.actor.management_agent.active_count(), 1);
    fixture.actor.rooms.lead.look_for_account = Some(Instant::now());
    let idle = fixture.actor.management_agent.named_status(&chat).unwrap();
    assert!(is_idle(&idle));
    fixture.actor.keep_lead_online().await;
    assert_eq!(fixture.actor.rooms.lead.account_looks, 1);
}

#[test]
fn an_account_is_looked_for_less_and_less() {
    let waits: Vec<u64> = (0..5).map(|n| next_account_look(n).as_secs() / 60).collect();
    assert_eq!(waits, [1, 2, 5, 10, 10]);
    let mut lead = LeadPresence::default();
    lead.look_for_account_now();
    assert!(lead.look_for_account.is_some());
    lead.look_for_account = None;
    lead.started(Instant::now());
    lead.look_for_account_now();
    assert!(lead.look_for_account.is_none());
}
