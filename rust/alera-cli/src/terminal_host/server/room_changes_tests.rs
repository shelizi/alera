use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::room_delivery_tests::{call, page};
use super::super::ServerCommand;
use alera_core::runtime::{BotAssignment, WorkBaseline};
use serde_json::{json, Value};

const NATIVE: &str = "7d0ba6a5-3b85-4f0e-8a51-3f2f6c1f9f10";

/// A worker whose worktree is a real repository without a commit.
async fn in_repository() -> (Fixture, tempfile::TempDir) {
    let mut fixture = working("codex").await;
    let folder = tempfile::tempdir().unwrap();
    git2::Repository::init(folder.path()).unwrap();
    let store = fixture.actor.runtime_store.clone();
    let mut workspace = store.find_workspace("workspace").await.unwrap().unwrap();
    workspace.path = folder.path().to_str().unwrap().to_owned();
    store.upsert_workspace(workspace).await.unwrap();
    fixture.actor.rooms.enabled = true;
    (fixture, folder)
}

async fn item(fixture: &Fixture) -> BotAssignment {
    let store = &fixture.actor.runtime_store;
    store.bot_assignment("assignment").await.unwrap().unwrap()
}

async fn begun(fixture: &Fixture) -> WorkBaseline {
    for _ in 0..200 {
        let store = &fixture.actor.runtime_store;
        if let Some(known) = store.work_baseline("assignment").await.unwrap() {
            return known;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("nothing was remembered");
}

/// Ends the turn and waits until the changes were looked for.
async fn report(fixture: &mut Fixture, text: &str) -> Value {
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    fixture.actor.inbox = inbox;
    hook(fixture, "codex", NATIVE, "Stop", text).await;
    let found = async {
        loop {
            if let Some(ServerCommand::RoomChangesFound(project)) = commands.recv().await {
                break project;
            }
        }
    };
    let wait = std::time::Duration::from_secs(10);
    assert_eq!(tokio::time::timeout(wait, found).await.unwrap(), "project");
    let page = page(fixture).await;
    page["messages"].as_array().unwrap().last().unwrap().clone()
}

#[tokio::test]
async fn a_report_shows_what_its_work_changed_and_nothing_older() {
    let (mut fixture, folder) = in_repository().await;
    let write = |name: &str, text: &str| std::fs::write(folder.path().join(name), text).unwrap();
    write("mine.txt", "from the user\n");
    let work = item(&fixture).await;
    fixture.actor.remember_work_start(&work).await;
    assert!(!begun(&fixture).await.shared);
    write("one.txt", "a\nb\n");
    let first = report(&mut fixture, "Done").await;
    assert_eq!(
        first["changes"],
        json!({"files":[{"path":"one.txt","added":2,"removed":0}],"more":0,"shared":false})
    );

    let ask = |path: &str| json!({"messageId":first["id"],"path":path});
    let shown = call(&mut fixture, "roomChangeDiff", ask("one.txt"))
        .await
        .unwrap();
    assert!(shown["diff"].as_str().unwrap().contains("+b"));
    assert_eq!(shown["truncated"], false);
    for other in ["mine.txt", "../one.txt", ""] {
        assert!(call(&mut fixture, "roomChangeDiff", ask(other))
            .await
            .is_err());
    }

    // The next instruction counts from its own start.
    hook(&mut fixture, "codex", NATIVE, "UserPromptSubmit", "").await;
    begun(&fixture).await;
    // Another Agent begins in the same worktree.
    fixture.actor.note_shared_changes("someone-else").await;
    assert!(!begun(&fixture).await.shared);
    let store = fixture.actor.runtime_store.clone();
    store
        .share_work_baselines("workspace", "recipient")
        .await
        .unwrap();
    assert!(!begun(&fixture).await.shared);
    store
        .share_work_baselines("workspace", "someone-else")
        .await
        .unwrap();
    write("one.txt", "a\nc\n");
    write("two.txt", "x\n");
    let second = report(&mut fixture, "Done again").await;
    let names: Vec<_> = second["changes"]["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["one.txt", "two.txt"]);
    assert_eq!(second["changes"]["shared"], true);
    // What was stored with the first report stays.
    let again = call(&mut fixture, "roomChangeDiff", ask("one.txt"))
        .await
        .unwrap();
    assert_eq!(again, shown);
}

#[tokio::test]
async fn a_folder_without_git_reports_as_before() {
    let mut fixture = working("codex").await;
    let work = item(&fixture).await;
    fixture.actor.remember_work_start(&work).await;
    hook(&mut fixture, "codex", NATIVE, "Stop", "Done").await;
    let page = page(&mut fixture).await;
    let report = page["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(report["event"], "reported");
    assert!(report.get("changes").is_none());
}
