#![cfg(test)]

use super::bot_work_requests_tests::tool;
use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working};
use super::room_delivery::ROOM_GENERATION;
use super::room_delivery_tests::{page, state};
use crate::terminal_host::session::NOT_TYPED;
use alera_core::runtime::{BotAssignmentState as State, RoomDelivery};
use chrono::Utc;
use serde_json::{json, Value};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// An Agent the user started, which has worked once.
async fn own(native: &str) -> Fixture {
    let mut fixture = fresh("claude").await;
    hook(&mut fixture, "claude", native, "UserPromptSubmit", "").await;
    fixture
}

async fn fresh(agent: &'static str) -> Fixture {
    let mut fixture = working(agent).await;
    let store = fixture.actor.runtime_store.clone();
    for table in ["botAssignments", "roomMessages"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
            .execute(store.pool())
            .await
            .unwrap();
    }
    store
        .set_metadata(
            "settings.agents.agentStatusHooks",
            r#"{"claude":true,"codex":true,"grok":true,"agy":true}"#,
        )
        .await
        .unwrap();
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.buffer = crate::terminal_host::buffer::ScrollbackBuffer::new(65536, &[]);
    session.agent_identity.declared = Some(agent.into());
    session.agent_identity.detected = Some(agent);
    session.agent_identity.first_message_start = Some(session.output_stream_range().1);
    fixture
}

fn target() -> Value {
    json!({"workspaceId":"workspace","tabId":"tab-recipient","handle":"recipient"})
}

async fn work(fixture: &Fixture, id: &Value) -> State {
    let store = &fixture.actor.runtime_store;
    let item = store.bot_assignment(id.as_str().unwrap()).await.unwrap();
    item.unwrap().state
}

async fn wakes(fixture: &Fixture) -> usize {
    let store = &fixture.actor.runtime_store;
    store.queued_bot_wakes().await.unwrap().len()
}

#[tokio::test]
async fn a_bot_sees_every_agent_and_follows_one() {
    let native = id();
    let mut fixture = own(&native).await;
    let agents = tool(&mut fixture, "alera.list_agents", json!({}))
        .await
        .unwrap();
    let agent = agents["items"][0].clone();
    assert_eq!(
        (&agent["handle"], &agent["state"], &agent["projectName"]),
        (&json!("recipient"), &json!("working"), &json!("Fixture"))
    );
    assert_eq!(
        (&agent["title"], &agent["prompt"]),
        (&json!("Worker"), &json!("Fix CI"))
    );
    assert!(agent["assignmentId"].is_null());
    let other = json!({"projectId":"elsewhere"});
    let other = tool(&mut fixture, "alera.list_agents", other)
        .await
        .unwrap();
    assert_eq!(other["total"], 0);

    let followed = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    let work_id = followed["assignmentId"].clone();
    assert_eq!(followed["state"], "running");
    let again = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    assert_eq!(again["assignmentId"], work_id);
    // Following is no news, and leaves the worktree free for a worker.
    assert_eq!(page(&mut fixture).await["messages"], json!([]));
    let store = fixture.actor.runtime_store.clone();
    assert!(store.busy_assignment_workspaces().await.unwrap().is_empty());
    store
        .check_bot_dispatch(&fixture.bot, "workspace")
        .await
        .unwrap();

    hook(&mut fixture, "claude", &native, "Stop", "All green").await;
    assert_eq!(work(&fixture, &work_id).await, State::Reported);
    assert_eq!(wakes(&fixture).await, 1);
    let agents = tool(&mut fixture, "alera.list_agents", json!({}))
        .await
        .unwrap();
    assert_eq!(agents["items"][0]["assignmentId"], work_id);
    assert_eq!(agents["items"][0]["lastAnswer"], "All green");

    let gone = json!({"assignmentId":work_id});
    tool(&mut fixture, "alera.unfollow_agent", gone.clone())
        .await
        .unwrap();
    assert_eq!(wakes(&fixture).await, 0);
    assert!(tool(&mut fixture, "alera.unfollow_agent", gone)
        .await
        .is_err());
}

#[tokio::test]
async fn an_instruction_reaches_a_busy_agent_but_waits_behind_a_question() {
    let native = id();
    let mut fixture = own(&native).await;
    fixture.actor.rooms.enabled = true;
    let followed = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    let request = json!({"assignmentId":followed["assignmentId"],"text":"Add a test"});
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let instance = session.instance_id();
    let mut typed = session.capture_test_input();
    // It works, and gets both at once in the order they were written.
    let first = tool(&mut fixture, "alera.message_worker", request)
        .await
        .unwrap();
    assert_eq!(first["kind"], "messageSent", "{first}");
    let request = json!({"assignmentId":followed["assignmentId"],"text":"And a note"});
    let second = tool(&mut fixture, "alera.message_worker", request)
        .await
        .unwrap();
    assert_eq!(second["kind"], "messageQueued", "{second}");
    let (text, _) = typed().unwrap();
    assert!(String::from_utf8(text).unwrap().contains("Add a test"));
    assert!(typed().is_none());
    let messages = page(&mut fixture).await["messages"].clone();
    assert_eq!(messages[0]["author"], "bot");
    assert_eq!(messages[0]["target"]["kind"], "assignment");
    let sent = messages[0]["id"].as_str().unwrap().to_owned();
    let written = |fixture: &mut Fixture| {
        fixture
            .actor
            .agent_presence
            .revoke_management_input("recipient");
    };
    written(&mut fixture);
    fixture
        .actor
        .finish_management_agent_message("recipient", instance, ROOM_GENERATION, &sent, None)
        .await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    let (text, _) = typed().unwrap();
    assert!(String::from_utf8(text).unwrap().contains("And a note"));
    // Something else took the Terminal before a word was typed.
    let sent = messages[1]["id"].as_str().unwrap().to_owned();
    let error = Some(format!(
        "Management input {NOT_TYPED}; no automatic replay."
    ));
    hook(&mut fixture, "claude", &native, "PermissionRequest", "").await;
    written(&mut fixture);
    fixture
        .actor
        .finish_management_agent_message("recipient", instance, ROOM_GENERATION, &sent, error)
        .await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    assert!(typed().is_none());
    assert_eq!(
        state(&fixture, &messages[1]).await,
        Some(RoomDelivery::Queued)
    );
    let waiting = page(&mut fixture).await["messages"][1].clone();
    let why = waiting["problem"].as_str().unwrap();
    assert!(why.contains("shows a question"), "{why}");

    hook(&mut fixture, "claude", &native, "PostToolUse", "").await;
    fixture.actor.handle_room_tick(Utc::now()).await;
    let (text, _) = typed().unwrap();
    assert!(String::from_utf8(text).unwrap().contains("And a note"));
    assert!(typed().is_none());
}

#[tokio::test]
async fn an_idle_agent_is_followed_without_a_message_and_may_be_closed() {
    let native = id();
    let mut fixture = own(&native).await;
    hook(&mut fixture, "claude", &native, "Stop", "Done").await;
    let followed = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    let work_id = followed["assignmentId"].clone();
    assert_eq!(followed["state"], "reported");
    assert_eq!(wakes(&fixture).await, 0);
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    assert_eq!(work(&fixture, &work_id).await, State::Running);
    fixture.actor.lose_bot_worker("recipient", "closed").await;
    assert_eq!(work(&fixture, &work_id).await, State::Stopped);
    assert_eq!(wakes(&fixture).await, 0);
}

#[tokio::test]
async fn only_a_known_agent_can_be_followed_and_reviewed_actions_stay_reviewed() {
    let native = id();
    let mut fixture = own(&native).await;
    for (key, value) in [("handle", "x"), ("tabId", "x"), ("workspaceId", "x")] {
        let mut wrong = target();
        wrong[key] = json!(value);
        assert!(tool(&mut fixture, "alera.follow_agent", wrong)
            .await
            .is_err());
    }
    let followed = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    let store = fixture.actor.runtime_store.clone();
    let mut prefs = store.management_preferences().await.unwrap();
    prefs.preferences.mcp_auto_approve = false;
    store
        .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
        .await
        .unwrap();
    let request = json!({"assignmentId":followed["assignmentId"],"text":"Add a test"});
    let refused = tool(&mut fixture, "alera.message_worker", request).await;
    assert!(refused.unwrap_err().contains("reviews every action"));
}

#[tokio::test]
async fn first_message_is_listed_followed_and_delivered_once() {
    for (agent, prompt) in [
        ("codex", include_str!("first_message_samples/codex-3.ansi")),
        ("grok", include_str!("first_message_samples/grok-1.ansi")),
        ("grok", include_str!("first_message_samples/grok-2.ansi")),
    ] {
        let mut fixture = fresh(agent).await;
        let agents = tool(&mut fixture, "alera.list_agents", json!({}))
            .await
            .unwrap();
        assert_eq!(agents["items"][0]["state"], "notStarted", "{agents}");
        assert_eq!(agents["items"][0]["agent"], agent);
        let followed = tool(&mut fixture, "alera.follow_agent", target())
            .await
            .unwrap();
        let session = fixture.actor.sessions.get_mut("recipient").unwrap();
        let mut typed = session.capture_test_input();
        session.append_output(prompt.as_bytes());
        let mut request = target();
        request["text"] = json!("Fix CI");
        let name = if agent == "grok" {
            request["mode"] = json!("submit");
            "alera.propose_terminal_input"
        } else {
            "alera.propose_agent_message"
        };
        let receipt = tool(&mut fixture, name, request.clone()).await.unwrap();
        let (bytes, enter) = typed().unwrap_or_else(|| panic!("{agent}: {receipt}"));
        assert!(String::from_utf8(bytes).unwrap().contains("Fix CI"));
        assert_eq!(enter, b"\r");
        let instance = fixture.actor.sessions["recipient"].instance_id();
        fixture
            .actor
            .agent_presence
            .revoke_management_input("recipient");
        if name == "alera.propose_agent_message" {
            let first_id = receipt["messageId"].as_str().unwrap().to_owned();
            fixture
                .actor
                .finish_management_agent_message(
                    "recipient",
                    instance,
                    ROOM_GENERATION,
                    &first_id,
                    None,
                )
                .await;
            let queued = tool(&mut fixture, name, request).await.unwrap();
            assert_eq!(queued["kind"], "messageQueued", "{agent}: {queued}");
            assert_eq!(queued["deliveryStatus"], "queued", "{agent}: {queued}");
            assert!(
                queued["reason"]
                    .as_str()
                    .is_some_and(|why| why.contains("already submitted")),
                "{agent}: {queued}"
            );
        } else {
            assert!(tool(&mut fixture, name, request).await.is_err());
        }
        assert!(typed().is_none());
        let listed = tool(&mut fixture, "alera.list_agents", json!({}))
            .await
            .unwrap();
        assert_eq!(listed["items"][0]["assignmentId"], followed["assignmentId"]);
        let native = id();
        hook(&mut fixture, agent, &native, "UserPromptSubmit", "").await;
        hook(&mut fixture, agent, &native, "Stop", "All green").await;
        assert_eq!(
            work(&fixture, &followed["assignmentId"]).await,
            State::Reported,
            "{agent}"
        );
        assert_eq!(wakes(&fixture).await, 1, "{agent}");
    }
}

#[tokio::test]
async fn first_message_refuses_gates_and_unknown_screens_through_both_tools() {
    for (agent, output, reason) in [
        (
            "codex",
            include_str!("first_message_samples/codex-1.ansi"),
            "review",
        ),
        (
            "codex",
            include_str!("first_message_samples/codex-2.ansi"),
            "review",
        ),
        (
            "codex",
            include_str!("first_message_samples/codex-new-1.ansi"),
            "review",
        ),
        (
            "codex",
            include_str!("first_message_samples/codex-new-2.ansi"),
            "review",
        ),
        (
            "agy",
            include_str!("first_message_samples/agy-1.ansi"),
            "trust",
        ),
        (
            "agy",
            include_str!("first_message_samples/agy-2.ansi"),
            "trust",
        ),
        ("agy", "❯ Type a request", "Cannot verify"),
        (
            "codex",
            "\x1b]7501;state=blocked\x07Hooks need review",
            "review",
        ),
        (
            "codex",
            "› Ask\n? for shortcuts\x1b]7501;state=blocked\x1b\\",
            "confirmation",
        ),
        ("agy", "Do you trust the contents of this project?", "trust"),
        ("grok", "Sign in to Grok", "sign in"),
        ("grok", "Ask Grok\nPress Enter to continue", "confirmation"),
        ("agy", "Type a request\x1b[2JLoading", "Cannot verify"),
        (
            "grok",
            "Ask Grok anything\r\nUnknown dialog",
            "Cannot verify",
        ),
        ("codex", "", "Cannot verify"),
    ] {
        let mut fixture = fresh(agent).await;
        let session = fixture.actor.sessions.get_mut("recipient").unwrap();
        let mut typed = session.capture_test_input();
        session.append_output(output.as_bytes());
        let mut request = target();
        request["text"] = json!("Fix CI");
        for name in [
            "alera.propose_agent_message",
            "alera.propose_terminal_input",
        ] {
            if name.ends_with("input") {
                request["mode"] = json!("submit");
            }
            if name == "alera.propose_agent_message" {
                let queued = tool(&mut fixture, name, request.clone()).await.unwrap();
                assert_eq!(queued["kind"], "messageQueued", "{name} {agent}: {queued}");
                assert_eq!(
                    queued["deliveryStatus"], "queued",
                    "{name} {agent}: {queued}"
                );
                assert!(
                    queued["reason"]
                        .as_str()
                        .is_some_and(|why| why.contains(reason)),
                    "{name} {agent}: {queued}"
                );
            } else {
                let err = tool(&mut fixture, name, request.clone()).await.unwrap_err();
                assert!(err.contains(reason), "{name} {agent}: {err}");
            }
            assert!(typed().is_none());
        }
    }
}

#[tokio::test]
async fn first_message_requires_the_launched_process_and_rechecks_after_review() {
    let mut fixture = fresh("codex").await;
    let actor = &mut fixture.actor;
    let session = actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    session.append_output(include_bytes!("first_message_samples/codex-3.ansi"));
    session.agent_identity.detected = None;
    assert!(session.first_message_provider().is_err());
    session.agent_identity.detected = Some("codex");
    let workspace = actor
        .management_workspace_target("workspace")
        .await
        .unwrap();
    let proposal = actor
        .capture_management_agent_input(workspace, "tab-recipient", "recipient")
        .unwrap();
    actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .append_output(b"Hooks need review");
    actor.queue_management_agent_message(ROOM_GENERATION, "id", &proposal, "Fix CI");
    assert!(typed().is_none());
    let session = actor.sessions.get_mut("recipient").unwrap();
    session.agent_identity.declared = None;
    assert!(session.unreported_agent().is_none());
    assert!(tool(&mut fixture, "alera.follow_agent", target())
        .await
        .is_err());
    let list = tool(&mut fixture, "alera.list_agents", json!({}))
        .await
        .unwrap();
    assert_eq!(list["total"], 0);
}

#[tokio::test]
async fn first_message_late_hook_review_revokes_deferred_enter() {
    let mut fixture = fresh("codex").await;
    let actor = &mut fixture.actor;
    let session = actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    session.append_output(include_bytes!("first_message_samples/codex-3.ansi"));
    let workspace = actor
        .management_workspace_target("workspace")
        .await
        .unwrap();
    let proposal = actor
        .capture_management_agent_input(workspace, "tab-recipient", "recipient")
        .unwrap();
    actor.queue_management_agent_message(ROOM_GENERATION, "id", &proposal, "Fix CI");
    assert!(typed().is_some());
    assert!(actor.agent_presence.management_input_pending("recipient"));
    actor
        .handle_pty_output("recipient".into(), b"\x1b]7501;state=blocked\x07".to_vec())
        .await;
    assert!(!actor.agent_presence.management_input_pending("recipient"));
}

#[tokio::test]
async fn propose_agent_message_follows_idle_unfollowed_agent_on_delivery_once() {
    let native = id();
    let mut fixture = own(&native).await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "claude", &native, "Stop", "Ready").await;
    let instance = fixture.actor.sessions["recipient"].instance_id();
    let generation = fixture.generation.clone();
    let mut typed = fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .capture_test_input();

    let mut request = target();
    request["text"] = json!("Run the checks");
    let receipt = tool(&mut fixture, "alera.propose_agent_message", request)
        .await
        .unwrap();
    assert_eq!(receipt["status"], "queued", "{receipt}");
    assert!(typed().is_some());
    assert!(fixture
        .actor
        .bot_worker("recipient")
        .await
        .unwrap()
        .is_none());

    let action_id = receipt["actionId"].as_str().unwrap().to_owned();
    fixture
        .actor
        .agent_presence
        .revoke_management_input("recipient");
    fixture
        .actor
        .finish_management_agent_message("recipient", instance, &generation, &action_id, None)
        .await;

    let item = fixture
        .actor
        .bot_worker("recipient")
        .await
        .unwrap()
        .expect("agent must be followed immediately upon delivery");
    assert_eq!(item.state, State::Running);
    let rooms = super::room_delivery_tests::call(&mut fixture, "rooms", json!({}))
        .await
        .unwrap();
    let worker = &rooms["room"]["workers"][0];
    assert_eq!(worker["id"], item.id);
    assert_eq!(worker["activity"]["state"], "working");
    let listed = super::room_delivery_tests::call(&mut fixture, "roomAgents", json!({}))
        .await
        .unwrap();
    assert_eq!(listed["agents"][0]["link"], "followed");
    assert_eq!(listed["agents"][0]["assignmentId"], item.id);

    // Repeating delivery completion or receiving UserPromptSubmit must not duplicate work or wakes.
    fixture
        .actor
        .finish_management_agent_message("recipient", instance, &generation, &action_id, None)
        .await;
    hook(&mut fixture, "claude", &native, "UserPromptSubmit", "").await;
    assert_eq!(
        fixture
            .actor
            .runtime_store
            .bot_assignments(&fixture.bot)
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(wakes(&fixture).await, 0);

    hook(&mut fixture, "claude", &native, "Stop", "All green").await;
    assert_eq!(work(&fixture, &json!(item.id)).await, State::Reported);
    assert_eq!(wakes(&fixture).await, 1);
}

#[tokio::test]
async fn a_restricted_bot_cannot_give_an_idle_agent_new_work() {
    let native = id();
    let mut fixture = own(&native).await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, "claude", &native, "Stop", "Ready").await;
    let followed = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    fixture
        .actor
        .runtime_store
        .set_metadata("agents.restrictDispatch", "1")
        .await
        .unwrap();
    let mut typed = fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .capture_test_input();

    // By its Terminal, and by its assignment also without a title.
    let mut request = target();
    request["text"] = json!("Run the checks");
    let by_terminal = tool(&mut fixture, "alera.propose_agent_message", request).await;
    assert!(by_terminal.is_err(), "{by_terminal:?}");
    let by_assignment = tool(
        &mut fixture,
        "alera.message_worker",
        json!({"assignmentId":followed["assignmentId"],"text":"Run the checks"}),
    )
    .await;
    assert!(by_assignment.is_err(), "{by_assignment:?}");
    assert!(typed().is_none());
}

#[tokio::test]
async fn naming_an_agent_is_recorded_also_when_nothing_is_restricted() {
    let native = id();
    let mut fixture = own(&native).await;
    fixture.actor.rooms.enabled = true;
    let followed = tool(&mut fixture, "alera.follow_agent", target())
        .await
        .unwrap();
    let work_id = followed["assignmentId"].as_str().unwrap().to_owned();
    tool(
        &mut fixture,
        "alera.message_worker",
        json!({"assignmentId":work_id,"text":"Go on","userNamedAgentMessageId":id()}),
    )
    .await
    .unwrap();
    let store = &fixture.actor.runtime_store;
    let (user_named, _) = store.bot_assignment_dispatch_meta(&work_id).await.unwrap();
    assert!(user_named);
}

#[path = "agent_child_hook_tests.rs"]
mod child_hooks;

#[path = "busy_queue_tests.rs"]
mod busy_queue;

#[path = "agy_background_input_tests.rs"]
mod agy_background;
