//! Staged Rust relay WebSocket transport. Mobile data is routed opaquely;
//! MCP calls use their separate reserved channel. Not mounted in production.
use crate::{
    mcp_relay::{McpAccess, McpRelay, RelayError, RuntimeIdentity, RuntimeLink},
    mobile_relay::{
        frame_parts, LivePeers, MobileRelay, PeerGuard, PeerIdentity, Role, FRAME_LIMIT, MCP_ID,
    },
};
use async_trait::async_trait;
use axum::{
    extract::{
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::Semaphore,
    time::{Instant, MissedTickBehavior},
};

const CONTROL_PROTOCOL: &str = "alera-relay-control-v1";
/// A Host that understands version 2 of the MCP frames says so here.
const MCP_VERSION_HEADER: &str = "alera-mcp-version";
/// Browsers cannot set `Authorization` on a WebSocket. They offer the grant as
/// one extra subprotocol, which is never echoed back in the response.
pub(crate) const GRANT_PROTOCOL_PREFIX: &str = "alera-relay-grant.";
const MAX_CONTROL_BYTES: usize = 16 * 1024;
const POLICY_TIMEOUT: Duration = Duration::from_secs(2);
const POLICY_INTERVAL: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const HEARTBEAT: Duration = Duration::from_secs(20);
const IDLE_LIMIT: Duration = Duration::from_secs(40);

#[path = "relay_transport_metrics.rs"]
mod transport_metrics;
pub(crate) use transport_metrics::TransportSnapshot;
use transport_metrics::{Attempt, Disconnect, Metrics, Rejection};

/// Implementations must check live account, registered device and key,
/// runtime ownership, and consent. None means denied. Some(Off) allows
/// the runtime mobile relay, but not MCP. Mobile defaults to denied.
#[async_trait]
pub(crate) trait RuntimeAuthorizer: Send + Sync {
    async fn authorize(&self, identity: &RuntimeIdentity) -> Result<Option<McpAccess>, ()>;
    /// A phone or another Host that connects to a Host.
    async fn authorize_client(&self, _identity: &PeerIdentity) -> Result<bool, ()> {
        Ok(false)
    }
    /// Full verified peer identity, including the signed lease ID.
    async fn authorize_peer(&self, identity: &PeerIdentity) -> Result<Option<McpAccess>, ()> {
        match identity.role {
            Role::Runtime => {
                self.authorize(&RuntimeIdentity {
                    account: identity.account,
                    runtime: identity.runtime.clone(),
                    key_version: identity.key_version,
                    public_key: identity.client_key.clone(),
                    expires: identity.expires,
                })
                .await
            }
            Role::Mobile | Role::Host => self
                .authorize_client(identity)
                .await
                .map(|allowed| allowed.then_some(McpAccess::Off)),
        }
    }
    /// Optional durable admission hook for verified signed credentials.
    /// A storage-backed authorizer must atomically recheck live access and consume the lease.
    async fn admit_lease(&self, _identity: &PeerIdentity, _policy: McpAccess) -> Result<bool, ()> {
        Ok(true)
    }
    /// Best-effort update of the connected device's source IP and last
    /// connection timestamp. Implementations must never log `client_ip`.
    async fn record_connection(&self, _identity: &PeerIdentity, _client_ip: Option<&str>) {}
}

/// What the upgrade request offered to speak.
/// A computer that MCP clients may reach receives their calls, so a login
/// that only claims to be it must not take its place.
fn unproven_computer(identity: &PeerIdentity, policy: McpAccess) -> bool {
    identity.role == Role::Runtime && policy != McpAccess::Off && !identity.proven
}

/// What the upgrade request offered to speak.
#[derive(Clone, Copy)]
struct Offered {
    control: bool,
    mcp_v2: bool,
}

#[derive(Clone)]
struct RelayState {
    idle_limit: Duration,
    relay: McpRelay,
    mobile: MobileRelay,
    authorizer: Arc<dyn RuntimeAuthorizer>,
    // Register/renew runtime generations in the two registries without an
    // interleaving competing upgrade. Never held across network I/O.
    admission: Arc<Mutex<()>>,
    // Counts pending upgrades and complete socket lifetimes, even during
    // replacement/retirement. No unbounded queue of waiting sockets.
    sockets: Arc<Semaphore>,
    metrics: Arc<Metrics>,
}

#[derive(Clone)]
pub(crate) struct RelayMonitor {
    idle_limit: Duration,
    mobile: MobileRelay,
    admission: Arc<Mutex<()>>,
    sockets: Arc<Semaphore>,
    socket_limit: usize,
    metrics: Arc<Metrics>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RelayObservation {
    pub(crate) peers: LivePeers,
    pub(crate) occupied_socket_slots: usize,
    pub(crate) socket_limit: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) transport: Option<TransportSnapshot>,
}

impl RelayMonitor {
    pub(crate) fn new(socket_limit: usize) -> Self {
        Self {
            idle_limit: IDLE_LIMIT,
            mobile: MobileRelay::new(),
            admission: Arc::new(Mutex::new(())),
            sockets: Arc::new(Semaphore::new(socket_limit)),
            socket_limit,
            metrics: Arc::new(Metrics::new()),
        }
    }

    pub(crate) fn with_idle_limit(mut self, idle_limit: Duration) -> Self {
        self.idle_limit = idle_limit;
        self
    }

    pub(crate) fn presence_keys(&self) -> Result<Vec<String>, RelayError> {
        let _guard = self.admission.lock().map_err(|_| RelayError::Busy)?;
        self.mobile.presence_keys()
    }

    pub(crate) fn observe(&self) -> Result<RelayObservation, RelayError> {
        let _guard = self.admission.lock().map_err(|_| RelayError::Busy)?;
        let peers = self.mobile.live_peers()?;
        let occupied_socket_slots = self
            .socket_limit
            .saturating_sub(self.sockets.available_permits());
        // Teardown may complete after the registry was sampled. Never emit
        // contradictory counters; the next observation will retry.
        if peers.runtimes.saturating_add(peers.mobiles) > occupied_socket_slots {
            return Err(RelayError::Busy);
        }
        Ok(RelayObservation {
            peers,
            occupied_socket_slots,
            socket_limit: self.socket_limit,
            transport: Some(self.metrics.snapshot()),
        })
    }
}

pub(crate) fn router(relay: McpRelay, authorizer: Arc<dyn RuntimeAuthorizer>) -> Router {
    router_with_limit(relay, authorizer, 64)
}

pub(crate) fn router_with_limit(
    relay: McpRelay,
    authorizer: Arc<dyn RuntimeAuthorizer>,
    socket_limit: usize,
) -> Router {
    router_with_monitor(relay, authorizer, RelayMonitor::new(socket_limit))
}

pub(crate) fn router_with_monitor(
    relay: McpRelay,
    authorizer: Arc<dyn RuntimeAuthorizer>,
    monitor: RelayMonitor,
) -> Router {
    Router::new()
        .route("/v1/relay/{runtime_id}", get(upgrade))
        .with_state(RelayState {
            idle_limit: monitor.idle_limit,
            relay,
            mobile: monitor.mobile,
            authorizer,
            admission: monitor.admission,
            sockets: monitor.sockets,
            metrics: monitor.metrics,
        })
}

async fn access(state: &RelayState, identity: &PeerIdentity) -> Result<McpAccess, StatusCode> {
    let decision = state.authorizer.authorize_peer(identity);
    match tokio::time::timeout(POLICY_TIMEOUT, decision).await {
        Ok(Ok(Some(policy))) => Ok(policy),
        Ok(Ok(None)) => Err(StatusCode::FORBIDDEN),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}
fn status(error: RelayError) -> StatusCode {
    match error {
        RelayError::InvalidCredential => StatusCode::UNAUTHORIZED,
        RelayError::Replay => StatusCode::CONFLICT,
        RelayError::Busy => StatusCode::TOO_MANY_REQUESTS,
        RelayError::Offline => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::FORBIDDEN,
    }
}

fn access_rejection(status: StatusCode) -> Rejection {
    if status == StatusCode::FORBIDDEN {
        Rejection::Policy
    } else {
        Rejection::AuthorizationUnavailable
    }
}

/// Returns the single presented grant and whether it came from a browser.
/// Two credentials are ambiguous and rejected rather than ranked.
fn upgrade_credential(headers: &HeaderMap) -> Option<(&str, bool)> {
    let mut bearer = headers.get_all(header::AUTHORIZATION).iter();
    let mut offered = headers
        .get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|value| value.trim().strip_prefix(GRANT_PROTOCOL_PREFIX));
    let (token, browser) = match (bearer.next(), offered.next()) {
        (Some(value), None) => (value.to_str().ok()?.strip_prefix("Bearer ")?, false),
        (None, Some(token)) => (token, true),
        _ => return None,
    };
    (bearer.next().is_none() && offered.next().is_none() && token.len() <= 16 * 1024)
        .then_some((token, browser))
}

async fn upgrade(
    State(state): State<RelayState>,
    Path(runtime): Path<String>,
    extensions: axum::http::Extensions,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let client_ip = extensions
        .get::<crate::private_admission::ClientIp>()
        .and_then(|value| value.0)
        .map(|ip| ip.to_string());
    let attempt = state.metrics.attempt();
    let Some((token, browser)) = upgrade_credential(&headers) else {
        attempt.reject(Rejection::Credential);
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let identity = match state.relay.authenticate_peer(token, &runtime) {
        Ok(identity) => identity,
        Err(error) => {
            attempt.reject(error.into());
            return status(error).into_response();
        }
    };
    // Only a client device connects from a browser, never a Runtime Host.
    if browser && identity.role != Role::Mobile {
        attempt.reject(Rejection::Credential);
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Ok(slot) = state.sockets.clone().try_acquire_owned() else {
        attempt.reject(Rejection::Capacity);
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "1")],
        )
            .into_response();
    };
    let policy = match access(&state, &identity).await {
        Ok(policy) => policy,
        Err(error) => {
            attempt.reject(access_rejection(error));
            return error.into_response();
        }
    };
    if let Err(error) = state.mobile.preflight(&identity) {
        attempt.reject(error.into());
        return status(error).into_response();
    }
    let negotiated = headers
        .get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .any(|h| {
            h.to_str()
                .is_ok_and(|v| v.split(',').any(|p| p.trim() == CONTROL_PROTOCOL))
        });
    let offered = Offered {
        control: negotiated,
        mcp_v2: headers
            .get(MCP_VERSION_HEADER)
            .is_some_and(|value| value.as_bytes() == b"2"),
    };
    let token = token.to_owned();
    ws.protocols([CONTROL_PROTOCOL])
        .max_frame_size(FRAME_LIMIT)
        .max_message_size(FRAME_LIMIT)
        .write_buffer_size(0)
        .max_write_buffer_size(FRAME_LIMIT + 4096)
        .on_upgrade(move |socket| async move {
            let _slot = slot;
            serve(
                socket, state, identity, token, policy, offered, attempt, client_ip,
            )
            .await;
        })
}

async fn send(
    socket: &mut WebSocket,
    guard: &mut PeerGuard,
    message: Message,
    metrics: &Metrics,
) -> bool {
    let binary_bytes = match &message {
        Message::Binary(bytes) => Some(bytes.len()),
        _ => None,
    };
    tokio::select! {
        biased;
        _ = guard.closed() => false,
        result = tokio::time::timeout(WRITE_TIMEOUT, socket.send(message)) => match result {
            Ok(Ok(())) => {
                if let Some(bytes) = binary_bytes { metrics.sent(bytes); }
                true
            }
            Ok(Err(_)) => { metrics.write_error(); false }
            Err(_) => { metrics.write_timeout(); false }
        },
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum Control {
    #[serde(rename = "auth.renew")]
    Renew { id: u64, grant: String },
    #[serde(rename = "peer.ready")]
    Ready {
        #[serde(rename = "clientId")]
        client: String,
        #[serde(rename = "connectionId")]
        connection: String,
    },
    #[serde(rename = "peer.close")]
    Close {
        #[serde(rename = "clientId")]
        client: String,
        #[serde(rename = "connectionId")]
        connection: String,
        code: Option<u16>,
    },
}

fn control(value: serde_json::Value) -> Option<Message> {
    let mut bytes = vec![0, 0];
    bytes.extend(serde_json::to_vec(&value).ok()?);
    Some(Message::Binary(bytes.into()))
}
async fn next_mcp(link: &mut Option<RuntimeLink>) -> Option<Vec<u8>> {
    match link {
        Some(link) => link.next_frame().await,
        None => std::future::pending().await,
    }
}
async fn close(socket: &mut WebSocket, code: u16) {
    let _ = tokio::time::timeout(
        Duration::from_millis(250),
        socket.send(Message::Close(Some(CloseFrame {
            code,
            reason: "relay closed".into(),
        }))),
    )
    .await;
}

#[allow(clippy::too_many_arguments)] // One value per part of an accepted connection.
async fn serve(
    mut socket: WebSocket,
    state: RelayState,
    mut identity: PeerIdentity,
    token: String,
    policy: McpAccess,
    offered: Offered,
    attempt: Attempt,
    client_ip: Option<String>,
) {
    let negotiated = offered.control;
    match access(&state, &identity).await {
        Ok(current) if current == policy && !unproven_computer(&identity, policy) => {}
        Ok(_) => {
            attempt.reject(Rejection::Policy);
            return;
        }
        Err(error) => {
            attempt.reject(access_rejection(error));
            return;
        }
    }
    match tokio::time::timeout(
        POLICY_TIMEOUT,
        state.authorizer.admit_lease(&identity, policy),
    )
    .await
    {
        Ok(Ok(true)) => {}
        result => {
            attempt.reject(if matches!(result, Ok(Ok(false))) {
                Rejection::LeaseRejected
            } else {
                Rejection::AuthorizationUnavailable
            });
            close(&mut socket, 4003).await;
            return;
        }
    }
    let registered = (|| {
        let _lock = state.admission.lock().map_err(|_| RelayError::Busy)?;
        let peer = state.mobile.register(identity.clone(), negotiated)?;
        let mcp = match identity.role {
            Role::Runtime => Some(state.relay.register(&token, policy)?),
            Role::Mobile | Role::Host => None,
        };
        if let Some(link) = mcp.as_ref().filter(|_| offered.mcp_v2) {
            link.speak_v2();
        }
        Ok::<_, RelayError>((peer, mcp))
    })();
    let (mut peer, mut mcp) = match registered {
        Ok(registered) => registered,
        Err(error) => {
            attempt.reject(error.into());
            close(&mut socket, 1013).await;
            return;
        }
    };
    let connection = attempt.admit(identity.role);
    let _ = tokio::time::timeout(
        POLICY_TIMEOUT,
        state
            .authorizer
            .record_connection(&identity, client_ip.as_deref()),
    )
    .await;
    drop(token);
    let mut guard = peer.guard();
    let mut policy_tick =
        tokio::time::interval_at(Instant::now() + POLICY_INTERVAL, POLICY_INTERVAL);
    policy_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut heartbeat = tokio::time::interval_at(Instant::now() + HEARTBEAT, HEARTBEAT);
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut last_received = Instant::now();
    let mut reason = None;

    let code = loop {
        tokio::select! {
            closed = guard.closed() => break closed,
            _ = policy_tick.tick() => {
                let current = tokio::select! {
                    biased;
                    closed = guard.closed() => break closed,
                    current = access(&state,&identity) => current,
                };
                if current != Ok(policy) { break 4003; }
            }
            _ = heartbeat.tick() => {
                if last_received.elapsed() >= state.idle_limit { reason = Some(Disconnect::IdleTimeout); break 1013; }
                if !send(&mut socket,&mut guard,Message::Ping(Vec::new().into()),&state.metrics).await { reason = Some(Disconnect::WriteFailed); break 1013; }
            }
            packet = peer.next_frame() => {
                let Some(packet) = packet else { break 4002; };
                // Keep the charged packet alive for the full bounded write.
                if !send(&mut socket,&mut guard,Message::Binary(packet.bytes.clone()),&state.metrics).await { reason = Some(Disconnect::WriteFailed); break 1013; }
            }
            frame = next_mcp(&mut mcp) => {
                let Some(frame) = frame else { break 4002; };
                if !send(&mut socket,&mut guard,Message::Binary(frame.into()),&state.metrics).await { reason = Some(Disconnect::WriteFailed); break 1013; }
            }
            received = socket.recv() => {
                last_received = Instant::now();
                if let Some(Ok(Message::Binary(bytes))) = &received {
                    state.metrics.received(bytes.len());
                }
                match received {
                    Some(Ok(Message::Binary(bytes))) if bytes.starts_with(&[0,0]) => {
                        if !negotiated || bytes.len() > MAX_CONTROL_BYTES { break 1007; }
                        let Ok(command) = serde_json::from_slice::<Control>(&bytes[2..]) else { break 1007; };
                        match command {
                            Control::Renew {id,grant} => {
                                let renewal = state.metrics.renewal();
                                if id == 0 || id > 9_007_199_254_740_991 { break 1007; }
                                let Ok(next) = state.relay.authenticate_peer(&grant,&identity.runtime) else { break 4003; };
                                if !identity.same_identity(&next) || next.expires <= identity.expires { break 4003; }
                                let current = tokio::select! {
                                    biased;
                                    closed = guard.closed() => break closed,
                                    current = access(&state,&next) => current,
                                };
                                if current != Ok(policy) || unproven_computer(&next, policy) { break 4003; }
                                let admitted = tokio::select! {
                                    biased;
                                    closed = guard.closed() => break closed,
                                    result = tokio::time::timeout(POLICY_TIMEOUT,state.authorizer.admit_lease(&next,policy)) => result,
                                };
                                if !matches!(admitted,Ok(Ok(true))) { break 4003; }
                                let renewed = (|| {
                                    let _lock = state.admission.lock().map_err(|_| RelayError::Busy)?;
                                    peer.renew(next.clone())?;
                                    if let Some(link) = mcp.as_mut() { link.renew(&grant)?; }
                                    Ok::<_,RelayError>(())
                                })();
                                if renewed.is_err() { break 4003; }
                                identity = next;
                                let Some(ack) = control(json!({"type":"auth.renewed","id":id,"expiresAt":identity.expires})) else { break 1013; };
                                if !send(&mut socket,&mut guard,ack,&state.metrics).await { reason = Some(Disconnect::WriteFailed); break 1013; }
                                renewal.acknowledge();
                            }
                            Control::Ready {client,connection} => {
                                if peer.peer_control("peer.ready",&client,&connection,None).is_err() { break 1008; }
                            }
                            Control::Close {client,connection,code} => {
                                if peer.peer_control("peer.close",&client,&connection,code).is_err() { break 1008; }
                            }
                        }
                    }
                    Some(Ok(Message::Binary(bytes))) => {
                        let Ok((id,_)) = frame_parts(&bytes) else { break 1007; };
                        if id == MCP_ID {
                            let Some(link) = mcp.as_ref() else { break 1008; };
                            if link.accept_result(&bytes).is_err() { break 1007; }
                        } else if let Err(error) = peer.forward(bytes) {
                            reason = match error {
                                RelayError::Busy => Some(Disconnect::CapacityOrRetired),
                                RelayError::Offline => Some(Disconnect::PeerUnavailable),
                                _ => None,
                            };
                            break 1008;
                        }
                    }
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {},
                    Some(Ok(Message::Close(_))) => break 1000,
                    None => { reason = Some(Disconnect::TransportLost); break 1000; }
                    Some(Err(_)) => { reason = Some(Disconnect::TransportLost); break 1007; }
                    _ => break 1007,
                }
            }
        }
    };
    // Preserve the explicit replacement code (4001), even if the queue or
    // MCP link closed first. The runtime must not retry a replaced socket.
    let retired = guard.retirement_code();
    let reason = retired
        .map(Disconnect::from_code)
        .or(reason)
        .unwrap_or_else(|| Disconnect::from_code(code));
    let code = retired.unwrap_or(code);
    drop(mcp);
    drop(peer);
    connection.finish(reason);
    close(&mut socket, code).await;
}

#[cfg(test)]
#[path = "mcp_websocket_tests.rs"]
mod tests;
