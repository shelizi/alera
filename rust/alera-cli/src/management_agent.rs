//! Host-owned, global ACP conversation. UI connections are observers, not
//! process owners. No Terminal handle or Workspace identity is manufactured.
use crate::management_acp_transport::{AcpError, AcpEvent, AcpProcess, AcpSession};
use crate::management_actions::{ActionBook, Decision, ManagementAction, Outcome};
use alera_core::management_acp::{self as acp, ManagementProvider};
use alera_core::runtime::{ManagementSessionRecord, ManagementStoredEvent, RuntimeStore};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::mpsc,
    task::JoinHandle,
    time::timeout,
};

const COMMAND_CAPACITY: usize = 16;
const MAX_EVENTS: usize = 2048;
const MAX_HISTORY_BYTES: usize = 4 * 1024 * 1024;
const MAX_EVENT_BYTES: usize = 128 * 1024;
const MAX_PAGE_BYTES: usize = 256 * 1024;
const MAX_PERMISSION_BYTES: usize = 16 * 1024;
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const CANCEL_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RUNNING_SESSIONS: usize = 4;
const MAX_RESIDENT_SESSIONS: usize = 8;
const CHECKPOINT_INTERVAL: Duration = Duration::from_millis(750);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Starting,
    Ready,
    Queued,
    Running,
    Cancelling,
    Stopping,
    Stopped,
    Failed,
}

impl Phase {
    fn wire(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Ready => "ready",
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Cancelling => "cancelling",
            Self::Stopping => "stopping",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        }
    }
    fn active(self) -> bool {
        !matches!(self, Self::Stopped | Self::Failed)
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ManagerError {
    #[error("Management agent is already running or stopping")]
    Busy,
    #[error("Management agent generation changed; refresh before retrying")]
    Stale,
    #[error("Management agent is not in the required state")]
    State,
    #[error("Management agent input is invalid")]
    Input,
    #[error("Management agent command queue is unavailable")]
    Queue,
}

struct RetainedEvent {
    cursor: u64,
    bytes: usize,
    value: Value,
}

struct Permission {
    key: String,
    id: Value,
    params: Value,
    claimed: bool,
}

struct State {
    generation: String,
    management_session_id: Option<String>,
    saved_cursor: u64,
    history_error: bool,
    native_bound: bool,
    provider: ManagementProvider,
    phase: Phase,
    native_session_id: Option<String>,
    load_session: bool,
    mcp_token: Option<zeroize::Zeroizing<String>>,
    mcp_discovered: bool,
    turn: Option<String>,
    error: Option<String>,
    pending: Vec<Permission>,
    actions: ActionBook,
    events: VecDeque<RetainedEvent>,
    event_bytes: usize,
    cursor: u64,
}

impl State {
    fn new(provider: ManagementProvider) -> Self {
        Self {
            generation: uuid::Uuid::new_v4().to_string(),
            management_session_id: None,
            saved_cursor: 0,
            history_error: false,
            native_bound: false,
            provider,
            phase: Phase::Starting,
            native_session_id: None,
            load_session: false,
            mcp_token: None,
            mcp_discovered: false,
            turn: None,
            error: None,
            pending: Vec::new(),
            actions: ActionBook::default(),
            events: VecDeque::new(),
            event_bytes: 0,
            cursor: 0,
        }
    }

    fn push(&mut self, mut value: Value) {
        let mut bytes = serde_json::to_vec(&value).map_or(usize::MAX, |v| v.len());
        if bytes > MAX_EVENT_BYTES {
            value = json!({"kind":"omitted","reason":"eventTooLarge","originalBytes":bytes});
            bytes = serde_json::to_vec(&value).map_or(0, |v| v.len());
        }
        self.cursor += 1;
        self.event_bytes += bytes;
        self.events.push_back(RetainedEvent {
            cursor: self.cursor,
            bytes,
            value,
        });
        while self.events.len() > MAX_EVENTS || self.event_bytes > MAX_HISTORY_BYTES {
            if let Some(old) = self.events.pop_front() {
                self.event_bytes -= old.bytes;
            }
        }
    }

    fn status(&self) -> Value {
        json!({
            "generation": self.generation, "provider": self.provider,
            "managementSessionId": self.management_session_id,
            "historySavedThroughCursor": self.saved_cursor,
            "historyError": self.history_error,
            "phase": self.phase.wire(), "sessionId": self.native_session_id,
            "loadSession": self.load_session, "turnId": self.turn,
            "error": self.error, "latestCursor": self.cursor,
            "firstCursor": self.events.front().map_or(self.cursor+1, |e| e.cursor),
            "permissions": self.pending.iter().map(|p| json!({
                "key": p.key, "params": p.params, "submitted": p.claimed
            })).collect::<Vec<_>>(),
            "actions": self.actions.all(),
            "mcpEnabled": self.mcp_token.is_some(),
            "mcpConnected": self.phase.active() && self.phase != Phase::Stopping && self.mcp_discovered,
        })
    }

    fn page(&self, after: u64, limit: usize) -> Result<Value, ManagerError> {
        if after > self.cursor || limit == 0 || limit > 256 {
            return Err(ManagerError::Input);
        }
        let first = self.events.front().map_or(self.cursor + 1, |e| e.cursor);
        let gap = after.saturating_add(1) < first;
        let mut next = after.max(first.saturating_sub(1));
        let mut bytes = 0;
        let mut items = Vec::new();
        let start = next;
        for event in self.events.iter().filter(|e| e.cursor > start).take(limit) {
            if bytes + event.bytes > MAX_PAGE_BYTES {
                break;
            }
            bytes += event.bytes;
            items.push(json!({"cursor":event.cursor,"event":event.value}));
            next = event.cursor;
        }
        Ok(
            json!({"generation":self.generation,"items":items,"historyGap":gap,
            "firstCursor":first,"nextCursor":next,"latestCursor":self.cursor,
            "hasMore":next < self.cursor}),
        )
    }

    fn finish_turn(&mut self) {
        if self.phase == Phase::Cancelling || self.phase == Phase::Stopping {
            self.actions.invalidate_pending();
        }
        if self.phase != Phase::Stopping {
            self.phase = Phase::Ready;
        }
        self.turn = None;
        self.pending.clear();
    }
}

type Shared = Arc<Mutex<State>>;
fn state(shared: &Shared) -> MutexGuard<'_, State> {
    shared.lock().unwrap_or_else(|p| p.into_inner())
}

/// A deferred search is bound to the exact live turn that requested it.
/// Holding this lease never keeps a stopped ACP process or its token alive.
#[derive(Clone)]
pub(crate) struct ManagementSearchLease {
    shared: std::sync::Weak<Mutex<State>>,
    generation: String,
    turn: String,
}
impl ManagementSearchLease {
    pub(crate) fn is_current(&self) -> bool {
        self.shared.upgrade().is_some_and(|shared| {
            let s = state(&shared);
            s.generation == self.generation
                && s.turn.as_deref() == Some(self.turn.as_str())
                && matches!(s.phase, Phase::Running | Phase::Queued)
                && s.mcp_token.is_some()
        })
    }
}

enum Command {
    Prompt {
        turn: String,
        text: String,
    },
    Cancel {
        turn: String,
    },
    Permission {
        turn: String,
        key: String,
        id: Value,
        option: Option<String>,
    },
}

struct Run {
    shared: Shared,
    commands: mpsc::Sender<Command>,
    task: JoinHandle<()>,
    persistence: Option<SessionPersistence>,
}

#[derive(Clone)]
struct SessionPersistence {
    store: RuntimeStore,
    id: String,
    gate: Arc<tokio::sync::Mutex<()>>,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// A lightweight snapshot of the resolved launch file, not an attestation
/// of the transitive executables behind a Windows shim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AdapterFileStamp {
    path: PathBuf,
    len: u64,
    modified: std::time::SystemTime,
}
impl AdapterFileStamp {
    pub(crate) fn read(path: &Path) -> Option<Self> {
        let path = std::fs::canonicalize(path).ok()?;
        let meta = path.metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        Some(Self {
            path,
            len: meta.len(),
            modified: meta.modified().ok()?,
        })
    }
}

type AdapterProbeResult = Arc<Mutex<(Option<AdapterFileStamp>, Value)>>;
struct AdapterProbe {
    revision: u64,
    configured: Option<PathBuf>,
    result: AdapterProbeResult,
    task: JoinHandle<()>,
}
impl AdapterProbe {
    // Publish logical completion before notifying the Host. The join
    // handle may not have returned yet when its completion event arrives.
    fn running(&self) -> bool {
        !self.task.is_finished()
            && self.result.lock().unwrap_or_else(|p| p.into_inner()).1["status"] == "checking"
    }
}
struct ProbeFinishGuard {
    result: AdapterProbeResult,
    notify: Option<Box<dyn FnOnce() + Send>>,
}
impl Drop for ProbeFinishGuard {
    fn drop(&mut self) {
        {
            let mut result = self.result.lock().unwrap_or_else(|p| p.into_inner());
            if result.1["status"] == "checking" {
                result.1 = json!({"status":"interrupted","handshakeVerified":false,"sessionVerified":false,"promptVerified":false});
            }
        }
        if let Some(notify) = self.notify.take() {
            notify();
        }
    }
}
impl Drop for AdapterProbe {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Default)]
pub struct ManagementAgent {
    run: Option<Run>,
    named: BTreeMap<String, Run>,
    probes: BTreeMap<ManagementProvider, AdapterProbe>,
}

impl ManagementAgent {
    pub(crate) fn probe_status(
        &self,
        provider: ManagementProvider,
        revision: u64,
        configured: Option<&Path>,
        resolved: Option<&AdapterFileStamp>,
    ) -> Value {
        let Some(probe) = self
            .probes
            .get(&provider)
            .filter(|p| p.revision == revision && p.configured.as_deref() == configured)
        else {
            return json!({"status":"notTested","handshakeVerified":false});
        };
        let result = probe.result.lock().unwrap_or_else(|p| p.into_inner());
        if result.1["status"] != "checking" && result.0.as_ref() != resolved {
            return json!({"status":"notTested","handshakeVerified":false});
        }
        if result.1["status"] == "checking" && probe.task.is_finished() {
            return json!({"status":"interrupted","handshakeVerified":false});
        }
        result.1.clone()
    }

    pub(crate) fn start_adapter_probe(
        &mut self,
        provider: ManagementProvider,
        revision: u64,
        configured: Option<PathBuf>,
        cwd: PathBuf,
        on_finished: impl FnOnce() + Send + 'static,
    ) -> Result<Value, ManagerError> {
        if self.probes.values().any(AdapterProbe::running)
            || self.occupied_count() >= MAX_RUNNING_SESSIONS
        {
            return Err(ManagerError::Busy);
        }
        let initial = json!({"status":"checking","handshakeVerified":false,"sessionVerified":false,"promptVerified":false});
        let result = Arc::new(Mutex::new((None, initial.clone())));
        let shared = result.clone();
        let guard = ProbeFinishGuard {
            result: shared.clone(),
            notify: Some(Box::new(on_finished)),
        };
        let path_override = configured.clone();
        let task = tokio::spawn(async move {
            let _guard = guard;
            let directory = cwd.clone();
            let resolved = tokio::task::spawn_blocking(move || {
                alera_core::runtime::prepare_private_runtime_directory(&directory)?;
                let path = resolve_preset(provider, path_override)?;
                let stamp = AdapterFileStamp::read(&path).ok_or(AcpError::InvalidLaunch)?;
                Ok::<_, AcpError>((path, stamp))
            })
            .await;
            let (path, mut outcome) = match resolved {
                Ok(Ok((path, stamp))) => {
                    let outcome = crate::management_acp_transport::probe_initialized_adapter(
                        provider, &path, &cwd,
                    )
                    .await;
                    let after = tokio::task::spawn_blocking(move || AdapterFileStamp::read(&path))
                        .await
                        .ok()
                        .flatten();
                    if after.as_ref() == Some(&stamp) {
                        (Some(stamp), outcome)
                    } else {
                        (
                            after,
                            json!({"status":"adapterChanged","handshakeVerified":false,"sessionVerified":false,"promptVerified":false}),
                        )
                    }
                }
                _ => (
                    None,
                    json!({"status":"adapterUnavailable","handshakeVerified":false,"sessionVerified":false,"promptVerified":false}),
                ),
            };
            outcome["checkedAt"] = json!(chrono::Utc::now());
            *shared.lock().unwrap_or_else(|p| p.into_inner()) = (path, outcome);
        });
        self.probes.insert(
            provider,
            AdapterProbe {
                revision,
                configured,
                result,
                task,
            },
        );
        Ok(initial)
    }
    #[cfg(test)]
    pub(crate) fn test_begin_action_turn(&self, generation: &str) -> String {
        let run = self.exact(generation).unwrap();
        let mut s = state(&run.shared);
        s.phase = Phase::Running;
        let turn = uuid::Uuid::new_v4().to_string();
        s.turn = Some(turn.clone());
        turn
    }

    pub(crate) fn propose_action(
        &self,
        generation: &str,
        action: ManagementAction,
    ) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        if !matches!(s.phase, Phase::Running | Phase::Queued) || s.mcp_token.is_none() {
            return Err(ManagerError::State);
        }
        let turn = s.turn.clone().ok_or(ManagerError::State)?;
        s.actions
            .propose(&turn, action)
            .map_err(|_| ManagerError::State)
    }

    pub(crate) fn action_status(&self, generation: &str, id: &str) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        state(&run.shared)
            .actions
            .status(id)
            .ok_or(ManagerError::Stale)
    }

    pub(crate) fn decide_action(
        &self,
        generation: &str,
        turn: &str,
        id: &str,
        approved: bool,
    ) -> Result<Decision, ManagerError> {
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        if !matches!(s.phase, Phase::Ready | Phase::Running | Phase::Queued)
            || s.mcp_token.is_none()
            || s.turn.as_deref().is_some_and(|current| current != turn)
        {
            return Err(ManagerError::State);
        }
        let decision = s
            .actions
            .decide(id, turn, approved)
            .map_err(|_| ManagerError::Stale)?;
        if let Decision::Declined(receipt) = &decision {
            s.push(json!({"kind":"managementActionResult","actionId":id,"status":"declined","receipt":receipt}));
        }
        Ok(decision)
    }

    pub(crate) fn settle_action(
        &self,
        generation: &str,
        id: &str,
        outcome: Outcome,
    ) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        let result = s
            .actions
            .settle(id, outcome)
            .map_err(|_| ManagerError::Stale)?;
        s.push(json!({"kind":"managementActionResult","actionId":id,"status":result["status"],"receipt":result}));
        Ok(result)
    }
    #[cfg(test)]
    pub(crate) fn test_capability(&mut self) -> (String, String) {
        self.test_scoped_capability(None)
    }
    #[cfg(test)]
    pub(crate) fn test_named_capability(&mut self, id: &str) -> (String, String) {
        self.test_scoped_capability(Some(id))
    }
    #[cfg(test)]
    fn test_scoped_capability(&mut self, id: Option<&str>) -> (String, String) {
        let mut initial = State::new(ManagementProvider::Claude);
        initial.management_session_id = id.map(str::to_owned);
        initial.phase = Phase::Ready;
        let generation = initial.generation.clone();
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        initial.mcp_token = Some(zeroize::Zeroizing::new(token.clone()));
        let shared = Arc::new(Mutex::new(initial));
        let (commands, _) = mpsc::channel(1);
        let run = Run {
            shared,
            commands,
            task: tokio::spawn(std::future::pending()),
            persistence: None,
        };
        if let Some(id) = id {
            self.named.insert(id.to_owned(), run);
        } else {
            self.run = Some(run);
        }
        (generation, token)
    }

    pub fn is_active(&self) -> bool {
        self.active_count() > 0 || self.probes.values().any(AdapterProbe::running)
    }
    pub fn active_count(&self) -> usize {
        self.run
            .iter()
            .chain(self.named.values())
            .filter(|r| state(&r.shared).phase.active())
            .count()
    }
    fn occupied_count(&self) -> usize {
        self.probes.values().filter(|p| p.running()).count()
            + self
                .run
                .iter()
                .chain(self.named.values())
                .filter(|r| !r.task.is_finished() || state(&r.shared).phase.active())
                .count()
    }

    pub fn named_status(&self, id: &str) -> Option<Value> {
        self.named.get(id).map(|r| state(&r.shared).status())
    }
    pub fn named_is_active(&self, id: &str) -> bool {
        self.named
            .get(id)
            .is_some_and(|r| !r.task.is_finished() || state(&r.shared).phase.active())
    }
    pub fn matches_scope(&self, id: Option<&str>, generation: &str) -> bool {
        match id {
            Some(id) => self
                .named
                .get(id)
                .is_some_and(|r| state(&r.shared).generation == generation),
            None => self
                .run
                .as_ref()
                .is_some_and(|r| state(&r.shared).generation == generation),
        }
    }

    // The unscoped panel is an interim view until it migrates to explicit IDs.
    // Never redirect its actions to the selected named conversation.
    pub fn start_named(
        &mut self,
        record: &ManagementSessionRecord,
        store: RuntimeStore,
        executable: Option<PathBuf>,
        cwd: PathBuf,
        on_finished: impl FnOnce() + Send + 'static,
    ) -> Result<Value, ManagerError> {
        if record.archived
            || (record.launch_attempted && record.native_session_id.is_none())
            || (record.native_session_id.is_some() && !record.load_session)
        {
            return Err(ManagerError::State);
        }
        if self.named_is_active(&record.id) || self.occupied_count() >= MAX_RUNNING_SESSIONS {
            return Err(ManagerError::Busy);
        }
        if self.named.get(&record.id).is_some_and(|r| {
            let s = state(&r.shared);
            s.history_error || s.saved_cursor < s.cursor
        }) {
            return Err(ManagerError::State);
        }
        if !self.named.contains_key(&record.id) && self.named.len() >= MAX_RESIDENT_SESSIONS {
            let evict = self
                .named
                .iter()
                .find(|(_, r)| {
                    r.task.is_finished() && {
                        let s = state(&r.shared);
                        !s.phase.active() && !s.history_error && s.saved_cursor == s.cursor
                    }
                })
                .map(|(id, _)| id.clone())
                .ok_or(ManagerError::Busy)?;
            self.named.remove(&evict);
        }
        let run = Self::spawn_run(
            record.provider,
            executable,
            cwd,
            record.native_session_id.clone(),
            record.mcp_enabled,
            Some(SessionPersistence {
                store,
                id: record.id.clone(),
                gate: Arc::new(tokio::sync::Mutex::new(())),
            }),
            on_finished,
        )?;
        let status = state(&run.shared).status();
        self.named.insert(record.id.clone(), run);
        Ok(status)
    }

    pub fn status(&self) -> Value {
        self.run.as_ref().map_or_else(
            || json!({"phase":"stopped","mcpConnected":false,"latestCursor":0}),
            |r| state(&r.shared).status(),
        )
    }

    pub fn start(
        &mut self,
        provider: ManagementProvider,
        executable: Option<PathBuf>,
        cwd: PathBuf,
        resume: Option<String>,
        enable_mcp: bool,
        on_finished: impl FnOnce() + Send + 'static,
    ) -> Result<Value, ManagerError> {
        if self.run.as_ref().is_some_and(|r| !r.task.is_finished())
            || self.occupied_count() >= MAX_RUNNING_SESSIONS
        {
            return Err(ManagerError::Busy);
        }
        self.run = Some(Self::spawn_run(
            provider,
            executable,
            cwd,
            resume,
            enable_mcp,
            None,
            on_finished,
        )?);
        Ok(self.status())
    }

    fn spawn_run(
        provider: ManagementProvider,
        executable: Option<PathBuf>,
        cwd: PathBuf,
        resume: Option<String>,
        enable_mcp: bool,
        persistence: Option<SessionPersistence>,
        on_finished: impl FnOnce() + Send + 'static,
    ) -> Result<Run, ManagerError> {
        if executable
            .as_ref()
            .is_some_and(|p| !valid_preset_path(provider, p))
            || resume
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > 1024 || s.chars().any(char::is_control))
            || !cwd.is_absolute()
        {
            return Err(ManagerError::Input);
        }
        let mut initial = State::new(provider);
        initial.management_session_id = persistence.as_ref().map(|p| p.id.clone());
        if enable_mcp {
            initial.mcp_token = Some(zeroize::Zeroizing::new(format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            )));
        }
        let shared = Arc::new(Mutex::new(initial));
        let (commands, receiver) = mpsc::channel(COMMAND_CAPACITY);
        // Create guard before spawn, so abort before the first poll also
        // settles the generation and re-arms Host idle shutdown.
        let guard = FinishGuard {
            shared: shared.clone(),
            notify: Some(Box::new(on_finished)),
        };
        let task = tokio::spawn(run_process(
            shared.clone(),
            provider,
            executable,
            cwd,
            resume,
            receiver,
            persistence.clone(),
            guard,
        ));
        Ok(Run {
            shared,
            commands,
            task,
            persistence,
        })
    }

    fn exact(&self, generation: &str) -> Result<&Run, ManagerError> {
        self.run
            .iter()
            .chain(self.named.values())
            .find(|r| state(&r.shared).generation == generation)
            .ok_or(ManagerError::Stale)
    }

    /// Host-minted capability is independent of every PTY and revoked on stop.
    pub fn authorize_mcp(&self, generation: &str, token: &str, mark_discovered: bool) -> bool {
        let Ok(run) = self.exact(generation) else {
            return false;
        };
        let mut s = state(&run.shared);
        if !s.phase.active() || s.phase == Phase::Stopping {
            return false;
        }
        let Some(expected) = s.mcp_token.as_ref() else {
            return false;
        };
        let actual = token.as_bytes();
        let expected = expected.as_bytes();
        if actual.len() != 64 || expected.len() != 64 {
            return false;
        }
        let mut difference = 0u8;
        for (a, b) in actual.iter().zip(expected) {
            difference |= a ^ b;
        }
        if difference != 0 {
            return false;
        }
        if mark_discovered {
            s.mcp_discovered = true;
        }
        true
    }

    pub(crate) fn search_lease(
        &self,
        generation: &str,
        token: &str,
    ) -> Option<ManagementSearchLease> {
        if !self.authorize_mcp(generation, token, true) {
            return None;
        }
        let run = self.exact(generation).ok()?;
        let s = state(&run.shared);
        if !matches!(s.phase, Phase::Running | Phase::Queued) || s.mcp_token.is_none() {
            return None;
        }
        Some(ManagementSearchLease {
            shared: Arc::downgrade(&run.shared),
            generation: generation.to_owned(),
            turn: s.turn.clone()?,
        })
    }

    pub fn events(
        &self,
        generation: &str,
        after: u64,
        limit: usize,
    ) -> Result<Value, ManagerError> {
        state(&self.exact(generation)?.shared).page(after, limit)
    }

    pub fn prompt(&self, generation: &str, text: String) -> Result<Value, ManagerError> {
        if text.trim().is_empty() || text.len() > acp::MAX_PROMPT_BYTES {
            return Err(ManagerError::Input);
        }
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        if s.phase != Phase::Ready {
            return Err(ManagerError::State);
        }
        let turn = uuid::Uuid::new_v4().to_string();
        run.commands
            .try_send(Command::Prompt {
                turn: turn.clone(),
                text: text.clone(),
            })
            .map_err(|_| ManagerError::Queue)?;
        s.turn = Some(turn.clone());
        s.phase = Phase::Queued;
        s.actions.invalidate_pending();
        s.push(json!({"kind":"userPrompt","turnId":turn,"text":text}));
        Ok(json!({"accepted":true,"turnId":turn}))
    }

    pub fn cancel(&self, generation: &str, turn: &str) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        if s.turn.as_deref() != Some(turn) {
            return Err(ManagerError::Stale);
        }
        if s.phase == Phase::Cancelling {
            return Ok(json!({"accepted":true}));
        }
        if !matches!(s.phase, Phase::Queued | Phase::Running) {
            return Err(ManagerError::State);
        }
        run.commands
            .try_send(Command::Cancel {
                turn: turn.to_owned(),
            })
            .map_err(|_| ManagerError::Queue)?;
        s.phase = Phase::Cancelling;
        s.actions.invalidate_pending();
        Ok(json!({"accepted":true}))
    }

    pub fn permission(
        &self,
        generation: &str,
        turn: &str,
        key: &str,
        option: Option<String>,
    ) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        if s.turn.as_deref() != Some(turn) {
            return Err(ManagerError::Stale);
        }
        if s.phase != Phase::Running {
            return Err(ManagerError::State);
        }
        let pending = s
            .pending
            .iter_mut()
            .find(|p| p.key == key)
            .ok_or(ManagerError::Stale)?;
        if pending.claimed {
            return Err(ManagerError::State);
        }
        acp::permission_response(&pending.id, &pending.params, option.as_deref())
            .map_err(|_| ManagerError::Input)?;
        run.commands
            .try_send(Command::Permission {
                turn: turn.to_owned(),
                key: key.to_owned(),
                id: pending.id.clone(),
                option,
            })
            .map_err(|_| ManagerError::Queue)?;
        pending.claimed = true;
        Ok(json!({"accepted":true}))
    }

    pub fn stop(&mut self, generation: &str) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        {
            let mut s = state(&run.shared);
            if s.phase.active() && s.phase != Phase::Stopping {
                if let Some(turn) = s.turn.take() {
                    s.push(json!({"kind":"turnInterrupted","turnId":turn,"outcome":"unknown"}));
                }
                s.phase = Phase::Stopping;
                s.actions.invalidate_pending();
                s.mcp_token = None;
                s.mcp_discovered = false;
                run.task.abort();
            }
        }
        Ok(state(&run.shared).status())
    }

    pub async fn flush_named(&self, id: &str) -> Result<(), ManagerError> {
        let run = self.named.get(id).ok_or(ManagerError::State)?;
        if let Some(p) = &run.persistence {
            flush_history(&run.shared, p)
                .await
                .map_err(|_| ManagerError::State)?;
        }
        Ok(())
    }

    pub async fn shutdown(&mut self) {
        self.probes.clear();
        let mut runs = std::mem::take(&mut self.named)
            .into_values()
            .collect::<Vec<_>>();
        runs.extend(self.run.take());
        // Revoke every generation before awaiting any child or database I/O.
        for run in &runs {
            {
                let mut s = state(&run.shared);
                if s.phase.active() {
                    if let Some(turn) = s.turn.take() {
                        s.push(json!({"kind":"turnInterrupted","turnId":turn,"outcome":"unknown"}));
                    }
                    s.phase = Phase::Stopping;
                }
                s.actions.invalidate_pending();
                s.mcp_token = None;
                s.mcp_discovered = false;
            }
            run.task.abort();
        }
        for mut run in runs {
            if !run.task.is_finished() {
                let _ = timeout(Duration::from_secs(2), &mut run.task).await;
            }
            if let Some(p) = &run.persistence {
                let _ = timeout(Duration::from_secs(3), flush_history(&run.shared, p)).await;
            }
        }
    }
}

fn valid_preset_path(provider: ManagementProvider, path: &Path) -> bool {
    provider.valid_executable_path(path)
}

pub(crate) fn resolve_preset(
    provider: ManagementProvider,
    explicit: Option<PathBuf>,
) -> Result<PathBuf, AcpError> {
    if let Some(p) = explicit {
        return if valid_preset_path(provider, &p) && p.is_file() {
            Ok(p)
        } else {
            Err(AcpError::InvalidLaunch)
        };
    }
    let name = provider.launch_preset().executable;
    let path = std::env::var_os("PATH").ok_or(AcpError::InvalidLaunch)?;
    for dir in std::env::split_paths(&path).filter(|p| p.is_absolute()) {
        #[cfg(windows)]
        let names = [
            format!("{name}.exe"),
            format!("{name}.cmd"),
            format!("{name}.bat"),
        ];
        #[cfg(not(windows))]
        let names = [name.to_owned()];
        for candidate in names {
            let file = dir.join(candidate);
            if file.is_file() {
                return Ok(file);
            }
        }
    }
    Err(AcpError::InvalidLaunch)
}

struct FinishGuard {
    shared: Shared,
    notify: Option<Box<dyn FnOnce() + Send>>,
}

impl Drop for FinishGuard {
    fn drop(&mut self) {
        {
            let mut s = state(&self.shared);
            if s.phase.active() {
                s.phase = if s.phase == Phase::Stopping {
                    Phase::Stopped
                } else {
                    Phase::Failed
                };
                if s.phase == Phase::Failed && s.error.is_none() {
                    s.error = Some("Management agent stopped unexpectedly".into());
                }
                s.turn = None;
                s.pending.clear();
            }
            s.actions.invalidate_pending();
            s.mcp_token = None;
            s.mcp_discovered = false;
        }
        if let Some(notify) = self.notify.take() {
            notify();
        }
    }
}

async fn run_process(
    shared: Shared,
    provider: ManagementProvider,
    executable: Option<PathBuf>,
    cwd: PathBuf,
    resume: Option<String>,
    receiver: mpsc::Receiver<Command>,
    persistence: Option<SessionPersistence>,
    _guard: FinishGuard,
) {
    let result = async {
        // Do not block the server actor on directory ACLs / executable discovery.
        let path = cwd.clone();
        let executable = tokio::task::spawn_blocking(move || {
            alera_core::runtime::prepare_private_runtime_directory(&path)?;
            resolve_preset(provider, executable)
        })
        .await
        .map_err(|_| AcpError::Failed)??;
        let mut process =
            AcpProcess::spawn(provider, &executable, &cwd, env!("CARGO_PKG_VERSION")).await?;
        let generation = state(&shared).generation.clone();
        let servers = management_mcp_servers(&shared, &cwd)?;
        if let Some(p) = &persistence {
            if resume.is_some() && !process.session.capabilities.load_session {
                return Err(acp::ProtocolError::LoadUnsupported.into());
            }
            p.store
                .begin_management_native_open(&p.id, &generation, resume.as_deref())
                .await
                .map_err(|_| AcpError::Storage)?;
        }
        let replay = process
            .session
            .open(&cwd, &servers, resume.as_deref())
            .await?;
        if let Some(p) = &persistence {
            let native = process
                .session
                .session_id()
                .ok_or(AcpError::UnexpectedResponse)?;
            p.store
                .bind_management_native_session(
                    &p.id,
                    &generation,
                    native,
                    process.session.capabilities.load_session,
                )
                .await
                .map_err(|_| AcpError::Storage)?;
        }
        {
            let mut s = state(&shared);
            if s.phase == Phase::Stopping {
                return Err(AcpError::Failed);
            }
            s.native_session_id = process.session.session_id().map(str::to_owned);
            s.native_bound = persistence.is_some();
            s.load_session = process.session.capabilities.load_session;
            for update in replay {
                s.push(json!({"kind":"update","replay":true,"update":update}));
            }
            s.phase = Phase::Ready;
        }
        let result = drive(
            &shared,
            &mut process.session,
            receiver,
            persistence.as_ref(),
        )
        .await;
        close_run_admission(&shared, &result);
        let _ = timeout(Duration::from_secs(2), process.shutdown()).await;
        result
    }
    .await;
    close_run_admission(&shared, &result);
    if let Some(p) = &persistence {
        let _ = flush_history(&shared, p).await;
    }
}

fn close_run_admission(shared: &Shared, result: &Result<(), AcpError>) {
    let mut s = state(shared);
    if let Some(turn) = s.turn.take() {
        s.push(json!({"kind":"turnInterrupted","turnId":turn,"outcome":"unknown"}));
    }
    if s.phase == Phase::Stopping {
        s.phase = Phase::Stopped;
    } else if s.phase.active() {
        if let Err(error) = result {
            s.error = Some(error.to_string());
            s.phase = Phase::Failed;
        } else {
            s.phase = Phase::Stopped;
        }
    }
    s.pending.clear();
    s.actions.invalidate_pending();
    s.mcp_token = None;
    s.mcp_discovered = false;
}

fn management_mcp_servers(
    shared: &Shared,
    cwd: &Path,
) -> Result<Vec<acp::StdioMcpServer>, AcpError> {
    let s = state(shared);
    let Some(token) = s.mcp_token.as_ref() else {
        return Ok(Vec::new());
    };
    let runtime = cwd
        .parent()
        .and_then(Path::to_str)
        .ok_or(AcpError::InvalidLaunch)?;
    let exe = std::env::current_exe()?;
    let command = exe.to_str().ok_or(AcpError::InvalidLaunch)?.to_owned();
    Ok(vec![acp::StdioMcpServer {
        name: "alera-management".into(),
        command,
        args: vec![
            "mcp".into(),
            "--runtime-dir".into(),
            runtime.into(),
            "serve-management".into(),
        ],
        env: vec![
            acp::McpEnvironment {
                name: "ALERA_MANAGEMENT_MCP_GENERATION".into(),
                value: s.generation.clone(),
            },
            acp::McpEnvironment {
                name: "ALERA_MANAGEMENT_MCP_TOKEN".into(),
                value: token.to_string(),
            },
        ],
    }])
}

/// Persist the conversation and display-safe tool summaries, not arbitrary
/// ACP tool input/output or pending permission payloads. Native replay is
/// tagged and excluded from the historical log to avoid duplicate turns.
pub(crate) fn history_event(value: &Value) -> Option<Value> {
    match value["kind"].as_str()? {
        "userPrompt"
        | "promptFinished"
        | "promptRejected"
        | "turnInterrupted"
        | "omitted"
        | "managementActionResult"
        | "permissionCancelled"
        | "historyGap" => Some(value.clone()),
        "update" => {
            if value["replay"] == true {
                return None;
            }
            let update = &value["update"];
            match update["sessionUpdate"].as_str()? {
                "agent_message_chunk" if update["content"]["type"] == "text" => Some(
                    json!({"kind":"update","update":{"sessionUpdate":update["sessionUpdate"],"content":{"type":"text","text":update["content"]["text"].as_str()?}}}),
                ),
                "tool_call" | "tool_call_update" => Some(json!({"kind":"update","update":{
                    "sessionUpdate":update["sessionUpdate"],"toolCallId":update["toolCallId"],
                    "title":update["title"],"status":update["status"]
                }})),
                _ => None,
            }
        }
        _ => None,
    }
}

async fn checkpoint_history(shared: &Shared, p: &SessionPersistence) -> Result<bool, AcpError> {
    let _gate = p.gate.lock().await;
    let (generation, next, events) = {
        let s = state(shared);
        if !s.native_bound || s.saved_cursor == s.cursor {
            return Ok(false);
        }
        let page = s.page(s.saved_cursor, 64).map_err(|_| AcpError::Storage)?;
        let next = page["nextCursor"].as_u64().ok_or(AcpError::Storage)?;
        let mut events = Vec::new();
        if page["historyGap"] == true {
            let before = page["firstCursor"]
                .as_u64()
                .ok_or(AcpError::Storage)?
                .saturating_sub(1);
            events.push(ManagementStoredEvent {
                cursor: before as i64,
                event: json!({"kind":"historyGap","reason":"liveRetentionExceeded"}),
            });
        }
        for item in page["items"].as_array().ok_or(AcpError::Storage)? {
            if let Some(event) = history_event(&item["event"]) {
                events.push(ManagementStoredEvent {
                    cursor: item["cursor"].as_i64().ok_or(AcpError::Storage)?,
                    event,
                });
            }
        }
        (s.generation.clone(), next, events)
    };
    let result = timeout(
        Duration::from_secs(5),
        p.store
            .append_management_history(&p.id, &generation, &events),
    )
    .await;
    let mut s = state(shared);
    if !matches!(result, Ok(Ok(()))) {
        s.history_error = true;
        return Err(AcpError::Storage);
    }
    s.saved_cursor = s.saved_cursor.max(next);
    s.history_error = false;
    Ok(s.saved_cursor < s.cursor)
}

async fn flush_history(shared: &Shared, p: &SessionPersistence) -> Result<(), AcpError> {
    // A bounded suffix, not an unbounded drain of a still-producing turn.
    for _ in 0..64 {
        if !checkpoint_history(shared, p).await? {
            return Ok(());
        }
    }
    state(shared).history_error = true;
    Err(AcpError::Storage)
}

async fn drive<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    shared: &Shared,
    session: &mut AcpSession<R, W>,
    mut commands: mpsc::Receiver<Command>,
    persistence: Option<&SessionPersistence>,
) -> Result<(), AcpError> {
    let mut cancelling_until: Option<tokio::time::Instant> = None;
    let mut checkpoint = tokio::time::interval(CHECKPOINT_INTERVAL);
    checkpoint.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _=checkpoint.tick(), if persistence.is_some()=>{
                if let Some(p)=persistence {let _=checkpoint_history(shared,p).await;}
            }
            action=commands.recv()=>{
                let Some(action)=action else{return Ok(())};
                match action {
                    Command::Prompt{turn,text}=>{
                        if state(shared).turn.as_deref()!=Some(turn.as_str()){continue}
                        timeout(WRITE_TIMEOUT,session.start_prompt(&text)).await.map_err(|_|AcpError::Timeout)??;
                        let mut s=state(shared);
                        if s.phase==Phase::Queued{s.phase=Phase::Running;}
                    }
                    Command::Cancel{turn}=>{
                        if state(shared).turn.as_deref()!=Some(turn.as_str()){continue}
                        timeout(WRITE_TIMEOUT,session.cancel()).await.map_err(|_|AcpError::Timeout)??;
                        state(shared).pending.clear();
                        cancelling_until=Some(tokio::time::Instant::now()+CANCEL_TIMEOUT);
                    }
                    Command::Permission{turn,key,id,option}=>{
                        if state(shared).turn.as_deref()!=Some(turn.as_str()){continue}
                        timeout(WRITE_TIMEOUT,session.answer_permission(&id,option.as_deref())).await.map_err(|_|AcpError::Timeout)??;
                        let mut s=state(shared);
                        s.pending.retain(|p|p.key!=key);
                        s.push(json!({"kind":"permissionAnswered","key":key}));
                    }
                }
            }
            message=session.receive_message()=>{
                let message=message?;
                // Finish response writes outside the select branch futures.
                let Some(event)=timeout(WRITE_TIMEOUT,session.handle_message(message)).await.map_err(|_|AcpError::Timeout)?? else{continue};
                match event {
                    AcpEvent::Update(update)=>{state(shared).push(json!({"kind":"update","update":update}));}
                    AcpEvent::Permission{id,params}=>{
                        let bytes=serde_json::to_vec(&params).map_or(usize::MAX,|v|v.len());
                        let cancelling=state(shared).phase==Phase::Cancelling;
                        if bytes>MAX_PERMISSION_BYTES || cancelling {
                            timeout(WRITE_TIMEOUT,session.answer_permission(&id,None)).await.map_err(|_|AcpError::Timeout)??;
                            state(shared).push(json!({"kind":"permissionCancelled","reason":if cancelling{"cancelledTurn"}else{"oversizedRequest"}}));
                            continue
                        }
                        let key=uuid::Uuid::new_v4().to_string();
                        let mut s=state(shared);
                        s.push(json!({"kind":"permission","key":key}));
                        s.pending.push(Permission{key,id,params,claimed:false});
                    }
                    AcpEvent::PromptFinished{stop_reason}=>{
                        cancelling_until=None;
                        let mut s=state(shared);
                        let turn=s.turn.clone();
                        if stop_reason != "end_turn" { s.actions.invalidate_pending(); }
                        s.push(json!({"kind":"promptFinished","turnId":turn,"stopReason":stop_reason}));
                        s.finish_turn();
                    }
                    AcpEvent::PromptRejected{code}=>{
                        cancelling_until=None;
                        let mut s=state(shared);
                        let turn=s.turn.clone();
                        s.actions.invalidate_pending();
                        s.push(json!({"kind":"promptRejected","turnId":turn,"code":code}));
                        s.finish_turn();
                    }
                }
            }
            _=async {
                match cancelling_until {
                    Some(deadline)=>tokio::time::sleep_until(deadline).await,
                    None=>std::future::pending::<()>().await,
                }
            }=>return Err(AcpError::Timeout),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn management_adapter_probe_invalidates_changed_file_and_finishes_before_callback() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("adapter");
        std::fs::write(&path, b"first").unwrap();
        let stamp = AdapterFileStamp::read(&path).unwrap();
        let result: AdapterProbeResult = Arc::new(Mutex::new((
            Some(stamp.clone()),
            json!({"status":"initialized","handshakeVerified":true}),
        )));
        let mut manager = ManagementAgent::default();
        manager.probes.insert(
            ManagementProvider::Codex,
            AdapterProbe {
                revision: 1,
                configured: Some(path.clone()),
                result: result.clone(),
                task: tokio::spawn(std::future::pending()),
            },
        );
        assert!(!manager.is_active()); // join handle has not returned
        assert_eq!(
            manager.probe_status(ManagementProvider::Codex, 1, Some(&path), Some(&stamp))
                ["handshakeVerified"],
            true
        );
        std::fs::write(&path, b"updated launch file").unwrap();
        let changed = AdapterFileStamp::read(&path).unwrap();
        assert_ne!(stamp, changed);
        assert_eq!(
            manager.probe_status(ManagementProvider::Codex, 1, Some(&path), Some(&changed))
                ["status"],
            "notTested"
        );
        let observed = result.clone();
        result.lock().unwrap().1 = json!({"status":"checking"});
        assert!(manager.is_active());
        drop(ProbeFinishGuard {
            result,
            notify: Some(Box::new(move || {
                assert_eq!(observed.lock().unwrap().1["status"], "interrupted");
            })),
        });
        assert!(!manager.is_active());
    }

    #[tokio::test]
    async fn management_adapter_probe_is_revision_scoped_and_does_not_create_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = ManagementAgent::default();
        let missing = dir.path().join(if cfg!(windows) {
            "codex-acp.exe"
        } else {
            "codex-acp"
        });
        let started = manager
            .start_adapter_probe(
                ManagementProvider::Codex,
                7,
                Some(missing.clone()),
                dir.path().join("probe"),
                || {},
            )
            .unwrap();
        assert_eq!(started["status"], "checking");
        assert_eq!(
            manager.probe_status(ManagementProvider::Codex, 8, Some(&missing), None)["status"],
            "notTested"
        );
        let probe = manager.probes.get_mut(&ManagementProvider::Codex).unwrap();
        tokio::time::timeout(Duration::from_secs(5), &mut probe.task)
            .await
            .unwrap()
            .unwrap();
        let result = manager.probe_status(ManagementProvider::Codex, 7, Some(&missing), None);
        assert_eq!(result["status"], "adapterUnavailable");
        assert_eq!(result["handshakeVerified"], false);
        assert_eq!(result["sessionVerified"], false);
        assert_eq!(manager.active_count(), 0);
        assert!(!manager.is_active());
        assert!(manager.named.is_empty());
    }

    // Opt-in real-host diagnostic, never part of unattended regression tests.
    #[tokio::test]
    #[ignore = "launches locally installed ACP adapters for initialize-only diagnostics"]
    async fn management_installed_adapter_initialize_probe() {
        let dir = tempfile::tempdir().unwrap();
        for provider in ManagementProvider::ALL {
            let result = match resolve_preset(provider, None) {
                Ok(path) => {
                    crate::management_acp_transport::probe_initialized_adapter(
                        provider,
                        &path,
                        dir.path(),
                    )
                    .await
                }
                Err(_) => {
                    json!({"status":"adapterUnavailable","handshakeVerified":false,"sessionVerified":false,"promptVerified":false})
                }
            };
            assert_eq!(result["sessionVerified"], false);
            assert_eq!(result["promptVerified"], false);
            println!(
                "MANAGEMENT_ACP_PROBE {}",
                json!({"provider":provider,"result":result})
            );
        }
    }

    /// Opt-in provider acceptance. Creates one separate native conversation
    /// per installed provider, never touches existing user conversations,
    /// registers MCP, answers authentication, or sends a prompt.
    #[tokio::test]
    #[ignore = "creates isolated native ACP test conversations and reloads their exact IDs"]
    async fn management_installed_adapter_session_roundtrip() {
        let root = tempfile::tempdir().unwrap();
        for (index, provider) in ManagementProvider::ALL.into_iter().enumerate() {
            let cwd = root.path().join(format!("provider-{index}"));
            std::fs::create_dir(&cwd).unwrap();
            let mut result = json!({"handshakeVerified":false,"sessionVerified":false,
                "resumeVerified":false,"promptVerified":false,"cleanupConfirmed":false});
            if let Ok(path) = resolve_preset(provider, None) {
                let checked: Result<(), AcpError> = async {
                    result["stage"] = json!("initialize");
                    let mut process =
                        AcpProcess::spawn(provider, &path, &cwd, env!("CARGO_PKG_VERSION")).await?;
                    result["handshakeVerified"] = json!(true);
                    result["loadSession"] = json!(process.session.capabilities.load_session);
                    result["stage"] = json!("sessionNew");
                    let opened = process.session.open(&cwd, &[], None).await;
                    let native = if opened.is_ok() {
                        process.session.session_id().map(str::to_owned)
                    } else {
                        None
                    };
                    let closed = timeout(Duration::from_secs(3), process.shutdown()).await;
                    result["cleanupConfirmed"] = json!(matches!(closed, Ok(Ok(()))));
                    opened?;
                    let native = native.ok_or(AcpError::UnexpectedResponse)?;
                    result["sessionVerified"] = json!(true);
                    if result["cleanupConfirmed"] != true {
                        return Err(AcpError::Failed);
                    }
                    if result["loadSession"] != true {
                        result["stage"] = json!("loadNotAdvertised");
                        return Ok(());
                    }
                    result["stage"] = json!("resumeInitialize");
                    let mut resumed =
                        AcpProcess::spawn(provider, &path, &cwd, env!("CARGO_PKG_VERSION")).await?;
                    result["stage"] = json!("sessionLoad");
                    let loaded = resumed.session.open(&cwd, &[], Some(&native)).await;
                    let same = resumed.session.session_id() == Some(native.as_str());
                    let closed = timeout(Duration::from_secs(3), resumed.shutdown()).await;
                    result["cleanupConfirmed"] = json!(matches!(closed, Ok(Ok(()))));
                    let replay = loaded?;
                    if !same {
                        return Err(AcpError::UnexpectedResponse);
                    }
                    result["resumeVerified"] = json!(true);
                    result["replayUpdates"] = json!(replay.len());
                    result["stage"] = json!("finished");
                    Ok(())
                }
                .await;
                if let Err(error) = checked {
                    result["error"] = json!(match error {
                        AcpError::Remote(code) => format!("remote error {code}"),
                        AcpError::Io(_) => "launch or I/O failure".into(),
                        other => other.to_string(),
                    });
                }
            } else {
                result["stage"] = json!("adapterUnavailable");
            }
            assert!(result["resumeVerified"] != true || result["sessionVerified"] == true);
            println!(
                "MANAGEMENT_ACP_SESSION {}",
                json!({"provider":provider,"result":result})
            );
        }
    }

    #[tokio::test]
    async fn management_mcp_proof_is_generation_bound_and_revoked_on_stop() {
        let mut manager = ManagementAgent::default();
        let (generation, token) = manager.test_capability();
        assert!(!manager.authorize_mcp("stale", &token, true));
        assert!(!manager.authorize_mcp(&generation, &"b".repeat(64), true));
        assert_eq!(manager.status()["mcpConnected"], false);
        assert!(manager.authorize_mcp(&generation, &token, true));
        assert_eq!(manager.status()["mcpConnected"], true);
        assert!(!manager.status().to_string().contains(&token));
        manager.stop(&generation).unwrap();
        assert!(!manager.authorize_mcp(&generation, &token, true));
        assert_eq!(manager.status()["mcpConnected"], false);
    }

    #[tokio::test]
    async fn management_named_runs_route_prompts_tokens_and_stop_independently() {
        fn mock(
            id: &str,
            provider: ManagementProvider,
            token: &str,
        ) -> (Run, mpsc::Receiver<Command>, String) {
            let mut initial = State::new(provider);
            initial.management_session_id = Some(id.into());
            initial.phase = Phase::Ready;
            initial.mcp_token = Some(zeroize::Zeroizing::new(token.to_owned()));
            let gen = initial.generation.clone();
            let (commands, rx) = mpsc::channel(4);
            (
                Run {
                    shared: Arc::new(Mutex::new(initial)),
                    commands,
                    task: tokio::spawn(std::future::pending()),
                    persistence: None,
                },
                rx,
                gen,
            )
        }
        let first = uuid::Uuid::new_v4().to_string();
        let second = uuid::Uuid::new_v4().to_string();
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let (one, mut rx1, gen1) = mock(&first, ManagementProvider::Claude, &a);
        let (two, mut rx2, gen2) = mock(&second, ManagementProvider::Codex, &b);
        let mut owner = ManagementAgent {
            named: BTreeMap::from([(first.clone(), one), (second.clone(), two)]),
            ..Default::default()
        };
        assert_eq!(owner.active_count(), 2);
        assert!(owner.matches_scope(Some(&first), &gen1));
        assert!(!owner.matches_scope(Some(&second), &gen1));
        assert!(!owner.matches_scope(None, &gen1));
        assert!(owner.authorize_mcp(&gen1, &a, true));
        assert!(!owner.authorize_mcp(&gen2, &a, true));
        assert!(owner.authorize_mcp(&gen2, &b, true));
        let turn1 = owner.prompt(&gen1, "one".into()).unwrap()["turnId"]
            .as_str()
            .unwrap()
            .to_owned();
        let turn2 = owner.prompt(&gen2, "two".into()).unwrap()["turnId"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(matches!(rx1.recv().await.unwrap(),Command::Prompt{text,..} if text=="one"));
        assert!(matches!(rx2.recv().await.unwrap(),Command::Prompt{text,..} if text=="two"));
        assert!(owner.cancel(&gen2, &turn1).is_err());
        owner.cancel(&gen1, &turn1).unwrap();
        assert!(matches!(rx1.recv().await.unwrap(), Command::Cancel { .. }));
        assert_eq!(owner.named_status(&second).unwrap()["turnId"], turn2);
        owner.stop(&gen1).unwrap();
        assert!(!owner.authorize_mcp(&gen1, &a, false));
        assert!(owner.authorize_mcp(&gen2, &b, false));
        assert_eq!(owner.named_status(&second).unwrap()["phase"], "queued");
        assert_eq!(
            owner.events(&gen2, 0, 8).unwrap()["items"][0]["event"]["text"],
            "two"
        );
    }

    #[tokio::test]
    async fn management_history_checkpoint_filters_replay_and_raw_tool_payloads() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open(dir.path()).await.unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let mut s = State::new(ManagementProvider::Claude);
        let gen = s.generation.clone();
        store
            .create_management_session(&id, ManagementProvider::Claude, "test", true)
            .await
            .unwrap();
        store
            .begin_management_native_open(&id, &gen, None)
            .await
            .unwrap();
        store
            .bind_management_native_session(&id, &gen, "native", true)
            .await
            .unwrap();
        s.native_bound = true;
        s.push(json!({"kind":"update","replay":true,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"old replay"}}}));
        s.push(json!({"kind":"userPrompt","text":"new prompt"}));
        s.push(json!({"kind":"update","update":{"sessionUpdate":"tool_call","title":"Inspect","rawInput":{"secret":"private"}}}));
        s.push(json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"reply"}}}));
        let shared = Arc::new(Mutex::new(s));
        let persistence = SessionPersistence {
            store: store.clone(),
            id: id.clone(),
            gate: Arc::new(tokio::sync::Mutex::new(())),
        };
        flush_history(&shared, &persistence).await.unwrap();
        flush_history(&shared, &persistence).await.unwrap();
        assert_eq!(state(&shared).saved_cursor, 4);
        let page = store.management_history_page(&id, 0, 64).await.unwrap();
        let items = page["items"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        assert!(!page.to_string().contains("old replay"));
        assert!(!page.to_string().contains("rawInput"));
        assert_eq!(items[2]["event"]["update"]["content"]["text"], "reply");
    }

    #[test]
    fn retained_events_report_gap_and_never_reuse_generation() {
        let mut s = State::new(ManagementProvider::Claude);
        assert_ne!(
            s.generation,
            State::new(ManagementProvider::Claude).generation
        );
        for i in 0..MAX_EVENTS + 10 {
            s.push(json!({"kind":"test","i":i}));
        }
        let page = s.page(0, 2).unwrap();
        assert_eq!(page["historyGap"], true);
        assert_eq!(page["items"][0]["cursor"], 11);
        assert_eq!(page["nextCursor"], 12);
        assert_eq!(page["hasMore"], true);
        assert!(s.page(s.cursor + 1, 1).is_err());
    }

    #[test]
    fn oversized_updates_are_explicitly_omitted() {
        let mut s = State::new(ManagementProvider::Grok);
        s.push(json!({"text":"x".repeat(MAX_EVENT_BYTES+1)}));
        assert_eq!(
            s.page(0, 1).unwrap()["items"][0]["event"]["kind"],
            "omitted"
        );
    }

    #[test]
    fn preset_paths_reject_arbitrary_commands() {
        let root = std::env::current_dir().unwrap();
        assert!(valid_preset_path(
            ManagementProvider::Claude,
            &root.join("claude-agent-acp")
        ));
        assert!(!valid_preset_path(
            ManagementProvider::Claude,
            &root.join("codex-acp")
        ));
        assert!(!valid_preset_path(
            ManagementProvider::Claude,
            Path::new("claude-agent-acp")
        ));
    }

    #[tokio::test]
    async fn ui_admission_is_generation_bound_and_prevents_duplicate_actions() {
        let shared = Arc::new(Mutex::new(State::new(ManagementProvider::Codex)));
        state(&shared).phase = Phase::Ready;
        let generation = state(&shared).generation.clone();
        let (commands, mut rx) = mpsc::channel(2);
        let manager = ManagementAgent {
            run: Some(Run {
                shared: shared.clone(),
                commands,
                task: tokio::spawn(std::future::pending()),
                persistence: None,
            }),
            ..Default::default()
        };
        assert_eq!(
            manager.prompt("stale", "hi".into()),
            Err(ManagerError::Stale)
        );
        let reply = manager.prompt(&generation, "hi".into()).unwrap();
        let turn = reply["turnId"].as_str().unwrap();
        assert_eq!(
            manager.prompt(&generation, "duplicate".into()),
            Err(ManagerError::State)
        );
        assert!(matches!(rx.recv().await.unwrap(), Command::Prompt { .. }));
        manager.cancel(&generation, turn).unwrap();
        manager.cancel(&generation, turn).unwrap();
        assert!(matches!(rx.recv().await.unwrap(), Command::Cancel { .. }));
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn permissions_are_one_time_and_bound_to_exact_turn_and_option() {
        let shared = Arc::new(Mutex::new(State::new(ManagementProvider::Claude)));
        {
            let mut s = state(&shared);
            s.phase = Phase::Running;
            s.turn = Some("turn".into());
            s.pending.push(Permission {
                key: "permission".into(),
                id: json!(7),
                params: json!({"options":[{"optionId":"deny"}]}),
                claimed: false,
            });
        }
        let generation = state(&shared).generation.clone();
        let (commands, mut rx) = mpsc::channel(2);
        let manager = ManagementAgent {
            run: Some(Run {
                shared,
                commands,
                task: tokio::spawn(std::future::pending()),
                persistence: None,
            }),
            ..Default::default()
        };
        assert_eq!(
            manager.permission(&generation, "old", "permission", None),
            Err(ManagerError::Stale)
        );
        assert_eq!(
            manager.permission(&generation, "turn", "permission", Some("allow".into())),
            Err(ManagerError::Input)
        );
        manager
            .permission(&generation, "turn", "permission", Some("deny".into()))
            .unwrap();
        assert_eq!(
            manager.permission(&generation, "turn", "permission", None),
            Err(ManagerError::State)
        );
        assert!(matches!(
            rx.recv().await.unwrap(),
            Command::Permission { .. }
        ));
    }
}
