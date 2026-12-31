//! Optional bridge to the *existing* Alera CLI Runtime Host.
//! No RPC token parsing, direct SQLite access, host startup, or PTY spawning.
//! The CLI owns authentication, version negotiation and request semantics.
use crate::host_tab_pins::{
    parse_pin_readback, parse_pin_snapshot, parse_title_generation_readback, parse_title_readback,
    valid_host_title, HostTabPinSnapshot,
};
use crate::sidebar_manual_order::SidebarOrderPrefs;
use crate::worktree_progress::{BranchRemoval, RemovalOutcome, UnmergedBranch, WorktreeStep};
use alera_core::child_process::windowless_command;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[path = "runtime_bridge_settings_responses.rs"]
mod settings_responses;
use settings_responses::{
    validate_desktop_settings_response, validate_private_preference_response,
};

#[path = "runtime_bridge_project_responses.rs"]
mod project_responses;
use project_responses::{
    parse_git_favorites_reply, parse_host_project_settings_document, parse_scoped_git_favorites,
};
pub use project_responses::{
    parse_workspace_git_favorites, HostProjectConfigOrigin, HostProjectSettingsDocument,
    WorkspaceGitFavorites,
};

const MAX_RESPONSE_BYTES: u64 = 128 * 1024;
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const QUOTA_TIMEOUT: Duration = Duration::from_secs(70);
const MAX_QUOTA_RESPONSE_BYTES: u64 = 512 * 1024;

/// Host-persisted tab data needed by GPUI without enabling alera-core's runtime
/// feature and its SQLite dependencies.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HostWorkspaceTabRecord {
    pub id: String,
    pub workspace_id: String,
    pub kind: String,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub payload: Value,
}

/// `alera terminal` invocation that never auto-starts an unknown Host.
pub fn terminal_cli_arguments(runtime_dir: &Path, args: &[OsString]) -> Vec<OsString> {
    let mut command = Vec::with_capacity(5 + args.len());
    command.push(OsString::from("terminal"));
    command.push(OsString::from("--no-start"));
    command.push(OsString::from("--json"));
    command.push(OsString::from("--runtime-dir"));
    command.push(runtime_dir.as_os_str().to_os_string());
    command.extend(args.iter().cloned());
    command
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRemovalPreview {
    pub workspace_count: u64,
    pub tab_count: u64,
    pub active_session_count: u64,
    pub has_config_override: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeStatus {
    Stopped,
    Running { active_sessions: u64 },
}

impl RuntimeStatus {
    pub fn label(&self) -> String {
        match self {
            RuntimeStatus::Stopped => "Runtime Host: offline".into(),
            RuntimeStatus::Running { active_sessions } => {
                format!("Runtime Host: online · {active_sessions} active terminal(s)")
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct RuntimeCliBridge {
    executable: PathBuf,
    runtime_dir: PathBuf,
    management_relay: crate::management_runtime_bridge::ManagementRelay,
    rpc_client: crate::native_rpc_client::NativeRpcClient,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostScratchTab {
    pub workspace_id: String,
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostScratchDocument {
    pub workspace_id: String,
    pub tab_id: String,
    pub revision: u64,
    pub content: String,
}

impl RuntimeCliBridge {
    pub fn subscribe_host_events(&self) -> async_channel::Receiver<Value> {
        self.rpc_client.subscribe_events()
    }

    pub fn discover() -> io::Result<Self> {
        let configured = std::env::var_os("ALERA_CLI_PATH").filter(|value| !value.is_empty());
        let executable = match configured {
            Some(value) => {
                let path = PathBuf::from(value);
                if !path.is_absolute() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "ALERA_CLI_PATH must be an absolute executable path",
                    ));
                }
                path
            }
            None => {
                let current = std::env::current_exe()?;
                current
                    .parent()
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::NotFound, "no executable directory")
                    })?
                    .join(if cfg!(windows) { "alera.exe" } else { "alera" })
            }
        };
        let executable = dunce::canonicalize(executable)?;
        if !executable.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Alera CLI is not a file",
            ));
        }
        Ok(Self::new(executable, default_runtime_dir()))
    }

    pub fn new(executable: impl Into<PathBuf>, runtime_dir: impl Into<PathBuf>) -> Self {
        let executable = executable.into();
        let runtime_dir = runtime_dir.into();
        let management_relay = crate::management_runtime_bridge::ManagementRelay::new(
            executable.clone(),
            runtime_dir.clone(),
        );
        let rpc_client =
            crate::native_rpc_client::NativeRpcClient::new(executable.clone(), runtime_dir.clone());
        Self {
            executable,
            runtime_dir,
            management_relay,
            rpc_client,
        }
    }

    pub(crate) fn has_control_file(&self) -> bool {
        self.runtime_dir.join("host.json").is_file()
            || self.runtime_dir.join("runtime-host.json").is_file()
    }

    pub(crate) fn rpc_json_with_fallback(
        &self,
        method: &str,
        payload: Value,
        fallback: impl FnOnce() -> io::Result<Value>,
    ) -> io::Result<Value> {
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        match self.rpc_client.request(method, payload) {
            Ok(value) => Ok(value),
            Err(error)
                if error.kind == crate::native_rpc_client::RpcErrorKind::UnsupportedBridge =>
            {
                fallback()
            }
            Err(error) => Err(error.into_io()),
        }
    }

    fn rpc_or_legacy_when_online(
        &self,
        method: &str,
        payload: Value,
        fallback: impl FnOnce() -> io::Result<Value>,
    ) -> io::Result<Value> {
        if self.has_control_file() {
            return self.rpc_json_with_fallback(method, payload, fallback);
        }
        fallback()
    }

    pub fn management_relay(&self) -> crate::management_runtime_bridge::ManagementRelay {
        self.management_relay.clone()
    }

    pub fn management_metadata_directory(&self) -> &Path {
        &self.runtime_dir
    }

    pub fn owns_management_relay(
        &self,
        relay: &crate::management_runtime_bridge::ManagementRelay,
    ) -> bool {
        relay.matches(&self.executable, &self.runtime_dir)
    }

    /// Read Classic's Host quota snapshot. Native never starts a Host, reads
    /// credentials, or invokes an agent CLI directly.
    pub fn agent_quota_snapshot(
        &self,
        force_refresh: bool,
        provider: Option<&str>,
        account_id: Option<&str>,
    ) -> io::Result<Value> {
        if provider.is_none() && account_id.is_some() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Quota account requires provider",
            ));
        }
        if provider
            .is_some_and(|value| value.len() > 32 || !value.bytes().all(|b| b.is_ascii_lowercase()))
            || account_id.is_some_and(|value| value.is_empty() || value.len() > 256)
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid quota filter",
            ));
        }
        if !self.runtime_dir.join("host.json").is_file()
            && !self.runtime_dir.join("runtime-host.json").is_file()
        {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        let mut args = vec![
            OsString::from("quota"),
            OsString::from("--no-start"),
            OsString::from("--json"),
            OsString::from("--runtime-dir"),
            self.runtime_dir.as_os_str().to_os_string(),
            OsString::from("snapshot"),
        ];
        if force_refresh {
            args.push(OsString::from("--force-refresh"));
        }
        if let Some(provider) = provider {
            args.extend([OsString::from("--provider"), OsString::from(provider)]);
        }
        if let Some(account_id) = account_id {
            args.extend([OsString::from("--account-id"), OsString::from(account_id)]);
        }
        let mut child = windowless_command(&self.executable)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Quota CLI stdout missing"))?;
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout
                .take(MAX_QUOTA_RESPONSE_BYTES + 1)
                .read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let status = match wait_with_timeout(&mut child, QUOTA_TIMEOUT) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("Quota CLI reader panicked"))??;
        if !status.success() {
            return Err(io::Error::other(
                "Quota unavailable: existing Runtime Host/CLI is offline or incompatible",
            ));
        }
        if bytes.len() as u64 > MAX_QUOTA_RESPONSE_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Quota response exceeds 512 KiB",
            ));
        }
        let result: Value = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
        if !result.get("snapshots").is_some_and(Value::is_array) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Invalid quota snapshot payload",
            ));
        }
        Ok(result)
    }

    /// Retrieve the existing Host's read-only daily usage projection. The
    /// CLI resolves configured accounts inside the Host and strips raw
    /// transcript/model/account details before Native receives the summary.
    pub fn agent_usage_summary(&self, days: u8) -> io::Result<Value> {
        if !matches!(days, 7 | 30 | 90) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Usage period must be 7, 30 or 90 days",
            ));
        }
        if !self.runtime_dir.join("host.json").is_file()
            && !self.runtime_dir.join("runtime-host.json").is_file()
        {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        let mut child = windowless_command(&self.executable)
            .arg("quota")
            .arg("--no-start")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .arg("usage")
            .arg("--days")
            .arg(days.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Usage CLI stdout missing"))?;
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout
                .take(MAX_QUOTA_RESPONSE_BYTES + 1)
                .read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let status = match wait_with_timeout(&mut child, Duration::from_secs(105)) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("Usage CLI reader panicked"))??;
        if !status.success() {
            return Err(io::Error::other(
                "Usage unavailable: existing Runtime Host/CLI is offline or incompatible",
            ));
        }
        if bytes.len() as u64 > MAX_QUOTA_RESPONSE_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Usage response exceeds 512 KiB",
            ));
        }
        let result: Value = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
        crate::agent_quota::parse_agent_usage_summary(&result)
            .map_err(|reason| io::Error::new(ErrorKind::InvalidData, reason))?;
        Ok(result)
    }

    /// Return only the Host-configured enabled provider order. No environment
    /// keys, credentials, profile command lines or other Host fields.
    pub fn agent_quota_enabled_order(&self) -> io::Result<Vec<String>> {
        let response = self.rpc_json_with_fallback(
            "runtimeSettings.quotaConfigGet",
            serde_json::json!({}),
            || self.agent_quota_enabled_order_cli(),
        )?;
        parse_quota_enabled_order(&response)
    }

    fn agent_quota_enabled_order_cli(&self) -> io::Result<Value> {
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is offline",
            ));
        }
        let mut child = windowless_command(&self.executable)
            .arg("quota")
            .arg("--no-start")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .arg("config")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Quota config stdout missing"))?;
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout
                .take(MAX_QUOTA_RESPONSE_BYTES + 1)
                .read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let status = match wait_with_timeout(&mut child, QUOTA_TIMEOUT) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("Quota config reader panicked"))??;
        if !status.success() || bytes.len() as u64 > MAX_QUOTA_RESPONSE_BYTES {
            return Err(io::Error::other(
                "Quota config unavailable: existing Host or CLI is incompatible",
            ));
        }
        serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
    }

    /// The `alera` command for this device's own CLI and runtime folder.
    pub fn cli_registration(&self) -> crate::cli_registration::CliRegistration {
        crate::cli_registration::CliRegistration::new(&self.executable, &self.runtime_dir)
    }

    /// Internal subprocess parameters; the Agent adapter still checks for an
    /// existing Host and can invoke only strict no-start CLI verbs.
    pub fn open_external_terminal(
        &self,
        handle: &str,
        workspace: &str,
        tab: &str,
        title: &str,
        git_bash: Option<&Path>,
    ) -> io::Result<&'static str> {
        use crate::external_terminal::{open_verified_terminal, valid_id, ExternalAttachTarget};
        if ![handle, workspace, tab].iter().all(|id| valid_id(id)) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid external terminal identity",
            ));
        }
        let response = self.terminal_json(&[
            OsString::from("external-attach-target"),
            OsString::from(format!("--handle={handle}")),
            OsString::from(format!("--expected-workspace-id={workspace}")),
            OsString::from(format!("--expected-tab-id={tab}")),
        ])?;
        let target = ExternalAttachTarget::parse(response, handle, workspace, tab)?;
        open_verified_terminal(
            &self.executable,
            &self.runtime_dir,
            &target,
            title,
            git_bash,
        )
    }

    pub(crate) fn agent_cli_paths(&self) -> (&Path, &Path) {
        (&self.executable, &self.runtime_dir)
    }

    /// Only allow listing, reading, workspace listing, explicit creation and
    /// input to an existing Host. --no-start is mandatory; older CLI builds
    /// fail closed, rather than silently starting a new runtime host or
    /// owning a PTY.
    pub(crate) fn terminal_json(&self, args: &[OsString]) -> io::Result<Value> {
        self.terminal_json_io(args, None)
    }

    /// Explicit user input takes the child process's stdin pipe so command
    /// text cannot leak through the operating system process argument list.
    pub(crate) fn terminal_json_with_input(
        &self,
        args: &[OsString],
        input: &[u8],
    ) -> io::Result<Value> {
        self.terminal_json_io(args, Some(input))
    }

    /// User-initiated Agent Terminal model menu RPCs (`terminalModel.{get,switch,cancel}`).
    pub fn terminal_model_request(&self, method: &str, payload: Value) -> io::Result<Value> {
        if !matches!(
            method,
            "terminalModel.get" | "terminalModel.switch" | "terminalModel.cancel"
        ) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Unsupported terminal model menu request.",
            ));
        }
        self.rpc_json_with_fallback(method, payload, || {
            Err(io::Error::new(
                ErrorKind::Unsupported,
                "Update the Host to use the Agent Terminal model menu.",
            ))
        })
    }

    /// Explicit, bounded summary action on the selected registered conversation.
    pub fn summarize_agent_context(
        &self,
        workspace: &str,
        tab: &str,
        session: &str,
        conversation: &str,
        report_at: Option<&str>,
    ) -> io::Result<()> {
        let mut args: Vec<OsString> = [
            "context-summarize",
            "--workspace-id",
            workspace,
            "--tab-id",
            tab,
            "--session-id",
            session,
            "--conversation-id",
            conversation,
            "--confirm-summary",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        if let Some(at) = report_at {
            args.extend([OsString::from("--report-at"), OsString::from(at)]);
        } else {
            args.push(OsString::from("--overall"));
        }
        let response = self.terminal_json(&args)?;
        if response.get("queued").and_then(Value::as_bool) == Some(true) {
            Ok(())
        } else {
            Err(io::Error::other("Host did not accept the summary request"))
        }
    }

    fn terminal_json_io(&self, args: &[OsString], input: Option<&[u8]>) -> io::Result<Value> {
        let verb = args.first().and_then(|arg| arg.to_str());
        let allowed = match (verb, input.is_some()) {
            (Some("list" | "read"), false) | (Some("write"), true) => true,
            (Some("history-search"), true) => {
                args.len() >= 3
                    && args[1] == OsString::from("--stdin")
                    && args[2] == OsString::from("--consent-index-user-text")
                    && (args.len() - 3) % 2 == 0
                    && args[3..].chunks_exact(2).all(|pair| {
                        matches!(
                            pair[0].to_str(),
                            Some("--provider" | "--account-id" | "--project-id" | "--workspace-id")
                        ) && pair[1].to_str().is_some_and(|value| {
                            !value.is_empty()
                                && value.len() <= 256
                                && !value.chars().any(char::is_control)
                        })
                    })
                    && input.is_some_and(|bytes| !bytes.is_empty() && bytes.len() <= 1024)
            }
            (Some("history-resume"), false) => {
                args.len() == 17
                    && [
                        (1, "--provider"),
                        (3, "--account-id"),
                        (5, "--project-id"),
                        (7, "--workspace-id"),
                        (9, "--session-id"),
                        (11, "--profile-id"),
                        (13, "--client-mutation-id"),
                        (15, "--confirm-account"),
                        (16, "--confirm-resume"),
                    ]
                    .iter()
                    .all(|(index, name)| args[*index] == OsString::from(name))
                    && args[2]
                        .to_str()
                        .is_some_and(|p| matches!(p, "claude" | "codex"))
                    && args[4].to_str().is_some_and(|account| {
                        !account.is_empty()
                            && account.len() <= 256
                            && !account.chars().any(char::is_control)
                    })
                    && [6, 8, 12].iter().all(|index| {
                        args[*index].to_str().is_some_and(|v| {
                            !v.is_empty() && v.len() <= 256 && !v.chars().any(char::is_control)
                        })
                    })
                    && [10, 14].iter().all(|index| {
                        args[*index]
                            .to_str()
                            .is_some_and(|v| uuid::Uuid::parse_str(v).is_ok())
                    })
            }
            (Some("history-locate"), false) => {
                args.len() == 11
                    && [
                        (1, "--provider"),
                        (3, "--account-id"),
                        (5, "--project-id"),
                        (7, "--workspace-id"),
                        (9, "--session-id"),
                    ]
                    .iter()
                    .all(|(index, flag)| args[*index] == OsString::from(flag))
                    && args[2]
                        .to_str()
                        .is_some_and(|value| matches!(value, "codex" | "claude"))
                    && [4, 6, 8].iter().all(|index| {
                        args[*index].to_str().is_some_and(|value| {
                            !value.is_empty()
                                && value.len() <= 256
                                && !value.chars().any(char::is_control)
                        })
                    })
                    && args[10].to_str().is_some_and(|value| {
                        uuid::Uuid::parse_str(value).is_ok_and(|parsed| parsed.to_string() == value)
                    })
            }
            (Some("history-messages"), false) => {
                // Only the exact consented, read-only original-history request.
                matches!(args.len(), 8 | 10)
                    && [
                        (1, "--workspace-id"),
                        (3, "--tab-id"),
                        (5, "--max-messages"),
                        (7, "--confirm-read"),
                    ]
                    .iter()
                    .all(|(index, flag)| args[*index] == OsString::from(flag))
                    && [2, 4].iter().all(|index| {
                        args[*index].to_str().is_some_and(|id| {
                            !id.is_empty()
                                && id.len() <= 256
                                && !id.starts_with('-')
                                && !id.chars().any(char::is_control)
                        })
                    })
                    && args[6] == OsString::from("30")
                    && (args.len() == 8
                        || (args[8] == OsString::from("--before")
                            && args[9]
                                .to_str()
                                .and_then(|value| value.parse::<u64>().ok())
                                .is_some_and(|cursor| cursor > 0)))
            }
            (Some("context-summarize"), false) => {
                matches!(args.len(), 11 | 12)
                    && [
                        "--workspace-id",
                        "--tab-id",
                        "--session-id",
                        "--conversation-id",
                    ]
                    .iter()
                    .enumerate()
                    .all(|(index, flag)| {
                        args[1 + index * 2] == OsString::from(flag)
                            && args[2 + index * 2].to_str().is_some_and(|id| {
                                !id.is_empty()
                                    && id.len() <= 256
                                    && !id.chars().any(char::is_control)
                            })
                    })
                    && args[9] == OsString::from("--confirm-summary")
                    && ((args.len() == 11 && args[10] == OsString::from("--overall"))
                        || (args.len() == 12
                            && args[10] == OsString::from("--report-at")
                            && args[11].to_str().is_some_and(|at| {
                                !at.is_empty()
                                    && at.len() <= 64
                                    && !at.chars().any(char::is_control)
                            })))
            }
            (Some("history-clear"), false) => args.len() == 1,
            // Workspace listing and terminal creation are Host requests with
            // no stdin payload; both still require --no-start below.
            (Some("workspaces"), false) => args.len() == 1,
            (Some("external-attach-target"), false) => {
                args.len() == 4
                    && [
                        "--handle=",
                        "--expected-workspace-id=",
                        "--expected-tab-id=",
                    ]
                    .iter()
                    .enumerate()
                    .all(|(index, prefix)| {
                        args[index + 1]
                            .to_str()
                            .and_then(|value| value.strip_prefix(prefix))
                            .is_some_and(crate::external_terminal::valid_id)
                    })
            }
            (Some("create"), false) => is_create_terminal_args(args),
            (Some("create-agent"), false) => is_create_agent_terminal_args(args),
            (Some("resize"), false) => is_resize_terminal_args(args),
            (Some("close-verified"), false) => {
                args.len() == 5
                    && [
                        "--handle=",
                        "--expected-workspace-id=",
                        "--expected-tab-id=",
                    ]
                    .iter()
                    .enumerate()
                    .all(|(i, prefix)| {
                        args[i + 1]
                            .to_str()
                            .and_then(|s| s.strip_prefix(prefix))
                            .is_some_and(|s| {
                                !s.is_empty()
                                    && s.len() <= 128
                                    && s.bytes().all(|b| {
                                        b.is_ascii_alphanumeric()
                                            || matches!(b, b'-' | b'_' | b'.' | b':')
                                    })
                            })
                    })
                    && matches!(args[4].to_str(), Some("--confirm-close" | "--inspect-only"))
            }
            _ => false,
        };
        if !allowed {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "GPUI permits only bounded allowlisted no-start terminal and history verbs",
            ));
        }
        if !self.runtime_dir.join("host.json").is_file()
            && !self.runtime_dir.join("runtime-host.json").is_file()
        {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "No existing runtime host control file",
            ));
        }
        let mut command = windowless_command(&self.executable);
        command
            .args(terminal_cli_arguments(&self.runtime_dir, args))
            .env_remove("ALERA_WORKSPACE_ID")
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        if let Some(bytes) = input {
            let result = child
                .stdin
                .take()
                .ok_or_else(|| io::Error::other("CLI stdin pipe unavailable"))
                .and_then(|mut stdin| stdin.write_all(bytes));
            if let Err(error) = result {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("CLI stdout pipe unavailable"))?;
        // A page may contain 30 x 8,000 chars, escaped into JSON.
        // Keep the original 512 KiB limit on all other terminal verbs.
        let output_limit = if verb == Some("history-messages") {
            2 * 1024 * 1024
        } else {
            512 * 1024
        };
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout.take(output_limit + 1).read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let deadline = if matches!(
            verb,
            Some("history-search" | "history-resume" | "history-locate" | "history-messages")
        ) {
            Duration::from_secs(45)
        } else {
            PROBE_TIMEOUT
        };
        let status = match wait_with_timeout(&mut child, deadline) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("CLI response reader panicked"))??;
        if !status.success() {
            return Err(io::Error::other(format!(
                "Alera CLI failed ({status}): Host may be offline, incompatible, or CLI lacks --no-start"
            )));
        }
        if bytes.len() as u64 > output_limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Terminal CLI output exceeded {} KiB", output_limit / 1024),
            ));
        }
        serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    /// Read exactly six non-secret Classic/Native shared settings through the
    /// already running Host; this does not read RuntimeStore SQLite directly.
    pub fn desktop_settings_snapshot(&self) -> io::Result<Value> {
        let response =
            self.rpc_json_with_fallback("desktopSettings.get", serde_json::json!({}), || {
                self.desktop_settings_command(&[OsString::from("get")])
            })?;
        validate_desktop_settings_response(Some("get"), &response)?;
        Ok(response)
    }

    pub fn has_runtime_control_file(&self) -> bool {
        ["host.json", "runtime-host.json"]
            .iter()
            .any(|name| self.runtime_dir.join(name).is_file())
    }

    pub fn prepare_runtime_quit(&self, force_instance: Option<&str>) -> io::Result<Value> {
        if !self.has_runtime_control_file() {
            return Ok(serde_json::json!({"status":"notRunning"}));
        }
        let mut args = vec![OsString::from("runtime-quit")];
        if let Some(instance) = force_instance {
            if uuid::Uuid::parse_str(instance).is_err() {
                return Err(io::Error::other("Invalid Runtime identity"));
            }
            args.extend([OsString::from("--force-instance"), OsString::from(instance)]);
        }
        self.desktop_settings_command(&args)
    }

    pub fn archive_idle_workspaces(
        &self,
        expected_days: u64,
        ids: &[String],
    ) -> io::Result<Vec<String>> {
        if !(1..=36_500).contains(&expected_days) || ids.len() > 32 {
            return Err(io::Error::other("Invalid archive candidates"));
        }
        for id in ids {
            validate_catalog_identifier(id)?;
        }
        let response = self.desktop_settings_command(&[
            OsString::from("auto-archive-idle"),
            OsString::from("--expected-days"),
            OsString::from(expected_days.to_string()),
            OsString::from("--workspace-ids"),
            OsString::from(serde_json::to_string(ids)?),
        ])?;
        let archived: Vec<String> =
            serde_json::from_value(response["archivedWorkspaceIds"].clone())?;
        if archived.len() > ids.len() || archived.iter().any(|id| !ids.contains(id)) {
            return Err(io::Error::other("Unexpected archive readback"));
        }
        Ok(archived)
    }

    pub fn account_local_status(&self) -> io::Result<Value> {
        self.desktop_settings_command(&[OsString::from("account-status")])
    }

    pub fn local_mobile_status(&self) -> io::Result<Value> {
        self.local_mobile_status_with_network(true)
    }

    /// Poll mobile settings through the long-lived native RPC process. Network
    /// discovery is omitted here; callers preserve their last LAN address list.
    pub fn local_mobile_status_poll(&self) -> io::Result<Value> {
        self.local_mobile_status_with_network(false)
    }

    fn local_mobile_status_with_network(&self, include_network_status: bool) -> io::Result<Value> {
        let fallback = || self.desktop_settings_command(&[OsString::from("mobile-status")]);
        let data = match self.rpc_client.request(
            "mobile.status.get",
            serde_json::json!({"includeNetworkStatus": include_network_status}),
        ) {
            Ok(value) => value,
            Err(error)
                if matches!(
                    error.kind,
                    crate::native_rpc_client::RpcErrorKind::UnsupportedBridge
                        | crate::native_rpc_client::RpcErrorKind::InvalidRequest
                ) =>
            {
                return fallback();
            }
            Err(error) => return Err(error.into_io()),
        };
        let host_status = match self.rpc_client.request("status.get", serde_json::json!({})) {
            Ok(value) => value,
            Err(error)
                if matches!(
                    error.kind,
                    crate::native_rpc_client::RpcErrorKind::UnsupportedBridge
                        | crate::native_rpc_client::RpcErrorKind::InvalidRequest
                ) =>
            {
                return fallback();
            }
            Err(error) => return Err(error.into_io()),
        };
        settings_responses::project_mobile_status(&data, &host_status)
    }

    pub fn peer_access_status(&self) -> io::Result<Value> {
        self.peer_access_call("peerAccess.status", serde_json::json!({}))
    }

    pub fn peer_access_audit(&self) -> io::Result<Value> {
        self.peer_access_call("peerAccess.audit", serde_json::json!({}))
    }

    pub fn peer_access_call(&self, method: &str, payload: Value) -> io::Result<Value> {
        if !matches!(
            method,
            "peerAccess.status"
                | "peerAccess.audit"
                | "peerAccess.update"
                | "peerAccess.answer"
                | "peerAccess.limitSource"
                | "peerAccess.revoke"
                | "peerAccess.forgetSource"
        ) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Unsupported peer access RPC method",
            ));
        }
        if !self.has_control_file() {
            return Err(io::Error::new(
                ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        self.rpc_client
            .request(method, payload)
            .map_err(|error| error.into_io())
    }

    pub fn local_mobile_gateway_set(&self, expected: &Value, enabled: bool) -> io::Result<Value> {
        self.desktop_settings_command(&[
            OsString::from("mobile-gateway-set"),
            OsString::from("--expected"),
            OsString::from(serde_json::to_string(expected)?),
            OsString::from("--enabled"),
            OsString::from(enabled.to_string()),
        ])
    }

    pub fn local_mobile_gateway_configure(
        &self,
        expected: &Value,
        mode: &str,
        host: &str,
        port: u16,
        netbird: &str,
    ) -> io::Result<Value> {
        let mut args = vec![
            OsString::from("mobile-gateway-configure"),
            OsString::from("--expected"),
            OsString::from(serde_json::to_string(expected)?),
            OsString::from("--mode"),
            OsString::from(mode),
            OsString::from("--port"),
            OsString::from(port.to_string()),
            OsString::from("--netbird"),
            OsString::from(netbird),
        ];
        if !host.trim().is_empty() {
            args.push(OsString::from(format!("--host={host}")));
        }
        self.desktop_settings_command(&args)
    }

    pub fn local_mobile_pairing_create(
        &self,
        expected: &Value,
        name: &str,
        endpoint: &str,
        minutes: u16,
    ) -> io::Result<Value> {
        let mut args = vec![
            OsString::from("mobile-pairing-create"),
            OsString::from("--expected"),
            OsString::from(serde_json::to_string(expected)?),
            OsString::from("--minutes"),
            OsString::from(minutes.to_string()),
        ];
        if !name.trim().is_empty() {
            args.push(OsString::from(format!("--name={name}")));
        }
        if !endpoint.trim().is_empty() {
            args.push(OsString::from(format!("--endpoint={endpoint}")));
        }
        self.desktop_settings_command(&args)
    }

    pub fn install_skill(&self, skill: &str, runner: &str) -> io::Result<Value> {
        if crate::skill_install::package(skill).is_none()
            || !matches!(runner, "auto" | "npx" | "bunx")
        {
            return Err(io::Error::other("Invalid skill or runner"));
        }
        let value = self.desktop_settings_command(&[
            OsString::from("skill-install"),
            OsString::from("--skill"),
            OsString::from(skill),
            OsString::from("--runner"),
            OsString::from(runner),
        ])?;
        if value["skill"] != skill {
            return Err(io::Error::other(
                "Skill installation result did not match request",
            ));
        }
        Ok(value)
    }

    pub fn automations(
        &self,
        operation: &str,
        id: Option<&str>,
        review: Option<&Value>,
        include_trashed: bool,
    ) -> io::Result<Value> {
        if !matches!(
            operation,
            "list" | "show" | "pause" | "pauseCancel" | "resume" | "approve" | "trash" | "restore"
        ) {
            return Err(io::Error::other("Invalid Automation operation"));
        }
        let mut args = vec![
            OsString::from("automations"),
            OsString::from("--operation"),
            OsString::from(operation),
        ];
        if let Some(id) = id {
            validate_catalog_identifier(id)?;
            args.push(OsString::from(format!("--id={id}")));
        }
        if let Some(review) = review {
            let revision = review["revision"]
                .as_i64()
                .filter(|v| *v >= 0)
                .ok_or_else(|| io::Error::other("Invalid reviewed revision"))?;
            let updated = review["updatedAt"]
                .as_str()
                .ok_or_else(|| io::Error::other("Invalid reviewed timestamp"))?;
            args.push(OsString::from(format!("--revision={revision}")));
            args.push(OsString::from(format!("--updated={updated}")));
        }
        if include_trashed {
            args.push(OsString::from("--include-trashed"));
        }
        self.desktop_settings_command(&args)
    }

    pub fn automation_policy_settings(
        &self,
        kind: &str,
        id: &str,
        request: Option<&Value>,
    ) -> io::Result<Value> {
        validate_catalog_identifier(id)?;
        let operation = match (kind, request.is_some()) {
            ("agent", false) => "agentPolicy",
            ("project", false) => "projectPolicy",
            ("agent", true) => "saveAgentPolicy",
            ("project", true) => "saveProjectPolicy",
            _ => return Err(io::Error::other("Invalid automation policy scope")),
        };
        let bytes = request.map(serde_json::to_vec).transpose()?;
        let response = self.desktop_settings_command_with_input(
            &[
                OsString::from("automations"),
                OsString::from("--operation"),
                OsString::from(operation),
                OsString::from(format!("--id={id}")),
            ],
            bytes.as_deref(),
        )?;
        if response["id"] != id || response["policyKind"] != kind {
            return Err(io::Error::other("Automation policy identity mismatch"));
        }
        if let Some(request) = request {
            if response["policy"] != request["policy"] {
                return Err(io::Error::other("Automation policy result not confirmed"));
            }
        }
        Ok(response)
    }

    pub fn automation_run_action(
        &self,
        operation: &str,
        id: &str,
        review: &Value,
    ) -> io::Result<Value> {
        if !matches!(operation, "cancelRun" | "resumeWaiting" | "extendWaiting") {
            return Err(io::Error::other("Invalid run control"));
        }
        validate_catalog_identifier(id)?;
        let run_id = review["id"]
            .as_str()
            .ok_or_else(|| io::Error::other("Missing run ID"))?;
        validate_catalog_identifier(run_id)?;
        let token = review["controlToken"]
            .as_str()
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| io::Error::other("Missing run review token"))?;
        let bytes = serde_json::to_vec(&serde_json::json!({"id":run_id,"controlToken":token}))?;
        self.desktop_settings_command_with_input(
            &[
                OsString::from("automations"),
                OsString::from("--operation"),
                OsString::from(operation),
                OsString::from(format!("--id={id}")),
            ],
            Some(&bytes),
        )
    }

    pub fn automation_transfer(
        &self,
        operation: &str,
        request: Option<&Value>,
    ) -> io::Result<Value> {
        if !matches!(operation, "export" | "inspectImport" | "import") {
            return Err(io::Error::other("Invalid automation transfer operation"));
        }
        let bytes = request.map(serde_json::to_vec).transpose()?;
        self.desktop_settings_command_with_input(
            &[
                OsString::from("automations"),
                OsString::from("--operation"),
                OsString::from(operation),
            ],
            bytes.as_deref(),
        )
    }

    pub fn run_automation_now(
        &self,
        id: &str,
        review: &Value,
        options: &Value,
    ) -> io::Result<Value> {
        validate_catalog_identifier(id)?;
        let revision = review["revision"]
            .as_i64()
            .ok_or_else(|| io::Error::other("Invalid automation revision"))?;
        let updated = review["updatedAt"]
            .as_str()
            .ok_or_else(|| io::Error::other("Invalid automation revision time"))?;
        let bytes = serde_json::to_vec(options)?;
        self.desktop_settings_command_with_input(
            &[
                OsString::from("automations"),
                OsString::from("--operation"),
                OsString::from("runNow"),
                OsString::from(format!("--id={id}")),
                OsString::from(format!("--revision={revision}")),
                OsString::from(format!("--updated={updated}")),
            ],
            Some(&bytes),
        )
    }

    pub fn save_automation(
        &self,
        id: Option<&str>,
        review: Option<&Value>,
        document: &Value,
    ) -> io::Result<Value> {
        let mut args = vec![
            OsString::from("automations"),
            OsString::from("--operation"),
            OsString::from("save"),
        ];
        if let Some(id) = id {
            validate_catalog_identifier(id)?;
            let review = review.ok_or_else(|| io::Error::other("Missing automation revision"))?;
            let revision = review["revision"]
                .as_i64()
                .ok_or_else(|| io::Error::other("Invalid automation revision"))?;
            let updated = review["updatedAt"]
                .as_str()
                .ok_or_else(|| io::Error::other("Invalid automation revision time"))?;
            args.extend([
                OsString::from(format!("--id={id}")),
                OsString::from(format!("--revision={revision}")),
                OsString::from(format!("--updated={updated}")),
            ]);
        }
        let bytes = serde_json::to_vec(document)?;
        self.desktop_settings_command_with_input(&args, Some(&bytes))
    }

    pub fn quota_settings(&self, edit: Option<&Value>) -> io::Result<Value> {
        let mut args = vec![OsString::from("quota-settings")];
        let bytes = edit.map(serde_json::to_vec).transpose()?;
        if edit.is_some() {
            args.push(OsString::from("--edit"));
        }
        self.desktop_settings_command_with_input(&args, bytes.as_deref())
    }

    pub fn remote_hosts(&self, operation: &str, request: Option<&Value>) -> io::Result<Value> {
        if !matches!(
            operation,
            "list" | "save" | "remove" | "plan" | "bootstrap" | "cancel"
        ) {
            return Err(io::Error::other("Invalid Remote Hosts operation"));
        }
        let input = request.map(serde_json::to_vec).transpose()?;
        self.desktop_settings_command_with_input(
            &[
                OsString::from("remote-hosts"),
                OsString::from("--operation"),
                OsString::from(operation),
            ],
            input.as_deref(),
        )
    }

    pub fn local_mobile_device_action(
        &self,
        action: &str,
        id: &str,
        name: Option<&str>,
    ) -> io::Result<Value> {
        validate_catalog_identifier(id)?;
        if !matches!(action, "cancel" | "revoke" | "delete" | "rename") {
            return Err(io::Error::other("Invalid mobile action"));
        }
        let mut args = vec![
            OsString::from("mobile-device-action"),
            OsString::from("--action"),
            OsString::from(action),
            OsString::from("--id"),
            OsString::from(id),
        ];
        if let Some(name) = name {
            args.push(OsString::from(format!("--name={name}")));
        }
        self.desktop_settings_command(&args)
    }

    pub fn reload_shell_environment(&self) -> io::Result<Value> {
        self.desktop_settings_command(&[OsString::from("shell-environment-reload")])
    }

    /// Read the exact registered current workspace, without creating a Host.
    pub fn mobile_language_approval_snapshot(
        &self,
        root: &Path,
    ) -> io::Result<alera_core::language_navigation::approval::DesktopApprovalSnapshot> {
        use alera_core::language_navigation::approval::{
            DesktopApprovalSnapshot, WorkspaceRequest,
        };
        let workspaces = self.list_registered_workspaces()?;
        let workspace_id = crate::terminal::select_registered_host_workspace(root, &workspaces)?;
        let request = WorkspaceRequest { workspace_id };
        request.validate()?;
        let value = self.mobile_language_approval_command("snapshot", &request)?;
        let snapshot: DesktopApprovalSnapshot = serde_json::from_value(value)?;
        snapshot.validate(&request.workspace_id)?;
        if Path::new(&snapshot.root) != root {
            return Err(io::Error::other("Host workspace root changed; refresh"));
        }
        Ok(snapshot)
    }

    pub fn review_mobile_language_approval(
        &self,
        request: &alera_core::language_navigation::approval::DesktopApprovalEdit,
    ) -> io::Result<alera_core::language_navigation::approval::DesktopApprovalEdit> {
        request.validate(false)?;
        let review: alera_core::language_navigation::approval::DesktopApprovalEdit =
            serde_json::from_value(self.mobile_language_approval_command("review", request)?)?;
        review.validate_review(request)?;
        Ok(review)
    }

    pub fn apply_mobile_language_approval(
        &self,
        request: &alera_core::language_navigation::approval::DesktopApprovalEdit,
    ) -> io::Result<alera_core::language_navigation::approval::DesktopApprovalSnapshot> {
        request.validate(true)?;
        let receipt: alera_core::language_navigation::approval::DesktopApprovalSnapshot =
            serde_json::from_value(self.mobile_language_approval_command("apply", request)?)?;
        request.validate_receipt(&receipt)?;
        Ok(receipt)
    }

    fn mobile_language_approval_command(
        &self,
        operation: &str,
        request: &impl serde::Serialize,
    ) -> io::Result<Value> {
        let bytes = serde_json::to_vec(request)?;
        if bytes.len() > 16384 {
            return Err(io::Error::other(
                "Local language approval request exceeded limit",
            ));
        }
        self.desktop_settings_command_with_input(
            &[
                OsString::from("mobile-language-approval"),
                OsString::from("--operation"),
                OsString::from(operation),
            ],
            Some(&bytes),
        )
    }

    pub fn workspace_directory_snapshot(&self) -> io::Result<Value> {
        self.desktop_settings_command(&[OsString::from("workspace-directory-get")])
    }

    pub fn workspace_directory_set(
        &self,
        expected_revision: i64,
        value: Option<&str>,
    ) -> io::Result<Value> {
        self.desktop_settings_command(&[
            OsString::from("workspace-directory-set"),
            OsString::from("--expected-revision"),
            OsString::from(expected_revision.to_string()),
            OsString::from("--value"),
            OsString::from(serde_json::to_string(&value)?),
        ])
    }

    /// Read-only Host Hook flags, through a secret-free CLI projection.
    /// An older CLI/Host or malformed reply fails closed; no inference from
    /// a running Agent process may silently enable native notifications.
    pub fn agent_hook_settings_snapshot(&self) -> io::Result<HashMap<String, bool>> {
        Ok(self.agent_hook_settings_versioned_snapshot()?.switches)
    }

    pub fn agent_hook_settings_versioned_snapshot(&self) -> io::Result<AgentHookSettingsSnapshot> {
        let response = self.rpc_json_with_fallback(
            "runtimeSettings.agentHooksGet",
            serde_json::json!({}),
            || self.desktop_settings_command(&[OsString::from("agent-hooks-get")]),
        )?;
        validate_desktop_settings_response(Some("agent-hooks-get"), &response)?;
        parse_versioned_agent_hook_settings(&response)
    }

    /// Writes exactly one Agent Hook via Host's atomic expectedRevision CAS.
    /// Caller must supply an observed, unmodified Host snapshot. CLI also
    /// compares the old Provider value before sending its two-field update.
    pub fn agent_hook_settings_compare_and_set(
        &self,
        observed: &AgentHookSettingsSnapshot,
        agent: &str,
        enabled: bool,
    ) -> io::Result<AgentHookSettingsSnapshot> {
        if agent.is_empty()
            || agent.len() > 64
            || !agent.bytes().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_' | b'.')
            })
            || observed.revision < 0
            || observed.revision == i64::MAX
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid Agent Hook CAS target",
            ));
        }
        let response = self.desktop_settings_command(&[
            OsString::from("agent-hooks-cas"),
            OsString::from("--agent-id"),
            OsString::from(agent),
            OsString::from("--expected-revision"),
            OsString::from(observed.revision.to_string()),
            OsString::from("--expected-enabled"),
            OsString::from(
                observed
                    .switches
                    .get(agent)
                    .copied()
                    .unwrap_or(false)
                    .to_string(),
            ),
            OsString::from("--enabled"),
            OsString::from(enabled.to_string()),
        ])?;
        validate_agent_hook_cas_readback(observed, agent, enabled, &response)
    }

    pub fn git_favorites_for_workspace(&self, root: &Path) -> io::Result<Value> {
        let root_str = root.to_str().ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidInput, "Workspace path is not valid UTF-8")
        })?;
        let response = self.rpc_json_with_fallback(
            "gitFavorites.forWorkspace",
            serde_json::json!({ "rootPath": root_str }),
            || {
                self.desktop_settings_command(&[
                    OsString::from("favorites-get"),
                    OsString::from("--root-path"),
                    root.as_os_str().to_owned(),
                ])
            },
        )?;
        validate_desktop_settings_response(Some("favorites-get"), &response)?;
        Ok(response)
    }

    /// Seed only when an old Native file *actually existed* for this root.
    /// The Host will never overwrite an existing Classic or GPUI scope.
    pub fn git_favorites_seed_native(&self, root: &Path, branches: &[String]) -> io::Result<Value> {
        self.desktop_settings_command(&[
            OsString::from("favorites-seed"),
            OsString::from("--root-path"),
            root.as_os_str().to_owned(),
            OsString::from("--branches"),
            OsString::from(serde_json::to_string(branches)?),
        ])
    }

    pub fn git_favorites_compare_and_set(
        &self,
        root: &Path,
        expected: &[String],
        value: &[String],
    ) -> io::Result<Value> {
        self.desktop_settings_command(&[
            OsString::from("favorites-set"),
            OsString::from("--root-path"),
            root.as_os_str().to_owned(),
            OsString::from("--expected"),
            OsString::from(serde_json::to_string(expected)?),
            OsString::from("--value"),
            OsString::from(serde_json::to_string(value)?),
        ])
    }

    /// Separate verbs ensure an older Host cannot silently interpret a
    /// scoped request as the registered workspace's root scope.
    pub fn git_favorites_for_directory(
        &self,
        root: &Path,
        directory: &str,
    ) -> io::Result<WorkspaceGitFavorites> {
        let root_str = root.to_str().ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidInput, "Workspace path is not valid UTF-8")
        })?;
        let response = self.rpc_json_with_fallback(
            "gitFavorites.forDirectory",
            serde_json::json!({ "rootPath": root_str, "directory": directory }),
            || {
                self.desktop_settings_command(&[
                    OsString::from("favorites-scoped-get"),
                    OsString::from("--root-path"),
                    root.as_os_str().to_owned(),
                    OsString::from("--directory"),
                    OsString::from(directory),
                ])
            },
        )?;
        validate_desktop_settings_response(Some("favorites-scoped-get"), &response)?;
        parse_scoped_git_favorites(&response, directory)
    }

    pub fn git_favorites_cas_for_directory(
        &self,
        root: &Path,
        directory: &str,
        scope: &str,
        expected: &[String],
        value: &[String],
    ) -> io::Result<WorkspaceGitFavorites> {
        let response = self.desktop_settings_command(&[
            OsString::from("favorites-scoped-set"),
            OsString::from("--root-path"),
            root.as_os_str().to_owned(),
            OsString::from("--directory"),
            OsString::from(directory),
            OsString::from("--expected-scope"),
            OsString::from(scope),
            OsString::from("--expected"),
            OsString::from(serde_json::to_string(expected)?),
            OsString::from("--value"),
            OsString::from(serde_json::to_string(value)?),
        ])?;
        let parsed = parse_scoped_git_favorites(&response, directory)?;
        if parsed.scope_key != scope || parsed.branches != value {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Scoped favorites readback changed",
            ));
        }
        Ok(parsed)
    }

    /// Publish only the Native-owned local path map; no path is returned by
    /// the Host and nothing is placed in the command line or cloud settings.
    pub fn publish_agent_executables(
        &self,
        paths: &std::collections::BTreeMap<String, String>,
    ) -> io::Result<()> {
        let input = serde_json::to_vec(paths)?;
        let response = self.desktop_settings_command_with_input(
            &[
                OsString::from("publish-agent-executables"),
                OsString::from("--stdin"),
            ],
            Some(&input),
        )?;
        if response["published"] != true || response["count"].as_u64() != Some(paths.len() as u64) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Agent executable publication not confirmed",
            ));
        }
        Ok(())
    }

    /// Older GPUI builds saved the default Agent Profile in Native JSON.
    /// Migrate at most once in the Host; the Host checks the existing catalog
    /// and prefers an already saved Classic selection.
    pub fn desktop_settings_migrate_profile(&self, profile: Option<&str>) -> io::Result<Value> {
        let mut args = vec![OsString::from("migrate-profile")];
        if let Some(profile) = profile {
            args.push(OsString::from("--profile-id"));
            args.push(OsString::from(profile));
        }
        self.desktop_settings_command(&args)
    }

    pub fn desktop_settings_migrate_explorer(
        &self,
        show_hidden: bool,
        show_ignored: bool,
    ) -> io::Result<Value> {
        self.desktop_settings_command(&[
            OsString::from("migrate-explorer"),
            OsString::from("--show-hidden"),
            OsString::from(show_hidden.to_string()),
            OsString::from("--show-ignored"),
            OsString::from(show_ignored.to_string()),
        ])
    }

    /// Seed a persisted Native-only choice without overwriting Classic's
    /// existing Rust value. Never writes the legacy Native JSON.
    pub fn desktop_settings_migrate_two_row(&self, enabled: bool) -> io::Result<Value> {
        self.desktop_settings_command(&[
            OsString::from("migrate-two-row"),
            OsString::from("--enabled"),
            OsString::from(enabled.to_string()),
        ])
    }

    /// Read secret-free pin/revision metadata through the authenticated Host.
    pub fn host_tab_pin_list(&self, workspace_id: &str) -> io::Result<Vec<HostTabPinSnapshot>> {
        if workspace_id.is_empty() || workspace_id.len() > 256 {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid Host workspace",
            ));
        }
        let args = [
            OsString::from("pin-list"),
            OsString::from("--workspace-id"),
            OsString::from(workspace_id),
        ];
        // Keep both previous read-only wire contracts intact. Never
        // downgrade a mutation to an unguarded operation or retry on timeout/offline.
        let fetch_pin_list =
            |include_titles: bool, include_generation: bool| -> io::Result<Value> {
                let mut cli_args = args.to_vec();
                if include_titles {
                    cli_args.push(OsString::from("--include-titles"));
                }
                if include_generation {
                    cli_args.push(OsString::from("--include-title-generation"));
                }
                let value = self.rpc_json_with_fallback(
                    "tab.pin.list",
                    serde_json::json!({
                        "workspaceId": workspace_id,
                        "includeTitles": include_titles,
                        "includeTitleGeneration": include_generation,
                    }),
                    || self.desktop_settings_command(&cli_args),
                )?;
                validate_desktop_settings_response(Some("pin-list"), &value)?;
                Ok(value)
            };
        let should_downgrade = |error: &io::Error| {
            !matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::NotConnected)
        };
        let value = match fetch_pin_list(true, true) {
            Ok(value) => value,
            Err(error) if should_downgrade(&error) => match fetch_pin_list(true, false) {
                Ok(value) => value,
                Err(error) if should_downgrade(&error) => fetch_pin_list(false, false)?,
                Err(error) => return Err(error),
            },
            Err(error) => return Err(error),
        };
        parse_pin_snapshot(&value, workspace_id)
    }

    /// Shared scratch methods intentionally do not downgrade to an older
    /// unguarded CLI route. An older Host reports Unsupported and callers keep
    /// using their existing local recovery store.
    pub fn host_scratch_tabs(&self, workspace_id: &str) -> io::Result<Vec<HostScratchTab>> {
        let value = self.host_runtime_request("tab.list", serde_json::json!({
            "workspaceId": workspace_id,
        }))?;
        let tabs = value.as_array().ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidData, "Host omitted workspace Tabs")
        })?;
        let mut scratch = Vec::new();
        for tab in tabs {
            if tab.get("kind").and_then(Value::as_str) != Some("editor")
                || tab.pointer("/payload/untitled").and_then(Value::as_bool) != Some(true)
            {
                continue;
            }
            let (Some(id), Some(title)) = (
                tab.get("id").and_then(Value::as_str),
                tab.get("title").and_then(Value::as_str),
            ) else {
                return Err(io::Error::new(ErrorKind::InvalidData, "Invalid Host scratch Tab"));
            };
            scratch.push(HostScratchTab {
                workspace_id: workspace_id.to_owned(),
                id: id.to_owned(),
                title: title.to_owned(),
            });
        }
        Ok(scratch)
    }

    /// Read workspace tabs through the authenticated existing Host. Unknown
    /// kinds are retained in the Host store and ignored only by this view.
    pub fn host_workspace_tabs(&self, workspace_id: &str) -> io::Result<Vec<HostWorkspaceTabRecord>> {
        let value = self.host_runtime_request("tab.list", serde_json::json!({
            "workspaceId": workspace_id,
        }))?;
        serde_json::from_value(value)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
    }

    pub fn host_workspace_tab_upsert(
        &self,
        tab: &HostWorkspaceTabRecord,
    ) -> io::Result<HostWorkspaceTabRecord> {
        let value = self.host_runtime_request(
            "tab.upsert",
            serde_json::to_value(tab)
                .map_err(|error| io::Error::new(ErrorKind::InvalidInput, error))?,
        )?;
        let saved: HostWorkspaceTabRecord = serde_json::from_value(value)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
        if saved.id != tab.id
            || saved.workspace_id != tab.workspace_id
            || saved.kind != tab.kind
        {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Host saved a web-preview tab with a different identity",
            ));
        }
        Ok(saved)
    }

    pub fn host_workspace_tab_remove(&self, id: &str) -> io::Result<()> {
        let value = self.host_runtime_request("tab.remove", serde_json::json!({ "id": id }))?;
        if value.get("id").and_then(Value::as_str) != Some(id) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Host removed a different workspace tab",
            ));
        }
        Ok(())
    }

    pub fn host_supports_shared_scratch(&self) -> io::Result<bool> {
        if !self.has_control_file() {
            return Ok(false);
        }
        let status = match self.host_runtime_request("status.get", serde_json::json!({})) {
            Ok(status) => status,
            Err(error) if error.kind() == ErrorKind::Unsupported => return Ok(false),
            Err(error) => return Err(error),
        };
        Ok(status
            .get("runtimeCapabilities")
            .and_then(Value::as_array)
            .is_some_and(|capabilities| {
                capabilities
                    .iter()
                    .any(|capability| capability.as_str() == Some("sharedScratchTabsV1"))
            }))
    }

    pub fn host_scratch_ensure(
        &self,
        workspace_id: &str,
        tab_id: &str,
        title: &str,
    ) -> io::Result<HostScratchTab> {
        let value = self.host_runtime_request("tab.scratch.ensure", serde_json::json!({
            "workspaceId": workspace_id,
            "tabId": tab_id,
            "title": title,
        }))?;
        parse_host_scratch_tab(&value, workspace_id)
    }

    pub fn host_scratch_read(
        &self,
        workspace_id: &str,
        tab_id: &str,
    ) -> io::Result<HostScratchDocument> {
        let value = self.host_runtime_request("tab.scratch.read", serde_json::json!({
            "workspaceId": workspace_id,
            "tabId": tab_id,
        }))?;
        parse_host_scratch_document(&value, workspace_id, tab_id)
    }

    pub fn host_scratch_compare_and_set(
        &self,
        workspace_id: &str,
        tab_id: &str,
        expected_revision: u64,
        content: &str,
    ) -> io::Result<HostScratchDocument> {
        let value = self.host_runtime_request("tab.scratch.write", serde_json::json!({
            "workspaceId": workspace_id,
            "tabId": tab_id,
            "expectedRevision": expected_revision,
            "content": content,
        }))?;
        parse_host_scratch_document(&value, workspace_id, tab_id)
    }

    pub fn host_scratch_remove(&self, workspace_id: &str, tab_id: &str) -> io::Result<()> {
        self.host_runtime_request("tab.scratch.remove", serde_json::json!({
            "workspaceId": workspace_id,
            "tabId": tab_id,
        }))?
        .as_bool()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Host scratch remove was invalid"))?;
        Ok(())
    }

    pub fn host_scratch_rename(
        &self,
        workspace_id: &str,
        tab_id: &str,
        expected_title: &str,
        title: &str,
    ) -> io::Result<HostScratchTab> {
        let value = self.host_runtime_request("tab.scratch.rename", serde_json::json!({
            "workspaceId": workspace_id,
            "tabId": tab_id,
            "expectedTitle": expected_title,
            "title": title,
        }))?;
        parse_host_scratch_tab(&value, workspace_id)
    }

    /// All Host-persisted terminal tabs, including those opened by another
    /// desktop window, Classic, or an Agent's workspace.
    pub fn host_terminal_session_ids(&self) -> io::Result<HashSet<String>> {
        let workspaces = self.host_runtime_request("workspace.listAll", serde_json::json!({}))?;
        let workspaces = workspaces.as_array().ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidData, "Host omitted workspace inventory")
        })?;
        let mut workspace_ids = HashSet::new();
        let mut session_ids = HashSet::new();
        for workspace in workspaces {
            let workspace_id = workspace
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.trim().is_empty())
                .ok_or_else(|| {
                    io::Error::new(ErrorKind::InvalidData, "Host workspace inventory was invalid")
                })?;
            if !workspace_ids.insert(workspace_id) {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "Host workspace inventory contained duplicate IDs",
                ));
            }
            let tabs = self.host_runtime_request(
                "tab.list",
                serde_json::json!({"workspaceId": workspace_id}),
            )?;
            let tabs = tabs.as_array().ok_or_else(|| {
                io::Error::new(ErrorKind::InvalidData, "Host omitted workspace tab inventory")
            })?;
            for tab in tabs {
                let kind = tab.get("kind").and_then(Value::as_str).ok_or_else(|| {
                    io::Error::new(ErrorKind::InvalidData, "Host tab inventory was invalid")
                })?;
                if kind != "terminal" {
                    continue;
                }
                if tab.get("workspaceId").and_then(Value::as_str) != Some(workspace_id) {
                    return Err(io::Error::new(
                        ErrorKind::InvalidData,
                        "Host tab inventory crossed workspace scope",
                    ));
                }
                let tab_id = tab
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|id| !id.trim().is_empty())
                    .ok_or_else(|| {
                        io::Error::new(ErrorKind::InvalidData, "Host terminal tab ID was invalid")
                    })?;
                let payload = tab.get("payload").and_then(Value::as_object).ok_or_else(|| {
                    io::Error::new(ErrorKind::InvalidData, "Host terminal tab payload was invalid")
                })?;
                let session_id = match payload.get("terminalSessionId") {
                    None | Some(Value::Null) => tab_id,
                    Some(value) => match value.as_str() {
                        Some(id) if !id.trim().is_empty() => id,
                        Some(_) => tab_id,
                        None => {
                            return Err(io::Error::new(
                                ErrorKind::InvalidData,
                                "Host terminal tab session ID was invalid",
                            ));
                        }
                    },
                };
                session_ids.insert(session_id.to_owned());
            }
        }
        Ok(session_ids)
    }

    fn host_runtime_request(&self, method: &str, payload: Value) -> io::Result<Value> {
        if !self.has_control_file() {
            return Err(io::Error::new(ErrorKind::NotConnected, "Runtime Host is offline"));
        }
        self.rpc_client
            .request(method, payload)
            .map_err(|error| error.into_io())
    }

    /// Never accept a stale/recycled Terminal or persist an optimistic pin.
    pub fn host_tab_pin_compare_and_set(
        &self,
        observed: &HostTabPinSnapshot,
        pinned: bool,
    ) -> io::Result<HostTabPinSnapshot> {
        let session = observed.terminal_session_id.as_deref().ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidInput, "Tab has no Host Terminal session")
        })?;
        let value = self.desktop_settings_command(&[
            OsString::from("pin-set"),
            OsString::from("--workspace-id"),
            OsString::from(&observed.workspace_id),
            OsString::from("--id"),
            OsString::from(&observed.id),
            OsString::from("--expected-updated-at"),
            OsString::from(&observed.updated_at),
            OsString::from("--expected-pinned"),
            OsString::from(observed.pinned.to_string()),
            OsString::from("--pinned"),
            OsString::from(pinned.to_string()),
            OsString::from("--expected-terminal-session-id"),
            OsString::from(session),
        ])?;
        let mut next = parse_pin_readback(&value, observed, pinned)?;
        // Pin CAS preserves the title metadata in the same transaction.
        next.title = observed.title.clone();
        next.manual_title = observed.manual_title;
        next.title_generation = observed.title_generation.clone();
        Ok(next)
    }

    pub fn host_tab_title_compare_and_set(
        &self,
        observed: &HostTabPinSnapshot,
        title: &str,
    ) -> io::Result<HostTabPinSnapshot> {
        if !valid_host_title(title) || observed.title.is_none() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Host title unavailable or invalid",
            ));
        }
        let session = observed.terminal_session_id.as_deref().ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidInput, "Tab has no Host Terminal session")
        })?;
        let input = serde_json::to_vec(
            &serde_json::json!({"expectedTitle": observed.title, "title": title.trim()}),
        )?;
        let value = self.desktop_settings_command_with_input(
            &[
                OsString::from("title-set"),
                OsString::from("--workspace-id"),
                OsString::from(&observed.workspace_id),
                OsString::from("--id"),
                OsString::from(&observed.id),
                OsString::from("--expected-updated-at"),
                OsString::from(&observed.updated_at),
                OsString::from("--expected-terminal-session-id"),
                OsString::from(session),
                OsString::from("--stdin"),
            ],
            Some(&input),
        )?;
        parse_title_readback(&value, observed, title)
    }

    /// Gives up the name of the user, so the tab shows its work again.
    pub fn host_tab_use_automatic_title(&self, observed: &HostTabPinSnapshot) -> io::Result<()> {
        let value = self.desktop_settings_command(&[
            OsString::from("title-automatic"),
            OsString::from("--id"),
            OsString::from(&observed.id),
        ])?;
        if value["id"].as_str() != Some(observed.id.as_str()) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Host title readback mismatch",
            ));
        }
        Ok(())
    }

    /// Short queue acknowledgement; the Host owns the model process.
    pub fn host_tab_generate_title(
        &self,
        observed: &HostTabPinSnapshot,
    ) -> io::Result<HostTabPinSnapshot> {
        let generation = observed
            .title_generation
            .as_ref()
            .filter(|state| state.valid() && !state.pending())
            .ok_or_else(|| {
                io::Error::new(ErrorKind::InvalidInput, "Host title generation unavailable")
            })?;
        let session = observed
            .terminal_session_id
            .as_deref()
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "Host Tab has no session"))?;
        let value = self.desktop_settings_command(&[
            OsString::from("title-generate"),
            OsString::from("--workspace-id"),
            OsString::from(&observed.workspace_id),
            OsString::from("--id"),
            OsString::from(&observed.id),
            OsString::from("--terminal-session-id"),
            OsString::from(session),
            OsString::from("--expected-title-guard"),
            OsString::from(&generation.guard),
        ])?;
        parse_title_generation_readback(&value, observed)
    }

    pub fn desktop_settings_compare_and_set(
        &self,
        path: &str,
        expected: &Value,
        next: &Value,
    ) -> io::Result<Value> {
        if !alera_core::desktop_settings_contract::cli_writable(path) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Unknown shared Settings path",
            ));
        }
        if matches!(path, "keyboard.overrides" | "keyboard.terminalPolicy")
            && (!alera_core::desktop_settings_contract::cli_set_value_allowed(path, expected)
                || !alera_core::desktop_settings_contract::cli_set_value_allowed(path, next))
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid or oversized shared keyboard setting",
            ));
        }
        let snapshot = self.rpc_json_with_fallback(
            "desktopSettings.compareAndSet",
            serde_json::json!({
                "path": path,
                "expectedValue": expected,
                "value": next,
            }),
            || {
                self.desktop_settings_command(&[
                    OsString::from("set"),
                    OsString::from("--path"),
                    OsString::from(path),
                    OsString::from("--expected"),
                    OsString::from(expected.to_string()),
                    OsString::from("--value"),
                    OsString::from(next.to_string()),
                ])
            },
        )?;
        validate_desktop_settings_response(Some("set"), &snapshot)?;
        validate_desktop_settings_cas_readback(path, next, &snapshot)?;
        Ok(snapshot)
    }

    /// Read only the Host-owned manual Project/Worktree order. No local shadow.
    pub fn sidebar_order_snapshot(&self) -> io::Result<SidebarOrderPrefs> {
        let response = self.desktop_settings_command(&[OsString::from("sidebar-order-get")])?;
        SidebarOrderPrefs::from_json(&response)
    }

    pub fn set_sidebar_sort(&self, kind: &str, mode: &str) -> io::Result<SidebarOrderPrefs> {
        if !matches!(kind, "project" | "workspace")
            || !matches!(mode, "name" | "recent" | "activity" | "manual")
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid sidebar sort",
            ));
        }
        let response = self.desktop_settings_command(&[
            OsString::from("sidebar-sort-set"),
            OsString::from("--kind"),
            OsString::from(kind),
            OsString::from("--mode"),
            OsString::from(mode),
        ])?;
        let prefs = SidebarOrderPrefs::from_json(&response)?;
        if (kind == "project" && prefs.project_sort != mode)
            || (kind == "workspace" && prefs.workspace_sort != mode)
        {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Sidebar sort was not confirmed",
            ));
        }
        Ok(prefs)
    }

    pub fn move_sidebar_order(
        &self,
        kind: &str,
        source_id: &str,
        target_id: &str,
        visible_order: &[String],
    ) -> io::Result<SidebarOrderPrefs> {
        if !matches!(kind, "project" | "workspace")
            || source_id.is_empty()
            || source_id == target_id
            || visible_order.len() > 512
            || !visible_order.iter().any(|id| id == source_id)
            || !visible_order.iter().any(|id| id == target_id)
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid sidebar drag",
            ));
        }
        let encoded = serde_json::to_string(visible_order)
            .map_err(|error| io::Error::new(ErrorKind::InvalidInput, error))?;
        let response = self.desktop_settings_command(&[
            OsString::from("sidebar-order-move"),
            OsString::from("--kind"),
            OsString::from(kind),
            OsString::from("--source-id"),
            OsString::from(source_id),
            OsString::from("--target-id"),
            OsString::from(target_id),
            OsString::from("--visible-order"),
            OsString::from(encoded),
        ])?;
        SidebarOrderPrefs::from_json(&response)
    }

    pub fn private_cloud_status(&self) -> io::Result<Value> {
        self.desktop_settings_command(&["private-cloud-get".into()])
    }

    pub fn private_cloud_set_origin(&self, origin: &str) -> io::Result<Value> {
        self.desktop_settings_command(&[
            "private-cloud-set-origin".into(),
            "--origin".into(),
            origin.into(),
        ])
    }

    pub fn private_cloud_set_enabled(
        &self,
        expected_origin: &str,
        enabled: bool,
    ) -> io::Result<Value> {
        self.desktop_settings_command(&[
            "private-cloud-set-enabled".into(),
            "--expected-origin".into(),
            expected_origin.into(),
            "--enabled".into(),
            enabled.to_string().into(),
        ])
    }

    pub fn private_cloud_sign_in(&self, provider: &str) -> io::Result<Value> {
        if !matches!(provider, "google" | "github") {
            return Err(io::Error::other("Unsupported sign-in provider"));
        }
        self.desktop_settings_command(&[
            "private-cloud-sign-in".into(),
            "--provider".into(),
            provider.into(),
        ])
    }

    pub fn private_cloud_sign_in_local(
        &self,
        expected_origin: &str,
        login: &str,
        password: &str,
    ) -> io::Result<Value> {
        // Never pass credentials through argv, environment or the command log.
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct LocalSignIn<'a> {
            expected_origin: &'a str,
            login: &'a str,
            password: &'a str,
        }
        let mut input = serde_json::to_vec(&LocalSignIn {
            expected_origin,
            login,
            password,
        })
        .map_err(|_| io::Error::other("Invalid local sign-in input"))?;
        let result = self.desktop_settings_command_with_input(
            &["private-cloud-sign-in-local".into(), "--stdin".into()],
            Some(&input),
        );
        for byte in &mut input {
            unsafe { std::ptr::write_volatile(byte, 0) }
        }
        result
    }

    pub fn private_cloud_preferences(
        &self,
        action: &str,
        origin: &str,
        account: &str,
        operation: &Value,
    ) -> io::Result<Value> {
        if !matches!(
            action,
            "review"
                | "history"
                | "apply"
                | "retry"
                | "bots-review"
                | "bots-history"
                | "bots-apply"
                | "bots-retry"
        ) {
            return Err(io::Error::other("Unsupported preference action"));
        }
        let input = serde_json::to_vec(&serde_json::json!({
            "accountId":account,"expectedOrigin":origin,"operation":operation,
        }))
        .map_err(|_| io::Error::other("Invalid preference request"))?;
        if input.len() > 16384 {
            return Err(io::Error::other("Preference request too large"));
        }
        self.desktop_settings_command_with_input(
            &[
                "private-cloud-preferences".into(),
                "--action".into(),
                action.into(),
                "--stdin".into(),
            ],
            Some(&input),
        )
    }

    pub fn private_cloud_sign_out(&self) -> io::Result<Value> {
        self.desktop_settings_command(&["private-cloud-sign-out".into()])
    }

    pub fn private_cloud_cancel_sign_in(&self) -> io::Result<Value> {
        self.desktop_settings_command(&["private-cloud-cancel-sign-in".into()])
    }

    fn desktop_settings_command(&self, args: &[OsString]) -> io::Result<Value> {
        self.desktop_settings_command_with_input(args, None)
    }

    fn desktop_settings_command_with_input(
        &self,
        args: &[OsString],
        input: Option<&[u8]>,
    ) -> io::Result<Value> {
        if !self.runtime_dir.join("host.json").is_file()
            && !self.runtime_dir.join("runtime-host.json").is_file()
        {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        let mut command = windowless_command(&self.executable);
        command
            .arg("settings")
            .arg("--no-start")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .args(args)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        if let Some(input) = input {
            if let Err(error) = child
                .stdin
                .take()
                .ok_or_else(|| io::Error::other("Settings CLI stdin missing"))
                .and_then(|mut pipe| pipe.write_all(input))
            {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
        let limit = if args.first().and_then(|arg| arg.to_str()) == Some("automations") {
            1024 * 1024
        } else if args.iter().any(|arg| arg == "--include-titles") {
            512 * 1024
        } else {
            MAX_RESPONSE_BYTES
        };
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Settings CLI stdout missing"))?;
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout.take(limit + 1).read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let timeout = match args.first().and_then(|arg| arg.to_str()) {
            Some("skill-install") => Duration::from_secs(190),
            Some("shell-environment-reload") => Duration::from_secs(35),
            Some("private-cloud-sign-in-local") => Duration::from_secs(25),
            Some("private-cloud-preferences") => Duration::from_secs(70),
            Some("mobile-language-approval") => Duration::from_secs(30),
            _ => PROBE_TIMEOUT,
        };
        let status = match wait_with_timeout(&mut child, timeout) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("Settings CLI reader panicked"))??;
        if !status.success() {
            return Err(io::Error::other("Shared settings unavailable: Host/CLI missing feature, offline or conflicting edit"));
        }
        if bytes.len() as u64 > limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Settings response exceeded limit",
            ));
        }
        let response: Value = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if args.first().and_then(|arg| arg.to_str()) == Some("private-cloud-preferences") {
            let action = args.get(2).and_then(|arg| arg.to_str()).unwrap_or_default();
            validate_private_preference_response(action, &response)?;
        } else {
            validate_desktop_settings_response(
                args.first().and_then(|arg| arg.to_str()),
                &response,
            )?;
        }
        Ok(response)
    }

    /// Query Classic's persistent RuntimeStore using the existing CLI.
    /// Read-only; does not create an RPC session or start any Host.
    pub fn list_runtime_catalog(&self) -> io::Result<crate::runtime_catalog::RuntimeCatalog> {
        self.list_runtime_catalog_with_snapshot(
            &mut crate::worktree_manager::WorktreeReadSnapshot::default(),
        )
    }

    pub fn list_runtime_catalog_with_snapshot(
        &self,
        snapshot: &mut crate::worktree_manager::WorktreeReadSnapshot,
    ) -> io::Result<crate::runtime_catalog::RuntimeCatalog> {
        let projects = self.catalog_list_json("project")?;
        let workspaces = self.catalog_list_json("workspace")?;
        let tags = self.catalog_list_json("tag")?;
        let sections = self.catalog_list_json("workspace-section")?;
        let mut catalog = crate::runtime_catalog::parse_runtime_catalog_with_snapshot(
            &projects,
            &workspaces,
            snapshot,
        )?;
        crate::runtime_catalog::attach_runtime_tags(&mut catalog, &tags)?;
        crate::runtime_catalog::attach_runtime_sections(&mut catalog, &sections)?;
        Ok(catalog)
    }

    fn catalog_list_json(&self, noun: &str) -> io::Result<Value> {
        let (method, kind) = match noun {
            "project" => ("project.list", "projects"),
            "workspace" => ("workspace.listAll", "workspaces"),
            "tag" => ("workspaceTag.list", "tags"),
            "workspace-section" => ("workspaceSection.list", "workspaceSections"),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Only read-only project/workspace listings are allowed",
                ));
            }
        };
        if self.has_control_file() {
            let value = self.rpc_json_with_fallback(method, serde_json::json!({}), || {
                self.catalog_list_cli(noun)
            })?;
            return Ok(wrap_catalog_list_response(kind, value));
        }
        self.catalog_list_cli(noun)
    }

    fn catalog_list_cli(&self, noun: &str) -> io::Result<Value> {
        if !matches!(noun, "project" | "workspace" | "tag" | "workspace-section") {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Only read-only project/workspace listings are allowed",
            ));
        }
        let mut command = windowless_command(&self.executable);
        command
            .arg(if noun == "workspace-section" {
                "workspace"
            } else {
                noun
            })
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .arg(if noun == "workspace-section" {
                "section-list"
            } else {
                "list"
            });
        if noun == "workspace" {
            command.arg("--all");
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("CLI catalog stdout pipe unavailable"))?;
        const LIMIT: u64 = 512 * 1024;
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout.take(LIMIT + 1).read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let status = match wait_with_timeout(&mut child, PROBE_TIMEOUT) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("Catalog reader panicked"))??;
        if bytes.len() as u64 > LIMIT {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "CLI catalog output too large",
            ));
        }
        if !status.success() {
            return Err(io::Error::other("Alera CLI catalog query failed"));
        }
        serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    /// Use Classic's Host-managed create flow for registered projects.
    /// The Host owns Git, workspace registration and setup; GPUI never falls
    /// back to an unregistered Git checkout after a Host error.
    pub fn create_managed_workspace(
        &self,
        project_id: &str,
        project_root: &Path,
        branch: &str,
        reuse_existing_branch: bool,
    ) -> io::Result<PathBuf> {
        if project_id.is_empty()
            || project_id.starts_with('-')
            || project_id.len() > 128
            || !project_id.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
            })
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid project ID",
            ));
        }
        crate::worktree_manager::validate_branch(branch)?;

        let mut command = windowless_command(&self.executable);
        command
            .arg("workspace")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .arg("add")
            .arg("--project-id")
            .arg(project_id)
            .arg("--branch")
            .arg(branch);
        if reuse_existing_branch {
            command.arg("--reuse-existing-branch");
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Managed workspace create output unavailable"))?;
        const LIMIT: u64 = 512 * 1024;
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout.take(LIMIT + 1).read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let status = match wait_with_timeout(&mut child, Duration::from_secs(180)) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("Managed workspace output reader panicked"))??;
        if !status.success() {
            return Err(io::Error::other(
                "Classic Host rejected managed workspace creation",
            ));
        }
        if bytes.len() as u64 > LIMIT {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Managed workspace response too large",
            ));
        }
        let result: Value = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
        let path = result
            .pointer("/workspace/path")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                io::Error::new(ErrorKind::InvalidData, "Host omitted new workspace path")
            })?;
        let path = dunce::canonicalize(path)?;
        let manager = crate::worktree_manager::WorktreeManager::discover(project_root)?;
        if !manager
            .list()?
            .iter()
            .any(|entry| entry.path == path && !entry.is_primary)
        {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Host response is not a registered linked Git worktree",
            ));
        }
        Ok(path)
    }

    /// Sleep a Classic workspace, closing Host-managed tabs/sessions without
    /// deleting its branch, worktree or files. UI must confirm first.
    pub fn sleep_registered_workspace(&self, workspace_id: &str) -> io::Result<()> {
        validate_catalog_identifier(workspace_id)?;
        let mut command = windowless_command(&self.executable);
        command
            .arg("workspace")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .arg("sleep")
            .arg("--id")
            .arg(workspace_id)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        if !wait_with_timeout(&mut child, Duration::from_secs(60))?.success() {
            let mut reason = Vec::new();
            if let Some(stderr) = child.stderr.take() {
                stderr.take(4096).read_to_end(&mut reason)?;
            }
            let reason = String::from_utf8_lossy(&reason);
            return Err(io::Error::other(match reason.trim() {
                "" => "Classic Host workspace sleep refused".to_owned(),
                reason => reason.chars().take(1024).collect(),
            }));
        }
        Ok(())
    }

    /// Archive/restore only the registered metadata; Git branch and files
    /// are kept intact by Classic RuntimeStore.
    pub fn set_workspace_archived(&self, workspace_id: &str, archived: bool) -> io::Result<()> {
        validate_catalog_identifier(workspace_id)?;
        self.rpc_or_legacy_when_online(
            "workspace.setArchived",
            serde_json::json!({ "id": workspace_id, "archived": archived }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg(if archived { "archive" } else { "restore" })
                    .arg("--id")
                    .arg(workspace_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other("Classic workspace archive/restore failed"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Move a registered workspace into an existing Classic section, or into
    /// Others when section_id is None. Never create a duplicate local section.
    pub fn set_workspace_section(
        &self,
        workspace_id: &str,
        section_id: Option<&str>,
    ) -> io::Result<()> {
        validate_catalog_identifier(workspace_id)?;
        if let Some(id) = section_id {
            validate_catalog_identifier(id)?;
        }
        self.rpc_or_legacy_when_online(
            "workspaceSection.setForWorkspace",
            serde_json::json!({ "workspaceId": workspace_id, "sectionId": section_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("section-set")
                    .arg("--workspace-id")
                    .arg(workspace_id);
                if let Some(id) = section_id {
                    command.arg("--section-id").arg(id);
                } else {
                    command.arg("--clear");
                }
                command
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other("Classic workspace section update failed"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    pub fn remove_workspace_section(&self, section_id: &str) -> io::Result<()> {
        validate_catalog_identifier(section_id)?;
        self.rpc_or_legacy_when_online(
            "workspaceSection.remove",
            serde_json::json!({ "id": section_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("section-remove")
                    .arg("--id")
                    .arg(section_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other("Classic section removal refused"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    pub fn create_workspace_section(&self, workspace_id: &str, name: &str) -> io::Result<()> {
        validate_catalog_identifier(workspace_id)?;
        validate_display_name(name)?;
        if name.eq_ignore_ascii_case("Others") {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Others is a reserved section",
            ));
        }
        self.rpc_or_legacy_when_online(
            "workspaceSection.create",
            serde_json::json!({ "workspaceId": workspace_id, "name": name }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("section-create")
                    .arg("--workspace-id")
                    .arg(workspace_id)
                    .arg("--name")
                    .arg(name)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other(
                        "Classic workspace section creation failed",
                    ));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Change one registered RuntimeStore workspace only after a user action.
    /// No direct SQLite writes, no Host startup, no Git worktree mutation.
    pub fn set_workspace_pinned(&self, workspace_id: &str, pinned: bool) -> io::Result<()> {
        if workspace_id.is_empty()
            || workspace_id.starts_with('-')
            || workspace_id.len() > 128
            || !workspace_id.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
            })
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid workspace ID",
            ));
        }
        self.rpc_or_legacy_when_online(
            "workspace.setPinned",
            serde_json::json!({ "id": workspace_id, "isPinned": pinned }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg(if pinned { "pin" } else { "unpin" })
                    .arg("--id")
                    .arg(workspace_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                let status = wait_with_timeout(&mut child, PROBE_TIMEOUT)?;
                if !status.success() {
                    return Err(io::Error::other("Alera CLI workspace pin/unpin failed"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Link or unlink existing Classic RuntimeStore workspaces without
    /// moving their Git paths, Git branches, or native PTY ownership.
    pub fn set_workspace_parent(
        &self,
        parent_id: &str,
        child_id: &str,
        link: bool,
    ) -> io::Result<()> {
        validate_catalog_identifier(parent_id)?;
        validate_catalog_identifier(child_id)?;
        if parent_id == child_id {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "A workspace cannot be its own parent",
            ));
        }
        self.rpc_or_legacy_when_online(
            if link {
                "workspaceRelation.link"
            } else {
                "workspaceRelation.unlink"
            },
            serde_json::json!({
                "parentWorkspaceId": parent_id,
                "childWorkspaceId": child_id,
            }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg(if link { "link" } else { "unlink" })
                    .arg("--parent-workspace-id")
                    .arg(parent_id)
                    .arg("--child-workspace-id")
                    .arg(child_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other(
                        "Classic workspace relation change rejected",
                    ));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Create a globally shared Classic tag using Host uniqueness checks.
    pub fn create_workspace_tag(&self, name: &str) -> io::Result<String> {
        validate_display_name(name)?;
        if name.len() > 64 {
            return Err(io::Error::new(ErrorKind::InvalidInput, "Tag name too long"));
        }
        let value = self.rpc_json_with_fallback(
            "workspaceTag.create",
            serde_json::json!({ "name": name }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("tag")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("create")
                    .arg("--name")
                    .arg(name)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                let stdout = child
                    .stdout
                    .take()
                    .ok_or_else(|| io::Error::other("Tag creation output unavailable"))?;
                const LIMIT: u64 = 16 * 1024;
                let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
                    let mut bytes = Vec::new();
                    stdout.take(LIMIT + 1).read_to_end(&mut bytes)?;
                    Ok(bytes)
                });
                let status = match wait_with_timeout(&mut child, PROBE_TIMEOUT) {
                    Ok(status) => status,
                    Err(error) => {
                        let _ = reader.join();
                        return Err(error);
                    }
                };
                let bytes = reader
                    .join()
                    .map_err(|_| io::Error::other("Tag reader panicked"))??;
                if !status.success() || bytes.len() as u64 > LIMIT {
                    return Err(io::Error::other("Classic tag creation refused"));
                }
                serde_json::from_slice(&bytes)
                    .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
            },
        )?;
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Created tag missing ID"))?;
        validate_catalog_identifier(id)?;
        Ok(id.to_string())
    }

    /// Remove a globally shared Classic tag only after native UI double confirmation.
    /// Classic Host clears all workspace assignments in the same registry.
    pub fn remove_global_tag(&self, tag_id: &str) -> io::Result<()> {
        validate_catalog_identifier(tag_id)?;
        self.rpc_or_legacy_when_online(
            "workspaceTag.remove",
            serde_json::json!({ "id": tag_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("tag")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("remove")
                    .arg("--id")
                    .arg(tag_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other("Classic Host refused global tag removal"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Assign or remove a Classic RuntimeStore workspace tag.
    pub fn set_workspace_tag(
        &self,
        workspace_id: &str,
        tag_id: &str,
        assign: bool,
    ) -> io::Result<()> {
        validate_catalog_identifier(workspace_id)?;
        validate_catalog_identifier(tag_id)?;
        self.rpc_or_legacy_when_online(
            if assign {
                "workspaceTag.assign"
            } else {
                "workspaceTag.unassign"
            },
            serde_json::json!({ "workspaceId": workspace_id, "tagId": tag_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("workspace")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg(if assign { "tag" } else { "untag" })
                    .arg("--workspace-id")
                    .arg(workspace_id)
                    .arg("--tag-id")
                    .arg(tag_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other("Classic workspace tag change rejected"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Query Classic Host for removal impact, without modifying any project.
    pub fn preview_project_removal(&self, project_id: &str) -> io::Result<ProjectRemovalPreview> {
        validate_catalog_identifier(project_id)?;
        let value = self.rpc_json_with_fallback(
            "project.remove.preview",
            serde_json::json!({ "id": project_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("project")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("remove-preview")
                    .arg("--id")
                    .arg(project_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                let stdout = child
                    .stdout
                    .take()
                    .ok_or_else(|| io::Error::other("Remove preview stdout unavailable"))?;
                const LIMIT: u64 = 16 * 1024;
                let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
                    let mut bytes = Vec::new();
                    stdout.take(LIMIT + 1).read_to_end(&mut bytes)?;
                    Ok(bytes)
                });
                let status = match wait_with_timeout(&mut child, PROBE_TIMEOUT) {
                    Ok(status) => status,
                    Err(error) => {
                        let _ = reader.join();
                        return Err(error);
                    }
                };
                let bytes = reader
                    .join()
                    .map_err(|_| io::Error::other("Remove preview reader panicked"))??;
                if !status.success() || bytes.len() as u64 > LIMIT {
                    return Err(io::Error::other(
                        "Classic project remove preview unavailable",
                    ));
                }
                serde_json::from_slice(&bytes)
                    .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
            },
        )?;
        if value.get("projectId").and_then(Value::as_str) != Some(project_id) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Removal preview identity mismatch",
            ));
        }
        Ok(ProjectRemovalPreview {
            workspace_count: value
                .get("workspaceCount")
                .and_then(Value::as_u64)
                .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Missing workspace count"))?,
            tab_count: value
                .get("tabCount")
                .and_then(Value::as_u64)
                .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Missing tab count"))?,
            active_session_count: value
                .get("activeSessionCount")
                .and_then(Value::as_u64)
                .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Missing session count"))?,
            has_config_override: value
                .get("hasConfigOverride")
                .and_then(Value::as_bool)
                .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Missing config flag"))?,
        })
    }

    /// Forget a Classic project record after its impact preview has been
    /// shown and repeated. Host cleanup stops its sessions; repository files
    /// and Git worktrees are retained.
    pub fn remove_project_record(
        &self,
        project_id: &str,
        preview: &ProjectRemovalPreview,
    ) -> io::Result<()> {
        validate_catalog_identifier(project_id)?;
        if &self.preview_project_removal(project_id)? != preview {
            return Err(io::Error::new(
                ErrorKind::WouldBlock,
                "Project impact changed; review removal preview again",
            ));
        }
        self.rpc_or_legacy_when_online(
            "project.remove",
            serde_json::json!({ "id": project_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("project")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("remove")
                    .arg("--id")
                    .arg(project_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other("Classic Host refused project removal"));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Fetch the complete effective ProjectConfig and exact source using the
    /// existing Host resolver. Unlike config-show, this includes repo files.
    pub fn read_project_settings_document(
        &self,
        project_id: &str,
    ) -> io::Result<HostProjectSettingsDocument> {
        validate_catalog_identifier(project_id)?;
        let response = self.rpc_or_legacy_when_online(
            "projectConfig.effective",
            serde_json::json!({ "projectId": project_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("project")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("config-effective")
                    .arg("--id")
                    .arg(project_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                let stdout = child
                    .stdout
                    .take()
                    .ok_or_else(|| io::Error::other("Config stdout unavailable"))?;
                const LIMIT: u64 = 64 * 1024;
                let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
                    let mut bytes = Vec::new();
                    stdout.take(LIMIT + 1).read_to_end(&mut bytes)?;
                    Ok(bytes)
                });
                let status = match wait_with_timeout(&mut child, PROBE_TIMEOUT) {
                    Ok(status) => status,
                    Err(error) => {
                        let _ = reader.join();
                        return Err(error);
                    }
                };
                let bytes = reader
                    .join()
                    .map_err(|_| io::Error::other("Config reader panicked"))??;
                if !status.success() {
                    return Err(io::Error::other("Classic project settings unavailable"));
                }
                if bytes.len() as u64 > LIMIT {
                    return Err(io::Error::new(
                        ErrorKind::InvalidData,
                        "Project config too large",
                    ));
                }
                serde_json::from_slice(&bytes)
                    .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
            },
        )?;
        let response = if response.get("kind").is_some() {
            response
        } else {
            serde_json::json!({
                "kind": "projectConfig",
                "projectId": project_id,
                "origin": response.get("origin").cloned().unwrap_or(Value::Null),
                "config": response.get("config").cloned().unwrap_or(Value::Null),
                "error": response.get("error").cloned().unwrap_or(Value::Null),
            })
        };
        parse_host_project_settings_document(&response, project_id)
    }

    pub fn read_project_settings(&self, project_id: &str) -> io::Result<Value> {
        self.read_project_settings_document(project_id)
            .map(|document| document.config)
    }

    /// Explicitly remove only the Host UI override; never modify alera.toml.
    /// No implicit Host start or direct RuntimeStore/SQLite access in Native.
    pub fn clear_project_settings_override(&self, project_id: &str) -> io::Result<()> {
        validate_catalog_identifier(project_id)?;
        self.rpc_or_legacy_when_online(
            "projectConfig.remove",
            serde_json::json!({ "projectId": project_id }),
            || {
                let mut command = windowless_command(&self.executable);
                command
                    .arg("project")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("config-clear")
                    .arg("--id")
                    .arg(project_id)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other(
                        "Host refused ProjectConfig override removal or CLI is outdated",
                    ));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    pub fn write_project_settings(&self, project_id: &str, json: &str) -> io::Result<()> {
        validate_catalog_identifier(project_id)?;
        if json.is_empty() || json.len() > 32 * 1024 {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid project config length",
            ));
        }
        let parsed: Value = serde_json::from_str(json)
            .map_err(|error| io::Error::new(ErrorKind::InvalidInput, error))?;
        if !parsed.is_object() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Project settings must be a JSON object",
            ));
        }
        self.rpc_or_legacy_when_online(
            "projectConfig.upsert",
            serde_json::json!({ "projectId": project_id, "config": parsed }),
            || {
                // The Alera CLI validates against the complete ProjectConfig type.
                // Avoid enabling RuntimeStore/SQLx in the standalone GPUI binary.
                // Use its explicit stdin sentinel rather than passing the entire
                // ProjectConfig in argv: worktree setup commands and prompt text may
                // contain secrets. Older CLI versions refuse this mode safely.
                let mut command = windowless_command(&self.executable);
                command
                    .arg("project")
                    .arg("--json")
                    .arg("--runtime-dir")
                    .arg(&self.runtime_dir)
                    .arg("config-set")
                    .arg("--id")
                    .arg(project_id)
                    .arg("--config-json")
                    .arg("-")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                let mut child = command.spawn()?;
                let mut stdin = child
                    .stdin
                    .take()
                    .ok_or_else(|| io::Error::other("Project config stdin pipe missing"))?;
                if let Err(error) = stdin.write_all(json.as_bytes()) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
                drop(stdin); // Required: signal end of input before CLI validates.
                if !wait_with_timeout(&mut child, PROBE_TIMEOUT)?.success() {
                    return Err(io::Error::other(
                        "Classic project config update refused or CLI lacks stdin support",
                    ));
                }
                Ok(Value::Null)
            },
        )?;
        Ok(())
    }

    /// Rename an existing RuntimeStore record. Neither Git path nor branch is changed.
    pub fn rename_catalog_record(&self, noun: &str, record_id: &str, name: &str) -> io::Result<()> {
        if !matches!(noun, "project" | "workspace") {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid catalog record kind",
            ));
        }
        validate_catalog_identifier(record_id)?;
        validate_display_name(name)?;
        let (method, payload) = if noun == "project" {
            (
                "project.rename",
                serde_json::json!({ "id": record_id, "name": name }),
            )
        } else {
            (
                "workspace.rename",
                serde_json::json!({ "workspaceId": record_id, "name": name }),
            )
        };
        self.rpc_or_legacy_when_online(method, payload, || {
            let mut command = windowless_command(&self.executable);
            command
                .arg(noun)
                .arg("--json")
                .arg("--runtime-dir")
                .arg(&self.runtime_dir)
                .arg("rename")
                .arg("--id")
                .arg(record_id)
                .arg("--name")
                .arg(name)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let mut child = command.spawn()?;
            let status = wait_with_timeout(&mut child, PROBE_TIMEOUT)?;
            if !status.success() {
                return Err(io::Error::other(format!(
                    "Classic {noun} rename was rejected"
                )));
            }
            Ok(Value::Null)
        })?;
        Ok(())
    }

    /// False as well while the Host cannot answer.
    pub fn host_can_delete_branches(&self) -> bool {
        self.runtime_status_bytes()
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .is_some_and(|status| {
                status["host"]["runtimeCapabilities"]
                    .as_array()
                    .is_some_and(|known| {
                        known
                            .iter()
                            .any(|name| name == "workspaceRemovalBranchChoiceV1")
                    })
            })
    }

    /// Host-managed cleanup of a *registered* worktree, never a direct Git
    /// prune. The Host revalidates the exact checkout and removes it without
    /// force. The local branch is kept unless `branch` is given.
    pub fn remove_registered_worktree(
        &self,
        workspace_id: &str,
        project_root: &Path,
        target: &Path,
        continued: bool,
        branch: Option<&BranchRemoval>,
        mut on_step: impl FnMut(WorktreeStep),
    ) -> io::Result<RemovalOutcome> {
        validate_catalog_identifier(workspace_id)?;
        let manager = crate::worktree_manager::WorktreeManager::discover(project_root)?;
        // Require the exact managed checkout under primary/.worktrees, a clean
        // status, and no locked/stale checkout, without deleting anything yet.
        let target = if continued && !manager.list()?.iter().any(|entry| entry.path == target) {
            // Git gave this folder up in an earlier attempt. Only the Host
            // knows whether it may finish the rest.
            target.to_path_buf()
        } else {
            manager.preflight_remove(target)?
        };
        // Never remove the checkout that hosts this UI or its CLI binary.
        for location in [
            std::env::current_exe(),
            dunce::canonicalize(&self.executable),
        ] {
            if let Ok(path) = location.and_then(|path| dunce::canonicalize(path)) {
                if path.starts_with(&target) {
                    return Err(io::Error::other(
                        "Worktree contains the running Alera executable",
                    ));
                }
            }
        }
        let catalog = crate::runtime_catalog::parse_runtime_catalog(
            &self.catalog_list_json("project")?,
            &self.catalog_list_json("workspace")?,
        )?;
        let mut matches = catalog
            .workspaces
            .iter()
            .chain(catalog.unlisted.iter().filter(|_| continued))
            .filter(|entry| entry.path == target);
        let workspace = matches
            .next()
            .ok_or_else(|| io::Error::other("Worktree registration changed"))?;
        if workspace.id != workspace_id || matches.next().is_some() {
            return Err(io::Error::other(
                "Worktree registration is ambiguous or changed",
            ));
        }
        let root = dunce::canonicalize(project_root)?;
        if !catalog
            .projects
            .iter()
            .any(|project| project.id == workspace.project_id && project.root == root)
        {
            return Err(io::Error::other("Worktree project changed"));
        }
        let mut command = windowless_command(&self.executable);
        command
            .arg("workspace")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .arg("remove")
            .arg("--id")
            .arg(workspace_id)
            .arg(if branch.is_some() {
                "--delete-merged-branch"
            } else {
                "--keep-branch"
            })
            .arg("--expected-clean-path")
            .arg(&target)
            .arg("--close-sessions")
            .args(
                branch
                    .and_then(|branch| branch.confirmed_tip.as_ref())
                    .into_iter()
                    .flat_map(|tip| ["--confirm-unmerged", tip.as_str()]),
            )
            .env("ALERA_WORKSPACE_PROGRESS", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        on_step(WorktreeStep::Asked);
        // A dedicated deletion worker owns this wait. Do not kill the CLI
        // and release the local target fence while the Host still removes files.
        // The CLI writes only one short reason to stderr, so it cannot fill up.
        let mut child = command.spawn()?;
        let mut unmerged = None;
        if let Some(stdout) = child.stdout.take() {
            for line in io::BufRead::lines(io::BufReader::new(stdout)) {
                let Ok(line) = serde_json::from_str::<Value>(&line?) else {
                    continue;
                };
                if let Some(step) = line["progress"].as_str().and_then(WorktreeStep::from_host) {
                    on_step(step);
                }
                unmerged = unmerged.or_else(|| UnmergedBranch::from_refusal(&line));
            }
        }
        let output = child.wait_with_output()?;
        if !output.status.success() {
            if let Some(unmerged) = unmerged {
                return Ok(RemovalOutcome::BranchNotMerged(unmerged));
            }
            let reason = String::from_utf8_lossy(&output.stderr);
            let reason: String = reason.trim().chars().take(1024).collect();
            return Err(io::Error::other(format!(
                "Classic Host refused clean Worktree removal: {reason}"
            )));
        }
        Ok(RemovalOutcome::Removed)
    }

    /// Never start a host on behalf of the GPUI preview, and never read its
    /// control file's token. The CLI itself performs authenticated requests.
    pub fn probe(&self) -> io::Result<RuntimeStatus> {
        let bytes = self.runtime_status_bytes()?;
        parse_status(&bytes)
    }

    /// Read only policy bits from the authenticated, no-start Host probe.
    /// A legacy configurationCloudSyncEnabled bit does not prove that
    /// an explicitly configured self-hosted Cloud is in use.
    pub fn privacy_policy_snapshot(&self) -> io::Result<(Option<bool>, Option<bool>)> {
        parse_privacy_policy(&self.runtime_status_bytes()?)
    }

    /// Export only version facts, never the complete Host status document.
    pub fn diagnostics_metadata(&self) -> Value {
        let payload: Value = self
            .runtime_status_bytes()
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let host = &payload["host"];
        serde_json::json!({
            "version": host["runtimeHostVersion"].as_str(),
            "commit": host["runtimeHostCommit"].as_str(),
            "protocolVersion": host["protocolVersion"].as_u64(),
            "capabilities": host["runtimeCapabilities"].as_array().map(|values| values.iter().filter_map(Value::as_str).collect::<Vec<_>>()).unwrap_or_default(),
        })
    }

    pub fn diagnostics_log_directory(&self) -> PathBuf {
        self.runtime_dir.join("logs")
    }

    pub(crate) fn runtime_status_bytes(&self) -> io::Result<Vec<u8>> {
        if !self.has_control_file() {
            return Ok(br#"{"running":false}"#.to_vec());
        }
        match self.rpc_client.request("status.get", serde_json::json!({})) {
            Ok(host) => serde_json::to_vec(&serde_json::json!({
                "running": true,
                "host": host,
            }))
            .map_err(io::Error::other),
            Err(error) if error.kind == crate::native_rpc_client::RpcErrorKind::NotRunning => {
                Ok(br#"{"running":false}"#.to_vec())
            }
            Err(error)
                if error.kind == crate::native_rpc_client::RpcErrorKind::UnsupportedBridge =>
            {
                self.runtime_status_bytes_cli()
            }
            Err(error) => Err(error.into_io()),
        }
    }

    fn runtime_status_bytes_cli(&self) -> io::Result<Vec<u8>> {
        if !self.has_control_file() {
            return Ok(br#"{"running":false}"#.to_vec());
        }
        let mut command = windowless_command(&self.executable);
        command
            .arg("runtime")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .arg("status")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("CLI stdout pipe unavailable"))?;

        // Drain while the process runs: even unexpectedly large CLI output
        // cannot fill a pipe and hang the UI or the subprocess indefinitely.
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout
                .take(MAX_RESPONSE_BYTES + 1)
                .read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let status = match wait_with_timeout(&mut child, PROBE_TIMEOUT) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("CLI response reader panicked"))??;
        if !status.success() {
            return Err(io::Error::other(format!("Alera CLI returned {status}")));
        }
        if bytes.len() as u64 > MAX_RESPONSE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "CLI output exceeded 128 KiB",
            ));
        }
        Ok(bytes)
    }
}

fn parse_host_scratch_tab(value: &Value, workspace_id: &str) -> io::Result<HostScratchTab> {
    let id = value.get("id").and_then(Value::as_str);
    let title = value.get("title").and_then(Value::as_str);
    if value.get("workspaceId").and_then(Value::as_str) != Some(workspace_id)
        || value.get("kind").and_then(Value::as_str) != Some("editor")
        || value.pointer("/payload/untitled").and_then(Value::as_bool) != Some(true)
        || id.is_none_or(|id| !valid_scratch_tab_id(id))
        || title.is_none_or(|title| title.trim().is_empty() || title.len() > 512)
    {
        return Err(io::Error::new(ErrorKind::InvalidData, "Invalid Host scratch Tab"));
    }
    Ok(HostScratchTab {
        workspace_id: workspace_id.to_owned(),
        id: id.unwrap().to_owned(),
        title: title.unwrap().to_owned(),
    })
}

fn parse_host_scratch_document(
    value: &Value,
    workspace_id: &str,
    tab_id: &str,
) -> io::Result<HostScratchDocument> {
    let revision = value.get("revision").and_then(Value::as_u64);
    let content = value.get("content").and_then(Value::as_str);
    if value.get("workspaceId").and_then(Value::as_str) != Some(workspace_id)
        || value.get("tabId").and_then(Value::as_str) != Some(tab_id)
        || revision.is_none()
        || content.is_none_or(|text| text.len() > 4 * 1024 * 1024 || text.contains('\0'))
    {
        return Err(io::Error::new(ErrorKind::InvalidData, "Invalid Host scratch document"));
    }
    Ok(HostScratchDocument {
        workspace_id: workspace_id.to_owned(),
        tab_id: tab_id.to_owned(),
        revision: revision.unwrap(),
        content: content.unwrap().to_owned(),
    })
}

fn valid_scratch_tab_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn wrap_catalog_list_response(kind: &str, value: Value) -> Value {
    if value.is_array() {
        serde_json::json!({
            "kind": kind,
            "items": value,
            "filters": {},
        })
    } else {
        value
    }
}

fn parse_quota_enabled_order(response: &Value) -> io::Result<Vec<String>> {
    let order = response["enabledProviders"]
        .as_array()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Missing quota display order"))?;
    if order.len() > 11 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Too many quota providers",
        ));
    }
    let allowed = [
        "claude", "codex", "kimi", "grok", "cursor", "agy", "minimax", "zai", "devin", "opencode",
        "vibe",
    ];
    let mut safe = Vec::<String>::new();
    for value in order {
        let id = value
            .as_str()
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Invalid quota ID"))?;
        if !allowed.contains(&id) || safe.iter().any(|existing| existing == id) {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Unsupported quota ID",
            ));
        }
        safe.push(id.to_owned());
    }
    Ok(safe)
}

fn validate_catalog_identifier(id: &str) -> io::Result<()> {
    if id.is_empty()
        || id.starts_with('-')
        || id.len() > 128
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
    {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Invalid catalog record ID",
        ));
    }
    Ok(())
}

fn validate_display_name(name: &str) -> io::Result<()> {
    if name.is_empty()
        || name.len() > 256
        || name.trim() != name
        || name.chars().any(char::is_control)
    {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Invalid catalog display name",
        ));
    }
    Ok(())
}

/// Only exact terminal create forms; never accept arbitrary CLI arguments.
fn is_create_terminal_args(args: &[OsString]) -> bool {
    let valid = args
        .get(1)
        .and_then(|arg| arg.to_str())
        .and_then(|arg| arg.strip_prefix("--workspace-id="))
        .is_some_and(crate::external_terminal::valid_id);
    if !valid {
        return false;
    }
    let mut tail = args[2..].iter();
    let first = tail.next();
    let shell = if first.is_some_and(|arg| arg == "--if-empty") {
        tail.next()
    } else {
        first
    };
    if tail.next().is_some() {
        return false;
    }
    match shell {
        None => true,
        Some(value) => value
            .to_str()
            .and_then(|arg| arg.strip_prefix("--desktop-shell="))
            .is_some_and(|shell| {
                shell == "auto" || alera_core::windows_terminal_shell::valid_pwsh_shape(shell)
            }),
    }
}

#[cfg(test)]
#[test]
fn powershell7_terminal_create_allowlist_only_accepts_fixed_desktop_shell_shapes() {
    use crate::terminal::{create_desktop_shell_terminal_verb, create_terminal_verb};
    assert!(is_create_terminal_args(
        &create_terminal_verb("ws-123").unwrap()
    ));
    for initial in [true, false] {
        let args = create_desktop_shell_terminal_verb("ws-123", "auto", initial).unwrap();
        assert!(is_create_terminal_args(&args));
        let mut injected = args.clone();
        injected.push("--command=echo nope".into());
        assert!(!is_create_terminal_args(&injected));
    }
    for invalid in [
        "pwsh",
        "pwsh.exe",
        "cmd.exe",
        "auto --command=bad",
        "../pwsh.exe",
    ] {
        assert!(create_desktop_shell_terminal_verb("ws-123", invalid, false).is_err());
    }
    let legacy = vec![
        "create".into(),
        "--workspace-id=ws-123".into(),
        "--if-empty".into(),
    ];
    assert!(is_create_terminal_args(&legacy));
}

fn is_create_agent_terminal_args(args: &[OsString]) -> bool {
    if args.len() != 4 {
        return false;
    }
    let workspace = args[1]
        .to_str()
        .and_then(|s| s.strip_prefix("--workspace-id="));
    let agent = args[2].to_str().and_then(|s| s.strip_prefix("--agent-id="));
    let executable = args[3]
        .to_str()
        .and_then(|s| s.strip_prefix("--executable-path="));
    let valid_id = workspace.is_some_and(|id| {
        !id.is_empty()
            && id.len() <= 256
            && id.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
            })
    });
    valid_id
        && agent.is_some_and(|id| {
            alera_core::agent_descriptor::agent_descriptor(id).is_some_and(|desc| desc.id == id)
        })
        && executable.is_some_and(|value| {
            !value.is_empty()
                && value.len() <= 1024
                && !value.chars().any(|c| c.is_control())
                && Path::new(value).is_absolute()
                && Path::new(value).is_file()
        })
}

fn is_resize_terminal_args(args: &[OsString]) -> bool {
    if args.len() != 4 {
        return false;
    }
    let Some(handle) = args[1].to_str().and_then(|s| s.strip_prefix("--handle=")) else {
        return false;
    };
    let Some(cols) = args[2].to_str().and_then(|s| s.strip_prefix("--cols=")) else {
        return false;
    };
    let Some(rows) = args[3].to_str().and_then(|s| s.strip_prefix("--rows=")) else {
        return false;
    };
    !handle.is_empty()
        && handle.len() <= 128
        && handle
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
        && cols.parse::<u16>().is_ok_and(|n| (20..=512).contains(&n))
        && rows.parse::<u16>().is_ok_and(|n| (5..=200).contains(&n))
}

pub(crate) fn wait_with_timeout(
    child: &mut Child,
    timeout: Duration,
) -> io::Result<std::process::ExitStatus> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if started.elapsed() < timeout => thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Alera CLI status timed out",
                ));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
    }
}

fn parse_privacy_policy(bytes: &[u8]) -> io::Result<(Option<bool>, Option<bool>)> {
    let payload: Value = serde_json::from_slice(bytes).map_err(io::Error::other)?;
    if payload["running"] != true || !payload["host"].is_object() {
        return Err(io::Error::other("Runtime Host unavailable"));
    }
    Ok((
        payload["host"]["selfHostedCloudConfigured"].as_bool(),
        payload["host"]["crashReportingEnabled"].as_bool(),
    ))
}

fn parse_status(bytes: &[u8]) -> io::Result<RuntimeStatus> {
    let payload: Value = serde_json::from_slice(bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    match payload.get("running").and_then(Value::as_bool) {
        Some(true) => Ok(RuntimeStatus::Running {
            active_sessions: payload
                .get("host")
                .and_then(|host| host.get("activeSessions"))
                .and_then(Value::as_u64)
                .unwrap_or(0),
        }),
        Some(false) => Ok(RuntimeStatus::Stopped),
        None => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "CLI status response is missing running boolean",
        )),
    }
}

pub fn default_runtime_dir() -> PathBuf {
    // Classic Flutter stores its active Host under the app support directory,
    // NOT at the standalone CLI fallback ~/.alera/runtime. Prefer that
    // existing Host when no explicit runtime was requested. GPUI still never
    // reads the Host's authentication token or starts a second Host.
    let home: Option<OsString> =
        std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    let standalone_cli_dir = PathBuf::from(home.unwrap_or_else(|| OsString::from(".")))
        .join(".alera")
        .join("runtime");
    #[cfg(windows)]
    let classic_dir = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|appdata| {
            appdata
                .join("dev.leynier")
                .join("Alera")
                .join("terminal_host")
        });
    #[cfg(not(windows))]
    let classic_dir: Option<PathBuf> = None;
    choose_runtime_dir(
        std::env::var_os("ALERA_RUNTIME_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from),
        classic_dir,
        standalone_cli_dir,
    )
}

fn choose_runtime_dir(
    explicit: Option<PathBuf>,
    classic: Option<PathBuf>,
    standalone_cli: PathBuf,
) -> PathBuf {
    if let Some(path) = explicit {
        return path;
    }
    // Only inspect control-file *presence*. The authenticated CLI decides
    // whether the Host is live/compatible. Reading host.json in GPUI would
    // expose a credential that belongs exclusively to the Host and CLI.
    // The database counts too: while Classic's Host is replaced there is no
    // control file for a moment, and choosing the other folder then would start
    // a second Host with settings of its own.
    if let Some(path) = classic {
        if ["runtime-host.json", "host.json", "runtime.sqlite"]
            .iter()
            .any(|file| path.join(file).is_file())
        {
            return path;
        }
    }
    standalone_cli
}

/// Settings CLI shares a transport but different verbs have intentionally
/// different secret-free result contracts. Never interpret a pin-list array
/// or pin-set projection as a full DesktopSettings snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentHookSettingsSnapshot {
    pub revision: i64,
    pub switches: HashMap<String, bool>,
}

fn parse_versioned_agent_hook_settings(response: &Value) -> io::Result<AgentHookSettingsSnapshot> {
    let fields = response.as_object().ok_or_else(|| {
        io::Error::new(
            ErrorKind::InvalidData,
            "Host Agent Hooks reply is not an object",
        )
    })?;
    if fields.len() != 3
        || response.get("kind").and_then(Value::as_str) != Some("agentHookSettings")
    {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Unexpected Host Hook response",
        ));
    }
    let revision = response
        .get("revision")
        .and_then(Value::as_i64)
        .filter(|revision| *revision >= 0 && *revision < i64::MAX)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Host Hook revision missing"))?;
    let hooks = response
        .get("agentStatusHooks")
        .and_then(Value::as_object)
        .filter(|map| map.len() <= 64)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Invalid Host Hook switches"))?;
    let mut parsed = HashMap::with_capacity(hooks.len());
    for (agent, enabled) in hooks {
        if agent.is_empty()
            || agent.len() > 64
            || !agent.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'.' | b'-' | b'_')
            })
        {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Invalid Host Agent identity",
            ));
        }
        let enabled = enabled
            .as_bool()
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "Invalid Host Hook boolean"))?;
        parsed.insert(agent.clone(), enabled);
    }
    Ok(AgentHookSettingsSnapshot {
        revision,
        switches: parsed,
    })
}

fn parse_agent_hook_settings_snapshot(response: &Value) -> io::Result<HashMap<String, bool>> {
    Ok(parse_versioned_agent_hook_settings(response)?.switches)
}

fn validate_agent_hook_cas_readback(
    before: &AgentHookSettingsSnapshot,
    agent: &str,
    enabled: bool,
    response: &Value,
) -> io::Result<AgentHookSettingsSnapshot> {
    let after = parse_versioned_agent_hook_settings(response)?;
    let mut expected = before.switches.clone();
    if !expected.contains_key(agent) && expected.len() >= 64 {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Too many Agent Hooks",
        ));
    }
    let is_noop = before.switches.get(agent).copied().unwrap_or(false) == enabled;
    if !is_noop {
        expected.insert(agent.to_owned(), enabled);
    }
    let next_revision = if is_noop {
        before.revision
    } else {
        before
            .revision
            .checked_add(1)
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "Host Hook revision overflow"))?
    };
    if after.revision != next_revision || after.switches != expected {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Host Agent Hook CAS readback mismatch",
        ));
    }
    Ok(after)
}

/// The CLI may exit successfully while returning a stale/malformed Host
/// snapshot. Only acknowledge a Settings edit after the specific field reads
/// back as the requested value; do not confuse the two Client windows.
fn validate_desktop_settings_cas_readback(
    path: &str,
    next: &Value,
    snapshot: &Value,
) -> io::Result<()> {
    let readback = snapshot.get("values").and_then(|values| values.get(path));
    let matches_requested = readback.is_some_and(|readback| {
        if path == "terminal.fontSize" {
            readback
                .as_f64()
                .zip(next.as_f64())
                .is_some_and(|(a, b)| a == b)
        } else {
            readback == next
        }
    });
    if !matches_requested {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Shared settings Host CAS readback did not match requested value",
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "runtime_bridge_git_favorites_smoke.rs"]
mod git_favorites_host_smoke;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_project_config_preview_keeps_empty_repo_errors_and_unknown_origins_distinct() {
        let mut reply = serde_json::json!({
            "kind": "projectConfig", "projectId": "fixture", "origin": "repoFile",
            "config": {}, "error": "",
        });
        let parsed = parse_host_project_settings_document(&reply, "fixture").unwrap();
        assert_eq!(parsed.origin, HostProjectConfigOrigin::RepoFile);
        assert!(!parsed.repo_config_error);
        reply["error"] = "malformed input".into();
        let parsed = parse_host_project_settings_document(&reply, "fixture").unwrap();
        assert!(parsed.repo_config_error);
        assert_eq!(parsed.config, serde_json::json!({}));
        reply["origin"] = "future-origin".into();
        assert_eq!(
            parse_host_project_settings_document(&reply, "fixture")
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidData,
        );
    }

    #[test]
    fn effective_project_config_source_is_strict_and_does_not_expose_repo_parse_errors() {
        let override_doc = serde_json::json!({
            "kind": "projectConfig", "projectId": "p-1",
            "origin": "uiOverride", "error": null,
            "config": {"worktree": {"setup": ["export SECRET=hidden"]}},
        });
        let parsed = parse_host_project_settings_document(&override_doc, "p-1").unwrap();
        assert_eq!(parsed.origin, HostProjectConfigOrigin::UiOverride);
        assert_eq!(parsed.origin.label(), "UI override");
        assert!(!parsed.repo_config_error);
        assert_eq!(
            parsed.config["worktree"]["setup"][0],
            "export SECRET=hidden"
        );
        assert!(parse_host_project_settings_document(&override_doc, "p-2").is_err());
        let repo = serde_json::json!({
            "kind": "projectConfig", "projectId": "p-1",
            "origin": "repoFile", "error": "private parser error with path",
            "config": {},
        });
        let parsed = parse_host_project_settings_document(&repo, "p-1").unwrap();
        assert_eq!(parsed.origin, HostProjectConfigOrigin::RepoFile);
        assert!(parsed.repo_config_error);
        assert!(parse_host_project_settings_document(
            &serde_json::json!({
                "kind": "projectConfig", "projectId": "p-1", "origin": "other",
                "error": null, "config": {},
            }),
            "p-1"
        )
        .is_err());
        assert!(parse_host_project_settings_document(
            &serde_json::json!({
                "kind": "projectConfig", "projectId": "p-1", "origin": "none",
                "error": null, "config": "not-an-object",
            }),
            "p-1"
        )
        .is_err());
        assert!(parse_host_project_settings_document(
            &serde_json::json!({
                "kind": "projectConfig", "projectId": "p-1", "origin": "uiOverride",
                "error": "wrong origin error", "config": {},
            }),
            "p-1"
        )
        .is_err());
    }

    #[test]
    fn private_preference_cli_readback_requires_matching_action_and_safe_shape() {
        let review = serde_json::json!({"fingerprint":"a".repeat(64),"reviewStamp":"b".repeat(64),"headRevision":null,"sourceRevision":null,"pending":false,"differences":[
            {"path":"/desktop/settings/terminal/fontSize","local":16,"remote":null,"defaultChoice":"local"}
        ]});
        assert!(validate_private_preference_response("review", &review).is_ok());
        assert!(validate_private_preference_response("history", &review).is_err());
        assert!(
            validate_private_preference_response("review", &serde_json::json!({"values":{}}))
                .is_err()
        );
        let mut bad = review.clone();
        bad["differences"][0]["local"] = serde_json::json!("untrusted command");
        assert!(validate_private_preference_response("review", &bad).is_err());
        let mut bad = review.clone();
        bad["differences"][0]["path"] = serde_json::json!("/shared/agentProfiles/items/secret");
        assert!(validate_private_preference_response("review", &bad).is_err());
        let mut bad = review.clone();
        bad["reviewStamp"] = serde_json::json!("invalid");
        assert!(validate_private_preference_response("review", &bad).is_err());
        assert!(validate_private_preference_response(
            "history",
            &serde_json::json!({"revisions":[3,2,1]})
        )
        .is_ok());
        assert!(validate_private_preference_response(
            "history",
            &serde_json::json!({"revisions":[1,2]})
        )
        .is_err());
        assert!(validate_private_preference_response(
            "apply",
            &serde_json::json!({"localApplied":true,"pending":true})
        )
        .is_ok());
        assert!(validate_private_preference_response(
            "apply",
            &serde_json::json!({"pending":false})
        )
        .is_err());
        assert!(validate_private_preference_response(
            "retry",
            &serde_json::json!({"pending":false})
        )
        .is_ok());
        assert!(validate_private_preference_response(
            "retry",
            &serde_json::json!({"pending":true})
        )
        .is_err());
    }

    #[test]
    fn desktop_settings_workspace_directory_requires_scoped_readback_shape() {
        let fixture = serde_json::json!({"revision": 0, "workspaceDirectory": "C:/example"});
        let unset = serde_json::json!({"revision": 1, "workspaceDirectory": null});
        for verb in ["workspace-directory-get", "workspace-directory-set"] {
            assert!(validate_desktop_settings_response(Some(verb), &fixture).is_ok());
            assert!(validate_desktop_settings_response(Some(verb), &unset).is_ok());
            for malformed in [
                serde_json::json!({"values": {}}),
                serde_json::json!({"revision": -1, "workspaceDirectory": null}),
                serde_json::json!({"revision": 0, "workspaceDirectory": " \n"}),
                serde_json::json!({"revision": 0, "workspaceDirectory": "C:/x\t"}),
                serde_json::json!({"revision": 0, "workspaceDirectory": null, "unexpected": true}),
            ] {
                let error = validate_desktop_settings_response(Some(verb), &malformed).unwrap_err();
                assert_eq!(error.kind(), ErrorKind::InvalidData);
            }
        }
    }

    #[test]
    fn desktop_agent_publication_readback_requires_acknowledged_count() {
        let verb = Some("publish-agent-executables");
        for count in [0, 2] {
            assert!(validate_desktop_settings_response(
                verb,
                &serde_json::json!({"published":true,"count":count})
            )
            .is_ok());
        }
        for invalid in [
            serde_json::json!({"values":{}}),
            serde_json::json!({"published":false,"count":1}),
            serde_json::json!({"published":true}),
            serde_json::json!({"published":true,"count":-1}),
        ] {
            assert!(validate_desktop_settings_response(verb, &invalid).is_err());
        }
    }

    #[test]
    fn s03_shared_settings_cas_rejects_mismatched_or_missing_host_readback() {
        let correct = serde_json::json!({"values":{"editor.tabSize":8}});
        assert!(validate_desktop_settings_cas_readback(
            "editor.tabSize",
            &serde_json::json!(8),
            &correct
        )
        .is_ok());
        let stale = serde_json::json!({"values":{"editor.tabSize":7}});
        assert!(validate_desktop_settings_cas_readback(
            "editor.tabSize",
            &serde_json::json!(8),
            &stale
        )
        .is_err());
        assert!(validate_desktop_settings_cas_readback(
            "editor.tabSize",
            &serde_json::json!(8),
            &serde_json::json!({"values":{}})
        )
        .is_err());
        assert!(validate_desktop_settings_cas_readback(
            "terminal.fontSize",
            &serde_json::json!(13.0),
            &serde_json::json!({"values":{"terminal.fontSize":13}})
        )
        .is_ok());
        assert!(validate_desktop_settings_cas_readback(
            "general.language",
            &serde_json::json!("english"),
            &serde_json::json!({"values":{"general.language":"system"}})
        )
        .is_err());
    }
    #[test]
    fn discovers_classic_host_before_stale_standalone_cli_runtime() {
        let root = tempfile::tempdir().unwrap();
        let classic = root
            .path()
            .join("dev.leynier")
            .join("Alera")
            .join("terminal_host");
        let standalone = root.path().join(".alera").join("runtime");
        std::fs::create_dir_all(&classic).unwrap();
        std::fs::create_dir_all(&standalone).unwrap();
        std::fs::write(standalone.join("runtime-host.json"), "{}").unwrap();
        assert_eq!(
            choose_runtime_dir(None, Some(classic.clone()), standalone.clone()),
            standalone,
            "without a Classic profile the standalone CLI folder is used",
        );
        for file in ["host.json", "runtime-host.json", "runtime.sqlite"] {
            std::fs::write(classic.join(file), "{}").unwrap();
            assert_eq!(
                choose_runtime_dir(None, Some(classic.clone()), standalone.clone()),
                classic,
                "{file} shows that Classic keeps its data here",
            );
            std::fs::remove_file(classic.join(file)).unwrap();
        }
    }

    #[test]
    fn explicit_runtime_dir_wins_over_classic_autodiscovery() {
        let root = tempfile::tempdir().unwrap();
        let explicit = root.path().join("custom");
        let classic = root.path().join("Classic").join("terminal_host");
        std::fs::create_dir_all(&classic).unwrap();
        std::fs::write(classic.join("host.json"), "{}").unwrap();
        assert_eq!(
            choose_runtime_dir(
                Some(explicit.clone()),
                Some(classic),
                root.path().join("standalone"),
            ),
            explicit
        );
    }

    #[test]
    fn desktop_settings_bridge_accepts_both_host_pin_reply_shapes() {
        let pin = serde_json::json!({
            "workspaceId": "ws-1",
            "id": "tab-1",
            "updatedAt": "2026-11-10T01:23:45.001Z",
            "pinned": true,
            "terminalSessionId": "host-pty-1"
        });
        let list = serde_json::json!([pin.clone()]);
        assert!(validate_desktop_settings_response(Some("pin-list"), &list).is_ok());
        assert!(validate_desktop_settings_response(Some("pin-set"), &pin).is_ok());
        assert!(validate_desktop_settings_response(Some("pin-list"), &pin).is_err());
        assert!(validate_desktop_settings_response(Some("pin-set"), &list).is_err());
        // The secret-free pin projection must never satisfy the existing
        // Settings snapshot contract, nor the Git favorites contract.
        assert!(validate_desktop_settings_response(Some("get"), &pin).is_err());
        assert!(validate_desktop_settings_response(Some("favorites-get"), &pin).is_err());
        assert!(validate_desktop_settings_response(
            Some("get"),
            &serde_json::json!({"values": {"editor.twoRowTabs": false}})
        )
        .is_ok());
        assert!(validate_desktop_settings_response(
            Some("favorites-get"),
            &serde_json::json!({"scopeKey": "[\"project:1\",null]", "branches": []})
        )
        .is_ok());
        // The strict parsers still reject injected Agent secrets or an
        // incorrect workspace/terminal identity after shape dispatch.
        assert!(crate::host_tab_pins::parse_pin_snapshot(&list, "ws-other").is_err());
        let unsafe_reply = serde_json::json!([{
            "workspaceId": "ws-1",
            "id": "tab-1",
            "updatedAt": "2026-11-10T01:23:45.001Z",
            "pinned": true,
            "terminalSessionId": "host-pty-1",
            "initialCommand": "secret"
        }]);
        assert!(crate::host_tab_pins::parse_pin_snapshot(&unsafe_reply, "ws-1").is_err());
    }

    #[test]
    fn root_favorites_reply_rejects_malformed_scopes_and_ambiguous_lists() {
        use serde_json::json;
        let valid = json!({"scopeKey":"[\"p\",null]","branches":["main","refs/remotes/origin/main"],"present":true});
        let parsed = parse_workspace_git_favorites(&valid).unwrap();
        assert_eq!(parsed.scope_key, "[\"p\",null]");
        assert_eq!(parsed.branches, ["main", "refs/remotes/origin/main"]);
        for scope in ["p", "[\"p\",\"nested\"]", "[\"p\", null]", "[\"\",null]"] {
            assert!(
                parse_workspace_git_favorites(&json!({"scopeKey":scope,"branches":[]})).is_err()
            );
        }
        for branches in [
            json!(["main", "main"]),
            json!([""]),
            json!(["-bad"]),
            json!([3]),
            json!((0..81).map(|i| format!("branch-{i}")).collect::<Vec<_>>()),
        ] {
            assert!(parse_workspace_git_favorites(
                &json!({"scopeKey":"[\"p\",null]","branches":branches})
            )
            .is_err());
        }
    }

    #[test]
    fn scoped_favorites_reply_must_contain_exact_requested_directory() {
        let response =
            serde_json::json!({"scopeKey":"[\"p\",\"nested/repo\"]","branches":["topic"]});
        let parsed = parse_scoped_git_favorites(&response, "nested/repo/src").unwrap();
        assert_eq!(parsed.relative_root.as_deref(), Some("nested/repo"));
        assert!(parse_scoped_git_favorites(&response, "nested/repo").is_ok());
        for path in [
            "nested/repo2",
            "nested",
            "../nested/repo",
            "nested/repo/../repo",
            "nested\\repo",
        ] {
            assert!(parse_scoped_git_favorites(&response, path).is_err());
        }
        assert!(parse_workspace_git_favorites(&response).is_err());
        assert!(parse_scoped_git_favorites(
            &serde_json::json!({"scopeKey":"[\"p\",null]","branches":["main"]}),
            "src"
        )
        .is_ok());
    }

    #[test]
    fn interprets_existing_cli_runtime_status_contract() {
        assert_eq!(
            parse_status(br#"{"status":"ok","running":true,"host":{"activeSessions":4}}"#).unwrap(),
            RuntimeStatus::Running { active_sessions: 4 }
        );
        assert_eq!(
            parse_status(br#"{"status":"ok","running":false,"host":null}"#).unwrap(),
            RuntimeStatus::Stopped
        );
        assert!(RuntimeStatus::Running { active_sessions: 2 }
            .label()
            .contains("2 active"));
    }

    #[test]
    fn privacy_policy_requires_explicit_self_hosted_status() {
        for configured in [true, false] {
            let reply = serde_json::json!({
                "running": true,
                "host": {"selfHostedCloudConfigured": configured,
                    "configurationCloudSyncEnabled": !configured,
                    "crashReportingEnabled": false}
            });
            assert_eq!(
                parse_privacy_policy(&serde_json::to_vec(&reply).unwrap()).unwrap(),
                (Some(configured), Some(false))
            );
        }
        assert_eq!(
            parse_privacy_policy(br#"{"running":true,"host":{"configurationCloudSyncEnabled":true,"crashReportingEnabled":true}}"#).unwrap(),
            (None, Some(true))
        );
    }

    #[test]
    fn privacy_policy_keeps_missing_or_non_boolean_fields_unknown() {
        assert_eq!(
            parse_privacy_policy(br#"{"running":true,"host":{}}"#).unwrap(),
            (None, None)
        );
        assert_eq!(
            parse_privacy_policy(br#"{"running":true,"host":{"selfHostedCloudConfigured":"true","crashReportingEnabled":1}}"#).unwrap(),
            (None, None)
        );
    }

    #[test]
    fn privacy_policy_rejects_offline_or_invalid_host_responses() {
        for reply in [
            br#"{"running":false,"host":{"selfHostedCloudConfigured":true}}"#.as_slice(),
            br#"{"running":true,"host":null}"#.as_slice(),
            br#"{"host":{}}"#.as_slice(),
            b"not-json".as_slice(),
        ] {
            assert!(parse_privacy_policy(reply).is_err());
        }
    }

    #[test]
    fn native_hook_settings_snapshot_is_strict_boolean_read_only_and_fail_closed() {
        let safe = serde_json::json!({
            "kind":"agentHookSettings",
            "revision": 7,
            "agentStatusHooks":{"codex":true,"claude":false,"grok":true}
        });
        let parsed = parse_agent_hook_settings_snapshot(&safe).unwrap();
        assert_eq!(parsed.get("codex"), Some(&true));
        assert_eq!(parsed.get("claude"), Some(&false));
        let versioned = parse_versioned_agent_hook_settings(&safe).unwrap();
        assert_eq!(versioned.revision, 7);
        assert_eq!(versioned.switches.get("codex"), Some(&true));
        assert!(!parsed.contains_key("unknown"));
        assert!(
            parse_agent_hook_settings_snapshot(&serde_json::json!({
                "kind":"agentHookSettings","revision":0,"agentStatusHooks":{}
            }))
            .unwrap()
            .is_empty(),
            "default Host Hook settings are all disabled"
        );
        assert!(validate_desktop_settings_response(Some("agent-hooks-get"), &safe).is_ok());
        for unsafe_reply in [
            serde_json::json!({"kind":"agentHookSettings","agentStatusHooks":{"codex":"true"}}),
            serde_json::json!({"kind":"agentHookSettings","agentStatusHooks":{"codex":true},"apiKey":"SECRET"}),
            serde_json::json!({"kind":"desktopSettings","agentStatusHooks":{"codex":true}}),
            serde_json::json!({"kind":"agentHookSettings","agentStatusHooks":{"BAD\nKEY":true}}),
        ] {
            assert!(
                parse_agent_hook_settings_snapshot(&unsafe_reply).is_err(),
                "unexpected Host response must not turn on Native Hook notifications"
            );
        }
    }

    #[test]
    fn agent_hook_cas_readback_cannot_confirm_stale_or_other_provider_changes() {
        let before = AgentHookSettingsSnapshot {
            revision: 17,
            switches: HashMap::from([("codex".into(), false), ("claude".into(), true)]),
        };
        let confirmed = serde_json::json!({
            "kind":"agentHookSettings","revision":18,
            "agentStatusHooks":{"codex":true,"claude":true}
        });
        assert!(validate_agent_hook_cas_readback(&before, "codex", true, &confirmed).is_ok());
        for bad in [
            serde_json::json!({"kind":"agentHookSettings","revision":17,"agentStatusHooks":{"codex":true,"claude":true}}),
            serde_json::json!({"kind":"agentHookSettings","revision":19,"agentStatusHooks":{"codex":true,"claude":true}}),
            serde_json::json!({"kind":"agentHookSettings","revision":18,"agentStatusHooks":{"codex":false,"claude":true}}),
            serde_json::json!({"kind":"agentHookSettings","revision":18,"agentStatusHooks":{"codex":true,"claude":false}}),
            serde_json::json!({"kind":"agentHookSettings","revision":18,"agentStatusHooks":{"codex":true,"claude":true},"secret":"NOPE"}),
        ] {
            assert!(validate_agent_hook_cas_readback(&before, "codex", true, &bad).is_err());
        }
    }

    #[test]
    fn rejects_malformed_or_unrecognized_host_payloads() {
        for content in ["{}", r#"{"running":"true"}"#, "not json"] {
            assert_eq!(
                parse_status(content.as_bytes()).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    #[test]
    fn u05_usage_bridge_rejects_unsupported_period_without_starting_host() {
        let runtime = tempfile::tempdir().unwrap();
        let bridge = RuntimeCliBridge::new(runtime.path().join("missing"), runtime.path());
        assert_eq!(
            bridge.agent_usage_summary(1).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        for days in [7, 30, 90] {
            assert_eq!(
                bridge.agent_usage_summary(days).unwrap_err().kind(),
                ErrorKind::NotConnected
            );
        }
        assert!(!runtime.path().join("runtime-host.json").exists());
    }

    #[test]
    fn missing_control_file_does_not_spawn_or_create_runtime() {
        let runtime = tempfile::tempdir().unwrap();
        let fake_cli = runtime.path().join("missing-alera-cli");
        let bridge = RuntimeCliBridge::new(fake_cli, runtime.path());
        assert_eq!(bridge.probe().unwrap(), RuntimeStatus::Stopped);
        assert!(!runtime.path().join("runtime-host.json").exists());
        assert!(!runtime.path().join("host.json").exists());
    }

    #[test]
    fn terminal_bridge_rejects_unapproved_verbs_or_wrong_input_channel() {
        let dir = tempfile::tempdir().unwrap();
        let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
        // A bare 'workspaces' is a valid read-only Host query. Its rejection
        // for missing Host control files is verified in the separate test.
        for verb in ["attach", "create", "prune", "write"] {
            let err = bridge.terminal_json(&[OsString::from(verb)]).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        }
        for verb in ["list", "read"] {
            let err = bridge
                .terminal_json_with_input(&[OsString::from(verb)], b"private input")
                .unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        }
    }

    #[test]
    fn external_attach_preflight_is_bounded_and_never_starts_host() {
        let dir = tempfile::tempdir().unwrap();
        let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
        let valid = [
            "external-attach-target",
            "--handle=pty-1",
            "--expected-workspace-id=ws-1",
            "--expected-tab-id=tab-1",
        ];
        let args: Vec<OsString> = valid.iter().map(OsString::from).collect();
        assert_eq!(
            bridge.terminal_json(&args).unwrap_err().kind(),
            ErrorKind::NotConnected
        );
        for bad in [
            vec!["external-attach-target", "--handle=pty-1"],
            vec![
                "external-attach-target",
                "--handle=pty-1",
                "--expected-workspace-id=ws-1",
                "--expected-tab-id=--evil",
            ],
            vec![
                "attach-verified",
                "--handle=pty-1",
                "--expected-workspace-id=ws-1",
                "--expected-tab-id=tab-1",
            ],
        ] {
            let args: Vec<OsString> = bad.iter().map(OsString::from).collect();
            assert_eq!(
                bridge.terminal_json(&args).unwrap_err().kind(),
                ErrorKind::PermissionDenied
            );
        }
        assert!(!dir.path().join("runtime-host.json").exists());
        assert!(!dir.path().join("host.json").exists());
    }

    #[test]
    fn history_bridge_requires_consent_stdin_and_a_fixed_no_start_shape() {
        let dir = tempfile::tempdir().unwrap();
        let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
        for args in [
            vec!["history-search"],
            vec!["history-search", "--stdin"],
            vec!["history-search", "--stdin", "--provider", "codex"],
            vec![
                "history-search",
                "--stdin",
                "--consent-index-user-text",
                "--unknown",
                "x",
            ],
        ] {
            let args: Vec<OsString> = args.iter().map(OsString::from).collect();
            let err = bridge
                .terminal_json_with_input(&args, b"local query")
                .unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        }
        let valid = [
            OsString::from("history-search"),
            OsString::from("--stdin"),
            OsString::from("--consent-index-user-text"),
            OsString::from("--provider"),
            OsString::from("claude"),
        ];
        assert_eq!(
            bridge
                .terminal_json_with_input(&valid, b"IME")
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotConnected
        );
        assert_eq!(
            bridge
                .terminal_json(&[OsString::from("history-clear")])
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotConnected
        );
        assert_eq!(
            bridge
                .terminal_json_with_input(&[OsString::from("history-clear")], b"x")
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(!dir.path().join("host.json").exists());
    }

    #[test]
    fn original_history_pages_require_exact_read_consent_and_never_start_host() {
        let dir = tempfile::tempdir().unwrap();
        let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
        let base: Vec<OsString> = [
            "history-messages",
            "--workspace-id",
            "worktree",
            "--tab-id",
            "tab",
            "--max-messages",
            "30",
            "--confirm-read",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        for before in [None, Some(4096)] {
            assert_eq!(
                bridge
                    .read_resumed_agent_messages("worktree", "tab", before)
                    .unwrap_err()
                    .kind(),
                ErrorKind::NotConnected
            );
        }
        assert_eq!(
            bridge
                .terminal_json_with_input(&base, b"unexpected")
                .unwrap_err()
                .kind(),
            ErrorKind::PermissionDenied
        );
        let mut no_consent = base.clone();
        no_consent.pop();
        let mut oversized = base.clone();
        oversized[6] = "60".into();
        let mut wrong_id = base.clone();
        wrong_id[4] = "--confirm-read".into();
        for args in [no_consent, oversized, wrong_id] {
            assert_eq!(
                bridge.terminal_json(&args).unwrap_err().kind(),
                ErrorKind::PermissionDenied
            );
        }
        for cursor in ["0", "-1", "not-a-number", "18446744073709551616"] {
            let mut args = base.clone();
            args.extend(["--before", cursor].iter().map(OsString::from));
            assert_eq!(
                bridge.terminal_json(&args).unwrap_err().kind(),
                ErrorKind::PermissionDenied
            );
        }
        assert!(!dir.path().join("host.json").exists());
        assert!(!dir.path().join("runtime-host.json").exists());
    }

    #[test]
    fn history_exact_resume_requires_full_confirmed_identity_and_never_starts_host() {
        let dir = tempfile::tempdir().unwrap();
        let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
        let native = "550e8400-e29b-41d4-a716-446655440001";
        let mutation = "550e8400-e29b-41d4-a716-446655440002";
        let mut args: Vec<OsString> = [
            "history-resume",
            "--provider",
            "codex",
            "--account-id",
            "default",
            "--project-id",
            "project",
            "--workspace-id",
            "worktree",
            "--session-id",
            native,
            "--profile-id",
            "profile",
            "--client-mutation-id",
            mutation,
            "--confirm-account",
            "--confirm-resume",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        assert_eq!(
            bridge.terminal_json(&args).unwrap_err().kind(),
            io::ErrorKind::NotConnected
        );
        args.pop();
        assert_eq!(
            bridge.terminal_json(&args).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        args.push(OsString::from("--confirm-resume"));
        args[4] = OsString::from("secondary");
        assert_eq!(
            bridge.terminal_json(&args).unwrap_err().kind(),
            io::ErrorKind::NotConnected
        );
        args[4] = OsString::from("");
        assert_eq!(
            bridge.terminal_json(&args).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        args[4] = OsString::from("secondary");
        args[10] = OsString::from("--last");
        assert_eq!(
            bridge.terminal_json(&args).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(!dir.path().join("host.json").exists());
    }

    #[test]
    fn history_locate_requires_exact_read_only_source_and_never_starts_host() {
        let dir = tempfile::tempdir().unwrap();
        let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
        let native = "550e8400-e29b-41d4-a716-446655440001";
        let mut args: Vec<OsString> = [
            "history-locate",
            "--provider",
            "codex",
            "--account-id",
            "secondary",
            "--project-id",
            "project",
            "--workspace-id",
            "worktree",
            "--session-id",
            native,
        ]
        .iter()
        .map(OsString::from)
        .collect();
        assert_eq!(
            bridge.terminal_json(&args).unwrap_err().kind(),
            io::ErrorKind::NotConnected
        );
        // An exact lookup may not add a launch flag or arbitrary commands.
        args.push(OsString::from("--confirm-resume"));
        assert_eq!(
            bridge.terminal_json(&args).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        args.pop();
        args[10] = OsString::from("--last");
        assert_eq!(
            bridge.terminal_json(&args).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        args[10] = OsString::from(native);
        args[4] = OsString::from("");
        assert_eq!(
            bridge.terminal_json(&args).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(!dir.path().join("host.json").exists());
    }

    #[test]
    fn terminal_bridge_allows_only_exact_workspace_and_create_shapes() {
        let dir = tempfile::tempdir().unwrap();
        let bridge = RuntimeCliBridge::new(dir.path().join("missing-cli"), dir.path());
        // Malformed create/workspaces shapes never reach the missing-CLI
        // spawn path: they are denied by the allowlist itself.
        let malformed: &[&[&str]] = &[
            &["create"],
            &["create", "--workspace-id="],
            &["create", "--workspace-id", "ws-1"],
            &["create", "--workspace-id=ws-1", "extra"],
            &["workspaces", "extra"],
        ];
        for args in malformed {
            let args: Vec<OsString> = args.iter().map(|arg| OsString::from(*arg)).collect();
            let err = bridge.terminal_json(&args).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        }
        // Neither new verb accepts a stdin payload.
        for args in [
            vec![OsString::from("workspaces")],
            vec![
                OsString::from("create"),
                OsString::from("--workspace-id=ws-1"),
            ],
        ] {
            let err = bridge
                .terminal_json_with_input(&args, b"private input")
                .unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        }
        // Well-formed verbs pass the allowlist and stop at the missing Host
        // control file, proving no process was spawned.
        for args in [
            vec![OsString::from("workspaces")],
            vec![
                OsString::from("create"),
                OsString::from("--workspace-id=ws-1"),
            ],
        ] {
            let err = bridge.terminal_json(&args).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::NotConnected);
        }
        assert!(!dir.path().join("host.json").exists());
        assert!(!dir.path().join("runtime-host.json").exists());
    }

    #[test]
    fn catalog_list_rpc_arrays_are_wrapped_for_runtime_catalog_parser() {
        let projects = wrap_catalog_list_response("projects", serde_json::json!([]));
        let workspaces = wrap_catalog_list_response("workspaces", serde_json::json!([]));
        let tags = wrap_catalog_list_response("tags", serde_json::json!([]));
        let sections = wrap_catalog_list_response("workspaceSections", serde_json::json!([]));
        let mut catalog =
            crate::runtime_catalog::parse_runtime_catalog(&projects, &workspaces).unwrap();
        crate::runtime_catalog::attach_runtime_tags(&mut catalog, &tags).unwrap();
        crate::runtime_catalog::attach_runtime_sections(&mut catalog, &sections).unwrap();
        assert!(catalog.projects.is_empty());
        assert!(catalog.workspaces.is_empty());
        // Already-wrapped CLI fallback responses pass through untouched.
        let cli_shape = serde_json::json!({"kind": "projects", "items": [], "filters": {}});
        assert_eq!(
            wrap_catalog_list_response("projects", cli_shape.clone()),
            cli_shape
        );
    }

    #[test]
    fn host_scratch_replies_accept_classic_tab_ids_and_reject_wrong_scope() {
        let workspace = "workspace-1";
        let tab = "36e5ae42-15da-4ba7-8f8b-2ae019b49f1a";
        let reply = serde_json::json!({
            "workspaceId": workspace,
            "id": tab,
            "kind": "editor",
            "title": "Shared note",
            "payload": {"untitled": true}
        });
        assert_eq!(parse_host_scratch_tab(&reply, workspace).unwrap().id, tab);
        assert_eq!(
            parse_host_scratch_tab(&reply, "another-workspace")
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidData
        );
        assert!(!valid_scratch_tab_id("../escape"));

        let document = serde_json::json!({
            "workspaceId": workspace,
            "tabId": tab,
            "revision": 2,
            "content": "shared text"
        });
        assert_eq!(
            parse_host_scratch_document(&document, workspace, tab)
                .unwrap()
                .content,
            "shared text"
        );
    }
}
