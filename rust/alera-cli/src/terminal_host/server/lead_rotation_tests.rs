use super::super::room_delivery_tests::{call, post, room, state};
use super::*;
use crate::management_acp_transport::quota_exhausted;

#[test]
fn only_definite_provider_quota_errors_count() {
    for raw in [
        json!({"message":"You've hit your usage limit. Try again later."}),
        json!({"data":{"code":"insufficient_quota"}}),
        json!({"codexErrorInfo":"usageLimitExceeded"}),
        // Real Claude error_during_execution / errors[0] shapes.
        json!({"subtype":"error_during_execution","is_error":true,"result":"You've hit your limit"}),
        json!({"subtype":"error_during_execution","is_error":true,"errors":["Credit balance is too low"]}),
        // Real Codex turn error shapes.
        json!({"message":"You have exceeded your current quota"}),
    ] {
        assert!(quota_exhausted(&raw), "expected quota exhausted: {raw}");
    }
    for raw in [
        json!({"code":429}),
        json!({"code":429,"message":"Too many requests"}),
        json!({"message":"busy"}),
        json!({"message":"connection lost"}),
        json!({"message":"rate limit exceeded"}),
        json!({"message":"example: quota exhausted"}),
        json!({"subtype":"error_during_execution","is_error":true,"result":"Something went wrong"}),
    ] {
        assert!(!quota_exhausted(&raw), "expected non-exhausted: {raw}");
    }
}

fn order() -> Vec<AgentOrderEntry> {
    serde_json::from_value(
        json!([{"agent":"codex"},{"agent":"grok"},{"agent":"claude","model":"m2","effort":"high"}]),
    )
    .unwrap()
}

#[test]
fn list_skips_unavailable_and_retries_earliest_without_guessing() {
    let mut plan = Rotation {
        order: order(),
        ..Default::default()
    };
    assert!(validate(&plan.order).is_ok());
    let view = json!({"agents":[
        {"agent":"codex","status":"ok","periods":[{"remainingPercent":0,"resetsAt":120000}]},
        {"agent":"grok","status":"unavailable","reason":"Not signed in"},
        {"agent":"claude","status":"stale","periods":[{"remainingPercent":0}]}
    ]});
    plan.observe(&view, Provider::Codex, 60000);
    assert!(plan.exhausted.contains_key(&Provider::Codex));
    let installed = [Provider::Codex, Provider::Grok, Provider::Claude];
    assert_eq!(
        plan.candidate(&installed, &view).unwrap().0,
        Provider::Claude
    );
    assert!(plan.candidate(&installed[..2], &view).is_none());
    plan.skipped.insert(Provider::Claude, 90000);
    assert!(plan.candidate(&installed, &view).is_none());
    assert_eq!(plan.wait(60000), Duration::from_secs(30));
}

#[tokio::test]
async fn quota_rejection_preserves_message_id_once_and_pauses_until_recovery() {
    let mut f = room().await;
    let bot = f.bot.clone();
    call(
        &mut f,
        "setRoomLead",
        json!({"projectId":"project","botId":bot}),
    )
    .await
    .unwrap();
    let entry = json!({"leadOrder":[{"agent":"codex"}]});
    call(&mut f, "setBotDispatchOrder", entry.clone())
        .await
        .unwrap();
    let settings = call(&mut f, "rooms", json!({})).await.unwrap();
    assert_eq!(settings["room"]["leadOrder"], entry["leadOrder"]);
    assert_eq!(settings["room"]["dispatchOrder"], json!([]));
    let message = post(&mut f, "Finish this", json!({})).await.unwrap();
    let store = f.actor.runtime_store.clone();
    let chat = store
        .room_chats()
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.chat_id == f.chat)
        .unwrap();
    let ids = [message["id"].as_str().unwrap().to_owned()];
    let now = Utc::now();
    f.actor.management_agent.test_end_turn(&f.generation);
    let revision = store.management_preferences().await.unwrap().revision;
    f.actor.management_agent.installed =
        Some((tokio::time::Instant::now(), revision, vec![Provider::Codex]));
    use alera_core::runtime::ManagementStoredEvent;
    let events = [
        ManagementStoredEvent {
            cursor: 1,
            event: json!({"kind":"userPrompt","origin":"room","text":"Finish this"}),
        },
        ManagementStoredEvent {
            cursor: 2,
            event: json!({"kind":"promptRejected","quotaExhausted":true,"message":"quota exhausted"}),
        },
    ];
    store
        .append_management_history(&f.chat, &f.generation, &events)
        .await
        .unwrap();
    f.actor.handle_room_tick(now).await;
    assert_eq!(f.actor.rooms.rotation.held.as_ref(), Some(&bot));
    assert_eq!(state(&f, &message).await, Some(RoomDelivery::Queued));
    assert!(store
        .send_room_message_to(&ids[0], &chat.chat_id)
        .await
        .unwrap());
    assert!(f
        .actor
        .requeue_lead_turn(&chat, 1, &ids, now)
        .await
        .unwrap());
    assert_eq!(state(&f, &message).await, Some(RoomDelivery::Sending));
    f.actor.manual_lead_choice(&chat.chat_id).await.unwrap();
    assert!(f.actor.rooms.rotation.held.is_none());
}

#[tokio::test]
async fn confirmed_quota_switches_one_idle_lead_and_restores_first_only_when_free() {
    let mut f = room().await;
    let bot = f.bot.clone();
    call(
        &mut f,
        "setRoomLead",
        json!({"projectId":"project","botId":bot}),
    )
    .await
    .unwrap();
    f.actor.set_lead_order(order()).await.unwrap();
    let now = Utc::now();
    let store = f.actor.runtime_store.clone();
    let revision = store.management_preferences().await.unwrap().revision;
    f.actor.management_agent = Default::default();
    f.actor.management_agent.installed = Some((
        tokio::time::Instant::now(),
        revision,
        vec![Provider::Codex, Provider::Claude],
    ));
    let view = |left| json!({"agents":[{"agent":"codex","status":"ok","periods":[{"remainingPercent":left}]}]});
    f.actor.rooms.rotation.reading = Some((tokio::time::Instant::now(), view(0)));
    f.actor.rotate_lead(&[], now).await.unwrap();
    let (chat, _, picked) = f.actor.lead_chat(&bot).await.unwrap().unwrap();
    assert_eq!(picked, Provider::Claude);
    assert_eq!(chat, f.chat);
    let folder = conversation_folder(&f.actor.runtime_dir, &chat);
    assert_eq!(
        known_options::explicit(&folder, &chat, picked),
        (Some("m2".into()), Some("high".into()))
    );
    f.actor.rooms.rotation.reading = Some((tokio::time::Instant::now(), view(85)));
    f.actor.rotate_lead(&[], now).await.unwrap();
    assert_eq!(
        f.actor.lead_chat(&bot).await.unwrap().unwrap().2,
        Provider::Claude
    );
    f.actor
        .rotate_lead(&[], now + chrono::Duration::minutes(2))
        .await
        .unwrap();
    assert_eq!(
        f.actor.lead_chat(&bot).await.unwrap().unwrap().2,
        Provider::Codex
    );
}

#[tokio::test]
async fn empty_order_busy_lead_and_other_bots_do_not_switch() {
    let mut f = room().await;
    let bot = f.bot.clone();
    call(
        &mut f,
        "setRoomLead",
        json!({"projectId":"project","botId":bot}),
    )
    .await
    .unwrap();
    let now = Utc::now();
    let view =
        json!({"agents":[{"agent":"codex","status":"ok","periods":[{"remainingPercent":0}]}]});
    f.actor.rooms.rotation.reading = Some((tokio::time::Instant::now(), view.clone()));
    // Empty leadOrder disables automatic switching.
    assert!(!f.actor.rotate_lead(&[], now).await.unwrap());
    assert_eq!(
        f.actor.lead_chat(&bot).await.unwrap().unwrap().2,
        Provider::Codex
    );

    // Busy lead (answering message) must not switch even when quota is exhausted.
    f.actor.set_lead_order(order()).await.unwrap();
    let message = post(&mut f, "Still working", json!({})).await.unwrap();
    let id = message["id"].as_str().unwrap().to_owned();
    let store = f.actor.runtime_store.clone();
    assert!(store.send_room_message_to(&id, &f.chat).await.unwrap());
    store
        .move_room_message(&id, RoomDelivery::Sending, RoomDelivery::Answering, None)
        .await
        .unwrap();
    let open = store.open_room_messages().await.unwrap();
    f.actor.rooms.rotation.reading = Some((tokio::time::Instant::now(), view));
    assert!(!f.actor.rotate_lead(&open, now).await.unwrap());
    assert_eq!(
        f.actor.lead_chat(&bot).await.unwrap().unwrap().2,
        Provider::Codex
    );

    // Non-lead Bot chat is untouched by requeue_lead_turn.
    let mut other_chat = store
        .room_chats()
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.chat_id == f.chat)
        .unwrap();
    other_chat.bot_id = "other-bot".into();
    assert!(!f
        .actor
        .requeue_lead_turn(&other_chat, 1, &[id], now)
        .await
        .unwrap());
}

#[tokio::test]
async fn requeue_persists_state_and_room_page_hides_continuation() {
    let mut f = room().await;
    let bot = f.bot.clone();
    call(
        &mut f,
        "setRoomLead",
        json!({"projectId":"project","botId":bot}),
    )
    .await
    .unwrap();
    f.actor.set_lead_order(order()).await.unwrap();
    let msg_id = uuid::Uuid::new_v4().to_string();
    call(
        &mut f,
        "postRoomMessage",
        json!({"messageId":msg_id,"projectId":"project","text":"Continue after quota"}),
    )
    .await
    .unwrap();
    let id = msg_id;
    let store = f.actor.runtime_store.clone();
    let chat = store
        .room_chats()
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.chat_id == f.chat)
        .unwrap();
    assert!(store.send_room_message_to(&id, &f.chat).await.unwrap());
    store
        .move_room_message(&id, RoomDelivery::Sending, RoomDelivery::Answering, None)
        .await
        .unwrap();
    let now = Utc::now();
    assert!(f
        .actor
        .requeue_lead_turn(
            &chat,
            chat.posted_sequence + 1,
            std::slice::from_ref(&id),
            now
        )
        .await
        .unwrap());
    let stored = store.room_message(&id).await.unwrap().unwrap();
    assert_eq!(stored.delivery, Some(RoomDelivery::Queued));
    assert_eq!(stored.problem.as_deref(), Some(CONTINUATION));
    let page = f.actor.room_page(&[stored], false, None).await.unwrap();
    assert!(page["messages"][0]["problem"].is_null());
    let saved = f.actor.lead_rotation().await.unwrap();
    assert!(saved.automatic);
    assert!(saved.exhausted.contains_key(&Provider::Codex));
    assert_eq!(saved.chat, f.chat);
}

#[tokio::test]
async fn failed_switch_skips_candidate_and_keeps_messages_held() {
    let mut f = room().await;
    let bot = f.bot.clone();
    call(
        &mut f,
        "setRoomLead",
        json!({"projectId":"project","botId":bot}),
    )
    .await
    .unwrap();
    let entries: Vec<AgentOrderEntry> = serde_json::from_value(
        json!([{"agent":"codex"},{"agent":"claude","model":"m2"},{"agent":"grok"}]),
    )
    .unwrap();
    f.actor.set_lead_order(entries).await.unwrap();
    let store = f.actor.runtime_store.clone();
    let revision = store.management_preferences().await.unwrap().revision;
    f.actor.management_agent = Default::default();
    f.actor.management_agent.installed = Some((
        tokio::time::Instant::now(),
        revision,
        vec![Provider::Codex, Provider::Claude, Provider::Grok],
    ));
    // Placing a file where management-agent-choices lives makes known_options::prefer fail inside change_lead.
    let blocker = f.actor.runtime_dir.join("management-agent-choices");
    std::fs::create_dir_all(&f.actor.runtime_dir).unwrap();
    std::fs::write(&blocker, "not a directory").unwrap();
    let view =
        json!({"agents":[{"agent":"codex","status":"ok","periods":[{"remainingPercent":0}]}]});
    f.actor.rooms.rotation.reading = Some((tokio::time::Instant::now(), view));
    assert!(!f.actor.rotate_lead(&[], Utc::now()).await.unwrap());
    let saved = f.actor.lead_rotation().await.unwrap();
    assert!(saved.skipped.contains_key(&Provider::Claude));
    assert_eq!(f.actor.rooms.rotation.held.as_ref(), Some(&bot));
    assert_eq!(f.actor.rooms.rotation.next, Some(Duration::from_secs(1)));
}
