#![cfg(test)]

use super::agent_title_state::AgentTitleState;
use super::bot_worker_dispatch_tests::Fixture;
use super::bot_worker_tracking_tests::{hook, working};
use super::room_closing::resumable;
use super::room_delivery_tests::{add_phone, call, from_phone, let_phone, page};
use super::ServerCommand;
use crate::terminal_host::host_error::HostResult;
use crate::terminal_host::session::Session;
use alera_core::runtime::{
    BotAssignment, BotAssignmentState as State, ManagementMobileAccess, WorkspaceTabRecord,
};
use serde_json::{json, Value};

const WORKER: &str = "assignment";
pub(super) const NATIVE: &str = "2807512d-f440-4f4d-a575-f5763d2e0bfc";

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A worker of the lead of the group chat, which has just got its task.
async fn led(agent: &str) -> Fixture {
    let mut fixture = working(agent).await;
    let store = fixture.actor.runtime_store.clone();
    let own = fixture.chat.clone();
    store
        .edit_management_bots(None, |all| {
            all.bots[0].own_session_ids = vec![own];
            Ok(())
        })
        .await
        .unwrap();
    store
        .set_room_chat(&fixture.bot, &fixture.chat)
        .await
        .unwrap();
    hook(&mut fixture, agent, NATIVE, "UserPromptSubmit", "").await;
    fixture
}

async fn item(fixture: &Fixture) -> BotAssignment {
    let store = &fixture.actor.runtime_store;
    store.bot_assignment(WORKER).await.unwrap().unwrap()
}

async fn close(fixture: &mut Fixture, confirmed: bool) -> Result<Value, String> {
    if confirmed {
        let request = json!({"assignmentId":WORKER,"confirmed":true});
        return call(fixture, "closeRoomWorker", request).await;
    }
    let closed = fixture.actor.close_for_user(WORKER, Some(0)).await;
    closed.map_err(|error| error.to_string())
}

/// What `alera.close_agent` does once the open changes are counted.
async fn lead_closes(fixture: &mut Fixture, changes: Option<usize>) -> HostResult<Value> {
    // A Terminal without work of a Bot has no assignment to name its tab.
    let store = &fixture.actor.runtime_store;
    let item = store.bot_assignment(WORKER).await.unwrap();
    let tab = item
        .and_then(|item| item.tab_id)
        .unwrap_or_else(|| "tab-recipient".into());
    let generation = fixture.generation.clone();
    let actor = &mut fixture.actor;
    let agent = actor
        .agent_to_close(&generation, "workspace".into(), tab, "recipient".into())
        .await?;
    actor.close_for_lead(&generation, agent, changes).await
}

async fn choose(fixture: &mut Fixture, question: &Value, choice: usize) -> Result<Value, String> {
    let request = json!({"messageId":id(),"questionId":question,"choices":[[choice]]});
    Ok(call(fixture, "answerRoomQuestion", request).await?["message"].clone())
}

async fn no_tab_left(fixture: &Fixture) -> bool {
    let store = &fixture.actor.runtime_store;
    let tabs = store.list_workspace_tabs("workspace").await.unwrap();
    tabs.is_empty() && fixture.actor.sessions.is_empty()
}

#[tokio::test]
async fn a_worker_at_work_is_closed_only_after_a_second_yes() {
    let mut fixture = led("claude").await;
    let asked = close(&mut fixture, false).await.unwrap();
    assert_eq!(asked, json!({"closed":false,"working":true,"changes":0}));
    assert_eq!(item(&fixture).await.state, State::Running);
    assert_eq!(
        close(&mut fixture, true).await.unwrap(),
        json!({"closed":true})
    );
    assert_eq!(item(&fixture).await.state, State::Stopped);
    assert!(no_tab_left(&fixture).await);
    let store = fixture.actor.runtime_store.clone();
    assert!(store.queued_bot_wakes().await.unwrap().is_empty());
    let page = page(&mut fixture).await;
    let events: Vec<_> = page["messages"].as_array().unwrap().iter().collect();
    assert_eq!(events.last().unwrap()["event"], "stopped");
    assert_eq!(page["assignments"][0]["canClose"], false);
    assert!(close(&mut fixture, true).await.is_err());
}

#[tokio::test]
async fn a_report_nobody_checked_is_closed_too() {
    let mut fixture = led("claude").await;
    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    assert_eq!(item(&fixture).await.state, State::Reported);
    // What is not committed stays, so nobody is asked about it.
    let closed = fixture.actor.close_for_user(WORKER, Some(3)).await.unwrap();
    assert_eq!(closed, json!({"closed":true,"changes":3}));
    assert_eq!(item(&fixture).await.state, State::Stopped);
    assert!(no_tab_left(&fixture).await);
    let store = &fixture.actor.runtime_store;
    assert!(store.queued_bot_wakes().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_report_whose_terminal_is_gone_leaves_without_touching_other_tabs() {
    let mut fixture = led("claude").await;
    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    fixture.actor.sessions.clear();
    let closed = fixture.actor.close_for_user(WORKER, None).await.unwrap();
    assert_eq!(closed, json!({"closed":true,"changes":null}));
    assert_eq!(item(&fixture).await.state, State::Stopped);
    let store = &fixture.actor.runtime_store;
    let tabs = store.list_workspace_tabs("workspace").await.unwrap();
    assert_eq!(tabs.len(), 1);
}

#[tokio::test]
async fn the_open_changes_are_counted_away_from_the_actor() {
    let mut fixture = led("claude").await;
    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    let folder = fixture.dir.path().join("project");
    git2::Repository::init(&folder).unwrap();
    std::fs::write(folder.join("new.txt"), "new").unwrap();
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    fixture.actor.inbox = inbox;
    let request = json!({"assignmentId":WORKER});
    let started = fixture.actor.start_closing(1, 7, &request).await;
    started.unwrap();
    let counted = loop {
        match commands.recv().await.unwrap() {
            ServerCommand::AgentChangesCounted { changes, .. } => break changes,
            _ => continue,
        }
    };
    assert_eq!(counted, Some(1));
    // Only the desktop app may ask, not a tool or a phone.
    assert!(fixture.actor.start_closing(2, 8, &request).await.is_err());
}

#[tokio::test]
async fn the_lead_closes_an_idle_agent_and_asks_about_a_busy_one() {
    let mut fixture = led("claude").await;
    let asked = lead_closes(&mut fixture, Some(2)).await.unwrap();
    assert_eq!(asked["kind"], "closeQuestionAsked");
    let again = lead_closes(&mut fixture, Some(2)).await.unwrap();
    assert_eq!(asked["questionId"], again["questionId"]);
    let messages = page(&mut fixture).await["messages"].clone();
    let question = messages.as_array().unwrap().last().unwrap().clone();
    assert_eq!(question["id"], asked["questionId"]);
    let shown = &question["question"]["items"][0];
    assert_eq!(shown["options"][0]["label"], "Close");
    assert_eq!(shown["options"][1]["label"], "Keep");
    let text = shown["question"].as_str().unwrap();
    assert!(text.contains("still working") && text.contains("2 changes"));

    // The Host only knows its own two choices.
    let question = &asked["questionId"];
    let own = json!({"messageId":id(),"questionId":question,"choices":[[]],"own":["Later"]});
    assert!(call(&mut fixture, "answerRoomQuestion", own).await.is_err());

    // The lead gets no turn for the answer, which counts once.
    let kept = choose(&mut fixture, &asked["questionId"], 1).await.unwrap();
    assert!(kept["target"].is_null() && kept["delivery"].is_null());
    assert_eq!(item(&fixture).await.state, State::Running);
    assert!(choose(&mut fixture, &asked["questionId"], 0).await.is_err());

    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    let closed = lead_closes(&mut fixture, Some(2)).await.unwrap();
    assert_eq!(closed["kind"], "agentClosed");
    assert_eq!(closed["uncommittedFiles"], 2);
    assert!(closed["note"].as_str().unwrap().contains("2 files in its worktree are not committed"));
    assert!(no_tab_left(&fixture).await);
}

#[tokio::test]
async fn an_agent_is_closed_also_when_git_says_nothing() {
    let mut fixture = led("claude").await;
    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    let closed = lead_closes(&mut fixture, None).await.unwrap();
    assert_eq!(closed["kind"], "agentClosed");
    assert!(closed["uncommittedFiles"].is_null());
    assert!(closed["note"].as_str().unwrap().contains("Git could not tell"));
    assert!(no_tab_left(&fixture).await);
}

#[tokio::test]
async fn an_agent_that_waits_for_the_user_is_asked_about() {
    let mut fixture = led("claude").await;
    hook(&mut fixture, "claude", NATIVE, "PermissionRequest", "").await;
    let asked = lead_closes(&mut fixture, Some(0)).await.unwrap();
    assert_eq!(asked["kind"], "closeQuestionAsked");
    let messages = page(&mut fixture).await["messages"].clone();
    let question = &messages.as_array().unwrap().last().unwrap()["question"];
    let text = question["items"][0]["question"].as_str().unwrap();
    assert!(text.contains("waits for an answer in its Terminal"), "{text}");
}

#[tokio::test]
async fn a_yes_closes_the_agent_that_was_meant() {
    let mut fixture = led("claude").await;
    let asked = lead_closes(&mut fixture, Some(0)).await.unwrap();
    // It finished meanwhile, which changes nothing.
    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    choose(&mut fixture, &asked["questionId"], 0).await.unwrap();
    assert!(no_tab_left(&fixture).await);
    assert_eq!(item(&fixture).await.state, State::Stopped);
}

#[tokio::test]
async fn a_phone_with_control_answers_the_question() {
    let mut fixture = led("claude").await;
    add_phone(&mut fixture).await;
    let asked = lead_closes(&mut fixture, Some(0)).await.unwrap();
    for (access, choice) in [
        (ManagementMobileAccess::ReadOnly, 0),
        (ManagementMobileAccess::Control, 0),
    ] {
        let_phone(&fixture, access).await;
        let request =
            json!({"messageId":id(),"questionId":asked["questionId"],"choices":[[choice]]});
        let answered = from_phone(&mut fixture, "answerRoomQuestion", request).await;
        let closed = access == ManagementMobileAccess::Control;
        assert_eq!(answered.is_ok(), closed, "{answered:?}");
        assert_eq!(no_tab_left(&fixture).await, closed);
    }
    // Without the question a phone still closes nothing.
    let request = json!({"assignmentId":WORKER,"confirmed":true});
    assert!(from_phone(&mut fixture, "closeRoomWorker", request).await.is_err());
}

#[tokio::test]
async fn a_late_yes_does_no_harm() {
    let mut fixture = led("claude").await;
    // With approvals the user is asked about an idle Agent too.
    let store = fixture.actor.runtime_store.clone();
    let mut prefs = store.management_preferences().await.unwrap();
    prefs.preferences.mcp_auto_approve = false;
    store
        .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
        .await
        .unwrap();
    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    let asked = lead_closes(&mut fixture, Some(1)).await.unwrap();
    hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
    let refused = choose(&mut fixture, &asked["questionId"], 0).await;
    assert!(refused.unwrap_err().contains("other work"));
    assert_eq!(fixture.actor.sessions.len(), 1);
    assert!(choose(&mut fixture, &asked["questionId"], 0).await.is_err());

    let asked = lead_closes(&mut fixture, Some(1)).await.unwrap();
    fixture.actor.sessions.clear();
    let refused = choose(&mut fixture, &asked["questionId"], 0).await;
    assert!(refused.unwrap_err().contains("already ended"));
}

#[tokio::test]
async fn only_a_chat_of_the_group_chat_closes_for_the_user() {
    let mut fixture = working("claude").await;
    let refused = lead_closes(&mut fixture, Some(0)).await;
    assert!(refused.unwrap_err().to_string().contains("group chat"));
}

/// A Terminal the Host took over: no work of a Bot and no report since.
/// `detected` is the Agent process below its shell.
async fn taken_over(detected: Option<&'static str>) -> Fixture {
    let mut fixture = Fixture::new(true).await;
    let store = fixture.actor.runtime_store.clone();
    let own = fixture.chat.clone();
    store
        .edit_management_bots(None, |all| {
            all.bots[0].own_session_ids = vec![own];
            Ok(())
        })
        .await
        .unwrap();
    store
        .set_room_chat(&fixture.bot, &fixture.chat)
        .await
        .unwrap();
    store
        .set_metadata("settings.agents.agentStatusHooks", r#"{"codex":true}"#)
        .await
        .unwrap();
    let mut session = Session::driver_test_stub("recipient", 80, 24);
    session.agent_identity.unheard = true;
    session.agent_identity.declared = Some("codex".into());
    session.agent_identity.detected = detected;
    let mut tab = resumable_tab("codex");
    tab.payload = json!({"terminalSessionId":"recipient","agentType":"codex"});
    store.upsert_workspace_tab(tab).await.unwrap();
    fixture.actor.sessions.insert("recipient".into(), session);
    fixture
}

#[tokio::test]
async fn a_silent_agent_of_the_last_host_is_closed_only_after_a_yes() {
    for agent in ["codex", "grok", "devin"] {
        let mut fixture = taken_over(Some(agent)).await;
        // Nobody knows whether it works, so it is never closed at once.
        let asked = lead_closes(&mut fixture, Some(0)).await.unwrap();
        assert_eq!(asked["kind"], "closeQuestionAsked", "{agent}");
        assert_eq!(fixture.actor.sessions.len(), 1);
        let messages = page(&mut fixture).await["messages"].clone();
        let question = &messages.as_array().unwrap().last().unwrap()["question"];
        let text = question["items"][0]["question"].as_str().unwrap();
        assert!(!text.contains("this Agent"), "{text}");
        choose(&mut fixture, &asked["questionId"], 0).await.unwrap();
        assert!(no_tab_left(&fixture).await, "{agent}");
    }
}

#[tokio::test]
async fn a_terminal_with_only_a_shell_is_not_closed() {
    // The Agent ended, or there never was one.
    let mut fixture = taken_over(None).await;
    let refused = lead_closes(&mut fixture, Some(0)).await;
    assert!(refused
        .unwrap_err()
        .to_string()
        .contains("not reported an Agent"));

    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.agent_identity.unheard = false;
    session.agent_identity.declared = None;
    let refused = lead_closes(&mut fixture, Some(0)).await;
    assert!(refused
        .unwrap_err()
        .to_string()
        .contains("not reported an Agent"));
    assert_eq!(fixture.actor.sessions.len(), 1);
}

#[tokio::test]
async fn a_yes_comes_too_late_for_a_silent_agent() {
    let mut fixture = taken_over(Some("codex")).await;
    let asked = lead_closes(&mut fixture, Some(0)).await.unwrap();
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    let refused = choose(&mut fixture, &asked["questionId"], 0).await;
    assert!(refused.unwrap_err().contains("other work"));
    assert_eq!(fixture.actor.sessions.len(), 1);

    let mut fixture = taken_over(Some("codex")).await;
    let asked = lead_closes(&mut fixture, Some(0)).await.unwrap();
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.agent_identity.detected = None;
    let refused = choose(&mut fixture, &asked["questionId"], 0).await;
    assert!(refused.unwrap_err().contains("already ended"));
    assert_eq!(fixture.actor.sessions.len(), 1);
}

pub(super) fn resumable_tab(launcher: &str) -> WorkspaceTabRecord {
    let now = chrono::Utc::now();
    let mut tab = WorkspaceTabRecord {
        id: "tab-recipient".into(),
        workspace_id: "workspace".into(),
        kind: "terminal".into(),
        title: "Worker".into(),
        created_at: now,
        updated_at: now,
        payload: json!({"terminalSessionId":"recipient","agentType":"claude",
            "initialPrompt":"Fix CI","initialManagedAgentLaunch":{"executable":launcher,"arguments":[]}}),
    };
    let mut state = AgentTitleState::new(false);
    state.observe("claude", Some(NATIVE), "", 0);
    state.write(&mut tab);
    tab
}

#[test]
fn only_a_launch_that_surely_resumes_is_offered_again() {
    assert!(resumable(&resumable_tab("claude")));
    assert!(!resumable(&resumable_tab("my-wrapper")));
    let mut unknown = resumable_tab("claude");
    AgentTitleState::new(false).write(&mut unknown);
    assert!(!resumable(&unknown));
    let mut moved = resumable_tab("claude");
    moved.payload["lastTerminalTabTransfer"] = json!({"id":"x"});
    assert!(!resumable(&moved));
}

/// Opens a real Terminal, but only looks at what would be typed into it.
#[cfg(feature = "isolated-host-conformance")]
#[tokio::test]
async fn a_closed_agent_goes_on_in_its_own_conversation() {
    let _environment = crate::test_environment::set(&[("ALERA_TEST_ISOLATED_HOST", "1")]);
    let mut fixture = led("claude").await;
    let mut tab = resumable_tab("claude");
    tab.id = item(&fixture).await.tab_id.unwrap();
    let store = fixture.actor.runtime_store.clone();
    store.upsert_workspace_tab(tab).await.unwrap();
    hook(&mut fixture, "claude", NATIVE, "Stop", "Done").await;
    close(&mut fixture, false).await.unwrap();
    let before = page(&mut fixture).await["assignments"][0].clone();
    assert_eq!(
        (&before["canReopen"], &before["canClose"], &before["canBeTold"]),
        (&json!(true), &json!(false), &json!(false))
    );

    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    fixture.actor.inbox = inbox;
    let request = json!({"assignmentId":WORKER});
    let opened = call(&mut fixture, "reopenRoomWorker", request.clone())
        .await
        .unwrap()["assignment"]
        .clone();
    assert_eq!(
        (&opened["state"], &opened["canReopen"], &opened["canClose"]),
        (&json!("stopped"), &json!(false), &json!(true))
    );
    assert_eq!(opened["canBeTold"], true);
    assert!(call(&mut fixture, "reopenRoomWorker", request).await.is_err());
    let typed = loop {
        match commands.recv().await.unwrap() {
            ServerCommand::TerminalStartupInput { command, .. } => break command,
            _ => continue,
        }
    };
    assert!(typed.contains("--resume") && typed.contains(NATIVE));
    assert!(!typed.contains("Fix CI"));

    // Nothing is typed before the Agent says that it is there.
    assert!(!fixture.actor.is_ready_again("recipient"));
    hook(&mut fixture, "claude", NATIVE, "SessionStart", "").await;
    assert_eq!(item(&fixture).await.state, State::Stopped);
    assert!(!fixture.actor.is_ready_again("recipient"));
    tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
    assert!(fixture.actor.is_ready_again("recipient"));
    for (_, mut session) in fixture.actor.sessions.drain() {
        session.terminate(true, &fixture.actor.history, 1024).await;
    }
}

#[tokio::test]
async fn a_result_is_accepted_from_its_card_also_on_a_phone() {
    let mut fixture = led("claude").await;
    add_phone(&mut fixture).await;
    let request = json!({"assignmentId":WORKER,"evidence":"Accepted by the user in Alera."});
    let_phone(&fixture, ManagementMobileAccess::Control).await;
    let early = from_phone(&mut fixture, "acceptAssignment", request.clone()).await;
    let early = early.unwrap_err();
    assert!(early.contains("works on this again"), "{early}");
    hook(&mut fixture, "claude", NATIVE, "Stop", "All green").await;
    let rooms = from_phone(&mut fixture, "rooms", json!({})).await.unwrap();
    let worker = rooms["room"]["workers"][0].clone();
    let page = from_phone(&mut fixture, "roomMessages", json!({})).await.unwrap();
    let last = page["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(worker["state"], "reported");
    assert_eq!((&last["event"], &worker["reportMessageId"]), (&json!("reported"), &last["id"]));
    let_phone(&fixture, ManagementMobileAccess::ReadOnly).await;
    assert!(from_phone(&mut fixture, "acceptAssignment", request.clone()).await.is_err());
    let_phone(&fixture, ManagementMobileAccess::Control).await;
    // Not the other work of the Bot.
    let accepted = from_phone(&mut fixture, "acceptAssignment", request.clone()).await;
    assert_eq!(accepted.unwrap(), json!({}));
    assert_eq!(item(&fixture).await.state, State::Accepted);
    // Somebody else was faster, which is no error.
    assert!(from_phone(&mut fixture, "acceptAssignment", request).await.is_ok());
}

#[tokio::test]
async fn a_phone_interrupts_a_worker_whose_terminal_stays() {
    let mut fixture = led("claude").await;
    add_phone(&mut fixture).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let request = json!({"assignmentId":WORKER});
    let_phone(&fixture, ManagementMobileAccess::ReadOnly).await;
    assert!(from_phone(&mut fixture, "stopAssignment", request.clone()).await.is_err());
    assert_eq!(item(&fixture).await.state, State::Running);
    assert!(typed().is_none());
    let_phone(&fixture, ManagementMobileAccess::Control).await;
    let rooms = from_phone(&mut fixture, "rooms", json!({})).await.unwrap();
    let features = rooms["room"]["features"].as_array().unwrap();
    assert!(features.contains(&json!("stopWork")));
    // Not the other work of the Bot.
    let stopped = from_phone(&mut fixture, "stopAssignment", request).await;
    assert_eq!(stopped.unwrap(), json!({}));
    assert_eq!(item(&fixture).await.state, State::Stopped);
    // One key for what it does now, and no end of its Terminal.
    assert!(typed().is_some_and(|(key, _)| key.len() == 1));
    assert!(typed().is_none());
    assert!(fixture.actor.sessions["recipient"].running());
    for (_, mut session) in fixture.actor.sessions.drain() {
        session.terminate(true, &fixture.actor.history, 1024).await;
    }
}
