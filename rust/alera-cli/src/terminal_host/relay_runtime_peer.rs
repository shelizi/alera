use super::client_budget::{ClientBudget, FrameReservation};
use super::peer_dispatch::{
    authorization_deadline, forward_host_requests, handle_immediate_request,
    queue_host_request_or_stop, HOST_REQUEST_QUEUE_CAPACITY, HOST_REQUEST_QUEUE_PERMITS_BYTES,
};
use super::relay_runtime_auth::{decode_fixed, decode_nonce, GrantClaims, GrantVerifier};
use super::*;
use crate::terminal_host::peer_access::PeerIdentity;
use crate::terminal_host::server::DisconnectReason;
use std::sync::atomic::AtomicBool;
use tokio::sync::mpsc::Receiver;

pub(super) struct Packet {
    pub payload: Vec<u8>,
    pub _reservation: Arc<FrameReservation>,
}

pub(super) struct Peer {
    pub task: JoinHandle<()>,
    pub sender: Sender<Packet>,
    pub lifetime: Arc<socket_writer::PeerLifetime>,
    pub budget: ClientBudget,
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.lifetime.stop();
        self.task.abort();
    }
}

pub(super) struct PeerContext {
    pub audience: RelayAudience,
    pub generation: u64,
    pub control_protocol: bool,
    /// The name in the outer header.
    pub client_id: String,
    pub numeric_id: u64,
    pub identity: Arc<IdentityKeyPair>,
    pub runtime_id: String,
    pub account_id: String,
    pub verifier: GrantVerifier,
    pub output: Sender<socket_writer::Envelope>,
    pub inbox: UnboundedSender<ServerCommand>,
    pub budget: ClientBudget,
}

struct ConnectedGuard {
    id: u64,
    inbox: UnboundedSender<ServerCommand>,
    writer: JoinHandle<()>,
    request_worker: JoinHandle<()>,
    reason: DisconnectReason,
}

impl Drop for ConnectedGuard {
    fn drop(&mut self) {
        self.writer.abort();
        self.request_worker.abort();
        let _ = self.inbox.send(ServerCommand::ClientDisconnected {
            id: self.id,
            reason: self.reason,
        });
    }
}

impl PeerContext {
    pub fn spawn(self) -> Peer {
        let (sender, incoming) = mpsc::channel(64);
        let lifetime = Arc::new(socket_writer::PeerLifetime {
            alive: AtomicBool::new(true),
            expires_at: std::sync::atomic::AtomicI64::new(chrono::Utc::now().timestamp() + 10),
            connection_id: std::sync::Mutex::new(None),
            announce_connection: AtomicBool::new(self.control_protocol),
            close_code: std::sync::atomic::AtomicU16::new(1013),
            stopped: tokio::sync::Notify::new(),
        });
        let budget = self.budget.clone();
        let task_lifetime = lifetime.clone();
        let task = tokio::spawn(async move {
            let result = self.serve(incoming, &task_lifetime).await;
            task_lifetime.stop();
            if result.is_err() {
                tracing::debug!("relay peer ended or rejected a frame");
            }
        });
        Peer {
            task,
            sender,
            lifetime,
            budget,
        }
    }

    async fn serve(
        self,
        mut incoming: Receiver<Packet>,
        lifetime: &Arc<socket_writer::PeerLifetime>,
    ) -> anyhow::Result<()> {
        let handshake = async {
            let packet = incoming
                .recv()
                .await
                .ok_or_else(|| anyhow::anyhow!("relay peer disconnected"))?;
            let hello: relay_wire::RelayHello = relay_wire::decode_json(&packet.payload)?;
            // Bind cleanup to this handshake, never to a replacement socket.
            if let Some(id) = grant_connection_id(&hello.grant) {
                *lifetime.connection_id.lock().unwrap() = Some(id);
            }
            if self.host_id().is_some() && !self.audience.hosts.is_open().await {
                lifetime
                    .close_code
                    .store(host::NOT_ACCEPTING, Ordering::Release);
                anyhow::bail!("this Host accepts no work from other computers");
            }
            let claims = self
                .verifier
                .verify(&hello.grant)
                .await
                .inspect_err(|error| {
                    if !error.is::<relay_runtime_auth::GrantKeysUnavailable>() {
                        lifetime.close_code.store(4004, Ordering::Release);
                    }
                })?;
            self.validate_hello(&hello, &claims).inspect_err(|_| {
                lifetime.close_code.store(4004, Ordering::Release);
            })?;
            let ephemeral = IdentityKeyPair::generate();
            let nonce = decode_nonce(&hello.nonce)?;
            let client_static = decode_fixed(&hello.identity_public_key)?;
            let client_ephemeral = decode_fixed(&hello.ephemeral_public_key)?;
            let (receive, send) = match self.host_id() {
                Some(host) => relay_wire::derive_peer_sessions(
                    &self.account_id,
                    false,
                    &self.identity,
                    &ephemeral,
                    client_static,
                    client_ephemeral,
                    &self.runtime_id,
                    host,
                    &nonce,
                ),
                None => relay_wire::derive_sessions(
                    &self.identity,
                    &ephemeral,
                    client_static,
                    client_ephemeral,
                    &self.runtime_id,
                    &self.client_id,
                    &nonce,
                ),
            }
            .map_err(|_| anyhow::anyhow!("relay key derivation failed"))?;
            let ack = relay_wire::RelayHelloAck {
                version: relay_wire::RELAY_HELLO_VERSION,
                runtime_id: self.runtime_id.clone(),
                client_id: hello.client_id.clone(),
                identity_public_key: encode(self.identity.public_bytes()),
                ephemeral_public_key: encode(ephemeral.public_bytes()),
                nonce: encode(nonce),
                confirmation: encode(send.confirmation()),
            };
            socket_writer::enqueue(
                &self.output,
                &self.client_id,
                &relay_wire::encode_json(&ack)?,
                lifetime,
            )
            .await?;
            let confirmation = incoming
                .recv()
                .await
                .ok_or_else(|| anyhow::anyhow!("relay confirmation missing"))?;
            let confirmation: relay_wire::RelayConfirmation =
                relay_wire::decode_json(&confirmation.payload)?;
            if confirmation.version != relay_wire::RELAY_HELLO_VERSION {
                lifetime.close_code.store(4004, Ordering::Release);
                anyhow::bail!("unsupported relay confirmation");
            }
            receive
                .verify_peer_confirmation(&decode_fixed(&confirmation.confirmation)?)
                .map_err(|_| {
                    lifetime.close_code.store(4004, Ordering::Release);
                    anyhow::anyhow!("relay confirmation failed")
                })?;
            Ok::<_, anyhow::Error>((claims, receive, send))
        };
        let (mut claims, mut receive, send) =
            tokio::time::timeout(Duration::from_secs(10), handshake).await??;
        if !lifetime.valid() {
            anyhow::bail!("relay handshake expired");
        }
        lifetime.expires_at.store(claims.exp, Ordering::Release);
        if self.host_id().is_some() {
            let host = host::HostPeer {
                access: self.audience.hosts.clone(),
                peer: PeerIdentity {
                    account_id: claims.account_id,
                    runtime_id: claims.client_id,
                    public_key: claims.client_public_key,
                },
                route: self.client_id,
                public_key: encode(self.identity.public_bytes()),
                runtime_id: self.runtime_id,
                output: self.output,
                inbox: self.inbox,
            };
            return host.serve(incoming, lifetime, receive, send).await;
        }
        let (control_tx, control_rx) = mpsc::unbounded_channel();
        let (terminal_tx, terminal_rx) = mpsc::channel(MOBILE_CLIENT_TERMINAL_OUT_QUEUE_CAPACITY);
        let handle = ClientHandle::new(control_tx, terminal_tx).with_budget(self.budget.clone());
        let writer = writer::PeerWriter {
            client_id: self.client_id.clone(),
            session: send,
            inbox: self.inbox.clone(),
            output: self.output.clone(),
            lifetime: lifetime.clone(),
            window: self.budget.window().clone(),
        };
        let (request_tx, request_rx) = mpsc::channel(HOST_REQUEST_QUEUE_CAPACITY);
        let mut connected = ConnectedGuard {
            id: self.numeric_id,
            inbox: self.inbox.clone(),
            writer: tokio::spawn(writer.run(control_rx, terminal_rx)),
            request_worker: tokio::spawn(forward_host_requests(
                request_rx,
                self.inbox.clone(),
                self.generation,
                self.numeric_id,
                lifetime.clone(),
            )),
            reason: DisconnectReason::PeerClosed,
        };
        self.inbox.send(ServerCommand::RelayClientConnected {
            generation: self.generation,
            id: self.numeric_id,
            handle: handle.clone(),
            client_id: self.client_id.clone(),
        })?;
        let mut fragments = relay_wire::FragmentReassembler::default();
        let mut partial_since: Option<tokio::time::Instant> = None;
        let mut assembly_reservation = None;
        let request_bytes = Arc::new(Semaphore::new(HOST_REQUEST_QUEUE_PERMITS_BYTES));
        loop {
            let packet = tokio::select! {
                _ = &mut connected.writer => {
                    connected.reason = DisconnectReason::TransportWriteFailed;
                    anyhow::bail!("relay peer writer stopped");
                }
                _ = &mut connected.request_worker => {
                    anyhow::bail!("relay peer request worker stopped");
                }
                _ = lifetime.wait_stopped() => {
                    anyhow::bail!("relay peer stopped");
                }
                _ = tokio::time::sleep_until(authorization_deadline(lifetime)) => {
                    anyhow::bail!("relay authorization expired");
                }
                packet = incoming.recv() => match packet {
                    Some(packet) => packet,
                    None => {
                        connected.reason = DisconnectReason::PeerClosed;
                        anyhow::bail!("relay peer disconnected");
                    }
                },
                _ = tokio::time::sleep_until(partial_since.map(|at| at + Duration::from_secs(10)).unwrap_or_else(|| tokio::time::Instant::now() + Duration::from_secs(86400))), if partial_since.is_some() => {
                    connected.reason = DisconnectReason::ProtocolViolation;
                    anyhow::bail!("relay fragments expired");
                }
            };
            if !lifetime.valid() {
                anyhow::bail!("relay authorization expired");
            }
            let Some(envelope) = fragments.accept(&packet.payload)? else {
                if partial_since.is_none() {
                    assembly_reservation = Some(tokio::select! {
                        _ = &mut connected.writer => {
                            connected.reason = DisconnectReason::TransportWriteFailed;
                            anyhow::bail!("relay peer writer stopped");
                        }
                        _ = &mut connected.request_worker => {
                            anyhow::bail!("relay peer request worker stopped");
                        }
                        _ = lifetime.wait_stopped() => {
                            anyhow::bail!("relay peer stopped");
                        }
                        _ = tokio::time::sleep_until(authorization_deadline(lifetime)) => {
                            anyhow::bail!("relay authorization expired");
                        }
                        reservation = self.budget.reserve_bytes_async(1024 * 1024) => {
                            reservation.ok_or_else(|| anyhow::anyhow!("relay assembly budget closed"))?
                        }
                    });
                    partial_since = Some(tokio::time::Instant::now());
                }
                continue;
            };
            partial_since = None;
            let mut assembly = assembly_reservation.take();
            let clear = receive.open(&envelope).map_err(|_| {
                lifetime.close_code.store(4004, Ordering::Release);
                anyhow::anyhow!("relay decryption failed")
            })?;
            let line = String::from_utf8(clear)?;
            if let Some(reservation) = assembly.as_mut() {
                Arc::get_mut(reservation)
                    .expect("fragment assembly reservation has one owner")
                    .shrink_to(line.len());
            }
            let request: serde_json::Value = serde_json::from_str(&line)?;
            if request["type"] == "mobile.relayAuthorization.renew" {
                let token = request["payload"]["grant"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("missing renewal grant"))?;
                let renewed = self.verifier.verify(token).await.inspect_err(|error| {
                    if !error.is::<relay_runtime_auth::GrantKeysUnavailable>() {
                        lifetime.close_code.store(4004, Ordering::Release);
                    }
                })?;
                if !lifetime.valid() {
                    anyhow::bail!("relay authorization expired");
                }
                if !claims.same_identity(&renewed)
                    || (claims.jti != renewed.jti && renewed.exp <= claims.exp)
                {
                    lifetime.close_code.store(4004, Ordering::Release);
                    anyhow::bail!("relay renewal changed identity or expired");
                }
                lifetime.expires_at.store(renewed.exp, Ordering::Release);
                claims = renewed;
                handle.send_control(ClientFrame::Json(serde_json::json!({ "id": request["id"], "ok": true, "payload": { "expiresAt": claims.exp } })))?;
            } else if !handle_immediate_request(
                &request,
                &line,
                &self.audience.desk,
                self.numeric_id,
                &handle,
                self.budget.window(),
            )? {
                let reservation = assembly.unwrap_or(packet._reservation);
                tokio::select! {
                    _ = &mut connected.writer => {
                        connected.reason = DisconnectReason::TransportWriteFailed;
                        anyhow::bail!("relay peer writer stopped");
                    }
                    _ = &mut connected.request_worker => {
                        anyhow::bail!("relay peer request worker stopped");
                    }
                    result = queue_host_request_or_stop(
                        request_tx.clone(),
                        request_bytes.clone(),
                        line,
                        reservation,
                        lifetime,
                    ) => result?,
                }
            }
        }
    }

    /// The ID of a connecting Host, or None for a phone.
    fn host_id(&self) -> Option<&str> {
        self.client_id.strip_prefix(relay_wire::HOST_ROUTE_PREFIX)
    }

    fn validate_hello(
        &self,
        hello: &relay_wire::RelayHello,
        claims: &GrantClaims,
    ) -> anyhow::Result<()> {
        // The route decides which kind of peer this is, and the signed grant
        // has to be of the same kind.
        let (role, client_id) = match self.host_id() {
            Some(host) => ("peer", host),
            None => ("mobile", self.client_id.as_str()),
        };
        if (role == "mobile" && !self.audience.phones)
            || (role == "peer"
                && (client_id == self.runtime_id
                    || claims.client_public_key == claims.runtime_public_key))
        {
            anyhow::bail!("this Host is not open for the peer");
        }
        if hello.version != relay_wire::RELAY_HELLO_VERSION
            || claims.role != role
            || claims.runtime_id != self.runtime_id
            || claims.client_id != client_id
            || hello.client_id != client_id
            || hello.runtime_id != self.runtime_id
            || hello.account_id != claims.account_id
            || claims.account_id != self.account_id
            || hello.key_version != claims.key_version
            || hello.identity_public_key != claims.client_public_key
            || claims.runtime_public_key != encode(self.identity.public_bytes())
        {
            anyhow::bail!("relay grant is out of scope");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn cancellation_releases_the_actor_client_and_aborts_its_writer() {
        let (inbox, mut receiver) = mpsc::unbounded_channel();
        let writer = tokio::spawn(std::future::pending::<()>());
        let request_worker = tokio::spawn(std::future::pending::<()>());
        let abort = writer.abort_handle();
        let request_abort = request_worker.abort_handle();
        let guard = ConnectedGuard {
            id: 42,
            inbox,
            writer,
            request_worker,
            reason: DisconnectReason::PeerClosed,
        };
        drop(guard);
        assert!(matches!(
            receiver.recv().await,
            Some(ServerCommand::ClientDisconnected {
                id: 42,
                reason: DisconnectReason::PeerClosed,
            })
        ));
        tokio::task::yield_now().await;
        assert!(abort.is_finished());
        assert!(request_abort.is_finished());
    }

    fn claims(role: &str, client: &str, key: &str, runtime_key: &str) -> GrantClaims {
        serde_json::from_value(
            serde_json::json!({"iss":"i","aud":"a","exp":2,"iat":1,"nbf":1,
            "jti":"j","accountId":"account","runtimeId":"studio","clientId":client,"role":role,
            "keyVersion":1,"clientPublicKey":key,"runtimePublicKey":runtime_key}),
        )
        .unwrap()
    }

    /// The route, the signed role, the ID and the switches have to agree.
    #[tokio::test]
    async fn a_grant_counts_only_for_its_kind_of_peer() {
        let dir = tempfile::tempdir().unwrap();
        let phones = RelayAudience::phones_only(dir.path()).await;
        let identity = Arc::new(IdentityKeyPair::from_private([2; 32]));
        let own_key = encode(identity.public_bytes());
        let accepts = |phones_on: bool, route: &str, role: &str, client: &str, key: &str| {
            let context = PeerContext {
                audience: RelayAudience {
                    phones: phones_on,
                    ..phones.clone()
                },
                generation: 1,
                control_protocol: true,
                client_id: route.into(),
                numeric_id: 1,
                identity: identity.clone(),
                runtime_id: "studio".into(),
                account_id: "account".into(),
                verifier: GrantVerifier::with_url(
                    "https://fixture.test".into(),
                    "http://127.0.0.1:9/jwks".into(),
                )
                .unwrap(),
                output: mpsc::channel(1).0,
                inbox: mpsc::unbounded_channel().0,
                budget: ClientBudget::new(Arc::new(Semaphore::new(1024))),
            };
            let hello = relay_wire::RelayHello {
                version: relay_wire::RELAY_HELLO_VERSION,
                account_id: "account".into(),
                runtime_id: "studio".into(),
                client_id: client.into(),
                key_version: 1,
                identity_public_key: key.into(),
                ephemeral_public_key: key.into(),
                nonce: "n".into(),
                grant: "g".into(),
            };
            let claims = claims(role, client, key, &own_key);
            context.validate_hello(&hello, &claims).is_ok()
        };
        assert!(accepts(true, "phone", "mobile", "phone", "k"));
        assert!(accepts(true, "~host/laptop", "peer", "laptop", "k"));
        // Phone access is off, and only other computers may connect.
        assert!(!accepts(false, "phone", "mobile", "phone", "k"));
        assert!(accepts(false, "~host/laptop", "peer", "laptop", "k"));

        assert!(!accepts(true, "laptop", "peer", "laptop", "k"));
        assert!(!accepts(true, "~host/phone", "mobile", "phone", "k"));
        assert!(!accepts(true, "~host/phone", "mobile", "~host/phone", "k"));
        assert!(!accepts(true, "~host/laptop", "runtime", "laptop", "k"));
        assert!(!accepts(true, "~host/laptop", "peer", "desk", "k"));
        assert!(!accepts(true, "~host/studio", "peer", "studio", "k"));
        assert!(!accepts(true, "~host/laptop", "peer", "laptop", &own_key));
    }
}
