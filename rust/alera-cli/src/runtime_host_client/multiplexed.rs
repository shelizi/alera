use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio::time::{sleep_until, Instant};

use super::connection_health::{
    ConnectCooldown, HeartbeatTracker, HostConnectFailure, HEARTBEAT_INTERVAL, HEARTBEAT_TIMEOUT,
};
use super::RuntimeHostRpcClient;

const MAX_HOST_FRAME_BYTES: usize = 4 * 1024 * 1024;
const COMMAND_CHANNEL_CAPACITY: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ConnectionEvent {
    Connected,
    Busy {
        reason: &'static str,
        elapsed_ms: u64,
    },
    Disconnected {
        reason: &'static str,
        elapsed_ms: u64,
    },
    /// The Host tells this only to an App connection.
    ManagementSessionChanged(String),
    /// The Host changed the Bot list or one of its conversations.
    ManagementBotsChanged,
    /// The Host changed something shown in the group chat.
    RoomsChanged,
    /// The Host changed persisted workspace tabs. None refreshes all workspaces.
    WorkspaceTabsChanged(Option<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MultiplexError {
    NotConnected {
        reason: &'static str,
        elapsed_ms: u64,
    },
    Timeout {
        elapsed_ms: u64,
    },
    HostRejected {
        message: String,
        /// Says which refusal it is, when the Host named one.
        code: Option<String>,
        elapsed_ms: u64,
    },
}

impl MultiplexError {
    pub(crate) fn error_kind(&self) -> &'static str {
        match self {
            Self::NotConnected { reason, .. } => reason,
            Self::Timeout { .. } => "timeout",
            Self::HostRejected { .. } => "host_error",
        }
    }

    pub(crate) fn elapsed_ms(&self) -> u64 {
        match self {
            Self::NotConnected { elapsed_ms, .. }
            | Self::Timeout { elapsed_ms }
            | Self::HostRejected { elapsed_ms, .. } => *elapsed_ms,
        }
    }

    pub(crate) fn is_disconnected(&self) -> bool {
        matches!(self, Self::NotConnected { .. })
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct HeartbeatConfig {
    pub(crate) interval: Duration,
    pub(crate) probe_timeout: Duration,
    pub(crate) failure_limit: u32,
}

impl Default for HeartbeatConfig {
    fn default() -> Self {
        Self {
            interval: HEARTBEAT_INTERVAL,
            probe_timeout: HEARTBEAT_TIMEOUT,
            failure_limit: super::connection_health::HEARTBEAT_FAILURE_LIMIT,
        }
    }
}

#[derive(Debug, Deserialize)]
struct IncomingFrame {
    id: Option<i64>,
    ok: Option<bool>,
    payload: Option<Value>,
    error: Option<String>,
    #[serde(rename = "errorCode")]
    error_code: Option<String>,
    event: Option<String>,
}

enum DriverCommand {
    Request {
        request_type: String,
        payload: Value,
        timeout: Duration,
        reply: oneshot::Sender<Result<Value, MultiplexError>>,
    },
    Shutdown,
}

struct PendingEntry {
    started: Instant,
    deadline: Instant,
    kind: PendingKind,
}

enum PendingKind {
    Caller(oneshot::Sender<Result<Value, MultiplexError>>),
    HeartbeatProbe,
}

#[derive(Clone)]
pub(crate) struct MultiplexedHostConnection {
    tx: mpsc::Sender<DriverCommand>,
}

impl MultiplexedHostConnection {
    pub(crate) fn from_client_with_heartbeat(
        client: RuntimeHostRpcClient,
        heartbeat_config: HeartbeatConfig,
        events: Option<mpsc::UnboundedSender<ConnectionEvent>>,
    ) -> Self {
        let (lines, writer, next_id) = client.into_terminal_stream_parts();
        let reader = lines.into_inner();
        let (tx, rx) = mpsc::channel(COMMAND_CHANNEL_CAPACITY);
        tokio::spawn(run_driver(reader, writer, next_id, heartbeat_config, rx, events));
        Self { tx }
    }

    pub(crate) async fn request(
        &self,
        request_type: &str,
        payload: Value,
        timeout: Duration,
    ) -> Result<Value, MultiplexError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(DriverCommand::Request {
                request_type: request_type.to_owned(),
                payload,
                timeout,
                reply: reply_tx,
            })
            .await
            .map_err(|_| MultiplexError::NotConnected {
                reason: "disconnected",
                elapsed_ms: 0,
            })?;
        reply_rx.await.unwrap_or(Err(MultiplexError::NotConnected {
            reason: "disconnected",
            elapsed_ms: 0,
        }))
    }

    #[allow(dead_code)]
    pub(crate) async fn shutdown(&self) {
        let _ = self.tx.send(DriverCommand::Shutdown).await;
    }
}

fn management_change(event: &str, payload: Option<&Value>) -> Option<ConnectionEvent> {
    match event {
        "managementSessionChanged" => {
            let id = payload?["managementSessionId"].as_str()?;
            (1..=128)
                .contains(&id.len())
                .then(|| ConnectionEvent::ManagementSessionChanged(id.to_owned()))
        }
        "managementBotsChanged" => Some(ConnectionEvent::ManagementBotsChanged),
        "roomsChanged" => Some(ConnectionEvent::RoomsChanged),
        "workspaceTabsChanged" => {
            let workspace_id = payload
                .and_then(|payload| payload["workspaceId"].as_str())
                .filter(|id| !id.is_empty() && id.len() <= 256)
                .map(str::to_owned);
            Some(ConnectionEvent::WorkspaceTabsChanged(workspace_id))
        }
        _ => None,
    }
}

async fn read_bounded_line(reader: &mut BufReader<OwnedReadHalf>) -> std::io::Result<Option<String>> {
    let mut bytes = Vec::new();
    let read = reader
        .take((MAX_HOST_FRAME_BYTES + 1) as u64)
        .read_until(b'\n', &mut bytes)
        .await?;
    if read == 0 {
        return Ok(None);
    }
    if bytes.len() > MAX_HOST_FRAME_BYTES || bytes.last() != Some(&b'\n') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "host frame exceeded limit or truncated",
        ));
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

async fn write_frame(
    writer: &mut OwnedWriteHalf,
    id: i64,
    request_type: &str,
    payload: &Value,
) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(&json!({
        "id": id,
        "type": request_type,
        "payload": payload,
    }))
    .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    writer.flush().await
}

fn fail_all_pending(
    pending: &mut HashMap<i64, PendingEntry>,
    reason: &'static str,
    now: Instant,
) {
    for (_, entry) in pending.drain() {
        if let PendingKind::Caller(reply) = entry.kind {
            let elapsed_ms = now.saturating_duration_since(entry.started).as_millis() as u64;
            let _ = reply.send(Err(MultiplexError::NotConnected { reason, elapsed_ms }));
        }
    }
}

fn next_wakeup(pending: &HashMap<i64, PendingEntry>, heartbeat: &HeartbeatTracker) -> Option<Instant> {
    let earliest_pending = pending.values().map(|entry| entry.deadline).min();
    let heartbeat_due = heartbeat.next_probe_at().map(Instant::from_std);
    match (earliest_pending, heartbeat_due) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

async fn run_driver(
    mut reader: BufReader<OwnedReadHalf>,
    mut writer: OwnedWriteHalf,
    mut next_id: i64,
    heartbeat_config: HeartbeatConfig,
    mut rx: mpsc::Receiver<DriverCommand>,
    events: Option<mpsc::UnboundedSender<ConnectionEvent>>,
) {
    let mut pending: HashMap<i64, PendingEntry> = HashMap::new();
    let mut heartbeat = HeartbeatTracker::new(
        heartbeat_config.interval,
        heartbeat_config.failure_limit,
    );
    let (frame_tx, mut frame_rx) = mpsc::channel::<std::io::Result<Option<String>>>(64);
    let reader_task = tokio::spawn(async move {
        loop {
            let result = read_bounded_line(&mut reader).await;
            let stop = !matches!(result, Ok(Some(_)));
            if frame_tx.send(result).await.is_err() || stop {
                break;
            }
        }
    });

    let disconnect_reason: Option<&'static str> = loop {
        let wakeup = next_wakeup(&pending, &heartbeat);
        tokio::select! {
            command = rx.recv() => {
                match command {
                    Some(DriverCommand::Request { request_type, payload, timeout, reply }) => {
                        let now = Instant::now();
                        let id = next_id;
                        next_id += 1;
                        if write_frame(&mut writer, id, &request_type, &payload).await.is_err() {
                            let _ = reply.send(Err(MultiplexError::NotConnected {
                                reason: "io_error",
                                elapsed_ms: 0,
                            }));
                            break Some("io_error");
                        }
                        pending.insert(id, PendingEntry {
                            started: now,
                            deadline: now + timeout,
                            kind: PendingKind::Caller(reply),
                        });
                    }
                    Some(DriverCommand::Shutdown) | None => break None,
                }
            }
            frame = frame_rx.recv() => {
                let now = Instant::now();
                match frame {
                    Some(Ok(Some(line))) => {
                        let Ok(parsed) = serde_json::from_str::<IncomingFrame>(&line) else {
                            continue;
                        };
                        if let Some(event) = &parsed.event {
                            if let (Some(change), Some(events)) =
                                (management_change(event, parsed.payload.as_ref()), &events)
                            {
                                let _ = events.send(change);
                            }
                            // Any valid Host event proves the Host is alive.
                            heartbeat.note_host_response();
                            pending.retain(|_, entry| !matches!(entry.kind, PendingKind::HeartbeatProbe));
                            continue;
                        }
                        let Some(id) = parsed.id else {
                            continue;
                        };
                        let Some(entry) = pending.remove(&id) else {
                            // Late response for an already-timed-out request still proves liveness.
                            heartbeat.note_host_response();
                            pending.retain(|_, entry| !matches!(entry.kind, PendingKind::HeartbeatProbe));
                            continue;
                        };
                        let elapsed_ms = now.saturating_duration_since(entry.started).as_millis() as u64;
                        match entry.kind {
                            PendingKind::HeartbeatProbe => {
                                if parsed.ok == Some(true) {
                                    heartbeat.note_probe_succeeded();
                                } else if heartbeat.is_active() && heartbeat.note_probe_failed(now.into()) {
                                    break Some("heartbeat_exhausted");
                                }
                            }
                            PendingKind::Caller(reply) => {
                                heartbeat.note_host_response();
                                pending.retain(|_, entry| !matches!(entry.kind, PendingKind::HeartbeatProbe));
                                if parsed.ok == Some(true) {
                                    let _ = reply.send(Ok(parsed.payload.unwrap_or(Value::Null)));
                                } else {
                                    let message = parsed
                                        .error
                                        .unwrap_or_else(|| "Runtime host request failed".to_owned());
                                    let _ = reply.send(Err(MultiplexError::HostRejected {
                                        message,
                                        code: parsed.error_code,
                                        elapsed_ms,
                                    }));
                                }
                            }
                        }
                    }
                    Some(Ok(None)) | None => break Some("disconnected"),
                    Some(Err(_)) => break Some("io_error"),
                }
            }
            () = async {
                match wakeup {
                    Some(deadline) => sleep_until(deadline).await,
                    None => std::future::pending::<()>().await,
                }
            } => {
                let now = Instant::now();
                let expired: Vec<i64> = pending
                    .iter()
                    .filter(|(_, entry)| entry.deadline <= now)
                    .map(|(id, _)| *id)
                    .collect();
                let mut exhausted = false;
                for id in expired {
                    let Some(entry) = pending.remove(&id) else { continue; };
                    let elapsed_ms = now.saturating_duration_since(entry.started).as_millis() as u64;
                    match entry.kind {
                        PendingKind::Caller(reply) => {
                            let _ = reply.send(Err(MultiplexError::Timeout { elapsed_ms }));
                            // Match Classic: start periodic status.get probes instead
                            // of tearing down the shared socket on a single timeout.
                            heartbeat.note_request_timeout(now.into());
                        }
                        PendingKind::HeartbeatProbe => {
                            if heartbeat.is_active() && heartbeat.note_probe_failed(now.into()) {
                                exhausted = true;
                                break;
                            }
                        }
                    }
                }
                if exhausted {
                    break Some("heartbeat_exhausted");
                }
                if heartbeat.take_due_probe(now.into()) {
                    let probe_id = next_id;
                    next_id += 1;
                    if write_frame(&mut writer, probe_id, "status.get", &json!({})).await.is_err() {
                        break Some("io_error");
                    }
                    pending.insert(probe_id, PendingEntry {
                        started: now,
                        deadline: now + heartbeat_config.probe_timeout,
                        kind: PendingKind::HeartbeatProbe,
                    });
                }
            }
        }
    };

    reader_task.abort();
    let now = Instant::now();
    if let Some(reason) = disconnect_reason {
        fail_all_pending(&mut pending, reason, now);
        if let Some(events) = events {
            let _ = events.send(ConnectionEvent::Disconnected {
                reason,
                elapsed_ms: 0,
            });
        }
    } else {
        fail_all_pending(&mut pending, "disconnected", now);
    }
}

/// Lazy reconnecting owner shared by local stdio bridges. Never starts a Host
/// and gates reconnect attempts behind `ConnectCooldown`.
pub(crate) struct SharedHostSession {
    runtime_dir: std::path::PathBuf,
    native_ui_app: bool,
    heartbeat_config: HeartbeatConfig,
    events: mpsc::UnboundedSender<ConnectionEvent>,
    state: Arc<Mutex<SharedHostState>>,
}

struct SharedHostState {
    connection: Option<MultiplexedHostConnection>,
    cooldown: ConnectCooldown,
}

impl SharedHostSession {
    pub(crate) fn new(
        runtime_dir: std::path::PathBuf,
        native_ui_app: bool,
        events: mpsc::UnboundedSender<ConnectionEvent>,
    ) -> Self {
        Self::with_heartbeat(runtime_dir, native_ui_app, HeartbeatConfig::default(), events)
    }

    pub(crate) fn with_heartbeat(
        runtime_dir: std::path::PathBuf,
        native_ui_app: bool,
        heartbeat_config: HeartbeatConfig,
        events: mpsc::UnboundedSender<ConnectionEvent>,
    ) -> Self {
        Self {
            runtime_dir,
            native_ui_app,
            heartbeat_config,
            events,
            state: Arc::new(Mutex::new(SharedHostState {
                connection: None,
                cooldown: ConnectCooldown::default(),
            })),
        }
    }

    pub(crate) async fn request(
        &self,
        request_type: &str,
        payload: Value,
        timeout: Duration,
    ) -> Result<Value, MultiplexError> {
        let connection = self.ensure_connected().await?;
        let result = connection.request(request_type, payload, timeout).await;
        if let Err(error) = &result {
            if error.is_disconnected() {
                let mut state = self.state.lock().await;
                if state
                    .connection
                    .as_ref()
                    .is_some_and(|current| current.tx.same_channel(&connection.tx))
                {
                    state.connection = None;
                    state.cooldown.record_failure(Instant::now().into());
                }
            }
        }
        result
    }

    async fn ensure_connected(&self) -> Result<MultiplexedHostConnection, MultiplexError> {
        let mut state = self.state.lock().await;
        if let Some(connection) = &state.connection {
            if !connection.tx.is_closed() {
                return Ok(connection.clone());
            }
            state.connection = None;
        }
        let now = Instant::now();
        let published = super::published_hosts(&self.runtime_dir);
        if let Some(reason) = state.cooldown.blocked(now.into(), published) {
            return Err(MultiplexError::NotConnected {
                reason,
                elapsed_ms: 0,
            });
        }
        match RuntimeHostRpcClient::connect_classified(
            &self.runtime_dir,
            None,
            self.native_ui_app,
        )
        .await
        {
            Ok(client) => {
                state.cooldown.record_success();
                let connection = MultiplexedHostConnection::from_client_with_heartbeat(
                    client,
                    self.heartbeat_config,
                    Some(self.events.clone()),
                );
                state.connection = Some(connection.clone());
                let _ = self.events.send(ConnectionEvent::Connected);
                Ok(connection)
            }
            Err(failure) => {
                let reason = failure.error_kind();
                state
                    .cooldown
                    .record_connect_failure(Instant::now().into(), reason, published);
                let elapsed_ms = failure.elapsed_ms();
                match &failure {
                    HostConnectFailure::Busy { .. } => {
                        let _ = self.events.send(ConnectionEvent::Busy { reason, elapsed_ms });
                    }
                    _ => {
                        let _ = self
                            .events
                            .send(ConnectionEvent::Disconnected { reason, elapsed_ms });
                    }
                }
                Err(MultiplexError::NotConnected { reason, elapsed_ms })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn management_changes_forward_only_the_event_identity() {
        let change = |event: &str, payload: Value| management_change(event, Some(&payload));
        assert_eq!(
            change(
                "managementSessionChanged",
                json!({"managementSessionId":"a"})
            ),
            Some(ConnectionEvent::ManagementSessionChanged("a".into()))
        );
        for payload in [
            json!({}),
            json!({"managementSessionId":""}),
            json!({"managementSessionId":"x".repeat(129)}),
            Value::Null,
        ] {
            assert_eq!(change("managementSessionChanged", payload), None);
        }
        assert_eq!(
            change("managementBotsChanged", json!({"revision":7,"text":"hidden"})),
            Some(ConnectionEvent::ManagementBotsChanged)
        );
        assert_eq!(
            change("roomsChanged", json!({"projectId":"app","text":"hidden"})),
            Some(ConnectionEvent::RoomsChanged)
        );
        assert_eq!(
            change("workspaceTabsChanged", json!({"workspaceId":"ws-1","path":"hidden"})),
            Some(ConnectionEvent::WorkspaceTabsChanged(Some("ws-1".into())))
        );
        assert_eq!(
            change("workspaceTabsChanged", json!({})),
            Some(ConnectionEvent::WorkspaceTabsChanged(None))
        );
        assert_eq!(
            change("workspaceTabsChanged", json!({"workspaceId":""})),
            Some(ConnectionEvent::WorkspaceTabsChanged(None))
        );
        assert_eq!(change("output", json!({"managementSessionId":"a"})), None);
        assert_eq!(management_change("managementSessionChanged", None), None);
    }
}
