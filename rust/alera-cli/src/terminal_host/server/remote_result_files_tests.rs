use super::*;

#[test]
fn programs_and_scripts_are_told_apart_whatever_their_name() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, content: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        path
    };
    for name in ["a.lnk", "b.Bat", "c.url", "d.sh"] {
        assert!(is_runnable(&file(name, b"text")), "{name}");
    }
    assert!(is_runnable(&file("photo.png", b"MZ\x90\x00")));
    assert!(is_runnable(&file("tool", b"#!/bin/sh\n")));
    assert!(!is_runnable(&file("notes.txt", b"text")));
}

#[test]
fn cleanup_deletes_nothing_behind_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let work = elsewhere
        .path()
        .join(PEER_FILES_DIR_NAME)
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&work).unwrap();
    // Without a whole file and older than a day, it would go.
    let part = work.join(".x.part");
    std::fs::write(&part, "part").unwrap();
    let old = SystemTime::now() - Duration::from_secs(60 * 60 * 48);
    let file = std::fs::OpenOptions::new().write(true).open(&part).unwrap();
    file.set_modified(old).unwrap();
    drop(file);
    let received = dir.path().join(RECEIVED_DIR_NAME);
    std::fs::create_dir(&received).unwrap();
    link(elsewhere.path(), &received.join("computer"));
    cleanup_received(dir.path());
    assert!(part.exists());

    // The same folder without the link is cleaned.
    let real = received.join("real").join(PEER_FILES_DIR_NAME);
    let here = real.join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&here).unwrap();
    std::fs::write(here.join(".x.part"), "part").unwrap();
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(here.join(".x.part"))
        .unwrap();
    file.set_modified(old).unwrap();
    drop(file);
    cleanup_received(dir.path());
    assert!(!here.exists());
}

#[cfg(unix)]
fn link(target: &Path, at: &Path) {
    std::os::unix::fs::symlink(target, at).unwrap();
}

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
