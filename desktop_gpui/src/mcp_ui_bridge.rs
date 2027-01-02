//! Local Alera Native MCP UI event relay. The CLI authenticates as the App;
//! this model never reads Host control tokens or speaks raw Host RPC.
use crate::runtime_bridge::RuntimeCliBridge;
use crate::terminal::TerminalSession;
use alera_core::child_process::windowless_command;
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_LINE_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct NativeMcpUiCommand {
    pub request_id: String,
    pub workspace_id: String,
    pub action: String,
    pub arguments: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NativeMcpUiEvent {
    Ready,
    Command(NativeMcpUiCommand),
    Disconnected,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

pub fn parse_native_ui_event(value: &Value, window_id: &str) -> Option<NativeMcpUiEvent> {
    match value.get("kind")?.as_str()? {
        "ready" if value.get("windowId")?.as_str()? == window_id => Some(NativeMcpUiEvent::Ready),
        "command" => {
            let command = value.get("payload")?;
            if command.get("windowId")?.as_str()? != window_id {
                return None;
            }
            let request_id = command.get("requestId")?.as_str()?;
            let workspace_id = command.get("workspaceId")?.as_str()?;
            let action = command.get("action")?.as_str()?;
            let arguments = command.get("arguments")?;
            if !valid_id(request_id)
                || !alera_core::mcp_editor::valid_native_ui_workspace_scope(workspace_id, action)
                || !valid_id(action)
                || !arguments.is_object()
            {
                return None;
            }
            Some(NativeMcpUiEvent::Command(NativeMcpUiCommand {
                request_id: request_id.to_owned(),
                workspace_id: workspace_id.to_owned(),
                action: action.to_owned(),
                arguments: arguments.clone(),
            }))
        }
        _ => None,
    }
}

/// An Agent focus needs the Host Agent's exact handle as well as its tab and
/// Workspace ID. Selecting a different Agent with the same tab ID is unsafe.
pub fn matching_host_tab_handle<'a>(
    command: &NativeMcpUiCommand,
    sessions: &'a [TerminalSession],
) -> Option<&'a str> {
    let tab_id = command.arguments.get("tabId")?.as_str()?;
    let agent_handle = match command.action.as_str() {
        "select_tab" => None,
        "focus_agent" => Some(command.arguments.get("handle")?.as_str()?),
        _ => return None,
    };
    sessions
        .iter()
        .find(|session| {
            session.running
                && session.workspace_id == command.workspace_id
                && session.tab_id == tab_id
                && agent_handle.is_none_or(|handle| {
                    session.handle == handle
                        && session
                            .agent_type
                            .as_deref()
                            .is_some_and(|kind| !kind.is_empty())
                })
        })
        .map(|session| session.handle.as_str())
}

/// A freshly created Host terminal may not have reached the window's
/// asynchronous session inventory yet. Bound the wait below the Host's
/// 13-second MCP UI deadline and never replay across a workspace generation.
pub struct PendingNativeMcpTerminalFocus {
    pub command: NativeMcpUiCommand,
    generation: u64,
    deadline: Instant,
}

#[derive(Debug, PartialEq, Eq)]
pub enum NativeMcpTerminalFocusReadiness {
    Wait,
    Ready,
    Refused(&'static str),
}

impl PendingNativeMcpTerminalFocus {
    pub fn new(command: NativeMcpUiCommand, generation: u64, now: Instant) -> Self {
        Self {
            command,
            generation,
            deadline: now + Duration::from_secs(7),
        }
    }

    pub fn readiness(
        &self,
        generation: u64,
        now: Instant,
        inventory_stale: bool,
        sessions: &[TerminalSession],
    ) -> NativeMcpTerminalFocusReadiness {
        if self.generation != generation {
            NativeMcpTerminalFocusReadiness::Refused("not_visible")
        } else if now >= self.deadline {
            NativeMcpTerminalFocusReadiness::Refused("tab_missing")
        } else if !inventory_stale && matching_host_tab_handle(&self.command, sessions).is_some() {
            NativeMcpTerminalFocusReadiness::Ready
        } else {
            NativeMcpTerminalFocusReadiness::Wait
        }
    }
}

/// A fresh MCP editor tab may be created only when the path has no existing
/// live writable buffer. Classic allows duplicate views of one file, but Native
/// currently owns each writable buffer exactly once across both panes; avoid
/// silently treating a reused tab as successful `openMode=new`.
/// Returns true only when a brand-new file-backed editor tab is required.
pub fn native_mcp_file_open_requires_new(
    mode: &str,
    file_already_open: bool,
) -> Result<bool, &'static str> {
    match (mode, file_already_open) {
        ("reuse", _) => Ok(false),
        ("new", false) => Ok(true),
        ("new", true) => Err("ui_not_ready"),
        _ => Err("ui_not_ready"),
    }
}

pub struct NativeMcpUiBridge {
    child: Child,
    stdin: ChildStdin,
    receiver: Receiver<NativeMcpUiEvent>,
    window_id: String,
}

impl RuntimeCliBridge {
    pub fn start_native_mcp_ui(&self, window_id: String) -> io::Result<NativeMcpUiBridge> {
        let (exe, runtime) = self.agent_cli_paths();
        NativeMcpUiBridge::start(exe, runtime, window_id)
    }
}

impl NativeMcpUiBridge {
    /// An isolated Native process has a separate MCP window ID from Classic.
    pub fn new_window_id() -> String {
        let tick = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        format!("native-{}-{tick}", std::process::id())
    }

    pub fn start(cli: &Path, runtime: &Path, window_id: String) -> io::Result<Self> {
        if !cli.is_file() || !valid_id(&window_id) || !window_id.starts_with("native-") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid Native MCP bridge configuration",
            ));
        }
        // Distinct from agent-profile commands; this long-lived relay is
        // registered only while the Native UI window is alive.
        if !runtime.join("host.json").is_file() && !runtime.join("runtime-host.json").is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "MCP UI bridge requires an existing Runtime Host",
            ));
        }
        let mut command = windowless_command(cli);
        let mut child = command
            .arg("native-ui-bridge")
            .arg("--runtime-dir")
            .arg(runtime)
            .arg("--window-id")
            .arg(&window_id)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("MCP bridge stdin unavailable"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("MCP bridge stdout unavailable"))?;
        let (tx, receiver) = mpsc::sync_channel(32);
        let reader_window = window_id.clone();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if line.len() > MAX_LINE_BYTES => break,
                    Ok(_) => {
                        let Ok(value) = serde_json::from_str::<Value>(&line) else {
                            continue;
                        };
                        let Some(event) = parse_native_ui_event(&value, &reader_window) else {
                            continue;
                        };
                        if tx.try_send(event).is_err() {
                            break;
                        }
                    }
                }
            }
            let _ = tx.try_send(NativeMcpUiEvent::Disconnected);
        });
        Ok(Self {
            child,
            stdin,
            receiver,
            window_id,
        })
    }

    /// Tells the Host that the user turned to this window.
    pub fn came_to_front(&mut self) -> io::Result<()> {
        self.stdin.write_all(b"{\"kind\":\"front\"}\n")?;
        self.stdin.flush()
    }

    pub fn window_id(&self) -> &str {
        &self.window_id
    }

    pub fn take_events(&mut self) -> Vec<NativeMcpUiEvent> {
        let mut events = Vec::new();
        for _ in 0..16 {
            match self.receiver.try_recv() {
                Ok(event) => events.push(event),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    events.push(NativeMcpUiEvent::Disconnected);
                    break;
                }
            }
        }
        events
    }

    /// Called only AFTER GPUI verifies the visible operation. This is a
    /// request-specific receipt, never an arbitrary Host command.
    pub fn complete(
        &mut self,
        request_id: &str,
        applied: bool,
        tab_id: Option<&str>,
        error_code: Option<&str>,
    ) -> io::Result<()> {
        self.complete_internal(request_id, applied, tab_id, error_code, None, None)
    }

    /// The Host validates that this was a `create_workspace` operation,
    /// that the workspace was absent before, and that its Project matches.
    pub fn complete_workspace(&mut self, request_id: &str, created_id: &str) -> io::Result<()> {
        self.complete_internal(request_id, true, None, None, Some(created_id), None)
    }

    /// Only a true Native settings owner may send a scalar persisted readback.
    pub fn complete_setting(&mut self, request_id: &str, readback: &Value) -> io::Result<()> {
        if !readback.is_boolean() && !readback.is_number() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "MCP setting readback must be scalar",
            ));
        }
        self.complete_internal(request_id, true, None, None, None, Some(readback))
    }

    /// Request-bound read-only result. Host validates the typed contents and
    /// the exact tab/window owner; never forward arbitrary extra RPC fields.
    pub fn complete_editor(
        &mut self,
        request_id: &str,
        tab_id: Option<&str>,
        result: &Value,
    ) -> io::Result<()> {
        if !valid_id(request_id) || tab_id.is_some_and(|id| !valid_id(id)) || !result.is_object() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid Editor inspection receipt",
            ));
        }
        let mut value = json!({"requestId":request_id,"applied":true,"editorResult":result});
        if let Some(id) = tab_id {
            value["tabId"] = json!(id);
        }
        let encoded = serde_json::to_vec(&value).map_err(io::Error::other)?;
        if encoded.len() > 18 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Editor inspection reply exceeds bound",
            ));
        }
        self.stdin.write_all(&encoded)?;
        self.stdin.write_all(b"\n")?;
        self.stdin.flush()
    }

    fn complete_internal(
        &mut self,
        request_id: &str,
        applied: bool,
        tab_id: Option<&str>,
        error_code: Option<&str>,
        created_id: Option<&str>,
        setting_value: Option<&Value>,
    ) -> io::Result<()> {
        if !valid_id(request_id)
            || tab_id.is_some_and(|id| !valid_id(id))
            || created_id.is_some_and(|id| !valid_id(id))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid MCP UI receipt ID",
            ));
        }
        let mut value = json!({"requestId":request_id,"applied":applied,
            "tabId": if applied { tab_id } else { None },
            "errorCode": if applied { None } else { Some(error_code.unwrap_or("ui_not_ready")) }});
        if let Some(created) = created_id {
            value["createdWorkspaceId"] = json!(created);
        }
        if applied {
            if let Some(setting) = setting_value {
                value["settingValue"] = setting.clone();
            }
        }
        let encoded = serde_json::to_vec(&value).map_err(io::Error::other)?;
        self.stdin.write_all(&encoded)?;
        self.stdin.write_all(b"\n")?;
        self.stdin.flush()
    }
}

impl Drop for NativeMcpUiBridge {
    fn drop(&mut self) {
        // Host owns PTYs and must not be stopped. Killing this ephemeral
        // relay disconnects its App window and invalidates pending commands.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_terminal_focus_waits_for_exact_live_inventory_and_expires() {
        let now = Instant::now();
        let command = NativeMcpUiCommand {
            request_id: "req-focus".into(),
            workspace_id: "ws1".into(),
            action: "focus_agent".into(),
            arguments: json!({"tabId":"tab1","handle":"agent-verified"}),
        };
        let pending = PendingNativeMcpTerminalFocus::new(command, 7, now);
        let mut agent = TerminalSession {
            handle: "agent-verified".into(),
            workspace_id: "ws1".into(),
            tab_id: "tab1".into(),
            running: true,
            agent_type: Some("agy".into()),
            agent_state: None,
            interrupted: false,
            agent_state_started_at: None,
            agent_updated_at: None,
            agent_context: None,
            builtin_mcp_status: None,
            shell_family: None,
            awaits_confirmation: false,
            display_agent_type: None,
        };
        use NativeMcpTerminalFocusReadiness::*;
        assert_eq!(pending.readiness(7, now, false, &[]), Wait);
        assert_eq!(pending.readiness(7, now, true, &[agent.clone()]), Wait);
        assert_eq!(pending.readiness(7, now, false, &[agent.clone()]), Ready);
        agent.handle = "different-agent".into();
        assert_eq!(pending.readiness(7, now, false, &[agent.clone()]), Wait);
        agent.handle = "agent-verified".into();
        agent.agent_type = None;
        assert_eq!(pending.readiness(7, now, false, &[agent.clone()]), Wait);
        agent.agent_type = Some("agy".into());
        agent.running = false;
        assert_eq!(pending.readiness(7, now, false, &[agent.clone()]), Wait);
        agent.running = true;
        assert_eq!(pending.readiness(8, now, false, &[agent.clone()]), Refused("not_visible"));
        assert_eq!(pending.readiness(7, now + Duration::from_secs(7), false, &[agent]), Refused("tab_missing"));
    }

    #[test]
    fn mcp_open_new_creates_only_a_fresh_file_tab_never_reuses_existing() {
        assert_eq!(native_mcp_file_open_requires_new("reuse", false), Ok(false));
        assert_eq!(native_mcp_file_open_requires_new("reuse", true), Ok(false));
        assert_eq!(native_mcp_file_open_requires_new("new", false), Ok(true));
        assert_eq!(
            native_mcp_file_open_requires_new("new", true),
            Err("ui_not_ready")
        );
        for invalid in ["", "new-window", "NEW", "split", "../new"] {
            assert_eq!(
                native_mcp_file_open_requires_new(invalid, false),
                Err("ui_not_ready")
            );
        }

        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        let existing = root.join("already-open.rs");
        let other = root.join("new-tab.rs");
        std::fs::write(&existing, "let dirty = true;").unwrap();
        std::fs::write(&other, "let new_file = true;").unwrap();
        let mut tabs = crate::editor_tabs::EditorTabs::new(None);
        tabs.open_file(root, &existing).unwrap();
        tabs.document_mut()
            .unwrap()
            .replace(None, "\nunsaved")
            .unwrap();
        let old_instance = tabs.tab_instance_at(tabs.active_index().unwrap()).unwrap();
        assert!(native_mcp_file_open_requires_new("new", true).is_err());
        assert!(native_mcp_file_open_requires_new("new", false).unwrap());
        tabs.open_file(root, &other).unwrap();
        assert_eq!(tabs.tab_labels().len(), 2);
        assert_ne!(
            tabs.tab_instance_at(tabs.active_index().unwrap()),
            Some(old_instance)
        );
        tabs.activate(tabs.index_for_instance(old_instance).unwrap());
        assert!(tabs.document().unwrap().is_dirty());
    }

    #[test]
    fn native_mcp_ui_events_are_window_bound_and_bounded() {
        let event = json!({"kind":"command", "payload":{
            "requestId":"req_1","windowId":"native-a","workspaceId":"ws_1",
            "action":"reveal_file","arguments":{"relativePath":"src/a.rs"}}});
        assert!(parse_native_ui_event(&event, "native-b").is_none());
        assert!(matches!(parse_native_ui_event(&event,"native-a"),
            Some(NativeMcpUiEvent::Command(NativeMcpUiCommand{action,..})) if action=="reveal_file"));
        assert!(matches!(
            parse_native_ui_event(&json!({"kind":"ready","windowId":"native-a"}), "native-a"),
            Some(NativeMcpUiEvent::Ready)
        ));
        assert!(parse_native_ui_event(&json!({"kind":"command","payload":{"requestId":"../bad", "windowId":"native-a","workspaceId":"ws_1","action":"open_file","arguments":{}}}),"native-a").is_none());
    }

    #[test]
    fn native_mcp_ui_accepts_workspace_free_catalog_only() {
        let catalog = json!({"kind":"command","payload":{
            "requestId":"catalog","windowId":"native-a","workspaceId":"",
            "action":"list_native_editor_tabs","arguments":{}
        }});
        assert!(matches!(parse_native_ui_event(&catalog, "native-a"),
            Some(NativeMcpUiEvent::Command(NativeMcpUiCommand {workspace_id, action, ..}))
                if workspace_id.is_empty() && action == "list_native_editor_tabs"));
        assert!(parse_native_ui_event(&catalog, "native-b").is_none());
        for action in ["open_file", "read_editor_tab", "select_tab", "update_setting"] {
            let mut invalid = catalog.clone();
            invalid["payload"]["action"] = json!(action);
            assert!(parse_native_ui_event(&invalid, "native-a").is_none());
        }
        let mut invalid = catalog.clone();
        invalid["payload"]["workspaceId"] = json!("../bad");
        assert!(parse_native_ui_event(&invalid, "native-a").is_none());
    }

    #[test]
    fn agent_focus_requires_live_host_identity_and_exact_agent_handle() {
        let agent = TerminalSession {
            handle: "agent-verified".into(),
            workspace_id: "ws1".into(),
            tab_id: "tab1".into(),
            running: true,
            agent_type: Some("codex".into()),
            agent_state: None,
            interrupted: false,
            agent_state_started_at: None,
            agent_updated_at: None,
            agent_context: None,
            builtin_mcp_status: None,
            shell_family: None,
            awaits_confirmation: false,
            display_agent_type: None,
        };
        let terminal = TerminalSession {
            handle: "plain-terminal".into(),
            workspace_id: "ws1".into(),
            tab_id: "tab2".into(),
            running: true,
            agent_type: None,
            agent_state: None,
            interrupted: false,
            agent_state_started_at: None,
            agent_updated_at: None,
            agent_context: None,
            builtin_mcp_status: None,
            shell_family: None,
            awaits_confirmation: false,
            display_agent_type: None,
        };
        let command = NativeMcpUiCommand {
            request_id: "req1".into(),
            workspace_id: "ws1".into(),
            action: "focus_agent".into(),
            arguments: json!({"tabId":"tab1","handle":"agent-verified"}),
        };
        assert_eq!(
            matching_host_tab_handle(&command, &[agent.clone(), terminal.clone()]),
            Some("agent-verified")
        );
        let wrong = NativeMcpUiCommand {
            arguments: json!({"tabId":"tab1","handle":"other-session"}),
            ..command.clone()
        };
        assert!(matching_host_tab_handle(&wrong, &[agent.clone()]).is_none());
        let wrong_kind = NativeMcpUiCommand {
            arguments: json!({"tabId":"tab2","handle":"plain-terminal"}),
            ..command.clone()
        };
        assert!(matching_host_tab_handle(&wrong_kind, &[agent, terminal]).is_none());
    }

    #[test]
    fn missing_host_cannot_start_native_mcp_or_create_state() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = dir.path().join("runtime");
        let cli = dir.path().join("missing.exe");
        assert!(NativeMcpUiBridge::start(&cli, &runtime, "native-test".into()).is_err());
        assert!(!runtime.exists());
    }
}
