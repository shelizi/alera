use crate::cli_orchestration::OrchestrationCommand;
use crate::terminal_host::protocol::{
    DEFAULT_DETACHED_SESSION_SHUTDOWN_DELAY_SECONDS, DEFAULT_EMPTY_SHUTDOWN_DELAY_SECONDS,
    DEFAULT_SCROLLBACK_BYTES, TERMINAL_HOST_COMMAND,
};
mod agent_profile;
mod ai_assist;
mod automation;
mod mobile;
mod text_source;
mod workspace;

pub use agent_profile::*;
pub use ai_assist::*;
pub use automation::*;
pub use mobile::*;
pub use text_source::*;
pub use workspace::*;

use clap::{Args, Parser, Subcommand, ValueEnum};
/// Top-level CLI, mirroring the Dart `AleraCliCommandRunner`.
#[derive(Debug, Parser)]
#[command(
    name = "alera",
    about = "Alera command line tools.",
    disable_help_subcommand = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Show CLI, host, orchestration, preamble, and skill contract versions.
    Version(VersionCommand),
    /// Run the persistent runtime host sidecar.
    #[command(name = RUNTIME_HOST_COMMAND)]
    RuntimeHost(TerminalHostArgs),
    /// Internal short-lived desktop bootstrap; spawns a detached supervisor.
    #[command(name = crate::runtime_host_supervisor::LAUNCH_COMMAND, hide = true)]
    RuntimeHostLaunch(TerminalHostArgs),
    /// Internal detached Host stdout/stderr and exit-code collector.
    #[command(name = crate::runtime_host_supervisor::SUPERVISE_COMMAND, hide = true)]
    RuntimeHostSupervise(TerminalHostArgs),
    /// Start the automation host from a native user-login entry.
    #[command(name = "automation-host", hide = true)]
    AutomationHost(AutomationHostArgs),
    /// Export the Rust agent descriptor table for Dart consumers.
    #[command(name = "export-agent-descriptors", hide = true)]
    ExportAgentDescriptors,
    /// Forward a lifecycle hook without starting an async runtime.
    #[command(name = "agent-hook-relay", hide = true)]
    AgentHookRelay,
    /// Launch terminal-owned Codex without the shared daemon.
    #[command(name = "agent-codex-launch", hide = true)]
    AgentCodexLaunch {
        #[arg(last = true, allow_hyphen_values = true)]
        arguments: Vec<String>,
    },
    RuntimeProxy,
    /// Run the persistent terminal host sidecar.
    #[command(name = TERMINAL_HOST_COMMAND)]
    TerminalHost(TerminalHostArgs),
    /// Inspect or operate the local Alera runtime profile.
    Runtime(RuntimeCommand),
    /// Read or compare-and-set the reviewed cross-desktop settings projection.
    Settings(DesktopSettingsCommand),
    /// Inspect the existing Runtime Host's agent quota snapshots (read-only).
    Quota(AgentQuotaCommand),

    /// Create, list, update, and remove runtime-owned projects.
    Project(ProjectCommand),
    /// Create, list, tag, relate, and remove runtime-owned workspaces.
    Workspace(WorkspaceCommand),

    /// Manage global workspace tags.
    Tag(TagCommand),

    /// Manage runtime-owned workspace tabs.
    Tab(TabCommand),

    /// Inspect and write live terminal sessions.
    Terminal(TerminalCommand),

    /// Manage SSH targets known by the Home Runtime.
    #[command(name = "ssh-target")]
    SshTarget(SshTargetCommand),

    /// Manage mobile companion access and pairing.
    Mobile(MobileCommand),

    /// Manage runtime-local automations and their runs.
    Automation(AutomationCommand),

    /// Create, inspect, update, remove, reorder, and launch agent profiles.
    #[command(name = "agent-profile")]
    AgentProfile(AgentProfileCommand),
    /// Explicit, read-only AI Commit generation using existing Host settings.
    #[command(name = "ai-assist")]
    AiAssist(AiAssistCommand),
    /// Download one reviewed Classic Whisper model into the local shared store.
    #[command(name="whisper-model-download",hide=true)]
    WhisperModelDownload {
        #[arg(long)]
        model:String,
        #[arg(long)]
        confirm_download:bool,
        #[arg(long)]
        stdin_lease:bool,
    },

    /// Narrow local desktop remote speech configuration. Only an existing Host.
    #[command(name="native-remote-dictation-settings",hide=true)]
    NativeRemoteDictationSettings {
        #[command(flatten)] runtime:RuntimeDirArgs,
        #[arg(long)] save:bool,
    },

    /// Explicit Native credential update using a bounded private stdin frame.
    #[command(name="native-remote-dictation-credential",hide=true)]
    NativeRemoteDictationCredential {
        #[command(flatten)] runtime:RuntimeDirArgs,
        #[arg(long)] confirm_credential:bool,
    },

    /// Reviewed speech-message processing via the existing local Host.
    #[command(name="native-speech-processing",hide=true)]
    NativeSpeechProcessing {
        #[command(flatten)] runtime:RuntimeDirArgs,
        #[arg(long)] confirm_processing:bool,
    },

    /// Explicit reviewed remote audio via the existing local Host.
    #[command(name="native-remote-dictation",hide=true)]
    NativeRemoteDictation {
        #[command(flatten)] runtime:RuntimeDirArgs,
        #[arg(long)] confirm_remote:bool,
    },

    /// Local-only reviewed Whisper PCM transcription, never a remote engine.
    #[command(name="native-local-dictation",hide=true)]
    NativeLocalDictation {
        #[arg(long)] probe:bool,
        #[arg(long)] model:String,
        #[arg(long)] language:Option<String>,
        #[arg(long)] confirm_transcription:bool,
    },
    #[cfg(all(debug_assertions,feature="isolated-host-conformance"))]
    #[command(name="native-local-dictation-fixture",hide=true)]
    NativeLocalDictationFixture {
        #[arg(long)] probe:bool,
        #[arg(long)] model:String,
    },

    // Loopback-only synthetic transfer; not compiled into production.
    #[cfg(all(debug_assertions,feature="isolated-host-conformance"))]
    #[command(name="whisper-model-fixture-download",hide=true)]
    WhisperModelFixtureDownload {
        #[arg(long)] model:String,
        #[arg(long)] fixture_root:std::path::PathBuf,
        #[arg(long)] port:u16,
    },

    /// Inter-agent orchestration: messaging, task DAG, dispatch, gates, coordinator.
    Orchestration(OrchestrationCommand),
    /// Expose authorized Alera capabilities over MCP stdio to local agents.
    Mcp(McpCommand),
    /// Private, Host-authenticated UI-event relay for Alera Native GPUI.
    #[command(name = "native-ui-bridge", hide = true)]
    NativeUiBridge(NativeUiBridgeCommand),
    /// Private named Management Agent relay for the local native desktop.
    #[command(name = "native-management-bridge", hide = true)]
    NativeManagementBridge(RuntimeDirArgs),
    /// Private multiplexed read/control RPC relay for the local native desktop.
    #[command(name = "native-rpc-bridge", hide = true)]
    NativeRpcBridge(RuntimeDirArgs),
}

#[derive(Debug, Args)]
pub struct NativeUiBridgeCommand {
    #[command(flatten)]
    pub runtime: RuntimeDirArgs,
    #[arg(long = "window-id", value_name = "id")]
    pub window_id: String,
}

#[derive(Debug, Args)]
pub struct McpCommand {
    #[command(flatten)]
    pub runtime: RuntimeDirArgs,
    #[command(subcommand)]
    pub action: McpAction,
}

#[derive(Debug, Subcommand)]
pub enum McpAction {
    /// Serve newline-delimited MCP JSON-RPC on stdin/stdout (no network listener).
    Serve,
    /// Dedicated ACP management MCP; requires a live Host-issued capability.
    #[command(name="serve-management",hide=true)]
    ServeManagement,
    /// Print the staged Remote MCP tool catalog; does not enable remote access.
    RemoteTools,
}

#[derive(Debug, Args)]
pub struct TerminalCommand {
    #[command(flatten)]
    pub runtime: RuntimeDirArgs,
    #[command(flatten)]
    pub output: OutputArgs,
    /// Only connect to an already-running runtime host; never auto-start one.
    #[arg(long = "no-start", default_value_t = false)]
    pub no_start: bool,
    #[command(subcommand)]
    pub action: TerminalAction,
}

#[derive(Debug, Subcommand)]
pub enum TerminalAction {
    /// Long-lived authenticated Host event transport for the native GPUI app.
    /// JSON commands/events are exchanged on stdin/stdout; never starts Host.
    Stream,
    /// List registered Host workspaces without starting the Host.
    Workspaces,
    /// Create a new Runtime Host terminal in an existing Workspace.
    Create(TerminalCreateArgs),
    /// Explicitly launch an installed Agent inside a Host-owned terminal Tab.
    /// No saved Agent Profile is required; requires --no-start.
    CreateAgent(TerminalCreateAgentArgs),
    /// Resize an existing Host terminal without claiming mobile driver lease.
    Resize(TerminalResizeArgs),
    /// List live terminal sessions.
    List(crate::cli_orchestration::OrchestrationTerminalListArgs),
    /// Show one terminal session.
    Show(crate::cli_orchestration::OrchestrationTerminalShowArgs),
    /// Wait for a terminal lifecycle state.
    Wait(crate::cli_orchestration::OrchestrationTerminalWaitArgs),
    /// List or remove stopped terminal sessions.
    Prune(crate::cli_orchestration::OrchestrationTerminalPruneArgs),
    /// Read retained terminal output, optionally from an incremental cursor.
    Read(TerminalReadArgs),
    /// Write text, a file, or stdin to a terminal.
    Write(TerminalWriteArgs),
    /// Local desktop-only lifecycle action on an exact live Agent.
    #[command(name = "control-agent-verified")]
    ControlAgentVerified(TerminalControlAgentArgs),
    /// Explicitly close an exact existing Host terminal tab (agent or shell).
    #[command(name = "close-verified")]
    CloseVerified(TerminalCloseVerifiedArgs),
    /// Explicit consent-gated, local-only historical Agent search.
    #[command(name = "history-search")]
    HistorySearch(TerminalHistorySearchArgs),
    /// Explicit, local-only exact native UUID resume into a new Host Agent Tab.
    #[command(name = "history-resume")]
    HistoryResume(TerminalHistoryResumeArgs),
    /// Read-only lookup of an already resumed native Session Tab; no PTY.
    #[command(name = "history-locate")]
    HistoryLocate(TerminalHistoryLocateArgs),
    /// Local read-only paged user/assistant messages from a recovered native Tab.
    #[command(name = "history-messages")]
    HistoryMessages(TerminalHistoryMessagesArgs),
    /// Generate or regenerate a selected Host-owned Agent report summary.
    #[command(name = "context-summarize")]
    ContextSummarize(TerminalContextSummarizeArgs),
    /// Clear only the local Agent search cache, never native transcripts.
    #[command(name = "history-clear")]
    HistoryClear,
    /// Attach an interactive native terminal client to an existing session.
    Attach(TerminalAttachArgs),
    /// Read-only identity preflight for an existing Host console.
    ExternalAttachTarget(TerminalExternalAttachTargetArgs),
    /// Attach without starting a Host or accepting a replaced PTY.
    AttachVerified(TerminalVerifiedAttachArgs),
}

#[derive(Debug, Args)]
pub struct TerminalCreateArgs {
    /// Host Workspace ID only; a filesystem path is not accepted.
    #[arg(long = "workspace-id")]
    pub workspace_id: String,
    /// Only initialize a workspace with no persisted tabs.
    #[arg(long = "if-empty")]
    pub if_empty: bool,
    /// Desktop-only Windows shell preference: auto or an exact local pwsh.exe.
    #[arg(long = "desktop-shell")]
    pub desktop_shell: Option<String>,
}

#[derive(Debug, Args)]
pub struct TerminalCreateAgentArgs {
    #[arg(long = "workspace-id")]
    pub workspace_id: String,
    #[arg(long = "agent-id")]
    pub agent_id: String,
    /// Executable path selected by Native's local Agent detector (not shell text).
    #[arg(long = "executable-path")]
    pub executable_path: String,
}

#[derive(Debug, Args)]
pub struct TerminalResizeArgs {
    #[arg(long)]
    pub handle: String,
    #[arg(long)]
    pub cols: u16,
    #[arg(long)]
    pub rows: u16,
}

#[derive(Debug, Args)]
pub struct TerminalReadArgs {
    #[arg(long)]
    pub handle: String,
    #[arg(long)]
    pub cursor: Option<u64>,
    #[arg(long = "max-bytes", default_value_t = 65_536)]
    pub max_bytes: u64,
}

#[derive(Debug, Args)]
pub struct TerminalWriteArgs {
    #[arg(long)]
    pub handle: String,
    /// For global Agent steering, enforce both current Host owners atomically.
    #[arg(long = "expected-workspace-id", requires = "expected_tab_id")]
    pub expected_workspace_id: Option<String>,
    #[arg(long = "expected-tab-id", requires = "expected_workspace_id")]
    pub expected_tab_id: Option<String>,
    #[arg(long, conflicts_with_all = ["file", "stdin"])]
    pub text: Option<String>,
    #[arg(long, conflicts_with_all = ["text", "stdin"])]
    pub file: Option<String>,
    #[arg(long, conflicts_with_all = ["text", "file"])]
    pub stdin: bool,
    #[arg(long, conflicts_with = "submit")]
    pub enter: bool,
    /// Submit to an interactive TUI using bracketed paste and a delayed Enter.
    #[arg(long, conflicts_with = "enter")]
    pub submit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum VerifiedAgentControlAction {
    Interrupt,
    Terminate,
}

#[derive(Debug, Args)]
pub struct TerminalControlAgentArgs {
    #[arg(long)]
    pub handle: String,
    #[arg(long = "expected-workspace-id")]
    pub expected_workspace_id: String,
    #[arg(long = "expected-tab-id")]
    pub expected_tab_id: String,
    #[arg(long, value_enum)]
    pub action: VerifiedAgentControlAction,
    /// Explicit acknowledgment that termination removes the Host Session.
    #[arg(long, default_value_t = false)]
    pub confirm_terminate: bool,
}

#[derive(Debug, Args)]
pub struct TerminalCloseVerifiedArgs {
    #[arg(long)]
    pub handle: String,
    #[arg(long)]
    pub expected_workspace_id: String,
    #[arg(long)]
    pub expected_tab_id: String,
    #[arg(long)]
    pub confirm_close: bool,
    /// Read-only busy-session inspection; never terminates a PTY.
    #[arg(long, conflicts_with = "confirm_close")]
    pub inspect_only: bool,
}

#[derive(Debug, Args)]
pub struct TerminalHistorySearchArgs {
    /// Search query read from stdin, never from a process-visible argument.
    #[arg(long, default_value_t = false)]
    pub stdin: bool,
    #[arg(long = "consent-index-user-text", default_value_t = false)]
    pub consent: bool,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long = "project-id")]
    pub project_id: Option<String>,
    #[arg(long = "workspace-id")]
    pub workspace_id: Option<String>,
    #[arg(long = "account-id")]
    pub account_id: Option<String>,
    #[arg(long = "max-results", default_value_t = 30)]
    pub max_results: usize,
}

#[derive(Debug, Args)]
pub struct TerminalHistoryResumeArgs {
    #[arg(long)]
    pub provider: String,
    #[arg(long = "account-id")]
    pub account_id: String,
    #[arg(long = "project-id")]
    pub project_id: String,
    #[arg(long = "workspace-id")]
    pub workspace_id: String,
    #[arg(long = "session-id")]
    pub session_id: String,
    #[arg(long = "profile-id")]
    pub profile_id: String,
    #[arg(long = "client-mutation-id")]
    pub client_mutation_id: String,
    #[arg(long = "confirm-account", default_value_t = false)]
    pub confirm_account: bool,
    #[arg(long = "confirm-resume", default_value_t = false)]
    pub confirm_resume: bool,
}

#[derive(Debug, Args)]
pub struct TerminalHistoryLocateArgs {
    #[arg(long)]
    pub provider: String,
    #[arg(long = "account-id")]
    pub account_id: String,
    #[arg(long = "project-id")]
    pub project_id: String,
    #[arg(long = "workspace-id")]
    pub workspace_id: String,
    #[arg(long = "session-id")]
    pub session_id: String,
}

#[derive(Debug, Args)]
pub struct TerminalContextSummarizeArgs {
    #[arg(long = "workspace-id")]
    pub workspace_id: String,
    #[arg(long = "tab-id")]
    pub tab_id: String,
    #[arg(long = "session-id")]
    pub session_id: String,
    #[arg(long = "conversation-id")]
    pub conversation_id: String,
    #[arg(long = "report-at", conflicts_with = "overall")]
    pub report_at: Option<String>,
    #[arg(long)]
    pub overall: bool,
    #[arg(long = "confirm-summary")]
    pub confirm_summary: bool,
}

#[derive(Debug, Args)]
pub struct TerminalHistoryMessagesArgs {
    /// Only a saved and Host-verified original resumed Agent Tab is accepted.
    #[arg(long = "workspace-id")]
    pub workspace_id: String,
    #[arg(long = "tab-id")]
    pub tab_id: String,
    #[arg(long = "before")]
    pub before: Option<u64>,
    #[arg(long = "max-messages", default_value_t = 30)]
    pub max_messages: usize,
    /// Explicit human action; no ambient or periodic private transcript reads.
    #[arg(long = "confirm-read", default_value_t = false)]
    pub confirm_read: bool,
}

#[derive(Debug, Args)]
pub struct TerminalExternalAttachTargetArgs {
    #[arg(long)]
    pub handle: String,
    #[arg(long)]
    pub expected_workspace_id: String,
    #[arg(long)]
    pub expected_tab_id: String,
}

#[derive(Debug, Args)]
pub struct TerminalVerifiedAttachArgs {
    #[command(flatten)]
    pub target: TerminalExternalAttachTargetArgs,
    #[arg(long)]
    pub expected_pty_instance: String,
}

#[derive(Debug, Args)]
pub struct TerminalAttachArgs {
    /// Existing terminal session handle.
    #[arg(long)]
    pub handle: String,

    /// Optional file touched after the session has been read successfully.
    #[arg(long = "ready-file", value_name = "path")]
    pub ready_file: Option<String>,

    /// Poll interval used to read output from the runtime host.
    #[arg(
        long = "poll-ms",
        default_value_t = 50,
        value_parser = clap::value_parser!(u64).range(20..2_000),
    )]
    pub poll_ms: u64,

    /// Maximum output bytes returned by one host read.
    #[arg(
        long = "max-bytes",
        default_value_t = 65_536,
        value_parser = clap::value_parser!(u64).range(1..)
    )]
    pub max_bytes: u64,
}

#[derive(Debug, Args)]
pub struct VersionCommand {
    #[command(flatten)]
    pub runtime: RuntimeDirArgs,
    #[command(flatten)]
    pub output: OutputArgs,
}

/// Arguments for `alera runtime-host` and `alera terminal-host`. Names and
/// defaults match the Dart launcher so the app can keep using the same sidecar.
#[derive(Debug, Args)]
pub struct TerminalHostArgs {
    /// Directory used for host control and terminal checkpoints.
    #[arg(long = "runtime-dir", value_name = "path")]
    pub runtime_dir: String,

    /// JSON file where the host publishes its socket metadata.
    #[arg(long = "control-file", value_name = "path")]
    pub control_file: String,

    /// Shared authentication token expected by the host.
    #[arg(long = "token", value_name = "token")]
    pub token: String,

    /// Seconds to keep an empty host alive after the app disconnects.
    #[arg(
        long = "empty-shutdown-delay-seconds",
        value_name = "seconds",
        default_value_t = DEFAULT_EMPTY_SHUTDOWN_DELAY_SECONDS,
        value_parser = clap::value_parser!(u64).range(1..),
    )]
    pub empty_shutdown_delay_seconds: u64,

    /// Seconds to keep detached running terminal sessions alive after the app disconnects.
    #[arg(
        long = "detached-session-shutdown-delay-seconds",
        value_name = "seconds",
        default_value_t = DEFAULT_DETACHED_SESSION_SHUTDOWN_DELAY_SECONDS,
        value_parser = clap::value_parser!(u64).range(1..),
    )]
    pub detached_session_shutdown_delay_seconds: u64,

    /// Maximum host-side output bytes retained per terminal session.
    #[arg(
        long = "scrollback-bytes",
        value_name = "bytes",
        default_value_t = DEFAULT_SCROLLBACK_BYTES,
        value_parser = clap::value_parser!(u64).range(1..),
    )]
    pub scrollback_bytes: u64,

    /// Maximum bytes replayed into a client emulator after attach.
    #[arg(
        long = "restore-snapshot-bytes",
        value_name = "bytes",
        value_parser = clap::value_parser!(u64).range(1..),
        hide = true,
    )]
    pub restore_snapshot_bytes: Option<u64>,

    /// Whether new terminal sessions use the platform login shell.
    #[arg(long = "login-shell", value_name = "bool", hide = true)]
    pub login_shell: Option<bool>,

    /// Keep the runtime alive until an explicit shutdown request.
    #[arg(long)]
    pub persistent: bool,

    /// Log level for the host log file. ALERA_HOST_LOG overrides it.
    #[arg(long = "log-level", value_name = "level", default_value = "info")]
    pub log_level: String,

    /// Send crashes to Sentry. Off unless the user opted in.
    #[arg(long = "crash-reporting")]
    pub crash_reporting: bool,

    /// PID of the exact runtime owner this intentional handoff replaces.
    #[arg(
        long = "handoff-owner-pid",
        value_name = "pid",
        requires = "handoff_owner_start_marker",
        hide = true
    )]
    pub handoff_owner_pid: Option<u32>,

    /// Process start marker of the exact runtime owner this handoff replaces.
    #[arg(
        long = "handoff-owner-start-marker",
        value_name = "marker",
        requires = "handoff_owner_pid",
        hide = true
    )]
    pub handoff_owner_start_marker: Option<u64>,
}

#[derive(Debug, Args)]
pub struct AutomationHostArgs {
    /// Runtime profile directory used by the automation host.
    #[arg(long = "runtime-dir", value_name = "path")]
    pub runtime_dir: String,
}

#[derive(Debug, Args, Clone)]
pub struct RuntimeDirArgs {
    /// Runtime profile directory. Defaults to ALERA_RUNTIME_DIR or ~/.alera/runtime.
    #[arg(long = "runtime-dir", value_name = "path")]
    pub runtime_dir: Option<String>,
}

#[derive(Debug, Args)]
pub struct OutputArgs {
    /// Print machine-readable JSON.
    #[arg(long = "json")]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct AgentQuotaCommand {
    #[command(flatten)]
    pub runtime: RuntimeDirArgs,
    #[command(flatten)]
    pub output: OutputArgs,
    /// Required: never start a Host or a provider CLI from Native's bridge.
    #[arg(long = "no-start", default_value_t = false)]
    pub no_start: bool,
    #[command(subcommand)]
    pub action: AgentQuotaAction,
}

#[derive(Debug, Subcommand)]
pub enum AgentQuotaAction {
    /// Read the existing Runtime Host's resource monitor without starting it.
    Resources {
        #[arg(long)]
        app_pid: std::num::NonZeroU32,
        #[arg(long)]
        app_creation: Option<std::num::NonZeroU64>,
        #[arg(long)]
        expanded: bool,
    },
    /// Read the same Host-owned snapshot used by Classic's status bar.
    Snapshot {
        #[arg(long)]
        force_refresh: bool,
        #[arg(long)]
        provider: Option<String>,
        #[arg(long, requires = "provider")]
        account_id: Option<String>,
    },
    /// Read a bounded, aggregated Host-owned usage summary; never starts Host.
    Usage {
        /// Only the last 7, 30 or 90 days, including today.
        #[arg(long, default_value_t = 7)]
        days: u8,
    },
    /// Return a secret-free projection of Host quota provider ordering.
    Config,
}

#[derive(Debug, Args)]
pub struct DesktopSettingsCommand {
    #[command(flatten)]
    pub runtime: RuntimeDirArgs,
    #[command(flatten)]
    pub output: OutputArgs,
    #[arg(long = "no-start", default_value_t = false)]
    pub no_start: bool,
    #[command(subcommand)]
    pub action: DesktopSettingsAction,
}

#[derive(Debug, Subcommand)]
pub enum DesktopSettingsAction {
    Get,
    /// Read only private cloud settings from the existing Host.
    PrivateCloudGet,
    /// Save a private server origin, disabling prior consent.
    PrivateCloudSetOrigin {
        #[arg(long)]
        origin: String,
    },
    /// Explicitly toggle consent for the observed active server.
    PrivateCloudSetEnabled {
        #[arg(long)]
        expected_origin: String,
        #[arg(long, action = clap::ArgAction::Set)]
        enabled: bool,
    },
    /// Begin a browser sign-in on the opted-in private server.
    PrivateCloudSignIn {
        #[arg(long, value_parser = ["google", "github"])]
        provider: String,
    },
    /// Local private account sign-in. Read credentials as bounded JSON on stdin.
    PrivateCloudSignInLocal {
        #[arg(long)]
        stdin: bool,
    },
    /// Review or apply private preference differences via the existing Host.
    PrivateCloudPreferences {
        #[arg(long,value_parser=["review","history","apply","retry","bots-review","bots-history","bots-apply","bots-retry"])]
        action: String,
        #[arg(long)]
        stdin: bool,
    },
    PrivateCloudSignOut,
    PrivateCloudCancelSignIn,
    /// Read only the two sidebar sort modes and their stable ID order.
    SidebarOrderGet,
    /// Update one sidebar sort mode in the shared Host preferences.
    SidebarSortSet {
        #[arg(long)]
        kind: String,
        #[arg(long)]
        mode: String,
    },
    /// Rearrange one registered sidebar entry in shared Host prefs.
    SidebarOrderMove {
        #[arg(long)]
        kind: String,
        #[arg(long)]
        source_id: String,
        #[arg(long)]
        target_id: String,
        /// JSON array of the visible sibling IDs, bounded and validated.
        #[arg(long)]
        visible_order: String,
    },
    /// Read only Host-enabled Agent Hook switches (no Runtime settings,
    /// AI Assist data, provider credentials or change authority).
    AgentHooksGet,
    /// Read the existing Host's workspace storage root and revision only.
    WorkspaceDirectoryGet,
    /// Local desktop review of mobile language navigation approval; bounded JSON on stdin.
    MobileLanguageApproval {
        #[arg(long, value_parser = ["snapshot", "review", "apply"])]
        operation: String,
    },
    /// Re-read the existing Host login-shell environment; never return environment values.
    ShellEnvironmentReload,
    /// Read local identity and disabled cloud-push policy; no cloud access.
    AccountStatus,
    /// Read existing Host local gateway, paired devices and pending offers.
    MobileStatus,
    /// Review and pause/resume existing local automation definitions.
    Automations {
        #[arg(long, value_parser = ["list","show","pause","pauseCancel","resume","save","approve","runNow","cancelRun","resumeWaiting","extendWaiting","trash","restore","export","inspectImport","import","agentPolicy","projectPolicy","saveAgentPolicy","saveProjectPolicy"])] operation: String,
        #[arg(long)] id: Option<String>,
        #[arg(long)] revision: Option<i64>,
        #[arg(long)] updated: Option<String>,
        #[arg(long)] include_trashed: bool,
    },
    /// Read or edit the shared Claude quota and environment-variable names.
    QuotaSettings {
        #[arg(long)] edit: bool,
    },
    /// Install one fixed Alera skill via the existing local Host.
    SkillInstall {
        #[arg(long, value_parser = ["cli","orchestration","agentProfiles"])] skill: String,
        #[arg(long, value_parser = ["auto","npx","bunx"])] runner: String,
    },
    /// Native local SSH target management using the existing Runtime Host.
    RemoteHosts {
        #[arg(long, value_parser = ["list","save","remove","plan","bootstrap","cancel"])]
        operation: String,
    },
    /// Change only the reviewed gateway's enabled state.
    MobileGatewaySet {
        #[arg(long)]
        expected: String,
        #[arg(long, action = clap::ArgAction::Set)]
        enabled: bool,
    },
    /// Configure local connection mode and interface with Host validation.
    MobileGatewayConfigure {
        #[arg(long)] expected: String,
        #[arg(long, value_parser = ["loopback", "lan", "tailscale", "netbird", "manual"])] mode: String,
        #[arg(long)] host: Option<String>,
        #[arg(long)] port: u16,
        #[arg(long, value_parser = ["ip", "dns", "interface"])] netbird: String,
    },
    /// Generate a one-time local pairing grant, for the Native desktop pipe.
    MobilePairingCreate {
        #[arg(long)] expected: String,
        #[arg(long)] name: Option<String>,
        #[arg(long)] endpoint: Option<String>,
        #[arg(long)] minutes: u16,
    },
    /// Manage one reviewed local device or offer.
    MobileDeviceAction {
        #[arg(long, value_parser = ["cancel", "revoke", "delete", "rename"])]
        action: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        name: Option<String>,
    },
    /// Apply the owner's existing inactivity policy without closing tabs or processes.
    AutoArchiveIdle {
        #[arg(long)]
        expected_days: i64,
        #[arg(long)]
        workspace_ids: String,
    },
    /// Clean desktop quit; never stops a persistent Host.
    RuntimeQuit {
        /// Only supplied after confirming the exact busy Host instance.
        #[arg(long)]
        force_instance: Option<String>,
    },
    /// Change the root used for future linked workspaces (JSON string or null).
    WorkspaceDirectorySet {
        #[arg(long)]
        expected_revision: i64,
        #[arg(long)]
        value: String,
    },
    /// Compare-and-set one Hook provider using the already-running Host's
    /// atomic runtimeSettings expectedRevision; never submit a full Settings
    /// object or permit an unobserved toggle.
    AgentHooksCas {
        #[arg(long)]
        agent_id: String,
        #[arg(long)]
        expected_revision: i64,
        #[arg(long, action = clap::ArgAction::Set)]
        expected_enabled: bool,
        #[arg(long, action = clap::ArgAction::Set)]
        enabled: bool,
    },
    /// Resolve exactly one registered Host project/worktree to its Git favorites.
    FavoritesGet {
        #[arg(long)]
        root_path: String,
    },
    /// Import old Native per-workspace favorites only when Host scope is absent.
    FavoritesSeed {
        #[arg(long)]
        root_path: String,
        /// JSON array of branch names (no Git commands or repository mutation).
        #[arg(long)]
        branches: String,
    },
    /// Compare and set one Host-resolved repository's favorite branches.
    FavoritesSet {
        #[arg(long)]
        root_path: String,
        #[arg(long)]
        expected: String,
        #[arg(long)]
        value: String,
    },
    /// Resolve the actual Git repository containing a Workspace-relative directory.
    FavoritesScopedGet {
        #[arg(long)]
        root_path: String,
        #[arg(long)]
        directory: String,
    },
    /// CAS only the reviewed repository identity inside the registered Workspace.
    FavoritesScopedSet {
        #[arg(long)]
        root_path: String,
        #[arg(long)]
        directory: String,
        #[arg(long)]
        expected_scope: String,
        #[arg(long)]
        expected: String,
        #[arg(long)]
        value: String,
    },
    /// Publish Native's local Agent executable overrides to the existing Host.
    /// The bounded JSON map is supplied on stdin, never the command line.
    PublishAgentExecutables {
        #[arg(long)]
        stdin: bool,
    },
    /// One-time upgrade of Native's former local Agent Profile preference.
    MigrateProfile {
        #[arg(long)]
        profile_id: Option<String>,
    },
    /// Import the previous Native Explorer preferences only if Rust has none.
    MigrateExplorer {
        #[arg(long, action = clap::ArgAction::Set)]
        show_hidden: bool,
        #[arg(long, action = clap::ArgAction::Set)]
        show_ignored: bool,
    },
    /// Import the previous Native-only two-row Tab preference if Rust has none.
    MigrateTwoRow {
        #[arg(long, action = clap::ArgAction::Set)]
        enabled: bool,
    },
    /// Read only pinned/revision/session metadata for one Host workspace.
    PinList {
        #[arg(long)]
        workspace_id: String,
        #[arg(long)]
        include_titles: bool,
        #[arg(long)]
        include_title_generation: bool,
    },
    /// Queue a title using the existing Host AI Assist provider.
    TitleGenerate {
        #[arg(long)]
        workspace_id: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        terminal_session_id: String,
        #[arg(long)]
        expected_title_guard: String,
    },
    /// Give up the name the user gave to a Host Terminal tab.
    TitleAutomatic {
        #[arg(long)]
        id: String,
    },
    /// Rename a live Host Terminal tab with its exact persisted revision.
    TitleSet {
        #[arg(long)]
        workspace_id: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        expected_updated_at: String,
        #[arg(long)]
        expected_terminal_session_id: String,
        /// Read the new title from stdin, never a process argument.
        #[arg(long)]
        stdin: bool,
    },
    /// Compare-and-set a Host Terminal pin; never accept an entire payload.
    PinSet {
        #[arg(long)]
        workspace_id: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        expected_updated_at: String,
        #[arg(long, action = clap::ArgAction::Set)]
        expected_pinned: bool,
        #[arg(long, action = clap::ArgAction::Set)]
        pinned: bool,
        #[arg(long)]
        expected_terminal_session_id: String,
    },
    Set {
        #[arg(long)]
        path: String,
        #[arg(long)]
        expected: String,
        #[arg(long)]
        value: String,
    },
}

#[derive(Debug, Args)]
pub struct RuntimeCommand {
    #[command(flatten)]
    pub runtime: RuntimeDirArgs,
    #[command(flatten)]
    pub output: OutputArgs,
    #[command(subcommand)]
    pub action: RuntimeAction,
}

#[derive(Debug, Subcommand)]
pub enum RuntimeAction {
    /// Show runtime database and profile status.
    Status,
    /// Start a persistent runtime host in the background.
    Start,
    /// Stop the running runtime host.
    Stop(RuntimeStopArgs),
    /// Delete runtime state so the next start creates a clean profile.
    Clear(RuntimeClearArgs),
    /// Inspect or change runtime-owned agent integrations.
    Agents(RuntimeAgentsCommand),
    /// Read or configure host-owned cross-account history sharing.
    HistorySync(RuntimeHistorySyncCommand),
    /// Register Antigravity account labels on the existing Host (no OAuth or login).
    AgyAccounts(RuntimeAgyAccountsCommand),
    /// Identify the current OS user without starting a Runtime Host.
    OsIdentity,
    /// Configure the private cloud origin for this desktop runtime profile.
    CloudServer {
        #[command(subcommand)]
        action: CloudServerAction,
    },
}

#[derive(Debug, Subcommand)]
pub enum CloudServerAction {
    /// Show the configured origin for the next Runtime Host start.
    Show,
    /// Save an HTTPS origin. Does not start or enable the cloud relay.
    Set { origin: String },
    /// Clear the profile override. Does not enable the official cloud.
    Reset,
    /// Enable the observed active private origin on a running Host.
    Enable {
        #[arg(long)]
        expected_origin: String,
    },
    /// Disable the observed active private origin on a running Host.
    Disable {
        #[arg(long)]
        expected_origin: String,
    },
}

#[derive(Debug, Args)]
pub struct RuntimeAgyAccountsCommand {
    #[command(subcommand)]
    pub action: RuntimeAgyAccountsAction,
}

#[derive(Debug, Subcommand)]
pub enum RuntimeAgyAccountsAction {
    /// Read registered Google account labels and identity isolation capabilities.
    Get,
    /// Register or rename an account; does not sign in or update credentials.
    Upsert {
        #[arg(long)]
        account_id: String,
        #[arg(long)]
        alias: String,
        #[arg(long)]
        expected_revision: i64,
    },
    /// Remove a registration and its history group assignment, not any native files.
    Remove {
        #[arg(long)]
        account_id: String,
        #[arg(long)]
        expected_revision: i64,
    },
    /// Bind a registered AGY account to an existing loopback public-key SSH target.
    Bind {
        #[arg(long)]
        account_id: String,
        #[arg(long)]
        ssh_target_id: String,
        #[arg(long)]
        expected_revision: i64,
    },
    /// Remove only the paired independent OS-user route; keep the account label.
    Unbind {
        #[arg(long)]
        account_id: String,
        #[arg(long)]
        expected_revision: i64,
    },
}

#[derive(Debug, Args)]
pub struct RuntimeHistorySyncCommand {
    #[command(subcommand)]
    pub action: RuntimeHistorySyncAction,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum RuntimeHistorySyncModeArg {
    All,
    Separate,
    Groups,
}

#[derive(Debug, Subcommand)]
pub enum RuntimeHistorySyncAction {
    /// Read the shared Host policy, accounts, and revision; never start a Host.
    Get,
    /// Change the sharing mode with optimistic Host revision checking.
    SetMode {
        #[arg(long)]
        mode: RuntimeHistorySyncModeArg,
        #[arg(long)]
        expected_revision: i64,
    },
    /// Assign/remove one account's sync group (blank removes it).
    SetGroup {
        #[arg(long)]
        provider: String,
        #[arg(long)]
        account_id: String,
        #[arg(long)]
        group_name: String,
        #[arg(long)]
        expected_revision: i64,
    },
}

#[derive(Debug, Args)]
pub struct RuntimeStopArgs {
    /// Stop even when terminals or background jobs are active.
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct RuntimeClearArgs {
    /// Stop a live host and terminate active terminals, agents, and jobs before clearing.
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct RuntimeAgentsCommand {
    #[command(subcommand)]
    pub action: RuntimeAgentsAction,
}

#[derive(Debug, Subcommand)]
pub enum RuntimeAgentsAction {
    /// Show enabled runtime agent integrations.
    Status,
    /// Enable one or more agent integrations.
    Enable(RuntimeAgentsChangeArgs),
    /// Disable one or more agent integrations.
    Disable(RuntimeAgentsChangeArgs),
}

#[derive(Debug, Args)]
pub struct RuntimeAgentsChangeArgs {
    /// Agent keys: codex, claude, copilot, cursor, agy, opencode, opencode2, pi, amp, grok, devin, fx, vibe.
    #[arg(value_name = "agent", required_unless_present = "all")]
    pub agents: Vec<String>,

    /// Apply the change to every supported agent.
    #[arg(long, conflicts_with = "agents")]
    pub all: bool,
}

#[derive(Debug, Args)]
pub struct ProjectCommand {
    #[command(flatten)]
    pub runtime: RuntimeDirArgs,
    #[command(flatten)]
    pub output: OutputArgs,
    #[command(subcommand)]
    pub action: ProjectAction,
}

#[derive(Debug, Subcommand)]
pub enum ProjectAction {
    /// List all projects.
    List,
    /// Register a local project path.
    Add(ProjectAddArgs),
    /// Rename a registered project without changing its repository path.
    Rename(ProjectRenameArgs),
    /// Read existing shared project settings, or defaults if not configured.
    ConfigShow(IdArgs),
    /// Read effective config plus its actual source (UI override, alera.toml or defaults).
    ConfigEffective(IdArgs),
    /// Delete only the Host UI override; fall back to alera.toml or defaults.
    ConfigClear(IdArgs),
    /// Replace the shared project settings with validated JSON.
    ConfigSet(ProjectConfigSetArgs),
    /// Preview Classic Host project removal impact before confirmation.
    RemovePreview(IdArgs),
    /// Remove a project and runtime-owned child records.
    Remove(IdArgs),
}

#[derive(Debug, Args)]
pub struct ProjectConfigSetArgs {
    #[arg(long)]
    pub id: String,
    /// JSON text, or "-" to read a bounded JSON document securely from stdin.
    #[arg(long = "config-json", allow_hyphen_values = true)]
    pub config_json: String,
}

#[derive(Debug, Args)]
pub struct ProjectRenameArgs {
    #[arg(long)]
    pub id: String,
    #[arg(long)]
    pub name: String,
}

#[derive(Debug, Args)]
pub struct ProjectAddArgs {
    #[arg(long)]
    pub id: Option<String>,
    #[arg(long)]
    pub name: String,
    #[arg(long = "repo-path")]
    pub repo_path: String,
    #[arg(long, value_enum, default_value_t = ProjectKindArg::GitRepository)]
    pub kind: ProjectKindArg,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ProjectKindArg {
    GitRepository,
    Folder,
}

#[derive(Debug, Args)]
pub struct TagCommand {
    #[command(flatten)]
    pub runtime: RuntimeDirArgs,
    #[command(flatten)]
    pub output: OutputArgs,
    #[command(subcommand)]
    pub action: TagAction,
}

#[derive(Debug, Subcommand)]
pub enum TagAction {
    List,
    /// Create a new named shared tag, refusing a case-insensitive duplicate.
    Create(TagCreateArgs),
    Upsert(TagUpsertArgs),
    Remove(IdArgs),
}

#[derive(Debug, Args)]
pub struct TagCreateArgs {
    #[arg(long)]
    pub name: String,
}

#[derive(Debug, Args)]
pub struct TagUpsertArgs {
    #[arg(long)]
    pub id: Option<String>,
    #[arg(long)]
    pub name: String,
    #[arg(long)]
    pub color: Option<String>,
}

#[derive(Debug, Args)]
pub struct TabCommand {
    #[command(flatten)]
    pub runtime: RuntimeDirArgs,
    #[command(flatten)]
    pub output: OutputArgs,
    #[command(subcommand)]
    pub action: TabAction,
}

#[derive(Debug, Subcommand)]
pub enum TabAction {
    List(WorkspaceIdArgs),
    Create(TabCreateArgs),
    Remove(IdArgs),
}

#[derive(Debug, Args)]
pub struct TabCreateArgs {
    #[arg(long = "workspace-id")]
    pub workspace_id: String,
    #[arg(long)]
    pub title: String,
    #[arg(long, default_value = "terminal")]
    pub kind: String,
    /// Initial command executed in the terminal after the shell starts
    /// (terminal tabs only), e.g. an agent CLI like "claude".
    #[arg(long, value_name = "text")]
    pub command: Option<String>,
    /// Start the terminal session as soon as the tab is created, even
    /// before it becomes visible in the app.
    #[arg(long)]
    pub spawn: bool,
}

#[derive(Debug, Args)]
pub struct SshTargetCommand {
    #[command(flatten)]
    pub runtime: RuntimeDirArgs,
    #[command(flatten)]
    pub output: OutputArgs,
    #[command(subcommand)]
    pub action: SshTargetAction,
}

#[derive(Debug, Subcommand)]
pub enum SshTargetAction {
    List,
    Add(SshTargetAddArgs),
    Remove(IdArgs),
    Status(SshTargetStatusArgs),
    BootstrapPlan(SshTargetBootstrapPlanArgs),
    Bootstrap(SshTargetBootstrapArgs),
    BootstrapCancel(IdArgs),
}

#[derive(Debug, Args)]
pub struct SshTargetAddArgs {
    #[arg(long)]
    pub id: Option<String>,
    #[arg(long)]
    pub alias: String,
    #[arg(long)]
    pub host: String,
    #[arg(long, default_value_t = 22)]
    pub port: i64,
    #[arg(long)]
    pub username: String,
    #[arg(long)]
    pub platform: Option<String>,
    #[arg(long)]
    pub arch: Option<String>,
    #[arg(long = "auth", value_enum, default_value_t = SshAuthKindArg::Agent)]
    pub auth_kind: SshAuthKindArg,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum SshAuthKindArg {
    Password,
    Key,
    Agent,
}

#[derive(Debug, Args)]
pub struct SshTargetStatusArgs {
    #[arg(long)]
    pub id: Option<String>,
}

#[derive(Debug, Args)]
pub struct SshTargetBootstrapPlanArgs {
    #[arg(long)]
    pub id: String,
    #[arg(long)]
    pub channel: Option<String>,
    #[arg(long)]
    pub version: Option<String>,
    #[arg(long = "install-dir")]
    pub install_dir: Option<String>,
    #[arg(long)]
    pub platform: Option<String>,
    #[arg(long)]
    pub arch: Option<String>,
    #[arg(long = "archive-url")]
    pub archive_url: Option<String>,
    #[arg(long = "archive-path")]
    pub archive_path: Option<String>,
    #[arg(long = "artifact-path")]
    pub artifact_path: Option<String>,
    #[arg(long = "manifest-public-key")]
    pub manifest_public_key: Option<String>,
}

#[derive(Debug, Args)]
pub struct SshTargetBootstrapArgs {
    #[arg(long)]
    pub id: String,
    #[arg(long)]
    pub channel: Option<String>,
    #[arg(long)]
    pub version: Option<String>,
    #[arg(long = "install-dir")]
    pub install_dir: Option<String>,
    #[arg(long)]
    pub platform: Option<String>,
    #[arg(long)]
    pub arch: Option<String>,
    #[arg(long = "archive-url")]
    pub archive_url: Option<String>,
    #[arg(long = "archive-path")]
    pub archive_path: Option<String>,
    #[arg(long = "artifact-path")]
    pub artifact_path: Option<String>,
    #[arg(long = "manifest-public-key")]
    pub manifest_public_key: Option<String>,
}

#[derive(Debug, Args)]
pub struct IdArgs {
    #[arg(long)]
    pub id: String,
}

#[derive(Debug, Args)]
pub struct WorkspaceIdArgs {
    #[arg(long = "workspace-id")]
    pub workspace_id: String,
}

pub const RUNTIME_HOST_COMMAND: &str = "runtime-host";
