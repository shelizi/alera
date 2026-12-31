use super::*;

#[test]
fn prompt_attachment_reads_are_limited_to_runtime_upload_stores() {
    let runtime = tempfile::tempdir().unwrap();
    let files = runtime.path().join("prompt-files");
    let outside = runtime.path().join("outside");
    std::fs::create_dir_all(&files).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let attachment = files.join("attachment.txt");
    let unrelated = outside.join("private.txt");
    std::fs::write(&attachment, b"attachment").unwrap();
    std::fs::write(&unrelated, b"private").unwrap();

    let attachment = dunce::canonicalize(attachment).unwrap();
    let unrelated = dunce::canonicalize(unrelated).unwrap();
    assert!(prompt_attachment_root(runtime.path(), &attachment).is_ok());
    assert!(prompt_attachment_root(runtime.path(), &unrelated).is_err());
}
