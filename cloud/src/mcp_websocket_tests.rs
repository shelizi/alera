use super::*;
use crate::{
    auth::{McpCallGrantInput, McpToolAccess, RelayGrantInput, TokenService},
    mcp_relay::RelayError,
    signing::LocalEd25519Signer,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use futures_util::{SinkExt, StreamExt};
use std::sync::atomic::{AtomicU8, Ordering};
use tokio::{
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Error, Message as WireMessage},
    MaybeTlsStream, WebSocketStream,
};
use uuid::Uuid;

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Policy {
    account: Uuid,
    mode: AtomicU8,
    mobile: AtomicU8,
}
#[async_trait]
impl RuntimeAuthorizer for Policy {
    async fn authorize(&self, identity: &RuntimeIdentity) -> Result<Option<McpAccess>, ()> {
        if identity.account != self.account
            || identity.runtime != "runtime"
            || identity.key_version != 1
            || identity.public_key != URL_SAFE_NO_PAD.encode([2_u8; 32])
        {
            return Ok(None);
        }
        match self.mode.load(Ordering::Acquire) {
            0 => Ok(None),
            1 => Ok(Some(McpAccess::Read)),
            3 => Ok(Some(McpAccess::Off)),
            _ => Err(()),
        }
    }
    async fn authorize_client(&self, identity: &PeerIdentity) -> Result<bool, ()> {
        Ok(self.mobile.load(Ordering::Acquire) == 1
            && identity.account == self.account
            && identity.runtime == "runtime"
            && identity.client.starts_with("mobile-")
            && identity.key_version == 1
            && identity.client_key == URL_SAFE_NO_PAD.encode([3_u8; 32])
            && identity.runtime_key == URL_SAFE_NO_PAD.encode([2_u8; 32]))
    }
}
struct Fixture {
    tokens: TokenService,
    relay: McpRelay,
    monitor: RelayMonitor,
    policy: Arc<Policy>,
    origin: String,
    server: JoinHandle<()>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}
impl Fixture {
    async fn start() -> Self {
        let tokens = TokenService::new(
            Arc::new(
                LocalEd25519Signer::from_seed_b64url(
                    "fixture".into(),
                    &URL_SAFE_NO_PAD.encode([9_u8; 32]),
                )
                .unwrap(),
            ),
            "https://issuer.example".into(),
            "alera-cloud".into(),
        );
        let relay = McpRelay::new(tokens.clone());
        let policy = Arc::new(Policy {
            account: Uuid::new_v4(),
            mode: AtomicU8::new(1),
            mobile: AtomicU8::new(0),
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("ws://{}", listener.local_addr().unwrap());
        let monitor = RelayMonitor::new(64);
        let app = router_with_monitor(relay.clone(), policy.clone(), monitor.clone());
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        Self {
            tokens,
            relay,
            monitor,
            policy,
            origin,
            server,
        }
    }
    async fn lease(&self, role: &str, account: Uuid, version: i32) -> String {
        let key = URL_SAFE_NO_PAD.encode([2_u8; 32]);
        self.tokens
            .issue_proven_relay_grant(Self::input(role, account, version, &key))
            .await
            .unwrap()
    }
    /// As a computer that sent no proof of its key gets it.
    async fn unproven_lease(&self) -> String {
        let key = URL_SAFE_NO_PAD.encode([2_u8; 32]);
        self.tokens
            .issue_relay_grant(Self::input("runtime", self.policy.account, 1, &key))
            .await
            .unwrap()
    }
    fn input<'a>(role: &'a str, account: Uuid, version: i32, key: &'a str) -> RelayGrantInput<'a> {
        RelayGrantInput {
            account_id: account,
            runtime_id: "runtime",
            client_id: "runtime",
            role,
            key_version: version,
            client_public_key: key,
            runtime_public_key: key,
        }
    }
    async fn connect(&self, token: &str, path: &str) -> Result<Socket, Error> {
        let previous = self
            .relay
            .test_connection_id(self.policy.account, "runtime");
        let socket = self.raw_connect(token, path).await?;
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let current = self
                    .relay
                    .test_connection_id(self.policy.account, "runtime");
                if current.is_some() && current != previous {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        Ok(socket)
    }
    async fn raw_connect(&self, token: &str, path: &str) -> Result<Socket, Error> {
        let mut request = format!("{}/v1/relay/{path}", self.origin).into_client_request()?;
        request.headers_mut().insert(
            header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
        request.headers_mut().insert(
            header::SEC_WEBSOCKET_PROTOCOL,
            CONTROL_PROTOCOL.parse().unwrap(),
        );
        request
            .headers_mut()
            .insert("alera-mcp-version", "2".parse().unwrap());
        let (socket, response) = connect_async(request).await?;
        assert_eq!(
            response.headers()[header::SEC_WEBSOCKET_PROTOCOL],
            CONTROL_PROTOCOL
        );
        Ok(socket)
    }
    async fn mobile_lease(&self, client: &str) -> String {
        self.tokens
            .issue_relay_grant(RelayGrantInput {
                account_id: self.policy.account,
                runtime_id: "runtime",
                client_id: client,
                role: "mobile",
                key_version: 1,
                client_public_key: &URL_SAFE_NO_PAD.encode([3_u8; 32]),
                runtime_public_key: &URL_SAFE_NO_PAD.encode([2_u8; 32]),
            })
            .await
            .unwrap()
    }
    async fn call(&self) -> (Uuid, String) {
        let id = Uuid::new_v4();
        let token = self
            .tokens
            .issue_mcp_call_grant(McpCallGrantInput {
                call_id: id,
                account_id: self.policy.account,
                runtime_id: "runtime",
                grant_id: Uuid::new_v4(),
                client_id: "fixture-client",
                client_name: "Fixture",
                tool: "list_projects",
                access: McpToolAccess::Read,
                can_write: false,
                args_sha256: &hex::encode(<sha2::Sha256 as sha2::Digest>::digest(b"{}")),
            })
            .await
            .unwrap();
        (id, token)
    }
    fn dispatch(
        &self,
        token: String,
        timeout_ms: u64,
    ) -> JoinHandle<Result<serde_json::Value, RelayError>> {
        let relay = self.relay.clone();
        tokio::spawn(async move { relay.dispatch(&token, "{}", timeout_ms).await })
    }
}
fn http_status(error: Error) -> u16 {
    match error {
        Error::Http(response) => response.status().as_u16(),
        other => panic!("unexpected handshake failure: {other:?}"),
    }
}
async fn receive(socket: &mut Socket) -> Vec<u8> {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            match socket.next().await.unwrap().unwrap() {
                WireMessage::Binary(bytes) => return bytes.to_vec(),
                WireMessage::Ping(_) | WireMessage::Pong(_) => {}
                other => panic!("unexpected frame: {other:?}"),
            }
        }
    })
    .await
    .unwrap()
}
fn data(frame: Vec<u8>) -> serde_json::Value {
    assert_eq!(&frame[..6], b"\x00\x04~mcp");
    serde_json::from_slice(&frame[6..]).unwrap()
}
fn wire_result(id: Uuid) -> WireMessage {
    let mut frame = b"\x00\x04~mcp".to_vec();
    frame.extend(serde_json::to_vec(&json!({
        "type":"mcp.result","id":id,"result":{"content":[{"type":"text","text":"fixture"}],"structuredContent":{"items":[]},"isError":false}
    })).unwrap());
    WireMessage::Binary(frame.into())
}
async fn expect_close(socket: &mut Socket, seconds: u64) {
    tokio::time::timeout(Duration::from_secs(seconds), async {
        loop {
            match socket.next().await {
                None | Some(Err(_)) | Some(Ok(WireMessage::Close(_))) => return,
                Some(Ok(WireMessage::Ping(_) | WireMessage::Pong(_))) => {}
                other => panic!("unexpected frame while closing: {other:?}"),
            }
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn websocket_handshake_rejects_wrong_role_account_path_key_and_disabled_access() {
    let fixture = Fixture::start().await;
    assert_eq!(
        http_status(fixture.connect("invalid", "runtime").await.unwrap_err()),
        401
    );
    let mobile = fixture.lease("mobile", fixture.policy.account, 1).await;
    assert_eq!(
        http_status(fixture.connect(&mobile, "runtime").await.unwrap_err()),
        403
    );
    let correct = fixture.lease("runtime", fixture.policy.account, 1).await;
    assert_eq!(
        http_status(fixture.connect(&correct, "wrong").await.unwrap_err()),
        401
    );
    let other = fixture.lease("runtime", Uuid::new_v4(), 1).await;
    assert_eq!(
        http_status(fixture.connect(&other, "runtime").await.unwrap_err()),
        403
    );
    let wrong_key = fixture.lease("runtime", fixture.policy.account, 2).await;
    assert_eq!(
        http_status(fixture.connect(&wrong_key, "runtime").await.unwrap_err()),
        403
    );
    fixture.policy.mode.store(0, Ordering::Release);
    assert_eq!(
        http_status(fixture.connect(&correct, "runtime").await.unwrap_err()),
        403
    );
}

#[tokio::test]
async fn websocket_real_roundtrip_timeout_cancel_and_disconnect() {
    let fixture = Fixture::start().await;
    let lease = fixture.lease("runtime", fixture.policy.account, 1).await;
    let mut socket = fixture.connect(&lease, "runtime").await.unwrap();
    let (id, token) = fixture.call().await;
    let task = fixture.dispatch(token, 15000);
    let call = data(receive(&mut socket).await);
    assert_eq!(call["type"], "mcp.call");
    assert_eq!(call["id"], id.to_string());
    assert_eq!(call["tool"], "list_projects");
    socket.send(wire_result(id)).await.unwrap();
    assert_eq!(
        task.await.unwrap().unwrap()["structuredContent"],
        json!({"items":[]})
    );

    let (id, token) = fixture.call().await;
    let task = fixture.dispatch(token, 250);
    assert_eq!(data(receive(&mut socket).await)["id"], id.to_string());
    assert_eq!(task.await.unwrap().unwrap_err(), RelayError::Timeout);
    assert_eq!(
        data(receive(&mut socket).await),
        json!({"type":"mcp.cancel","id":id})
    );
    // A late result cannot settle another call.
    socket.send(wire_result(id)).await.unwrap();
    let (id, token) = fixture.call().await;
    let task = fixture.dispatch(token, 15000);
    assert_eq!(data(receive(&mut socket).await)["id"], id.to_string());
    socket.close(None).await.unwrap();
    let outcome = tokio::time::timeout(Duration::from_secs(3), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(outcome, Err(RelayError::Offline));
}

#[tokio::test]
async fn websocket_renewal_and_replacement_are_bound_to_the_live_socket() {
    let fixture = Fixture::start().await;
    let first = fixture.lease("runtime", fixture.policy.account, 1).await;
    let mut old = fixture.connect(&first, "runtime").await.unwrap();
    let (id, token) = fixture.call().await;
    let task = fixture.dispatch(token, 15000);
    assert_eq!(data(receive(&mut old).await)["id"], id.to_string());
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let renewed = fixture.lease("runtime", fixture.policy.account, 1).await;
    let mut bytes = vec![0, 0];
    bytes.extend(serde_json::to_vec(&json!({"type":"auth.renew","id":1,"grant":renewed})).unwrap());
    old.send(WireMessage::Binary(bytes.into())).await.unwrap();
    let ack = receive(&mut old).await;
    assert_eq!(&ack[..2], &[0, 0]);
    let ack: serde_json::Value = serde_json::from_slice(&ack[2..]).unwrap();
    assert_eq!(ack["type"], "auth.renewed");
    assert_eq!(ack["id"], 1);
    assert!(ack["expiresAt"].as_i64().unwrap() > chrono::Utc::now().timestamp());
    old.send(wire_result(id)).await.unwrap();
    assert!(task.await.unwrap().is_ok());

    let (_, token) = fixture.call().await;
    let task = fixture.dispatch(token, 15000);
    let _ = receive(&mut old).await;
    let new_lease = fixture.lease("runtime", fixture.policy.account, 1).await;
    let mut new = fixture.connect(&new_lease, "runtime").await.unwrap();
    expect_close(&mut old, 3).await;
    let outcome = tokio::time::timeout(Duration::from_secs(3), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(outcome, Err(RelayError::Offline));
    let (id, token) = fixture.call().await;
    let task = fixture.dispatch(token, 15000);
    assert_eq!(data(receive(&mut new).await)["id"], id.to_string());
    new.send(wire_result(id)).await.unwrap();
    assert!(task.await.unwrap().is_ok());
}

#[tokio::test]
async fn websocket_live_policy_revocation_retires_connection_and_pending_call() {
    let fixture = Fixture::start().await;
    let lease = fixture.lease("runtime", fixture.policy.account, 1).await;
    let mut socket = fixture.connect(&lease, "runtime").await.unwrap();
    let (id, token) = fixture.call().await;
    let task = fixture.dispatch(token, 15000);
    assert_eq!(data(receive(&mut socket).await)["id"], id.to_string());
    fixture.policy.mode.store(0, Ordering::Release);
    expect_close(&mut socket, 8).await;
    let outcome = tokio::time::timeout(Duration::from_secs(3), task)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(outcome, Err(RelayError::Offline));
}

fn mobile_frame(id: &str, payload: &[u8]) -> Vec<u8> {
    let mut frame = (id.len() as u16).to_be_bytes().to_vec();
    frame.extend(id.as_bytes());
    frame.extend(payload);
    frame
}
async fn send_control(socket: &mut Socket, value: serde_json::Value) {
    let mut frame = vec![0, 0];
    frame.extend(serde_json::to_vec(&value).unwrap());
    socket
        .send(WireMessage::Binary(frame.into()))
        .await
        .unwrap();
}
async fn send_bytes(socket: &mut Socket, frame: &[u8]) {
    socket
        .send(WireMessage::Binary(frame.to_vec().into()))
        .await
        .unwrap();
}

#[tokio::test]
async fn monitor_observes_live_websocket_registration_readiness_and_teardown() {
    let fixture = Fixture::start().await;
    fixture.policy.mobile.store(1, Ordering::Release);
    assert_eq!(fixture.monitor.observe().unwrap().peers.runtimes, 0);
    let lease = fixture.lease("runtime", fixture.policy.account, 1).await;
    let mut runtime = fixture.connect(&lease, "runtime").await.unwrap();
    let initial = fixture.monitor.observe().unwrap();
    assert_eq!(initial.peers.runtimes, 1);
    assert_eq!(initial.occupied_socket_slots, 1);
    let token = fixture.mobile_lease("mobile-one").await;
    let mut mobile = fixture.raw_connect(&token, "runtime").await.unwrap();
    let hello = mobile_frame("mobile-one", b"handshake fixture");
    send_bytes(&mut mobile, &hello).await;
    assert_eq!(receive(&mut runtime).await, hello);
    let before_ready = fixture.monitor.observe().unwrap();
    assert_eq!(before_ready.peers.mobiles, 1);
    assert_eq!(before_ready.peers.ready_mobiles, 0);
    assert_eq!(before_ready.occupied_socket_slots, 2);
    let identity = fixture.relay.authenticate_peer(&token, "runtime").unwrap();
    send_control(
        &mut runtime,
        json!({"type":"peer.ready","clientId":"mobile-one","connectionId":identity.jti}),
    )
    .await;
    let payload = mobile_frame("mobile-one", b"ready fixture");
    send_bytes(&mut runtime, &payload).await;
    assert_eq!(receive(&mut mobile).await, payload);
    assert_eq!(fixture.monitor.observe().unwrap().peers.ready_mobiles, 1);
    mobile.close(None).await.unwrap();
    runtime.close(None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Ok(counts) = fixture.monitor.observe() {
                if counts.occupied_socket_slots == 0 {
                    assert_eq!(counts.peers.runtimes, 0);
                    assert_eq!(counts.peers.mobiles, 0);
                    assert_eq!(counts.peers.ready_mobiles, 0);
                    let totals = counts.transport.unwrap().totals;
                    assert_eq!(totals.upgrade_attempts, 2);
                    assert_eq!(totals.admitted_runtimes, 1);
                    assert_eq!(totals.admitted_mobiles, 1);
                    assert_eq!(totals.received_binary_messages, 3);
                    assert!(totals.received_binary_bytes >= (hello.len() + payload.len()) as u64);
                    assert!(totals.sent_binary_messages >= 2);
                    assert!(totals.sent_binary_bytes >= (hello.len() + payload.len()) as u64);
                    assert_eq!(totals.admission_success_percent(), Some(100.0));
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn transport_metrics_classify_rejected_upgrades_and_failed_renewal() {
    let fixture = Fixture::start().await;
    assert_eq!(
        http_status(
            fixture
                .raw_connect("invalid-fixture", "runtime")
                .await
                .unwrap_err()
        ),
        401
    );
    let lease = fixture.lease("runtime", fixture.policy.account, 1).await;
    fixture.policy.mode.store(0, Ordering::Release);
    assert_eq!(
        http_status(fixture.raw_connect(&lease, "runtime").await.unwrap_err()),
        403
    );
    fixture.policy.mode.store(1, Ordering::Release);
    fixture.policy.mobile.store(1, Ordering::Release);
    let mobile = fixture.mobile_lease("mobile-one").await;
    assert_eq!(
        http_status(fixture.raw_connect(&mobile, "runtime").await.unwrap_err()),
        503
    );
    let mut runtime = fixture.connect(&lease, "runtime").await.unwrap();
    send_control(
        &mut runtime,
        json!({"type":"auth.renew","id":0,"grant":"fixture"}),
    )
    .await;
    expect_close(&mut runtime, 3).await;
    let totals = fixture.monitor.observe().unwrap().transport.unwrap().totals;
    assert_eq!(totals.upgrade_attempts, 4);
    assert_eq!(totals.admitted_runtimes, 1);
    assert_eq!(totals.rejected.credential, 1);
    assert_eq!(totals.rejected.policy, 1);
    assert_eq!(totals.rejected.runtime_offline, 1);
    assert_eq!(totals.renewal_attempts, 1);
    assert_eq!(totals.renewal_failed, 1);
    assert_eq!(totals.renewal_acknowledged, 0);
    assert_eq!(totals.disconnected.protocol, 1);
    assert_eq!(totals.admission_success_percent(), Some(25.0));
    assert_eq!(totals.renewal_success_percent(), Some(0.0));
}

#[tokio::test]
async fn websocket_mobile_and_mcp_share_runtime_without_crossing_channels() {
    let fixture = Fixture::start().await;
    fixture.policy.mobile.store(1, Ordering::Release);
    let token = fixture.mobile_lease("mobile-one").await;
    assert_eq!(
        http_status(fixture.raw_connect(&token, "runtime").await.unwrap_err()),
        503
    );
    let lease = fixture.lease("runtime", fixture.policy.account, 1).await;
    let mut runtime = fixture.connect(&lease, "runtime").await.unwrap();
    let mut mobile = fixture.raw_connect(&token, "runtime").await.unwrap();
    let identity = fixture.relay.authenticate_peer(&token, "runtime").unwrap();
    let hello = mobile_frame("mobile-one", b"handshake fixture");
    send_bytes(&mut mobile, &hello).await;
    assert_eq!(receive(&mut runtime).await, hello);
    // Old runtime output must not cross the new handshake gate.
    send_bytes(&mut runtime, &mobile_frame("mobile-one", b"stale")).await;
    send_control(
        &mut runtime,
        json!({"type":"peer.ready","clientId":"mobile-one","connectionId":identity.jti}),
    )
    .await;
    let opaque = mobile_frame("mobile-one", &[0, 255, 33, 0, 128, 5, 99]);
    send_bytes(&mut runtime, &opaque).await;
    assert_eq!(receive(&mut mobile).await, opaque);
    send_bytes(&mut mobile, &opaque).await;
    assert_eq!(receive(&mut runtime).await, opaque);
    let (id, token) = fixture.call().await;
    let task = fixture.dispatch(token, 15000);
    assert_eq!(data(receive(&mut runtime).await)["id"], id.to_string());
    runtime.send(wire_result(id)).await.unwrap();
    assert!(task.await.unwrap().is_ok());
    // A mobile cannot claim the reserved MCP channel.
    mobile.send(wire_result(id)).await.unwrap();
    expect_close(&mut mobile, 3).await;
    assert_eq!(receive(&mut runtime).await, mobile_frame("mobile-one", &[]));
    let (id, token) = fixture.call().await;
    let task = fixture.dispatch(token, 15000);
    assert_eq!(data(receive(&mut runtime).await)["id"], id.to_string());
    runtime.send(wire_result(id)).await.unwrap();
    assert!(task.await.unwrap().is_ok());
}

#[tokio::test]
async fn websocket_mobile_only_runtime_denies_mcp_and_supports_mobile_renewal_and_replacement() {
    let fixture = Fixture::start().await;
    fixture.policy.mode.store(3, Ordering::Release);
    fixture.policy.mobile.store(1, Ordering::Release);
    let lease = fixture.lease("runtime", fixture.policy.account, 1).await;
    let mut runtime = fixture.connect(&lease, "runtime").await.unwrap();
    let (_, call) = fixture.call().await;
    assert_eq!(
        fixture.dispatch(call, 15000).await.unwrap(),
        Err(RelayError::AccessDenied)
    );
    let token = fixture.mobile_lease("mobile-one").await;
    let mut mobile = fixture.raw_connect(&token, "runtime").await.unwrap();
    let identity = fixture.relay.authenticate_peer(&token, "runtime").unwrap();
    let hello = mobile_frame("mobile-one", b"hello");
    send_bytes(&mut mobile, &hello).await;
    assert_eq!(receive(&mut runtime).await, hello);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let renewed = fixture.mobile_lease("mobile-one").await;
    send_control(
        &mut mobile,
        json!({"type":"auth.renew","id":1,"grant":renewed}),
    )
    .await;
    let ack = receive(&mut mobile).await;
    assert_eq!(&ack[..2], &[0, 0]);
    let ack: serde_json::Value = serde_json::from_slice(&ack[2..]).unwrap();
    assert_eq!(ack["type"], "auth.renewed");
    send_control(
        &mut runtime,
        json!({"type":"peer.ready","clientId":"mobile-one","connectionId":identity.jti}),
    )
    .await;
    let frame = mobile_frame("mobile-one", b"after renewal");
    send_bytes(&mut runtime, &frame).await;
    assert_eq!(receive(&mut mobile).await, frame);
    let token = fixture.mobile_lease("mobile-one").await;
    let mut replacement = fixture.raw_connect(&token, "runtime").await.unwrap();
    expect_close(&mut mobile, 3).await;
    assert_eq!(receive(&mut runtime).await, mobile_frame("mobile-one", &[]));
    send_bytes(&mut replacement, &hello).await;
    assert_eq!(receive(&mut runtime).await, hello);
    // Stale peer.close cannot disconnect the replacement.
    send_control(&mut runtime,json!({"type":"peer.close","clientId":"mobile-one","connectionId":identity.jti,"code":4004})).await;
    let next = fixture.relay.authenticate_peer(&token, "runtime").unwrap();
    send_control(
        &mut runtime,
        json!({"type":"peer.ready","clientId":"mobile-one","connectionId":next.jti}),
    )
    .await;
    send_bytes(&mut runtime, &frame).await;
    assert_eq!(receive(&mut replacement).await, frame);
    let totals = fixture.monitor.observe().unwrap().transport.unwrap().totals;
    assert_eq!(totals.renewal_attempts, 1);
    assert_eq!(totals.renewal_acknowledged, 1);
    assert_eq!(totals.renewal_failed, 0);
    assert_eq!(totals.disconnected.replaced, 1);
    assert_eq!(totals.admitted_mobiles, 2);
    runtime.close(None).await.unwrap();
    expect_close(&mut replacement, 3).await;
}

#[tokio::test]
async fn browser_grant_subprotocol_admits_one_mobile_credential_and_is_not_echoed() {
    let fixture = Fixture::start().await;
    fixture.policy.mobile.store(1, Ordering::Release);
    let connect = |protocols: String, bearer: Option<String>| {
        let url = format!("{}/v1/relay/runtime", fixture.origin);
        async move {
            let mut request = url.into_client_request().unwrap();
            request
                .headers_mut()
                .insert(header::SEC_WEBSOCKET_PROTOCOL, protocols.parse().unwrap());
            if let Some(bearer) = bearer {
                request.headers_mut().insert(
                    header::AUTHORIZATION,
                    format!("Bearer {bearer}").parse().unwrap(),
                );
            }
            connect_async(request).await
        }
    };
    let offer = |grant: &str| format!("{CONTROL_PROTOCOL}, {GRANT_PROTOCOL_PREFIX}{grant}");
    let runtime = fixture.lease("runtime", fixture.policy.account, 1).await;
    let _runtime = fixture.connect(&runtime, "runtime").await.unwrap();

    let mobile = fixture.mobile_lease("mobile-browser").await;
    let (_socket, response) = connect(offer(&mobile), None).await.unwrap();
    assert_eq!(
        response.headers()[header::SEC_WEBSOCKET_PROTOCOL],
        CONTROL_PROTOCOL
    );

    let second = fixture.mobile_lease("mobile-second").await;
    for (protocols, bearer) in [
        (offer(&second), Some(second.clone())),
        (
            format!("{}, {GRANT_PROTOCOL_PREFIX}{second}", offer(&second)),
            None,
        ),
        (offer("invalid"), None),
        (CONTROL_PROTOCOL.to_owned(), None),
        // A Runtime Host never authenticates the browser way.
        (
            offer(&fixture.lease("runtime", fixture.policy.account, 1).await),
            None,
        ),
    ] {
        assert_eq!(
            http_status(connect(protocols, bearer).await.unwrap_err()),
            401
        );
    }
}

#[tokio::test]
async fn websocket_without_version_header_is_outdated_and_revocations_are_confirmed() {
    let fixture = Fixture::start().await;
    let account = fixture.policy.account;
    let lease = fixture.lease("runtime", account, 1).await;
    let mut request = format!("{}/v1/relay/runtime", fixture.origin)
        .into_client_request()
        .unwrap();
    request.headers_mut().insert(
        header::AUTHORIZATION,
        format!("Bearer {lease}").parse().unwrap(),
    );
    let (_old, _) = connect_async(request).await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while fixture
            .relay
            .test_connection_id(account, "runtime")
            .is_none()
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let (_, token) = fixture.call().await;
    assert_eq!(
        fixture.dispatch(token, 1000).await.unwrap(),
        Err(RelayError::HostOutdated)
    );
    let grant = Uuid::new_v4();
    assert!(!fixture.relay.revoke(account, "runtime", grant));

    let lease = fixture.lease("runtime", account, 1).await;
    let mut socket = fixture.connect(&lease, "runtime").await.unwrap();
    // The new socket may still be announcing its version.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!fixture.relay.revoke(account, "runtime", grant));
    assert_eq!(
        data(receive(&mut socket).await),
        json!({"type":"mcp.revoke","grantId":grant})
    );
    let mut answer = b"\x00\x04~mcp".to_vec();
    answer.extend(serde_json::to_vec(&json!({"type":"mcp.revoked","grantId":grant})).unwrap());
    send_bytes(&mut socket, &answer).await;
    tokio::time::timeout(Duration::from_secs(2), async {
        while !fixture.relay.revoke(account, "runtime", grant) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn an_unproven_login_cannot_take_the_place_of_an_external_computer() {
    let fixture = Fixture::start().await;
    let account = fixture.policy.account;
    let proven = fixture.lease("runtime", account, 1).await;
    let _computer = fixture.connect(&proven, "runtime").await.unwrap();
    let current = fixture.relay.test_connection_id(account, "runtime");
    assert!(current.is_some());

    // The access policy of this fixture is read, so a proof is needed.
    let unproven = fixture.unproven_lease().await;
    let mut other = fixture.raw_connect(&unproven, "runtime").await.unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(message)) = other.next().await {
            if matches!(message, WireMessage::Close(_)) {
                break;
            }
        }
    });
    closed.await.unwrap();
    assert_eq!(
        fixture.relay.test_connection_id(account, "runtime"),
        current
    );
}

#[tokio::test]
async fn an_older_computer_without_external_access_needs_no_proof() {
    let fixture = Fixture::start().await;
    fixture.policy.mode.store(3, Ordering::Release);
    let unproven = fixture.unproven_lease().await;
    let _computer = fixture.connect(&unproven, "runtime").await.unwrap();
}

#[tokio::test]
async fn a_login_token_is_not_a_relay_grant() {
    let fixture = Fixture::start().await;
    let token = fixture
        .tokens
        .issue(
            fixture.policy.account,
            Uuid::new_v4(),
            "runtime",
            crate::api_models::ClientKind::Runtime,
            chrono::Utc::now(),
        )
        .await
        .unwrap();
    assert!(fixture.raw_connect(&token, "runtime").await.is_err());
}
