use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::room_delivery_tests::{call, room};
use super::*;
use alera_core::runtime::NewRoomMessage;

fn live(generation: &str, count: u32, first: u64, before: u64, after: u64) -> Value {
    json!({"generation":generation,"compaction":
        {"count":count,"firstUsed":first,"autos":[before],"after":after}})
}

#[test]
fn compactions_add_up_over_agent_processes_and_start_anew_with_a_conversation() {
    let mut state = Fresh::default();
    state.observe("chat", Some("a"), Some(&live("1", 12, 100, 900, 120)));
    assert_eq!((state.total, state.due()), (12, None));
    // The same process told again adds nothing.
    state.observe("chat", Some("a"), Some(&live("1", 12, 100, 900, 120)));
    state.observe("chat", Some("a"), Some(&live("2", 8, 300, 900, 140)));
    assert_eq!(state.due().unwrap()["kind"], "compactions");
    assert_eq!(state.first_used, Some(100));
    state.approved = true;
    state.observe("chat", Some("b"), None);
    assert_eq!((state.total, state.approved), (0, false));
}

#[test]
fn a_context_that_stays_large_is_due() {
    let mut state = Fresh::default();
    state.observe("chat", Some("a"), Some(&live("1", 1, 100, 900, 149)));
    assert_eq!(state.due(), None);
    state.observe("chat", Some("a"), Some(&live("1", 2, 100, 900, 150)));
    assert_eq!(state.due().unwrap()["kind"], "growth");
}

#[test]
fn nearly_full_is_measured_where_the_program_compacts() {
    let mut state = Fresh::default();
    let now = Utc::now();
    let on = Compaction::default();
    let used = |used: u64| json!({"used":used,"size":1000});
    // Nothing tells where it compacts, so the window is no stand-in.
    assert!(!state.good_time(&used(999), &Value::Null, on, now));
    let set = Compaction {
        limit: Some(800),
        ..on
    };
    assert!(!state.good_time(&used(679), &Value::Null, set, now));
    assert!(state.good_time(&used(680), &Value::Null, set, now));
    // What really happened counts before the setting.
    state.observe("chat", Some("a"), Some(&live("1", 1, 100, 400, 120)));
    assert!(state.good_time(&used(340), &Value::Null, set, now));
    // Another model or setting makes the earlier record useless.
    state.measured_with("other".into());
    assert!(!state.good_time(&used(340), &Value::Null, set, now));
    let off = Compaction {
        automatic: false,
        limit: None,
    };
    assert!(state.good_time(&used(850), &Value::Null, off, now));
}

#[test]
fn an_expired_cache_is_a_good_time_and_a_kept_one_does_not_expire() {
    let state = Fresh::default();
    let now = Utc::now();
    let on = Compaction::default();
    let gone = json!({"expiresAt":(now - Duration::minutes(1)).to_rfc3339()});
    assert!(state.good_time(&Value::Null, &gone, on, now));
    let kept = json!({"keeping":true,"expiresAt":(now - Duration::minutes(1)).to_rfc3339()});
    assert!(!state.good_time(&Value::Null, &kept, on, now));
}

#[test]
fn a_reminder_waits_for_consent_and_auto_runs_once_a_day() {
    let now = Utc::now();
    let mut state = Fresh {
        total: 20,
        ..Default::default()
    };
    assert!(!state.wants(now));
    state.approved = true;
    assert!(state.wants(now));
    state.approved = false;
    state.mode = Mode::Auto;
    assert!(state.wants(now));
    state.last_auto = Some(now - Duration::hours(2));
    assert!(!state.wants(now));
    state.mode = Mode::Off;
    state.approved = true;
    assert!(!state.wants(now));
}

#[test]
fn consent_outlives_a_restart() {
    let state = Fresh {
        approved: true,
        ..Default::default()
    };
    let saved = serde_json::to_string(&state).unwrap();
    assert_eq!(serde_json::from_str::<Fresh>(&saved).unwrap(), state);
}

/// A led room whose lead has a conversation that could be resumed.
async fn resumable() -> Fixture {
    let mut fixture = room().await;
    let bot = json!({"projectId":"project","botId":fixture.bot});
    call(&mut fixture, "setRoomLead", bot).await.unwrap();
    fixture.actor.management_agent = Default::default();
    let store = fixture.actor.runtime_store.clone();
    let chat = fixture.chat.clone();
    let launched = store.management_session(&chat).await.unwrap().unwrap();
    let generation = launched.last_generation.unwrap();
    store
        .bind_management_native_session(&chat, &generation, "native-1", true)
        .await
        .unwrap();
    fixture
}

#[tokio::test]
async fn what_is_for_the_lead_reaches_its_new_conversation() {
    let mut fixture = resumable().await;
    let (chat, bot) = (fixture.chat.clone(), fixture.bot.clone());
    let store = fixture.actor.runtime_store.clone();
    let said = NewRoomMessage {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: Some("project".into()),
        text: "Keep the release for tomorrow.".into(),
        ..Default::default()
    };
    store
        .post_room_message(said.clone(), Utc::now())
        .await
        .unwrap();

    fixture
        .actor
        .renew_lead_chat(&bot, &chat, false)
        .await
        .unwrap();

    let record = store.management_session(&chat).await.unwrap().unwrap();
    assert!(record.native_session_id.is_none() && !record.launch_attempted);
    // Queued messages and the posts of the room go to the chat, not to the
    // conversation of the Agent.
    let name = "Lead";
    assert_eq!(fixture.actor.room_chat(&bot, name).await.unwrap(), chat);
    // So do reports of workers and reminders.
    let all = fixture.actor.bots().await.unwrap();
    let lead = all.bot(&bot).unwrap();
    let target = fixture.actor.wake_target(&all, lead, &chat).await.unwrap();
    assert_eq!(target.as_deref(), Some(chat.as_str()));
    // The first message carries what the Host wrote down.
    let folder = conversation_folder(&fixture.actor.runtime_dir, &chat);
    let first = handoff::introduce(&folder, &chat, "Next").unwrap();
    assert!(first.starts_with(handoff::FRESH_HEAD) && first.ends_with("\n\nNext"));
    assert!(first.contains("Keep the release for tomorrow.") && first.contains(&said.id));
    // A second press finds nothing to replace.
    let again = fixture.actor.renew_lead_chat(&bot, &chat, false).await;
    assert!(again.is_err());
}

#[tokio::test]
async fn a_queued_message_holds_a_new_conversation_back() {
    let mut fixture = resumable().await;
    let (chat, bot) = (fixture.chat.clone(), fixture.bot.clone());
    let text = json!({"messageId":uuid::Uuid::new_v4(),"projectId":"project","text":"Wait"});
    call(&mut fixture, "postRoomMessage", text).await.unwrap();
    let state = Fresh::default();
    let blocked = fixture
        .actor
        .fresh_blockers(&bot, &chat, &state, true)
        .await
        .unwrap();
    assert!(blocked.contains(&"messages"), "{blocked:?}");
}
