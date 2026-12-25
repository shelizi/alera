//! Native-side private stdio adapter for the authenticated Alera CLI stream.
//! The Host controls PTY lifetime and token authentication; this code never
//! reads Host control files, receives credentials, or starts a Host.

use crate::runtime_bridge::{terminal_cli_arguments, RuntimeCliBridge};
use crate::terminal::{agent_host_utc_time_key, AgentActivityState, AgentPresenceChange};
use crate::terminal_output_budget::TerminalParseBudget;
use crate::terminal_output_signal::TerminalOutputSignal;
use alera_core::child_process::windowless_command;
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::{mpsc::{self, Receiver, SyncSender, TryRecvError}, Arc};
use std::thread;
use std::time::{Duration, Instant};

pub const STREAM_EVENT_BUDGET_PER_TICK: usize = 128;

/// Adding or reordering previews must not tear down the shared Host stream:
/// all existing VT screens already have a valid authenticated subscription.
/// Removing/recycling a tab, however, must release the old Host view lease.
pub fn terminal_stream_views_need_restart(old: &[(String, u64)], new: &[(String, u64)]) -> bool {
    old.iter().any(|view| !new.contains(view))
}

/// A failed private CLI/Host stream must not permanently disable push output.
/// Retry only when a running Host tab is visible, with an exponential
/// backoff to avoid child-process storms while a Host is unavailable.
/// The fallback CLI reader remains in charge until an authenticated
/// attachment succeeds and the stream snapshot is safely applied.
#[derive(Debug, Clone)]
pub struct TerminalStreamRetryGate {
    failures: u32,
    ready_at: Instant,
}

impl Default for TerminalStreamRetryGate {
    fn default() -> Self {
        Self::new(Instant::now())
    }
}

impl TerminalStreamRetryGate {
    pub fn new(now: Instant) -> Self {
        Self {
            failures: 0,
            ready_at: now,
        }
    }

    pub fn can_attempt(&self, now: Instant) -> bool {
        now >= self.ready_at
    }

    pub fn failed(&mut self, now: Instant) {
        let delay_seconds = 1_u64 << self.failures.min(5);
        self.failures = self.failures.saturating_add(1);
        self.ready_at = now + Duration::from_secs(delay_seconds);
    }

    pub fn recovered(&mut self, now: Instant) {
        self.failures = 0;
        self.ready_at = now;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamSessionIdentity {
    pub session_id: String,
    pub workspace_id: String,
    pub tab_id: String,
    lease_id: String,
}

impl StreamSessionIdentity {
    fn same_host_tab(&self, session_id: &str, workspace_id: &str, tab_id: &str) -> bool {
        self.session_id == session_id && self.workspace_id == workspace_id && self.tab_id == tab_id
    }
}

/// Scoped geometry acknowledgement. Only a validated Host response
/// supplies actual dimensions; old Hosts never become an implicit success.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObservedResizeOutcome {
    Applied { cols: u16, rows: u16 },
    Deferred { cols: u16, rows: u16 },
    Rejected,
}

#[derive(Debug, Clone)]
struct PendingObservedResize {
    identity: StreamSessionIdentity,
    cols: u16,
    rows: u16,
}

impl PendingObservedResize {
    fn outcome(&self, ok: bool, payload: &Value) -> ObservedResizeOutcome {
        let identity = &self.identity;
        if !ok
            || payload.get("sessionId").and_then(Value::as_str) != Some(&identity.session_id)
            || payload.get("workspaceId").and_then(Value::as_str) != Some(&identity.workspace_id)
            || payload.get("tabId").and_then(Value::as_str) != Some(&identity.tab_id)
            || payload.get("viewLeaseId").and_then(Value::as_str) != Some(&identity.lease_id)
        {
            return ObservedResizeOutcome::Rejected;
        }
        let Some(cols) = payload
            .get("cols")
            .and_then(Value::as_u64)
            .filter(|n| (1..=512).contains(n))
        else {
            return ObservedResizeOutcome::Rejected;
        };
        let Some(rows) = payload
            .get("rows")
            .and_then(Value::as_u64)
            .filter(|n| (1..=200).contains(n))
        else {
            return ObservedResizeOutcome::Rejected;
        };
        let (cols, rows) = (cols as u16, rows as u16);
        match (payload["applied"].as_bool(), payload["deferred"].as_bool()) {
            (Some(true), Some(false)) if (cols, rows) == (self.cols, self.rows) => {
                ObservedResizeOutcome::Applied { cols, rows }
            }
            (Some(false), Some(true)) => ObservedResizeOutcome::Deferred { cols, rows },
            _ => ObservedResizeOutcome::Rejected,
        }
    }
}

#[derive(Debug)]
pub enum StreamViewUpdate {
    /// Hidden tab's existing Worker is registered with the restarted Host.
    /// Require a fresh authenticated session list before accepting writes.
    RecoveryReady {
        session_id: String,
        workspace_id: String,
        tab_id: String,
    },
    Snapshot {
        identity: StreamSessionIdentity,
        bytes: Vec<u8>,
        cursor: u64,
        rows: u16,
        cols: u16,
    },
    /// Snapshot fragments are parsed into a private emulator, not painted.
    /// The UI swaps the completed VT screen in one frame at this boundary.
    SnapshotComplete {
        identity: StreamSessionIdentity,
    },
    Resumed {
        identity: StreamSessionIdentity,
        from_cursor: u64,
        rows: u16,
        cols: u16,
    },
    Output {
        identity: StreamSessionIdentity,
        bytes: Vec<u8>,
        /// False for replay, buffered attach output, or snapshot fragments.
        clipboard_live: bool,
    },
    AgentPresenceChanged {
        changes: Option<Vec<AgentPresenceChange>>,
    },
    ComposerReceipt {
        request_id: u64,
        identity: StreamSessionIdentity,
        accepted: bool,
    },
    ViewportResize {
        request_id: u64,
        identity: StreamSessionIdentity,
        outcome: ObservedResizeOutcome,
    },
    /// A phone took or released the viewport of any Host terminal. The Host
    /// resized the PTY with it, so the local grid follows `dims`.
    DriverChanged {
        session_id: String,
        mobile_device: Option<String>,
        dims: Option<(u16, u16)>,
    },
    /// Every phone-driven terminal, as (session id, device name).
    DriverList(Vec<(String, String)>),
    ReclaimReceipt {
        session_id: String,
        accepted: bool,
    },
    Failed(String),
    Disconnected,
}

/// A background recovery reply only authorizes an authenticated re-list,
/// never direct PTY input or a view lease. Reject stale/mismatched replies.
fn confirmed_background_recovery(
    expected: (String, String, String),
    ok: bool,
    payload: &Value,
) -> Option<StreamViewUpdate> {
    if !ok
        || payload.get("running") != Some(&Value::Bool(true))
        || payload.get("sessionId").and_then(Value::as_str) != Some(expected.0.as_str())
    {
        return None;
    }
    Some(StreamViewUpdate::RecoveryReady {
        session_id: expected.0,
        workspace_id: expected.1,
        tab_id: expected.2,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    Response {
        request_id: u64,
        ok: bool,
        payload: Value,
        error: Option<String>,
    },
    Output {
        session_id: String,
        data: Vec<u8>,
    },
    AgentPresenceChanged {
        changes: Option<Vec<AgentPresenceChange>>,
    },
    DriverChanged {
        session_id: String,
        mobile_device: Option<String>,
        dims: Option<(u16, u16)>,
    },
    ResyncRequired {
        session_id: String,
    },
    Error {
        session_id: String,
        reason: String,
    },
    Exited {
        session_id: String,
        exit_code: i64,
    },
    Disconnected,
}

/// Session subscription registry independent of the GPUI presentation.
#[derive(Default)]
struct StreamSubscriptions {
    pending: HashMap<u64, StreamSessionIdentity>,
    resume_cursors: HashMap<u64, u64>,
    replay_remaining: HashMap<String, u64>,
    pending_resizes: HashMap<u64, PendingObservedResize>,
    pending_composers: HashMap<u64, StreamSessionIdentity>,
    pending_writes: HashSet<u64>,
    pending_driver_list: Option<u64>,
    pending_reclaims: HashMap<u64, String>,
    active: HashMap<String, StreamSessionIdentity>,
    rejected: HashSet<String>,
    buffered: HashMap<String, Vec<Vec<u8>>>,
}

impl StreamSubscriptions {
    fn already_observing(&self, session_id: &str, workspace_id: &str, tab_id: &str) -> bool {
        self.active
            .get(session_id)
            .is_some_and(|it| it.same_host_tab(session_id, workspace_id, tab_id))
            || self
                .pending
                .values()
                .any(|it| it.same_host_tab(session_id, workspace_id, tab_id))
    }

    fn active(&self, session_id: &str, workspace_id: &str, tab_id: &str) -> bool {
        self.active
            .get(session_id)
            .is_some_and(|it| it.same_host_tab(session_id, workspace_id, tab_id))
    }

    fn process(&mut self, event: StreamEvent) -> Vec<StreamViewUpdate> {
        match event {
            StreamEvent::Response {
                request_id,
                ok,
                payload,
                error,
            } => {
                // Plain writes previously had no local receipt tracker.
                // Remember completion so memory-driven recycle never drops
                // a queued detached-window key frame.
                self.pending_writes.remove(&request_id);
                // An older sidecar or Host refuses these. That means "no
                // presence", never a broken Terminal stream.
                if self.pending_driver_list == Some(request_id) {
                    self.pending_driver_list = None;
                    let drivers = if ok { mobile_drivers_from_list(&payload) } else { Vec::new() };
                    return vec![StreamViewUpdate::DriverList(drivers)];
                }
                if let Some(session_id) = self.pending_reclaims.remove(&request_id) {
                    return vec![StreamViewUpdate::ReclaimReceipt { session_id, accepted: ok }];
                }
                if let Some(identity) = self.pending_composers.remove(&request_id) {
                    let accepted = ok
                        && payload.is_object()
                        && self.active.get(&identity.session_id) == Some(&identity);
                    return vec![StreamViewUpdate::ComposerReceipt {
                        request_id,
                        identity,
                        accepted,
                    }];
                }
                if let Some(resize) = self.pending_resizes.remove(&request_id) {
                    let outcome =
                        if self.active.get(&resize.identity.session_id) == Some(&resize.identity) {
                            resize.outcome(ok, &payload)
                        } else {
                            ObservedResizeOutcome::Rejected
                        };
                    return vec![StreamViewUpdate::ViewportResize {
                        request_id,
                        identity: resize.identity,
                        outcome,
                    }];
                }
                let Some(identity) = self.pending.remove(&request_id) else {
                    return if ok {
                        Vec::new()
                    } else {
                        vec![StreamViewUpdate::Failed(error.unwrap_or_else(|| {
                            "Terminal stream request rejected".into()
                        }))]
                    };
                };
                let session_id = identity.session_id.clone();
                let requested_cursor = self.resume_cursors.remove(&request_id);
                let cursor = payload.get("outputCursor").and_then(Value::as_u64);
                if payload.get("delta") == Some(&Value::Bool(true)) {
                    let dimensions = payload.get("snapshotRows").and_then(Value::as_u64)
                        .filter(|n| (5..=200).contains(n))
                        .zip(payload.get("snapshotCols").and_then(Value::as_u64)
                            .filter(|n| (20..=512).contains(n)));
                    if let Some(((from_cursor, end_cursor), (rows, cols))) =
                        requested_cursor.zip(cursor).zip(dimensions).filter(|((from, end), _)| from <= end)
                        .filter(|_| ok && payload.get("created") == Some(&Value::Bool(false))
                            && payload.get("running") == Some(&Value::Bool(true))
                            && payload.get("resumed") == Some(&Value::Bool(true))
                            && payload.get("sessionId").and_then(Value::as_str) == Some(session_id.as_str()))
                    {
                        let mut replay_remaining = end_cursor - from_cursor;
                        self.active.insert(session_id.clone(), identity.clone());
                        self.rejected.remove(&session_id);
                        let mut updates = vec![StreamViewUpdate::Resumed {
                            identity: identity.clone(), from_cursor, rows: rows as u16, cols: cols as u16,
                        }];
                        for bytes in self.buffered.remove(&session_id).unwrap_or_default() {
                            replay_remaining = replay_remaining.saturating_sub(bytes.len() as u64);
                            updates.push(StreamViewUpdate::Output { identity: identity.clone(), bytes, clipboard_live: false });
                        }
                        self.replay_remaining.remove(&session_id);
                        if replay_remaining > 0 { self.replay_remaining.insert(session_id, replay_remaining); }
                        return updates;
                    }
                    self.active.remove(&session_id);
                    self.buffered.remove(&session_id);
                    self.rejected.insert(session_id);
                    return vec![StreamViewUpdate::Failed("Host returned an unverified Terminal delta".into())];
                }
                let bytes = payload
                    .get("snapshotText")
                    .and_then(Value::as_str)
                    .map(|text| text.as_bytes().to_vec())
                    .or_else(|| {
                        payload
                            .get("snapshotBase64")
                            .and_then(Value::as_str)
                            .and_then(|encoded| STANDARD.decode(encoded).ok())
                    });
                if !ok
                    || payload.get("created") == Some(&Value::Bool(true))
                    || payload.get("running") != Some(&Value::Bool(true))
                    || cursor.is_none()
                    || bytes.is_none()
                {
                    self.active.remove(&session_id);
                    self.buffered.remove(&session_id);
                    self.rejected.insert(session_id);
                    return vec![StreamViewUpdate::Failed(error.unwrap_or_else(|| {
                        "Host cannot observe this existing Terminal".into()
                    }))];
                }
                self.replay_remaining.remove(&session_id);
                let (cursor, bytes) = (cursor.unwrap(), bytes.unwrap());
                let rows = payload
                    .get("snapshotRows")
                    .and_then(Value::as_u64)
                    .filter(|n| (5..=200).contains(n))
                    .unwrap_or(24) as u16;
                let cols = payload
                    .get("snapshotCols")
                    .and_then(Value::as_u64)
                    .filter(|n| (20..=512).contains(n))
                    .unwrap_or(80) as u16;
                self.active.insert(session_id.clone(), identity.clone());
                self.rejected.remove(&session_id);
                let mut updates = vec![
                    StreamViewUpdate::Snapshot {
                        identity: identity.clone(),
                        bytes,
                        cursor,
                        rows,
                        cols,
                    },
                    StreamViewUpdate::SnapshotComplete {
                        identity: identity.clone(),
                    },
                ];
                for bytes in self.buffered.remove(&session_id).unwrap_or_default() {
                    updates.push(StreamViewUpdate::Output {
                        identity: identity.clone(),
                        bytes,
                        clipboard_live: false,
                    });
                }
                updates
            }
            StreamEvent::Output { session_id, data } => {
                if let Some(identity) = self.active.get(&session_id).cloned() {
                    // A resume reply can precede the terminal lane. Suppress
                    // side effects for every frame touching replayed bytes.
                    let clipboard_live = !self.replay_remaining.contains_key(&session_id);
                    if let Some(remaining) = self.replay_remaining.get_mut(&session_id) {
                        *remaining = remaining.saturating_sub(data.len() as u64);
                        if *remaining == 0 { self.replay_remaining.remove(&session_id); }
                    }
                    vec![StreamViewUpdate::Output {
                        identity,
                        bytes: data,
                        clipboard_live,
                    }]
                } else if self.pending.values().any(|it| it.session_id == session_id) {
                    let queue = self.buffered.entry(session_id.clone()).or_default();
                    let total: usize = queue.iter().map(Vec::len).sum();
                    if total.saturating_add(data.len()) <= 256 * 1024 {
                        queue.push(data);
                        Vec::new()
                    } else {
                        self.pending.retain(|_, it| it.session_id != session_id);
                        self.resume_cursors.retain(|id, _| self.pending.contains_key(id));
                        self.buffered.remove(&session_id);
                        self.rejected.insert(session_id);
                        vec![StreamViewUpdate::Failed(
                            "Host output exceeded Native attach backlog".into(),
                        )]
                    }
                } else {
                    Vec::new()
                }
            }
            StreamEvent::AgentPresenceChanged { changes } => {
                vec![StreamViewUpdate::AgentPresenceChanged { changes }]
            }
            StreamEvent::DriverChanged { session_id, mobile_device, dims } => {
                vec![StreamViewUpdate::DriverChanged { session_id, mobile_device, dims }]
            }
            StreamEvent::ResyncRequired { session_id } => {
                self.active.remove(&session_id);
                self.rejected.insert(session_id);
                vec![StreamViewUpdate::Failed(
                    "Host output resync required".into(),
                )]
            }
            StreamEvent::Error { session_id, reason } => {
                self.active.remove(&session_id);
                self.rejected.insert(session_id);
                vec![StreamViewUpdate::Failed(reason)]
            }
            StreamEvent::Exited { session_id, .. } => {
                self.active.remove(&session_id);
                self.rejected.insert(session_id);
                vec![StreamViewUpdate::Failed("Terminal PTY exited".into())]
            }
            StreamEvent::Disconnected => vec![StreamViewUpdate::Disconnected],
        }
    }
}

fn valid_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_' | b'.' | b':'))
}

/// Only consume the explicit status-only sidecar schema. Malformed data is
/// dropped rather than interpreted as a Terminal frame or a UI command.
fn parse_agent_presence_stream_event(value: &Value) -> Option<StreamEvent> {
    if value.get("event").and_then(Value::as_str) != Some("agentPresenceChanged") {
        return None;
    }
    let Some(raw_changes) = value.pointer("/payload/changes").and_then(Value::as_array) else {
        return Some(StreamEvent::AgentPresenceChanged { changes: None });
    };
    if raw_changes.len() > 128 {
        return Some(StreamEvent::AgentPresenceChanged { changes: None });
    }
    let mut changes = Vec::with_capacity(raw_changes.len());
    for item in raw_changes {
        let record = item.as_object()?;
        if record.keys().any(|key| {
            !matches!(
                key.as_str(),
                "terminalSessionId"
                    | "workspaceId"
                    | "tabId"
                    | "agentType"
                    | "state"
                    | "stateStartedAt"
                    | "updatedAt"
                    | "interrupted"
                    | "contextChanged"
                    | "removed"
            )
        }) {
            return None;
        }
        let bounded_id = |field: &str, limit: usize| {
            item.get(field)
                .and_then(Value::as_str)
                .filter(|value| {
                    !value.is_empty()
                        && value.len() <= limit
                        && value.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':')
                        })
                })
                .map(str::to_owned)
        };
        let (Some(session_id), Some(workspace_id), Some(tab_id)) = (
            bounded_id("terminalSessionId", 128),
            bounded_id("workspaceId", 256),
            bounded_id("tabId", 256),
        ) else {
            return None;
        };
        let removed = item.get("removed") == Some(&Value::Bool(true));
        let (agent_type, state, state_started_at, updated_at) = if removed {
            (None, None, String::new(), String::new())
        } else {
            let agent_type = bounded_id("agentType", 64)?;
            let state = item
                .get("state")
                .and_then(Value::as_str)
                .and_then(AgentActivityState::parse)?;
            let timestamp = |field| {
                item.get(field)
                    .and_then(Value::as_str)
                    .filter(|value| value.len() <= 64 && agent_host_utc_time_key(value).is_some())
                    .map(str::to_owned)
            };
            let started = timestamp("stateStartedAt")?;
            let updated = timestamp("updatedAt")?;
            (Some(agent_type), Some(state), started, updated)
        };
        // Reject non-boolean invalidations, preventing arbitrary JSON in the
        // status-only sidecar and keeping provider messages private.
        let context_changed = match item.get("contextChanged") {
            None | Some(Value::Bool(false)) => false,
            Some(Value::Bool(true)) => !removed,
            _ => return None,
        };
        changes.push(AgentPresenceChange {
            session_id,
            workspace_id,
            tab_id,
            agent_type,
            state,
            state_started_at,
            updated_at,
            interrupted: item.get("interrupted").and_then(Value::as_bool) == Some(true),
            context_changed,
            removed,
        });
    }
    Some(StreamEvent::AgentPresenceChanged {
        changes: Some(changes),
    })
}

/// Display name of the phone in a Host driver payload, or `None` when the
/// desktop or nobody holds the viewport.
fn mobile_driver_name(driver: Option<&Value>) -> Option<String> {
    let driver = driver?;
    if driver.get("kind").and_then(Value::as_str) != Some("mobile") {
        return None;
    }
    let name: String = driver
        .get("deviceName")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(80)
        .collect();
    Some(name.trim().to_owned())
}

fn mobile_drivers_from_list(payload: &Value) -> Vec<(String, String)> {
    payload
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = item.get("sessionId").and_then(Value::as_str)?;
            let name = mobile_driver_name(item.get("driver"))?;
            valid_session_id(id).then(|| (id.to_owned(), name))
        })
        .collect()
}

pub fn parse_stream_event(value: &Value) -> Option<StreamEvent> {
    if let Some(id) = value.get("id").and_then(Value::as_u64) {
        if id == 0 {
            return None;
        }
        return Some(StreamEvent::Response {
            request_id: id,
            ok: value.get("ok").and_then(Value::as_bool) == Some(true),
            payload: value.get("payload").cloned().unwrap_or(Value::Null),
            error: value
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_owned),
        });
    }
    if value.get("event").and_then(Value::as_str) == Some("disconnected") {
        return Some(StreamEvent::Disconnected);
    }
    if value.get("event").and_then(Value::as_str) == Some("agentPresenceChanged") {
        return parse_agent_presence_stream_event(value);
    }
    let payload = value.get("payload")?;
    let id = payload.get("sessionId").and_then(Value::as_str)?;
    if !valid_session_id(id) {
        return None;
    }
    match value.get("event").and_then(Value::as_str)? {
        "output" => {
            let encoded = payload.get("dataBase64").and_then(Value::as_str);
            // Host output events remain bounded. A corrupt or oversized
            // frame must not be silently lost: force a full retained-scrollback
            // recovery instead of skipping bytes and corrupting VT state.
            let Some(data) = encoded
                .filter(|encoded| encoded.len() <= 1_400_000)
                .and_then(|encoded| STANDARD.decode(encoded).ok())
            else {
                return Some(StreamEvent::Error {
                    session_id: id.to_owned(),
                    reason: "Invalid Host output; Terminal stream resync required".into(),
                });
            };
            Some(StreamEvent::Output {
                session_id: id.to_owned(),
                data,
            })
        }
        "terminalDriverChanged" => Some(StreamEvent::DriverChanged {
            session_id: id.to_owned(),
            mobile_device: mobile_driver_name(payload.get("driver")),
            dims: payload
                .get("cols")
                .and_then(Value::as_u64)
                .filter(|n| (1..=512).contains(n))
                .zip(payload.get("rows").and_then(Value::as_u64).filter(|n| (1..=200).contains(n)))
                .map(|(cols, rows)| (cols as u16, rows as u16)),
        }),
        "outputResyncRequired" => Some(StreamEvent::ResyncRequired {
            session_id: id.to_owned(),
        }),
        "error" => Some(StreamEvent::Error {
            session_id: id.to_owned(),
            reason: payload
                .get("error")
                .and_then(Value::as_str)
                .map(|message| message.chars().take(200).collect())
                .unwrap_or_else(|| "Host Terminal session error".into()),
        }),
        "exit" => Some(StreamEvent::Exited {
            session_id: id.to_owned(),
            exit_code: payload
                .get("exitCode")
                .and_then(Value::as_i64)
                .unwrap_or(-1),
        }),
        _ => None,
    }
}

/// Pure request construction preserves the Host owner triple and view lease.
pub fn observed_write_request(
    request_id: u64,
    identity: &StreamSessionIdentity,
    bytes: &[u8],
) -> Value {
    json!({
        "id": request_id, "type": "write",
        "payload": {
            "sessionId": identity.session_id,
            "workspaceId": identity.workspace_id,
            "tabId": identity.tab_id,
            "viewLeaseId": identity.lease_id,
            "dataBase64": STANDARD.encode(bytes),
        },
    })
}

/// Never use the old handle-only resize command for an independent window.
fn observed_resize_request(
    request_id: u64,
    identity: &StreamSessionIdentity,
    cols: u16,
    rows: u16,
) -> Value {
    json!({
        "id": request_id, "type": "resizeObserved",
        "payload": {
            "sessionId": identity.session_id, "workspaceId": identity.workspace_id,
            "tabId": identity.tab_id, "viewLeaseId": identity.lease_id,
            "cols": cols, "rows": rows,
        }
    })
}

pub fn native_stream_cli_args(runtime_dir: &Path) -> Vec<OsString> {
    terminal_cli_arguments(runtime_dir, &[OsString::from("stream")])
}

pub fn observe_request(
    request_id: u64,
    session_id: &str,
    workspace_id: &str,
    tab_id: &str,
    lease_id: &str,
) -> Value {
    observe_request_with_cursor(request_id, session_id, workspace_id, tab_id, lease_id, None)
}

fn observe_request_with_cursor(
    request_id: u64, session_id: &str, workspace_id: &str, tab_id: &str,
    lease_id: &str, resume_cursor: Option<u64>,
) -> Value {
    let mut request = json!({
        "id": request_id,
        "type": "observe",
        "payload": {
            "sessionId": session_id,
            "workspaceId": workspace_id,
            "tabId": tab_id,
            "viewLeaseId": lease_id,
        }
    });
    if let Some(cursor) = resume_cursor { request["payload"]["resumeCursor"] = json!(cursor); }
    request
}

/// One CLI child per Native app, rather than one CLI process per key press.
/// Closing this child only releases its Host view subscription, never a PTY.
pub struct NativeTerminalStreamBridge {
    process: Child,
    requests: SyncSender<Value>,
    events: Receiver<StreamEvent>,
    next_id: u64,
    lease_prefix: String,
    subscriptions: StreamSubscriptions,
    recovery_requested: HashSet<(String, String, String)>,
    recovery_pending: HashMap<u64, (String, String, String)>,
    ready_updates: VecDeque<StreamViewUpdate>,
    ui_parse_budget: TerminalParseBudget,
}

impl NativeTerminalStreamBridge {
    /// Test-only counters contain no Host token, PTY text, or Tab identities.
    /// Never expose the private output bytes in diagnostic logs.
    #[cfg(debug_assertions)]
    pub fn isolated_diagnostic_queues(&self) -> (usize, usize, usize) {
        (
            self.ready_updates.len(),
            self.subscriptions.active.len(),
            self.subscriptions.pending.len(),
        )
    }

    pub fn start(cli: &RuntimeCliBridge) -> io::Result<Self> {
        Self::start_with_signal(cli, Default::default())
    }

    /// `signal` is raised for every event that `poll_updates` can return.
    pub fn start_with_signal(cli: &RuntimeCliBridge, signal: Arc<TerminalOutputSignal>) -> io::Result<Self> {
        let (executable, runtime_dir) = cli.agent_cli_paths();
        let mut process = windowless_command(executable);
        process
            .args(native_stream_cli_args(runtime_dir))
            .env_remove("ALERA_WORKSPACE_ID")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = process.spawn()?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("stream stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("stream stdout"))?;
        let (request_tx, request_rx) = mpsc::sync_channel::<Value>(64);
        let (event_tx, event_rx) = mpsc::sync_channel::<StreamEvent>(128);
        let reader_tx = event_tx.clone();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else {
                    break;
                };
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if let Some(event) = parse_stream_event(&value) {
                    if reader_tx.send(event).is_err() {
                        break;
                    }
                    signal.raise();
                }
            }
            let _ = reader_tx.send(StreamEvent::Disconnected);
            signal.raise();
        });
        thread::spawn(move || {
            for request in request_rx {
                let Ok(mut frame) = serde_json::to_vec(&request) else {
                    break;
                };
                frame.push(b'\n');
                if stdin.write_all(&frame).is_err() || stdin.flush().is_err() {
                    break;
                }
            }
            // Dropping stdin makes the CLI stream close its authenticated
            // connection without terminating any Host-owned process.
            drop(stdin);
            drop(event_tx);
        });
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let mut bridge = Self {
            process: child,
            requests: request_tx,
            events: event_rx,
            next_id: 0,
            lease_prefix: format!("gpui-{}-{nonce}", std::process::id()),
            subscriptions: StreamSubscriptions::default(),
            recovery_requested: HashSet::new(),
            recovery_pending: HashMap::new(),
            ready_updates: VecDeque::new(),
            ui_parse_budget: TerminalParseBudget::default(),
        };
        // Events only report changes, so ask once for phones already driving.
        let id = bridge.next_request_id();
        let request = json!({"id": id, "type": "driverList", "payload": {}});
        if bridge.requests.try_send(request).is_ok() {
            bridge.subscriptions.pending_driver_list = Some(id);
        }
        Ok(bridge)
    }

    /// Take the viewport back from a phone. The Host restores the last desktop
    /// size and announces it through a driver change.
    pub fn reclaim_terminal(&mut self, session_id: &str) -> bool {
        if !valid_session_id(session_id) {
            return false;
        }
        if self.subscriptions.pending_reclaims.values().any(|id| id == session_id) {
            return true;
        }
        let id = self.next_request_id();
        let request = json!({"id": id, "type": "reclaim", "payload": {"sessionId": session_id}});
        if self.requests.try_send(request).is_err() {
            return false;
        }
        self.subscriptions.pending_reclaims.insert(id, session_id.to_owned());
        true
    }

    fn next_request_id(&mut self) -> u64 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.next_id
    }

    pub fn observe(
        &mut self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
    ) -> Option<(u64, String)> {
        self.observe_with_cursor(session_id, workspace_id, tab_id, None)
    }

    fn observe_with_cursor(
        &mut self, session_id: &str, workspace_id: &str, tab_id: &str, resume_cursor: Option<u64>,
    ) -> Option<(u64, String)> {
        if !valid_session_id(session_id)
            || !valid_session_id(workspace_id)
            || !valid_session_id(tab_id)
        {
            return None;
        }
        let id = self.next_request_id();
        let lease = format!("{}-{id}", self.lease_prefix);
        self.requests
            .try_send(observe_request_with_cursor(id, session_id, workspace_id, tab_id, &lease, resume_cursor))
            .ok()?;
        Some((id, lease))
    }

    pub fn ensure_observing(&mut self, session_id: &str, workspace_id: &str, tab_id: &str) {
        self.ensure_observing_with_cursor(session_id, workspace_id, tab_id, None);
    }

    pub fn ensure_observing_with_cursor(
        &mut self, session_id: &str, workspace_id: &str, tab_id: &str, resume_cursor: Option<u64>,
    ) {
        if self
            .subscriptions
            .already_observing(session_id, workspace_id, tab_id)
            || self.subscriptions.rejected.contains(session_id)
        {
            return;
        }
        let Some((id, lease_id)) = self.observe_with_cursor(session_id, workspace_id, tab_id, resume_cursor) else {
            return;
        };
        if let Some(cursor) = resume_cursor { self.subscriptions.resume_cursors.insert(id, cursor); }
        self.subscriptions.pending.insert(
            id,
            StreamSessionIdentity {
                session_id: session_id.to_owned(),
                workspace_id: workspace_id.to_owned(),
                tab_id: tab_id.to_owned(),
                lease_id,
            },
        );
    }

    /// Re-register a hidden preview's existing Worker after Host restart,
    /// without streaming background TUI output or minting a Shell. At most
    /// one attempt per identity per fresh authenticated CLI stream.
    pub fn ensure_recovering(&mut self, session_id: &str, workspace_id: &str, tab_id: &str) {
        if !valid_session_id(session_id)
            || !valid_session_id(workspace_id)
            || !valid_session_id(tab_id)
        {
            return;
        }
        let key = (
            session_id.to_owned(),
            workspace_id.to_owned(),
            tab_id.to_owned(),
        );
        if self.recovery_requested.contains(&key) {
            return;
        }
        let id = self.next_request_id();
        let request = json!({
            "id": id,
            "type": "recover",
            "payload": {
                "sessionId": session_id,
                "workspaceId": workspace_id,
                "tabId": tab_id,
                "viewLeaseId": format!("{}-recover-{id}", self.lease_prefix),
            }
        });
        if self.requests.try_send(request).is_ok() {
            self.recovery_requested.insert(key.clone());
            self.recovery_pending.insert(id, key);
        }
    }

    /// Do not recycle a sidecar while a reviewed observe/resize/composer
    /// operation is awaiting its Host receipt. The old subscriptions are
    /// released on disconnect; the Host PTYs themselves stay alive.
    pub fn can_recycle_for_buffer_budget(&self)->bool {
        self.subscriptions.pending.is_empty()
            && self.subscriptions.pending_resizes.is_empty()
            && self.subscriptions.pending_composers.is_empty()
            && self.subscriptions.pending_writes.is_empty()
            && self.subscriptions.pending_reclaims.is_empty()
            && !self.ready_updates.iter().any(|update|matches!(update,
                StreamViewUpdate::ComposerReceipt{..} | StreamViewUpdate::ViewportResize{..}
            ))
    }

    pub fn stream_epoch(&self) -> &str {
        &self.lease_prefix
    }

    pub fn is_observing(&self, session_id: &str, workspace_id: &str, tab_id: &str) -> bool {
        self.subscriptions.active(session_id, workspace_id, tab_id)
    }

    pub fn write_observed(
        &mut self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
        bytes: &[u8],
    ) -> bool {
        let Some(identity) = self.subscriptions.active.get(session_id).cloned() else {
            return false;
        };
        if !identity.same_host_tab(session_id, workspace_id, tab_id)
            || bytes.is_empty()
            || bytes.len() > 4 * 1024
        {
            return false;
        }
        let id = self.next_request_id();
        if self.requests.try_send(observed_write_request(id,&identity,bytes)).is_ok(){
            self.subscriptions.pending_writes.insert(id);
            true
        }else{false}
    }

    /// Explicit Composer submission, separate from raw key writes. The
    /// private CLI is the only component allowed to select deferred Enter.
    pub fn submit_observed(
        &mut self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
        bytes: &[u8],
    ) -> Option<u64> {
        let identity = self.subscriptions.active.get(session_id)?.clone();
        if !identity.same_host_tab(session_id, workspace_id, tab_id)
            || bytes.is_empty()
            || bytes.len() > 4096
            || self.subscriptions.pending_composers.len() >= 8
            || self
                .subscriptions
                .pending_composers
                .values()
                .any(|pending| pending == &identity)
        {
            return None;
        }
        let id = self.next_request_id();
        let mut request = observed_write_request(id, &identity, bytes);
        request["type"] = json!("submit");
        self.requests.try_send(request).ok()?;
        self.subscriptions.pending_composers.insert(id, identity);
        Some(id)
    }

    /// One request in flight per lease, bounded by the existing private IPC
    /// queue. Refusals are scoped resize receipts, not broken VT streams.
    pub fn resize_observed(
        &mut self,
        session_id: &str,
        workspace_id: &str,
        tab_id: &str,
        cols: u16,
        rows: u16,
    ) -> Option<u64> {
        let identity = self.subscriptions.active.get(session_id)?.clone();
        if !identity.same_host_tab(session_id, workspace_id, tab_id)
            || !(20..=512).contains(&cols)
            || !(5..=200).contains(&rows)
            || self.subscriptions.pending_resizes.len() >= 8
            || self
                .subscriptions
                .pending_resizes
                .values()
                .any(|pending| pending.identity == identity)
        {
            return None;
        }
        let id = self.next_request_id();
        self.requests
            .try_send(observed_resize_request(id, &identity, cols, rows))
            .ok()?;
        self.subscriptions.pending_resizes.insert(
            id,
            PendingObservedResize {
                identity,
                cols,
                rows,
            },
        );
        Some(id)
    }

    /// Received output that exceeded the parse budget of the last poll.
    pub fn has_backlog(&self) -> bool {
        !self.ready_updates.is_empty()
    }

    pub fn poll_updates(&mut self) -> Vec<StreamViewUpdate> {
        for _ in 0..STREAM_EVENT_BUDGET_PER_TICK {
            if self.ready_updates.len() >= 16 {
                break;
            }
            let Some(event) = self.try_next_event() else {
                break;
            };
            if let StreamEvent::Response {
                request_id,
                ok,
                payload,
                ..
            } = &event
            {
                if let Some(identity) = self.recovery_pending.remove(request_id) {
                    if let Some(update) = confirmed_background_recovery(identity, *ok, payload) {
                        self.ready_updates.push_back(update);
                    }
                    // A refused recovery never invalidates the foreground
                    // subscription or authorizes a fallback new Shell.
                    continue;
                }
            }
            self.ready_updates.extend(self.subscriptions.process(event));
        }
        let mut remaining = self.ui_parse_budget.max_read_bytes() as usize;
        let mut result = Vec::new();
        while let Some(event) = self.ready_updates.pop_front() {
            match event {
                StreamViewUpdate::Snapshot {
                    identity,
                    mut bytes,
                    cursor,
                    rows,
                    cols,
                } => {
                    if remaining == 0 {
                        self.ready_updates.push_front(StreamViewUpdate::Snapshot {
                            identity,
                            bytes,
                            cursor,
                            rows,
                            cols,
                        });
                        break;
                    }
                    if bytes.len() > remaining {
                        let full_len = bytes.len();
                        let tail = bytes.split_off(remaining);
                        let first_cursor = cursor.saturating_sub((full_len - remaining) as u64);
                        self.ready_updates.push_front(StreamViewUpdate::Output {
                            identity: identity.clone(),
                            bytes: tail,
                            clipboard_live: false,
                        });
                        remaining = 0;
                        result.push(StreamViewUpdate::Snapshot {
                            identity,
                            bytes,
                            cursor: first_cursor,
                            rows,
                            cols,
                        });
                    } else {
                        remaining -= bytes.len();
                        result.push(StreamViewUpdate::Snapshot {
                            identity,
                            bytes,
                            cursor,
                            rows,
                            cols,
                        });
                    }
                }
                StreamViewUpdate::Output {
                    identity,
                    mut bytes,
                    clipboard_live,
                } => {
                    if remaining == 0 {
                        self.ready_updates
                            .push_front(StreamViewUpdate::Output { identity, bytes, clipboard_live });
                        break;
                    }
                    if bytes.len() > remaining {
                        let tail = bytes.split_off(remaining);
                        self.ready_updates.push_front(StreamViewUpdate::Output {
                            identity: identity.clone(),
                            bytes: tail,
                            clipboard_live,
                        });
                        remaining = 0;
                    } else {
                        remaining -= bytes.len();
                    }
                    result.push(StreamViewUpdate::Output { identity, bytes, clipboard_live });
                }
                other => result.push(other),
            }
        }
        result
    }

    /// Feed Native VT parse time back into the Classic-derived adaptive 4–64
    /// KiB frame budget; do not parse a huge Host frame synchronously in GPUI.
    pub fn note_ui_parse(&mut self, bytes: usize, elapsed: Duration) {
        self.ui_parse_budget.observe(Instant::now(), bytes, elapsed);
    }

    pub fn try_next_event(&mut self) -> Option<StreamEvent> {
        match self.events.try_recv() {
            Ok(event) => Some(event),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(StreamEvent::Disconnected),
        }
    }
}

impl Drop for NativeTerminalStreamBridge {
    fn drop(&mut self) {
        // Only the private CLI IPC process is stopped; Runtime Host owns PTYs.
        let _ = self.process.kill();
        let _ = self.process.try_wait();
    }
}

#[cfg(test)]
mod subscription_tests {
    use super::*;

    #[test]
    fn memory_budget_plain_write_receipt_retires_only_matching_request(){
        let mut subs=StreamSubscriptions::default();
        subs.pending_writes.extend([17,18]);
        let result=subs.process(StreamEvent::Response{request_id:17,ok:true,payload:json!({}),error:None});
        assert!(result.is_empty());
        assert!(!subs.pending_writes.contains(&17));
        assert!(subs.pending_writes.contains(&18));
        let _=subs.process(StreamEvent::Response{request_id:18,ok:false,payload:Value::Null,error:Some("rejected".into())});
        assert!(subs.pending_writes.is_empty());
    }

    #[test]
    fn driver_events_report_the_phone_and_the_new_grid() {
        let event = |driver: Value| {
            parse_stream_event(&json!({"event": "terminalDriverChanged", "payload": {
                "sessionId": "pty-1", "driver": driver, "cols": 48, "rows": 22
            }}))
            .unwrap()
        };
        let mut subs = StreamSubscriptions::default();
        let updates = subs.process(event(json!({"kind": "mobile", "deviceName": "Pixel\n 9"})));
        assert!(matches!(&updates[..], [StreamViewUpdate::DriverChanged {
            session_id, mobile_device: Some(name), dims: Some((48, 22))
        }] if session_id == "pty-1" && name == "Pixel 9"));
        for kind in ["idle", "desktop"] {
            let updates = subs.process(event(json!({"kind": kind})));
            assert!(matches!(&updates[..], [StreamViewUpdate::DriverChanged {
                mobile_device: None, ..
            }]));
        }
    }

    #[test]
    fn refused_presence_requests_do_not_break_the_stream() {
        let respond = |request_id, ok, payload| StreamEvent::Response {
            request_id, ok, payload, error: None,
        };
        let mut subs = StreamSubscriptions { pending_driver_list: Some(1), ..Default::default() };
        let updates = subs.process(respond(1, true, json!([
            {"sessionId": "pty-1", "driver": {"kind": "mobile", "deviceName": "Pixel"}},
            {"sessionId": "pty-2", "driver": {"kind": "idle"}}
        ])));
        assert!(matches!(&updates[..], [StreamViewUpdate::DriverList(list)]
            if list == &[("pty-1".to_owned(), "Pixel".to_owned())]));

        subs.pending_driver_list = Some(2);
        subs.pending_reclaims.insert(3, "pty-1".into());
        assert!(matches!(&subs.process(respond(2, false, Value::Null))[..],
            [StreamViewUpdate::DriverList(list)] if list.is_empty()));
        assert!(matches!(&subs.process(respond(3, false, Value::Null))[..],
            [StreamViewUpdate::ReclaimReceipt { accepted: false, .. }]));
    }

    #[test]
    fn agent_tab_add_and_reorder_do_not_restart_shared_stream() {
        let a = ("host-a".to_owned(), 7);
        let b = ("host-b".to_owned(), 9);
        assert!(!terminal_stream_views_need_restart(&[], &[a.clone()]));
        assert!(!terminal_stream_views_need_restart(
            &[a.clone()],
            &[a.clone(), b.clone()]
        ));
        assert!(!terminal_stream_views_need_restart(
            &[a.clone(), b.clone()],
            &[b.clone(), a.clone()]
        ));
        assert!(terminal_stream_views_need_restart(
            &[a.clone(), b.clone()],
            &[a.clone()]
        ));
        assert!(terminal_stream_views_need_restart(
            &[a.clone()],
            &[("host-a".to_owned(), 8)]
        ));
    }
    #[test]
    fn snapshot_is_applied_before_output_arriving_during_observation() {
        let mut sessions = StreamSubscriptions::default();
        sessions.pending.insert(
            7,
            StreamSessionIdentity {
                session_id: "pty-1".into(),
                workspace_id: "ws-1".into(),
                tab_id: "tab-1".into(),
                lease_id: "lease-1".into(),
            },
        );
        assert!(sessions
            .process(StreamEvent::Output {
                session_id: "pty-1".into(),
                data: b"new".to_vec(),
            })
            .is_empty());
        let updates = sessions.process(StreamEvent::Response {
            request_id: 7,
            ok: true,
            payload: json!({
                "sessionId": "pty-1", "created": false, "running": true,
                "snapshotBase64": "b2xk", "outputCursor": 3
            }),
            error: None,
        });
        assert_eq!(updates.len(), 3);
        assert!(
            matches!(&updates[0], StreamViewUpdate::Snapshot { bytes, cursor: 3, .. } if bytes==b"old")
        );
        assert!(matches!(
            &updates[1],
            StreamViewUpdate::SnapshotComplete { .. }
        ));
        assert!(matches!(&updates[2], StreamViewUpdate::Output { bytes, clipboard_live: false, .. } if bytes==b"new"));
        assert!(sessions.active("pty-1", "ws-1", "tab-1"));
        assert!(!sessions.active("pty-1", "wrong-worktree", "tab-1"));
    }

    #[test]
    fn resume_response_preserves_grid_and_delivers_buffered_delta_in_order() {
        let mut sessions = StreamSubscriptions::default();
        let identity = StreamSessionIdentity {
            session_id: "pty-1".into(), workspace_id: "ws-1".into(),
            tab_id: "tab-1".into(), lease_id: "lease-1".into(),
        };
        sessions.pending.insert(17, identity.clone());
        sessions.resume_cursors.insert(17, 100);
        assert!(sessions.process(StreamEvent::Output { session_id: "pty-1".into(), data: b"abc".to_vec() }).is_empty());
        let updates = sessions.process(StreamEvent::Response {
            request_id: 17, ok: true, error: None,
            payload: json!({"sessionId":"pty-1","created":false,"running":true,"delta":true,
                "resumed":true,"outputCursor":103,"snapshotRows":24,"snapshotCols":80}),
        });
        assert!(matches!(updates.as_slice(), [
            StreamViewUpdate::Resumed { identity: got, from_cursor:100, rows:24, cols:80 },
            StreamViewUpdate::Output { identity: next, bytes, clipboard_live: false }
        ] if got == &identity && next == &identity && bytes == b"abc"));
        assert!(sessions.active("pty-1", "ws-1", "tab-1"));
        let cmd = observe_request_with_cursor(18, "pty-1", "ws-1", "tab-1", "lease-2", Some(103));
        assert_eq!(cmd["payload"]["resumeCursor"], 103);
    }

    #[test]
    fn osc52_resume_output_is_not_live_until_replayed_bytes_are_consumed() {
        let mut sessions = StreamSubscriptions::default();
        let identity = StreamSessionIdentity {
            session_id: "pty-1".into(), workspace_id: "ws-1".into(),
            tab_id: "tab-1".into(), lease_id: "lease-1".into(),
        };
        sessions.pending.insert(7, identity.clone());
        sessions.resume_cursors.insert(7, 100);
        let updates = sessions.process(StreamEvent::Response {
            request_id:7, ok:true, error:None,
            payload:json!({"sessionId":"pty-1","running":true,"created":false,"delta":true,
                "resumed":true,"outputCursor":106,"snapshotRows":24,"snapshotCols":80}),
        });
        assert!(matches!(updates.as_slice(), [StreamViewUpdate::Resumed { .. }]));
        for (data, live) in [(b"abc".as_slice(),false),(b"defnew".as_slice(),false),(b"fresh".as_slice(),true)] {
            let updates = sessions.process(StreamEvent::Output { session_id: "pty-1".into(), data:data.to_vec() });
            assert!(matches!(updates.as_slice(), [StreamViewUpdate::Output { clipboard_live, bytes, .. }] if *clipboard_live == live && bytes==data));
        }
    }

    #[test]
    fn unsolicited_or_regressed_delta_is_rejected_and_expired_cursor_can_snapshot() {
        let identity = StreamSessionIdentity {
            session_id: "pty-1".into(), workspace_id: "ws-1".into(),
            tab_id: "tab-1".into(), lease_id: "lease-1".into(),
        };
        for (requested, cursor, resumed) in [(None, 100, true), (Some(101), 100, true), (Some(99), 100, false)] {
            let mut sessions = StreamSubscriptions::default();
            sessions.pending.insert(7, identity.clone());
            if let Some(n) = requested { sessions.resume_cursors.insert(7, n); }
            let updates = sessions.process(StreamEvent::Response {
                request_id:7, ok:true, error:None,
                payload:json!({"sessionId":"pty-1","running":true,"created":false,"delta":true,
                    "resumed":resumed,"outputCursor":cursor,"snapshotRows":24,"snapshotCols":80}),
            });
            assert!(matches!(updates.as_slice(), [StreamViewUpdate::Failed(_)]));
            assert!(!sessions.active("pty-1","ws-1","tab-1"));
        }
        let mut sessions = StreamSubscriptions::default();
        sessions.pending.insert(7, identity);
        sessions.resume_cursors.insert(7, 1);
        let updates = sessions.process(StreamEvent::Response {
            request_id:7, ok:true, error:None,
            payload:json!({"sessionId":"pty-1","running":true,"created":false,"delta":false,
                "snapshotBase64":"bmV3","outputCursor":100}),
        });
        assert!(matches!(updates.as_slice(), [StreamViewUpdate::Snapshot { bytes, cursor:100, .. },
            StreamViewUpdate::SnapshotComplete { .. }] if bytes == b"new"));
    }

    #[test]
    fn native_observation_retains_host_snapshot_geometry_for_vt_replay() {
        let mut sessions = StreamSubscriptions::default();
        sessions.pending.insert(
            21,
            StreamSessionIdentity {
                session_id: "pty-1".into(),
                workspace_id: "ws-1".into(),
                tab_id: "tab-1".into(),
                lease_id: "lease-1".into(),
            },
        );
        let updates = sessions.process(StreamEvent::Response {
            request_id: 21,
            ok: true,
            payload: json!({
                "created": false, "running": true, "outputCursor": 52,
                "snapshotBase64": "YWJj", "snapshotRows": 32, "snapshotCols": 44,
            }),
            error: None,
        });
        assert!(matches!(
            updates.first(),
            Some(StreamViewUpdate::Snapshot {
                rows: 32,
                cols: 44,
                cursor: 52,
                ..
            })
        ));
    }

    #[test]
    fn rejected_subscription_does_not_grant_write_access() {
        let mut sessions = StreamSubscriptions::default();
        sessions.pending.insert(
            9,
            StreamSessionIdentity {
                session_id: "pty-1".into(),
                workspace_id: "ws-1".into(),
                tab_id: "tab-1".into(),
                lease_id: "lease-1".into(),
            },
        );
        let updates = sessions.process(StreamEvent::Response {
            request_id: 9,
            ok: false,
            payload: Value::Null,
            error: Some("stale worktree".into()),
        });
        assert!(
            matches!(&updates[0], StreamViewUpdate::Failed(reason) if reason=="stale worktree")
        );
        assert!(!sessions.active("pty-1", "ws-1", "tab-1"));
        assert!(sessions.rejected.contains("pty-1"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dropped_private_stream_retries_with_bounded_backoff_and_resets_on_success() {
        let start = Instant::now();
        let mut gate = TerminalStreamRetryGate::new(start);
        assert!(gate.can_attempt(start));
        gate.failed(start);
        assert!(!gate.can_attempt(start + Duration::from_millis(999)));
        assert!(gate.can_attempt(start + Duration::from_secs(1)));
        gate.failed(start + Duration::from_secs(1));
        assert!(!gate.can_attempt(start + Duration::from_secs(2)));
        assert!(gate.can_attempt(start + Duration::from_secs(3)));
        let mut tick = start + Duration::from_secs(3);
        for failure in 0..20 {
            gate.failed(tick);
            let delay = (4_u64 << failure.min(3)).min(32);
            assert!(!gate.can_attempt(tick + Duration::from_secs(delay - 1)));
            tick += Duration::from_secs(delay);
            assert!(gate.can_attempt(tick));
        }
        gate.recovered(tick);
        assert!(gate.can_attempt(tick));
        gate.failed(tick);
        assert!(gate.can_attempt(tick + Duration::from_secs(1)));
    }

    #[test]
    fn observed_resize_receipts_are_scoped_and_never_invalidate_the_stream_on_rejection() {
        let identity = StreamSessionIdentity {
            session_id: "pty-1".into(),
            workspace_id: "ws-1".into(),
            tab_id: "tab-1".into(),
            lease_id: "lease-1".into(),
        };
        let packet = observed_resize_request(9, &identity, 120, 40);
        assert_eq!(packet["type"], "resizeObserved");
        assert_eq!(packet["payload"]["viewLeaseId"], "lease-1");
        assert_eq!(packet["payload"].as_object().unwrap().len(), 6);
        let mut subscriptions = StreamSubscriptions::default();
        subscriptions
            .active
            .insert("pty-1".into(), identity.clone());
        let mut reply = packet["payload"].clone();
        reply["applied"] = json!(true);
        reply["deferred"] = json!(false);
        let cases = [
            (
                true,
                reply.clone(),
                ObservedResizeOutcome::Applied {
                    cols: 120,
                    rows: 40,
                },
            ),
            (false, Value::Null, ObservedResizeOutcome::Rejected),
            (true, json!({}), ObservedResizeOutcome::Rejected),
            (
                true,
                {
                    let mut p = reply.clone();
                    p["viewLeaseId"] = json!("other");
                    p
                },
                ObservedResizeOutcome::Rejected,
            ),
            (
                true,
                {
                    let mut p = reply.clone();
                    p["cols"] = json!(80);
                    p
                },
                ObservedResizeOutcome::Rejected,
            ),
            (
                true,
                {
                    let mut p = reply.clone();
                    p["deferred"] = json!(true);
                    p
                },
                ObservedResizeOutcome::Rejected,
            ),
            (
                true,
                {
                    let mut p = reply.clone();
                    p["applied"] = json!(false);
                    p["deferred"] = json!(true);
                    p["cols"] = json!(48);
                    p["rows"] = json!(22);
                    p
                },
                ObservedResizeOutcome::Deferred { cols: 48, rows: 22 },
            ),
        ];
        for (index, (ok, payload, expected)) in cases.into_iter().enumerate() {
            let request_id = 10 + index as u64;
            subscriptions.pending_resizes.insert(
                request_id,
                PendingObservedResize {
                    identity: identity.clone(),
                    cols: 120,
                    rows: 40,
                },
            );
            let updates = subscriptions.process(StreamEvent::Response {
                request_id,
                ok,
                payload,
                error: None,
            });
            assert!(
                matches!(updates.as_slice(), [StreamViewUpdate::ViewportResize { request_id: id, identity: actual, outcome }]
                if *id == request_id && actual == &identity && *outcome == expected)
            );
            assert!(subscriptions.active("pty-1", "ws-1", "tab-1"));
            assert!(subscriptions.pending_resizes.is_empty());
        }
        subscriptions.pending_resizes.insert(
            99,
            PendingObservedResize {
                identity: identity.clone(),
                cols: 120,
                rows: 40,
            },
        );
        subscriptions.active.get_mut("pty-1").unwrap().lease_id = "new-lease".into();
        let updates = subscriptions.process(StreamEvent::Response {
            request_id: 99,
            ok: true,
            payload: reply,
            error: None,
        });
        assert!(matches!(
            updates.as_slice(),
            [StreamViewUpdate::ViewportResize {
                outcome: ObservedResizeOutcome::Rejected,
                ..
            }]
        ));
    }

    #[test]
    fn composer_receipts_only_complete_the_original_observed_request() {
        let identity = StreamSessionIdentity {
            session_id: "pty-1".into(),
            workspace_id: "ws-1".into(),
            tab_id: "tab-1".into(),
            lease_id: "lease-1".into(),
        };
        let mut subscriptions = StreamSubscriptions::default();
        subscriptions
            .active
            .insert(identity.session_id.clone(), identity.clone());
        for (request_id, ok, payload, expected) in [
            (20, true, json!({}), true),
            (21, false, json!({}), false),
            (22, true, json!(null), false),
        ] {
            subscriptions
                .pending_composers
                .insert(request_id, identity.clone());
            let updates = subscriptions.process(StreamEvent::Response {
                request_id,
                ok,
                payload,
                error: None,
            });
            assert!(
                matches!(updates.as_slice(), [StreamViewUpdate::ComposerReceipt {
                request_id: actual, identity: original, accepted,
            }] if *actual == request_id && original == &identity && *accepted == expected)
            );
            assert!(subscriptions.pending_composers.is_empty());
            assert!(subscriptions.active("pty-1", "ws-1", "tab-1"));
        }
        subscriptions.pending_composers.insert(23, identity.clone());
        subscriptions.active.get_mut("pty-1").unwrap().lease_id = "recycled".into();
        let updates = subscriptions.process(StreamEvent::Response {
            request_id: 23,
            ok: true,
            payload: json!({}),
            error: None,
        });
        assert!(matches!(
            updates.as_slice(),
            [StreamViewUpdate::ComposerReceipt {
                accepted: false,
                ..
            }]
        ));
        assert!(subscriptions
            .process(StreamEvent::Response {
                request_id: 23,
                ok: true,
                payload: json!({}),
                error: None,
            })
            .is_empty());
    }

    #[test]
    fn native_observed_write_carries_original_view_lease_and_never_argv_text() {
        let identity = StreamSessionIdentity {
            session_id: "pty-1".into(),
            workspace_id: "workspace-one".into(),
            tab_id: "tab-1".into(),
            lease_id: "native-view-lease-1".into(),
        };
        let input = "echo 貓\r";
        let packet = observed_write_request(18, &identity, input.as_bytes());
        assert_eq!(packet["type"], "write");
        assert_eq!(packet["id"], 18);
        assert_eq!(packet["payload"]["workspaceId"], "workspace-one");
        assert_eq!(packet["payload"]["tabId"], "tab-1");
        assert_eq!(packet["payload"]["viewLeaseId"], "native-view-lease-1");
        assert_eq!(
            STANDARD
                .decode(packet["payload"]["dataBase64"].as_str().unwrap())
                .unwrap(),
            input.as_bytes(),
        );
        assert!(!native_stream_cli_args(std::path::Path::new("C:/runtime"))
            .iter()
            .any(|arg| arg == input));
        assert!(packet.get("token").is_none());
    }

    #[test]
    fn native_stream_decodes_only_expected_scoped_events() {
        let output = json!({"event": "output", "payload": {
            "sessionId": "pty-1", "dataBase64": "G1sySg=="
        }});
        assert!(matches!(
            parse_stream_event(&output).unwrap(),
            StreamEvent::Output { session_id, data }
                if session_id == "pty-1" && data == b"\x1b[2J"
        ));
        assert!(matches!(
            parse_stream_event(&json!({"event":"outputResyncRequired", "payload":{"sessionId":"pty-1"}})).unwrap(),
            StreamEvent::ResyncRequired { session_id } if session_id=="pty-1"
        ));
        assert!(parse_stream_event(&json!({"event": "mcpUiCommand", "payload": {}})).is_none());
        assert!(matches!(
            parse_stream_event(&json!({"event":"output","payload":{
                "sessionId":"pty-1","dataBase64":"not!base64"
            }})).unwrap(),
            StreamEvent::Error { session_id, .. } if session_id=="pty-1"
        ));
        assert!(parse_stream_event(
            &json!({"event":"output", "payload":{"sessionId":"bad\nhandle", "dataBase64":"YQ=="}})
        )
        .is_none());
        assert!(matches!(
            parse_stream_event(&json!({
                "event":"error",
                "payload":{"sessionId":"pty-1", "error":"Session moved"}
            })).unwrap(),
            StreamEvent::Error { session_id, reason }
                if session_id=="pty-1" && reason=="Session moved"
        ));
    }

    #[test]
    fn native_stream_commands_are_no_start_and_carry_only_scoped_session_data() {
        let cmd = observe_request(17, "pty-1", "ws-1", "tab-1", "view-1");
        assert_eq!(cmd["id"], 17);
        assert_eq!(cmd["type"], "observe");
        assert_eq!(cmd["payload"]["sessionId"], "pty-1");
        assert_eq!(cmd["payload"]["workspaceId"], "ws-1");
        assert_eq!(cmd["payload"]["tabId"], "tab-1");
        assert_eq!(cmd["payload"]["viewLeaseId"], "view-1");
        assert!(cmd.get("token").is_none());
        let args = native_stream_cli_args(std::path::Path::new("C:/runtime"));
        assert!(args.iter().any(|a| a == "--no-start"));
        assert!(args.iter().any(|a| a == "stream"));
        assert!(!args.iter().any(|a| a == "runtime-host" || a == "attach"));
    }

    #[test]
    fn sanitized_host_push_updates_only_exact_live_agent_without_terminal_observe() {
        use crate::terminal::{parse_terminal_list, TerminalDock};

        let mut dock = TerminalDock::for_workspace(7);
        let initial = serde_json::json!({"items":[{
            "handle":"pty-1", "workspaceId":"ws-1", "tabId":"tab-1",
            "running":true, "agentType":"codex", "agentState":"working",
            "stateStartedAt":"2026-11-11T07:00:00Z", "updatedAt":"2026-11-11T07:00:00Z"
        }]});
        assert!(dock.apply_session_list(7, parse_terminal_list(&initial).unwrap()));
        assert!(dock.open("pty-1"));
        let event = serde_json::json!({
            "event":"agentPresenceChanged", "payload":{"changes":[{
                "terminalSessionId":"pty-1", "workspaceId":"ws-1", "tabId":"tab-1",
                "agentType":"codex", "state":"waiting",
                "stateStartedAt":"2026-11-11T07:00:01+00:00",
                "updatedAt":"2026-11-11T07:00:01+00:00",
                "interrupted":false
            }]}
        });
        let mut stream = StreamSubscriptions::default();
        let updates = stream.process(parse_stream_event(&event).unwrap());
        let [StreamViewUpdate::AgentPresenceChanged {
            changes: Some(changes),
        }] = updates.as_slice()
        else {
            panic!("private stream must route the status event without observing PTY output");
        };
        assert!(dock.apply_agent_presence_changes(changes));
        assert_eq!(
            dock.sessions[0].agent_state,
            Some(AgentActivityState::Waiting)
        );
        assert_eq!(dock.tabs.len(), 1);
        assert_eq!(dock.active_tab, Some(0));
        assert!(dock.sessions[0].running);
    }

    #[test]
    fn background_recovery_requires_exact_running_host_ack_and_never_creates_view_lease() {
        let expected = ("pty-1".into(), "ws-1".into(), "tab-1".into());
        assert!(confirmed_background_recovery(
            expected.clone(),
            true,
            &json!({"sessionId":"wrong", "running":true})
        )
        .is_none());
        assert!(confirmed_background_recovery(
            expected.clone(),
            true,
            &json!({"sessionId":"pty-1", "running":false})
        )
        .is_none());
        assert!(confirmed_background_recovery(
            expected.clone(),
            false,
            &json!({"sessionId":"pty-1", "running":true})
        )
        .is_none());
        assert!(matches!(confirmed_background_recovery(
            expected, true, &json!({"sessionId":"pty-1", "running":true})
        ), Some(StreamViewUpdate::RecoveryReady {
            session_id, workspace_id, tab_id,
        }) if session_id == "pty-1" && workspace_id == "ws-1" && tab_id == "tab-1"));
    }

    #[test]
    fn native_stream_accepts_only_identity_scoped_agent_presence_changes() {
        let event = json!({
            "event":"agentPresenceChanged", "payload":{"changes":[{
                "terminalSessionId":"pty-1", "workspaceId":"ws-1",
                "tabId":"tab-1", "agentType":"codex", "state":"waiting",
                "stateStartedAt":"2026-11-11T07:00:00+00:00",
                "updatedAt":"2026-11-11T07:00:01+00:00",
                "interrupted":false,
                "contextChanged":true
            }]}
        });
        let StreamEvent::AgentPresenceChanged { changes } =
            parse_stream_event(&event).expect("recognized authenticated Host event")
        else {
            panic!("Host status push must not be discarded");
        };
        let changes = changes.expect("delta event");
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].session_id, "pty-1");
        assert_eq!(changes[0].workspace_id, "ws-1");
        assert_eq!(changes[0].tab_id, "tab-1");
        assert_eq!(changes[0].state, Some(AgentActivityState::Waiting));
        assert!(
            changes[0].context_changed,
            "private report changes should request an authenticated Context snapshot"
        );
        assert_eq!(changes[0].updated_at, "2026-11-11T07:00:01+00:00");
        assert!(
            matches!(
                parse_stream_event(&json!({"event":"agentPresenceChanged", "payload":{}})),
                Some(StreamEvent::AgentPresenceChanged { changes: None })
            ),
            "old Host invalidation must request a fresh list"
        );
        assert!(
            parse_stream_event(&json!({"event":"mcpUiCommand", "payload":event["payload"]}))
                .is_none()
        );
        let mut malformed = event.clone();
        malformed["payload"]["changes"][0]["contextChanged"] = json!("SECRET");
        assert!(
            parse_stream_event(&malformed).is_none(),
            "context invalidation must be boolean, never private message text"
        );
        malformed["payload"]["changes"][0]["contextChanged"] = json!(false);
        let Some(StreamEvent::AgentPresenceChanged {
            changes: Some(safe),
        }) = parse_stream_event(&malformed)
        else {
            panic!("valid false invalidation");
        };
        assert!(
            !safe[0].context_changed,
            "unrelated tool/status events must not refresh private Context"
        );
        assert!(
            parse_stream_event(&json!({"event":"agentPresenceChanged", "payload":{
                "changes":[{"terminalSessionId":"pty-1","workspaceId":"ws-1","tabId":"tab-1",
                  "state":"working","agentType":"codex","prompt":"SECRET"}]
            }}))
            .is_none(),
            "unsanitized Host payload must be rejected at Native boundary"
        );
    }
}
