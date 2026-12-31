use super::*;

fn folders() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    for name in ["work", "outside"] {
        std::fs::create_dir(root.join(name)).unwrap();
        std::fs::write(root.join(name).join("result.txt"), name).unwrap();
    }
    (dir, root)
}

#[test]
fn a_file_is_told_by_what_was_opened() {
    let (_dir, root) = folders();
    let [here, there] = ["work", "outside"].map(|name| root.join(name).join("result.txt"));
    let file = File::open(&here).unwrap();
    assert!(lies_at(&file, &here));
    assert!(!lies_at(&file, &there));
    assert_eq!(identity(&file), identity_at(&here));
    assert_ne!(identity(&file), identity_at(&there));
}

/// The path was checked as `work/result.txt`, and then `work` became a link.
#[test]
fn a_folder_that_became_a_link_is_noticed() {
    let (_dir, root) = folders();
    let checked = root.join("work").join("result.txt");
    std::fs::rename(root.join("work"), root.join("moved")).unwrap();
    link(&root.join("outside"), &root.join("work"));
    let file = File::open(&checked).unwrap();
    assert!(!lies_at(&file, &checked));
}

#[cfg(unix)]
fn link(target: &Path, at: &Path) {
    std::os::unix::fs::symlink(target, at).unwrap();
}

/// A junction needs no rights, unlike a symbolic link.
#[cfg(windows)]
fn link(target: &Path, at: &Path) {
    let made = alera_core::child_process::windowless_command("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(at)
        .arg(target)
        .output()
        .unwrap();
    assert!(made.status.success());
}
