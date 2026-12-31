use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::keep_warm_asking::{is_all_well, CHECK, CHECK_TITLE};
use super::super::room_delivery::ROOM_GENERATION;
use super::super::room_delivery_tests::{
    add_phone, call, from_phone, let_phone, page, post, prompts, room,
};
use super::super::ServerCommand;
use crate::agent_session_history_scan::ProviderHistoryRoot;
use crate::agent_status::AgentHookEvent;
use alera_core::runtime::{ManagementMobileAccess, ManagementStoredEvent};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde_json::{json, Value};
use std::io::Write;
use tokio::sync::mpsc::UnboundedReceiver;

const NATIVE: &str = "2807512d-f440-4f4d-a575-f5763d2e0bfc";

struct Warm {
    fixture: Fixture,
    commands: UnboundedReceiver<ServerCommand>,
    typed: Box<dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>>,
    start: DateTime<Utc>,
}

/// A request that wrote to a cache of one hour, or read `cached` of 1000.
fn request(fixture: &Fixture, at: DateTime<Utc>, cached: u64) {
    let folder = fixture.dir.path().join("usage/-project");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join(format!("{NATIVE}.jsonl"));
    let mut open = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .unwrap();
    let line = json!({"type":"assistant","sessionId":NATIVE,
        "timestamp":at.to_rfc3339_opts(SecondsFormat::Millis, true),
        "message":{"usage":{"input_tokens":0,"output_tokens":1,"cache_read_input_tokens":cached,
        "cache_creation_input_tokens":1000-cached,
        "cache_creation":{"ephemeral_1h_input_tokens":1000-cached}}}});
    writeln!(open, "{line}").unwrap();
}

/// A worker of the lead that reported and waits for a decision.
async fn reported() -> Warm {
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    watch(fixture).await
}

async fn watch(mut fixture: Fixture) -> Warm {
    // Fixed at its first use, and silence is never counted from before it.
    super::super::host_status::host_started_at();
    let start = Utc::now();
    let (inbox, commands) = tokio::sync::mpsc::unbounded_channel();
    fixture.actor.inbox = inbox;
    fixture.actor.bot_wakes.enabled = true;
    fixture.actor.rooms.enabled = true;
    fixture.actor.rooms.warm.user_wrote = Some(start);
    fixture.actor.rooms.warm.roots = vec![ProviderHistoryRoot {
        provider: "claude",
        account_id: "default".into(),
        path: fixture.dir.path().join("usage"),
    }];
    let typed = fixture.actor.sessions.get_mut("recipient");
    let typed: Box<dyn FnMut() -> _> = match typed {
        Some(session) => Box::new(session.capture_test_input()),
        None => Box::new(|| None),
    };
    Warm {
        fixture,
        commands,
        typed,
        start,
    }
}

impl Warm {
    fn at(&self, minutes: i64) -> DateTime<Utc> {
        self.start + Duration::minutes(minutes)
    }

    /// Looks as the timer would, and waits for the files.
    async fn look(&mut self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        let mut next = self.fixture.actor.keep_warm(now).await;
        for _ in 0..200 {
            while let Ok(command) = self.commands.try_recv() {
                if let ServerCommand::CachesRead(read) = command {
                    self.fixture.actor.handle_caches_read(read, now).await;
                    next = self.fixture.actor.keep_warm(now).await;
                    return next;
                }
            }
            if !self.fixture.actor.rooms.warm.is_reading() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        next
    }

    fn text(&mut self) -> Option<String> {
        (self.typed)().map(|(text, _)| String::from_utf8(text).unwrap())
    }

    async fn cache(&mut self) -> Value {
        let rooms = call(&mut self.fixture, "rooms", json!({})).await.unwrap();
        rooms["room"]["workers"][0]["cache"].clone()
    }

    async fn checks(&mut self) -> i64 {
        let rooms = call(&mut self.fixture, "rooms", json!({})).await.unwrap();
        rooms["room"]["keepWarm"]["checksToday"].as_i64().unwrap()
    }

    /// The Terminal confirmed the text, or did not take it.
    async fn written(&mut self, error: Option<&str>) {
        let actor = &mut self.fixture.actor;
        let instance = actor.sessions["recipient"].instance_id();
        actor.agent_presence.revoke_management_input("recipient");
        let id = format!("{CHECK}recipient");
        let error = error.map(str::to_owned);
        actor
            .finish_management_agent_message("recipient", instance, ROOM_GENERATION, &id, error)
            .await;
    }

    /// The Agent reports that it got the text.
    async fn begins(&mut self) {
        let payload = json!({"hook_event_name":"UserPromptSubmit","session_id":NATIVE,
            "cwd":self.fixture.dir.path(),"prompt":format!("{CHECK_TITLE}\nThis only keeps")});
        let event = AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: "claude".into(),
            event_name: Some("UserPromptSubmit".into()),
            payload,
        };
        self.fixture.actor.handle_agent_hook_event(event).await;
    }

    async fn state(&self) -> (String, i64) {
        let store = &self.fixture.actor.runtime_store;
        let item = store.bot_assignment("assignment").await.unwrap().unwrap();
        (
            json!(item.state).as_str().unwrap().into(),
            item.turn_sequence,
        )
    }

    async fn messages(&mut self) -> usize {
        let all = call(&mut self.fixture, "roomMessages", json!({})).await;
        all.unwrap()["messages"].as_array().unwrap().len()
    }
}

#[test]
fn only_the_agreed_word_alone_means_that_all_is_well() {
    for (text, expected) in [
        ("ALERA_OK", true),
        (" `ALERA_OK`.\n", true),
        ("Alera_OK", true),
        ("ALERA_OK, but one is stuck", false),
        ("", false),
    ] {
        assert_eq!(is_all_well(text), expected, "{text}");
    }
}

#[tokio::test]
async fn a_worker_is_asked_before_its_cache_ends_and_nobody_hears_of_it() {
    let mut warm = reported().await;
    request(&warm.fixture, warm.start, 0);
    let due = warm.look(warm.at(1)).await.unwrap();
    assert_eq!((due - warm.at(50)).num_seconds(), 0);
    let cache = warm.cache().await;
    assert_eq!(
        (&cache["keeping"], &cache["basis"]),
        (&json!(true), &json!("estimated"))
    );
    assert_eq!(
        (&cache["contextTokens"], &cache["ttlSeconds"]),
        (&json!(1001), &json!(3600))
    );
    // Any request of the conversation starts the time again.
    request(&warm.fixture, warm.at(30), 900);
    let due = warm.look(warm.at(50)).await.unwrap();
    assert_eq!((due - warm.at(80)).num_seconds(), 0);
    assert!(warm.text().is_none());

    let (before, messages) = (warm.state().await, warm.messages().await);
    warm.look(warm.at(80)).await;
    let text = warm.text().unwrap();
    assert!(
        text.contains(CHECK_TITLE) && text.contains("change nothing"),
        "{text}"
    );
    warm.written(None).await;
    // The same check is not typed twice.
    warm.look(warm.at(81)).await;
    assert!(warm.text().is_none());
    warm.begins().await;
    hook(&mut warm.fixture, "claude", NATIVE, "Stop", "ALERA_OK").await;
    assert_eq!(warm.state().await, before);
    assert_eq!(warm.messages().await, messages);
    let seen = warm.fixture.actor.agent_presence.get("recipient").unwrap();
    assert_eq!(seen.last_assistant_message.as_deref(), Some("Done"));
    assert!(warm
        .fixture
        .actor
        .agent_presence
        .mobile_steer_available("recipient"));
    assert_eq!(warm.checks().await, 1);

    // It came from the cache, so this goes on.
    request(&warm.fixture, warm.at(80), 1000);
    let later = warm.at(81) + Duration::seconds(30);
    warm.look(later).await;
    let due = warm.look(later + Duration::seconds(20)).await.unwrap();
    assert_eq!((due - warm.at(130)).num_seconds(), 0);
}

#[tokio::test]
async fn a_miss_stops_it_until_the_next_real_request() {
    let mut warm = reported().await;
    request(&warm.fixture, warm.start, 0);
    warm.look(warm.at(50)).await;
    warm.text().unwrap();
    warm.written(None).await;
    warm.begins().await;
    hook(&mut warm.fixture, "claude", NATIVE, "Stop", "ALERA_OK").await;
    request(&warm.fixture, warm.at(50), 100);
    warm.look(warm.at(51)).await;
    warm.look(warm.at(52)).await;
    let cache = warm.cache().await;
    assert_eq!(
        (&cache["keeping"], &cache["stopped"]),
        (&json!(false), &json!("missed"))
    );
    warm.look(warm.at(105)).await;
    assert!(warm.text().is_none());
    request(&warm.fixture, warm.at(106), 0);
    let due = warm.look(warm.at(107)).await.unwrap();
    assert_eq!((due - warm.at(156)).num_seconds(), 0);
}

#[tokio::test]
async fn any_other_answer_is_an_ordinary_turn() {
    let mut warm = reported().await;
    request(&warm.fixture, warm.start, 0);
    warm.look(warm.at(50)).await;
    warm.text().unwrap();
    warm.written(None).await;
    warm.begins().await;
    let (state, turn) = warm.state().await;
    assert_eq!(state, "reported");
    hook(
        &mut warm.fixture,
        "claude",
        NATIVE,
        "Stop",
        "I found a mistake.",
    )
    .await;
    let (state, later) = warm.state().await;
    assert_eq!(state, "reported");
    assert!(later > turn);
    let messages = page(&mut warm.fixture).await["messages"].clone();
    let last = messages.as_array().unwrap().last().unwrap();
    assert_eq!(last["text"], "I found a mistake.");
}

#[tokio::test]
async fn it_never_types_where_it_could_do_harm() {
    let mut warm = reported().await;
    request(&warm.fixture, warm.start, 0);
    // The user has begun to type.
    let input = |warm: &mut Warm, bytes: &[u8]| {
        warm.fixture
            .actor
            .rooms
            .warm
            .note_input("recipient", bytes, false)
    };
    input(&mut warm, b"Wait");
    warm.look(warm.at(51)).await;
    assert!(warm.text().is_none());
    // Moving the cursor and pasting do not send it.
    input(&mut warm, b"\x1b[A");
    input(&mut warm, b"\x1b[200~more\rlines\x1b[201~");
    warm.look(warm.at(52)).await;
    assert!(warm.text().is_none());
    input(&mut warm, b"\r");
    assert!(warm.fixture.actor.rooms.warm.drafts.is_empty());

    // It works, and then shows an approval.
    for event in ["UserPromptSubmit", "PermissionRequest"] {
        hook(&mut warm.fixture, "claude", NATIVE, event, "").await;
        warm.look(warm.at(53)).await;
        assert!(warm.text().is_none(), "{event}");
    }
    hook(&mut warm.fixture, "claude", NATIVE, "Stop", "Done").await;
    // The computer slept until the cache was gone.
    warm.look(warm.at(60)).await;
    assert!(warm.text().is_none());
    assert_eq!(warm.cache().await["keeping"], false);
}

#[tokio::test]
async fn it_stops_without_the_user_without_work_and_when_switched_off() {
    let mut warm = reported().await;
    request(&warm.fixture, warm.start, 0);
    let stopped = |cache: Value| cache["stopped"].as_str().unwrap_or_default().to_owned();
    warm.fixture.actor.rooms.warm.user_wrote = Some(warm.at(-299));
    warm.look(warm.at(0)).await;
    assert_eq!(stopped(warm.cache().await), "");
    warm.look(warm.at(1)).await;
    assert_eq!(stopped(warm.cache().await), "idleUser");
    warm.look(warm.at(51)).await;
    assert!(warm.text().is_none());
    warm.fixture.actor.rooms.warm.user_wrote = Some(warm.at(51));

    let off = json!({"agents":{"claude":{"enabled":false}}});
    call(&mut warm.fixture, "setRoomKeepWarm", off)
        .await
        .unwrap();
    warm.look(warm.at(52)).await;
    assert_eq!(stopped(warm.cache().await), "off");
    let on = json!({"agents":{"claude":{"enabled":true}}});
    call(&mut warm.fixture, "setRoomKeepWarm", on)
        .await
        .unwrap();

    let store = warm.fixture.actor.runtime_store.clone();
    sqlx::query("UPDATE botAssignments SET state='stopped'")
        .execute(store.pool())
        .await
        .unwrap();
    warm.look(warm.at(53)).await;
    assert_eq!(stopped(warm.cache().await), "noOpenWork");
    assert!(warm.text().is_none());
}

#[tokio::test]
async fn three_failures_end_it() {
    let mut warm = reported().await;
    request(&warm.fixture, warm.start, 0);
    for minute in 50..53 {
        warm.look(warm.at(minute)).await;
        assert!(warm.text().is_some(), "{minute}");
        warm.written(Some("The write failed.")).await;
        // What stands there now must not be sent by the next one.
        assert!(warm.fixture.actor.rooms.warm.drafts.remove("recipient"));
    }
    warm.look(warm.at(54)).await;
    assert!(warm.text().is_none());
    assert_eq!(warm.checks().await, 0);
}

#[tokio::test]
async fn the_settings_say_what_is_known_and_keep_only_valid_values() {
    let mut fixture = room().await;
    let agents = |rooms: &Value, id: &str| {
        let agents = rooms["room"]["keepWarm"]["agents"].as_array().unwrap();
        agents
            .iter()
            .find(|agent| agent["agentType"] == id)
            .unwrap()
            .clone()
    };
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    let warm = &rooms["room"]["keepWarm"];
    assert_eq!(
        (
            &warm["enabled"],
            &warm["idleHours"],
            &warm["silentMinutes"],
            &warm["checksToday"]
        ),
        (&json!(true), &json!(5), &json!(20), &json!(0))
    );
    for (id, on, minutes) in [
        ("claude", true, json!(50)),
        ("codex", true, json!(25)),
        ("copilot", true, json!(25)),
        ("grok", false, Value::Null),
        ("devin", false, Value::Null),
        ("agy", false, Value::Null),
    ] {
        let agent = agents(&rooms, id);
        assert_eq!(
            (&agent["enabled"], &agent["minutes"]),
            (&json!(on), &minutes),
            "{id}"
        );
        assert_eq!(
            (&agent["known"], &agent["defaultMinutes"]),
            (&json!(on), &minutes),
            "{id}"
        );
    }
    for wrong in [
        json!({"idleHours":25}),
        json!({"silentMinutes":4}),
        json!({"enabled":"yes"}),
        json!({"agents":{"claude":{"minutes":1}}}),
        json!({"agents":{"nobody":{"enabled":true}}}),
        json!({"agents":{"grok":{"enabled":true}}}),
    ] {
        let refused = call(&mut fixture, "setRoomKeepWarm", wrong.clone()).await;
        assert!(refused.is_err(), "{wrong}");
    }
    let chosen = json!({"idleHours":8,"silentMinutes":30,
        "agents":{"grok":{"enabled":true,"minutes":15},"claude":{"minutes":40}}});
    call(&mut fixture, "setRoomKeepWarm", chosen).await.unwrap();
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["keepWarm"]["idleHours"], 8);
    let grok = agents(&rooms, "grok");
    assert_eq!(
        (&grok["enabled"], &grok["minutes"]),
        (&json!(true), &json!(15))
    );
    let back = json!({"agents":{"grok":{"minutes":null},"claude":{"minutes":null}}});
    call(&mut fixture, "setRoomKeepWarm", back).await.unwrap();
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(agents(&rooms, "grok")["enabled"], false);
    assert_eq!(agents(&rooms, "claude")["minutes"], 50);

    add_phone(&mut fixture).await;
    for (access, allowed) in [
        (ManagementMobileAccess::Disabled, false),
        (ManagementMobileAccess::ReadOnly, false),
        (ManagementMobileAccess::Control, true),
        (ManagementMobileAccess::Review, true),
    ] {
        let_phone(&fixture, access).await;
        let set = from_phone(&mut fixture, "setRoomKeepWarm", json!({"enabled":true})).await;
        assert_eq!(set.is_ok(), allowed, "{access:?} {set:?}");
    }
}

/// The lead with one worker, and a cache that is read from the same record.
async fn leading() -> Warm {
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    let chat = fixture.chat.clone();
    let store = fixture.actor.runtime_store.clone();
    let own = chat.clone();
    store
        .edit_management_bots(None, |all| {
            all.bots[0].own_session_ids = vec![own];
            Ok(())
        })
        .await
        .unwrap();
    store.set_room_chat(&fixture.bot, &chat).await.unwrap();
    store.save_room_lead(&fixture.bot, false).await.unwrap();
    for change in [
        "UPDATE managementSessions SET nativeSessionId=?,provider='claude'",
        "UPDATE botAssignments SET agentType='grok' WHERE ?<>''",
    ] {
        sqlx::query(change)
            .bind(NATIVE)
            .execute(store.pool())
            .await
            .unwrap();
    }
    fixture
        .actor
        .management_agent
        .test_end_turn(&fixture.generation);
    watch(fixture).await
}

async fn answers(warm: &mut Warm, from: i64, text: &str) {
    let asked = prompts(&warm.fixture).pop().unwrap();
    let events = [
        asked,
        json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}),
        json!({"kind":"promptFinished","stopReason":"end_turn"}),
    ];
    let events: Vec<_> = (from..)
        .zip(events)
        .map(|(cursor, event)| ManagementStoredEvent { cursor, event })
        .collect();
    let fixture = &mut warm.fixture;
    let store = fixture.actor.runtime_store.clone();
    store
        .append_management_history(&fixture.chat, &fixture.generation, &events)
        .await
        .unwrap();
    let agent = &fixture.actor.management_agent;
    agent.test_end_turn(&fixture.generation);
    fixture.actor.handle_room_tick(Utc::now()).await;
}

#[tokio::test]
async fn the_lead_is_asked_apart_from_its_wakes_and_is_silent_when_all_is_well() {
    let mut warm = leading().await;
    request(&warm.fixture, warm.start, 0);
    warm.look(warm.at(1)).await;
    let rooms = call(&mut warm.fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["lead"]["cache"]["keeping"], true);
    let bot = warm.fixture.bot.clone();
    let store = warm.fixture.actor.runtime_store.clone();
    let before = warm.messages().await;
    warm.look(warm.at(50)).await;
    let asked = prompts(&warm.fixture);
    assert_eq!(asked.len(), 1);
    assert!(asked[0]["text"].as_str().unwrap().starts_with(CHECK_TITLE));
    // Counted on the day of the look, which may be later than the real one.
    let day = super::super::bot_wake_queue::today(warm.at(50));
    assert_eq!(store.keep_warm_checks(day).await.unwrap(), 1);
    let midnight = super::super::bot_wake_queue::today(Utc::now());
    assert_eq!(
        store.bot_wake_batches_since(&bot, midnight).await.unwrap(),
        0
    );
    answers(&mut warm, 1, "ALERA_OK").await;
    assert_eq!(warm.messages().await, before);
}

#[tokio::test]
async fn a_kept_cache_does_not_delay_the_notice_of_silent_work() {
    let mut warm = leading().await;
    let store = warm.fixture.actor.runtime_store.clone();
    // Its Agent has to be one that reports by itself.
    sqlx::query("UPDATE botAssignments SET agentType='claude'")
        .execute(store.pool())
        .await
        .unwrap();
    request(&warm.fixture, warm.start, 0);
    warm.look(warm.at(1)).await;
    let rooms = call(&mut warm.fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(rooms["room"]["lead"]["cache"]["keeping"], true);

    let silent = |wakes: Vec<alera_core::runtime::BotWake>| {
        let mut wakes = wakes.into_iter();
        wakes.any(|wake| json!(wake.cause) == "stalled")
    };
    let actor = &warm.fixture.actor;
    let due = actor.notice_stalled_workers(warm.at(10)).await.unwrap();
    assert!(due <= warm.at(20));
    assert!(!silent(store.queued_bot_wakes().await.unwrap()));
    actor.notice_stalled_workers(warm.at(20)).await;
    assert!(silent(store.queued_bot_wakes().await.unwrap()));
}

#[tokio::test]
async fn what_the_lead_found_is_posted() {
    let mut warm = leading().await;
    request(&warm.fixture, warm.start, 0);
    warm.look(warm.at(50)).await;
    let before = warm.messages().await;
    answers(&mut warm, 1, "The worker is stuck.").await;
    assert_eq!(warm.messages().await, before + 1);
    // A message for it goes first.
    let bot = json!({"target":{"kind":"bot","id":warm.fixture.bot}});
    post(&mut warm.fixture, "Hello", bot).await.unwrap();
    let count = prompts(&warm.fixture).len();
    warm.fixture.actor.rooms.warm.asked.clear();
    warm.look(warm.at(51)).await;
    assert_eq!(prompts(&warm.fixture).len(), count);
}

#[tokio::test]
async fn an_agent_without_a_record_follows_the_setting_of_the_user() {
    let mut warm = reported().await;
    let store = warm.fixture.actor.runtime_store.clone();
    sqlx::query("UPDATE botAssignments SET agentType='grok'")
        .execute(store.pool())
        .await
        .unwrap();
    assert_eq!(warm.look(warm.at(1)).await, None);
    assert_eq!(warm.cache().await, Value::Null);
    let on = json!({"agents":{"grok":{"enabled":true,"minutes":15}}});
    call(&mut warm.fixture, "setRoomKeepWarm", on)
        .await
        .unwrap();
    let due = warm.look(warm.at(2)).await.unwrap();
    assert!((due - warm.at(15)).num_seconds().abs() < 60);
    let cache = warm.cache().await;
    assert_eq!(
        (&cache["basis"], &cache["keeping"]),
        (&json!("configured"), &json!(true))
    );
    warm.look(due).await;
    assert!(warm.text().is_some());
}
