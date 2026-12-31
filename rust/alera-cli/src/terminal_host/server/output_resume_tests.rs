#![cfg(test)]
//! What a resuming client is served: the gap it missed, or a full snapshot
//! when the host can no longer place it in the output stream.

use std::collections::HashMap;

use crate::terminal_host::client::{ClientFrame, ClientHandle, CLIENT_TERMINAL_OUT_QUEUE_CAPACITY};
use crate::terminal_host::protocol::decode_bytes;
use crate::terminal_host::session::Session;

use super::actor_test_harness::{local_client, test_actor};
use super::ServerActor;

fn output(data: &[u8]) -> ClientFrame {
    ClientFrame::Output {
        session_id: "s1".to_string(),
        data: bytes::Bytes::copy_from_slice(data),
    }
}

async fn actor_with_client(
    dir: &tempfile::TempDir,
    handle: ClientHandle,
    max_bytes: usize,
) -> ServerActor {
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.set_max_bytes(max_bytes);
    session.attach(2);
    test_actor(
        dir,
        HashMap::from([(2, local_client(handle))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await
}

#[tokio::test]
async fn output_batch_shares_raw_bytes_and_keeps_per_client_cursors() {
    let dir = tempfile::tempdir().unwrap();
    let (a, mut ar) = ClientHandle::test_terminal_channels();
    let (b, mut br) = ClientHandle::test_terminal_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.attach(1);
    session.attach(2);
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(a)), (2, local_client(b))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    let data = vec![0xff, 0, 0x1b, 0x61];
    actor.sessions.get_mut("s1").unwrap().append_output(&data);
    actor.flush_output_batch("s1");
    let unwrap = |frame: ClientFrame| match frame {
        ClientFrame::SequencedTerminal { frame, .. } => match *frame {
            ClientFrame::SharedOutput(shared) => shared,
            _ => panic!("expected shared output"),
        },
        _ => panic!("missing terminal ordering envelope"),
    };
    let a = unwrap(ar.try_recv().unwrap());
    let b = unwrap(br.try_recv().unwrap());
    assert_eq!(a.data().as_ref(), data.as_slice());
    assert!(std::sync::Arc::ptr_eq(&a, &b));
    assert_eq!(a.binary_frame().as_ptr(), b.binary_frame().as_ptr());
    assert_eq!(
        a.json_payload().unwrap().as_ptr(),
        b.json_payload().unwrap().as_ptr()
    );
    assert_eq!(
        actor.sessions["s1"].delivered_output_cursor(1),
        Some(data.len() as u64)
    );
    assert_eq!(
        actor.sessions["s1"].delivered_output_cursor(2),
        Some(data.len() as u64)
    );
}

#[tokio::test]
async fn shared_output_backpressure_does_not_block_other_clients() {
    let dir = tempfile::tempdir().unwrap();
    let (a, mut ar) = ClientHandle::test_terminal_channels();
    let (b, mut br) = ClientHandle::test_terminal_channels();
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.attach(1);
    session.attach(2);
    let mut actor = test_actor(
        &dir,
        HashMap::from([(1, local_client(a)), (2, local_client(b))]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    for _ in 0..CLIENT_TERMINAL_OUT_QUEUE_CAPACITY {
        actor.sessions.get_mut("s1").unwrap().append_output(b"ab");
        actor.flush_output_batch("s1");
        let _ = ar.try_recv().unwrap();
    }
    let before = CLIENT_TERMINAL_OUT_QUEUE_CAPACITY as u64 * 2;
    actor.sessions.get_mut("s1").unwrap().append_output(b"cd");
    actor.flush_output_batch("s1");
    assert_eq!(
        actor.sessions["s1"].delivered_output_cursor(1),
        Some(before + 2)
    );
    assert_eq!(
        actor.sessions["s1"].delivered_output_cursor(2),
        Some(before)
    );
    let fast = ar.try_recv().unwrap().as_json().unwrap();
    assert_eq!(
        decode_bytes(fast["payload"].get("dataBase64")).unwrap(),
        b"cd"
    );
    for _ in 0..CLIENT_TERMINAL_OUT_QUEUE_CAPACITY {
        let _ = br.try_recv().unwrap();
    }
    let resumed = actor.resume_output_for_client("s1", 2);
    assert_eq!(resumed["resumed"], true);
    let missed = br.try_recv().unwrap().as_json().unwrap();
    assert_eq!(
        decode_bytes(missed["payload"].get("dataBase64")).unwrap(),
        b"cd"
    );
    assert_eq!(
        actor.sessions["s1"].delivered_output_cursor(2),
        Some(before + 2)
    );
}

#[tokio::test]
async fn single_recipient_output_does_not_allocate_a_shared_frame() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut terminal_rx) = ClientHandle::test_terminal_channels();
    let mut actor = actor_with_client(&dir, handle, 1024).await;
    actor
        .sessions
        .get_mut("s1")
        .unwrap()
        .append_output(b"single");
    actor.flush_output_batch("s1");
    assert!(matches!(
        terminal_rx.try_recv().unwrap(),
        ClientFrame::SequencedTerminal { frame, .. }
            if matches!(*frame, ClientFrame::Output { ref data, .. } if data.as_ref() == b"single")
    ));
    assert_eq!(actor.sessions["s1"].delivered_output_cursor(2), Some(6));
}

#[tokio::test]
async fn pausing_reports_the_exact_delivered_output_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut terminal_rx) = ClientHandle::test_terminal_channels();
    let mut actor = actor_with_client(&dir, handle, 1024).await;

    actor
        .sessions
        .get_mut("s1")
        .unwrap()
        .append_output(b"hello");
    assert!(actor.send_terminal_output("s1", 2, output(b"hello")));
    let _ = terminal_rx.try_recv().expect("the delivered output");

    let payload = actor.set_output_paused_for_client("s1", 2, true);

    assert_eq!(payload["outputCursor"], 5);
    assert_eq!(actor.sessions["s1"].delivered_output_cursor(2), Some(5));
    assert!(actor.sessions["s1"].output_clients().is_empty());
}

#[tokio::test]
async fn resume_serves_only_the_bytes_the_client_missed() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut terminal_rx) = ClientHandle::test_terminal_channels();
    let mut actor = actor_with_client(&dir, handle, 1024).await;

    actor
        .sessions
        .get_mut("s1")
        .unwrap()
        .append_output(b"hello");
    assert!(actor.send_terminal_output("s1", 2, output(b"hello")));
    actor
        .sessions
        .get_mut("s1")
        .unwrap()
        .set_output_paused(2, true);
    actor
        .sessions
        .get_mut("s1")
        .unwrap()
        .append_output(b" world");

    let payload = actor.resume_output_for_client("s1", 2);

    assert_eq!(payload["delta"], true);
    assert_eq!(payload["resumed"], true);
    assert_eq!(payload.get("snapshotBase64"), None);
    let _ = terminal_rx.try_recv().expect("the delivered hello");
    let missed = terminal_rx.try_recv().expect("the resume delta");
    assert!(matches!(
        missed,
        ClientFrame::SequencedTerminal { frame, .. }
            if matches!(*frame, ClientFrame::Output { ref data, .. } if data.as_ref() == b" world")
    ));
    let session = &actor.sessions["s1"];
    assert_eq!(session.delivered_output_cursor(2), Some(11));
    assert_eq!(session.output_clients(), vec![2]);
}

#[tokio::test]
async fn resume_falls_back_to_a_snapshot_once_the_ring_dropped_the_gap() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, mut terminal_rx) = ClientHandle::test_terminal_channels();
    let mut actor = actor_with_client(&dir, handle, 4).await;

    // Nothing was delivered, so the client sits at cursor 0 while the ring has
    // already trimmed its way past it.
    actor
        .sessions
        .get_mut("s1")
        .unwrap()
        .append_output(b"abcdefgh");

    let payload = actor.resume_output_for_client("s1", 2);

    assert_eq!(payload["delta"], false);
    assert_eq!(payload["resetInteractionModes"], true);
    assert_eq!(
        decode_bytes(payload.get("snapshotBase64")).unwrap(),
        b"efgh"
    );
    assert!(terminal_rx.try_recv().is_err());
    assert_eq!(
        actor.sessions["s1"].delivered_output_cursor(2),
        Some(8),
        "a snapshot puts the client at the head of the stream",
    );
}

#[tokio::test]
async fn a_dropped_output_frame_does_not_advance_the_delivery_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _terminal_rx) = ClientHandle::test_terminal_channels();
    let mut actor = actor_with_client(&dir, handle, 1024).await;

    for _ in 0..CLIENT_TERMINAL_OUT_QUEUE_CAPACITY {
        actor.sessions.get_mut("s1").unwrap().append_output(b"ab");
        assert!(actor.send_terminal_output("s1", 2, output(b"ab")));
    }
    let filled = CLIENT_TERMINAL_OUT_QUEUE_CAPACITY as u64 * 2;
    assert_eq!(
        actor.sessions["s1"].delivered_output_cursor(2),
        Some(filled)
    );

    actor.sessions.get_mut("s1").unwrap().append_output(b"cd");
    assert!(!actor.send_terminal_output("s1", 2, output(b"cd")));

    assert_eq!(
        actor.sessions["s1"].delivered_output_cursor(2),
        Some(filled),
        "the dropped frame is exactly what the next resume has to resend",
    );
    let payload = actor.resume_output_for_client("s1", 2);
    assert_eq!(payload["delta"], true);
    assert_eq!(
        payload["resumed"], false,
        "the queue is still full, so the client stays paused for another try",
    );
}

#[tokio::test]
async fn a_snapshot_resend_is_capped_to_the_configured_restore_budget() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _terminal_rx) = ClientHandle::test_terminal_channels();
    let mut actor = actor_with_client(&dir, handle, 1024).await;
    actor.config.restore_snapshot_bytes = 8;

    // No delivery cursor for client 9, so it takes the snapshot path.
    actor
        .sessions
        .get_mut("s1")
        .unwrap()
        .append_output(b"one\ntwo\nthree\nfour\n");

    let payload = actor.resume_output_for_client("s1", 9);

    assert_eq!(payload["delta"], false);
    assert_eq!(
        decode_bytes(payload.get("snapshotBase64")).unwrap(),
        b"four\n",
        "the tail is cut at a line break inside the budget",
    );
}

#[tokio::test]
async fn a_relay_snapshot_fits_one_message_and_a_local_one_is_not_reduced() {
    use crate::terminal_host::client_budget::{ClientBudget, RELAY_RUNTIME_BYTES};
    use crate::terminal_host::relay_wire;

    let dir = tempfile::tempdir().unwrap();
    let (handle, _terminal_rx) = ClientHandle::test_terminal_channels();
    let mut actor = actor_with_client(&dir, handle, 10_000_000).await;
    let history = "0123456789abcdef\r\n".repeat(200_000);
    let session = actor.sessions.get_mut("s1").unwrap();
    session.append_output(history.as_bytes());

    let local = actor.sessions["s1"].attachment_payload(false, actor.raw_snapshot_bytes(2));
    assert_eq!(
        decode_bytes(local.get("snapshotBase64")).unwrap().len(),
        history.len()
    );

    actor.clients.get_mut(&2).unwrap().relay_client_id = Some("browser".into());
    let attached = actor.sessions["s1"].attachment_payload(false, actor.raw_snapshot_bytes(2));
    // The gap since cursor 0 is as large as the history, so it is replaced too.
    let resumed = actor.resume_output_for_client("s1", 2);
    assert_eq!(resumed["delta"], false);
    for payload in [attached, resumed] {
        let snapshot = decode_bytes(payload.get("snapshotBase64")).unwrap();
        assert!(history.as_bytes().ends_with(&snapshot));
        assert!(relay_wire::fragment(&serde_json::to_vec(&payload).unwrap()).is_ok());
        let runtime = std::sync::Arc::new(tokio::sync::Semaphore::new(RELAY_RUNTIME_BYTES));
        assert!(ClientBudget::new(runtime)
            .reserve(ClientFrame::Json(payload))
            .is_ok());
    }
}

#[tokio::test]
async fn detaching_forgets_the_delivery_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, _terminal_rx) = ClientHandle::test_terminal_channels();
    let mut actor = actor_with_client(&dir, handle, 1024).await;

    let session = actor.sessions.get_mut("s1").unwrap();
    assert_eq!(session.delivered_output_cursor(2), Some(0));
    session.detach(2);

    assert_eq!(session.delivered_output_cursor(2), None);
}

#[tokio::test]
async fn detached_and_paused_pty_output_resumes_exactly_once_and_keeps_history() {
    use super::ServerCommand;
    use crate::terminal_host::session::PtyEvent;
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let (handle, mut terminal_rx) = ClientHandle::test_terminal_channels();
    let session = Session::driver_test_stub("s1", 120, 40);
    let mut actor = test_actor(
        &dir,
        HashMap::from([(2, local_client(handle))]),
        HashMap::from([("s1".to_owned(), session)]),
    )
    .await;
    let (inbox, mut inbox_rx) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;
    // Match actual Session::spawn: the checkpoint row precedes output-only
    // batches, so they cannot be mistaken for output from a deleted session.
    actor.immediate_checkpoint("s1").await;
    assert!(actor.history.flush_pending(Duration::from_secs(5)).await);

    actor
        .handle_pty_event("s1".into(), PtyEvent::Output(b"hello world".to_vec()))
        .await;
    assert_eq!(actor.sessions["s1"].output_batch_len(), 0);
    assert_eq!(actor.sessions["s1"].durable_output_batch_len(), 11);
    assert!(terminal_rx.try_recv().is_err());
    let command = tokio::time::timeout(Duration::from_secs(3), inbox_rx.recv())
        .await
        .unwrap()
        .unwrap();
    let ServerCommand::DurableOutputBatchTick {
        session_id,
        generation,
    } = command
    else {
        panic!("unobserved PTY output must arm only the durable batch timer");
    };
    assert_eq!(session_id, "s1");
    actor.handle_durable_output_batch_tick(session_id, generation);

    let reply = actor
        .create_or_attach(
            2,
            &serde_json::json!({
                "sessionId": "s1",
                "workspaceId": "workspace",
                "tabId": "tab-s1",
                "workingDirectory": ".",
                "resumeCursor": 5
            }),
        )
        .await
        .unwrap();
    assert_eq!(reply["delta"], true);
    assert_eq!(reply["outputCursor"], 11);
    let assert_output = |frame: ClientFrame, expected: &[u8]| {
        assert!(matches!(frame, ClientFrame::SequencedTerminal { frame, .. }
            if matches!(*frame, ClientFrame::Output { ref data, .. } if data.as_ref() == expected)));
    };
    assert_output(terminal_rx.try_recv().unwrap(), b" world");
    assert!(terminal_rx.try_recv().is_err());

    // The actor's request path flushes before changing pause state.
    actor.flush_all_output("s1");
    let pause = actor.set_output_paused_for_client("s1", 2, true);
    assert_eq!(pause["outputCursor"], 11);
    actor
        .handle_pty_event("s1".into(), PtyEvent::Output(vec![0xff, 0x00, b'!']))
        .await;
    assert_eq!(actor.sessions["s1"].output_batch_len(), 0);
    assert!(terminal_rx.try_recv().is_err());
    actor.flush_all_output("s1");
    let resumed = actor.set_output_paused_for_client("s1", 2, false);
    assert_eq!(resumed["resumed"], true);
    assert_output(terminal_rx.try_recv().unwrap(), &[0xff, 0x00, b'!']);

    actor
        .handle_pty_event("s1".into(), PtyEvent::Output(b" live".to_vec()))
        .await;
    assert_eq!(actor.sessions["s1"].output_batch_len(), 5);
    actor.flush_all_output("s1");
    assert_output(terminal_rx.try_recv().unwrap(), b" live");
    assert!(terminal_rx.try_recv().is_err());
    assert_eq!(actor.sessions["s1"].delivered_output_cursor(2), Some(19));
    actor.immediate_checkpoint("s1").await;
    assert!(actor.history.flush_pending(Duration::from_secs(5)).await);
    let history = actor.history.read("s1", usize::MAX).await.unwrap().unwrap();
    assert_eq!(history.buffer, b"hello world\xff\x00! live");
    assert_eq!(history.output_stream_bytes, 19);
}

#[tokio::test]
async fn full_pty_batch_flushes_without_spawning_superseded_timers() {
    use super::OUTPUT_BATCH_MAX_BYTES;
    use crate::terminal_host::session::PtyEvent;
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let (handle, mut terminal_rx) = ClientHandle::test_terminal_channels();
    let mut actor = actor_with_client(&dir, handle, OUTPUT_BATCH_MAX_BYTES).await;
    let (inbox, mut inbox_rx) = tokio::sync::mpsc::unbounded_channel();
    actor.inbox = inbox;
    // Seed checkpoint metadata before the immediate output-only write.
    actor.immediate_checkpoint("s1").await;
    let data = vec![b'x'; OUTPUT_BATCH_MAX_BYTES];
    actor
        .handle_pty_event("s1".into(), PtyEvent::Output(data.clone()))
        .await;

    assert_eq!(actor.sessions["s1"].output_batch_len(), 0);
    assert_eq!(actor.sessions["s1"].durable_output_batch_len(), 0);
    let frame = terminal_rx.try_recv().unwrap();
    assert!(matches!(frame, ClientFrame::SequencedTerminal { frame, .. }
        if matches!(*frame, ClientFrame::Output { data: ref delivered, .. } if delivered.as_ref() == data)));
    // Both old timer delays (8 and 100 ms) are shorter than this window.
    // The checkpoint timer is intentionally still armed at five seconds.
    assert!(
        tokio::time::timeout(Duration::from_millis(250), inbox_rx.recv())
            .await
            .is_err()
    );

    actor.immediate_checkpoint("s1").await;
    assert!(actor.history.flush_pending(Duration::from_secs(5)).await);
    let history = actor.history.read("s1", usize::MAX).await.unwrap().unwrap();
    assert_eq!(history.buffer, data);
    assert_eq!(history.output_stream_bytes, OUTPUT_BATCH_MAX_BYTES as u64);
}
