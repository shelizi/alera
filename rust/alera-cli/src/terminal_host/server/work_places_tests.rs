use super::*;
use serde_json::json;

pub(in super::super) fn tree(path: &str, project: &str, main: bool) -> Worktree {
    let name = path.rsplit('/').next().unwrap().to_owned();
    Worktree {
        path: path.into(),
        spelled: spelled(path),
        workspace_id: Some(name.clone()),
        name,
        branch: None,
        project_id: project.into(),
        project: project.to_uppercase(),
        main,
    }
}

fn event(payload: Value) -> AgentHookEvent {
    AgentHookEvent {
        terminal_session_id: "session".into(),
        tab_id: "tab".into(),
        workspace_id: "workspace".into(),
        agent_type: "claude".into(),
        event_name: None,
        payload,
    }
}

#[test]
fn a_folder_is_named_as_a_whole_and_in_every_spelling() {
    let folder = spelled("C:/work/app");
    for (text, expected) in [
        ("in C:/work/app", true),
        ("C:/work/app/lib/a.dart", true),
        ("C:/work/app-two/lib/a.dart", false),
        ("C:/work/apple", false),
    ] {
        assert_eq!(names_folder(&spelled(text), &folder), expected, "{text}");
    }
    if cfg!(windows) {
        for text in [
            r"c:\\work\\app\\lib",
            r"C:\Work\App",
            "cd /c/work/app && ls",
        ] {
            assert!(names_folder(&spelled(text), &folder), "{text}");
        }
    }
}

#[test]
fn the_worktree_whose_files_change_wins_over_the_one_that_is_read() {
    let all = [
        tree("C:/work/app", "app", true),
        tree("C:/work/app/trees/one", "app", false),
        tree("C:/work/two", "app", false),
    ];
    let mut places = WorkPlaces::default();
    let mut touch = |payload: Value| {
        let (at, weight) = touches(&event(payload), &all);
        places
            .touched("work", &at, weight)
            .map(|path| path.to_string_lossy().into_owned())
    };
    let inside =
        touch(json!({"tool_name":"Bash","cwd":"C:/work/app","tool_input":{"command":"ls"}}));
    assert_eq!(inside.as_deref(), Some("C:/work/app"));
    // It lies in the other one, which is not meant.
    let edit = json!({"tool_name":"Edit","cwd":"C:/work/app",
        "tool_input":{"file_path":"C:/work/app/trees/one/a.dart","new_string":"C:/work/two/x"}});
    assert_eq!(touch(edit).as_deref(), Some("C:/work/app/trees/one"));
    for _ in 0..2 {
        let read = json!({"tool_name":"Bash","tool_input":{"command":"cat C:/work/app/a.dart"}});
        assert_eq!(touch(read), None);
    }
    // Without a tool nothing is known.
    assert_eq!(touch(json!({"cwd":"C:/work/two"})), None);
    let moved = json!({"toolName":"apply_patch","toolInput":"*** C:/work/two/a.dart"});
    assert_eq!(touch(moved).as_deref(), Some("C:/work/two"));
}

#[tokio::test]
async fn a_worker_is_seen_in_a_worktree_that_only_git_knows() {
    let mut fixture = super::super::bot_worker_tracking_tests::working("claude").await;
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main");
    let repo = git2::Repository::init(&main).unwrap();
    let who = git2::Signature::now("A", "a@example.com").unwrap();
    let tree = repo
        .find_tree(repo.index().unwrap().write_tree().unwrap())
        .unwrap();
    repo.commit(Some("HEAD"), &who, &who, "one", &tree, &[])
        .unwrap();
    repo.worktree("other", &dir.path().join("other"), None)
        .unwrap();
    let store = fixture.actor.runtime_store.clone();
    let mut workspace = store.find_workspace("workspace").await.unwrap().unwrap();
    workspace.path = main.to_string_lossy().into_owned();
    workspace.kind = WorkspaceKind::Main;
    store.upsert_workspace(workspace).await.unwrap();
    let file = dunce::canonicalize(dir.path())
        .unwrap()
        .join("other")
        .join("a.rs");
    let edit = AgentHookEvent {
        terminal_session_id: "recipient".into(),
        ..event(json!({"tool_name":"Edit","tool_input":{"file_path":file}}))
    };
    // The first event only makes the Host ask Git.
    for _ in 0..2 {
        fixture.actor.follow_work_place(&edit).await;
        fixture.actor.rooms.files.settle().await;
    }
    let work = fixture
        .actor
        .bot_worker("recipient")
        .await
        .unwrap()
        .unwrap();
    let place = store
        .work_places(&[&work.id])
        .await
        .unwrap()
        .remove(&work.id);
    assert_eq!(
        place.map(PathBuf::from),
        Some(file.parent().unwrap().to_owned())
    );
}
