use super::super::bot_wake_message::{compose, Update};
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use crate::agent_status::AgentHookEvent;
use alera_core::runtime::{
    BotAssignment, BotAssignmentAccepter, BotAssignmentEvent, BotAssignmentState as State,
    BotWakeCause, NewRoomMessage, RoomDelivery, RoomPage, RoomTarget, RoomTargetKind,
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
async fn progress_for_the_lead_keeps_one_wake_per_room_message() {
    let mut fixture = working("claude").await;
    let worker = item(&fixture).await;
    fixture.actor.runtime_store.set_room_lead(Some(&worker.bot_id)).await.unwrap();
    turn(&mut fixture, "The tests are still running.", tests()).await;
    say(&mut fixture, "Stop", "The tests are still running.", json!({"background_tasks":tests()})).await;
    let queued = fixture.actor.runtime_store.queued_bot_wakes().await.unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].cause, BotWakeCause::Progress);
    assert!(queued[0].message_id.is_some());
    assert_eq!(item(&fixture).await.state, State::Running);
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
        full_report: None,
        risk_paths: Vec::new(),
    }], "");
    assert!(text.contains("in the background: 1 (shell)"), "{text}");
    assert!(text.contains("never retell what the worker said"));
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
    // Rate-limit failures emit QuotaPaused instead of a duplicate Interrupted wake.
    assert_eq!(wakes(&fixture).await, [BotWakeCause::QuotaPaused]);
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

/// A message that its Agent got, from the Bot or from the user.
async fn send(fixture: &Fixture, assignment: &str, text: &str, by_user: bool) -> String {
    let store = &fixture.actor.runtime_store;
    let item = store.bot_assignment(assignment).await.unwrap().unwrap();
    let id = if by_user {
        let id = uuid::Uuid::new_v4().to_string();
        let message = NewRoomMessage {
            id: id.clone(),
            project_id: Some(item.project_id.clone()),
            text: text.into(),
            target: Some(RoomTarget {
                kind: RoomTargetKind::Assignment,
                id: item.id.clone(),
                name: item.profile_name.clone(),
            }),
            ..Default::default()
        };
        store.post_room_message(message, Utc::now()).await.unwrap();
        id
    } else {
        let sent = store.post_bot_instruction("Lead", &item, text, None, Utc::now());
        sent.await.unwrap().id
    };
    for (from, to) in [
        (RoomDelivery::Queued, RoomDelivery::Sending),
        (RoomDelivery::Sending, RoomDelivery::Delivered),
    ] {
        store.move_room_message(&id, from, to, None).await.unwrap();
    }
    id
}

#[tokio::test]
async fn an_answer_reaches_the_bot_before_the_work_is_done() {
    let mut fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    let asked = send(&fixture, "assignment", "Which port?", false).await;
    turn(&mut fixture, "Port 8080.", tests()).await;
    // The same end, told again, and a further step are no further answers.
    say(&mut fixture, "Stop", "Port 8080.", json!({"background_tasks":tests()})).await;
    turn(&mut fixture, "Half of them passed.", tests()).await;
    let queued = store.queued_bot_wakes().await.unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].cause, BotWakeCause::Answered);
    let answer = store.room_message(queued[0].message_id.as_ref().unwrap()).await.unwrap().unwrap();
    assert_eq!((answer.text.as_str(), answer.reply_to), ("Port 8080.", Some(asked.clone())));
    let asked = store.room_message(&asked).await.unwrap().unwrap();
    assert_eq!(asked.delivery, Some(RoomDelivery::Answered));

    // It is no report: the work goes on and cannot be accepted.
    let running = item(&fixture).await;
    assert_eq!((running.state, running.turn_sequence), (State::Running, 0));
    let accept = BotAssignmentEvent::Accepted {
        by: BotAssignmentAccepter::Bot,
        evidence: "Seen".into(),
    };
    assert!(store.advance_bot_assignment("assignment", accept, Utc::now()).await.is_err());
    let detail = fixture.actor.wake_detail(&queued[0], &running, Utc::now()).await.unwrap();
    let (text, _) = compose(&[Update {
        assignment: running,
        cause: BotWakeCause::Answered,
        detail: detail.unwrap(),
        continues: None,
        from_user: Vec::new(),
        project: "Project".into(),
        link: None,
        full_report: None,
        risk_paths: Vec::new(),
    }], "");
    assert!(text.contains("it answered your message; work it had started still ran"), "{text}");
    assert!(text.contains("Port 8080.") && !text.contains("Half of them"), "{text}");

    turn(&mut fixture, "All green.", json!([])).await;
    assert_eq!(wakes(&fixture).await, [BotWakeCause::Answered, BotWakeCause::Reported]);
    // Each question gets its answer.
    send(&fixture, "assignment", "And the host?", false).await;
    turn(&mut fixture, "Localhost.", tests()).await;
    let causes = wakes(&fixture).await;
    assert_eq!(causes.iter().filter(|cause| **cause == BotWakeCause::Answered).count(), 2);
}

#[tokio::test]
async fn only_words_for_the_bot_wake_it_early() {
    let mut fixture = working("claude").await;
    send(&fixture, "assignment", "How far are you?", true).await;
    turn(&mut fixture, "Half done.", tests()).await;
    assert!(wakes(&fixture).await.is_empty(), "the user asked and reads the chat");

    // Without words nothing was answered yet.
    let asked = send(&fixture, "assignment", "Which port?", false).await;
    turn(&mut fixture, "", tests()).await;
    assert!(wakes(&fixture).await.is_empty());
    let store = fixture.actor.runtime_store.clone();
    let asked = store.room_message(&asked).await.unwrap().unwrap();
    assert_eq!(asked.delivery, Some(RoomDelivery::Delivered));
}

#[tokio::test]
async fn an_answer_about_accepted_work_reaches_the_bot_too() {
    let mut fixture = working("claude").await;
    turn(&mut fixture, "Done.", json!([])).await;
    let store = fixture.actor.runtime_store.clone();
    let accept = BotAssignmentEvent::Accepted {
        by: BotAssignmentAccepter::Bot,
        evidence: "Seen".into(),
    };
    store.advance_bot_assignment("assignment", accept, Utc::now()).await.unwrap();
    store.consume_bot_assignment_wakes("assignment").await.unwrap();
    send(&fixture, "assignment", "Which port?", false).await;
    turn(&mut fixture, "Port 8080.", tests()).await;
    let next = fixture.actor.bot_worker("recipient").await.unwrap().unwrap();
    let queued = store.queued_bot_wakes().await.unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!((queued[0].cause, &queued[0].assignment_id), (BotWakeCause::Answered, &next.id));
}
