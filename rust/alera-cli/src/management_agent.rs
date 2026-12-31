//! Host-owned, global ACP conversation. UI connections are observers, not
//! process owners. No Terminal handle or Workspace identity is manufactured.
pub(crate) use about_project::AboutProject;
use crate::management_acp_transport::{AcpError, AcpEvent, AcpProcess, AcpSession, Steering};
use crate::management_actions::{ActionBook, Decision, ManagementAction, Outcome};
use crate::management_native::{find_launch, Launch, NativeProblem, Patience};
use crate::management_permission_review::{self, ToolReviewCache};
use crate::management_tool_access::Caller;
use alera_core::management_acp::{
    self as acp, ManagementConfigOption, ManagementConnection, ManagementProvider,
};
use alera_core::runtime::{ManagementSessionRecord, ManagementStoredEvent, RuntimeStore};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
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

#[cfg(test)]
mod bot_live_probe;
mod about_project;
mod announcing;
pub(crate) mod attachments;
mod background_origin;
pub(crate) mod handoff;
mod joining;
pub(crate) mod keeping;
mod lead_approval;
pub(crate) mod known_options;
mod lifecycle;
mod newer_tools;
mod next_words;
pub(crate) mod own_turns;
mod updates;

const COMMAND_CAPACITY: usize = 16;
const MAX_EVENTS: usize = 2048;
const MAX_HISTORY_BYTES: usize = 4 * 1024 * 1024;
const MAX_EVENT_BYTES: usize = 128 * 1024;
const MAX_PAGE_BYTES: usize = 256 * 1024;
const MAX_PERMISSION_BYTES: usize = 16 * 1024;
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const CANCEL_TIMEOUT: Duration = Duration::from_secs(30);
const ACP_SHUTDOWN_GRACE: Duration = Duration::from_secs(10);
/// For a provider conversation nobody will open again.
const ACP_DISCARD_GRACE: Duration = Duration::from_secs(1);
const HOST_SHUTDOWN_GRACE: Duration = Duration::from_secs(15);
/// One of them is for the group lead, which stays online.
const MAX_RUNNING_SESSIONS: usize = 5;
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

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Permission {
    key: String,
    id: Value,
    params: Value,
    review: Value,
    claimed: bool,
    since: chrono::DateTime<chrono::Utc>,
}

struct State {
    generation: String,
    management_session_id: Option<String>,
    on_change: Option<Arc<dyn Fn(String) + Send + Sync>>,
    announced: announcing::Announced,
    saved_cursor: u64,
    history_error: bool,
    native_bound: bool,
    provider: ManagementProvider,
    connection: Option<ManagementConnection>,
    /// How an ACP Agent takes a message while it works.
    steering: Steering,
    phase: Phase,
    native_session_id: Option<String>,
    config_options: Vec<ManagementConfigOption>,
    signed_out: bool,
    config_change_pending: bool,
    config_change_error: Option<std::borrow::Cow<'static, str>>,
    load_session: bool,
    mcp_token: Option<zeroize::Zeroizing<String>>,
    mcp_discovered: bool,
    tools: newer_tools::ToolsOfAgent,
    turn: Option<String>,
    /// The message of the group chat that began this turn.
    answers: Option<String>,
    /// This turn is a command, so nothing may join it.
    alone: bool,
    /// The last message it read, whoever wrote it.
    reads: Option<Value>,
    /// The message that began this turn, whatever it read since.
    began: Option<Value>,
    /// What it said since the last tool, and the tool it uses.
    words: String,
    tool: Option<String>,
    /// Whose work comes back when a turn of the program itself begins.
    background: background_origin::BackgroundOrigin,
    /// The program says when it reads a message, before it works on it.
    echoes: bool,
    /// The turn that begins was stopped while it waited.
    stop_now: bool,
    waiting: VecDeque<joining::Waiting>,
    held: VecDeque<joining::HeldPrompt>,
    turn_started: Option<tokio::time::Instant>,
    /// Until when the Agent may still say what the user could write next.
    suggests_until: Option<tokio::time::Instant>,
    error: Option<String>,
    native_problem: Option<NativeProblem>,
    stage: &'static str,
    remote_error_code: Option<i64>,
    shutdown_outcome: Option<&'static str>,
    discarded: bool,
    pending: Vec<Permission>,
    tool_reviews: ToolReviewCache,
    actions: ActionBook,
    reported: updates::Reported,
    images: bool,
    events: VecDeque<RetainedEvent>,
    event_bytes: usize,
    cursor: u64,
    /// The last event the next Host would know. Only those are saved, so an
    /// event cannot get another number after the Host was replaced.
    kept_cursor: Option<u64>,
    last_activity: tokio::time::Instant,
    /// Stays open while nobody writes to it.
    kept: bool,
    started_at: std::time::SystemTime,
    clock: keeping::Clock,
}

impl State {
    fn new(provider: ManagementProvider) -> Self {
        Self {
            generation: uuid::Uuid::new_v4().to_string(),
            management_session_id: None,
            on_change: None,
            announced: Default::default(),
            saved_cursor: 0,
            history_error: false,
            native_bound: false,
            provider,
            connection: None,
            steering: Steering::default(),
            phase: Phase::Starting,
            native_session_id: None,
            config_options: Vec::new(),
            signed_out: false,
            config_change_pending: false,
            config_change_error: None,
            load_session: false,
            mcp_token: None,
            mcp_discovered: false,
            tools: Default::default(),
            turn: None,
            answers: None,
            alone: false,
            reads: None,
            began: None,
            words: String::new(),
            tool: None,
            background: Default::default(),
            echoes: false,
            stop_now: false,
            waiting: VecDeque::new(),
            held: VecDeque::new(),
            suggests_until: None,
            turn_started: None,
            error: None,
            native_problem: None,
            stage: "adapterInitialize",
            remote_error_code: None,
            shutdown_outcome: None,
            discarded: false,
            pending: Vec::new(),
            tool_reviews: ToolReviewCache::default(),
            actions: ActionBook::default(),
            reported: updates::Reported::default(),
            images: false,
            events: VecDeque::new(),
            event_bytes: 0,
            cursor: 0,
            kept_cursor: None,
            last_activity: tokio::time::Instant::now(),
            kept: false,
            started_at: std::time::SystemTime::now(),
            clock: keeping::Clock::default(),
        }
    }

    fn push(&mut self, mut value: Value) {
        self.mark_unsure(&mut value);
        let mut bytes = serde_json::to_vec(&value).map_or(usize::MAX, |v| v.len());
        if bytes > MAX_EVENT_BYTES {
            value = json!({"kind":"omitted","reason":"eventTooLarge","originalBytes":bytes});
            bytes = serde_json::to_vec(&value).map_or(0, |v| v.len());
        }
        self.follow_words(&value);
        self.last_activity = tokio::time::Instant::now();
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
        let mut status = json!({
            "generation": self.generation, "provider": self.provider,
            "connection": self.connection,
            "managementSessionId": self.management_session_id,
            "historySavedThroughCursor": self.saved_cursor,
            "historyError": self.history_error,
            "phase": self.phase.wire(), "sessionId": self.native_session_id,
            "configOptions": self.config_options,
            "signedOut": self.signed_out,
            "takesMore": self.takes_more(), "takesProject": true, "unread": self.unread(),
            "configChangePending": self.config_change_pending,
            "configChangeError": self.config_change_error,
            "loadSession": self.load_session, "turnId": self.turn,
            "turnElapsedMs": self.turn_elapsed_ms(),
            "error": self.error, "nativeProblem": self.native_problem.map(NativeProblem::details), "failureStage": if self.phase == Phase::Failed { Some(self.stage) } else { None },
            "remoteErrorCode": self.remote_error_code, "shutdownOutcome": self.shutdown_outcome, "latestCursor": self.cursor,
            "firstCursor": self.events.front().map_or(self.cursor+1, |e| e.cursor),
            "permissions": self.pending.iter().map(|p| json!({
                "key": p.key, "params": p.params, "review": p.review, "submitted": p.claimed
            })).collect::<Vec<_>>(),
            "actions": self.actions.all(),
            "mcpEnabled": self.mcp_token.is_some(),
            "mcpConnected": self.phase.active() && self.phase != Phase::Stopping && self.mcp_discovered,
        });
        self.report(&mut status);
        status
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

    /// Milliseconds the current turn has run. A duration, so clients on other
    /// machines need no clock agreement.
    fn turn_elapsed_ms(&self) -> Option<u64> {
        self.turn.as_ref()?;
        let started = self.turn_started?;
        Some(started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64)
    }

    fn finish_turn(&mut self) {
        if self.phase == Phase::Cancelling || self.phase == Phase::Stopping {
            self.actions.invalidate_pending();
        }
        if self.phase != Phase::Stopping {
            self.phase = Phase::Ready;
        }
        self.turn = None;
        self.stop_now = false;
        self.background.turn_ended();
        self.pending.clear();
        self.tool_reviews.clear();
    }

    fn queued_permission_choice(
        &self,
        turn: &str,
        key: &str,
        id: &Value,
        option: Option<&str>,
    ) -> Option<Option<String>> {
        if self.turn.as_deref() != Some(turn) {
            return None;
        }
        let pending = self
            .pending
            .iter()
            .find(|p| p.key == key && &p.id == id && p.claimed)?;
        Some(
            option
                .filter(|id| {
                    self.phase == Phase::Running
                        && management_permission_review::permits(&pending.review, id)
                })
                .map(str::to_owned),
        )
    }

    fn observe_tool_review(&mut self, update: &Value) {
        if self.phase != Phase::Running
            || self.turn.is_none()
            || self.tool_reviews.observe(update).is_none()
        {
            return;
        }
        for pending in &mut self.pending {
            if pending.review["reason"] == "ready"
                && self.tool_reviews.review(&pending.params) != pending.review
            {
                pending.review["reason"] = json!("toolEvidenceChanged");
                pending.review["selectableOptionIds"] = json!([]);
            }
        }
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
    Stop,
    SetConfigOption {
        config_id: String,
        value: String,
    },
    Prompt {
        turn: String,
        text: String,
        attached: Vec<attachments::Attachment>,
    },
    /// A message for an Agent that is still working.
    Join {
        text: String,
        attached: Vec<attachments::Attachment>,
    },
    Cancel {
        turn: String,
    },
    /// The conversation became another kind and gets the tools of it.
    ExchangeTools,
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
    choices: Option<PathBuf>,
    folder: PathBuf,
}

struct RunStartOptions {
    provider: ManagementProvider,
    executable: Option<PathBuf>,
    cwd: PathBuf,
    resume: Option<(String, ManagementConnection)>,
    enable_mcp: bool,
    persistence: Option<SessionPersistence>,
    on_session_changed: Option<Arc<dyn Fn(String) + Send + Sync>>,
    tool_caller: Caller,
}

struct RunProcessOptions {
    provider: ManagementProvider,
    executable: Option<PathBuf>,
    cwd: PathBuf,
    resume: Option<(String, ManagementConnection)>,
    persistence: Option<SessionPersistence>,
}

impl Run {
    fn request_stop(&self) {
        let mut s = state(&self.shared);
        if !s.phase.active() || s.phase == Phase::Stopping {
            return;
        }
        let setup = s.phase == Phase::Starting;
        s.phase = Phase::Stopping;
        revoke_run_admission(&mut s);
        s.shutdown_outcome = Some("pending");
        // During uncertain session setup no live command consumer exists.
        // Abort that generation, preserving the durable creation fence.
        if setup || self.commands.try_send(Command::Stop).is_err() {
            s.shutdown_outcome = Some(if setup {
                "forcedDuringSetup"
            } else {
                "forcedQueueUnavailable"
            });
            self.task.abort();
        }
    }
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
        let path = dunce::canonicalize(path).ok()?;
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
    /// The conversation that stays open while nobody writes to it.
    kept: Option<String>,
    on_session_changed: Option<Arc<dyn Fn(String) + Send + Sync>>,
    /// What each conversation is, which decides about its tools.
    callers: Mutex<HashMap<String, Caller>>,
}

impl ManagementAgent {
    pub(crate) fn set_on_session_changed(
        &mut self,
        listener: impl Fn(String) + Send + Sync + 'static,
    ) {
        self.on_session_changed = Some(Arc::new(listener));
    }

    pub(crate) fn session_id_of(&self, generation: &str) -> Option<String> {
        self.named
            .iter()
            .find(|(_, run)| state(&run.shared).generation == generation)
            .map(|(id, _)| id.clone())
    }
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
                let launch = find_launch(provider, path_override, None, Patience::Start)
                    .launch
                    .ok_or(AcpError::InvalidLaunch)?;
                let stamp =
                    AdapterFileStamp::read(&launch.executable).ok_or(AcpError::InvalidLaunch)?;
                Ok::<_, AcpError>((launch, stamp))
            })
            .await;
            let (path, mut outcome) = match resolved {
                Ok(Ok((launch, stamp))) => {
                    let outcome = crate::management_acp_transport::probe_initialized_adapter(
                        provider, &launch, &cwd,
                    )
                    .await;
                    let after = tokio::task::spawn_blocking(move || AdapterFileStamp::read(&launch.executable))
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
        let proposal = s
            .actions
            .propose(&turn, action)
            .map_err(|_| ManagerError::State)?;
        s.notify_changed();
        Ok(proposal)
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
        self.decide_action_with_source(generation, turn, id, approved, "userReview")
    }

    pub(crate) fn mcp_session_owner(&self, generation: &str) -> Result<Option<String>, ManagerError> {
        let run = self.exact(generation)?;
        let s = state(&run.shared);
        if !matches!(s.phase, Phase::Running | Phase::Queued) || s.mcp_token.is_none() {
            return Err(ManagerError::State);
        }
        Ok(s.management_session_id.clone())
    }

    /// The saved chat of a program, in whatever phase it is.
    pub(crate) fn chat_of_program(&self, generation: &str) -> Result<Option<String>, ManagerError> {
        let run = self.exact(generation)?;
        let chat = state(&run.shared).management_session_id.clone();
        Ok(chat)
    }

    pub(crate) fn decide_action_with_source(
        &self, generation: &str, turn: &str, id: &str, approved: bool,
        authorization_source: &'static str,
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
            .decide_with_source(id, turn, approved, authorization_source)
            .map_err(|_| ManagerError::Stale)?;
        if let Decision::Declined(receipt) = &decision {
            s.push(json!({"kind":"managementActionResult","actionId":id,"status":"declined","receipt":receipt}));
        }
        s.notify_changed();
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
        s.notify_changed();
        Ok(result)
    }
    #[cfg(test)]
    pub(crate) fn test_end_turn(&self, generation: &str) {
        let run = self.exact(generation).unwrap();
        let mut s = state(&run.shared);
        s.phase = Phase::Ready;
        s.turn = None;
    }
    #[cfg(test)]
    pub(crate) fn test_events(&self, generation: &str) -> Vec<Value> {
        let run = self.exact(generation).unwrap();
        let s = state(&run.shared);
        s.events.iter().map(|item| item.value.clone()).collect()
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
        let (commands, mut sent) = mpsc::channel(8);
        let run = Run {
            shared,
            commands,
            // Takes every command like an Agent that never answers.
            task: tokio::spawn(async move {
                while sent.recv().await.is_some() {}
                std::future::pending::<()>().await
            }),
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
        if self.named_is_active(&record.id) {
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
        self.make_room()?;
        let choices = lifecycle::choice_file(&cwd, &record.id);
        let folder = cwd.clone();
        let run = Self::spawn_run(
            RunStartOptions {
                provider: record.provider,
                executable,
                cwd,
                resume: record
                    .native_session_id
                    .clone()
                    .map(|id| (id, record.connection)),
                enable_mcp: record.mcp_enabled,
                persistence: Some(SessionPersistence {
                    store,
                    id: record.id.clone(),
                    gate: Arc::new(tokio::sync::Mutex::new(())),
                    choices,
                    folder,
                }),
                on_session_changed: self.on_session_changed.clone(),
                tool_caller: self.tool_caller(&record.id),
            },
            on_finished,
        )?;
        state(&run.shared).kept = self.kept.as_ref() == Some(&record.id);
        lifecycle::reclaim_when_idle(&run.shared, &run.commands);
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
            RunStartOptions {
                provider,
                executable,
                cwd,
                resume: resume.map(|id| (id, ManagementConnection::Acp)),
                enable_mcp,
                persistence: None,
                on_session_changed: None,
                tool_caller: Caller::default(),
            },
            on_finished,
        )?);
        Ok(self.status())
    }

    fn spawn_run(
        options: RunStartOptions,
        on_finished: impl FnOnce() + Send + 'static,
    ) -> Result<Run, ManagerError> {
        if options.executable
            .as_ref()
            .is_some_and(|p| !valid_preset_path(options.provider, p))
            || options.resume
                .as_ref()
                .is_some_and(|(s, _)| s.is_empty() || s.len() > 1024 || s.chars().any(char::is_control))
            || !options.cwd.is_absolute()
        {
            return Err(ManagerError::Input);
        }
        let mut initial = State::new(options.provider);
        initial.management_session_id = options.persistence.as_ref().map(|p| p.id.clone());
        initial.on_change = options.on_session_changed;
        initial.tools.caller = options.tool_caller;
        if options.enable_mcp {
            initial.tools.has = Some(newer_tools::current(options.tool_caller).to_owned());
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
        let process_options = RunProcessOptions {
            provider: options.provider,
            executable: options.executable,
            cwd: options.cwd,
            resume: options.resume,
            persistence: options.persistence.clone(),
        };
        let task = tokio::spawn(run_process(
            shared.clone(),
            process_options,
            receiver,
            guard,
        ));
        Ok(Run {
            shared,
            commands,
            task,
            persistence: options.persistence,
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
        if mark_discovered && !s.mcp_discovered {
            s.mcp_discovered = true;
            s.notify_changed();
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

    pub fn set_config_option(
        &self,
        generation: &str,
        config_id: &str,
        value: &str,
    ) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        if s.phase != Phase::Ready || s.config_change_pending || !s.pending.is_empty() {
            return Err(ManagerError::State);
        }
        if !acp::management_config_allows(&s.config_options, config_id, value) {
            return Err(ManagerError::Input);
        }
        run.commands
            .try_send(Command::SetConfigOption {
                config_id: config_id.to_owned(),
                value: value.to_owned(),
            })
            .map_err(|_| ManagerError::Queue)?;
        s.config_change_pending = true;
        s.config_change_error = None;
        Ok(json!({"accepted":true}))
    }

    pub fn prompt(&self, generation: &str, text: String) -> Result<Value, ManagerError> {
        self.prompt_with(generation, text, Vec::new(), None)
    }

    pub(crate) fn prompt_with(
        &self,
        generation: &str,
        text: String,
        attached: Vec<attachments::Attachment>,
        origin: Option<&'static str>,
    ) -> Result<Value, ManagerError> {
        self.prompt_from(generation, text, attached, origin, None, None)
    }

    fn prompt_from(
        &self,
        generation: &str,
        text: String,
        attached: Vec<attachments::Attachment>,
        origin: Option<&'static str>,
        room_message: Option<&str>,
        project: Option<AboutProject>,
    ) -> Result<Value, ManagerError> {
        if text.trim().is_empty() && attached.is_empty() || text.len() > acp::MAX_PROMPT_BYTES {
            return Err(ManagerError::Input);
        }
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        let wire_text = about_project::words(&text, project.as_ref());
        let busy = matches!(s.phase, Phase::Queued | Phase::Running | Phase::Cancelling)
            || (s.phase == Phase::Ready && (s.config_change_pending || !s.held.is_empty()));
        if busy {
            if s.held.len() >= joining::MAX_HELD {
                return Err(ManagerError::Queue);
            }
            let turn = uuid::Uuid::new_v4().to_string();
            let reason = s
                .takes_none()
                .unwrap_or("Waits until the current turn finishes.");
            s.held.push_back(joining::HeldPrompt::new(
                turn.clone(),
                text,
                wire_text,
                origin,
                room_message,
                attached,
                project.as_ref(),
            ));
            return Ok(json!({
                "accepted": true,
                "queued": true,
                "turnId": turn,
                "waitingId": turn,
                "reason": reason,
            }));
        }
        if s.phase != Phase::Ready || s.config_change_pending {
            return Err(ManagerError::State);
        }
        let turn = uuid::Uuid::new_v4().to_string();
        run.commands
            .try_send(Command::Prompt {
                turn: turn.clone(),
                text: wire_text,
                attached: attached.clone(),
            })
            .map_err(|_| ManagerError::Queue)?;
        s.turn = Some(turn.clone());
        s.turn_started = Some(tokio::time::Instant::now());
        s.tool_reviews.clear();
        s.end_reply(false, false);
        s.prompted();
        s.phase = Phase::Queued;
        s.actions.invalidate_pending();
        let mut message = json!({"kind":"userPrompt","turnId":turn,"text":text});
        if !attached.is_empty() {
            message["attachments"] = attachments::listed(&attached);
        }
        if let Some(project) = &project {
            message["project"] = project.event();
        }
        // Older apps show the text and ignore who sent it.
        if let Some(origin) = origin {
            message["origin"] = json!(origin);
        }
        s.answers = room_message.map(str::to_owned);
        s.alone = false;
        if let Some(id) = room_message {
            message["message"] = json!(id);
        }
        s.push(message);
        Ok(json!({"accepted":true,"turnId":turn}))
    }

    pub fn cancel(&self, generation: &str, turn: &str) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        if s.turn.as_deref() != Some(turn) {
            let Some(at) = s.waiting.iter().position(|waiting| waiting.turn == turn) else {
                return Err(ManagerError::Stale);
            };
            if !s.waiting[at].cancelled {
                run.commands
                    .try_send(Command::Cancel {
                        turn: turn.to_owned(),
                    })
                    .map_err(|_| ManagerError::Queue)?;
                s.waiting[at].cancelled = true;
            }
            return Ok(json!({"accepted":true}));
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
        if option
            .as_deref()
            .is_some_and(|id| !management_permission_review::permits(&pending.review, id))
        {
            return Err(ManagerError::Input);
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
        run.request_stop();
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
            run.request_stop();
        }
        let deadline = tokio::time::Instant::now() + HOST_SHUTDOWN_GRACE;
        for mut run in runs {
            if !run.task.is_finished()
                && tokio::time::timeout_at(deadline, &mut run.task)
                    .await
                    .is_err()
            {
                {
                    let mut s = state(&run.shared);
                    if s.shutdown_outcome == Some("pending") {
                        s.shutdown_outcome = Some("forcedHostDeadline");
                    }
                }
                run.task.abort();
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
    path: &std::ffi::OsStr,
) -> Result<PathBuf, AcpError> {
    if let Some(p) = explicit {
        return if valid_preset_path(provider, &p) && p.is_file() {
            Ok(p)
        } else {
            Err(AcpError::InvalidLaunch)
        };
    }
    find_installed_program(provider.launch_preset().executable, path)
        .ok_or(AcpError::InvalidLaunch)
}

pub(crate) fn find_installed_program(name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    installed_programs(name, path).into_iter().next()
}

/// Every one on PATH, in its order. One folder counts once.
pub(crate) fn installed_programs(name: &str, path: &std::ffi::OsStr) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for dir in std::env::split_paths(path).filter(|p| p.is_absolute()) {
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
                if !found.contains(&file) {
                    found.push(file);
                }
                break;
            }
        }
    }
    found
}

/// Informational discovery only. A terminal CLI is never a fallback ACP
/// executable, and no installation or authentication is triggered here.
pub(crate) fn adapter_discovery_details(
    provider: ManagementProvider,
    configured: bool,
    available: bool,
    path: &std::ffi::OsStr,
) -> Value {
    let cli = match provider {
        ManagementProvider::Claude => Some(("claude", "@agentclientprotocol/claude-agent-acp")),
        ManagementProvider::Codex => Some(("codex", "@agentclientprotocol/codex-acp")),
        ManagementProvider::Pi => Some(("pi", "@openma/pi-acp")),
        ManagementProvider::Vibe => Some(("vibe", "mistral-vibe")),
        _ => None,
    };
    let cli_available = cli.map(|(name, _)| find_installed_program(name, path).is_some());
    discovery_details(
        configured,
        available,
        cli_available,
        cli.map(|(_, package)| package),
    )
}

fn discovery_details(
    configured: bool,
    available: bool,
    cli_available: Option<bool>,
    package: Option<&str>,
) -> Value {
    let status = if available {
        "available"
    } else if configured {
        "configuredPathUnavailable"
    } else if cli_available == Some(true) {
        "cliOnly"
    } else {
        "adapterMissing"
    };
    json!({"status":status,"cliAvailable":cli_available,"adapterPackage":package})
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
                if s.shutdown_outcome == Some("pending") {
                    s.shutdown_outcome = Some("unconfirmed");
                }
            }
            revoke_run_admission(&mut s);
            s.announce();
        }
        if let Some(notify) = self.notify.take() {
            notify();
        }
    }
}

async fn run_process(
    shared: Shared,
    options: RunProcessOptions,
    receiver: mpsc::Receiver<Command>,
    _guard: FinishGuard,
) {
    let RunProcessOptions {
        provider,
        executable,
        cwd,
        resume,
        persistence,
    } = options;
    state(&shared).announce();
    let result = async {
        // Do not block the server actor on directory ACLs / executable discovery.
        let path = cwd.clone();
        let (resume, kept) = resume.unzip();
        // The folder an editor assistant reads. Decided when it was created.
        let reads = match &persistence {
            Some(p) => reading_folder(&p.store, &p.id).await?,
            None => None,
        };
        let limited = reads.is_some();
        let (launch, problem): (Launch, _) = tokio::task::spawn_blocking(move || {
            alera_core::runtime::prepare_private_runtime_directory(&path)?;
            let found = if limited {
                // Never an adapter: nothing could hold it to reading.
                crate::management_native::Found {
                    launch: crate::management_native::read_only_program(provider).map(
                        |executable| Launch {
                            connection: ManagementConnection::Native,
                            executable,
                        },
                    ),
                    problem: None,
                }
            } else {
                find_launch(provider, executable, kept, Patience::Start)
            };
            let why = found.problem.map_or(AcpError::InvalidLaunch, AcpError::NoProgram);
            // Also with an adapter: why this chat does not use the program.
            found.launch.map(|launch| (launch, found.problem)).ok_or(why)
        })
        .await
        .map_err(|_| AcpError::Failed)??;
        state(&shared).native_problem = problem;
        state(&shared).connection = Some(launch.connection);
        let mut process =
            AcpProcess::launch(provider, &launch, &cwd, env!("CARGO_PKG_VERSION"), false,
                keeping::kept(&cwd, persistence.as_ref())).await?;
        state(&shared).steering = process.session.steering();
        if let Some(folder) = reads {
            process.session.limit_to_reading(vec![folder]);
        }
        let result = async {
            let generation = state(&shared).generation.clone();
            let servers = management_mcp_servers(&shared, &cwd, provider)?;
            // Every conversation shows what the user may write next. A Bot
            // says it in its answer, which takes no request of its own.
            let answers_with_it = crate::management_bot_instructions::ask_for_next(&cwd);
            state(&shared).reported.reply.on = answers_with_it;
            if persistence.is_some() && !answers_with_it {
                process.session.want_suggestions().await?;
            }
            state(&shared).stage = if resume.is_some() {
                "sessionLoad"
            } else {
                "sessionNew"
            };
            if let Some(p) = &persistence {
                if resume.is_some() && !process.session.capabilities.load_session {
                    return Err(acp::ProtocolError::LoadUnsupported.into());
                }
                state(&shared).stage = "historyBind";
                p.store
                    .begin_management_open_through(
                        &p.id,
                        &generation,
                        resume.as_deref(),
                        launch.connection,
                    )
                    .await
                    .map_err(|_| AcpError::Storage)?;
            }
            state(&shared).stage = if resume.is_some() {
                "sessionLoad"
            } else {
                "sessionNew"
            };
            let mut replay = process
                .session
                .open(&cwd, &servers, resume.as_deref())
                .await?;
            if let Some(p) = &persistence {
                state(&shared).stage = "historyBind";
                bind_opened_management_session(p, &generation, &process.session, &replay).await?;
            }
            if resume.is_none() && !limited && provider.preferred_management_mode().is_some() {
                if state(&shared).phase == Phase::Stopping {
                    return Err(AcpError::Failed);
                }
                state(&shared).stage = "sessionConfig";
                let (confirmed, updates) = process.session.apply_preferred_management_mode().await?;
                replay.extend(updates);
                if !confirmed {
                    state(&shared).config_change_error = Some(std::borrow::Cow::Borrowed(match provider {
                        ManagementProvider::Devin => "Devin Smart mode is unavailable or not confirmed by the Agent.",
                        ManagementProvider::Antigravity => "Antigravity Auto mode is unavailable or not confirmed by the Agent.",
                        ManagementProvider::Vibe => "Mistral Vibe Ask mode is unavailable or not confirmed by the Agent.",
                        _ => "Preferred mode is unavailable or not confirmed by the Agent.",
                    }));
                }
            }
            if let Some(p) = &persistence {
                state(&shared).stage = "sessionConfig";
                replay.extend(lifecycle::restore_choices(&mut process.session, p).await?);
            }
            {
                let mut s = state(&shared);
                if s.phase == Phase::Stopping {
                    return Err(AcpError::Failed);
                }
                s.last_activity = tokio::time::Instant::now();
                s.native_session_id = process.session.session_id().map(str::to_owned);
                s.config_options = process.session.config_options().to_vec();
                s.signed_out = process.session.signed_out();
                if let Some(p) = persistence.as_ref().filter(|_| !s.signed_out) {
                    known_options::remember(p, provider, s.config_options.clone(), true);
                }
                s.native_bound = persistence.is_some();
                s.load_session = process.session.capabilities.load_session;
                for update in replay {
                    if acp::is_management_config_update(&update) {
                        continue;
                    }
                    if let Some(event) = s.digest(update, true) {
                        s.push(event);
                    }
                }
                s.end_reply(true, false);
                s.take_guess();
                s.images = process.session.capabilities.images;
                s.stage = "conversation";
                s.phase = Phase::Ready;
                s.notify_changed();
            }
            drive(
                &shared,
                &mut process.session,
                receiver,
                persistence.as_ref(),
            )
            .await
        }
        .await;
        finish_process(&shared, process, &result).await;
        result
    }
    .await;
    settle_run(&shared, &result, persistence.as_ref()).await;
}

async fn finish_process(
    shared: &Shared,
    mut process: AcpProcess,
    result: &Result<(), AcpError>,
) {
        // Explicit Stop remains stopping until cleanup completes. An
        // unexpected failure closes admission immediately as before.
        if state(shared).phase != Phase::Stopping {
            close_run_admission(shared, result);
        }
        let _ = timeout(Duration::from_secs(2), process.session.prepare_shutdown()).await;
        let grace = if state(shared).discarded {
            ACP_DISCARD_GRACE
        } else {
            ACP_SHUTDOWN_GRACE
        };
        let outcome = process.shutdown_gracefully(grace).await;
        {
            let mut s = state(shared);
            s.shutdown_outcome = Some(outcome.map_or("unconfirmed", |outcome| outcome.wire()));
        }
}

async fn settle_run(
    shared: &Shared,
    result: &Result<(), AcpError>,
    persistence: Option<&SessionPersistence>,
) {
    close_run_admission(shared, result);
    state(shared).kept_cursor = None;
    if let Some(p) = persistence {
        let _ = flush_history(shared, p).await;
        updates::save_details(shared, p).await;
        // The status says how the program ended and what was saved.
        state(shared).announce();
    }
}

fn revoke_run_admission(s: &mut State) {
    if s.config_change_pending {
        s.config_change_error = Some("Configuration change outcome is unknown.".into());
    }
    s.config_change_pending = false;
    s.config_options.clear();
    s.signed_out = false;
    s.end_reply(false, true);
    if let Some(turn) = s.turn.take() {
        s.push(json!({"kind":"turnInterrupted","turnId":turn,"outcome":"unknown"}));
    }
    s.pending.clear();
    s.tool_reviews.clear();
    s.actions.invalidate_pending();
    s.mcp_token = None;
    s.mcp_discovered = false;
}

fn close_run_admission(shared: &Shared, result: &Result<(), AcpError>) {
    let mut s = state(shared);
    let previous_phase = s.phase;
    revoke_run_admission(&mut s);
    if s.phase == Phase::Stopping {
        s.phase = Phase::Stopped;
    } else if s.phase.active() {
        if let Err(error) = result {
            if let AcpError::NoProgram(problem) = &error {
                s.native_problem = Some(*problem);
            }
            s.error = Some(error.to_string());
            s.remote_error_code = match error {
                AcpError::Remote(code) => Some(*code),
                _ => None,
            };
            s.phase = Phase::Failed;
        } else {
            s.phase = Phase::Stopped;
        }
    }
    if s.phase != previous_phase {
        s.notify_changed();
    }
}

/// The worktree of an editor assistant, none for every other conversation.
/// A conversation whose worktree is gone does not start.
async fn reading_folder(store: &RuntimeStore, id: &str) -> Result<Option<String>, AcpError> {
    let record = store
        .management_session(id)
        .await
        .map_err(|_| AcpError::Storage)?;
    let Some(workspace) = record.and_then(|record| record.editor_workspace_id) else {
        return Ok(None);
    };
    let workspace = store
        .find_workspace(&workspace)
        .await
        .map_err(|_| AcpError::Storage)?
        .ok_or(AcpError::InvalidLaunch)?;
    Ok(Some(workspace.path))
}

fn management_mcp_servers(
    shared: &Shared,
    cwd: &Path,
    provider: ManagementProvider,
) -> Result<Vec<acp::StdioMcpServer>, AcpError> {
    let s = state(shared);
    let Some(token) = s.mcp_token.as_ref() else {
        return Ok(Vec::new());
    };
    let runtime = crate::management_bot_instructions::runtime_of(cwd)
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
            acp::McpEnvironment {
                name: crate::management_mcp::COMPAT_ENV.into(),
                value: if matches!(
                    provider,
                    ManagementProvider::Antigravity | ManagementProvider::Devin
                ) {
                    "1"
                } else {
                    "0"
                }
                .into(),
            },
            // Without a difference an Agent keeps the server it already runs.
            acp::McpEnvironment {
                name: crate::management_mcp::TOOLS_ENV.into(),
                value: newer_tools::current(s.tools.caller).into(),
            },
            acp::McpEnvironment {
                name: crate::management_mcp_guide::CALLER_ENV.into(),
                value: s.tools.caller.wire().into(),
            },
            acp::McpEnvironment {
                name: crate::management_mcp_guide::LOADS_FIRST_ENV.into(),
                value: if provider == ManagementProvider::Claude {
                    "1"
                } else {
                    "0"
                }
                .into(),
            },
        ],
    }])
}

/// Persist the conversation and tool summaries. What a tool received and
/// produced is stored apart (`updates`), and nothing keeps pending permission payloads. Native replay is
/// tagged and excluded from the historical log to avoid duplicate turns.
pub(crate) fn history_event(value: &Value) -> Option<Value> {
    match value["kind"].as_str()? {
        "userPrompt"
        | own_turns::RESUMED
        | own_turns::CERTAIN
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
                "agent_message_chunk" | "agent_thought_chunk"
                    if update["content"]["type"] == "text" => Some(
                    json!({"kind":"update","update":{"sessionUpdate":update["sessionUpdate"],"content":{"type":"text","text":update["content"]["text"].as_str()?}}}),
                ),
                "tool_call" | "tool_call_update" => Some(json!({"kind":"update","update":
                    alera_core::management_tool_summary::project_tool_update(update)
                })),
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
        let known = s.kept_cursor.unwrap_or(s.cursor);
        if !s.native_bound || s.saved_cursor >= known {
            return Ok(false);
        }
        let limit = (known - s.saved_cursor).min(64) as usize;
        let page = s.page(s.saved_cursor, limit).map_err(|_| AcpError::Storage)?;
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
    if !events.is_empty() {
        s.announce_saved();
    }
    Ok(s.saved_cursor < s.kept_cursor.unwrap_or(s.cursor))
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

/// The transport verifies every setup update belongs to the opened native
/// session. Bind the durable generation before accepting its first valid title.
async fn bind_opened_management_session<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    p: &SessionPersistence,
    generation: &str,
    session: &AcpSession<R, W>,
    updates: &[Value],
) -> Result<(), AcpError> {
    let native = session.session_id().ok_or(AcpError::UnexpectedResponse)?;
    p.store
        .bind_management_native_session(
            &p.id,
            generation,
            native,
            session.capabilities.load_session,
        )
        .await
        .map_err(|_| AcpError::Storage)?;
    apply_reported_management_title(p, generation, updates).await;
    Ok(())
}

/// Metadata can arrive before session/new or session/load responds, or later
/// as a live notification. Both paths use the same bounded write, and only an
/// untouched default title for the exact generation can be replaced in SQLite.
async fn apply_reported_management_title(
    p: &SessionPersistence,
    generation: &str,
    updates: &[Value],
) -> bool {
    let candidate = updates
        .iter()
        .filter_map(|update| {
            if update["sessionUpdate"] == "session_info_update" {
                update["title"].as_str().map(str::trim)
            } else {
                None
            }
        })
        .find(|title| {
            !title.is_empty()
                && *title != "New session"
                && title.len() <= 256
                && !title.chars().any(char::is_control)
        });
    let Some(title) = candidate else {
        return false;
    };
    // Never delay setup for multiple invalid or repeated metadata updates.
    // Failure to save optional metadata must not fail a valid conversation.
    let applied = timeout(
        Duration::from_secs(2),
        p.store
            .apply_management_agent_title(&p.id, generation, title),
    )
    .await;
    matches!(applied, Ok(Ok(true)))
}

async fn send_prompt_now<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    shared: &Shared,
    session: &mut AcpSession<R, W>,
    persistence: Option<&SessionPersistence>,
    turn: &str,
    text: &str,
    attached: &[attachments::Attachment],
) -> Result<(), AcpError> {
    let postponed = state(shared).is_postponed(turn);
    if state(shared).turn.as_deref() != Some(turn) && !postponed {
        return Ok(());
    }
    // Small local files, read once per message.
    let introduced = persistence.and_then(|p| handoff::introduce(&p.folder, &p.id, text));
    let sent = introduced.as_deref().unwrap_or(text);
    let extra = attachments::blocks(attached, session.capabilities.images).await;
    let written = if postponed {
        timeout(WRITE_TIMEOUT, session.join_prompt(sent, extra)).await
    } else {
        timeout(WRITE_TIMEOUT, session.start_prompt_with(sent, extra)).await
    };
    written.map_err(|_| AcpError::Timeout)??;
    if let (Some(p), true) = (persistence, introduced.is_some()) {
        handoff::introduced(&p.folder, &p.id);
    }
    let mut s = state(shared);
    if s.phase == Phase::Queued {
        s.phase = Phase::Running;
    }
    Ok(())
}

async fn dispatch_next_held<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    shared: &Shared,
    session: &mut AcpSession<R, W>,
    persistence: Option<&SessionPersistence>,
) -> Result<(), AcpError> {
    let next = state(shared).take_next_held();
    if let Some(next) = next {
        send_prompt_now(
            shared,
            session,
            persistence,
            &next.turn,
            &next.wire_text,
            &next.attached,
        )
        .await?;
    }
    Ok(())
}

async fn drive<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    shared: &Shared,
    session: &mut AcpSession<R, W>,
    mut commands: mpsc::Receiver<Command>,
    persistence: Option<&SessionPersistence>,
) -> Result<(), AcpError> {
    let mut cancelling_until = (state(shared).phase == Phase::Cancelling)
        .then(|| tokio::time::Instant::now() + CANCEL_TIMEOUT);
    let ledger = session.ledger();
    keeping::begin(shared, session).await?;
    if newer_tools::offer(shared, session, persistence).await? {
        return Ok(());
    }
    dispatch_next_held(shared, session, persistence).await?;
    let mut checkpoint = tokio::time::interval(CHECKPOINT_INTERVAL);
    checkpoint.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        state(shared).announce();
        if state(shared).phase == Phase::Stopping {
            return Ok(());
        }
        // What was stopped while it waited has just begun.
        if std::mem::take(&mut state(shared).stop_now) {
            match timeout(WRITE_TIMEOUT,session.cancel()).await.map_err(|_|AcpError::Timeout)? {
                Ok(()) | Err(AcpError::InvalidState)=>{}
                Err(error)=>return Err(error),
            }
            cancelling_until=Some(tokio::time::Instant::now()+CANCEL_TIMEOUT);
        }
        keeping::follow(shared, session).await;
        tokio::select! {
            ()=keeping::owes_input(ledger.as_deref())=>{}
            _=checkpoint.tick(), if persistence.is_some()=>{
                state(shared).announce_delayed();
                keeping::keep(shared, session).await;
                if let Some(p)=persistence {
                    let _=checkpoint_history(shared,p).await;
                    updates::save_details(shared,p).await;
                }
            }
            action=commands.recv()=>{
                let Some(action)=action else{return Ok(())};
                // Before the Agent gets it, which may take a while.
                state(shared).announce();
                match action {
                    Command::Stop=>return Ok(()),
                    Command::ExchangeTools=>{
                        if newer_tools::offer(shared, session, persistence).await? {return Ok(())}
                    }
                    Command::SetConfigOption{config_id,value}=>{
                        {
                            let s=state(shared);
                            if s.phase != Phase::Ready || !s.config_change_pending {continue}
                        }
                        // Its answer comes before anything else, so there is
                        // no state in between that could be kept.
                        if let Some(ledger)=&ledger {ledger.set_direct(true);}
                        let changed=session.set_config_option(&config_id,&value).await;
                        if let Some(ledger)=&ledger {ledger.set_direct(false);}
                        let (confirmed,updates)=match changed {
                            Ok(result)=>result,
                            Err(AcpError::InvalidState)=>(false,Vec::new()),
                            Err(error)=>return Err(error),
                        };
                        if confirmed {
                            if let Some(p)=persistence {lifecycle::remember_choice(p,&config_id,&value).await;}
                        }
                        {
                            let mut s=state(shared);
                            if s.phase==Phase::Stopping {continue}
                            s.last_activity=tokio::time::Instant::now();
                            s.config_options=session.config_options().to_vec();
                            if let Some(p)=persistence.filter(|_| !s.signed_out) {known_options::remember(p,s.provider,s.config_options.clone(),false);}
                            s.config_change_pending=false;
                            s.config_change_error=if confirmed {None}else{Some("Agent did not confirm the configuration change.".into())};
                            for update in updates {
                                if !acp::is_management_config_update(&update) {
                                    if let Some(event)=s.digest(update,false) {s.push(event);}
                                }
                            }
                        }
                        dispatch_next_held(shared, session, persistence).await?;
                    }
                    Command::Prompt{turn,text,attached}=>{
                        send_prompt_now(shared, session, persistence, &turn, &text, &attached).await?;
                    }
                    Command::Join{text,attached}=>{
                        let extra=attachments::blocks(&attached,session.capabilities.images).await;
                        timeout(WRITE_TIMEOUT,session.join_prompt(&text,extra)).await.map_err(|_|AcpError::Timeout)??;
                    }
                    Command::Cancel{turn}=>{
                        let waits={
                            let mut s=state(shared);
                            let at=s.waiting.iter().position(|waiting|waiting.turn==turn);
                            if let Some(at)=at {s.waiting[at].cancelled=true;}
                            if at.is_none() && s.turn.as_deref()!=Some(turn.as_str()) {continue}
                            at
                        };
                        if let Some(at)=waits {
                            timeout(WRITE_TIMEOUT,session.withdraw(at)).await.map_err(|_|AcpError::Timeout)??;
                            continue;
                        }
                        timeout(WRITE_TIMEOUT,session.cancel()).await.map_err(|_|AcpError::Timeout)??;
                        state(shared).pending.clear();
                        cancelling_until=Some(tokio::time::Instant::now()+CANCEL_TIMEOUT);
                    }
                    Command::Permission{turn,key,id,option}=>{
                        let selected={
                            let s=state(shared);
                            let Some(selected)=s.queued_permission_choice(&turn,&key,&id,option.as_deref()) else{continue};
                            selected
                        };
                        timeout(WRITE_TIMEOUT,session.answer_permission(&id,selected.as_deref())).await.map_err(|_|AcpError::Timeout)??;
                        let mut s=state(shared);
                        s.pending.retain(|p|p.key!=key);
                        if option.is_some()&&selected.is_none(){
                            s.push(json!({"kind":"permissionCancelled","key":key,"reason":"reviewChangedOrCancelled"}));
                        }else{
                            s.push(json!({"kind":"permissionAnswered","key":key}));
                        }
                    }
                }
            }
            message=session.receive_message()=>{
                let message=message?;
                // Finish response writes outside the select branch futures.
                let Some(event)=timeout(WRITE_TIMEOUT,session.handle_message(message)).await.map_err(|_|AcpError::Timeout)?? else{continue};
                match event {
                    AcpEvent::Update(update)=>{
                        if let Some(p) = persistence {
                            if update["sessionUpdate"] == "session_info_update" {
                                let generation = state(shared).generation.clone();
                                if apply_reported_management_title(p, &generation, std::slice::from_ref(&update)).await {
                                    state(shared).announce_later();
                                }
                            }
                        }
                        let mut s=state(shared);
                        if acp::is_management_config_update(&update) {
                            s.config_options=session.config_options().to_vec();
                            if let Some(p)=persistence.filter(|_| !s.signed_out) {known_options::remember(p,s.provider,s.config_options.clone(),false);}
                            s.announce_later();
                            continue;
                        }
                        s.observe_tool_review(&update);
                        if let Some(event)=s.digest(update,false) {s.push(event);}
                        s.announce_idle_report();
                    }
                    AcpEvent::Permission{id,params}=>{
                        let bytes=serde_json::to_vec(&params).map_or(usize::MAX,|v|v.len());
                        let auto_approve=match persistence {
                            Some(p)=>p.store.management_preferences().await
                                .is_ok_and(|prefs|prefs.preferences.mcp_auto_approve),
                            None=>true,
                        };
                        let mut automatic=None;
                        let cancel_reason={
                            let mut s=state(shared);
                            if s.phase!=Phase::Running || s.turn.is_none(){
                                Some("cancelledTurn")
                            }else if bytes>MAX_PERMISSION_BYTES{
                                Some("oversizedRequest")
                            }else{
                                let key=uuid::Uuid::new_v4().to_string();
                                let review=s.tool_reviews.review(&params);
                                let choice=if auto_approve && s.mcp_token.is_some() {
                                    management_permission_review::management_auto_allow_once(&params,&review)
                                } else { None };
                                if let Some(option)=choice.as_ref() {
                                    automatic=Some((s.turn.clone().expect("checked live turn"),key.clone(),option.clone()));
                                }
                                s.push(json!({"kind":"permission","key":key}));
                                s.pending.push(Permission{key,id:id.clone(),params,review,claimed:choice.is_some(),since:chrono::Utc::now()});
                                None
                            }
                        };
                        if let Some(reason)=cancel_reason{
                            timeout(WRITE_TIMEOUT,session.answer_permission(&id,None)).await.map_err(|_|AcpError::Timeout)??;
                            state(shared).push(json!({"kind":"permissionCancelled","reason":reason}));
                        }else if let Some((turn,key,option))=automatic {
                            let selected=state(shared).queued_permission_choice(&turn,&key,&id,Some(&option)).flatten();
                            timeout(WRITE_TIMEOUT,session.answer_permission(&id,selected.as_deref())).await.map_err(|_|AcpError::Timeout)??;
                            let mut s=state(shared);
                            s.pending.retain(|p|p.key!=key);
                            if selected.is_some(){
                                s.push(json!({"kind":"permissionAnswered","key":key,"automatic":true}));
                            }else{
                                s.push(json!({"kind":"permissionCancelled","key":key,"reason":"reviewChangedOrCancelled"}));
                            }
                        }
                    }
                    AcpEvent::Joined(at)=>state(shared).joined(at),
                    AcpEvent::OwnTurn=>{
                        // What was stopped waits now, and this goes on.
                        cancelling_until=None;
                        state(shared).begin_own_turn();
                    }
                    AcpEvent::AboutOwnTurns(what)=>state(shared).heard_about_own_turns(&what),
                    AcpEvent::WasOwnTurn=>state(shared).was_own_turn(),
                    AcpEvent::PromptFinished{stop_reason}=>{
                        cancelling_until=None;
                        let ended=stop_reason=="end_turn";
                        {
                        let mut s=state(shared);
                        let turn=s.turn.clone();
                        if stop_reason != "end_turn" { s.actions.invalidate_pending(); }
                        s.end_reply(false, !ended);
                        let guess=s.take_guess().filter(|_| ended);
                        let mut finished=json!({"kind":"promptFinished","turnId":turn,"stopReason":stop_reason});
                        if let Some(elapsed)=s.turn_elapsed_ms() { finished["elapsedMs"]=json!(elapsed); }
                        s.push(finished);
                        s.finish_turn();
                        s.suggest(guess);
                        s.next_turn();
                        s.notify_changed();
                        }
                        if newer_tools::offer(shared, session, persistence).await? {return Ok(())}
                        dispatch_next_held(shared, session, persistence).await?;
                        let asks=ended && session.suggests() && state(shared).suggests_nothing() && state(shared).phase == Phase::Ready;
                        if asks {
                            state(shared).suggests_until=Some(tokio::time::Instant::now()+updates::SUGGESTION_WAIT);
                        }
                        if asks {timeout(WRITE_TIMEOUT,session.ask_suggestion()).await.map_err(|_|AcpError::Timeout)??;}
                    }
                    AcpEvent::PromptRejected{code,quota_exhausted}=>{
                        cancelling_until=None;
                        {
                        let mut s=state(shared);
                        let turn=s.turn.clone();
                        s.actions.invalidate_pending();
                        s.end_reply(false, true);
                        let mut event = json!({"kind":"promptRejected","turnId":turn,"code":code});
                        if quota_exhausted { event["quotaExhausted"] = json!(true); }
                        s.push(event);
                        s.finish_turn();
                        s.next_turn();
                        s.notify_changed();
                        }
                        if newer_tools::offer(shared, session, persistence).await? {return Ok(())}
                        dispatch_next_held(shared, session, persistence).await?;
                    }
                    AcpEvent::ToolsRenewed(now)=>{
                        if newer_tools::answered(shared, session, persistence, now).await? {return Ok(())}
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

    #[test]
    fn management_adapter_discovery_distinguishes_cli_from_adapter() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir
            .path()
            .join(if cfg!(windows) { "codex.cmd" } else { "codex" });
        let adapter = dir.path().join(if cfg!(windows) {
            "codex-acp.cmd"
        } else {
            "codex-acp"
        });
        std::fs::write(&cli, b"not executed").unwrap();
        let path = std::env::join_paths([dir.path()]).unwrap();
        assert_eq!(find_installed_program("codex", &path), Some(cli));
        assert!(find_installed_program("codex-acp", &path).is_none());
        let package = Some("@agentclientprotocol/codex-acp");
        assert_eq!(
            discovery_details(false, false, Some(true), package)["status"],
            "cliOnly"
        );
        assert_eq!(
            discovery_details(true, false, Some(true), package)["status"],
            "configuredPathUnavailable"
        );
        assert_eq!(
            discovery_details(false, false, Some(false), package)["status"],
            "adapterMissing"
        );
        std::fs::write(&adapter, b"not executed").unwrap();
        assert_eq!(find_installed_program("codex-acp", &path), Some(adapter));
        assert_eq!(
            discovery_details(false, true, Some(true), package)["status"],
            "available"
        );
        assert!(discovery_details(false, false, None, None)["adapterPackage"].is_null());
    }

    #[test]
    fn management_failure_stage_preserves_exact_load_diagnostic() {
        let mut initial = State::new(ManagementProvider::Devin);
        initial.stage = "sessionLoad";
        let shared = Arc::new(Mutex::new(initial));
        assert!(state(&shared).status()["failureStage"].is_null());
        close_run_admission(&shared, &Err(AcpError::Remote(-32016)));
        let status = state(&shared).status();
        assert_eq!(status["phase"], "failed");
        assert_eq!(status["failureStage"], "sessionLoad");
        assert_eq!(status["remoteErrorCode"], -32016);
        // An unsuccessful native load must not be reported as a new binding.
        assert!(status["sessionId"].is_null());
        close_run_admission(&shared, &Err(AcpError::Failed));
        assert_eq!(state(&shared).status()["remoteErrorCode"], -32016);
        let next = State::new(ManagementProvider::Devin);
        assert!(next.status()["remoteErrorCode"].is_null());
        assert!(next.status()["failureStage"].is_null());
    }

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
            let result = match crate::management_native::resolve_launch(provider, None, None) {
                Some(launch) => {
                    crate::management_acp_transport::probe_initialized_adapter(
                        provider,
                        &launch,
                        dir.path(),
                    )
                    .await
                }
                None => {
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
            if let Ok(path) = resolve_preset(provider, None, &std::env::var_os("PATH").unwrap()) {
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
                    let closed = process.shutdown_gracefully(ACP_SHUTDOWN_GRACE).await;
                    result["cleanupConfirmed"] = json!(closed.is_ok());
                    result["firstShutdownOutcome"] =
                        json!(closed.map_or("unconfirmed", |outcome| outcome.wire()));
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
                    let closed = resumed.shutdown_gracefully(ACP_SHUTDOWN_GRACE).await;
                    result["cleanupConfirmed"] = json!(closed.is_ok());
                    result["secondShutdownOutcome"] =
                        json!(closed.map_or("unconfirmed", |outcome| outcome.wire()));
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

    /// Explicit live test: creates a synthetic conversation in a private
    /// directory and database. Recreates the Host's management owner and
    /// opens the database again; never grants ACP permission or enables MCP.
    #[tokio::test]
    #[ignore = "uses installed Devin account for isolated prompt and persisted Host owner restart acceptance"]
    async fn acp_live_devin_persisted_owner_restart() {
        async fn ready(owner: &ManagementAgent, id: &str) -> Value {
            timeout(Duration::from_secs(90), async {
                loop {
                    let status = owner.named_status(id).expect("missing management run");
                    let phase = status["phase"].as_str().unwrap_or_default();
                    assert!(
                        !matches!(phase, "failed" | "stopped"),
                        "adapter did not become ready"
                    );
                    if phase == "ready" {
                        return status;
                    }
                    assert_eq!(
                        status["permissions"].as_array().map(Vec::len),
                        Some(0),
                        "diagnostic requested unexpected permission"
                    );
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            })
            .await
            .expect("management run readiness deadline")
        }

        fn text_chunks(
            owner: &ManagementAgent,
            generation: &str,
            replay: bool,
            kind: &str,
        ) -> String {
            let run = owner
                .exact(generation)
                .expect("missing management generation");
            let s = state(&run.shared);
            let mut text = String::new();
            for item in &s.events {
                let event = &item.value;
                if event["kind"] == "update"
                    && (event["replay"] == true) == replay
                    && event["update"]["sessionUpdate"] == kind
                    && event["update"]["content"]["type"] == "text"
                {
                    if let Some(chunk) = event["update"]["content"]["text"].as_str() {
                        text.push_str(chunk);
                        assert!(text.len() <= 16 * 1024, "diagnostic reply exceeded bound");
                    }
                }
            }
            text
        }

        fn completed(owner: &ManagementAgent, generation: &str, turn: &str) -> bool {
            let run = owner
                .exact(generation)
                .expect("missing management generation");
            state(&run.shared).events.iter().any(|item| {
                item.value["kind"] == "promptFinished"
                    && item.value["turnId"] == turn
                    && item.value["stopReason"] == "end_turn"
            })
        }

        async fn shutdown(owner: &mut ManagementAgent, generation: &str) {
            let shared = owner.exact(generation).unwrap().shared.clone();
            owner.shutdown().await;
            let s = state(&shared);
            assert_eq!(s.phase, Phase::Stopped);
            assert_eq!(s.shutdown_outcome, Some("graceful"));
            assert!(!s.history_error);
            assert_eq!(s.saved_cursor, s.cursor);
        }

        let root = tempfile::tempdir().unwrap();
        let db = root.path().join("runtime");
        let cwd = root.path().join("adapter");
        std::fs::create_dir(&cwd).unwrap();
        let provider = ManagementProvider::Devin;
        let executable = resolve_preset(provider, None, &std::env::var_os("PATH").unwrap()).expect("Devin adapter unavailable");
        let id = uuid::Uuid::new_v4().to_string();
        let nonce = format!("ALERA-DIAGNOSTIC-{}", uuid::Uuid::new_v4().simple());

        let store = RuntimeStore::open_for_test(&db).await.unwrap();
        let record = store
            .create_management_session(&id, provider, "Restart diagnostic", false)
            .await
            .unwrap();
        let mut first = ManagementAgent::default();
        first
            .start_named(
                &record,
                store.clone(),
                Some(executable.clone()),
                cwd.clone(),
                || {},
            )
            .unwrap();
        let status = ready(&first, &id).await;
        let first_generation = status["generation"].as_str().unwrap().to_owned();
        let native_id = status["sessionId"].as_str().unwrap().to_owned();
        assert!(status["loadSession"] == true);
        let turn = first.prompt(&first_generation, format!(
            "This is an isolated memory diagnostic. Remember the exact token {nonce}. Use no tools. Reply only with the token, without explanation."
        )).unwrap()["turnId"].as_str().unwrap().to_owned();
        ready(&first, &id).await;
        assert!(
            completed(&first, &first_generation, &turn),
            "first prompt did not complete"
        );
        assert!(
            text_chunks(&first, &first_generation, false, "agent_message_chunk").trim() == nonce,
            "initial reply did not match diagnostic token"
        );
        shutdown(&mut first, &first_generation).await;
        drop(first);
        drop(store);

        let reopened = RuntimeStore::open(&db).await.unwrap();
        let saved = reopened
            .management_session(&id)
            .await
            .unwrap()
            .expect("missing saved session");
        assert!(saved.native_session_id.as_deref() == Some(native_id.as_str()));
        assert!(saved.last_generation.as_deref() == Some(first_generation.as_str()));
        let history = reopened.management_history_page(&id, 0, 128).await.unwrap();
        assert!(
            history["items"].as_array().unwrap().iter().any(|item| {
                item["event"]["kind"] == "userPrompt"
                    && item["event"]["text"]
                        .as_str()
                        .is_some_and(|text| text.contains(&nonce))
            }),
            "missing persisted first prompt"
        );
        println!(
            "MANAGEMENT_ACP_RESTART firstPrompt=true firstGraceful=true historyPersisted=true"
        );

        let mut second = ManagementAgent::default();
        second
            .start_named(&saved, reopened.clone(), Some(executable), cwd, || {})
            .unwrap();
        let status = ready(&second, &id).await;
        let generation = status["generation"].as_str().unwrap().to_owned();
        assert!(generation != first_generation);
        assert!(status["sessionId"].as_str() == Some(native_id.as_str()));
        assert!(second.prompt(&first_generation, "stale".into()).is_err());
        assert!(
            text_chunks(&second, &generation, true, "user_message_chunk").contains(&nonce),
            "original prompt not replayed"
        );
        assert!(
            text_chunks(&second, &generation, true, "agent_message_chunk").contains(&nonce),
            "original reply not replayed"
        );
        let turn = second.prompt(&generation,
            "Return only the exact token from my previous diagnostic message. Use no tools and no explanation.".into()
        ).unwrap()["turnId"].as_str().unwrap().to_owned();
        ready(&second, &id).await;
        assert!(
            completed(&second, &generation, &turn),
            "recall prompt did not complete"
        );
        assert!(
            text_chunks(&second, &generation, false, "agent_message_chunk").trim() == nonce,
            "resumed reply did not recall the token"
        );
        shutdown(&mut second, &generation).await;
        let records = reopened.list_management_sessions(true).await.unwrap();
        assert_eq!(records.len(), 1);
        assert!(records[0].native_session_id.as_deref() == Some(native_id.as_str()));
        let page = reopened.management_history_page(&id, 0, 128).await.unwrap();
        let items = page["items"].as_array().unwrap();
        assert_eq!(
            items
                .iter()
                .filter(|item| item["event"]["kind"] == "userPrompt")
                .count(),
            2
        );
        assert!(!items.iter().any(|item| item["event"]["replay"] == true));
        println!("MANAGEMENT_ACP_RESTART sameNativeId=true newGeneration=true replayVerified=true recallExact=true secondGraceful=true replayNotDuplicated=true");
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
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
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
        let call = json!({"sessionUpdate":"tool_call","toolCallId":"inspect","title":"Inspect","kind":"read","status":"completed",
            "content":[{"type":"content","content":{"type":"text","text":"private result"}},{"type":"diff","path":"a.txt","newText":"private line"}],
            "rawInput":{"secret":"private argument"},"rawOutput":{"secret":"private output"}});
        s.prompted();
        let call = s.digest(call, false).unwrap();
        s.push(call);
        s.push(json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"reply"}}}));
        let shared = Arc::new(Mutex::new(s));
        let persistence = SessionPersistence {
            store: store.clone(),
            id: id.clone(),
            gate: Arc::new(tokio::sync::Mutex::new(())),
            choices: None,
            folder: PathBuf::new(),
        };
        flush_history(&shared, &persistence).await.unwrap();
        flush_history(&shared, &persistence).await.unwrap();
        assert_eq!(state(&shared).saved_cursor, 4);
        let page = store.management_history_page(&id, 0, 64).await.unwrap();
        let items = page["items"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        assert!(!page.to_string().contains("old replay"));
        assert!(!page.to_string().contains("rawInput"));
        assert!(!page.to_string().contains("private "));
        assert_eq!(items[1]["event"]["update"]["files"][0]["path"], "a.txt");
        updates::save_details(&shared, &persistence).await;
        let detail = store
            .management_tool_detail(&id, &gen, "inspect")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(detail.output.as_deref(), Some("private result"));
        assert!(detail.input.unwrap().contains("private argument"));
        assert_eq!(detail.diffs[0].patch, "@@ -0,0 +1 @@\n+private line\n");
        assert_eq!(items[1]["event"]["update"]["toolKind"], "read");
        assert_eq!(
            items[1]["event"]["update"]["resultSummary"],
            json!({"text":1,"diff":1,"terminal":0,"other":0})
        );
        assert_eq!(items[1]["event"]["update"]["rawOutputReported"], true);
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
        {
            let run = manager.exact(&generation).unwrap();
            let mut s = state(&run.shared);
            assert!(s.status()["turnElapsedMs"].is_u64());
            // Without a turn there is nothing to time, whatever ran before.
            let turn = s.turn.take();
            assert!(s.status()["turnElapsedMs"].is_null());
            s.turn = turn;
        }
        let queued = manager.prompt(&generation, "duplicate".into()).unwrap();
        assert_eq!(queued["accepted"], true);
        assert_eq!(queued["queued"], true);
        assert!(queued["reason"].is_string());
        assert_eq!(
            state(&manager.exact(&generation).unwrap().shared).unread()[0]["text"],
            "duplicate"
        );
        assert!(!state(&manager.exact(&generation).unwrap().shared).reclaimable());
        assert!(matches!(rx.recv().await.unwrap(), Command::Prompt { .. }));
        assert!(rx.try_recv().is_err());
        assert!(matches!(
            manager.tell_from_room(&generation, "room".into(), vec![], false, "m1"),
            Err(ManagerError::State)
        ));
        manager.cancel(&generation, turn).unwrap();
        manager.cancel(&generation, turn).unwrap();
        assert!(matches!(rx.recv().await.unwrap(), Command::Cancel { .. }));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn management_permission_queued_selection_is_invalidated_before_write() {
        let mut s = State::new(ManagementProvider::Devin);
        s.phase = Phase::Running;
        s.turn = Some("turn".into());
        s.observe_tool_review(&json!({"sessionUpdate":"tool_call","toolCallId":"call","title":"diagnostic_ping","rawInput":{},"status":"pending"}));
        let params = json!({"toolCall":{"toolCallId":"call"},"options":[{"optionId":"once","name":"Allow once","kind":"allow_once"}]});
        let review = s.tool_reviews.review(&params);
        s.pending.push(Permission {
            key: "key".into(),
            id: json!("request"),
            params,
            review,
            claimed: true,
            since: chrono::Utc::now(),
        });
        assert_eq!(
            s.queued_permission_choice("turn", "key", &json!("request"), Some("once")),
            Some(Some("once".into()))
        );
        assert_eq!(
            s.queued_permission_choice("other", "key", &json!("request"), Some("once")),
            None
        );
        s.observe_tool_review(&json!({"sessionUpdate":"tool_call_update","toolCallId":"call","rawInput":{"changed":true}}));
        assert_eq!(s.pending[0].review["reason"], "toolEvidenceChanged");
        assert_eq!(
            s.queued_permission_choice("turn", "key", &json!("request"), Some("once")),
            Some(None)
        );
        s.finish_turn();
        assert_eq!(
            s.queued_permission_choice("turn", "key", &json!("request"), Some("once")),
            None
        );
    }

    #[test]
    fn management_tools_reach_the_host_from_every_chat_folder() {
        let runtime = Path::new("runtime");
        for folder in ["management-agent-x", "bots/some-bot"] {
            let mut s = State::new(ManagementProvider::Devin);
            s.mcp_token = Some(zeroize::Zeroizing::new("a".repeat(64)));
            let shared = Arc::new(Mutex::new(s));
            let servers =
                management_mcp_servers(&shared, &runtime.join(folder), ManagementProvider::Devin)
                    .unwrap();
            assert_eq!(servers[0].args[2], "runtime", "{folder}");
        }
    }

    #[tokio::test]
    async fn management_stop_revokes_immediately_and_queues_graceful_stop_once() {
        let mut s = State::new(ManagementProvider::Devin);
        s.phase = Phase::Ready;
        s.mcp_token = Some(zeroize::Zeroizing::new("a".repeat(64)));
        let shared = Arc::new(Mutex::new(s));
        let (commands, mut rx) = mpsc::channel(2);
        let run = Run {
            shared: shared.clone(),
            commands,
            task: tokio::spawn(std::future::pending()),
            persistence: None,
        };
        run.request_stop();
        run.request_stop();
        assert!(matches!(rx.recv().await.unwrap(), Command::Stop));
        assert!(rx.try_recv().is_err());
        let s = state(&shared);
        assert_eq!(s.phase, Phase::Stopping);
        assert_eq!(s.shutdown_outcome, Some("pending"));
        assert!(s.mcp_token.is_none());
        assert!(!run.task.is_finished());
    }

    #[tokio::test]
    async fn management_auto_title_roundtrips_setup_and_live_acp_metadata() {
        use crate::management_acp_transport::AcpWire;
        use tokio::io::{duplex, split, AsyncBufReadExt, AsyncWriteExt, BufReader};

        async fn read_rpc<R: AsyncRead + Unpin>(reader: &mut BufReader<R>) -> Value {
            let mut line = String::new();
            assert!(reader.read_line(&mut line).await.unwrap() > 0);
            serde_json::from_str(&line).unwrap()
        }
        async fn write_rpc<W: AsyncWrite + Unpin>(writer: &mut W, message: Value) {
            writer
                .write_all(format!("{}\n", message).as_bytes())
                .await
                .unwrap();
        }
        fn title_update(native: &str, title: &str) -> Value {
            json!({"jsonrpc":"2.0","method":"session/update","params":{
                "sessionId":native,"update":{"sessionUpdate":"session_info_update","title":title}
            }})
        }

        // Only against a hang: the four databases are slow on a busy disk.
        timeout(Duration::from_secs(120), async {
            for early in [true, false] {
                let dir = tempfile::tempdir().unwrap();
                let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
                let id = uuid::Uuid::new_v4().to_string();
                let mut initial = State::new(ManagementProvider::Claude);
                let generation = initial.generation.clone();
                store.create_management_session(&id, ManagementProvider::Claude, "New session", true).await.unwrap();
                store.begin_management_native_open(&id, &generation, None).await.unwrap();
                let persistence = SessionPersistence {
                    store: store.clone(),
                    id: id.clone(),
                    gate: Arc::new(tokio::sync::Mutex::new(())),
                    choices: None,
                    folder: PathBuf::new(),
                };

                let (client, adapter) = duplex(65536);
                let (read, write) = split(client);
                let (adapter_read, mut adapter_write) = split(adapter);
                let expected_title = if early { "專案設定檢查" } else { "Live title" };
                let mock = tokio::spawn(async move {
                    let mut reader = BufReader::new(adapter_read);
                    let init = read_rpc(&mut reader).await;
                    assert_eq!(init["method"], "initialize");
                    write_rpc(&mut adapter_write, json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1}})).await;
                    let new = read_rpc(&mut reader).await;
                    assert_eq!(new["method"], "session/new");
                    if early {
                        // Setup can contain several metadata notifications.
                        // Invalid and placeholder titles do not consume naming.
                        for title in ["New session", " ", "invalid\u{7f}", expected_title, "Ignored second title"] {
                            write_rpc(&mut adapter_write, title_update("native-title", title)).await;
                        }
                    }
                    write_rpc(&mut adapter_write, json!({"jsonrpc":"2.0","id":new["id"],"result":{"sessionId":"native-title"}})).await;
                    (reader, adapter_write)
                });
                let mut session = AcpSession::initialize(AcpWire::new(read, write), "test").await.unwrap();
                let updates = session.open(dir.path(), &[], None).await.unwrap();
                let (_adapter_read, mut adapter_write) = mock.await.unwrap();
                // Exercise the same setup binding path used by run_process.
                bind_opened_management_session(&persistence, &generation, &session, &updates).await.unwrap();
                let record = store.management_session(&id).await.unwrap().unwrap();
                assert_eq!(record.native_session_id.as_deref(), Some("native-title"));
                assert_eq!(record.title, if early { expected_title } else { "New session" });
                assert_eq!(record.revision, if early { 1 } else { 0 });

                initial.management_session_id = Some(id.clone());
                initial.native_session_id = Some("native-title".into());
                initial.native_bound = true;
                initial.phase = Phase::Ready;
                let shared = Arc::new(Mutex::new(initial));
                let driver_shared = shared.clone();
                let driver_persistence = persistence.clone();
                let (_commands, receiver) = mpsc::channel(4);
                let driver = tokio::spawn(async move {
                    drive(&driver_shared, &mut session, receiver, Some(&driver_persistence)).await
                });
                // When no title was emitted during setup, a live notification
                // must still name the same durable conversation.
                write_rpc(&mut adapter_write, title_update("native-title", expected_title)).await;
                while state(&shared).cursor < 1 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                let named = store.management_session(&id).await.unwrap().unwrap();
                assert_eq!(named.title, expected_title);
                assert_eq!(named.revision, 1);
                let manual = store.update_management_session(&id, named.revision, "New session", false, false).await.unwrap();
                write_rpc(&mut adapter_write, title_update("native-title", "Late title")).await;
                while state(&shared).cursor < 2 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                assert_eq!(store.management_session(&id).await.unwrap().unwrap(), manual);
                // The ACP transport must reject metadata from another native
                // session before it reaches the durable naming path.
                write_rpc(&mut adapter_write, title_update("other-native-session", "Foreign title")).await;
                assert!(matches!(driver.await.unwrap(), Err(AcpError::UnexpectedResponse)));
                let reopened = RuntimeStore::open(dir.path()).await.unwrap();
                assert_eq!(reopened.management_session(&id).await.unwrap().unwrap(), manual);
            }
        }).await.expect("bounded ACP title metadata roundtrip");
    }

    #[tokio::test]
    async fn management_permission_review_roundtrips_exact_acp_response() {
        use crate::management_acp_transport::AcpWire;
        use tokio::io::{duplex, split, AsyncBufReadExt, AsyncWriteExt, BufReader};

        async fn read_rpc<R: AsyncRead + Unpin>(reader: &mut BufReader<R>) -> Value {
            let mut line = String::new();
            assert!(reader.read_line(&mut line).await.unwrap() > 0);
            serde_json::from_str(&line).unwrap()
        }

        async fn write_rpc<W: AsyncWrite + Unpin>(writer: &mut W, message: Value) {
            writer
                .write_all(format!("{}\n", message).as_bytes())
                .await
                .unwrap();
        }

        timeout(Duration::from_secs(15), async {
            let (client, adapter) = duplex(65536);
            let (read, write) = split(client);
            let (adapter_read, mut adapter_write) = split(adapter);
            let mut adapter_read = BufReader::new(adapter_read);
            let mock = tokio::spawn(async move {
                let init = read_rpc(&mut adapter_read).await;
                assert_eq!(init["method"], "initialize");
                write_rpc(&mut adapter_write, json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1}})).await;
                let new = read_rpc(&mut adapter_read).await;
                assert_eq!(new["method"], "session/new");
                write_rpc(&mut adapter_write, json!({"jsonrpc":"2.0","id":new["id"],"result":{"sessionId":"native-test"}})).await;

                // Reuse the same toolCallId across two turns, as real ACP
                // adapters may do. The second review must use new evidence.
                for changed in [false, true] {
                    let prompt = read_rpc(&mut adapter_read).await;
                    assert_eq!(prompt["method"], "session/prompt");
                    let request_id = if changed { 12 } else { 11 };
                    write_rpc(&mut adapter_write, json!({
                        "jsonrpc":"2.0","method":"session/update","params":{
                            "sessionId":"native-test","update":{
                                "sessionUpdate":"tool_call","toolCallId":"call",
                                "title":"diagnostic_ping","rawInput":{"turn":request_id}
                            }
                        }
                    })).await;
                    write_rpc(&mut adapter_write, json!({
                        "jsonrpc":"2.0","id":request_id,"method":"session/request_permission",
                        "params":{"sessionId":"native-test","toolCall":{"toolCallId":"call"},
                            "options":[
                                {"optionId":"once","kind":"allow_once","name":"Allow once"},
                                {"optionId":"always","kind":"allow_always","name":"Always allow"}
                            ]}
                    })).await;
                    if changed {
                        write_rpc(&mut adapter_write, json!({
                            "jsonrpc":"2.0","method":"session/update","params":{
                                "sessionId":"native-test","update":{
                                    "sessionUpdate":"tool_call_update","toolCallId":"call",
                                    "rawInput":{"turn":99}
                                }
                            }
                        })).await;
                    }
                    let reply = read_rpc(&mut adapter_read).await;
                    assert_eq!(reply, json!({
                        "jsonrpc":"2.0","id":request_id,"result":{"outcome":
                            if changed { json!({"outcome":"cancelled"}) }
                            else { json!({"outcome":"selected","optionId":"always"}) }
                        }
                    }));
                    write_rpc(&mut adapter_write, json!({"jsonrpc":"2.0","id":prompt["id"],"result":{"stopReason":"end_turn"}})).await;
                }
                let mut line = String::new();
                assert_eq!(adapter_read.read_line(&mut line).await.unwrap(), 0);
            });

            let mut session = AcpSession::initialize(AcpWire::new(read, write), "test")
                .await
                .unwrap();
            session
                .open(&std::env::current_dir().unwrap(), &[], None)
                .await
                .unwrap();
            let mut initial = State::new(ManagementProvider::Devin);
            initial.phase = Phase::Ready;
            let generation = initial.generation.clone();
            let shared = Arc::new(Mutex::new(initial));
            let driver_shared = shared.clone();
            let (commands, receiver) = mpsc::channel(4);
            let task = tokio::spawn(async move {
                drive(&driver_shared, &mut session, receiver, None).await.unwrap();
            });
            let mut manager = ManagementAgent {
                run: Some(Run { shared, commands, task, persistence: None }),
                ..Default::default()
            };

            let mut previous_turn: Option<String> = None;
            for changed in [false, true] {
                let turn = manager.prompt(&generation, "diagnostic".into()).unwrap()["turnId"]
                    .as_str().unwrap().to_owned();
                let review = loop {
                    let status = manager.status();
                    let pending = &status["permissions"][0];
                    let reason = if changed { "toolEvidenceChanged" } else { "ready" };
                    if pending["review"]["reason"] == reason {
                        break pending.clone();
                    }
                    tokio::task::yield_now().await;
                };
                let key = review["key"].as_str().unwrap();
                assert_eq!(review["review"]["toolCall"]["title"], "diagnostic_ping");
                assert_eq!(review["review"]["toolCall"]["rawInput"]["turn"],
                    if changed { 12 } else { 11 });
                if let Some(old) = &previous_turn {
                    assert_eq!(manager.permission(&generation, old, key, None), Err(ManagerError::Stale));
                }
                if changed {
                    assert_eq!(manager.permission(&generation, &turn, key, Some("always".into())), Err(ManagerError::Input));
                    assert_eq!(manager.permission(&generation, &turn, key, Some("once".into())), Err(ManagerError::Input));
                    manager.permission(&generation, &turn, key, None).unwrap();
                } else {
                    assert_eq!(review["review"]["selectableOptionIds"], json!(["once","always"]));
                    manager.permission(&generation, &turn, key, Some("always".into())).unwrap();
                }
                while manager.status()["phase"] != "ready" {
                    tokio::task::yield_now().await;
                }
                assert_eq!(manager.status()["permissions"], json!([]));
                previous_turn = Some(turn);
            }
            manager.stop(&generation).unwrap();
            let mut run = manager.run.take().unwrap();
            (&mut run.task).await.unwrap();
            mock.await.unwrap();
        }).await.expect("bounded ACP permission roundtrip");
    }

    #[tokio::test]
    async fn permissions_are_single_submission_and_bound_to_exact_turn_and_option() {
        let shared = Arc::new(Mutex::new(State::new(ManagementProvider::Claude)));
        {
            let mut s = state(&shared);
            s.phase = Phase::Running;
            s.turn = Some("turn".into());
            let params = json!({"toolCall":{"toolCallId":"call","title":"Tool","rawInput":{}},"options":[{"optionId":"deny","name":"Reject once","kind":"reject_once"},{"optionId":"always","name":"Always allow","kind":"allow_always"}]});
            let review = s.tool_reviews.review(&params);
            s.pending.push(Permission {
                key: "permission".into(),
                id: json!(7),
                params,
                review,
                claimed: false,
                since: chrono::Utc::now(),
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
            .permission(&generation, "turn", "permission", Some("always".into()))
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

    #[test]
    fn streaming_chunks_do_not_trigger_session_change_callback() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let recorded = seen.clone();
        let mut s = State::new(ManagementProvider::Codex);
        s.management_session_id = Some("chat-1".into());
        s.on_change = Some(Arc::new(move |id| recorded.lock().unwrap().push(id)));
        let _ = s.digest(
            json!({
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": "hello chunk"}
            }),
            false,
        );
        let _ = s.digest(
            json!({
                "sessionUpdate": "agent_thought_chunk",
                "content": {"type": "text", "text": "thinking"}
            }),
            false,
        );
        assert!(seen.lock().unwrap().is_empty());
        s.notify_changed();
        assert_eq!(seen.lock().unwrap().as_slice(), ["chat-1"]);
    }
}
