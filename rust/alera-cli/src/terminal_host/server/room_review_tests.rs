use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::working;

use super::super::room_delivery_tests::{add_phone, let_phone};
use super::super::room_delivery_tests::{call, page, post, room};
use crate::terminal_host::host_error::HostResult;
use alera_core::git::work_snapshot;
use alera_core::runtime::{ManagementMobileAccess, WorkBaseline};
use chrono::Utc;
use git2::{Repository, RepositoryInitOptions, Signature};
use serde_json::{json, Value};

/// A worktree on `work`, which left `trunk` one commit ago.
async fn in_repository() -> (Fixture, tempfile::TempDir) {
    let mut fixture = working("codex").await;
    let folder = tempfile::tempdir().unwrap();
    let mut options = RepositoryInitOptions::new();
    options.initial_head("trunk");
    let repo = Repository::init_opts(folder.path(), &options).unwrap();
    let who = Signature::now("A", "a@example.com").unwrap();
    let tree = repo
        .find_tree(repo.index().unwrap().write_tree().unwrap())
        .unwrap();
    let first = repo
        .commit(Some("HEAD"), &who, &who, "one", &tree, &[])
        .unwrap();
    let first = repo.find_commit(first).unwrap();
    repo.branch("work", &first, false).unwrap();
    repo.set_head("refs/heads/work").unwrap();
    repo.commit(Some("HEAD"), &who, &who, "two", &tree, &[&first])
        .unwrap();
    move_to(&fixture, folder.path().to_str().unwrap()).await;
    fixture.actor.rooms.enabled = true;
    (fixture, folder)
}

async fn move_to(fixture: &Fixture, path: &str) {
    let store = &fixture.actor.runtime_store;
    let mut workspace = store.find_workspace("workspace").await.unwrap().unwrap();
    workspace.path = path.to_owned();
    workspace.source_branch = Some("trunk".into());
    store.upsert_workspace(workspace).await.unwrap();
}

async fn look(fixture: &Fixture, client: u64, method: &str, payload: Value) -> HostResult<Value> {
    fixture
        .actor
        .room_review(client, method, &payload)
        .await?
        .await
}

const DESKTOP: &str = "managementAgent.roomReview";
const PHONE: &str = "mobile.management.roomReview";

#[tokio::test]
async fn a_worktree_says_where_its_branch_began() {
    let (fixture, _folder) = in_repository().await;
    let seen = look(&fixture, 1, DESKTOP, json!({"workspaceId":"workspace"}));
    let seen = seen.await.unwrap();
    assert_eq!(
        (&seen["state"], &seen["branch"], &seen["base"]["name"]),
        (&json!("ready"), &json!("work"), &json!("trunk"))
    );
    assert_ne!(seen["base"]["mergeBase"], seen["head"]);
    assert!(seen["projectName"].is_string() && seen["workspaceName"].is_string());
    assert_eq!(seen["work"], Value::Null);
}

#[tokio::test]
async fn what_cannot_be_looked_at_is_named() {
    let (fixture, folder) = in_repository().await;
    let state =
        async |payload: Value| look(&fixture, 1, DESKTOP, payload).await.unwrap()["state"].clone();
    assert_eq!(state(json!({"workspaceId":"nowhere"})).await, "gone");
    let other = json!({"workspaceId":"workspace","workspaceInstanceId":"another"});
    assert_eq!(state(other).await, "gone");
    let plain = tempfile::tempdir().unwrap();
    move_to(&fixture, plain.path().to_str().unwrap()).await;
    assert_eq!(state(json!({"workspaceId":"workspace"})).await, "noGit");
    move_to(&fixture, folder.path().join("removed").to_str().unwrap()).await;
    assert_eq!(state(json!({"workspaceId":"workspace"})).await, "gone");
}

#[tokio::test]
async fn open_work_is_compared_with_its_start() {
    let (fixture, folder) = in_repository().await;
    let snapshot = work_snapshot(folder.path().to_str().unwrap());
    let baseline = WorkBaseline {
        snapshot: snapshot.unwrap().unwrap(),
        shared: false,
    };
    let store = fixture.actor.runtime_store.clone();
    let start = store.set_work_baseline("assignment", "workspace", &baseline, Utc::now());
    start.await.unwrap();
    std::fs::write(folder.path().join("new.txt"), "a\nb\n").unwrap();
    let ask = json!({"workspaceId":"workspace","assignmentId":"assignment"});
    let seen = look(&fixture, 1, DESKTOP, ask).await.unwrap();
    let file = &seen["work"]["files"][0];
    assert_eq!(
        (&file["path"], &file["added"]),
        (&json!("new.txt"), &json!(2))
    );
    assert!(file["diff"].as_str().unwrap().contains("+a"));
    let unknown = json!({"workspaceId":"workspace","assignmentId":"other"});
    let seen = look(&fixture, 1, DESKTOP, unknown).await.unwrap();
    assert_eq!(seen["work"], Value::Null);
}

#[tokio::test]
async fn a_phone_reads_no_path_and_needs_access_to_the_chats() {
    let (mut fixture, folder) = in_repository().await;
    add_phone(&mut fixture).await;
    let ask = json!({"workspaceId":"workspace"});
    let_phone(&fixture, ManagementMobileAccess::Disabled).await;
    assert!(look(&fixture, 3, PHONE, ask.clone()).await.is_err());
    let_phone(&fixture, ManagementMobileAccess::ReadOnly).await;
    let seen = look(&fixture, 3, PHONE, ask).await.unwrap();
    assert_eq!(seen["state"], "ready");
    let folder = folder.path().file_name().unwrap().to_str().unwrap();
    assert!(!seen.to_string().contains(folder));
    let more = json!({"workspaceId":"workspace","path":"C:/"});
    assert!(look(&fixture, 3, PHONE, more).await.is_err());
}

#[tokio::test]
async fn a_shown_worktree_answers_the_message_that_asked_for_it() {
    let mut fixture = room().await;
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    let ask = post(&mut fixture, "Show me the diff", bot).await.unwrap();
    let wanted = json!({"workspaceId":"workspace"});
    let shown = tool(&mut fixture, "alera.show_changes", wanted)
        .await
        .unwrap();
    let page = page(&mut fixture).await;
    let message = page["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(message["replyTo"], ask["id"]);
    assert_eq!(message["id"], shown["messageId"]);
    assert_eq!(message["showsWorktree"]["workspaceId"], "workspace");
    assert_eq!(message["showsWorktree"]["projectId"], "project");
    assert!(message["text"].as_str().unwrap().contains(" › "));
    let nowhere = json!({"workspaceId":"nowhere"});
    assert!(tool(&mut fixture, "alera.show_changes", nowhere)
        .await
        .is_err());
    let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert!(rooms["room"]["features"].to_string().contains("\"review\""));
}
