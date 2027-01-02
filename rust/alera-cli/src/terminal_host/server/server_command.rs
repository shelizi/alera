use serde_json::Value;

use crate::agent_status::AgentHookEvent;
use crate::ssh_bootstrap::SshTargetBootstrapProgress;
use crate::terminal_host::client::ClientHandle;
use crate::terminal_host::host_error::HostResult;
use crate::terminal_host::session::PtyEvent;
use alera_core::git::GitBaseDrift;
use alera_core::runtime::SshBootstrapStatus;

use super::{account_requests, push_delivery, runtime_mutations, ClientKind, DisconnectReason};

/// Messages processed serially by the single server actor. Every state mutation
/// happens here, which keeps session/client transitions deterministic.
pub enum ServerCommand {
    /// A local connection was found to come from a desktop app of Alera.
    DesktopClient {
        id: u64,
    },
    // Private relay commands are generation-bound to reject stale work
    // after a local disable or restart.
    #[allow(dead_code)]
    RelayActivity {
        generation: u64,
        at: chrono::DateTime<chrono::Utc>,
    },
    #[allow(dead_code)]
    RelayStatus {
        generation: u64,
        payload: Value,
    },
    /// A connection of an external Agent waits, or access changed.
    ExternalAccessChanged,
    /// A connector or its settings changed.
    ConnectorsChanged,
    /// A wake of external work was tried.
    ExternalWakeChanged {
        bot_id: String,
    },
    /// A wake that nothing followed.
    ExternalWakeUnclaimed {
        assignment_id: String,
        attempt: i64,
    },
    /// The answer to a revocation, once the changes that had begun are done.
    ExternalReply {
        client_id: u64,
        request_id: i64,
        result: HostResult<Value>,
    },
    /// Another computer asks to connect.
    PeerAccessChanged,
    PeerPoll,
    /// Work of this user on another computer changed.
    RemoteWorkChanged,
    /// A request of the lead that waited for the list of another computer.
    HeldPeerListRequest {
        client_id: u64,
        request_id: i64,
        payload: Value,
    },
    RemoteHostSeen {
        account: String,
        runtime_id: String,
        state: String,
    },
    PeerWork {
        peer: crate::terminal_host::peer_access::PeerIdentity,
        kind: String,
        payload: Value,
        reply: tokio::sync::oneshot::Sender<Result<Value, &'static str>>,
    },
    /// What another computer asked to read was read beside the actor.
    PeerResultRead {
        peer: crate::terminal_host::peer_access::PeerIdentity,
        command: String,
        outcome: Result<Value, &'static str>,
        reply: tokio::sync::oneshot::Sender<Result<Value, &'static str>>,
    },
    PeerFileWritten {
        written: Box<super::peer_file_writing::PeerFileWritten>,
        reply: super::peer_file_writing::PeerReply,
    },
    RemoteMessagePrepared {
        client_id: u64,
        request_id: i64,
        payload: Value,
        prepared: crate::terminal_host::host_error::HostResult<super::remote_files::PreparedFiles>,
    },
    RemoteFilesPrepared {
        client_id: u64,
        request_id: i64,
        request: Box<super::remote_room_work::StartRemote>,
        /// What a phone sent, to admit it again.
        phone: Option<Box<serde_json::Value>>,
        prepared: HostResult<super::remote_files::PreparedFiles>,
    },
    PeerHostAsked {
        client_id: u64,
        request_id: i64,
        result: HostResult<super::peer_access_requests::OutgoingQuestion>,
    },
    ClientConnected {
        id: u64,
        handle: ClientHandle,
        kind: ClientKind,
        peer_ip: Option<String>,
    },
    #[allow(dead_code)]
    RelayClientConnected {
        generation: u64,
        id: u64,
        handle: ClientHandle,
        client_id: String,
    },
    ClientLine {
        id: u64,
        line: String,
    },
    /// A localhost request that holds its shared ingress slot until the
    /// single Actor finishes dispatching it. PTY completions, shutdown,
    /// restart, relay, and mobile events use their existing independent path.
    AdmittedClientLine {
        id: u64,
        line: String,
        permit: tokio::sync::OwnedSemaphorePermit,
        byte_permit: tokio::sync::OwnedSemaphorePermit,
    },
    #[allow(dead_code)]
    RelayClientLine {
        generation: u64,
        id: u64,
        line: String,
        accepted: tokio::sync::oneshot::Sender<()>,
        expires_at: i64,
    },
    ClientDisconnected {
        id: u64,
        reason: DisconnectReason,
    },
    MobileStatusFinished {
        client_id: u64,
        request_id: i64,
        payload: Value,
    },
    WorkspaceSidebarSnapshotFinished {
        result: HostResult<Value>,
    },
    ProjectRegistrationPrepared {
        client_id: u64,
        request_id: i64,
        result: HostResult<crate::project_management::PreparedProjectRegistration>,
    },
    DeferredRequestFinished {
        client_id: u64,
        request_id: i64,
        result: HostResult<Value>,
    },
    /// A search beside the Host ended. The page still needs the Host.
    RoomMessagesFound {
        client_id: u64,
        request_id: i64,
        for_phone: bool,
        found: Box<HostResult<super::room_fuzzy_search::FoundRoomMessages>>,
    },
    ManagementHistorySearchFinished {
        client_id: u64,
        request_id: i64,
        lease: crate::management_agent::ManagementSearchLease,
        revision: u64,
        result: HostResult<Value>,
    },
    ManagementLookupFinished {
        client_id: u64,
        request_id: i64,
        lease: crate::management_agent::ManagementSearchLease,
        result: HostResult<Value>,
    },
    /// Looks again whether the Agent of a held message can take it.
    HeldAgentMessage {
        client_id: u64,
        request_id: i64,
        payload: Value,
        until: tokio::time::Instant,
    },
    /// The models of the Agent that a worker start named are known now.
    ReconnectedAgents(Vec<super::reconnected_agents::Reconnected>),
    HeldWorkerStart(super::worker_choices::HeldStart),
    /// The files of a lead for another computer were read.
    HeldLeadFiles(super::remote_lead_files::HeldLeadFiles),
    /// How much in the worktree of an Agent is not committed, or None when Git
    /// could not tell.
    AgentChangesCounted {
        client_id: u64,
        request_id: i64,
        closing: super::room_closing::Closing,
        changes: Option<usize>,
    },
    PortableAttachPrepared {
        job: super::portable_attach::PortableAttachJob,
        window: Option<crate::terminal_host::session::portable_checkpoint::PortableHistoryWindow>,
    },
    Pty {
        session_id: String,
        instance_id: u64,
        event: PtyEvent,
        handled: std::sync::mpsc::SyncSender<()>,
    },
    OutputBatchTick {
        session_id: String,
        generation: u64,
    },
    OutputResyncTick {
        session_id: String,
        client_id: u64,
    },
    DurableOutputBatchTick {
        session_id: String,
        generation: u64,
    },
    ClaudeInterruptTick(String),
    ClaudeInterruptRead {
        event: AgentHookEvent,
        instance: u64,
        since: chrono::DateTime<chrono::Utc>,
        interrupted: bool,
    },
    VibeInterruptTick {
        session_id: String,
        instance_id: u64,
    },
    CheckpointTick {
        session_id: String,
        generation: u64,
    },
    ShutdownTick {
        generation: u64,
    },
    ManagementAgentFinished,
    ManagementSessionChanged(String),
    /// Continues scheduled Bot runs and starts the ones that are due.
    BotScheduleTick,
    /// A Bot may have to be told about its workers.
    BotWakeTick,
    RoomTick,
    /// The Agent of the group lead may have to be started.
    LeadTick,
    /// A worker had a moment after its interrupt and gets this message now.
    RoomWorkerInterrupted(String),
    /// Which Agents an open question points to may be different now.
    QuestionsChanged,
    TerminalModelMenuChanged {
        workspace_id: String,
        tab_id: String,
        session_id: String,
    },
    /// The group chat changed, maybe with something a phone tells the user.
    RoomNoticesLook,
    RoomNotice(Box<super::room_notices::RoomNotice>),
    /// The changes of a report were stored after it. Names the project.
    RoomChangesFound(String),
    /// Something about the files that messages name is different now.
    RoomFilesFound,
    /// The usage records of conversations were read, by chat or Terminal.
    CachesRead(Vec<(String, super::agent_cache_reading::CacheSource)>),
    /// A worker said something before the end of its turn.
    RoomWorkerStep {
        assignment: String,
        text: String,
        said_at: chrono::DateTime<chrono::Utc>,
    },
    /// A worker of a Bot has waited for an answer long enough to say so.
    BotWorkerStillWaiting(String),
    /// Time to look whether a new worker asks to trust its folder.
    WorkerFolderTrust(super::worker_folder_trust::FolderTrustWatch),
    RequestedShutdown,
    RequestedRestart,
    AgentHookEvent {
        event: AgentHookEvent,
    },
    SshBootstrapProgress {
        progress: SshTargetBootstrapProgress,
    },
    SshBootstrapFinished {
        target_id: String,
        job_id: String,
        status: SshBootstrapStatus,
    },
    ManagedWorkspaceCreated {
        client_id: u64,
        request_id: i64,
        result: HostResult<Value>,
    },
    WorkspaceStorageMeasured {
        client_id: u64,
        request_id: i64,
        result: HostResult<Value>,
    },
    WorkspaceSetupFinished {
        client_id: u64,
        request_id: i64,
        result: HostResult<Value>,
    },
    AgentTitleReady {
        tab_id: String,
        id: String,
    },
    AgentTitleFinished {
        tab_id: String,
        id: String,
        result: HostResult<String>,
    },
    AgentReportFinished {
        handle: String,
        id: String,
        result: HostResult<String>,
    },
    AiAssistFinished {
        client_id: u64,
        request_id: i64,
        result: HostResult<Value>,
    },
    AiDictationFinished {
        client_id: u64,
        request_id: i64,
        result: HostResult<Value>,
    },
    MobileWorkspaceWatchChanged {
        filenames_changed: bool,
        root: std::path::PathBuf,
        generation: uuid::Uuid,
    },
    MobileWorkspaceFileFinished {
        client_id: u64,
        request_id: i64,
        operation: super::MobileWorkspaceFileOperation,
        changed_workspace: Option<String>,
        result: HostResult<Value>,
    },
    MobilePromptFileFinished {
        client_id: u64,
        request_id: i64,
        operation: super::MobilePromptFileOperation,
        upload_id: Option<String>,
        result: HostResult<Value>,
    },
    MobilePromptImageFinished {
        client_id: u64,
        request_id: i64,
        operation: super::MobilePromptImageOperation,
        upload_id: Option<String>,
        result: HostResult<Value>,
    },
    AgentQuotaFinished {
        client_id: u64,
        request_id: i64,
        environment_signature: u64,
        partial: bool,
        result: HostResult<Value>,
    },
    ManagementQuotasFinished {
        client_id: u64,
        request_id: i64,
        environment_signature: u64,
        enabled_providers: Vec<String>,
        details: bool,
        dispatch_order_mode: alera_core::runtime::DispatchOrderMode,
        dispatch_order: Vec<alera_core::agent_order::AgentOrderEntry>,
        generation: String,
        token: String,
        result: HostResult<Value>,
    },
    WorkUseRead(Box<super::bot_work_usage::WorkUseRead>),
    RunningWorkSampled {
        assignment_id: String,
        turn_id: i64,
        turn_started_at: i64,
        agent: String,
        native_id: String,
        result: crate::agent_quota::TurnReadResult,
        sampled_at: i64,
    },
    LeadTurnUsageRead {
        chat_id: String,
        agent: String,
        native_id: String,
        started_at: i64,
        ended_at: i64,
        result: crate::agent_quota::TurnReadResult,
    },
    QuotaCalibrated {
        generation: u64,
        rows: Vec<alera_core::runtime::QuotaCalibrationRow>,
    },
    QuotaRetryDue {
        row: (String, String),
        attempt: u64,
    },
    QuotaRetried {
        row: (String, String),
        signature: u64,
        result: HostResult<Value>,
    },
    AgentQuotaClaudeTuiFinished {
        client_id: u64,
        request_id: i64,
        environment_signature: u64,
        result: HostResult<Value>,
    },
    AgentQuotaCodexResetFinished {
        client_id: u64,
        request_id: i64,
        environment_signature: u64,
        result: HostResult<Value>,
    },
    HostToolFinished {
        client_id: u64,
        request_id: i64,
        result: HostResult<Value>,
        operation_id: Option<String>,
        skill: Option<String>,
    },
    AutostartReconcileFinished {
        client_id: u64,
        request_id: i64,
        value: Value,
        result: HostResult<()>,
    },
    /// A dispatch context write finished off the actor; the parked
    /// continuation commits only after generation and owner revalidation.
    DispatchContextInstalled {
        dispatch_id: String,
        generation: u64,
        result: HostResult<()>,
    },
    RuntimeMutationFinished(runtime_mutations::RuntimeMutationFinished),
    /// A step of a managed workspace removal, told to the client that asked.
    WorkspaceRemovalProgress {
        client_id: u64,
        workspace_id: String,
        step: &'static str,
    },
    PrepareRuntimeMutation {
        client_id: u64,
        request: runtime_mutations::RuntimeMutationRequest,
        completion: tokio::sync::oneshot::Sender<
            HostResult<crate::terminal_host::session::workspace_shutdown::WorkspaceShutdown>,
        >,
    },
    /// A parked `check --wait`/`ask` request hit its server-side deadline.
    OrchestrationWaitTimeout {
        waiter_id: u64,
        effective_timeout_ms: u64,
    },
    OrchestrationStateWaitPoll(u64),
    /// Fires the deferred Enter after an injected orchestration banner.
    OrchestrationDeferredEnter {
        session_id: String,
        session_instance_id: u64,
        message_ids: Vec<String>,
        force_submit: bool,
    },
    VerifyPeerSubmit {
        session_id: String,
        instance: u64,
        agent: &'static str,
        reply: std::sync::mpsc::Sender<bool>,
    },
    PeerStartupCheck {
        session_id: String,
        instance: u64,
    },
    TerminalStartupInput {
        session_id: String,
        session_instance_id: u64,
        interactive_shell: String,
        command: String,
        /// Task text from another computer. It is pasted after `command`, never
        /// typed as part of that command.
        peer_prompt: Option<String>,
    },
    TerminalStartupSubmit {
        session_id: String,
        session_instance_id: u64,
    },
    TerminalPulseFileChanged {
        workspace_id: String,
        watcher_generation: u64,
        event_sequence: u64,
    },
    TerminalPulseWatcherStarted {
        workspace_id: String,
        generation: u64,
        result: HostResult<super::terminal_pulse::WorkspacePulseWatcher>,
    },
    TerminalPulseWatcherFailed {
        workspace_id: String,
        watcher_generation: u64,
        error: String,
    },
    TerminalPulseDue {
        session_id: String,
        session_instance_id: u64,
        generation: u64,
    },
    ProjectCloneChanged {
        job_id: String,
    },
    ProjectCloneFinished {
        job_id: String,
    },
    /// One coordinator loop iteration, enqueued by the ticker task.
    CoordinatorTick {
        run_id: String,
    },
    /// A coordinator base-drift probe finished off the actor; the parked
    /// dispatch round resumes only if the run is still live.
    CoordinatorDriftProbed {
        run_id: String,
        drift: Option<GitBaseDrift>,
    },
    /// One resource sampling iteration, enqueued by the ticker task.
    ResourceSampleTick,
    /// A finished sweep coming back from its blocking thread.
    ResourceSampleReady {
        snapshot: Value,
    },
    /// Look for Agent processes below the live terminal shells.
    AgentIdentityProbeTick,
    AgentIdentityProbeReady {
        observed: Vec<crate::terminal_host::resources::ObservedSessionAgent>,
    },
    /// Wakes the durable automation scheduler to evaluate due occurrences.
    AutomationTick {
        completed: tokio::sync::oneshot::Sender<()>,
    },
    /// A notification or server request emitted by the shared Codex process.
    CodexMessage {
        #[allow(dead_code)]
        message: Value,
    },
    CodexProcessExited {
        reason: String,
    },
    CodexMalformed {
        reason: String,
    },
    /// Whether the transcript of the first conversation leads to the second.
    ConversationLinkRead {
        old: String,
        new: String,
        linked: bool,
    },
    Account(account_requests::AccountCommand),
    Push(push_delivery::PushCommand),
}
