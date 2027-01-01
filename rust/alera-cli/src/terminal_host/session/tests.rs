use super::*;
use std::io::Write;

#[path = "writer_tests.rs"]
mod writer_tests;

/// A sealed shell that never existed, for the cases that only care that the
/// field is cleared.
fn test_shell() -> ShellProcess {
    ShellProcess::coarse(4242, 1_700_000_000)
}

struct BlockingWriter {
    started_tx: std::sync::mpsc::Sender<()>,
    release_rx: std::sync::mpsc::Receiver<()>,
}

impl Write for BlockingWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.started_tx.send(()).unwrap();
        self.release_rx.recv().unwrap();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct FailingWriter;

impl Write for FailingWriter {
    fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("writer failed"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct RecordingWriter {
    bytes: Arc<std::sync::Mutex<Vec<u8>>>,
}

impl Write for RecordingWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(super) fn test_session() -> Session {
    Session {
        #[cfg(unix)]
        child_reaper: Arc::default(),
        instance_id: next_session_instance_id(),
        initial_agent_prompt_delivered: false,
        other_input: false,
        id: "session-1".to_string(),
        workspace_id: "workspace-1".to_string(),
        tab_id: "tab-1".to_string(),
        verified_history_provider: None,
        recovered: false,
        agent_identity: Default::default(),
        shell_family: None,
        working_directory: "/repo".to_string(),
        clients: HashSet::new(),
        view_leases: HashMap::new(),
        unscoped_clients: HashSet::new(),
        moved_workspace_fence: HashSet::new(),
        driver: SessionDriver::Idle,
        desktop_dims: None,
        current_dims: (80, 24),
        output_paused_clients: HashSet::new(),
        output_resync_pending_clients: HashSet::new(),
        delivered_output_cursors: HashMap::new(),
        output_age: Default::default(),
        stale_output_clients: HashSet::new(),
        buffer: ScrollbackBuffer::new(1024, &[]),
        running: true,
        exit_code: None,
        ended_at: None,
        shell: None,
        master: None,
        input_tx: None,
        killer: None,
        #[cfg(windows)]
        process_job: None,
        #[cfg(windows)]
        worker_process: None,
        #[cfg(windows)]
        conpty_startup_cursor_query: StartupCursorQuery::default(),
        terminated: false,
        checkpoint_gen: 0,
        checkpoint_armed: false,
        last_queued_checkpoint: None,
        portable_history: None,
        portable_prepare: None,
        portable_geometry_revision: 0,
        output_batch: Vec::new(),
        output_batch_gen: 0,
        output_batch_armed: false,
        durable_output_batch: Vec::new(),
        durable_output_batch_gen: 0,
        durable_output_batch_armed: false,
        durable_output_batch_sequence: 0,
        output_stream_bytes: 0,
        title_tracker: TerminalTitleTracker::default(),
        mode_tracker: TerminalModeTracker::default(),
    }
}

#[cfg(windows)]
#[test]
fn conpty_startup_cursor_query_is_detected_once_across_output_chunks() {
    let mut session = test_session();
    let instance_id = session.instance_id();
    let mut receipts = session.capture_test_write_receipts();
    let (data, error) = session.filter_initial_conpty_cursor_query(b"prefix\x1b[".to_vec());
    assert_eq!(data, b"prefix");
    assert!(error.is_none());
    assert!(receipts().is_none());
    let (data, error) = session.filter_initial_conpty_cursor_query(b"6n suffix".to_vec());
    assert_eq!(data, b" suffix");
    assert!(error.is_none());
    let (completion, bytes, deferred) = receipts().unwrap();
    assert!(
        matches!(completion, PtyWriteCompletion::ConPtyStartupCursorResponse {
        session_instance_id
    } if session_instance_id == instance_id)
    );
    assert_eq!(bytes, b"\x1b[1;1R");
    assert!(deferred.is_empty());
    let (data, error) = session.filter_initial_conpty_cursor_query(b"\x1b[6n".to_vec());
    assert_eq!(data, b"\x1b[6n");
    assert!(error.is_none());
    assert!(receipts().is_none());
}

#[cfg(windows)]
#[test]
fn conpty_startup_cursor_query_survives_full_input_queue() {
    let mut session = test_session();
    let mut receipts = session.capture_test_write_receipts();
    for request_id in 0..INPUT_QUEUE_CAPACITY as i64 {
        session
            .queue_write(
                PtyWriteCompletion::ClientRequest {
                    client_id: 1,
                    request_id,
                },
                b"user",
            )
            .unwrap();
    }
    let (data, error) = session.filter_initial_conpty_cursor_query(b"prefix\x1b[".to_vec());
    assert_eq!(data, b"prefix");
    assert!(error.is_none());
    let (data, error) = session.filter_initial_conpty_cursor_query(b"6n suffix".to_vec());
    assert_eq!(data, b"\x1b[6n suffix");
    assert!(error
        .unwrap()
        .wire_message()
        .contains("terminal input queue is full"));
    for _ in 0..INPUT_QUEUE_CAPACITY {
        let (completion, bytes, _) = receipts().unwrap();
        assert!(matches!(
            completion,
            PtyWriteCompletion::ClientRequest { .. }
        ));
        assert_eq!(bytes, b"user");
    }
    // No delayed retry after admission failed, and no later query is eaten.
    let (data, error) = session.filter_initial_conpty_cursor_query(b"\x1b[6n".to_vec());
    assert_eq!(data, b"\x1b[6n");
    assert!(error.is_none());
    assert!(receipts().is_none());
}

#[test]
fn output_batch_coalesces_until_flush() {
    let mut session = test_session();
    session.attach(1);
    assert_eq!(session.append_output(b"ab"), (Some(0), Some(0), None));
    assert_eq!(session.append_output(b"cd"), (None, None, None));
    assert!(session.output_batch_due(0));
    let batch = session.flush_output_batch().expect("batch");
    // Raw bytes, not an encoded payload: whether these go out as a binary
    // frame or as base64 inside JSON is the writer's decision, per client.
    assert_eq!(batch.data, b"abcd");
    assert_eq!(session.output_batch_len(), 0);
    assert!(!session.output_batch_due(0));
    let durable = session.flush_durable_output_batch().expect("durable batch");
    assert_eq!(durable.data, b"abcd");
    assert_eq!(durable.sequence, 0);
}

#[test]
fn owned_output_reuses_reader_allocation_across_independent_flushes() {
    let mut session = test_session();
    session.attach(1);
    let first = vec![0xff; 16 * 1024];
    let first_ptr = first.as_ptr();
    assert_eq!(session.append_owned_output(first), (Some(0), Some(0), None));
    assert_eq!(session.durable_output_batch.as_ptr(), first_ptr);
    let live = session.flush_output_batch().unwrap();
    assert_eq!(live.data, vec![0xff; 16 * 1024]);
    assert!(session.durable_output_batch_due(0));

    let second = vec![0x80; 8 * 1024];
    let second_ptr = second.as_ptr();
    assert_eq!(session.append_owned_output(second), (Some(1), None, None));
    assert_eq!(session.output_batch.as_ptr(), second_ptr);
    let durable = session.flush_durable_output_batch().unwrap();
    assert_eq!(durable.sequence, 0);
    assert_eq!(durable.end_cursor, 24 * 1024);
    assert_eq!(&durable.data[..16 * 1024], &vec![0xff; 16 * 1024]);
    assert_eq!(&durable.data[16 * 1024..], &vec![0x80; 8 * 1024]);
    assert!(session.output_batch_due(1));

    let third = vec![0x00; 4096];
    let third_ptr = third.as_ptr();
    assert_eq!(session.append_owned_output(third), (None, Some(1), None));
    let durable = session.flush_durable_output_batch().unwrap();
    assert_eq!(durable.data.as_ptr(), third_ptr);
    assert_eq!(durable.data, vec![0; 4096]);
    assert_eq!(durable.sequence, 1);
    assert_eq!(durable.end_cursor, 28 * 1024);
    let live = session.flush_output_batch().unwrap();
    assert_eq!(&live.data[..8192], &vec![0x80; 8192]);
    assert_eq!(&live.data[8192..], &vec![0; 4096]);
    assert_eq!(session.output_stream_range(), (27 * 1024, 28 * 1024));
    assert_eq!(session.buffer.to_bytes(), vec![0; 1024]);
}

#[test]
fn owned_output_does_not_retain_disproportionate_reader_capacity() {
    let mut session = test_session();
    session.attach(1);
    let mut data = Vec::with_capacity(1024 * 1024);
    data.extend_from_slice(b"tiny");
    let original = data.as_ptr();
    session.append_owned_output(data);
    assert_ne!(session.durable_output_batch.as_ptr(), original);
    assert_ne!(session.output_batch.as_ptr(), original);
    assert!(session.durable_output_batch.capacity() <= 8);
    assert!(session.output_batch.capacity() <= 8);
    assert_eq!(session.flush_output_batch().unwrap().data, b"tiny");
    assert_eq!(session.flush_durable_output_batch().unwrap().data, b"tiny");
}

#[test]
fn snapshot_encoding_matches_legacy_aligned_tail_across_ring_wrap() {
    use crate::terminal_host::protocol::{decode_bytes, encode_bytes};
    let mut session = test_session();
    session.set_max_bytes(23);
    session.append_output(b"01234567890123456789012");
    session.append_output(b"\xff\x00\x1b[0m\n\xe4\xb8\xad\xf0\x9f\x98\x80tail");
    let original = session.buffer.to_bytes();
    let (first, second) = session.buffer.range_slices(0, original.len());
    assert!(!first.is_empty() && !second.is_empty());
    for cap in 0..=original.len() + 1 {
        let expected = session.buffer.tail(cap);
        for payload in [
            session.attachment_payload(false, cap),
            session.restore_payload(cap),
        ] {
            assert_eq!(payload["snapshotBase64"], encode_bytes(&expected));
            assert_eq!(
                decode_bytes(payload.get("snapshotBase64")).unwrap(),
                expected
            );
        }
    }
    assert_eq!(session.buffer.to_bytes(), original);
}

#[test]
fn mobile_history_pages_attachment_only_encodes_latest_page() {
    use crate::terminal_host::protocol::decode_bytes;
    let mut session = test_session();
    session.set_max_bytes(1024 * 1024);
    session.attach(7);
    let history = b"older output\r\n".repeat(50000);
    session.append_output(&history);
    let full = session.attachment_payload(false, 1024 * 1024);
    let paged = session
        .mobile_paged_attachment_payload(7, 1024 * 1024)
        .unwrap();
    assert!(paged.get("snapshotBase64").is_none());
    assert_eq!(paged["snapshotMode"], "pagedRawV1");
    for key in [
        "sessionId",
        "created",
        "running",
        "driver",
        "delta",
        "outputCursor",
        "snapshotCols",
        "snapshotRows",
    ] {
        assert_eq!(paged[key], full[key]);
    }
    let page = &paged["historyPage"];
    assert_eq!(page["endCursor"], full["outputCursor"]);
    let latest = decode_bytes(page.get("dataBase64")).unwrap();
    assert_eq!(latest.len(), 65536);
    assert_eq!(latest, history[history.len() - 65536..]);
    assert!(session
        .mobile_paged_attachment_payload(8, 1024 * 1024)
        .is_err());
}

#[test]
fn mobile_history_pages_reconstruct_exact_frozen_tail() {
    use crate::terminal_host::protocol::decode_bytes;
    let mut session = test_session();
    session.set_max_bytes(1024 * 1024);
    session.attach(7);
    let history = b"old \x1b[31m\xe4\xb8\xad\x1b[0m\r\n".repeat(30000);
    session.append_output(&history);
    let req = json!({
        "sessionId": "session-1", "workspaceId": "workspace-1",
        "tabId": "tab-1", "limitBytes": 65536
    });
    let first = session.mobile_history_page(7, 1024 * 1024, &req).unwrap();
    assert_eq!(first["encoding"], "rawPtyBytes");
    let window = first["window"].clone();
    let mut cursor = first["startCursor"].as_u64().unwrap();
    assert_eq!(first["endCursor"], history.len());
    let newest = decode_bytes(first.get("dataBase64")).unwrap();
    assert_eq!(newest.len(), 65536);
    let mut pages = vec![newest];
    // Live output must not shift the frozen window's page boundaries.
    session.append_output(b"new live bytes");
    while cursor > 0 {
        let mut page_req = req.clone();
        page_req["window"] = window.clone();
        page_req["beforeCursor"] = json!(cursor);
        let page = session
            .mobile_history_page(7, 1024 * 1024, &page_req)
            .unwrap();
        assert_eq!(page["window"], window);
        assert_eq!(page["endCursor"], cursor);
        cursor = page["startCursor"].as_u64().unwrap();
        pages.push(decode_bytes(page.get("dataBase64")).unwrap());
    }
    let rebuilt: Vec<u8> = pages.into_iter().rev().flatten().collect();
    assert_eq!(rebuilt, history);
}

#[test]
fn mobile_history_pages_reject_wrong_scope_and_expired_window() {
    let mut session = test_session();
    session.set_max_bytes(256);
    session.attach(7);
    session.append_output(b"0123456789".repeat(20).as_slice());
    let req = json!({
        "sessionId": "session-1", "workspaceId": "workspace-1",
        "tabId": "tab-1", "limitBytes": 12
    });
    assert!(session.mobile_history_page(8, 256, &req).is_err());
    for (key, value) in [
        ("tabId", json!("other")),
        ("workspaceId", json!("other")),
        ("sessionId", json!("other")),
        ("limitBytes", json!(0)),
        ("limitBytes", json!(131073)),
        ("beforeCursor", json!(1)),
    ] {
        let mut invalid = req.clone();
        invalid[key] = value;
        assert!(session.mobile_history_page(7, 256, &invalid).is_err());
    }
    let first = session.mobile_history_page(7, 256, &req).unwrap();
    let mut earlier = req.clone();
    earlier["window"] = first["window"].clone();
    earlier["beforeCursor"] = first["startCursor"].clone();
    assert!(session.mobile_history_page(7, 256, &earlier).is_ok());
    let mut other_instance = earlier.clone();
    other_instance["window"]["instanceId"] = json!(session.instance_id() + 1);
    assert!(session
        .mobile_history_page(7, 256, &other_instance)
        .is_err());
    session.current_dims = (81, 24);
    assert!(session.mobile_history_page(7, 256, &earlier).is_err());
    session.current_dims = (80, 24);
    session.append_output(&[b'x'; 256]);
    assert!(session.mobile_history_page(7, 256, &earlier).is_err());
    session.detach(7);
    assert!(session.mobile_history_page(7, 256, &req).is_err());
}

#[test]
fn mobile_history_pages_cross_wrapped_ring_without_copying_full_history() {
    use crate::terminal_host::protocol::decode_bytes;
    let mut session = test_session();
    session.set_max_bytes(31);
    session.attach(7);
    session.append_output(b"0123456789012345678901234567890");
    session.append_output(b"ABCDEFGHIJKLMNO");
    let full = session.buffer.tail(31);
    let mut req = json!({
        "sessionId": "session-1", "workspaceId": "workspace-1",
        "tabId": "tab-1", "limitBytes": 31
    });
    let page = session.mobile_history_page(7, 31, &req).unwrap();
    assert_eq!(decode_bytes(page.get("dataBase64")).unwrap(), full);
    assert_eq!(page["hasEarlier"], false);
    req["window"] = page["window"].clone();
    req["beforeCursor"] = page["startCursor"].clone();
    let empty = session.mobile_history_page(7, 31, &req).unwrap();
    assert_eq!(empty["dataBase64"], "");
    assert_eq!(empty["startCursor"], empty["endCursor"]);
}

#[test]
fn mobile_line_checkpoint_pages_are_exact_and_survive_live_resize() {
    use crate::terminal_host::protocol::decode_bytes;
    let mut session = test_session();
    session.set_max_bytes(1024 * 1024);
    session.attach(7);
    let history = (0..10000)
        .map(|i| format!("\x1b[31mrow-{i:05} {}\x1b[0m\r\n", "x".repeat(45)))
        .collect::<String>();
    session.append_output(history.as_bytes());
    let attachment = session.mobile_line_checkpoint(1024 * 1024).unwrap();
    let newest = decode_bytes(attachment.get("snapshotBase64")).unwrap();
    assert!(newest.len() < 32 * 1024);
    let window = attachment["lineHistory"].clone();
    let mut cursor = window["beforeCursor"].as_u64().unwrap();
    assert_eq!(window["endCursor"], history.len());
    session.current_dims = (42, 32);
    session.append_output(b"live output");
    let mut pages = vec![newest];
    while cursor > window["startCursor"].as_u64().unwrap() {
        let payload = json!({
            "sessionId": "session-1", "workspaceId": "workspace-1", "tabId": "tab-1",
            "window": window, "beforeCursor": cursor
        });
        assert!(session
            .mobile_line_history_page(8, 1024 * 1024, &payload)
            .is_err());
        assert!(session.mobile_line_history_page(7, 128, &payload).is_err());
        let page = session
            .mobile_line_history_page(7, 1024 * 1024, &payload)
            .unwrap();
        assert_eq!(page["endCursor"], cursor);
        assert!(page["rowCount"].as_u64().unwrap() <= 500);
        cursor = page["startCursor"].as_u64().unwrap();
        pages.push(decode_bytes(page.get("dataBase64")).unwrap());
    }
    assert_eq!(
        pages.into_iter().rev().flatten().collect::<Vec<u8>>(),
        history.as_bytes()
    );
    session.append_output(b"\x1b[?1049h");
    assert!(session.mobile_line_checkpoint(1024 * 1024).is_none());
}

#[test]
fn mobile_large_snapshot_prefix_requires_opt_in_and_exact_digest() {
    use crate::terminal_host::protocol::decode_bytes;
    use sha2::{Digest, Sha256};
    let mut session = test_session();
    session.set_max_bytes(10 * 1024 * 1024);
    let old = b"x".repeat(6 * 1024 * 1024);
    session.append_output(&old);
    let suffix = b"new\r\n";
    session.append_output(suffix);
    let mut proof = json!({
        "sessionId": "session-1", "cols": 80, "rows": 24,
        "bytes": old.len(), "sha256": hex::encode(Sha256::digest(&old)),
    });
    let legacy = session.attachment_payload_with_snapshot_prefix(10 * 1024 * 1024, Some(&proof));
    assert!(legacy.get("snapshotReusedBytes").is_none());
    proof["largeSnapshotV1"] = json!(true);
    let extended = session.attachment_payload_with_snapshot_prefix(10 * 1024 * 1024, Some(&proof));
    assert_eq!(extended["snapshotReusedBytes"], old.len());
    assert_eq!(
        decode_bytes(extended.get("snapshotBase64")).unwrap(),
        suffix
    );
    proof["sha256"] = json!("0".repeat(64));
    let invalid = session.attachment_payload_with_snapshot_prefix(10 * 1024 * 1024, Some(&proof));
    assert!(invalid.get("snapshotReusedBytes").is_none());
}

#[test]
fn mobile_snapshot_prefix_only_reuses_an_exact_current_tail() {
    use crate::terminal_host::protocol::decode_bytes;
    use sha2::{Digest, Sha256};
    let mut session = test_session();
    session.set_max_bytes(512 * 1024);
    // Exercise non-ASCII bytes and a realistic, substantial snapshot.
    let old = b"old terminal output \xe4\xb8\xad\r\n".repeat(10_000);
    session.append_output(&old);
    let proof = json!({
        "sessionId": "session-1", "cols": 80, "rows": 24,
        "bytes": old.len(), "sha256": hex::encode(Sha256::digest(&old)),
    });
    let empty = session.attachment_payload_with_snapshot_prefix(512 * 1024, Some(&proof));
    assert_eq!(empty["snapshotReusedBytes"], old.len());
    assert_eq!(empty["snapshotBase64"], "");
    let suffix = b"\x1b[0mnew output\r\n";
    session.append_output(suffix);
    let reused = session.attachment_payload_with_snapshot_prefix(512 * 1024, Some(&proof));
    assert_eq!(reused["delta"], false);
    assert_eq!(reused["snapshotReusedBytes"], old.len());
    let sent = decode_bytes(reused.get("snapshotBase64")).unwrap();
    assert_eq!(sent, suffix);
    let full = session.attachment_payload(false, 512 * 1024);
    let reconstructed = [old.as_slice(), sent.as_slice()].concat();
    assert_eq!(
        reconstructed,
        decode_bytes(full.get("snapshotBase64")).unwrap()
    );
    println!(
        "full snapshot {} bytes, verified suffix {} bytes",
        reconstructed.len(),
        sent.len()
    );

    for (key, wrong) in [
        ("sessionId", json!("other-session")),
        ("cols", json!(81)),
        ("rows", json!(25)),
        ("sha256", json!("0".repeat(64))),
        ("bytes", json!(0)),
        ("bytes", json!(u64::MAX)),
    ] {
        let mut bad = proof.clone();
        bad[key] = wrong;
        assert_eq!(
            session.attachment_payload_with_snapshot_prefix(512 * 1024, Some(&bad)),
            full
        );
    }
    // Cap/trim changes the exact byte range; reuse is never based on a
    // guessed cursor or on the total bytes previously delivered.
    assert_eq!(
        session.attachment_payload_with_snapshot_prefix(64, Some(&proof)),
        session.attachment_payload(false, 64)
    );
    session.set_max_bytes(64);
    assert_eq!(
        session.attachment_payload_with_snapshot_prefix(512 * 1024, Some(&proof)),
        session.attachment_payload(false, 512 * 1024)
    );
}

#[test]
fn mobile_snapshot_prefix_handles_wrapped_ring_and_cross_slice_hash() {
    use crate::terminal_host::protocol::decode_bytes;
    use sha2::{Digest, Sha256};
    let mut session = test_session();
    session.set_max_bytes(31);
    session.append_output(b"0123456789012345678901234567890");
    session.append_output(b"ABCDEFGHIJKLMNO");
    let (a, b) = session.buffer.tail_slices(31);
    assert!(!a.is_empty() && !b.is_empty());
    let tail = [a, b].concat();
    for count in [1, a.len(), a.len() + 1, tail.len()] {
        let proof = json!({
            "sessionId": "session-1", "cols": 80, "rows": 24,
            "bytes": count, "sha256": hex::encode(Sha256::digest(&tail[..count])),
        });
        let payload = session.attachment_payload_with_snapshot_prefix(31, Some(&proof));
        assert_eq!(payload["snapshotReusedBytes"], count);
        assert_eq!(
            decode_bytes(payload.get("snapshotBase64")).unwrap(),
            tail[count..]
        );
    }
}

#[test]
fn output_backpressure_pauses_only_the_slow_client_until_resumed() {
    let mut session = test_session();
    session.attach(1);
    session.attach(2);

    assert!(session.mark_output_backpressured(1));
    assert!(!session.mark_output_backpressured(1));
    assert_eq!(session.output_clients(), vec![2]);
    assert!(session.output_resync_pending(1));

    session.mark_output_resync_sent(1);
    assert!(!session.output_resync_pending(1));
    assert_eq!(session.output_clients(), vec![2]);

    session.set_output_paused(1, false);
    let mut clients = session.output_clients();
    clients.sort_unstable();
    assert_eq!(clients, vec![1, 2]);
}

#[test]
fn output_batch_empty_flush_disarms_timer() {
    let mut session = test_session();
    session.attach(1);
    assert_eq!(session.append_output(b"a"), (Some(0), Some(0), None));
    assert!(session.flush_output_batch().is_some());
    assert!(session.flush_output_batch().is_none());
    assert_eq!(session.append_output(b"b"), (Some(1), None, None));
    assert!(!session.output_batch_due(0));
    assert!(session.output_batch_due(1));
    assert!(session.flush_output_batch().is_some());
    let durable = session.flush_durable_output_batch().expect("durable batch");
    assert_eq!(durable.data, b"ab");
    assert_eq!(durable.sequence, 0);
}

#[test]
fn output_stream_range_remains_monotonic_when_scrollback_trims() {
    let mut session = test_session();
    session.set_max_bytes(4);
    session.append_output(b"abcd");
    assert_eq!(session.output_stream_range(), (0, 4));

    session.append_output(b"ef");
    assert_eq!(session.buffer.to_bytes(), b"cdef");
    assert_eq!(session.output_stream_range(), (2, 6));
}

#[test]
fn remint_keeps_the_persisted_absolute_stream_position() {
    assert_eq!(resumed_output_stream_bytes(10, 4), 10);
    assert_eq!(resumed_output_stream_bytes(0, 4), 4);
}

#[test]
fn session_reports_title_changes_from_pty_output() {
    let mut session = test_session();

    let (_, _, title_change) = session.append_output(b"\x1b]2;Review Tests\x07");

    assert_eq!(title_change.as_deref(), Some("Review Tests"));
    assert_eq!(session.runtime_title(), Some("Review Tests"));
}

#[tokio::test]
async fn restored_output_stream_range_keeps_absolute_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let history = TerminalHostHistoryRepository::open(dir.path())
        .await
        .unwrap();
    history.queue_checkpoint(
        TerminalHostCheckpoint {
            session_id: "restored".to_string(),
            workspace_id: "workspace-1".to_string(),
            tab_id: "tab-1".to_string(),
            working_directory: "/repo".to_string(),
            running: false,
            exit_code: Some(0),
            ended_at: Some(Utc::now()),
            output_stream_bytes: 10,
            updated_at: Utc::now(),
            buffer: Vec::new(),
        },
        4,
    );
    history.queue_output("restored".to_string(), 0, b"tail".to_vec(), 4);

    let session = Session::restore_exited(
        "restored".to_string(),
        "workspace-1".to_string(),
        "tab-1".to_string(),
        &history,
        4,
    )
    .await
    .unwrap();

    assert_eq!(session.output_stream_range(), (6, 10));
}

#[tokio::test]
async fn restored_session_recovers_the_latest_title_from_scrollback() {
    let dir = tempfile::tempdir().unwrap();
    let history = TerminalHostHistoryRepository::open(dir.path())
        .await
        .unwrap();
    history.queue_checkpoint(
        TerminalHostCheckpoint {
            session_id: "restored-title".to_string(),
            workspace_id: "workspace-1".to_string(),
            tab_id: "tab-1".to_string(),
            working_directory: "/repo".to_string(),
            running: false,
            exit_code: Some(0),
            ended_at: Some(Utc::now()),
            output_stream_bytes: 0,
            updated_at: Utc::now(),
            buffer: Vec::new(),
        },
        1024,
    );
    history.queue_output(
        "restored-title".to_string(),
        0,
        b"\x1b]0;Restored Task\x07".to_vec(),
        1024,
    );

    let session = Session::restore_exited(
        "restored-title".to_string(),
        "workspace-1".to_string(),
        "tab-1".to_string(),
        &history,
        1024,
    )
    .await
    .unwrap();

    assert_eq!(session.runtime_title(), Some("Restored Task"));
}

#[tokio::test]
async fn cold_restored_session_keeps_binary_history_title_and_absolute_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let history = TerminalHostHistoryRepository::open(dir.path())
        .await
        .unwrap();
    let cap = 128 * 1024;
    let mut payload = vec![b'x'; 48 * 1024];
    payload.extend_from_slice(b"\x00\xff\x1b]2;Cold Restore\x07");
    let end = 1_000_000_u64;
    let id = "cold-offset-restore";
    history.queue_checkpoint(
        TerminalHostCheckpoint {
            session_id: id.to_string(),
            workspace_id: "workspace-1".to_string(),
            tab_id: "tab-1".to_string(),
            working_directory: "/repo".to_string(),
            running: false,
            exit_code: Some(0),
            ended_at: Some(Utc::now()),
            output_stream_bytes: end,
            updated_at: Utc::now(),
            buffer: Vec::new(),
        },
        cap,
    );
    for (sequence, chunk) in payload.chunks(16 * 1024).enumerate() {
        history.queue_output(id.to_string(), sequence as i64, chunk.to_vec(), cap);
    }
    assert!(
        history
            .flush_pending(std::time::Duration::from_secs(5))
            .await
    );
    let mut session = Session::restore_exited(
        id.to_string(),
        "workspace-1".to_string(),
        "tab-1".to_string(),
        &history,
        cap,
    )
    .await
    .unwrap();
    assert_eq!(session.buffer.to_bytes(), payload);
    assert_eq!(
        session.output_stream_range(),
        (end - payload.len() as u64, end)
    );
    assert_eq!(session.runtime_title(), Some("Cold Restore"));
    session.append_output(b"!");
    payload.push(b'!');
    assert_eq!(session.buffer.to_bytes(), payload);
    assert_eq!(session.output_stream_range().1, end + 1);
}

#[test]
fn exiting_clears_the_shell() {
    let mut session = test_session();
    session.shell = Some(test_shell());
    assert_eq!(session.shell(), Some(test_shell()));

    session.handle_exit(0);

    // The OS recycles PIDs, so keeping the old value would let the resource
    // sampler attribute an unrelated process to this session.
    assert_eq!(session.shell(), None);
}

#[tokio::test]
async fn terminating_clears_the_shell() {
    let dir = tempfile::tempdir().unwrap();
    let history = TerminalHostHistoryRepository::open(dir.path())
        .await
        .unwrap();
    let mut session = test_session();
    session.shell = Some(test_shell());

    session.terminate(true, &history, 1024).await;

    assert_eq!(session.shell(), None);
}

#[test]
fn a_session_without_a_pty_has_no_shell() {
    // Stubs and restored checkpoints have no process behind them, so there is
    // nothing to sample.
    let session = Session::driver_test_stub("stub", 80, 24);
    assert_eq!(session.shell(), None);
}

#[test]
fn a_spawned_shell_is_sealed_with_its_start_time() {
    // Covers the seal end to end against a real process table: a pid alone
    // would not survive being recycled.
    let sealed = seal_shell_process(std::process::id()).expect("this process is live");

    assert_eq!(sealed.pid, std::process::id());
    assert!(sealed.start_time > 0);
}

#[test]
fn sealing_an_absent_pid_yields_nothing() {
    // Better unmeasured than measured against a guess.
    assert_eq!(seal_shell_process(u32::MAX), None);
}

async fn drain_checkpoint_writes(history: &TerminalHostHistoryRepository) {
    assert!(
        history
            .flush_pending(std::time::Duration::from_secs(5))
            .await
    );
}

fn queue_session_checkpoint(
    session: &mut Session,
    history: &TerminalHostHistoryRepository,
    max_bytes: usize,
) {
    if let Some(batch) = session.flush_durable_output_batch() {
        history.queue_output_at_cursor(
            session.id.clone(),
            batch.sequence,
            batch.data,
            max_bytes,
            batch.end_cursor,
        );
    }
    session.queue_live_checkpoint(history, max_bytes);
}

#[tokio::test]
async fn unchanged_checkpoints_do_not_rewrite_sqlite_after_worker_retirement() {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    let dir = tempfile::tempdir().unwrap();
    let history = TerminalHostHistoryRepository::open(dir.path())
        .await
        .unwrap();
    let audit = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new().filename(dir.path().join("terminal_history.sqlite")),
        )
        .await
        .unwrap();
    for statement in [
        "CREATE TABLE checkpoint_write_audit (kind TEXT NOT NULL)",
        "CREATE TRIGGER audit_checkpoint_insert AFTER INSERT ON checkpoints BEGIN INSERT INTO checkpoint_write_audit VALUES ('insert'); END",
        "CREATE TRIGGER audit_checkpoint_update AFTER UPDATE ON checkpoints BEGIN INSERT INTO checkpoint_write_audit VALUES ('update'); END",
    ] {
        sqlx::query(statement).execute(&audit).await.unwrap();
    }
    let mut session = test_session();
    session.set_max_bytes(4096);
    session.append_output(b"first output");
    queue_session_checkpoint(&mut session, &history, 4096);

    // The first checkpoint is already queued, but the worker has not run.
    for _ in 0..128 {
        queue_session_checkpoint(&mut session, &history, 4096);
    }
    drain_checkpoint_writes(&history).await;
    let first = history
        .read(&session.id, usize::MAX)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.buffer, b"first output");
    assert_eq!(first.output_stream_bytes, 12);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM checkpoint_write_audit")
        .fetch_one(&audit)
        .await
        .unwrap();
    assert_eq!(count, 1);

    // No second worker, trim transaction, or checkpoint is necessary even
    // after the original worker has acknowledged and retired its state.
    for _ in 0..128 {
        queue_session_checkpoint(&mut session, &history, 4096);
        assert!(history.flush_pending(std::time::Duration::ZERO).await);
    }
    let unchanged = history
        .read(&session.id, usize::MAX)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unchanged, first);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM checkpoint_write_audit")
        .fetch_one(&audit)
        .await
        .unwrap();
    assert_eq!(count, 1);

    // Workspace transfer is a real metadata change even without PTY output.
    session.workspace_id = "moved-workspace".into();
    queue_session_checkpoint(&mut session, &history, 4096);
    drain_checkpoint_writes(&history).await;
    let moved = history
        .read(&session.id, usize::MAX)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(moved.workspace_id, "moved-workspace");
    assert_eq!(moved.buffer, first.buffer);

    // A cap reduction must still persist and trim the durable tail.
    session.set_max_bytes(5);
    queue_session_checkpoint(&mut session, &history, 5);
    drain_checkpoint_writes(&history).await;
    let trimmed = history
        .read(&session.id, usize::MAX)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(trimmed.buffer, b"utput");
    assert_eq!(trimmed.output_stream_bytes, 12);

    // The ring length remains five, but the absolute cursor has advanced.
    session.append_output(b"12345");
    queue_session_checkpoint(&mut session, &history, 5);
    drain_checkpoint_writes(&history).await;
    let changed = history
        .read(&session.id, usize::MAX)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(changed.buffer, b"12345");
    assert_eq!(changed.output_stream_bytes, 17);

    assert!(session.handle_exit(7).is_some());
    queue_session_checkpoint(&mut session, &history, 5);
    drain_checkpoint_writes(&history).await;
    let exited = history
        .read(&session.id, usize::MAX)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(exited.buffer, b"12345");
    assert!(!exited.running);
    assert_eq!(exited.exit_code, Some(7));
    assert!(exited.ended_at.is_some());

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM checkpoint_write_audit")
        .fetch_one(&audit)
        .await
        .unwrap();
    assert_eq!(count, 5);
    audit.close().await;
}

#[tokio::test]
async fn restored_running_checkpoint_is_repaired_before_noop_suppression() {
    let dir = tempfile::tempdir().unwrap();
    let history = TerminalHostHistoryRepository::open(dir.path())
        .await
        .unwrap();
    let mut original = test_session();
    original.append_output(b"crashed session");
    queue_session_checkpoint(&mut original, &history, 1024);
    drain_checkpoint_writes(&history).await;

    let mut restored = Session::restore_exited(
        original.id.clone(),
        original.workspace_id.clone(),
        original.tab_id.clone(),
        &history,
        1024,
    )
    .await
    .unwrap();
    assert!(restored.last_queued_checkpoint.is_none());
    queue_session_checkpoint(&mut restored, &history, 1024);
    drain_checkpoint_writes(&history).await;
    let repaired = history
        .read(&restored.id, usize::MAX)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(repaired.buffer, b"crashed session");
    assert!(!repaired.running);
    assert_eq!(repaired.exit_code, Some(-1));

    queue_session_checkpoint(&mut restored, &history, 1024);
    assert!(history.flush_pending(std::time::Duration::ZERO).await);
}

#[test]
fn checkpoint_stamp_does_not_treat_saturated_cursor_as_unchanged() {
    let mut session = test_session();
    session.output_stream_bytes = u64::MAX;
    session.remember_queued_checkpoint(1024);
    assert!(!session
        .last_queued_checkpoint
        .as_ref()
        .unwrap()
        .matches(&session, 1024));
}

#[test]
fn unobserved_output_keeps_durable_bytes_without_allocating_live_batches() {
    let mut session = test_session();
    const CHUNK: usize = 16 * 1024;
    const CHUNKS: usize = 64;
    session.set_max_bytes(CHUNK * CHUNKS);
    let mut durable_bytes = Vec::new();
    let mut live_timers = 0;
    let mut durable_timers = 0;
    for index in 0..CHUNKS {
        let data = vec![index as u8; CHUNK];
        let original = data.as_ptr();
        let (live, durable, _) = session.append_owned_output(data);
        live_timers += usize::from(live.is_some());
        durable_timers += usize::from(durable.is_some());
        assert_eq!(session.output_batch.capacity(), 0);
        assert_eq!(session.output_batch_len(), 0);
        assert!(session.flush_output_batch().is_none());
        if index % 4 == 0 {
            assert_eq!(session.durable_output_batch.as_ptr(), original);
        }
        if index % 4 == 3 {
            let batch = session.flush_durable_output_batch().unwrap();
            assert_eq!(batch.sequence, (index / 4) as i64);
            assert_eq!(batch.end_cursor, ((index + 1) * CHUNK) as u64);
            durable_bytes.extend_from_slice(&batch.data);
        }
    }
    assert_eq!(live_timers, 0);
    assert_eq!(durable_timers, CHUNKS / 4);
    assert_eq!(durable_bytes.len(), CHUNK * CHUNKS);
    assert_eq!(session.buffer.to_bytes(), durable_bytes);
    assert_eq!(session.output_stream_range(), (0, (CHUNK * CHUNKS) as u64));
    for (index, chunk) in durable_bytes.as_chunks::<CHUNK>().0.iter().enumerate() {
        assert!(chunk.iter().all(|byte| *byte == index as u8));
    }
}

#[test]
fn live_batch_tracks_active_recipients_and_invalidates_an_abandoned_generation() {
    let mut session = test_session();
    session.attach(1);
    session.attach(2);
    session.set_output_paused(1, true);
    // Non-attached requests can leave stale pause entries. They must not
    // suppress the other viewer even when the set lengths happen to match.
    session.set_output_paused(99, true);
    let (first, _, _) = session.append_output(b"first");
    assert_eq!(first, Some(0));
    assert_eq!(session.output_clients(), vec![2]);
    assert_eq!(session.output_batch_len(), 5);

    session.set_output_paused(2, true);
    let (live, _, title) = session.append_output(b"\x1b]2;Background\x07");
    assert_eq!(live, None);
    assert_eq!(title.as_deref(), Some("Background"));
    assert_eq!(session.output_batch.capacity(), 0);
    assert!(!session.output_batch_due(first.unwrap()));
    assert_eq!(session.delivered_output_cursor(2), Some(0));
    assert!(session.output_clients().is_empty());

    // Real attach/resume first catches the recipient up from the ring.
    session.attach(2);
    let end = session.output_stream_range().1;
    let (next, _, _) = session.append_output(b"next");
    assert_eq!(next, Some(1));
    assert_eq!(session.delivered_output_cursor(2), Some(end));
    assert_eq!(session.flush_output_batch().unwrap().data, b"next");
    let durable = session.flush_durable_output_batch().unwrap();
    assert_eq!(durable.data, b"first\x1b]2;Background\x07next");
    assert_eq!(durable.end_cursor, end + 4);
}

#[test]
fn empty_output_does_not_arm_either_batch() {
    let mut session = test_session();
    session.attach(1);
    assert_eq!(session.append_owned_output(Vec::new()), (None, None, None));
    assert_eq!(session.output_batch.capacity(), 0);
    assert_eq!(session.durable_output_batch.capacity(), 0);
    assert!(!session.output_batch_due(0));
    assert!(!session.durable_output_batch_due(0));
    assert_eq!(session.output_stream_range(), (0, 0));
}

#[test]
fn truncated_snapshot_restores_evicted_alt_screen_and_sgr_mouse_modes() {
    use crate::terminal_host::protocol::decode_bytes;

    let mut session = test_session();
    session.set_max_bytes(256);
    session.append_output(b"\x1b[?1049h\x1b[?1003;1006h\x1b[?2004h");
    // Un-truncated snapshot still contains the startup modes verbatim.
    let initial =
        decode_bytes(session.attachment_payload(false, 256).get("snapshotBase64")).unwrap();
    assert_eq!(initial, b"\x1b[?1049h\x1b[?1003;1006h\x1b[?2004h");

    // Push enough in-place TUI redraws to evict the startup sequence from the ring.
    for frame in 0..20 {
        session.append_output(format!("\x1b[Hframe-{frame:02} redraw line\x1b[K\r\n").as_bytes());
    }
    let truncated =
        decode_bytes(session.attachment_payload(false, 128).get("snapshotBase64")).unwrap();
    let expected_prefix = b"\x1b[?1049h\x1b[?2004h\x1b[?1003h\x1b[?1006h";
    assert!(
        truncated.starts_with(expected_prefix),
        "expected mode prefix ahead of truncated tail: {:?}",
        String::from_utf8_lossy(&truncated)
    );

    // Resync restore payload must carry the same restored mode prefix.
    let resync = decode_bytes(session.restore_payload(128).get("snapshotBase64")).unwrap();
    assert_eq!(resync, truncated);

    // Snapshot prefix reuse hashes the exact wire snapshot (mode prefix + tail).
    let mut hasher = sha2::Sha256::new();
    use sha2::Digest;
    hasher.update(&truncated);
    let digest = hex::encode(hasher.finalize());
    let proof = json!({
        "sessionId": session.id,
        "cols": session.current_dims.0,
        "rows": session.current_dims.1,
        "bytes": truncated.len(),
        "sha256": digest,
    });
    session.append_output(b"\x1b[Hlive");
    let reused = session.attachment_payload_with_snapshot_prefix(128, Some(&proof));
    // Once the ring rolled further, proof mismatches and falls back cleanly with the prefix.
    let rebuilt = decode_bytes(reused.get("snapshotBase64")).unwrap();
    if reused.get("snapshotReusedBytes").is_some() {
        assert_eq!(rebuilt, b"\x1b[Hlive");
    } else {
        assert!(rebuilt.starts_with(expected_prefix));
        assert!(rebuilt.ends_with(b"\x1b[Hlive"));
    }

    // Without further ring eviction, snapshot prefix proof matches and sends only the suffix.
    session.set_max_bytes(4096);
    let stable = decode_bytes(
        session
            .attachment_payload(false, 4096)
            .get("snapshotBase64"),
    )
    .unwrap();
    assert!(stable.starts_with(expected_prefix));
    let mut stable_hasher = sha2::Sha256::new();
    stable_hasher.update(&stable);
    let stable_proof = json!({
        "sessionId": session.id,
        "cols": session.current_dims.0,
        "rows": session.current_dims.1,
        "bytes": stable.len(),
        "sha256": hex::encode(stable_hasher.finalize()),
    });
    session.append_output(b"TAIL");
    let delta = session.attachment_payload_with_snapshot_prefix(4096, Some(&stable_proof));
    assert_eq!(
        delta.get("snapshotReusedBytes").and_then(Value::as_u64),
        Some(stable.len() as u64)
    );
    assert_eq!(decode_bytes(delta.get("snapshotBase64")).unwrap(), b"TAIL");

    // After the TUI exits and those exit sequences are evicted, no mode prefix is emitted.
    session.set_max_bytes(128);
    session.append_output(b"\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[?1049l");
    session.append_output(&b"plain shell line\r\n".repeat(16));
    let after_exit =
        decode_bytes(session.attachment_payload(false, 128).get("snapshotBase64")).unwrap();
    assert!(
        !after_exit.starts_with(b"\x1b[?"),
        "exited TUI must not emit mode prefix: {:?}",
        String::from_utf8_lossy(&after_exit)
    );
}
