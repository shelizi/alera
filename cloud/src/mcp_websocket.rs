//! Opt-in WebSocket adapter for the staged MCP-only Rust gateway.
//! Not mounted by the production router. A real deployment must supply a
//! live account/device/consent authorizer and TLS (e.g. Caddy), plus the
//! authenticated OAuth call admission path. Mobile relay is separate.

use std::{sync::Arc, time::Duration};

use crate::mcp_relay::{LinkGuard, McpAccess, McpRelay, RuntimeIdentity};
use async_trait::async_trait;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use serde::Deserialize;
use serde_json::json;
use tokio::time::{Instant, MissedTickBehavior};

const CONTROL_PROTOCOL: &str = "alera-relay-control-v1";
const MAX_FRAME_BYTES: usize = 1024 * 1024;
const MAX_CONTROL_BYTES: usize = 16 * 1024 + 512;
const POLICY_TIMEOUT: Duration = Duration::from_secs(2);
const POLICY_INTERVAL: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const HEARTBEAT: Duration = Duration::from_secs(20);
const IDLE_LIMIT: Duration = Duration::from_secs(40);

/// The adapter never trusts a client-supplied access flag. Implementations
/// must check live account status, current registered key, runtime ownership,
/// and configured MCP access. None means denied; errors mean unavailable.
#[async_trait]
pub(crate) trait RuntimeAuthorizer: Send + Sync {
    async fn authorize(&self, identity: &RuntimeIdentity) -> Result<Option<McpAccess>, ()>;
}

#[derive(Clone)]
struct RelayState {
    relay: McpRelay,
    authorizer: Arc<dyn RuntimeAuthorizer>,
}

/// Separate router, deliberately not merged into the current Cloud router.
/// This listener carries only Remote MCP frames, not mobile encrypted data.
pub(crate) fn router(relay: McpRelay, authorizer: Arc<dyn RuntimeAuthorizer>) -> Router {
    Router::new()
        .route("/v1/relay/{runtime_id}", get(upgrade))
        .with_state(RelayState { relay, authorizer })
}

async fn access(state: &RelayState, identity: &RuntimeIdentity) -> Result<McpAccess, StatusCode> {
    match tokio::time::timeout(POLICY_TIMEOUT, state.authorizer.authorize(identity)).await {
        Ok(Ok(Some(policy))) if policy != McpAccess::Off => Ok(policy),
        Ok(Ok(_)) => Err(StatusCode::FORBIDDEN),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

async fn upgrade(
    State(state): State<RelayState>,
    Path(runtime): Path<String>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    // No token in URL, query string or WebSocket payload before authentication.
    // Reject ambiguous duplicate credentials.
    let mut credentials = headers.get_all(header::AUTHORIZATION).iter();
    let Some(token) = credentials
        .next()
        .and_then(|h| h.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
    else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if credentials.next().is_some() || token.len() > 16 * 1024 {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Ok(identity) = state.relay.authenticate(token, &runtime) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let policy = match access(&state, &identity).await {
        Ok(policy) => policy,
        Err(status) => return status.into_response(),
    };
    let negotiated = headers
        .get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .any(|h| {
            h.to_str()
                .is_ok_and(|v| v.split(',').any(|p| p.trim() == CONTROL_PROTOCOL))
        });
    let token = token.to_owned();
    // Register only AFTER the WebSocket handshake succeeded. A failed
    // upgrade cannot replace an existing live connection.
    ws.protocols([CONTROL_PROTOCOL])
        .max_frame_size(MAX_FRAME_BYTES)
        .max_message_size(MAX_FRAME_BYTES)
        .write_buffer_size(0)
        .max_write_buffer_size(MAX_FRAME_BYTES + 4096)
        .on_upgrade(move |socket| serve(socket, state, identity, token, policy, negotiated))
}

async fn send(socket: &mut WebSocket, guard: &mut LinkGuard, message: Message) -> bool {
    tokio::select! {
        biased;
        _ = guard.closed() => false,
        result = tokio::time::timeout(WRITE_TIMEOUT, socket.send(message)) => matches!(result, Ok(Ok(()))),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Renewal {
    #[serde(rename = "type")]
    kind: String,
    id: u64,
    grant: String,
}

fn control(value: serde_json::Value) -> Option<Message> {
    let mut bytes = vec![0, 0];
    bytes.extend(serde_json::to_vec(&value).ok()?);
    Some(Message::Binary(bytes.into()))
}

async fn serve(
    mut socket: WebSocket,
    state: RelayState,
    mut identity: RuntimeIdentity,
    token: String,
    policy: McpAccess,
    negotiated: bool,
) {
    // Recheck after the HTTP upgrade, then consume the signed lease. Never
    // retain the initial token after registration.
    if access(&state, &identity).await != Ok(policy) {
        return;
    }
    let Ok(mut link) = state.relay.register(&token, policy) else {
        return;
    };
    drop(token);
    let mut guard = link.guard();
    let mut policy_tick =
        tokio::time::interval_at(Instant::now() + POLICY_INTERVAL, POLICY_INTERVAL);
    policy_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut heartbeat = tokio::time::interval_at(Instant::now() + HEARTBEAT, HEARTBEAT);
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut last_received = Instant::now();

    loop {
        tokio::select! {
            biased;
            _ = guard.closed() => break,
            _ = policy_tick.tick() => {
                // A change of access, revoked key/account or an unavailable
                // authorizer retires the entire link; no stale queued calls.
                let current = tokio::select! {
                    biased;
                    _ = guard.closed() => break,
                    current = access(&state, &identity) => current,
                };
                if current != Ok(policy) { break; }
            }
            _ = heartbeat.tick() => {
                if last_received.elapsed() >= IDLE_LIMIT { break; }
                if !send(&mut socket, &mut guard, Message::Ping(Vec::new().into())).await { break; }
            }
            frame = link.next_frame() => {
                let Some(frame) = frame else { break; };
                if !send(&mut socket, &mut guard, Message::Binary(frame.into())).await { break; }
            }
            received = socket.recv() => {
                last_received = Instant::now();
                match received {
                    Some(Ok(Message::Binary(bytes))) if bytes.starts_with(&[0,0]) => {
                        if !negotiated || bytes.len() > MAX_CONTROL_BYTES { break; }
                        let Ok(renewal) = serde_json::from_slice::<Renewal>(&bytes[2..]) else { break; };
                        if renewal.kind != "auth.renew" || renewal.id == 0 { break; }
                        let Ok(next) = state.relay.authenticate(&renewal.grant, &identity.runtime) else { break; };
                        if next.account != identity.account || next.key_version != identity.key_version
                            || next.public_key != identity.public_key || next.expires <= identity.expires
                        { break; }
                        let current = tokio::select! {
                            biased;
                            _ = guard.closed() => break,
                            current = access(&state, &next) => current,
                        };
                        if current != Ok(policy) || link.renew(&renewal.grant).is_err() { break; }
                        identity = next;
                        let Some(ack) = control(json!({"type":"auth.renewed","id":renewal.id,"expiresAt":identity.expires})) else { break; };
                        if !send(&mut socket, &mut guard, ack).await { break; }
                    }
                    Some(Ok(Message::Binary(bytes))) => {
                        // Only the reserved MCP result channel is accepted.
                        // Other IDs and malformed results retire the link.
                        if link.accept_result(&bytes).is_err() { break; }
                    }
                    // Axum handles incoming ping/pong frames automatically.
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {},
                    _ => break,
                }
            }
        }
    }
    // Settle pending callers before attempting a bounded close handshake.
    drop(link);
    let _ = tokio::time::timeout(
        Duration::from_millis(250),
        socket.send(Message::Close(None)),
    )
    .await;
}

#[cfg(test)]
#[path = "mcp_websocket_tests.rs"]
mod tests;
