use super::*;
use std::collections::HashSet;

const PNG_HEADER: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR";

fn temp_dir(prefix: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(prefix).tempdir().unwrap()
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[test]
fn sanitizes_traversal_bidi_reserved_unicode_and_duplicate_names() {
    let mut used = HashSet::new();
    assert_eq!(
        sanitize_peer_filename("../../etc/passwd", &mut used),
        "passwd"
    );
    assert_eq!(
        sanitize_peer_filename(r"C:\secret\..\CON.txt", &mut used),
        "_CON.txt"
    );
    assert_eq!(sanitize_peer_filename("...", &mut used), "file");
    assert_eq!(sanitize_peer_filename("file", &mut used), "file-2");
    assert_eq!(
        sanitize_peer_filename("a\u{202e}b:c*d?.png ", &mut used),
        "a-b-c-d-.png"
    );
    assert_eq!(
        sanitize_peer_filename("測試截圖.png", &mut used),
        "測試截圖.png"
    );
    assert_eq!(
        sanitize_peer_filename("測試截圖.png", &mut used),
        "測試截圖-2.png"
    );
    let long = format!("{}.png", "圖".repeat(120));
    let capped = sanitize_peer_filename(&long, &mut used);
    assert!(capped.ends_with(".png"));
    assert!(capped.chars().count() <= MAX_FILE_NAME_CHARS);
}

#[test]
fn rejects_secret_filenames_and_paths_while_allowing_temp_and_upload_roots() {
    assert!(is_secret_peer_file(".env", None, None));
    assert!(is_secret_peer_file(".env.local", None, None));
    assert!(is_secret_peer_file("prod.env", None, None));
    assert!(is_secret_peer_file("id_ed25519", None, None));
    assert!(is_secret_peer_file("server.pem", None, None));
    assert!(is_secret_peer_file("my-secret-notes.txt", None, None));
    assert!(is_secret_peer_file("api_key.json", None, None));
    assert!(is_secret_peer_file("git-credentials", None, None));
    assert!(is_secret_peer_file(
        "config",
        Some(Path::new("C:/repo/.git/config")),
        None
    ));
    assert!(!is_secret_peer_file(
        "screenshot.png",
        Some(Path::new("C:/Users/me/AppData/Local/Temp/screenshot.png")),
        Some(Path::new("C:/Users/me/AppData/Local/Temp"))
    ));
    assert!(is_secret_peer_file(
        "screenshot.png",
        Some(Path::new("C:/Users/me/AppData/Local/Other/screenshot.png")),
        None
    ));
}

#[test]
fn writes_chunks_verifies_sha256_and_checks_image_magic_bytes() {
    let dir = temp_dir("peer-files-test-");
    let assignment = uuid::Uuid::new_v4().to_string();
    let message = uuid::Uuid::new_v4().to_string();
    let file_id = uuid::Uuid::new_v4().to_string();
    let mut payload = PNG_HEADER.to_vec();
    payload.extend_from_slice(&vec![0x42u8; 1024]);
    let digest = sha256_hex(&payload);
    let split = 200;

    // Out-of-order first chunk is rejected.
    assert_eq!(
        write_peer_chunk_and_maybe_finalize(IncomingChunk {
            runtime_dir: dir.path(),
            assignment_id: &assignment,
            message_id: &message,
            file_id: &file_id,
            safe_name: "shot.png",
            expected_size: payload.len() as u64,
            expected_sha256: &digest,
            db_received: 0,
            offset: split as u64,
            bytes: &payload[split..],
        }),
        Err("offset_mismatch")
    );

    let first = write_peer_chunk_and_maybe_finalize(IncomingChunk {
        runtime_dir: dir.path(),
        assignment_id: &assignment,
        message_id: &message,
        file_id: &file_id,
        safe_name: "shot.png",
        expected_size: payload.len() as u64,
        expected_sha256: &digest,
        db_received: 0,
        offset: 0,
        bytes: &payload[..split],
    })
    .unwrap();
    assert!(!first.ready);
    assert_eq!(first.received_bytes, split as u64);

    // Repeating the last chunk with matching bytes is idempotent.
    let dup = write_peer_chunk_and_maybe_finalize(IncomingChunk {
        runtime_dir: dir.path(),
        assignment_id: &assignment,
        message_id: &message,
        file_id: &file_id,
        safe_name: "shot.png",
        expected_size: payload.len() as u64,
        expected_sha256: &digest,
        db_received: split as u64,
        offset: 0,
        bytes: &payload[..split],
    })
    .unwrap();
    assert_eq!(dup.received_bytes, split as u64);

    let done = write_peer_chunk_and_maybe_finalize(IncomingChunk {
        runtime_dir: dir.path(),
        assignment_id: &assignment,
        message_id: &message,
        file_id: &file_id,
        safe_name: "shot.png",
        expected_size: payload.len() as u64,
        expected_sha256: &digest,
        db_received: split as u64,
        offset: split as u64,
        bytes: &payload[split..],
    })
    .unwrap();
    assert!(done.ready);
    assert!(done.is_image);
    assert_eq!(std::fs::read(done.abs_path.unwrap()).unwrap(), payload);

    // Spoofed extension fails magic-byte check, so image=false even when hash matches.
    let bad_png_id = uuid::Uuid::new_v4().to_string();
    let text = b"not actually a png".to_vec();
    let bad_done = write_peer_chunk_and_maybe_finalize(IncomingChunk {
        runtime_dir: dir.path(),
        assignment_id: &assignment,
        message_id: &message,
        file_id: &bad_png_id,
        safe_name: "fake.png",
        expected_size: text.len() as u64,
        expected_sha256: &sha256_hex(&text),
        db_received: 0,
        offset: 0,
        bytes: &text,
    })
    .unwrap();
    assert!(bad_done.ready);
    assert!(!bad_done.is_image);

    // Hash mismatch removes the .part file and returns hash_mismatch.
    let mismatch_id = uuid::Uuid::new_v4().to_string();
    let wrong_hash = sha256_hex(b"other");
    assert_eq!(
        write_peer_chunk_and_maybe_finalize(IncomingChunk {
            runtime_dir: dir.path(),
            assignment_id: &assignment,
            message_id: &message,
            file_id: &mismatch_id,
            safe_name: "notes.txt",
            expected_size: 5,
            expected_sha256: &wrong_hash,
            db_received: 0,
            offset: 0,
            bytes: b"hello",
        }),
        Err("hash_mismatch")
    );
    let (_, msg_dir) = peer_message_dir(dir.path(), &assignment, &message, false).unwrap();
    assert!(!msg_dir.join(part_name(&mismatch_id)).exists());

    // Cleanup removes only the targeted assignment directory.
    delete_peer_assignment_dir(dir.path(), &assignment);
    assert!(!dir
        .path()
        .join(PEER_FILES_DIR_NAME)
        .join(&assignment)
        .exists());
}

#[test]
fn rejects_empty_oversized_and_bad_id_inputs() {
    let dir = temp_dir("peer-files-limit-");
    let _assignment = uuid::Uuid::new_v4().to_string();
    let message = uuid::Uuid::new_v4().to_string();
    let file_id = uuid::Uuid::new_v4().to_string();
    assert_eq!(
        write_peer_chunk_and_maybe_finalize(IncomingChunk {
            runtime_dir: dir.path(),
            assignment_id: "../escape",
            message_id: &message,
            file_id: &file_id,
            safe_name: "a.txt",
            expected_size: 1,
            expected_sha256: &sha256_hex(b"a"),
            db_received: 0,
            offset: 0,
            bytes: b"a",
        }),
        Err("invalid_request")
    );
    let empty_path = dir.path().join("empty.txt");
    std::fs::write(&empty_path, b"").unwrap();
    assert_eq!(
        prepare_outgoing_peer_file("empty.txt", &empty_path, Some(dir.path())),
        Err("empty_file")
    );
    let ok_path = dir.path().join("ok.txt");
    std::fs::write(&ok_path, b"hello").unwrap();
    let prepared = prepare_outgoing_peer_file("ok.txt", &ok_path, Some(dir.path())).unwrap();
    assert_eq!(prepared.size, 5);
    assert_eq!(prepared.sha256, sha256_hex(b"hello"));
    assert_eq!(
        read_outgoing_peer_chunk("ok.txt", &ok_path, Some(dir.path()), 6, 0),
        Err("file_changed")
    );
}

#[test]
fn a_chosen_name_never_reaches_an_unfinished_file() {
    let dir = temp_dir("peer-files-part-");
    let assignment = uuid::Uuid::new_v4().to_string();
    let message = uuid::Uuid::new_v4().to_string();
    let (first, second) = (
        uuid::Uuid::new_v4().to_string(),
        uuid::Uuid::new_v4().to_string(),
    );
    let mut used = HashSet::new();
    let name = sanitize_peer_filename(&part_name(&second), &mut used);
    assert_ne!(name, part_name(&second));
    let send = |file_id: &str, safe_name: &str, bytes: &[u8]| {
        write_peer_chunk_and_maybe_finalize(IncomingChunk {
            runtime_dir: dir.path(),
            assignment_id: &assignment,
            message_id: &message,
            file_id,
            safe_name,
            expected_size: bytes.len() as u64,
            expected_sha256: &sha256_hex(bytes),
            db_received: 0,
            offset: 0,
            bytes,
        })
        .unwrap()
    };
    // The plain form is what the unfinished file was called before.
    for name in [name, format!("{second}.part")] {
        let kept = send(&first, &name, b"checked").abs_path.unwrap();
        send(&second, &format!("other-{name}"), b"something else");
        assert_eq!(std::fs::read(&kept).unwrap(), b"checked");
        delete_peer_assignment_dir(dir.path(), &assignment);
    }
}

#[test]
fn names_fit_every_system_and_never_name_a_device() {
    for (raw, safe) in [
        ("CON .txt", "_CON.txt"),
        ("com\u{b9}.log", "_com\u{b9}.log"),
        ("conin$", "_conin$"),
        ("console.txt", "console.txt"),
    ] {
        assert_eq!(sanitize_peer_filename(raw, &mut HashSet::new()), safe);
    }
    let mut used = HashSet::new();
    assert_eq!(
        sanitize_peer_filename("\u{c9}t\u{e9}.png", &mut used),
        "\u{c9}t\u{e9}.png"
    );
    assert_eq!(
        sanitize_peer_filename("\u{e9}t\u{e9}.png", &mut used),
        "\u{e9}t\u{e9}-2.png"
    );
    let long = format!("{}.png", "\u{1f600}".repeat(120));
    for end in ["\u{1f600}.png", "-2.png", "-3.png"] {
        let name = sanitize_peer_filename(&long, &mut used);
        assert!(name.ends_with(end), "{name}");
        assert!(name.len() <= MAX_FILE_NAME_BYTES);
        assert!(name.chars().count() <= MAX_FILE_NAME_CHARS);
    }
}

#[test]
fn a_file_finished_before_a_restart_is_taken_and_a_lost_part_begins_again() {
    let dir = temp_dir("peer-files-restart-");
    let assignment = uuid::Uuid::new_v4().to_string();
    let message = uuid::Uuid::new_v4().to_string();
    let file_id = uuid::Uuid::new_v4().to_string();
    let payload = b"hello from there";
    let digest = sha256_hex(payload);
    let send = |db_received: u64, offset: usize, end: usize| {
        write_peer_chunk_and_maybe_finalize(IncomingChunk {
            runtime_dir: dir.path(),
            assignment_id: &assignment,
            message_id: &message,
            file_id: &file_id,
            safe_name: "note.txt",
            expected_size: payload.len() as u64,
            expected_sha256: &digest,
            db_received,
            offset: offset as u64,
            bytes: &payload[offset..end],
        })
    };
    assert_eq!(send(5, 5, 9), Err(PART_LOST));
    assert_eq!(send(0, 0, 5).unwrap().received_bytes, 5);
    // Fewer bytes on the disk than the database knows of.
    assert_eq!(send(9, 9, payload.len()), Err(PART_LOST));
    let done = send(5, 5, payload.len()).unwrap();
    assert!(done.ready);
    // The database still knows only the first part.
    assert_eq!(send(5, 5, payload.len()).unwrap(), done);
    std::fs::write(done.abs_path.unwrap(), b"something else..").unwrap();
    assert_eq!(send(5, 5, payload.len()), Err("invalid_storage_path"));
}

#[test]
fn one_part_of_a_file_fits_into_the_queue_of_the_relay() {
    use base64::Engine as _;
    let dir = temp_dir("peer-files-queue-");
    let path = dir.path().join("large.bin");
    let size = 2 * OUTGOING_CHUNK_BYTES as u64;
    std::fs::write(&path, vec![7u8; size as usize]).unwrap();
    let path = dunce::canonicalize(&path).unwrap();
    let part = read_outgoing_peer_chunk("large.bin", &path, Some(dir.path()), size, 0).unwrap();
    assert_eq!(part.len(), OUTGOING_CHUNK_BYTES);
    let data = base64::engine::general_purpose::STANDARD.encode(part);
    let request = serde_json::json!({"id":u64::MAX,"type":"peer.file","payload":{
        "commandId":uuid::Uuid::new_v4().to_string(),"fileId":uuid::Uuid::new_v4().to_string(),
        "offset":u64::MAX,"data":data}});
    // `QUEUE` less `HOST_QUEUE_RESERVE` in `cloud/src/mobile_relay.rs`.
    let sealed = request.to_string().len() + 64;
    assert!(crate::terminal_host::relay_wire::fragment_count(sealed) <= 10);
}

#[cfg(unix)]
#[test]
fn a_part_is_not_read_through_a_folder_that_became_a_link() {
    let dir = temp_dir("peer-files-moved-");
    let real = dunce::canonicalize(dir.path()).unwrap();
    let (first, other) = (real.join("first"), real.join("other"));
    for folder in [&first, &other] {
        std::fs::create_dir(folder).unwrap();
        std::fs::write(folder.join("a.txt"), b"hello").unwrap();
    }
    let path = first.join("a.txt");
    assert!(read_outgoing_peer_chunk("a.txt", &path, None, 5, 0).is_ok());
    std::fs::remove_dir_all(&first).unwrap();
    std::os::unix::fs::symlink(&other, &first).unwrap();
    assert_eq!(
        read_outgoing_peer_chunk("a.txt", &path, None, 5, 0),
        Err("file_changed")
    );
}
