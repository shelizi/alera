use super::*;
use crate::terminal_host::relay_send_window::{NextStep, RelaySendWindow};
use tokio::sync::mpsc::{Receiver, UnboundedReceiver};

pub(super) struct PeerWriter {
    pub client_id: String,
    pub session: super::relay_crypto::RelaySession,
    pub inbox: UnboundedSender<ServerCommand>,
    pub output: Sender<socket_writer::Envelope>,
    pub lifetime: Arc<socket_writer::PeerLifetime>,
    pub window: Arc<RelaySendWindow>,
}

impl PeerWriter {
    pub async fn run(
        mut self,
        mut control: UnboundedReceiver<ClientFrame>,
        mut terminal: Receiver<ClientFrame>,
    ) {
        let mut binary = false;
        let mut ordering = ClientFrameOrdering::default();
        let window = self.window.clone();
        loop {
            if window.should_ask() && self.ask_what_arrived().await.is_err() {
                break;
            }
            // The direct mobile writer checks control after staging terminal
            // output. Relay must do the same: a queued snapshot response
            // precedes every terminal frame above its causal watermark.
            let control_frame = if ordering.has_pending_terminal() {
                match control.try_recv() {
                    Ok(frame) => Some(frame),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => None,
                    Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => break,
                }
            } else {
                tokio::select! {
                    _ = window.next_step(None) => continue,
                    frame = control.recv() => {
                        let Some(frame) = frame else { break; };
                        Some(frame)
                    }
                    frame = terminal.recv() => {
                        let Some(frame) = frame else { break; };
                        ordering.stage_terminal(frame);
                        match control.try_recv() {
                            Ok(frame) => Some(frame),
                            Err(tokio::sync::mpsc::error::TryRecvError::Empty) => None,
                            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => break,
                        }
                    }
                }
            };
            if let Some(frame) = control_frame {
                let (preceding, frame) = ordering.before_control(frame, &mut terminal);
                let mut failed = false;
                for item in preceding {
                    if self.send(item, &mut binary).await.is_err() {
                        failed = true;
                        break;
                    }
                }
                if failed || self.send(frame, &mut binary).await.is_err() {
                    break;
                }
            } else if let Some(frame) = ordering.take_pending_terminal() {
                if self.send(frame, &mut binary).await.is_err() {
                    break;
                }
            }
        }
    }

    async fn send(&mut self, frame: ClientFrame, binary: &mut bool) -> anyhow::Result<()> {
        let (frame, _reservation) = match frame {
            ClientFrame::Budgeted { reservation, frame } => (*frame, Some(reservation)),
            frame => (frame, None),
        };
        if !self.lifetime.valid() {
            anyhow::bail!("relay peer expired");
        }
        match frame {
            ClientFrame::UpgradeToBinary => {
                *binary = true;
                return Ok(());
            }
            ClientFrame::RestartRuntimeAfterWrite { .. } => {
                // Every earlier enqueue awaited its actual socket write receipt.
                let _ = self.inbox.send(ServerCommand::RequestedRestart);
                return Ok(());
            }
            ClientFrame::ShutdownRuntimeAfterWrite { .. } => {
                let _ = self.inbox.send(ServerCommand::RequestedShutdown);
                return Ok(());
            }
            _ => {}
        }
        let payload: bytes::Bytes = match (&frame, *binary) {
            (ClientFrame::Output { session_id, data }, true) => {
                encode_output_payload(session_id, data).into()
            }
            (ClientFrame::Output { session_id, data }, false) => {
                crate::terminal_host::frame_codec::encode_output_json_payload(session_id, data)?
            }
            (ClientFrame::SharedOutput(shared), true) => shared.binary_payload(),
            (ClientFrame::SharedOutput(shared), false) => shared.json_payload()?,
            (ClientFrame::SharedJson(shared), _) => shared.json_payload()?,
            (ClientFrame::Json(value), _) => serde_json::to_vec(value)?.into(),
            _ => serde_json::to_vec(
                &frame
                    .as_json()
                    .ok_or_else(|| anyhow::anyhow!("invalid relay frame"))?,
            )?
            .into(),
        };
        // Replies wait here too when the Relay has no place left for them: one
        // frame more would close the connection.
        let frames = RelaySendWindow::frames(payload.len());
        while self.window.next_step(Some(frames)).await == NextStep::Ask {
            self.ask_what_arrived().await?;
        }
        if !self.lifetime.valid() {
            anyhow::bail!("relay peer expired");
        }
        self.window.sent(frames);
        self.write(&payload).await
    }

    async fn ask_what_arrived(&mut self) -> anyhow::Result<()> {
        let question = serde_json::to_vec(&self.window.ask())?;
        self.write(&question).await
    }

    async fn write(&mut self, payload: &[u8]) -> anyhow::Result<()> {
        let encrypted = self
            .session
            .seal(payload)
            .map_err(|_| anyhow::anyhow!("relay encryption failed"))?;
        socket_writer::enqueue(&self.output, &self.client_id, &encrypted, &self.lifetime).await
    }
}

#[cfg(test)]
#[path = "relay_runtime_writer_window_tests.rs"]
mod window_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU16};

    // Both responses were queued before the later PTY frame. Even if the
    // select polls terminal first, the control watermark must be respected.
    #[tokio::test]
    async fn ordered_mobile_attachment_replies_precede_later_relay_output() {
        let (inbox, _commands) = mpsc::unbounded_channel();
        let (output, mut envelopes) = mpsc::channel(2);
        let local = IdentityKeyPair::generate();
        let ephemeral = IdentityKeyPair::generate();
        let remote = IdentityKeyPair::generate();
        let remote_ephemeral = IdentityKeyPair::generate();
        let nonce = [42u8; 16];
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
        let lifetime = Arc::new(socket_writer::PeerLifetime {
            alive: AtomicBool::new(true),
            expires_at: AtomicI64::new(chrono::Utc::now().timestamp() + 120),
            close_code: AtomicU16::new(1013),
            connection_id: std::sync::Mutex::new(None),
            announce_connection: AtomicBool::new(false),
            stopped: tokio::sync::Notify::new(),
        });
        let (control, control_rx) = mpsc::unbounded_channel();
        let (terminal, terminal_rx) = mpsc::channel(8);
        let handle = ClientHandle::new(control, terminal);
        let frame = |text: &'static str| ClientFrame::Output {
            session_id: "session".into(),
            data: bytes::Bytes::from_static(text.as_bytes()),
        };
        handle.try_send_terminal(frame("covered")).unwrap();
        handle
            .send_control(ClientFrame::shared_json(serde_json::json!({
                "id": 1, "ok": true, "payload": {"snapshotBase64": "Y292ZXJlZA=="}
            })))
            .unwrap();
        handle
            .send_control(ClientFrame::shared_json(serde_json::json!({
                "id": 2, "ok": true, "payload": {"delta": false}
            })))
            .unwrap();
        handle.try_send_terminal(frame("later")).unwrap();
        let task = tokio::spawn(
            PeerWriter {
                client_id: "mobile".into(),
                session,
                inbox,
                output,
                lifetime,
                window: Arc::default(),
            }
            .run(control_rx, terminal_rx),
        );
        let mut wire = Vec::new();
        for _ in 0..4 {
            let mut envelope = tokio::time::timeout(Duration::from_secs(5), envelopes.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(envelope.fragments.len(), 1);
            let decoded = phone
                .open(&envelope.fragments.pop_front().unwrap())
                .unwrap();
            wire.push(serde_json::from_slice::<serde_json::Value>(&decoded).unwrap());
            envelope.written.send(()).unwrap();
        }
        assert_eq!(wire[0]["payload"]["dataBase64"], "Y292ZXJlZA==");
        assert_eq!(wire[1]["id"], 1);
        assert_eq!(wire[2]["id"], 2);
        assert_eq!(wire[3]["payload"]["dataBase64"], "bGF0ZXI=");
        task.abort();
        drop(handle);
    }

    #[tokio::test]
    async fn restart_waits_for_the_response_write_receipt_and_cancellation_never_restarts() {
        for complete in [true, false] {
            let (inbox, mut commands) = mpsc::unbounded_channel();
            let (output, mut envelopes) = mpsc::channel(2);
            let local = IdentityKeyPair::generate();
            let ephemeral = IdentityKeyPair::generate();
            let remote = IdentityKeyPair::generate();
            let high = u128::from(rand::Rng::next_u64(&mut rand::rand_core::UnwrapErr(
                rand::rngs::SysRng,
            )));
            let low = u128::from(rand::Rng::next_u64(&mut rand::rand_core::UnwrapErr(
                rand::rngs::SysRng,
            )));
            let nonce = ((high << 64) | low).to_be_bytes();
            let (_, session) = relay_wire::derive_sessions(
                &local,
                &ephemeral,
                remote.public_bytes(),
                remote.public_bytes(),
                "runtime",
                "mobile",
                &nonce,
            )
            .unwrap();
            let lifetime = Arc::new(socket_writer::PeerLifetime {
                alive: AtomicBool::new(true),
                expires_at: AtomicI64::new(chrono::Utc::now().timestamp() + 120),
                close_code: AtomicU16::new(1013),
                connection_id: std::sync::Mutex::new(None),
                announce_connection: AtomicBool::new(false),
                stopped: tokio::sync::Notify::new(),
            });
            let (control, control_rx) = mpsc::unbounded_channel();
            let (_terminal, terminal_rx) = mpsc::channel(2);
            control
                .send(ClientFrame::shared_json(
                    serde_json::json!({"id": 1, "ok": true}),
                ))
                .unwrap();
            control
                .send(ClientFrame::RestartRuntimeAfterWrite {
                    inbox: inbox.clone(),
                })
                .unwrap();
            let task = tokio::spawn(
                PeerWriter {
                    client_id: "mobile".into(),
                    session,
                    inbox,
                    output,
                    lifetime,
                    window: Arc::default(),
                }
                .run(control_rx, terminal_rx),
            );
            let response = envelopes.recv().await.unwrap();
            assert!(commands.try_recv().is_err());
            if complete {
                response.written.send(()).unwrap();
                assert!(matches!(
                    commands.recv().await,
                    Some(ServerCommand::RequestedRestart)
                ));
                task.abort();
            } else {
                drop(response);
                task.await.unwrap();
                assert!(commands.try_recv().is_err());
            }
        }
    }
}
