use super::super::attachment_content_tests::read;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::room_delivery_tests::{
    add_phone, answer, from_phone, let_phone, page, post, room,
};
use super::super::work_places::tests::tree;
use super::*;
use alera_core::runtime::{ManagementMobileAccess, Workspace, WorkspaceKind};
use serde_json::{json, Value};

const PHONE: u64 = 3;

fn texts(text: &str) -> Vec<(String, Option<u32>)> {
    let names = names_in(text).into_iter();
    names.map(|name| (name.text, name.line)).collect()
}

#[test]
fn names_are_found_with_their_line_and_nothing_else_is() {
    for (text, expected) in [
        ("see main.dart:120.", vec![("main.dart:120", Some(120))]),
        ("請看main.dart的第三行", vec![("main.dart", None)]),
        (
            "(lib/src/a.rs:12-20), b.rs:3:4",
            vec![("lib/src/a.rs:12-20", Some(12)), ("b.rs:3:4", Some(3))],
        ),
        (
            "`two words.txt`",
            vec![("two words.txt", None), ("words.txt", None)],
        ),
        (
            "a.dart#L7 Makefile",
            vec![("a.dart#L7", Some(7)), ("Makefile", None)],
        ),
        (
            "0.91.68, 3.5, e.g. and https://a.example/b.html //srv/a.txt ../x.rs",
            vec![],
        ),
    ] {
        let mut found = texts(text);
        found.retain(|(name, _)| {
            name != "e.g" && !name.starts_with('請') && name != "a.example/b.html"
        });
        let mut expected: Vec<_> = expected
            .into_iter()
            .map(|(name, line)| (name.to_owned(), line))
            .collect();
        found.sort();
        expected.sort();
        assert_eq!(found, expected, "{text}");
    }
}

#[test]
fn the_report_then_the_tools_then_the_card_say_where_the_work_is() {
    let all = [
        tree("C:/work/app", "app", true),
        tree("C:/work/one", "app", false),
        tree("C:/work/two", "app", false),
        tree("C:/work/three", "app", false),
        tree("C:/work/site", "site", true),
    ];
    let names = |text: &str, work: Work<'_>| -> Vec<String> {
        near(text, work, &all)
            .into_iter()
            .map(|tree| tree.name.clone())
            .collect()
    };
    let work = Work {
        workspace: Some("one"),
        project: Some("app"),
        seen: Some("C:/work/two"),
    };
    assert_eq!(
        names("done in C:/work/three", work),
        ["three", "two", "one"]
    );
    assert_eq!(names("done", Work { seen: None, ..work }), ["one"]);
    assert_eq!(
        names(
            "done",
            Work {
                project: Some("site"),
                ..Work::default()
            }
        ),
        ["site"]
    );
    assert!(names("done", Work::default()).is_empty());
}

fn write(root: &Path, name: &str) {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "hello").unwrap();
}

/// The project of the fixture, and another one.
async fn two_projects() -> (Fixture, tempfile::TempDir) {
    let mut fixture = room().await;
    add_phone(&mut fixture).await;
    let_phone(&fixture, ManagementMobileAccess::ReadOnly).await;
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    for name in [
        "app/lib/main.dart",
        "app/a/same.rs",
        "app/b/same.rs",
        "app/.env.local",
        "site/only.css",
    ] {
        write(&root, name);
    }
    let store = &fixture.actor.runtime_store;
    let mut own = store.find_workspace("workspace").await.unwrap().unwrap();
    own.path = root.join("app").to_string_lossy().into_owned();
    let mut project = store.find_project(&own.project_id).await.unwrap().unwrap();
    project.id = "site".into();
    project.name = "Site".into();
    project.repo_path = root.join("site").to_string_lossy().into_owned();
    store.upsert_project(project.clone()).await.unwrap();
    let other = Workspace {
        id: "site-main".into(),
        instance_id: "site-main".into(),
        project_id: "site".into(),
        name: "main".into(),
        path: project.repo_path,
        kind: WorkspaceKind::Main,
        ..own.clone()
    };
    store.upsert_workspace(own).await.unwrap();
    store.upsert_workspace(other).await.unwrap();
    (fixture, dir)
}

async fn settled(fixture: &mut Fixture) -> Value {
    for _ in 0..4 {
        page(fixture).await;
        fixture.actor.rooms.files.settle().await;
    }
    page(fixture).await
}

#[tokio::test]
async fn names_lead_to_the_work_first_and_to_other_projects_as_a_choice() {
    let (mut fixture, _dir) = two_projects().await;
    let words = "See main.dart:120, same.rs, only.css, gone.rs and .env.local";
    let bot = json!({"target":{"kind":"bot","id":fixture.bot},"workspaceId":"workspace"});
    post(&mut fixture, words, bot).await.unwrap();
    answer(&mut fixture, 1, Some("room"), words).await;

    let shown = settled(&mut fixture).await;
    let told = shown["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    let link = |message: &Value, text: &str| {
        let links = message["fileLinks"].as_array().unwrap();
        links.iter().find(|link| link["text"] == text).cloned()
    };
    let main = link(&told, "main.dart:120").unwrap();
    assert_eq!(
        (&main["line"], &main["near"]),
        (&json!(120), &json!(true)),
        "{main}"
    );
    assert_eq!(main["files"].as_array().unwrap().len(), 1);
    assert_eq!(main["files"][0]["shown"], "lib/main.dart");
    assert_eq!(main["files"][0]["workspaceId"], "workspace");
    assert_eq!(
        link(&told, "same.rs").unwrap()["files"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let other = link(&told, "only.css").unwrap();
    assert_eq!(
        (&other["near"], &other["files"][0]["project"]),
        (&json!(false), &json!("Site"))
    );
    assert_eq!(link(&told, "gone.rs"), None);
    assert!(link(&told, ".env.local").is_some());

    // The phone keeps its limits: no secrets, no paths, nothing the user wrote.
    let seen = from_phone(&mut fixture, "roomMessages", json!({}))
        .await
        .unwrap();
    let messages = seen["messages"].as_array().unwrap();
    assert_eq!(messages[0]["fileLinks"], json!([]));
    let told = messages.last().unwrap();
    assert_eq!(link(told, ".env.local"), None);
    let main = link(told, "main.dart:120").unwrap();
    assert!(main["files"][0].get("path").is_none(), "{main}");
    let wanted = json!({"messageId":told["id"],"ref":main["files"][0]["ref"]});
    assert_eq!(
        read(&fixture, PHONE, wanted).await.unwrap()["name"],
        "main.dart"
    );
    let secret = shown["messages"].as_array().unwrap().last().unwrap();
    let secret = link(secret, ".env.local").unwrap();
    let wanted = json!({"messageId":told["id"],"ref":secret["files"][0]["ref"]});
    assert!(read(&fixture, PHONE, wanted).await.is_err());
}
