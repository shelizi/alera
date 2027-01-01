use std::fs;

use chrono::Utc;
use serde_json::json;

use super::super::search::{search_text, SearchLimits};
use super::*;

#[tokio::test]
async fn ignored_and_denied_files_stay_unseen() {
    let fixture = Fixture::new().await;
    fixture.write("new.log", "needle\n");
    fixture.write("build/out.txt", "needle\n");
    fixture.write(".env", "needle\n");
    fixture.write("secrets.txt", "needle\n");
    fixture.write("cert.PEM", "needle\n");
    fixture.write("src/new.rs", "needle\n");

    let listed = fixture
        .call("list_files", json!({ "depth": 3 }))
        .await
        .unwrap();
    assert_eq!(
        paths(&listed["entries"]),
        ["kept.log", "src", "src/main.rs", "src/new.rs"]
    );
    let found = fixture
        .call("search_text", json!({ "query": "needle" }))
        .await
        .unwrap();
    assert_eq!(paths(&found["matches"]), ["kept.log", "src/new.rs"]);
    for path in [
        "new.log",
        "build/out.txt",
        ".env",
        "secrets.txt",
        "cert.PEM",
    ] {
        let code = fixture.code("read_file", json!({ "path": path })).await;
        assert_eq!(code, ErrorCode::PathDenied, "{path}");
        let change = json!([{ "op": "create", "path": path, "content": "x" }]);
        assert_eq!(
            fixture.patch(change).await.unwrap_err().code,
            ErrorCode::PathDenied,
            "{path}"
        );
    }
    let tracked = fixture
        .call("read_file", json!({ "path": "kept.log" }))
        .await
        .unwrap();
    assert_eq!(tracked["content"], "tracked needle\n");
}

#[tokio::test]
async fn patterns_of_the_user_apply_to_reading_and_writing() {
    let fixture = Fixture::new().await;
    fixture.write("notes/plan.txt", "needle");
    let globs = ["notes".to_owned()];
    fixture
        .tools
        .store
        .set_external_access(0, true, &[], &globs, Utc::now())
        .await
        .unwrap();
    assert_eq!(
        fixture
            .code("read_file", json!({ "path": "notes/plan.txt" }))
            .await,
        ErrorCode::PathDenied
    );
    let change = json!([{ "op": "create", "path": "notes/new.txt", "content": "x" }]);
    assert_eq!(
        fixture.patch(change).await.unwrap_err().code,
        ErrorCode::PathDenied
    );
    let diff = fixture.call("diff", json!({})).await.unwrap();
    assert_eq!(diff["hiddenFiles"], 1);
}

#[tokio::test]
async fn another_spelling_of_a_name_is_refused() {
    let fixture = Fixture::new().await;
    for path in ["SRC/main.rs", "src/MAIN.rs", "KEPT.LOG"] {
        let code = fixture.code("read_file", json!({ "path": path })).await;
        // A case-sensitive disk has no such file at all.
        assert!(
            matches!(code, ErrorCode::PathDenied | ErrorCode::NotFound),
            "{path}"
        );
    }
    fixture.write("a long file name.txt", "x");
    // The 8.3 name, where the disk makes one.
    let code = fixture
        .code("read_file", json!({ "path": "ALONGF~1.TXT" }))
        .await;
    assert!(matches!(code, ErrorCode::PathDenied | ErrorCode::NotFound));
    for path in [
        "../outside",
        "/etc/hosts",
        "src/main.rs:stream",
        "src/main.rs.",
    ] {
        let code = fixture.code("read_file", json!({ "path": path })).await;
        assert_eq!(code, ErrorCode::PathDenied, "{path}");
    }
}

async fn assert_link_is_refused(fixture: &Fixture, path: &str) {
    let through = format!("{path}/private.txt");
    assert_eq!(
        fixture.code("read_file", json!({ "path": through })).await,
        ErrorCode::PathDenied
    );
    for change in [
        json!([{ "op": "create", "path": format!("{path}/new.txt"), "content": "x" }]),
        json!([{ "op": "update", "path": through, "expectedSha256": sha("needle"), "content": "x" }]),
        json!([{ "op": "delete", "path": through, "expectedSha256": sha("needle") }]),
    ] {
        assert_eq!(
            fixture.patch(change).await.unwrap_err().code,
            ErrorCode::PathDenied
        );
    }
    let listed = fixture
        .call("list_files", json!({ "depth": 3 }))
        .await
        .unwrap();
    assert!(!paths(&listed["entries"])
        .iter()
        .any(|entry| entry.starts_with(path)));
    let found = fixture
        .call("search_text", json!({ "query": "needle" }))
        .await
        .unwrap();
    assert_eq!(paths(&found["matches"]), ["kept.log"]);
    let diff = fixture.call("diff", json!({})).await.unwrap();
    assert!(!diff["patch"].as_str().unwrap().contains("needle"));
    assert_eq!(
        fs::read_to_string(fixture.outside.join("private.txt")).unwrap(),
        "needle"
    );
    assert!(!fixture.outside.join("new.txt").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn symlinks_are_never_followed() {
    let fixture = Fixture::new().await;
    fs::write(fixture.outside.join("private.txt"), "needle").unwrap();
    std::os::unix::fs::symlink(&fixture.outside, fixture.worktree.join("link")).unwrap();
    std::os::unix::fs::symlink(
        fixture.outside.join("private.txt"),
        fixture.worktree.join("file-link"),
    )
    .unwrap();
    assert_eq!(
        fixture
            .code("read_file", json!({ "path": "file-link" }))
            .await,
        ErrorCode::PathDenied
    );
    assert_link_is_refused(&fixture, "link").await;
}

#[cfg(windows)]
#[tokio::test]
async fn junctions_are_never_followed() {
    let fixture = Fixture::new().await;
    fs::write(fixture.outside.join("private.txt"), "needle").unwrap();
    let status = alera_core::child_process::windowless_command("cmd")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(fixture.worktree.join("link"))
        .arg(&fixture.outside)
        .status()
        .unwrap();
    assert!(status.success());
    assert_link_is_refused(&fixture, "link").await;
}

#[cfg(windows)]
#[tokio::test]
async fn short_names_are_refused() {
    let fixture = Fixture::new().await;
    fixture.write("credentials.json", "needle");
    fixture.write("long-file-name.txt", "needle");
    for short in ["CREDEN~1.JSO", "LONG-F~1.TXT"] {
        // A volume without 8.3 names has nothing to refuse.
        if !fixture.worktree.join(short).exists() {
            eprintln!("no short name {short} on this volume");
            continue;
        }
        assert_eq!(
            fixture.code("read_file", json!({ "path": short })).await,
            ErrorCode::PathDenied
        );
    }
}

#[tokio::test]
async fn reading_pages_by_line_and_bounds_the_file() {
    let fixture = Fixture::new().await;
    fixture.write("lines.txt", "one\r\ntwo\nthree");
    let page = fixture
        .call(
            "read_file",
            json!({ "path": "lines.txt", "offset": 2, "limit": 1 }),
        )
        .await
        .unwrap();
    assert_eq!(page["content"], "two\n");
    assert_eq!(page["totalLines"], 3);
    assert_eq!(page["nextOffset"], 3);
    assert_eq!(page["sha256"], sha("one\r\ntwo\nthree"));

    fixture.write("wide.txt", &format!("{}\nnext\n", "x".repeat(70_000)));
    let cut = fixture
        .call("read_file", json!({ "path": "wide.txt" }))
        .await
        .unwrap();
    assert_eq!(cut["truncated"], true);
    assert_eq!(cut["nextOffset"], 2);
    assert!(page.get("truncated").is_none());

    fixture.write("big.txt", &"x".repeat(256 * 1024 + 1));
    assert_eq!(
        fixture
            .code("read_file", json!({ "path": "big.txt" }))
            .await,
        ErrorCode::TooLarge
    );
    fs::write(fixture.worktree.join("blob.bin"), [0xff, 0xfe, 0x00]).unwrap();
    assert_eq!(
        fixture
            .code("read_file", json!({ "path": "blob.bin" }))
            .await,
        ErrorCode::NotText
    );
    assert_eq!(
        fixture
            .code("read_file", json!({ "path": "gone.txt" }))
            .await,
        ErrorCode::NotFound
    );
}

#[tokio::test]
async fn listing_pages_with_a_cursor() {
    let fixture = Fixture::new().await;
    for number in 0..205 {
        fixture.write(&format!("many/{number:03}.txt"), "x");
    }
    let first = fixture
        .call("list_files", json!({ "path": "many" }))
        .await
        .unwrap();
    assert_eq!(first["entries"].as_array().unwrap().len(), 200);
    let second = fixture
        .call(
            "list_files",
            json!({ "path": "many", "cursor": first["nextCursor"] }),
        )
        .await
        .unwrap();
    assert_eq!(second["entries"].as_array().unwrap().len(), 5);
    assert!(second.get("nextCursor").is_none());
}

#[tokio::test]
async fn searching_stops_at_its_limits() {
    let fixture = Fixture::new().await;
    fixture.write("a.txt", "needle\nneedle\n");
    fixture.write("b.txt", &format!("{}needle\n", "x".repeat(1000)));
    let two = fixture
        .call("search_text", json!({ "query": "needle", "maxResults": 2 }))
        .await
        .unwrap();
    assert_eq!(two["truncated"], true);
    let named = fixture
        .call(
            "search_text",
            json!({ "query": "ne+dle", "regex": true, "glob": "b.*" }),
        )
        .await
        .unwrap();
    assert_eq!(paths(&named["matches"]), ["b.txt"]);
    let text = named["matches"][0]["text"].as_str().unwrap();
    assert!(text.contains("needle") && text.chars().count() <= 300);

    let limits = SearchLimits {
        files: 1,
        ..Default::default()
    };
    let arguments = serde_json::from_value(json!({ "query": "needle" })).unwrap();
    let bounded = search_text(&fixture.worktree, Default::default(), arguments, limits).unwrap();
    assert_eq!(bounded["truncated"], true);
    assert_eq!(
        fixture
            .code("search_text", json!({ "query": "(", "regex": true }))
            .await,
        ErrorCode::InvalidArguments
    );
}

#[tokio::test]
async fn skipping_a_large_file_marks_the_search_as_partial() {
    let fixture = Fixture::new().await;
    fixture.write("big.txt", &"needle\n".repeat(40_000));
    let found = fixture
        .call("search_text", json!({ "query": "needle" }))
        .await
        .unwrap();
    assert_eq!(found["truncated"], true);
    assert_eq!(paths(&found["matches"]), ["kept.log"]);
    // A file the glob leaves out was never wanted.
    let named = fixture
        .call("search_text", json!({ "query": "needle", "glob": "*.log" }))
        .await
        .unwrap();
    assert_eq!(named["truncated"], false);
}

#[cfg(unix)]
#[tokio::test]
async fn an_unreadable_folder_does_not_fail_the_search() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new().await;
    fixture.write("locked/a.txt", "needle");
    let locked = fixture.worktree.join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    // Nothing is unreadable for root.
    let refused = fs::read_dir(&locked).is_err();
    let found = fixture
        .call("search_text", json!({ "query": "needle" }))
        .await;
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    if refused {
        let found = found.unwrap();
        assert_eq!(found["truncated"], true);
        assert_eq!(paths(&found["matches"]), ["kept.log"]);
    }
}

#[tokio::test]
async fn a_hard_link_is_not_read_searched_shown_or_changed() {
    let fixture = Fixture::new().await;
    let secret = fixture.outside.join("private.txt");
    std::fs::write(&secret, "outside needle\n").unwrap();
    std::fs::hard_link(&secret, fixture.worktree.join("linked.txt")).unwrap();

    assert_eq!(
        fixture
            .code("read_file", json!({ "path": "linked.txt" }))
            .await,
        ErrorCode::LinkedFile
    );
    let found = fixture
        .call("search_text", json!({ "query": "outside needle" }))
        .await
        .unwrap();
    assert_eq!(found["matches"], json!([]));

    let all = fixture.call("diff", json!({})).await.unwrap();
    assert_eq!(all["hiddenFiles"], 1);
    assert!(!all["patch"].as_str().unwrap().contains("outside needle"));
    assert_eq!(
        fixture.code("diff", json!({ "path": "linked.txt" })).await,
        ErrorCode::LinkedFile
    );

    let delete = json!([{ "op": "delete", "path": "linked.txt",
        "expectedSha256": sha("outside needle\n") }]);
    assert_eq!(
        fixture.patch(delete).await.unwrap_err().code,
        ErrorCode::LinkedFile
    );
    assert!(fixture.worktree.join("linked.txt").exists());
}
