//! Optional bridge to the *existing* Alera CLI Runtime Host.
//! No RPC token parsing, direct SQLite access, host startup, or PTY spawning.
//! The CLI owns authentication, version negotiation and request semantics.
use crate::host_tab_pins::{
    parse_pin_readback, parse_pin_snapshot, parse_title_generation_readback, parse_title_readback,
    valid_host_title, HostTabPinSnapshot,
};

use crate::resource_inventory::ResourceInventory;

use crate::sidebar_manual_order::SidebarOrderPrefs;

use crate::worktree_progress::{BranchRemoval, RemovalOutcome, UnmergedBranch, WorktreeStep};

use alera_core::child_process::windowless_command;

use chrono::{DateTime, Utc};

use serde::{Deserialize, Serialize};

use serde_json::Value;

use std::collections::HashMap;

use std::ffi::OsString;

use std::io::{self, ErrorKind, Read, Write};

use std::path::{Path, PathBuf};

use std::process::{Child, Stdio};

use std::thread;

use std::time::{Duration, Instant};

#[path = "runtime_bridge_account_devices.rs"]
mod account_devices;

#[path = "runtime_bridge_polled_reads.rs"]
mod polled_reads;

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

#[path = "runtime_bridge_quota.rs"]
mod quota;

#[path = "runtime_bridge_terminal_verbs.rs"]
mod terminal_verbs;

#[path = "runtime_bridge_terminal_shapes.rs"]
mod terminal_shapes;

#[path = "runtime_bridge_settings_command.rs"]
mod settings_command;

#[path = "runtime_bridge_desktop_settings.rs"]
mod desktop_settings;

#[path = "runtime_bridge_agent_hooks.rs"]
mod agent_hooks;

#[path = "runtime_bridge_git_favorites.rs"]
mod git_favorites;

#[path = "runtime_bridge_tabs.rs"]
mod tabs;

#[path = "runtime_bridge_automations.rs"]
mod automations;

#[path = "runtime_bridge_mobile.rs"]
mod mobile;

#[path = "runtime_bridge_private_cloud.rs"]
mod private_cloud;

#[path = "runtime_bridge_catalog.rs"]
mod catalog;

#[path = "runtime_bridge_worktrees.rs"]
mod worktrees;

#[path = "runtime_bridge_workspaces.rs"]
mod workspaces;

#[path = "runtime_bridge_projects.rs"]
mod projects;

#[path = "runtime_bridge_host_status.rs"]
mod host_status;

pub use agent_hooks::AgentHookSettingsSnapshot;
use agent_hooks::{parse_agent_hook_settings_snapshot, parse_versioned_agent_hook_settings};
use terminal_shapes::{
    is_create_agent_terminal_args, is_create_terminal_args, is_resize_terminal_args,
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

/// The `alera` program that ships beside the app, or the one `ALERA_CLI_PATH`
/// names.
pub fn cli_executable() -> io::Result<PathBuf> {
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
    Ok(executable)
}

#[derive(Debug, Clone)]
pub struct RuntimeCliBridge {
    executable: PathBuf,
    runtime_dir: PathBuf,
    management_relay: crate::management_runtime_bridge::ManagementRelay,
    rpc_client: crate::native_rpc_client::NativeRpcClient,
    last_workspaces: polled_reads::LastWorkspaces,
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
        Ok(Self::new(cli_executable()?, default_runtime_dir()))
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
            last_workspaces: polled_reads::LastWorkspaces::default(),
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

    /// The `alera` command for this device's own CLI and runtime folder.
    pub fn cli_registration(&self) -> crate::cli_registration::CliRegistration {
        crate::cli_registration::CliRegistration::new(&self.executable, &self.runtime_dir)
    }

    pub(crate) fn agent_cli_paths(&self) -> (&Path, &Path) {
        (&self.executable, &self.runtime_dir)
    }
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

#[cfg(test)]
#[path = "runtime_bridge_git_favorites_smoke.rs"]
mod git_favorites_host_smoke;

#[cfg(test)]
mod tests {
    use super::*;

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
    fn missing_control_file_does_not_spawn_or_create_runtime() {
        let runtime = tempfile::tempdir().unwrap();
        let fake_cli = runtime.path().join("missing-alera-cli");
        let bridge = RuntimeCliBridge::new(fake_cli, runtime.path());
        assert_eq!(bridge.probe().unwrap(), RuntimeStatus::Stopped);
        assert!(!runtime.path().join("runtime-host.json").exists());
        assert!(!runtime.path().join("host.json").exists());
    }

    #[test]
    fn either_control_file_name_means_there_is_a_host() {
        for name in ["host.json", "runtime-host.json"] {
            let runtime = tempfile::tempdir().unwrap();
            let bridge = RuntimeCliBridge::new(runtime.path().join("missing-cli"), runtime.path());
            assert!(!bridge.has_control_file());
            std::fs::write(runtime.path().join(name), "{}").unwrap();
            assert!(bridge.has_control_file(), "{name}");
            assert!(bridge.has_runtime_control_file(), "{name}");
        }
    }
}
