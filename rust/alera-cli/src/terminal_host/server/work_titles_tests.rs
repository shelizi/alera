use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working_on};
use super::super::room_delivery_tests::{call, page};
use super::super::terminal_startup_commands::terminal_session_id;
use super::*;
use alera_core::runtime::NewBotAssignment;

const WORK: &str = "5b0f8f4e-3f3e-4c57-9a0e-0d5a4f5b6c7d";
const TAB: &str = "tab-recipient";

/// An Agent that works for the Bot.
async fn at_work(agent: &str, native: &str) -> Fixture {
    // The tools take only an ID as Alera makes them.
    let mut fixture = working_on(WORK, agent).await;
    fixture.actor.rooms.enabled = true;
    hook(&mut fixture, agent, native, "UserPromptSubmit", "").await;
    fixture
}

fn native() -> String {
    Uuid::new_v4().to_string()
}

async fn tab(fixture: &Fixture) -> WorkspaceTabRecord {
    let store = &fixture.actor.runtime_store;
    store.find_workspace_tab(TAB).await.unwrap().unwrap()
}

/// What the tab, the group chat and the Bot call the newest work.
async fn names(fixture: &mut Fixture) -> [String; 3] {
    let tab = tab(fixture).await.title;
    let board = call(fixture, "roomBoard", json!({})).await.unwrap();
    let list = tool(fixture, "alera.list_assignments", json!({}))
        .await
        .unwrap();
    let newest = |all: &Value| {
        let mut all = all.as_array().unwrap().clone();
        all.sort_by_key(|item| item["createdAt"].as_str().unwrap().to_owned());
        all.last().unwrap()["title"].as_str().unwrap().to_owned()
    };
    [tab, newest(&board["assignments"]), newest(&list["items"])]
}

async fn send(fixture: &mut Fixture, title: Option<&str>, text: &str) {
    let mut arguments = json!({"assignmentId":WORK,"text":text});
    if let Some(title) = title {
        arguments["title"] = json!(title);
    }
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let _typed = session.capture_test_input();
    let sent = tool(fixture, "alera.message_worker", arguments)
        .await
        .unwrap();
    // The Terminal took it.
    fixture
        .actor
        .agent_presence
        .revoke_management_input("recipient");
    sqlx::query("UPDATE roomMessages SET delivery='delivered' WHERE id=?")
        .bind(sent["messageId"].as_str().unwrap())
        .execute(fixture.actor.runtime_store.pool())
        .await
        .unwrap();
}

async fn asks(fixture: &mut Fixture, agent: &str, native: &str, prompt: &str) {
    let event = AgentHookEvent {
        terminal_session_id: "recipient".into(),
        workspace_id: "workspace".into(),
        tab_id: TAB.into(),
        agent_type: agent.into(),
        event_name: Some("UserPromptSubmit".into()),
        payload: json!({"hook_event_name":"UserPromptSubmit","session_id":native,"prompt":prompt}),
    };
    fixture.actor.handle_agent_hook_event(event).await;
}

fn all(name: &str) -> [String; 3] {
    [name; 3].map(str::to_owned)
}

#[tokio::test]
async fn the_name_changes_when_the_agent_begins_the_other_work() {
    for agent in ["claude", "codex"] {
        let native = native();
        let mut fixture = at_work(agent, &native).await;
        fixture
            .actor
            .name_tab(TAB, "recipient", "Fix CI", TitleOrigin::Derived)
            .await;
        send(&mut fixture, None, "Also look at Linux").await;
        send(
            &mut fixture,
            Some("Release notes"),
            "Now write the\nrelease notes",
        )
        .await;
        assert_eq!(
            names(&mut fixture).await,
            all("Fix CI"),
            "{agent} is still at the first"
        );
        if agent == "claude" {
            // It keeps what it did not read, and begins with it afterwards.
            hook(&mut fixture, agent, &native, "PostToolUse", "").await;
            assert_eq!(names(&mut fixture).await, all("Fix CI"));
        }
        asks(
            &mut fixture,
            agent,
            &native,
            "Now write the release notes\n\nC:/a.png",
        )
        .await;
        assert_eq!(names(&mut fixture).await, all("Release notes"), "{agent}");
        // A supplement changes nothing, and neither does the end.
        send(&mut fixture, None, "Keep them short").await;
        asks(&mut fixture, agent, &native, "Keep them short").await;
        hook(&mut fixture, agent, &native, "Stop", "Written").await;
        assert_eq!(names(&mut fixture).await, all("Release notes"), "{agent}");
        assert_eq!(tab(&fixture).await.payload["agentTitleSource"], "assigned");
    }
}

#[tokio::test]
async fn a_report_keeps_the_name_of_its_work() {
    let native = native();
    let mut fixture = at_work("codex", &native).await;
    hook(&mut fixture, "codex", &native, "Stop", "Fixed").await;
    send(&mut fixture, Some("Notes"), "Write the notes").await;
    // Read within the turn, of which only the end tells.
    asks(&mut fixture, "codex", &native, "").await;
    hook(&mut fixture, "codex", &native, "Stop", "Written").await;
    let page = page(&mut fixture).await;
    let reports: Vec<(&Value, &Value)> = page["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["event"] == "reported")
        .map(|message| (&message["text"], &message["workTitle"]))
        .collect();
    assert_eq!(
        reports,
        [
            (&json!("Fixed"), &json!("Fix CI")),
            (&json!("Written"), &Value::Null)
        ]
    );
    assert_eq!(names(&mut fixture).await, all("Notes"));
}

#[tokio::test]
async fn accepted_work_goes_on_under_the_name_it_was_given_or_what_was_asked() {
    for (title, name) in [
        (Some("Drag files"), "Drag files"),
        (None, "Open dragged files directly"),
    ] {
        let native = native();
        let mut fixture = at_work("claude", &native).await;
        hook(&mut fixture, "claude", &native, "Stop", "Fixed").await;
        let accept = json!({"assignmentId":WORK,"evidence":"Looks good"});
        call(&mut fixture, "acceptAssignment", accept)
            .await
            .unwrap();
        const ASKED: &str = "Open dragged files directly";
        send(&mut fixture, title, ASKED).await;
        asks(&mut fixture, "claude", &native, ASKED).await;
        assert_eq!(names(&mut fixture).await, all(name));
        let store = &fixture.actor.runtime_store;
        let accepted = store.bot_assignment(WORK).await.unwrap().unwrap();
        assert_eq!(accepted.title, "Fix CI", "what was accepted keeps its name");
    }
}

#[tokio::test]
async fn a_name_of_the_user_stays_until_the_user_gives_it_up() {
    let native = native();
    let mut fixture = at_work("claude", &native).await;
    let rename = |title: &str| json!({"id":TAB,"title":title});
    let actor = &mut fixture.actor;
    actor
        .handle_request(1, "tab.rename", &rename("Mine"))
        .await
        .unwrap();
    send(&mut fixture, Some("Notes"), "Write the notes").await;
    asks(&mut fixture, "claude", &native, "Write the notes").await;
    assert_eq!(
        names(&mut fixture).await,
        all("Mine"),
        "the chat shows the same"
    );
    assert!(is_manual(&tab(&fixture).await));
    let better = json!({"assignmentId":WORK,"title":"Release notes"});
    let told = tool(&mut fixture, "alera.rename_work", better)
        .await
        .unwrap();
    assert!(
        told["note"]
            .as_str()
            .unwrap()
            .contains("The user gave the tab a name"),
        "{told}"
    );
    assert_eq!(names(&mut fixture).await, all("Mine"));

    let back = json!({"id":TAB});
    let actor = &mut fixture.actor;
    let shown = actor
        .handle_request(1, "tab.useAutomaticTitle", &back)
        .await
        .unwrap();
    assert_eq!(shown["title"], "Release notes");
    assert!(shown["payload"].get("agentTitleStateV1").is_none());
    assert_eq!(names(&mut fixture).await, all("Release notes"));
    // Again it changes nothing.
    let revision = tab(&fixture).await.payload["agentTitleRevision"].clone();
    fixture.actor.use_automatic_title(TAB).await.unwrap();
    assert_eq!(tab(&fixture).await.payload["agentTitleRevision"], revision);
}

#[tokio::test]
async fn a_tab_that_never_had_another_name_follows_its_program_again() {
    let mut fixture = at_work("claude", &native()).await;
    let store = fixture.actor.runtime_store.clone();
    for table in ["botAssignments", "roomMessages"] {
        let gone = sqlx::AssertSqlSafe(format!("DELETE FROM {table}"));
        sqlx::query(gone).execute(store.pool()).await.unwrap();
    }
    store.rename_workspace_tab(TAB, "Mine").await.unwrap();
    let tab = fixture.actor.use_automatic_title(TAB).await.unwrap();
    assert_eq!(
        (&*tab.title, &tab.payload["manualTitle"]),
        ("Claude Code", &json!(false))
    );
    assert!(!is_manual(&tab));
    assert_eq!(terminal_session_id(&tab), "recipient");
}

#[tokio::test]
async fn the_lead_can_change_only_the_name() {
    let native = native();
    let mut fixture = at_work("claude", &native).await;
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    let mut typed = session.capture_test_input();
    let better = json!({"assignmentId":WORK,"title":"Build on Linux"});
    tool(&mut fixture, "alera.rename_work", better.clone())
        .await
        .unwrap();
    assert_eq!(names(&mut fixture).await, all("Build on Linux"));
    assert!(typed().is_none(), "its Agent is told nothing");
    let shown = page(&mut fixture).await;
    let mut messages = shown["messages"].as_array().unwrap().iter();
    assert!(messages.all(|message| message["workTitle"].is_null()));
    let gone = json!({"assignmentId":native,"title":"Build"});
    assert!(tool(&mut fixture, "alera.rename_work", gone).await.is_err());
}

#[tokio::test]
async fn a_given_name_ends_the_automatic_one() {
    let mut fixture = at_work("claude", &native()).await;
    let actor = &mut fixture.actor;
    actor
        .name_tab(TAB, "recipient", "From the task", TitleOrigin::Derived)
        .await;
    let derived = AgentTitleState::read(&tab(&fixture).await).unwrap();
    assert!(!derived.attempted, "AI Assist may still find a better one");
    fixture
        .actor
        .name_tab(TAB, "recipient", "Given", TitleOrigin::Given)
        .await;
    let given = AgentTitleState::read(&tab(&fixture).await).unwrap();
    assert!(given.attempted);
    assert_eq!(given.automatic.as_deref(), Some("Given"));
}

#[tokio::test]
async fn an_agent_without_status_is_named_when_it_gets_the_work() {
    let mut fixture = at_work("claude", &native()).await;
    let store = fixture.actor.runtime_store.clone();
    store
        .set_metadata("settings.agents.agentStatusHooks", r#"{"claude":false}"#)
        .await
        .unwrap();
    fixture
        .actor
        .await_title((TAB, "recipient"), None, "Do it", "Other work")
        .await;
    assert_eq!(names(&mut fixture).await, all("Other work"));
    assert!(store.pending_work_titles(TAB).await.unwrap().is_empty());
}

#[tokio::test]
async fn work_of_a_bot_gets_the_name_with_the_answer_to_its_message() {
    let fixture = at_work("claude", &native()).await;
    let store = fixture.actor.runtime_store.clone();
    let new = NewBotAssignment {
        id: "of-a-bot".into(),
        title: Some("Look at CI".into()),
        ..template(&fixture)
    };
    store.create_bot_assignment(new, Utc::now()).await.unwrap();
    let work = TitledWork::OfBot("of-a-bot");
    let now = Utc::now();
    store
        .await_work_title(work, None, "Then the docs", "Docs", now)
        .await
        .unwrap();
    fixture.actor.look_at_titles_of_bots().await.unwrap();
    let title = || async {
        store
            .bot_assignment("of-a-bot")
            .await
            .unwrap()
            .unwrap()
            .title
    };
    assert_eq!(title().await, "Look at CI", "nobody knows that it was read");
    let ask = alera_core::runtime::NewRoomMessage {
        id: native(),
        text: "Then the docs".into(),
        ..Default::default()
    };
    let ask = store.post_room_message(ask, now).await.unwrap();
    store
        .await_work_title(work, Some(&ask.id), "Then the docs", "Docs", now)
        .await
        .unwrap();
    sqlx::query("UPDATE roomMessages SET delivery='answered' WHERE id=?")
        .bind(&ask.id)
        .execute(store.pool())
        .await
        .unwrap();
    fixture.actor.look_at_titles_of_bots().await.unwrap();
    assert_eq!(title().await, "Docs");
}

fn template(fixture: &Fixture) -> NewBotAssignment {
    NewBotAssignment {
        id: String::new(),
        bot_id: fixture.bot.clone(),
        chat_id: fixture.chat.clone(),
        title: None,
        task: "Look at CI".into(),
        project_id: "project".into(),
        workspace_id: "elsewhere".into(),
        workspace_instance_id: "elsewhere".into(),
        workspace_name: "Elsewhere".into(),
        profile_id: "bot".into(),
        profile_name: "Bot".into(),
        agent_type: "claude".into(),
    }
}
