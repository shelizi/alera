use super::remove_unused;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const CURRENT: &str = "aaaaaaaaaaaaaaaa";
const USED: &str = "bbbbbbbbbbbbbbbb";
const OLD: &str = "cccccccccccccccc";
const FOREIGN: &str = "dddddddddddddddd";

fn build(root: &Path, name: &str, files: &[&str]) -> PathBuf {
    let folder = root.join("agent-command-wrappers").join("codex").join(name);
    fs::create_dir_all(&folder).unwrap();
    for file in files {
        fs::write(folder.join(file), "x").unwrap();
    }
    folder
}

#[test]
fn only_unused_builds_go_and_nothing_unknown_is_touched() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let current = build(root, CURRENT, &["codex.exe"]);
    let used = build(root, USED, &["codex.exe"]);
    let temporary = "550e8400-e29b-41d4-a716-446655440000.tmp";
    let old = build(root, OLD, &["codex.exe", "codex.cmd", temporary]);
    let foreign = build(root, FOREIGN, &["codex.exe", "notes.txt"]);
    let other = build(root, "not-a-build", &["codex.exe"]);
    let loose = build(root, "", &["codex.cmd"]);
    let in_use = HashSet::from([USED.to_owned()]);
    assert_eq!(remove_unused(root, CURRENT, &in_use), 1);
    assert!(!old.exists());
    for kept in [current, used, other] {
        assert!(kept.join("codex.exe").is_file());
    }
    assert!(foreign.join("codex.exe").is_file() && foreign.join("notes.txt").is_file());
    assert!(loose.join("codex.cmd").is_file());
}

#[test]
fn a_link_is_never_followed() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("codex.exe"), "keep").unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("agent-command-wrappers").join("codex")).unwrap();
    let link = root.join("agent-command-wrappers").join("codex").join(OLD);
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.path(), &link).unwrap();
    // A junction needs no rights of its own, unlike a symbolic link.
    #[cfg(windows)]
    assert!(alera_core::child_process::windowless_command("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(outside.path())
        .status()
        .unwrap()
        .success());
    assert_eq!(remove_unused(root, CURRENT, &HashSet::new()), 0);
    assert!(outside.path().join("codex.exe").is_file());
}
