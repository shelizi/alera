use super::*;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU16};

/// The Relay closes the connection when a 17th frame arrives before the client
/// took any, so replies wait for the client as well.
#[tokio::test(start_paused = true)]
async fn replies_never_overfill_the_relay_and_keep_their_order() {
    let (inbox, _commands) = mpsc::unbounded_channel();
    let (output, mut envelopes) = mpsc::channel(2);
    let local = IdentityKeyPair::generate();
    let ephemeral = IdentityKeyPair::generate();
    let remote = IdentityKeyPair::generate();
    let remote_ephemeral = IdentityKeyPair::generate();
    let nonce = [43u8; 16];
    let (_, session) = relay_wire::derive_sessions(
        &local,
        &ephemeral,
        remote.public_bytes(),
        remote_ephemeral.public_bytes(),
        "runtime",
        "mobile",
        &nonce,
    )
    .unwrap();
    let mut phone = relay_crypto::RelaySession::derive(relay_crypto::RelaySessionParameters {
        local_static: &remote,
        local_ephemeral: &remote_ephemeral,
        peer_static: local.public_bytes(),
        peer_ephemeral: ephemeral.public_bytes(),
        runtime_id: "runtime",
        client_id: "mobile",
        nonce: &nonce,
        initiator: true,
    })
    .unwrap();
    let window = Arc::new(RelaySendWindow::default());
    let (control, control_rx) = mpsc::unbounded_channel();
    let (terminal, terminal_rx) = mpsc::channel(2);
    let handle = ClientHandle::new(control, terminal);
    for id in 0..40 {
        handle
            .send_control(ClientFrame::Json(
                serde_json::json!({ "id": id, "ok": true }),
            ))
            .unwrap();
    }
    let task = tokio::spawn(
        PeerWriter {
            client_id: "mobile".into(),
            session,
            inbox,
            output,
            lifetime: Arc::new(socket_writer::PeerLifetime {
                alive: AtomicBool::new(true),
                expires_at: AtomicI64::new(chrono::Utc::now().timestamp() + 120),
                close_code: AtomicU16::new(1013),
                connection_id: std::sync::Mutex::new(None),
                announce_connection: AtomicBool::new(false),
                stopped: tokio::sync::Notify::new(),
            }),
            window: window.clone(),
        }
        .run(control_rx, terminal_rx),
    );

    let mut next_id = 0;
    while next_id < 40 {
        // The client takes nothing until the writer stops by itself.
        let mut queued = Vec::new();
        while let Ok(Some(envelope)) =
            tokio::time::timeout(Duration::from_secs(1), envelopes.recv()).await
        {
            queued.extend(envelope.fragments);
            let _ = envelope.written.send(());
        }
        assert!(!queued.is_empty(), "the writer never went on");
        assert!(queued.len() <= 16);
        for envelope in queued {
            let message: serde_json::Value =
                serde_json::from_slice(&phone.open(&envelope).unwrap()).unwrap();
            if message["event"] == "outputResyncRequired" {
                assert!(window.take_answer(&serde_json::json!({
                    "type": "setOutputPaused",
                    "payload": message["payload"],
                })));
            } else {
                assert_eq!(message["id"], next_id);
                next_id += 1;
            }
        }
    }
    task.abort();
}
