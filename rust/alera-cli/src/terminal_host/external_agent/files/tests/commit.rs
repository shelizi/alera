use std::path::Path;

use serde_json::json;

use super::*;

fn commit(paths: Option<&[&str]>) -> Value {
    let mut arguments = json!({ "requestId": "request-1", "message": "work" });
    if let Some(paths) = paths {
        arguments["paths"] = json!(paths);
    }
    arguments
}

fn committed(fixture: &Fixture, path: &str) -> bool {
    let repo = fixture.repo();
    let tree = repo
        .head()
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .tree()
        .unwrap();
    tree.get_path(Path::new(path)).is_ok()
}

#[tokio::test]
async fn commits_visible_changes_without_hooks() {
    let fixture = Fixture::new().await;
    let hook = fixture.worktree.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    fixture.write("src/new.rs", "new");
    fixture.write(".env", "TOKEN=1");
    fixture.write("secrets.txt", "x");
    fixture.write("new.log", "x");

    let result = fixture.call("commit", commit(None)).await.unwrap();
    assert_eq!(result["files"], 1);
    assert!(committed(&fixture, "src/new.rs"));
    for path in [".env", "secrets.txt", "new.log"] {
        assert!(!committed(&fixture, path), "{path}");
    }
    assert_eq!(
        fixture.code("commit", commit(None)).await,
        ErrorCode::NothingToCommit
    );
}

#[tokio::test]
async fn commits_only_the_asked_paths_and_deletions() {
    let fixture = Fixture::new().await;
    std::fs::remove_file(fixture.worktree.join("src/main.rs")).unwrap();
    fixture.write("other.txt", "x");
    let result = fixture
        .call("commit", commit(Some(&["src/main.rs"])))
        .await
        .unwrap();
    assert_eq!(result["files"], 1);
    assert!(!committed(&fixture, "src/main.rs"));
    assert!(!committed(&fixture, "other.txt"));
    assert_eq!(
        fixture.code("commit", commit(Some(&[".env"]))).await,
        ErrorCode::PathDenied
    );
}

#[tokio::test]
async fn staged_work_outside_the_scope_stops_the_commit() {
    let fixture = Fixture::new().await;
    fixture.write("staged.txt", "x");
    fixture.write("other.txt", "x");
    let repo = fixture.repo();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("staged.txt")).unwrap();
    index.write().unwrap();
    assert_eq!(
        fixture.code("commit", commit(Some(&["other.txt"]))).await,
        ErrorCode::RepoBusy
    );
    assert!(!committed(&fixture, "other.txt"));
}

#[tokio::test]
async fn another_branch_signing_and_filters_stop_the_commit() {
    let fixture = Fixture::new().await;
    fixture.write("new.txt", "x");

    let branch = fixture.claims.claim.lock().unwrap().branch.clone();
    fixture.claims.claim.lock().unwrap().branch = "assigned".into();
    assert_eq!(
        fixture.code("commit", commit(None)).await,
        ErrorCode::RepoBusy
    );
    fixture.claims.claim.lock().unwrap().branch = branch;

    let mut config = fixture.repo().config().unwrap();
    config.set_bool("commit.gpgsign", true).unwrap();
    assert_eq!(
        fixture.code("commit", commit(None)).await,
        ErrorCode::SigningRequired
    );
    config.set_bool("commit.gpgsign", false).unwrap();

    fixture.write(".git/info/attributes", "*.txt filter=lfs\n");
    assert_eq!(
        fixture.code("commit", commit(None)).await,
        ErrorCode::PathDenied
    );
    assert!(!committed(&fixture, "new.txt"));
}

#[tokio::test]
async fn diff_pages_and_leaves_denied_files_out() {
    let fixture = Fixture::new().await;
    fixture.write("src/main.rs", "fn main() { changed() }\n");
    fixture.write("secrets.txt", "hidden words\n");
    fixture.write("long.txt", &"0123456789\n".repeat(20_000));

    let first = fixture.call("diff", json!({})).await.unwrap();
    assert_eq!(paths(&first["files"]), ["long.txt", "src/main.rs"]);
    assert_eq!(first["hiddenFiles"], 1);
    let mut patch = first["patch"].as_str().unwrap().to_owned();
    assert!(patch.len() <= 128 * 1024);
    let mut cursor = first["nextCursor"].clone();
    while cursor.is_string() {
        let next = fixture
            .call("diff", json!({ "cursor": cursor }))
            .await
            .unwrap();
        patch.push_str(next["patch"].as_str().unwrap());
        cursor = next["nextCursor"].clone();
    }
    assert!(patch.contains("changed()"));
    assert!(!patch.contains("hidden words"));
    assert_eq!(patch.matches("+0123456789").count(), 20_000);

    let one = fixture
        .call("diff", json!({ "path": "src" }))
        .await
        .unwrap();
    assert_eq!(paths(&one["files"]), ["src/main.rs"]);
    assert_eq!(one["hiddenFiles"], 0);
}

#[tokio::test]
async fn a_large_diff_is_cut_and_says_so() {
    let fixture = Fixture::new().await;
    for number in 0..501 {
        // Quotes and backslashes take more room as JSON.
        fixture.write(&format!("many/{number:03}.txt"), &"\"\\\n".repeat(200));
    }
    let result = fixture.call("diff", json!({})).await.unwrap();
    assert_eq!(result["truncated"], true);
    assert_eq!(result["files"].as_array().unwrap().len(), 500);
    assert!(result.to_string().len() <= 256 * 1024);

    let one = fixture
        .call("diff", json!({ "path": "many/000.txt" }))
        .await
        .unwrap();
    assert!(one.get("truncated").is_none());
}

/// git2 panicked on the mode Windows reports for a link in the worktree.
#[cfg(windows)]
#[tokio::test]
async fn a_link_on_windows_is_hidden_and_not_a_failure() {
    let fixture = Fixture::new().await;
    let target = fixture.outside.join("linked.rs");
    std::fs::write(&target, "outside words\n").unwrap();
    // Making a link needs a right that not every Windows user has.
    if std::os::windows::fs::symlink_file(&target, fixture.worktree.join("link.rs")).is_err() {
        return;
    }
    let result = fixture.call("diff", json!({})).await.unwrap();
    assert_eq!(result["hiddenFiles"], 1);
    assert!(!result["patch"].as_str().unwrap().contains("outside words"));
}

#[tokio::test]
async fn a_hard_link_is_never_committed() {
    let fixture = Fixture::new().await;
    let secret = fixture.outside.join("private.txt");
    std::fs::write(&secret, "outside words\n").unwrap();
    std::fs::hard_link(&secret, fixture.worktree.join("linked.txt")).unwrap();
    fixture.write("src/new.rs", "new");

    // Neither with everything nor by name.
    assert_eq!(
        fixture.code("commit", commit(None)).await,
        ErrorCode::LinkedFile
    );
    assert_eq!(
        fixture.code("commit", commit(Some(&["linked.txt"]))).await,
        ErrorCode::LinkedFile
    );
    assert!(!committed(&fixture, "linked.txt"));
    assert!(!committed(&fixture, "src/new.rs"));
}

#[tokio::test]
async fn a_claim_that_ended_meanwhile_moves_no_branch() {
    let fixture = Fixture::new().await;
    fixture.write("src/new.rs", "new");
    // Passes before and inside the lock, and not before the branch moves.
    fixture.claims.passes.store(2, Ordering::SeqCst);
    assert_eq!(
        fixture.code("commit", commit(None)).await,
        ErrorCode::LeaseExpired
    );
    assert!(!committed(&fixture, "src/new.rs"));
}
