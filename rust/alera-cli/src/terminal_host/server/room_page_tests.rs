use super::super::bot_worker_tracking_tests::working;
use super::super::room_delivery_tests::{add_phone, call, from_phone, let_phone, post, room};
use alera_core::runtime::{
    BotAssignmentAccepter, BotAssignmentEvent, ManagementMobileAccess, NewBotAssignment, NewRoomMessage, Project, ProjectKind, USER_ASSIGNMENTS,
};
use chrono::Utc;
use serde_json::{json, Value};

#[tokio::test]
async fn a_message_shows_what_it_answers_on_this_page_and_on_another() {
    let mut fixture = room().await;
    let first = post(&mut fixture, "First", json!({"note":true})).await.unwrap();
    let second = json!({"note":true,"replyTo":first["id"]});
    let second = post(&mut fixture, "Second", second).await.unwrap();
    let third = json!({"note":true,"replyTo":second["id"]});
    post(&mut fixture, "Third", third).await.unwrap();
    for (limit, quotes) in [(60, vec!["", "First", "Second"]), (2, vec!["First", "Second"])] {
        let page = call(&mut fixture, "roomMessages", json!({"limit":limit})).await.unwrap();
        let shown: Vec<&str> = page["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|message| message["quote"]["text"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(shown, quotes);
    }
}

/// `cargo test -p alera-cli -- --ignored --nocapture asking_for_the_rooms`
#[tokio::test]
#[ignore = "measures time"]
async fn asking_for_the_rooms_is_fast() {
    let mut fixture = room().await;
    let store = fixture.actor.runtime_store.clone();
    let model = store.find_workspace("workspace").await.unwrap().unwrap();
    for project in 0..16 {
        let id = format!("project-{project}");
        store
            .upsert_project(Project {
                id: id.clone(),
                name: id.clone(),
                repo_path: format!("C:/projects/{project}"),
                created_at: model.created_at,
                updated_at: model.updated_at,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        for tree in 0..7 {
            let mut workspace = model.clone();
            workspace.id = format!("{id}-{tree}");
            workspace.instance_id = workspace.id.clone();
            workspace.project_id = id.clone();
            workspace.path = format!("C:/trees/{id}/{tree}");
            store.upsert_workspace(workspace).await.unwrap();
        }
    }
    let mut times = Vec::new();
    for _ in 0..50 {
        let begin = std::time::Instant::now();
        call(&mut fixture, "rooms", json!({})).await.unwrap();
        times.push(begin.elapsed());
    }
    times.sort();
    println!("rooms: median {:?}, most {:?}", times[25], times[49]);
}

#[tokio::test]
async fn the_board_shows_all_work_with_the_newest_change_first() {
    let mut fixture = working("codex").await;
    let store = fixture.actor.runtime_store.clone();
    let old = store.bot_assignment("assignment").await.unwrap().unwrap();
    let mut second = NewBotAssignment {
        id: "second".into(),
        bot_id: old.bot_id.clone(),
        chat_id: old.chat_id.clone(),
        title: Some("Docs".into()),
        task: "Write docs".into(),
        project_id: old.project_id.clone(),
        workspace_id: old.workspace_id.clone(),
        workspace_instance_id: old.workspace_instance_id.clone(),
        workspace_name: old.workspace_name.clone(),
        profile_id: old.profile_id.clone(),
        profile_name: old.profile_name.clone(),
        agent_type: old.agent_type.clone(),
    };
    second.bot_id = USER_ASSIGNMENTS.into();
    let mut later = Utc::now();
    let mut next = || {
        later += chrono::Duration::seconds(5);
        later
    };
    let reported = BotAssignmentEvent::Reported {
        report: Some("x".repeat(400)),
    };
    store
        .advance_bot_assignment("assignment", reported, next())
        .await
        .unwrap();
    let asked = NewRoomMessage {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: Some(old.project_id),
        text: "Write docs".into(),
        ..Default::default()
    };
    store
        .create_user_assignment(second, asked, next())
        .await
        .unwrap();
    let ids = |board: &Value| -> Vec<String> {
        let items = board["assignments"].as_array().unwrap().iter();
        items.map(|item| item["id"].as_str().unwrap().to_owned()).collect()
    };
    let board = call(&mut fixture, "roomBoard", json!({})).await.unwrap();
    assert_eq!(ids(&board), ["second", "assignment"]);
    assert_eq!(board["assignments"][0]["report"], Value::Null);

    let accepted = BotAssignmentEvent::Accepted {
        by: BotAssignmentAccepter::User,
        evidence: "Read it".into(),
    };
    store
        .advance_bot_assignment("assignment", accepted, next())
        .await
        .unwrap();
    let project = json!({"projectId":"project"});
    let board = call(&mut fixture, "roomBoard", project).await.unwrap();
    assert_eq!(ids(&board), ["assignment", "second"]);
    let first = &board["assignments"][0];
    assert_eq!(first["report"].as_str().unwrap().len(), 300);
    assert_eq!(first["state"], "accepted");
    assert_eq!(
        (&first["acceptedBy"], &first["acceptedEvidence"]),
        (&json!("user"), &json!("Read it"))
    );
    assert!(first["reportedAt"].is_string() && first["updatedAt"].is_string());
    assert!(first["approval"].is_null() && first["endedAt"].is_string());
    let other = json!({"projectId":"other"});
    let board = call(&mut fixture, "roomBoard", other).await.unwrap();
    assert!(ids(&board).is_empty());
}

/// Prints how much is sent, for comparing with the whole answers.
#[tokio::test]
async fn an_app_that_goes_on_reads_only_what_changed() {
    let mut fixture = room().await;
    add_phone(&mut fixture).await;
    let_phone(&fixture, ManagementMobileAccess::Control).await;
    let words = "It moves the check of the token before the request. ".repeat(8);
    for n in 0..70 {
        let note = json!({"messageId":uuid::Uuid::new_v4().to_string(),"projectId":"project",
            "text":format!("{n} {words}"),"note":true});
        call(&mut fixture, "postRoomMessage", note).await.unwrap();
    }
    let size = |value: &Value| value.to_string().len();
    for phone in [false, true] {
        let mut ask = async |method: &str, have: Option<&str>| {
            let payload = have.map_or(json!({}), |have| json!({"have":have}));
            match phone {
                false => call(&mut fixture, method, payload).await.unwrap(),
                true => from_phone(&mut fixture, method, payload).await.unwrap(),
            }
        };
        for method in ["rooms", "roomMessages"] {
            let whole = ask(method, None).await;
            assert!(whole.get("version").is_none());
            let first = ask(method, Some("")).await;
            let version = first["version"].as_str().unwrap().to_owned();
            let same = ask(method, Some(&version)).await;
            assert_eq!(same, json!({"version":version,"base":version}), "{method}");
            println!("{method} phone={phone}: {} whole, {} unchanged", size(&whole), size(&same));
        }
    }
    let have = call(&mut fixture, "roomMessages", json!({"have":""})).await.unwrap();
    let whole = size(&have);
    let have = have["version"].clone();
    let note = json!({"messageId":uuid::Uuid::new_v4().to_string(),"projectId":"project",
        "text":format!("new {words}"),"note":true});
    call(&mut fixture, "postRoomMessage", note).await.unwrap();
    let next = call(&mut fixture, "roomMessages", json!({"have":have})).await.unwrap();
    let messages = &next["change"]["keys"]["messages"];
    assert_eq!(messages["items"].as_array().unwrap().len(), 1);
    assert_eq!(messages["order"].as_array().unwrap().len(), 60);
    println!("one new message: {whole} whole, {} changed", size(&next));
    // Only reading the chat knows about versions.
    let refused = call(&mut fixture, "roomBoard", json!({"have":""})).await;
    assert!(refused.is_err());
}

#[tokio::test]
async fn running_activity_uses_waiting_deadline_without_masking_done_or_missing_status() {
    use super::super::bot_worker_dispatch_tests::Fixture;
    use super::super::bot_worker_tracking::ASK_AFTER;
    use crate::terminal_host::orchestration::agent_presence::{AgentPresence, AgentPresenceState};

    let mut fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    let now = Utc::now();
    let expired =
        now - chrono::Duration::from_std(ASK_AFTER).unwrap() - chrono::Duration::seconds(1);
    async fn activity(fixture: &mut Fixture) -> Value {
        let rooms = call(fixture, "rooms", json!({})).await.unwrap();
        rooms["room"]["workers"][0]["activity"].clone()
    }
    let set_done = |fixture: &mut Fixture| {
        fixture.actor.agent_presence.update_full(
            "recipient",
            AgentPresence {
                agent_type: "claude".into(),
                state: AgentPresenceState::Done,
                state_started_at: now,
                updated_at: now,
                prompt: String::new(),
                tool_name: None,
                tool_input: None,
                last_assistant_message: None,
                interrupted: None,
                context: Default::default(),
                conversation_id: None,
            },
        );
    };

    // Within the waiting deadline: both missing status and Done show working.
    store
        .set_bot_assignment_waiting("assignment", Some(now))
        .await
        .unwrap();
    assert_eq!(activity(&mut fixture).await["state"], "working");
    set_done(&mut fixture);
    assert_eq!(activity(&mut fixture).await["state"], "working");

    // Once the deadline expires: Done shows done, and missing status stays null.
    store
        .set_bot_assignment_waiting("assignment", Some(expired))
        .await
        .unwrap();
    assert_eq!(activity(&mut fixture).await["state"], "done");
    fixture.actor.agent_presence.remove("recipient");
    assert_eq!(activity(&mut fixture).await, Value::Null);

    // Background work keeps showing working when Done, independent of waitingSince.
    set_done(&mut fixture);
    let until = (now + chrono::Duration::minutes(2)).to_rfc3339();
    sqlx::query("UPDATE botAssignments SET waitingSince=NULL,backgroundUntil=? WHERE id='assignment'")
        .bind(until)
        .execute(store.pool())
        .await
        .unwrap();
    assert_eq!(activity(&mut fixture).await["state"], "working");
}
