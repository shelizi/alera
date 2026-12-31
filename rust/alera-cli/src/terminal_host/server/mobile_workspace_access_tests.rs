use super::*;

#[test]
fn mobile_git_status_registered_root_fast_path_preserves_boundaries() {
    let directory = tempfile::tempdir().unwrap();
    let base = directory.path();
    let registered = base.join("registered");
    let nested = registered.join("src");
    let protected = registered.join(".git");
    let outside = base.join("outside");
    for path in [&nested, &protected, &outside] {
        std::fs::create_dir_all(path).unwrap();
    }
    let path = |value: &Path| value.to_string_lossy().into_owned();
    let mut roots = vec![path(&registered)];
    for i in 0..96 {
        let other = base.join(format!("other-{i:03}"));
        std::fs::create_dir(&other).unwrap();
        roots.push(path(&other));
    }
    let missing = base.join("missing");
    roots.push(path(&missing));
    for candidate in [&registered, &nested, &protected, &outside, &missing] {
        let slow = super::open_validated_mobile_workspace_root(&path(candidate), roots.clone());
        let fast = super::open_mobile_git_read_root(&path(candidate), roots.clone());
        assert_eq!(slow.is_ok(), fast.is_ok(), "{candidate:?}");
        if let (Ok(slow), Ok(fast)) = (slow, fast) {
            assert_eq!(slow.canonical_path(), fast.canonical_path());
        }
    }
    assert!(super::open_mobile_git_read_root(&path(&protected), roots.clone()).is_err());
    assert!(super::open_mobile_git_read_root(&path(&outside), roots.clone()).is_err());
    assert!(super::open_mobile_git_read_root(&path(&missing), roots.clone()).is_err());
    // Alternate the order to reduce warm-cache bias; do not assert timing.
    let mut legacy = std::time::Duration::ZERO;
    let mut fast = std::time::Duration::ZERO;
    let candidate = path(&registered);
    for i in 0..8 {
        for use_fast in [i % 2 == 0, i % 2 != 0] {
            let start = std::time::Instant::now();
            if use_fast {
                super::open_mobile_git_read_root(&candidate, roots.clone()).unwrap();
                fast += start.elapsed();
            } else {
                super::open_validated_mobile_workspace_root(&candidate, roots.clone()).unwrap();
                legacy += start.elapsed();
            }
        }
    }
    eprintln!("Git status root validation ({} registered paths, 8 iterations): legacy {:?}, exact {:?}",
        roots.len(), legacy / 8, fast / 8);
}

#[test]
fn mobile_roots_reject_protected_workspace_metadata() {
    let workspace = tempfile::tempdir().unwrap();
    let metadata = workspace.path().join(".git");
    std::fs::create_dir(&metadata).unwrap();

    let error =
        validated_mobile_workspace_root(&metadata, vec![workspace.path().to_path_buf()])
            .unwrap_err();

    assert!(
        error
            .wire_message()
            .contains("protected workspace metadata")
    );
}

#[test]
fn absolute_files_use_the_most_specific_known_workspace() {
    let directory = tempfile::tempdir().unwrap();
    let parent = directory.path().join("workspace");
    let nested = parent.join("packages/app");
    let file = nested.join("lib/main.dart");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"void main() {}").unwrap();
    let nested_canonical = dunce::canonicalize(&nested).unwrap();

    let (root, relative) = absolute_workspace_file_target(
        &file.to_string_lossy(),
        vec![
            parent.to_string_lossy().into_owned(),
            nested.to_string_lossy().into_owned(),
        ],
    )
    .unwrap();

    assert_eq!(root.canonical_path(), nested_canonical);
    assert_eq!(relative, Path::new("lib/main.dart").to_string_lossy());
}

#[test]
fn absolute_files_outside_known_workspaces_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let workspace = directory.path().join("workspace");
    let outside = directory.path().join("outside.txt");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(&outside, b"outside").unwrap();

    let result = absolute_workspace_file_target(
        &outside.to_string_lossy(),
        vec![workspace.to_string_lossy().into_owned()],
    );

    assert!(result.is_err());
}
