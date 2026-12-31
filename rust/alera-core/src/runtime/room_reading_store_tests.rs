use super::super::bot_assignment_store_tests::{id, start};
use super::super::*;
use chrono::Duration;

/// Many projects with worktrees, some archived, and messages in some of them.
async fn full_store() -> (tempfile::TempDir, RuntimeStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    for n in 0..17_u32 {
        let project = Project {
            id: format!("project-{n:02}"),
            // Some names and times are the same, so only the stored order tells.
            name: format!("{} {}", if n % 2 == 0 { "app" } else { "App" }, n / 4),
            repo_path: format!("C:/projects/{n}"),
            created_at: start(),
            updated_at: start() + Duration::minutes(i64::from(n / 3)),
            kind: ProjectKind::GitRepository,
        };
        store.upsert_project(project).await.unwrap();
        for w in 0..7_u32 {
            let workspace = Workspace {
                id: format!("workspace-{:02}-{n:02}", 9 - w),
                instance_id: format!("instance-{n}-{w}"),
                host_id: "local".into(),
                project_id: format!("project-{n:02}"),
                name: format!("Tree {}", w % 3),
                branch: None,
                path: format!("C:/trees/{n}/{w}"),
                created_at: start() + Duration::minutes(i64::from(w / 2)),
                updated_at: start(),
                kind: if w == 3 { WorkspaceKind::Main } else { WorkspaceKind::Linked },
                status: if w == 5 { WorkspaceStatus::Removed } else { WorkspaceStatus::Active },
                source_branch: None,
                reuses_existing_branch: false,
                is_pinned: false,
                tag_ids: vec![],
                tag_names: vec![],
                section_id: None,
                parent_workspace_id: None,
                child_count: 0,
                archived_at: (w == 6).then(start),
            };
            store.upsert_workspace(workspace).await.unwrap();
        }
    }
    for n in 0..200_u32 {
        let place = n % 18;
        let project = (place < 15).then(|| format!("project-{place:02}"));
        if n % 3 == 0 {
            let mine = NewRoomMessage {
                id: id(5000 + n),
                project_id: project,
                workspace_id: None,
                text: format!("Message {n}"),
                reply_to: None,
                target: None,
                ..Default::default()
            };
            store.post_room_message(mine, start()).await.unwrap();
        } else {
            sqlx::query("INSERT INTO roomMessages(id,projectId,author,authorName,text,createdAt) VALUES(?,?,'bot','Scout','Hello','2026-12-25T00:00:00Z')")
                .bind(id(5000 + n)).bind(project).execute(store.pool()).await.unwrap();
        }
    }
    store.mark_room_read(None, 40).await.unwrap();
    store.mark_room_read(Some("project-02"), 10).await.unwrap();
    store.mark_room_read(Some("project-03"), 150).await.unwrap();
    store.set_room_lead(Some("lead")).await.unwrap();
    (dir, store)
}

/// How the list was read before, one query after the other.
async fn summaries_one_by_one(store: &RuntimeStore) -> Vec<serde_json::Value> {
    let state = store.room_state().await.unwrap();
    let mut found = Vec::new();
    for project in store.list_projects().await.unwrap() {
        let read: Option<i64> =
            sqlx::query_scalar("SELECT readSequence FROM rooms WHERE projectId=?")
                .bind(&project.id)
                .fetch_optional(store.pool())
                .await
                .unwrap();
        let read = read.unwrap_or(0).max(state.read_sequence);
        let unread: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM roomMessages WHERE projectId=? AND sequence>? AND author<>'user'")
            .bind(&project.id).bind(read).fetch_one(store.pool()).await.unwrap();
        let page = RoomPage {
            project: Some(&project.id),
            limit: 1,
            ..Default::default()
        };
        found.push(serde_json::json!(RoomSummary {
            last_message: store.room_messages(page).await.unwrap().pop(),
            project_id: project.id,
            name: project.name,
            lead_bot_id: state.lead_bot_id.clone(),
            unread,
            read_sequence: read,
        }));
    }
    found
}

async fn worktrees_one_by_one(store: &RuntimeStore, only: Option<&str>) -> Vec<RoomWorktree> {
    let mut found = Vec::new();
    for project in store.list_projects().await.unwrap() {
        if only.is_some_and(|only| only != project.id) {
            continue;
        }
        let all = store.list_workspaces(&project.id).await.unwrap();
        found.extend(all.into_iter().filter(|item| item.archived_at.is_none()).map(|item| {
            RoomWorktree {
                id: item.id,
                name: item.name,
                project_id: project.id.clone(),
            }
        }));
    }
    found
}

#[tokio::test]
async fn lists_read_at_once_are_the_same_as_before() {
    let (_dir, store) = full_store().await;
    let summaries = store.room_summaries().await.unwrap();
    let shown: Vec<_> = summaries.iter().map(|item| serde_json::json!(item)).collect();
    assert_eq!(shown, summaries_one_by_one(&store).await);
    assert!(summaries.iter().any(|item| item.last_message.is_none()));
    assert!(summaries.iter().any(|item| item.unread > 0));
    for only in [None, Some("project-04"), Some("gone")] {
        let found = store.room_worktrees(only).await.unwrap();
        assert_eq!(found, worktrees_one_by_one(&store, only).await);
        assert_eq!(found.len(), [17 * 5, 5, 0][usize::from(only.is_some()) + usize::from(only == Some("gone"))]);
    }
}

#[tokio::test]
async fn rows_are_found_by_their_names() {
    let (_dir, store) = full_store().await;
    let ids = [id(5000), id(5001), "gone".into()];
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let found = store.room_messages_named(&ids).await.unwrap();
    assert_eq!(found.len(), 2);
    for id in &ids {
        assert_eq!(found.get(*id).cloned(), store.room_message(id).await.unwrap());
    }
    assert!(store.room_messages_named(&[]).await.unwrap().is_empty());
    assert!(store.bot_assignments_named(&ids).await.unwrap().is_empty());
    assert!(store.room_questions_of(&ids).await.unwrap().is_empty());
}

/// `cargo test -p alera-core --lib -- --ignored --nocapture reading_the_lists`
#[tokio::test]
#[ignore = "measures time"]
async fn reading_the_lists_is_fast() {
    let (_dir, store) = full_store().await;
    let mut times = [Vec::new(), Vec::new()];
    for _ in 0..50 {
        let begin = std::time::Instant::now();
        summaries_one_by_one(&store).await;
        worktrees_one_by_one(&store, None).await;
        times[0].push(begin.elapsed());
        let begin = std::time::Instant::now();
        store.room_summaries().await.unwrap();
        store.room_worktrees(None).await.unwrap();
        times[1].push(begin.elapsed());
    }
    for (name, times) in ["one by one", "at once"].iter().zip(&mut times) {
        times.sort();
        println!("{name}: median {:?}, most {:?}", times[25], times[49]);
    }
}

/// The report the Host names is the one the apps judge by.
#[tokio::test]
async fn the_last_report_is_the_one_the_shared_cases_name() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let cases = include_str!("../../../../test/fixtures/room_message_state/newest.json");
    let cases: Vec<serde_json::Value> = serde_json::from_str(cases).unwrap();
    for (at, case) in cases.iter().enumerate() {
        // A list that leaves a report out is none the Host reads from.
        if case["needsHost"] == true {
            continue;
        }
        let named = |id: &serde_json::Value| format!("{at}-{}", id.as_str().unwrap());
        for message in case["messages"].as_array().unwrap() {
            let worker = message.get("assignmentId").map(named);
            sqlx::query("INSERT INTO roomMessages(id,author,authorName,text,createdAt,event,assignmentId) VALUES(?,'bot','Scout','Hello','2026-12-31T00:00:00Z',?,?)")
                .bind(named(&message["id"]))
                .bind(message["event"].as_str())
                .bind(worker)
                .execute(store.pool())
                .await
                .unwrap();
        }
        let workers = case["workers"].as_array().unwrap();
        let ids: Vec<String> = workers.iter().map(|worker| named(&worker["id"])).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let found = store.latest_room_reports(&ids).await.unwrap();
        for (worker, id) in workers.iter().zip(ids) {
            let expected = named(&worker["reportMessageId"]);
            assert_eq!(found.get(id), Some(&expected), "{}", case["name"]);
        }
    }
}
