use super::bot_worker_tracking_tests::working;
use super::room_delivery_tests::{call, post, room};
use alera_core::runtime::{
    BotAssignmentAccepter, BotAssignmentEvent, NewBotAssignment, NewRoomMessage, Project, ProjectKind, USER_ASSIGNMENTS,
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
    assert!(first["reportedAt"].is_string() && first["updatedAt"].is_string());
    assert!(first["approval"].is_null() && first["endedAt"].is_string());
    let other = json!({"projectId":"other"});
    let board = call(&mut fixture, "roomBoard", other).await.unwrap();
    assert!(ids(&board).is_empty());
}
