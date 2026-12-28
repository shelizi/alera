use super::bot_wake_message::{compose, Update};
use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working};
use crate::agent_status::AgentHookEvent;
use alera_core::runtime::{
    BotAssignment, BotAssignmentAccepter, BotAssignmentEvent, BotAssignmentState as State,
    BotWakeCause, RoomPage,
};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};

const NATIVE: &str = "550e8400-e29b-41d4-a716-446655440099";

fn tests() -> Value {
    json!([{"id":"tests","type":"shell","status":"running","command":"cargo test"}])
}

async fn say(fixture: &mut Fixture, name: &str, words: &str, more: Value) {
    let mut payload = json!({"hook_event_name":name,"session_id":NATIVE,"cwd":fixture.dir.path()});
    if !words.is_empty() {
        payload["last_assistant_message"] = json!(words);
    }
    payload.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    fixture
        .actor
        .handle_agent_hook_event(AgentHookEvent {
            terminal_session_id: "recipient".into(),
            workspace_id: "workspace".into(),
            tab_id: "tab-recipient".into(),
            agent_type: "claude".into(),
            event_name: Some(name.into()),
            payload,
        })
        .await;
}

/// A turn that ends with this left in the background.
async fn turn(fixture: &mut Fixture, words: &str, background: Value) {
    hook(fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    say(fixture, "Stop", words, json!({"background_tasks":background})).await;
}

async fn item(fixture: &Fixture) -> BotAssignment {
    let store = &fixture.actor.runtime_store;
    store.bot_assignment("assignment").await.unwrap().unwrap()
}

async fn wakes(fixture: &Fixture) -> Vec<BotWakeCause> {
    let store = &fixture.actor.runtime_store;
    let wakes = store.queued_bot_wakes().await.unwrap();
    wakes.into_iter().map(|wake| wake.cause).collect()
}

/// The words of the worker and whether they are a report.
async fn posted(fixture: &Fixture) -> Vec<(String, bool)> {
    let store = &fixture.actor.runtime_store;
    let page = RoomPage { limit: 50, ..Default::default() };
    let messages = store.room_messages(page).await.unwrap();
    messages
        .into_iter()
        .filter(|message| message.event != Some(State::Running))
        .filter(|message| message.assignment_id.is_some() && !message.text.is_empty())
        .map(|message| (message.text, message.event == Some(State::Reported)))
        .collect()
}

fn step(text: &str) -> (String, bool) {
    (text.into(), false)
}
fn report(text: &str) -> (String, bool) {
    (text.into(), true)
}

async fn look(fixture: &Fixture, at: DateTime<Utc>) -> Option<DateTime<Utc>> {
    fixture.actor.report_held_workers(at).await
}

#[tokio::test]
async fn a_turn_that_waits_for_the_background_is_progress() {
    let mut fixture = working("claude").await;
    for words in ["The tests run.", "Half of them passed."] {
        turn(&mut fixture, words, tests()).await;
        // The same end, told again.
        say(&mut fixture, "Stop", words, json!({"background_tasks":tests()})).await;
        let item = item(&fixture).await;
        assert_eq!((item.state, item.turn_sequence), (State::Running, 0));
        assert_eq!(item.report.as_deref(), Some(words));
        // Every app shows it as work that goes on.
        let shown = fixture.actor.show_assignment(&item, None);
        assert_eq!(shown["state"], "running");
        assert_eq!(shown["activity"]["state"], "working");
    }
    assert!(wakes(&fixture).await.is_empty());
    let steps = vec![step("The tests run."), step("Half of them passed.")];
    assert_eq!(posted(&fixture).await, steps);

    turn(&mut fixture, "All green.", json!([])).await;
    let done = item(&fixture).await;
    assert_eq!((done.state, done.turn_sequence), (State::Reported, 1));
    assert!(done.background.is_empty() && done.background_until.is_none());
    assert_eq!(wakes(&fixture).await, [BotWakeCause::Reported]);
    assert_eq!(posted(&fixture).await, [steps, vec![report("All green.")]].concat());
    assert_eq!(look(&fixture, Utc::now() + Duration::days(1)).await, None);
}

#[tokio::test]
async fn an_agent_that_never_goes_on_is_reported_in_time() {
    let mut fixture = working("claude").await;
    let long = "Long. ".repeat(1000);
    turn(&mut fixture, &long, tests()).await;
    let held = item(&fixture).await;
    let until = held.background_until.unwrap();
    assert_eq!(look(&fixture, Utc::now()).await, Some(until));
    // A subagent that works beside it is not the Agent going on.
    let beside = json!({"agent_id":"a1","tool_name":"Read"});
    say(&mut fixture, "PreToolUse", "", beside).await;
    assert_eq!(item(&fixture).await.background_until, Some(until));

    assert_eq!(look(&fixture, until).await, None);
    let told = item(&fixture).await;
    assert_eq!((told.state, told.turn_sequence), (State::Reported, 1));
    assert!(told.report_truncated && told.report == held.report);
    assert_eq!(wakes(&fixture).await, [BotWakeCause::Reported]);
    // The report takes the place of the step with the same words.
    let shown = posted(&fixture).await;
    assert_eq!(shown.len(), 1);
    assert!(shown[0].1);
    let (text, _) = compose(&[Update {
        assignment: told,
        cause: BotWakeCause::Reported,
        detail: String::new(),
        continues: None,
        from_user: Vec::new(),
        project: "Project".into(),
        link: None,
    }]);
    assert!(text.contains("in the background: 1 (shell)"), "{text}");
    assert!(text.contains("ALERA_OK"));
}

#[tokio::test]
async fn a_service_holds_back_only_until_it_is_known() {
    let mut fixture = working("claude").await;
    let server = json!([{"id":"web","type":"shell","status":"running","command":"npm run dev"}]);
    turn(&mut fixture, "Open the page.", server).await;
    assert_eq!(item(&fixture).await.state, State::Reported);

    // One that nobody can tell from the command.
    let server = || json!([{"id":"own","type":"shell","status":"running","command":"./my-server"}]);
    turn(&mut fixture, "Look now.", server()).await;
    let until = item(&fixture).await.background_until.unwrap();
    look(&fixture, until).await;
    assert_eq!(item(&fixture).await.turn_sequence, 2);
    let store = fixture.actor.runtime_store.clone();
    let running = [("own".to_owned(), "shell".to_owned())];
    let hold = Duration::minutes(20);
    let (tasks, held) = store
        .note_background_work("assignment", &running, hold, until)
        .await
        .unwrap();
    assert_eq!((tasks.len(), held), (1, None));
    let more = [running[0].clone(), ("new".into(), "subagent".into())];
    let (_, held) = store
        .note_background_work("assignment", &more, hold, until)
        .await
        .unwrap();
    assert_eq!(held, Some(until + hold));
}

#[tokio::test]
async fn what_needs_the_user_or_failed_is_told_at_once() {
    let mut fixture = working("claude").await;
    turn(&mut fixture, "The tests run.", tests()).await;
    let asks = json!({"agent_id":"a1","tool_name":"Bash"});
    say(&mut fixture, "PermissionRequest", "", asks).await;
    let later = Utc::now() + Duration::seconds(61);
    let actor = &fixture.actor;
    actor.handle_bot_worker_still_waiting("assignment", later).await;
    assert_eq!(wakes(&fixture).await, [BotWakeCause::NeedsInput]);
    say(&mut fixture, "PostToolUse", "", json!({"agent_id":"a1","tool_name":"Bash"})).await;
    let item_now = item(&fixture).await;
    assert_eq!(item_now.state, State::Running);
    assert!(item_now.background_until.is_some(), "still bounded");

    let mut fixture = working("claude").await;
    turn(&mut fixture, "The tests run.", tests()).await;
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    assert!(item(&fixture).await.background_until.is_none());
    let error = "API Error: Rate limit reached";
    say(&mut fixture, "StopFailure", error, json!({"error":"rate_limit"})).await;
    assert_eq!(item(&fixture).await.state, State::Stopped);
    assert_eq!(wakes(&fixture).await, [BotWakeCause::Interrupted]);
    assert_eq!(item(&fixture).await.report.as_deref(), Some(error));

    // Also without anything in the background, and without an old report.
    let mut fixture = working("claude").await;
    turn(&mut fixture, "First part done.", json!([])).await;
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    say(&mut fixture, "StopFailure", "", json!({"error":"rate_limit"})).await;
    let failed = item(&fixture).await;
    assert_eq!((failed.state, failed.report), (State::Stopped, None));
    assert!(wakes(&fixture).await.contains(&BotWakeCause::Interrupted));
}

#[tokio::test]
async fn an_interrupted_or_closed_agent_does_not_vanish() {
    // Interrupted while it waits, and after it went on.
    for goes_on in [false, true] {
        let mut fixture = working("claude").await;
        turn(&mut fixture, "The tests run.", tests()).await;
        if goes_on {
            hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
        }
        say(&mut fixture, "Interrupt", "", json!({})).await;
        assert_eq!(item(&fixture).await.state, State::Stopped, "{goes_on}");
        assert_eq!(wakes(&fixture).await, [BotWakeCause::Interrupted], "{goes_on}");
    }
    // Without anything untold it is no news, as before.
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    say(&mut fixture, "Interrupt", "", json!({})).await;
    assert_eq!(item(&fixture).await.state, State::Stopped);
    assert!(wakes(&fixture).await.is_empty());

    let mut fixture = working("claude").await;
    turn(&mut fixture, "The tests run.", tests()).await;
    fixture.actor.lose_bot_worker("recipient", "closed").await;
    assert_eq!(item(&fixture).await.state, State::Lost);
    assert_eq!(wakes(&fixture).await, [BotWakeCause::Lost]);

    // Ended on purpose, but its words are still news.
    let mut fixture = working("claude").await;
    turn(&mut fixture, "The tests run.", tests()).await;
    let store = fixture.actor.runtime_store.clone();
    let stop = BotAssignmentEvent::Stopped;
    let now = Utc::now();
    store.advance_bot_assignment("assignment", stop, now).await.unwrap();
    store.consume_ended_bot_wakes("assignment").await.unwrap();
    assert_eq!(wakes(&fixture).await, [BotWakeCause::Interrupted]);
}

#[tokio::test]
async fn accepted_work_that_goes_on_can_wait_too() {
    let mut fixture = working("claude").await;
    turn(&mut fixture, "Done.", json!([])).await;
    let store = fixture.actor.runtime_store.clone();
    let accept = BotAssignmentEvent::Accepted {
        by: BotAssignmentAccepter::User,
        evidence: "Seen".into(),
    };
    store.advance_bot_assignment("assignment", accept, Utc::now()).await.unwrap();
    store.consume_bot_assignment_wakes("assignment").await.unwrap();
    turn(&mut fixture, "More tests run.", tests()).await;
    assert!(wakes(&fixture).await.is_empty());
    let next = fixture.actor.bot_worker("recipient").await.unwrap().unwrap();
    assert_ne!(next.id, "assignment");
    assert_eq!((next.state, next.turn_sequence), (State::Running, 0));
    assert!(next.background_until.is_some());
    turn(&mut fixture, "All green.", json!([])).await;
    let done = store.bot_assignment(&next.id).await.unwrap().unwrap();
    assert_eq!((done.state, done.turn_sequence), (State::Reported, 1));
    assert_eq!(wakes(&fixture).await, [BotWakeCause::Reported]);
    let said = posted(&fixture).await;
    assert_eq!(said[said.len() - 2..], [step("More tests run."), report("All green.")]);
}
