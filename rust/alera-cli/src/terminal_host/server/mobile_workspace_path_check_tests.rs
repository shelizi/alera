//! What each phone request accepts and refuses as a path, so that shared checks
//! cannot widen or narrow one of them unnoticed.

use super::mobile_workspace_test_fixture::register_main_workspace;
use super::*;

const DIFF: &str = "Workspace Git diff path is invalid.";
const REVISION: &str = "Git revision patch path is invalid.";
const STAGED: &str = "Staged patch requires one workspace-relative file.";
const STAGE: &str = "Git stage path must be one workspace-relative file.";

fn refusal(result: HostResult<Value>) -> String {
    result
        .err()
        .map(|error| error.wire_message())
        .unwrap_or_default()
}

/// The message of each Git path check, or nothing where the path passes it. A
/// plain folder is enough, because the check comes before Git is opened.
fn git_path_checks(root: &Path, path: &str) -> [(&'static str, bool); 4] {
    let diff = refusal(workspace_git_patch_scoped(root, path, false, None));
    let revision = refusal(workspace_git_revision_patch_with_tag(
        root, None, "0", path, false, false, None,
    ));
    let staged = refusal(workspace_reviewed_staged_patch(root, "b", "h", "i", path));
    let stage = mobile_git_stage_path(path)
        .err()
        .map(|error| error.wire_message());
    [
        (DIFF, diff == DIFF),
        (REVISION, revision == REVISION),
        (STAGED, staged == STAGED),
        (STAGE, stage.as_deref() == Some(STAGE)),
    ]
}

#[test]
fn git_file_paths_are_refused_and_accepted_as_before() {
    let directory = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    let mut refused = vec![
        "",
        ".",
        "..",
        "../a",
        "a/../b",
        "/a",
        "./a",
        ".git",
        ".git/config",
        ".GIT/config",
        "sub/.git/x",
        ".hg/x",
        ".svn/x",
        ".alera-mobile-upload-00000000-0000-0000-0000-000000000000.tmp/x",
    ];
    if cfg!(windows) {
        refused.extend([
            "C:\\a",
            "C:a",
            "..\\a",
            "a\\..\\b",
            "\\\\server\\share\\a",
            ".git\\config",
        ]);
    }
    for path in refused {
        for (check, refused) in git_path_checks(&root, path) {
            assert!(refused, "{check} let {path:?} pass");
        }
    }
    for path in [
        "a.txt",
        "dir/a.txt",
        "a/./b",
        "a//b",
        "a/",
        ".gitignore",
        ".github/x",
        ".alera-mobile-upload-x.tmp",
        "a*.txt",
    ] {
        for (check, refused) in git_path_checks(&root, path) {
            assert!(!refused, "{check} refused {path:?}");
        }
    }
    // Only staging refuses a NUL in the text check itself.
    assert_eq!(
        git_path_checks(&root, "a\0b").map(|(_, refused)| refused),
        [false, false, false, true]
    );
}

#[tokio::test]
async fn preview_paths_are_refused_and_accepted_as_before() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("workspace");
    std::fs::create_dir(&root).unwrap();
    let store = RuntimeStore::open_for_test(&directory.path().join("runtime"))
        .await
        .unwrap();
    register_main_workspace(&store, &root).await;
    let long = "a".repeat(4097);
    let limit = "a".repeat(4096);
    // A path that passes is stopped by the next missing field.
    let image = |payload: Value| {
        let store = &store;
        async move { refusal(read_mobile_workspace_image_preview(store, &payload).await) }
    };
    let media = |payload: Value| {
        let store = &store;
        async move { refusal(read_mobile_workspace_media_preview(store, &payload).await) }
    };
    let request = |path: &str| json!({"workspaceId": "ws", "relativePath": path});
    for path in [
        "a//b",
        "a/./b",
        "./a",
        ".",
        "..",
        "a/..",
        "/a",
        "a/",
        "a\\b",
        long.as_str(),
    ] {
        assert_eq!(
            image(request(path)).await,
            "FormatException: Invalid image preview path",
            "{path:?}"
        );
        assert_eq!(
            media(request(path)).await,
            "FormatException: Invalid media preview path",
            "{path:?}"
        );
    }
    for path in ["a.png", "dir/a.png", ".git/a.png", limit.as_str()] {
        assert_eq!(
            image(request(path)).await,
            "FormatException: Image size is required",
            "{path:?}"
        );
        assert_eq!(
            media(request(path)).await,
            "FormatException: Media preview size exceeds limit",
            "{path:?}"
        );
    }
    // Only the media preview refuses control characters and colons.
    for path in ["a:b.png", "a\tb.png", "a\0b.png", "a\u{85}b.png"] {
        assert_eq!(
            image(request(path)).await,
            "FormatException: Image size is required",
            "{path:?}"
        );
        assert_eq!(
            media(request(path)).await,
            "FormatException: Invalid media preview path",
            "{path:?}"
        );
    }
    let mut with_cwd = request("a.png");
    with_cwd["cwd"] = json!(root.to_string_lossy());
    assert_eq!(
        image(with_cwd.clone()).await,
        "FormatException: Invalid image preview path"
    );
    assert_eq!(
        media(with_cwd).await,
        "FormatException: Invalid media preview path"
    );
}

/// A symlink, or on Windows a junction, that needs no privilege.
fn link_directory(link: &Path, target: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let status = alera_core::child_process::windowless_command("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J failed");
    }
}

#[tokio::test]
async fn links_and_outside_folders_stay_out_of_reach() {
    let directory = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(directory.path()).unwrap();
    let root = base.join("workspace");
    let outside = base.join("outside");
    for folder in [root.join("sub"), root.join(".git"), outside.clone()] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(outside.join("secret.txt"), "secret").unwrap();
    std::fs::write(root.join(".git/config"), "private").unwrap();
    link_directory(&root.join("away"), &outside);
    link_directory(&root.join("metadata"), &root.join(".git"));
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let roots = vec![text(&root)];

    assert_eq!(
        refusal(workspace_git_patch_scoped(
            &root,
            "away/secret.txt",
            false,
            None
        )),
        "Workspace Git diff cannot leave the workspace."
    );
    for candidate in [
        root.join("away"),
        root.join("metadata"),
        root.join(".git"),
        outside.clone(),
    ] {
        let candidate = text(&candidate);
        assert!(
            open_validated_mobile_workspace_root(&candidate, roots.clone()).is_err(),
            "{candidate}"
        );
        assert!(
            open_mobile_git_read_root(&candidate, roots.clone()).is_err(),
            "{candidate}"
        );
    }
    assert!(open_validated_mobile_workspace_root(&text(&root.join("sub")), roots.clone()).is_ok());
    for file in [outside.join("secret.txt"), root.join("away/secret.txt")] {
        assert!(
            absolute_workspace_file_target(&text(&file), roots.clone()).is_err(),
            "{file:?}"
        );
    }

    let store = RuntimeStore::open_for_test(&base.join("runtime"))
        .await
        .unwrap();
    register_main_workspace(&store, &root).await;
    let workspace = workspace_for_mobile_file_request(&store, &json!({"workspaceId": "ws"}))
        .await
        .unwrap();
    for cwd in [
        root.join("away"),
        root.join("metadata"),
        outside.clone(),
        root.join(".git/config"),
    ] {
        let payload = json!({"cwd": text(&cwd)});
        assert!(
            mobile_workspace_file_root(&store, &payload, &workspace)
                .await
                .is_err(),
            "{cwd:?}"
        );
    }
    assert!(mobile_workspace_file_root(
        &store,
        &json!({"cwd": text(&root.join("sub"))}),
        &workspace
    )
    .await
    .is_ok());
    for path in [
        "away/secret.txt".to_owned(),
        "metadata/config".to_owned(),
        ".git/config".to_owned(),
        "../outside/secret.txt".to_owned(),
        text(&root.join(".git/config")),
        text(&root.join("away/secret.txt")),
    ] {
        let payload = json!({"workspaceId": "ws", "relativePath": path});
        assert!(
            read_mobile_workspace_file(&store, &payload).await.is_err(),
            "{path}"
        );
    }
}
