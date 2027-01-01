use serde_json::json;

use super::*;

const MAIN: &str = "fn main() {}\n";

#[tokio::test]
async fn creates_updates_and_deletes() {
    let fixture = Fixture::new().await;
    fixture.write("old.txt", "old");
    let result = fixture
        .patch(json!([
            { "op": "create", "path": "a/b/new.txt", "content": "new" },
            { "op": "update", "path": "src/main.rs", "expectedSha256": sha(MAIN),
              "edits": [{ "oldText": "{}", "newText": "{ run() }" }] },
            { "op": "delete", "path": "old.txt", "expectedSha256": sha("old") },
        ]))
        .await
        .unwrap();
    assert_eq!(fixture.read("a/b/new.txt"), "new");
    assert_eq!(fixture.read("src/main.rs"), "fn main() { run() }\n");
    assert!(!fixture.worktree.join("old.txt").exists());
    assert_eq!(
        paths(&result["files"]),
        ["a/b/new.txt", "src/main.rs", "old.txt"]
    );
    assert_eq!(result["files"][0]["sha256"], sha("new"));
}

#[tokio::test]
async fn one_refused_change_writes_nothing() {
    let fixture = Fixture::new().await;
    fixture.write("twice.txt", "aaa");
    let create = json!({ "op": "create", "path": "first.txt", "content": "x" });
    let update = |path: &str, expected: &str, old: &str| {
        json!({ "op": "update", "path": path, "expectedSha256": sha(expected),
                "edits": [{ "oldText": old, "newText": "y" }] })
    };
    for (refused, code) in [
        (update("src/main.rs", "other", "fn"), ErrorCode::StaleFile),
        (update("src/main.rs", MAIN, "absent"), ErrorCode::StaleFile),
        (update("twice.txt", "aaa", "aa"), ErrorCode::StaleFile),
        (
            json!({ "op": "create", "path": "src/main.rs", "content": "x" }),
            ErrorCode::StaleFile,
        ),
        (
            json!({ "op": "create", "path": "twice.txt/inside", "content": "x" }),
            ErrorCode::PathDenied,
        ),
        (
            json!({ "op": "create", "path": "nul.txt", "content": "x" }),
            ErrorCode::PathDenied,
        ),
        (
            json!({ "op": "create", "path": "zero.txt", "content": "a\u{0}b" }),
            ErrorCode::NotText,
        ),
        (
            json!({ "op": "create", "path": "FIRST.txt", "content": "x" }),
            ErrorCode::InvalidArguments,
        ),
    ] {
        let error = fixture.patch(json!([create, refused])).await.unwrap_err();
        assert_eq!(error.code, code, "{refused}");
        assert!(!fixture.worktree.join("first.txt").exists(), "{refused}");
    }
}

#[tokio::test]
async fn sizes_are_bounded() {
    let fixture = Fixture::new().await;
    let large = "x".repeat(200 * 1024);
    let change = json!([{ "op": "create", "path": "large.txt", "content": large }]);
    assert_eq!(
        fixture.patch(change).await.unwrap_err().code,
        ErrorCode::TooLarge
    );

    let full = "x".repeat(256 * 1024);
    fixture.write("full.txt", &format!("{}y", &full[1..]));
    let grow = json!([{ "op": "update", "path": "full.txt",
        "expectedSha256": sha(&fixture.read("full.txt")),
        "edits": [{ "oldText": "y", "newText": "yy" }] }]);
    assert_eq!(
        fixture.patch(grow).await.unwrap_err().code,
        ErrorCode::TooLarge
    );
}

#[tokio::test]
async fn writing_needs_the_access_and_the_claim_inside_the_lock() {
    let fixture = Fixture::new().await;
    let change = json!({ "requestId": "request-1",
        "changes": [{ "op": "create", "path": "new.txt", "content": "x" }] });
    let refused = fixture
        .call_as(ExternalAccess::Read, "apply_patch", change.clone())
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::WriteDisabled);

    // The claim passes before the lock and ends before the write.
    fixture.claims.passes.store(1, Ordering::SeqCst);
    assert_eq!(
        fixture.code("apply_patch", change.clone()).await,
        ErrorCode::LeaseExpired
    );

    fixture.claims.passes.store(usize::MAX, Ordering::SeqCst);
    fixture.claims.claim.lock().unwrap().writable = false;
    assert_eq!(
        fixture.code("apply_patch", change).await,
        ErrorCode::WriteDisabled
    );
    assert!(!fixture.worktree.join("new.txt").exists());
}

#[tokio::test]
async fn a_claim_that_ended_while_writing_writes_nothing() {
    let fixture = Fixture::new().await;
    let changes = json!([
        { "op": "update", "path": "src/main.rs", "expectedSha256": sha("fn main() {}\n"),
          "content": "changed\n" },
        { "op": "create", "path": "new.txt", "content": "x" },
    ]);
    // Passes before and inside the lock, and not before the first write.
    fixture.claims.passes.store(2, Ordering::SeqCst);
    let refused = fixture.patch(changes).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::LeaseExpired);
    assert!(refused.applied.is_empty());
    assert_eq!(fixture.read("src/main.rs"), "fn main() {}\n");
    assert!(!fixture.worktree.join("new.txt").exists());
}

#[tokio::test]
async fn access_narrowed_while_writing_writes_nothing() {
    let fixture = Fixture::new().await;
    // Writable before and inside the lock, and not at the first write.
    fixture.claims.writable_passes.store(2, Ordering::SeqCst);
    let refused = fixture
        .patch(json!([{ "op": "create", "path": "new.txt", "content": "x" }]))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::WriteDisabled);
    assert!(!fixture.worktree.join("new.txt").exists());
}
