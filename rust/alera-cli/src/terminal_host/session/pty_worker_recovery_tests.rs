use super::*;

#[test]
fn worker_record_preserves_optional_precise_shell_marker_and_old_schema() {
    let old = serde_json::json!({
        "schemaVersion": SCHEMA_VERSION,
        "sessionId": "s",
        "workspaceId": "w",
        "tabId": "t",
        "workingDirectory": ".",
        "workerPid": 12,
        "workerStartTime": 1000,
        "shellPid": 13,
        "port": 1234,
        "token": "00000000-0000-0000-0000-000000000000"
    });
    let mut record: WorkerRecord = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(record.shell_creation_filetime, None);
    assert!(!record.answers_startup_query);
    assert_eq!(serde_json::to_value(&record).unwrap(), old);
    // Keep the entire 64-bit FILETIME, including the subsecond bits.
    record.shell_creation_filetime = Some(133_500_000_000_000_123);
    let value = serde_json::to_value(&record).unwrap();
    assert_eq!(
        value["shellCreationFiletime"].as_u64(),
        record.shell_creation_filetime
    );
    let restored: WorkerRecord = serde_json::from_value(value).unwrap();
    assert_eq!(restored.schema_version, SCHEMA_VERSION);
    assert_eq!(
        restored.shell_creation_filetime,
        record.shell_creation_filetime
    );
    assert_eq!(restored.worker_start_time, 1000);
    assert_eq!(restored.shell_pid, 13);
}

#[test]
fn expired_worker_identity_is_replaceable_but_a_live_worker_is_not() {
    let this = seal_shell_process(std::process::id()).expect("test process is alive");
    let mut record = WorkerRecord {
        schema_version: SCHEMA_VERSION,
        session_id: "s".into(),
        workspace_id: "w".into(),
        tab_id: "t".into(),
        working_directory: String::new(),
        worker_pid: this.pid,
        worker_start_time: this.start_time,
        shell_pid: this.pid,
        shell_creation_filetime: None,
        answers_startup_query: false,
        codex_wrapper: None,
        port: 1234,
        token: uuid::Uuid::new_v4().to_string(),
    };
    assert!(
        !wait_for_worker_shutdown_for(&record, Duration::from_millis(1)),
        "the still-living sealed process must not be replaced"
    );
    record.worker_start_time += 1;
    assert!(
        wait_for_worker_shutdown_for(&record, Duration::from_millis(1)),
        "a recycled/dead identity may be replaced"
    );
}

#[cfg(unix)]
#[test]
fn an_exited_worker_that_is_not_reaped_may_be_replaced() {
    let mut child = alera_core::child_process::windowless_command("/bin/sh")
        .args(["-c", "read line"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let sealed = seal_shell_process(child.id()).unwrap();
    let record = WorkerRecord {
        schema_version: SCHEMA_VERSION,
        session_id: "s".into(),
        workspace_id: "w".into(),
        tab_id: "t".into(),
        working_directory: String::new(),
        worker_pid: sealed.pid,
        worker_start_time: sealed.start_time,
        shell_pid: sealed.pid,
        shell_creation_filetime: None,
        answers_startup_query: false,
        codex_wrapper: None,
        port: 1234,
        token: uuid::Uuid::new_v4().to_string(),
    };
    assert!(!wait_for_worker_shutdown_for(
        &record,
        Duration::from_millis(1)
    ));

    drop(child.stdin.take());
    assert!(wait_for_worker_shutdown_for(
        &record,
        Duration::from_secs(5)
    ));
    child.wait().unwrap();
}

#[test]
fn initial_worker_attachment_requires_authenticated_host_confirmation() {
    let attached = Arc::new(AtomicBool::new(false));
    let record = WorkerRecord {
        schema_version: SCHEMA_VERSION,
        session_id: "s".into(),
        workspace_id: "w".into(),
        tab_id: "t".into(),
        working_directory: String::new(),
        worker_pid: std::process::id(),
        worker_start_time: 1,
        shell_pid: 1234,
        shell_creation_filetime: None,
        answers_startup_query: false,
        codex_wrapper: None,
        port: 1234,
        token: uuid::Uuid::new_v4().to_string(),
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let attached_for_server = Arc::clone(&attached);
    let record_for_server = record.clone();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve_client(
            stream,
            record_for_server,
            Arc::new(Mutex::new(OutputTail {
                end: 0,
                limit: 1024,
                tail: VecDeque::new(),
                socket: None,
                generation: 0,
            })),
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(None)),
            attached_for_server,
        );
    });
    let mut client = TcpStream::connect(address).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    write_frame(
        &mut client,
        b'A',
        &serde_json::to_vec(&AuthRequest {
            session_id: record.session_id,
            token: record.token,
            resume_cursor: 0,
        })
        .unwrap(),
    )
    .unwrap();
    let mut response = [0; 13];
    client.read_exact(&mut response).unwrap();
    assert_eq!(response[0], b'R');
    assert!(
        !attached.load(Ordering::Acquire),
        "replaying the authentication greeting alone must not release the worker"
    );
    write_frame(&mut client, b'H', &[]).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !attached.load(Ordering::Acquire) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        attached.load(Ordering::Acquire),
        "the authenticated Host confirmation must release worker startup"
    );
    client.shutdown(Shutdown::Both).unwrap();
    server.join().unwrap();
}

#[test]
fn recovery_server_reconnects_replays_and_removes_idle_listener() {
    let sandbox = tempfile::tempdir().unwrap();
    let worker = WorkerRecoveryServer::start(
        sandbox.path(),
        "session",
        "workspace",
        "tab",
        sandbox.path().to_str().unwrap(),
        std::process::id(),
        None,
        100,
        64 * 1024,
        Arc::new(Mutex::new(None)),
        Arc::new(Mutex::new(None)),
        String::new(),
    )
    .unwrap();
    let manifest = manifest_path(sandbox.path(), "session");
    let record = read_record(&manifest).unwrap().unwrap();
    let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), record.port);
    worker.output().forward(b"initial");

    let attach = |cursor: u64| {
        let mut client = TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        write_frame(
            &mut client,
            b'A',
            &serde_json::to_vec(&AuthRequest {
                session_id: record.session_id.clone(),
                token: record.token.clone(),
                resume_cursor: cursor,
            })
            .unwrap(),
        )
        .unwrap();
        let mut response = [0; 13];
        client.read_exact(&mut response).unwrap();
        assert_eq!(response[0], b'R');
        assert_eq!(
            u64::from_le_bytes(response[5..].try_into().unwrap()),
            cursor
        );
        client
    };

    let mut first = attach(100);
    let mut replay = [0; 7];
    first.read_exact(&mut replay).unwrap();
    assert_eq!(&replay, b"initial");
    write_frame(&mut first, b'H', &[]).unwrap();
    worker.wait_for_initial_host_attachment();
    assert!(worker.initial_host_attached.load(Ordering::Acquire));

    first.shutdown(Shutdown::Both).unwrap();
    worker.output().forward(b"missed");
    let mut second = attach(107);
    let mut replay = [0; 6];
    second.read_exact(&mut replay).unwrap();
    assert_eq!(&replay, b"missed");
    second.shutdown(Shutdown::Both).unwrap();
    drop(second);
    drop(first);

    drop(worker);
    assert!(read_record(&manifest).unwrap().is_none());
    assert!(TcpStream::connect_timeout(&address, Duration::from_millis(250)).is_err());
}

#[cfg(unix)]
#[test]
fn unix_reconnect_manifest_requires_private_owner_and_permissions() {
    use std::os::unix::fs::{symlink, PermissionsExt};

    let dir = tempfile::tempdir().unwrap();
    let registry = dir.path().join("workers");
    prepare_private_runtime_directory(&registry).unwrap();
    verify_unix_registry_path(&registry, true).unwrap();

    let manifest = registry.join("session.json");
    create_private_runtime_file(&manifest).unwrap();
    verify_unix_registry_path(&manifest, false).unwrap();

    std::fs::set_permissions(&manifest, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        verify_unix_registry_path(&manifest, false)
            .unwrap_err()
            .kind(),
        io::ErrorKind::PermissionDenied
    );

    std::fs::set_permissions(&manifest, std::fs::Permissions::from_mode(0o600)).unwrap();
    let link = registry.join("malicious.json");
    symlink(&manifest, &link).unwrap();
    assert_eq!(
        verify_unix_registry_path(&link, false).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
}

#[test]
fn reconnect_client_threads_are_bounded_and_slots_released() {
    let slots = Arc::new(ClientSlots::default());
    let permits: Vec<ClientPermit> = (0..MAX_CLIENT_CONNECTIONS)
        .map(|_| slots.try_acquire().expect("available slot"))
        .collect();
    assert!(
        slots.try_acquire().is_none(),
        "extra client must not spawn a thread"
    );
    drop(permits);
    assert_eq!(slots.0.load(Ordering::Acquire), 0);
    assert!(
        slots.try_acquire().is_some(),
        "disconnected clients release slots"
    );
}

#[test]
fn reconnect_output_tail_is_bounded_and_replays_at_absolute_cursor() {
    let mut buffer = OutputTail {
        end: 100,
        limit: 5,
        tail: VecDeque::new(),
        socket: None,
        generation: 0,
    };
    buffer.push(b"abcdef");
    assert_eq!(buffer.end, 106);
    assert_eq!(buffer.replay_from(103), (103, b"def".to_vec()));
    assert_eq!(buffer.replay_from(100), (101, b"bcdef".to_vec()));
    buffer.push(b"XY");
    assert_eq!(buffer.replay_from(106), (106, b"XY".to_vec()));
    assert_eq!(buffer.tail.len(), 5);
}

/// Reconnects like a replacement Host and returns what it would show.
#[cfg(windows)]
fn output_after_reconnect(
    worker_counts_query: bool,
    worker_output: &[u8],
    history: &[u8],
) -> (String, bool) {
    let sandbox = tempfile::tempdir().unwrap();
    let worker = WorkerRecoveryServer::start(
        sandbox.path(),
        "session",
        "workspace",
        "tab",
        sandbox.path().to_str().unwrap(),
        std::process::id(),
        None,
        0,
        64 * 1024,
        Arc::new(Mutex::new(None)),
        Arc::new(Mutex::new(None)),
        String::new(),
    )
    .unwrap();
    let manifest = manifest_path(sandbox.path(), "session");
    let mut record = read_record(&manifest).unwrap().unwrap();
    assert!(record.answers_startup_query);
    if worker_counts_query {
        record.answers_startup_query = false;
        std::fs::write(&manifest, serde_json::to_vec(&record).unwrap()).unwrap();
    }
    worker.output().forward(worker_output);

    let cursor = history.len() as u64;
    let mut host = attach_existing(sandbox.path(), "session", "tab", cursor, history)
        .unwrap()
        .expect("the test process is a live worker");
    assert_eq!(host.replay_start_cursor, cursor);
    write_frame(&mut host.stream, b'H', &[]).unwrap();
    worker.wait_for_initial_host_attachment();
    worker.finish(|| true);
    drop(worker);
    let mut output = host.unread_output;
    host.stream.read_to_end(&mut output).unwrap();
    (
        String::from_utf8(output).unwrap(),
        host.startup_query_settled,
    )
}

#[cfg(windows)]
#[test]
fn a_replacement_host_never_repeats_the_end_of_the_screen() {
    let screen = b"\x1b[2JPS project> \x1b[?25h";
    let old_worker = [b"\x1b[6n".as_slice(), screen, b"later"].concat();
    assert_eq!(
        output_after_reconnect(true, &old_worker, screen),
        ("later".into(), true)
    );
    // The Host before this one already repeated the bytes and saved them.
    let long = "a line of output\r\n".repeat(400);
    let old_worker = [b"\x1b[6n".as_slice(), screen, long.as_bytes(), b"later"].concat();
    let repeated = [screen.as_slice(), b"?25h", long.as_bytes()].concat();
    assert_eq!(
        output_after_reconnect(true, &old_worker, &repeated),
        ("later".into(), true)
    );
    // A current Worker has removed the query before it counted anything.
    let worker = [screen.as_slice(), b"later"].concat();
    assert_eq!(
        output_after_reconnect(false, &worker, screen),
        ("later".into(), true)
    );
}

#[test]
fn manifest_paths_do_not_interpret_session_id_as_paths() {
    let root = Path::new("C:/alera");
    let path = manifest_path(root, "../C:../\\escape");
    assert_eq!(path.parent().unwrap(), root.join("pty-workers"));
    assert_eq!(path.extension().unwrap(), "json");
}

#[test]
fn worker_registry_temp_file_keeps_atomic_rename_in_the_same_directory_without_max_path_bloat() {
    // The original registry file stays recognizable by its hashed session ID,
    // but its temporary path must not append another full UUID to that hash.
    let runtime = Path::new("C:/").join("nested".repeat(25));
    let registry = manifest_path(&runtime, "original-native-session");
    let old_temp = registry.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let new_temp = temporary_manifest_path(&registry);
    let second_temp = temporary_manifest_path(&registry);

    assert!(old_temp.to_string_lossy().len() >= 260);
    assert!(new_temp.to_string_lossy().len() < 260);
    assert!(new_temp.to_string_lossy().len() + 30 < old_temp.to_string_lossy().len());
    assert_eq!(
        new_temp.parent(),
        registry.parent(),
        "atomic rename must remain on one volume"
    );
    assert_eq!(new_temp.extension().unwrap(), "tmp");
    assert_ne!(
        new_temp, second_temp,
        "independent retries must never share a temporary file"
    );
}
#[cfg(windows)]
#[test]
fn deep_windows_worker_registry_temp_can_be_privately_published() {
    let sandbox = tempfile::tempdir().unwrap();
    // One valid directory component; the final manifest fits normal Windows
    // paths while the old <hash>.<uuid>.tmp would cross MAX_PATH.
    let runtime = sandbox.path().join("deep".repeat(31));
    let registry = manifest_path(&runtime, "isolated-worker-session");
    let old_temp = registry.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    assert!(old_temp.to_string_lossy().len() >= 260);

    let directory = registry.parent().unwrap();
    prepare_private_runtime_directory(directory).unwrap();
    acl::protect_path(directory, true).unwrap();

    let temporary = temporary_manifest_path(&registry);
    let mut file = create_private_runtime_file(&temporary).unwrap();
    file.write_all(b"synthetic worker registry").unwrap();
    file.sync_all().unwrap();
    drop(file);
    acl::protect_path(&temporary, false).unwrap();
    std::fs::rename(&temporary, &registry).unwrap();
    acl::protect_path(&registry, false).unwrap();
    assert_eq!(
        std::fs::read(registry).unwrap(),
        b"synthetic worker registry"
    );
}

#[test]
fn finishing_worker_delivers_late_output_and_closes_without_a_reset() {
    let sandbox = tempfile::tempdir().unwrap();
    let worker = WorkerRecoveryServer::start(
        sandbox.path(),
        "session",
        "workspace",
        "tab",
        sandbox.path().to_str().unwrap(),
        std::process::id(),
        None,
        0,
        64 * 1024,
        Arc::new(Mutex::new(None)),
        Arc::new(Mutex::new(None)),
        String::new(),
    )
    .unwrap();
    let record = read_record(&manifest_path(sandbox.path(), "session"))
        .unwrap()
        .unwrap();
    let mut host = TcpStream::connect((Ipv4Addr::LOCALHOST, record.port)).unwrap();
    host.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let auth = serde_json::to_vec(&AuthRequest {
        session_id: record.session_id,
        token: record.token,
        resume_cursor: 0,
    })
    .unwrap();
    write_frame(&mut host, b'A', &auth).unwrap();
    host.read_exact(&mut [0; 13]).unwrap();
    write_frame(&mut host, b'H', &[]).unwrap();
    worker.wait_for_initial_host_attachment();

    // The shell has exited, and its last output is still on the way.
    let relay = worker.output();
    let output = thread::spawn(move || {
        for _ in 0..4 {
            thread::sleep(Duration::from_millis(30));
            relay.forward(&[b'x'; 8 * 1024]);
        }
    });
    worker.finish(|| output.is_finished());
    drop(worker);

    let mut received = Vec::new();
    host.read_to_end(&mut received).unwrap();
    assert_eq!(received.len(), 4 * 8 * 1024);
}

#[test]
fn finishing_worker_does_not_wait_for_an_idle_background_process() {
    let sandbox = tempfile::tempdir().unwrap();
    let worker = WorkerRecoveryServer::start(
        sandbox.path(),
        "session",
        "workspace",
        "tab",
        "",
        std::process::id(),
        None,
        0,
        64 * 1024,
        Arc::new(Mutex::new(None)),
        Arc::new(Mutex::new(None)),
        String::new(),
    )
    .unwrap();
    let started = Instant::now();
    worker.finish(|| false);
    assert!(started.elapsed() < Duration::from_secs(2));
}
