use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::room_delivery_tests::{call, post, room};
use super::*;
use alera_core::runtime::{NewLeadRule, NewRoomMessage};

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

#[tokio::test]
async fn an_open_question_is_told_and_does_not_hold_a_new_conversation_back() {
    let mut fixture = room().await;
    let (chat, bot) = (fixture.chat.clone(), fixture.bot.clone());
    let lead = json!({"projectId":"project","botId":bot});
    call(&mut fixture, "setRoomLead", lead).await.unwrap();
    let to = json!({"target":{"kind":"bot","id":bot}});
    post(&mut fixture, "Add storage", to).await.unwrap();
    let asked = json!({"questions":[{"question":"Which database?",
        "options":[{"label":"SQLite"},{"label":"Postgres"}]}]});
    tool(&mut fixture, "alera.ask_user", asked).await.unwrap();

    let state = Fresh::default();
    let blocked = fixture
        .actor
        .fresh_blockers(&bot, &chat, &state, true)
        .await
        .unwrap();
    assert!(!blocked.contains(&"approval"), "{blocked:?}");
    let brief = fixture.actor.fresh_lead_brief(&bot).await.unwrap();
    assert!(brief.contains("Which database?"), "{brief}");
}

#[tokio::test]
async fn only_a_report_without_a_reason_holds_a_new_conversation_back() {
    let mut fixture = working("claude").await;
    let native = "550e8400-e29b-41d4-a716-446655440078";
    hook(&mut fixture, "claude", native, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", native, "Stop", "Done.").await;
    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    let chat = fixture.chat.clone();
    let state = Fresh::default();

    let blocked = fixture
        .actor
        .fresh_blockers(&item.bot_id, &chat, &state, true)
        .await
        .unwrap();
    assert!(blocked.contains(&"reports"), "{blocked:?}");

    store
        .note_open_reason(&item.id, "Waits for CI", Utc::now())
        .await
        .unwrap();
    let blocked = fixture
        .actor
        .fresh_blockers(&item.bot_id, &chat, &state, true)
        .await
        .unwrap();
    assert!(!blocked.contains(&"reports"), "{blocked:?}");
    let brief = fixture.actor.fresh_lead_brief(&item.bot_id).await.unwrap();
    assert!(brief.contains("waits because: Waits for CI"), "{brief}");
}

#[tokio::test]
async fn a_notice_that_can_wait_holds_a_new_conversation_back_only_while_it_is_sent() {
    let fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    let (chat, state) = (fixture.chat.clone(), Fresh::default());
    // Stalled wakes are immediate (Tier::Now); LongRunning can wait (Tier::Merge).
    store
        .queue_long_running_reminder(&item, Utc::now())
        .await
        .unwrap();

    let blocked = fixture
        .actor
        .fresh_blockers(&item.bot_id, &chat, &state, true)
        .await
        .unwrap();
    assert!(!blocked.contains(&"reports"), "{blocked:?}");

    let queued = store.queued_bot_wakes().await.unwrap();
    let ids: Vec<String> = queued.iter().map(|wake| wake.id.clone()).collect();
    store
        .claim_bot_wakes(&ids, "batch", Utc::now())
        .await
        .unwrap();
    let blocked = fixture
        .actor
        .fresh_blockers(&item.bot_id, &chat, &state, true)
        .await
        .unwrap();
    assert!(blocked.contains(&"reports"), "{blocked:?}");
}

#[tokio::test]
async fn the_user_can_retire_a_rule_and_it_leaves_the_instructions() {
    let mut fixture = resumable().await;
    let (chat, bot) = (fixture.chat.clone(), fixture.bot.clone());
    let store = fixture.actor.runtime_store.clone();
    let source = NewRoomMessage {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: Some("project".into()),
        text: "Never deploy on Fridays.".into(),
        ..Default::default()
    };
    store
        .post_room_message(source.clone(), Utc::now())
        .await
        .unwrap();
    let rule = NewLeadRule {
        topic: "Deploying".into(),
        text: "Never deploy on Fridays.".into(),
        source_message_id: source.id.clone(),
        replaces: Vec::new(),
    };
    let (id, _) = store.add_lead_rule(&bot, rule, Utc::now()).await.unwrap();
    let all = fixture.actor.bots().await.unwrap();
    fixture.actor.instruct_chats(all.bot(&bot).unwrap()).await;
    let file = conversation_folder(&fixture.actor.runtime_dir, &chat).join("AGENTS.md");
    let told = || std::fs::read_to_string(&file).unwrap();
    assert!(told().contains("Never deploy on Fridays."));
    let view = fixture.actor.fresh_chat_view().await.unwrap();
    assert_eq!(view["rules"][0]["sourceMessageId"], json!(source.id));

    fixture
        .actor
        .set_fresh_chat("freshChat.retireRule", &id)
        .await
        .unwrap();
    assert!(!told().contains("Never deploy on Fridays."));
    let view = fixture.actor.fresh_chat_view().await.unwrap();
    assert_eq!(view["rules"], json!([]));
}

#[tokio::test]
async fn a_second_press_of_renew_is_the_same_one() {
    let mut fixture = resumable().await;
    for _ in 0..2 {
        fixture
            .actor
            .set_fresh_chat("freshChat.renew", "now")
            .await
            .unwrap();
    }
    let state = fixture.actor.looked_at_fresh().await.unwrap().unwrap().2;
    assert_eq!(state.earlier.len(), 1);
}

#[test]
fn failures_wait_longer_and_then_stop() {
    let now = Utc::now();
    let mut state = Fresh {
        approved: true,
        ..Default::default()
    };
    state.failed(now, "No.".into());
    assert!(!state.wants(now));
    assert!(state.wants(now + Duration::minutes(6)));
    state.failed(now, "No.".into());
    assert!(!state.wants(now + Duration::minutes(6)));
    state.failed(now, "No.".into());
    assert!(state.stopped() && !state.wants(now + Duration::days(1)));
    state.recovered();
    assert!(state.wants(now));
}
