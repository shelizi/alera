use super::*;

#[test]
fn grok_lock_file_remains_unchanged_after_lock_release() {
    let directory = tempfile::tempdir().unwrap();
    let auth_path = directory.path().join("auth.json");
    let lock_path = auth_lock_path(&auth_path);
    std::fs::write(&lock_path, "existing lock metadata").unwrap();

    let lock = GrokAuthFileLock::acquire(&auth_path).unwrap();
    assert!(lock_path.is_file());
    drop(lock);
    assert_eq!(
        std::fs::read_to_string(lock_path).unwrap(),
        "existing lock metadata"
    );
}
