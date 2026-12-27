use super::room_delivery_tests::{call, post, room};
use alera_core::runtime::{Project, ProjectKind};
use serde_json::json;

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
