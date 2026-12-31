//! Scoped, in-memory Host → Flutter Workbench command bridge.
//!
//! An accepted request is NOT evidence of a visible UI operation. The
//! registered local App must send a request-specific `uiControl.complete`
//! before the originating MCP client can observe `applied`.
//!
//! The per-PTY capability is minted by the Host during shell creation and is
//! never stored in a tab record or accepted from a caller-supplied claim.
//! Recovered sessions with an older capability fail closed after Host restart.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use alera_core::mcp_editor::{
    is_native_content_id, parse_native_content_id, validate_native_editor_catalog, PdfSearchCursor, GitHistorySearchCursor, GitDiffSearchCursor,
};
use alera_core::runtime::WorkspaceStatus;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::event;
use crate::terminal_host::session::Session;

use super::client_delivery::LocalClientRole;
use super::{ClientKind, ServerActor};

const REQUEST_TTL: Duration = Duration::from_secs(12);
const RECEIPT_TTL: Duration = Duration::from_secs(60);
const MAX_PENDING_REQUESTS: usize = 32;

#[derive(Default)]
pub(super) struct McpUiControlState {
    pub(super) terminal_search_cache: super::mcp_terminal_search::TerminalTabSearchCache,
    pub(super) history_search_cache: super::mcp_history_search::NativeHistorySearchCache,
    windows: HashMap<u64, String>,
    /// Higher for a window that was in front, or opened, more recently.
    window_uses: HashMap<u64, u64>,
    /// Ephemeral capabilities are bound to live PTYs, never database rows.
    tokens: HashMap<String, String>,
    // Diagnostics only: no capability or private provider arguments escape this state.
    launch_status: HashMap<String, &'static str>,
    discovery_clients: HashMap<u64, String>,
    discovered: std::collections::HashSet<String>,
    requests: HashMap<String, McpUiReceipt>,
}

struct MobileNavigationBinding {
    owner: u64,
    action: String,
    relative_path: String,
}

#[derive(Clone, Copy)]
enum EditorInspect {
    Catalog,
    Read { offset: u64, max_chars: u64 },
    Search,
    PdfSearch(PdfSearchCursor),
    GitHistorySearch(GitHistorySearchCursor),
    GitDiffSearch(GitDiffSearchCursor),
}

impl EditorInspect {
    fn from_args(action: &str, args: &Value) -> HostResult<Option<Self>> {
        match action {
            "list_native_editor_tabs" => Ok(Some(Self::Catalog)),
            "read_editor_tab" => {
                let offset = args
                    .get("offset")
                    .and_then(Value::as_u64)
                    .filter(|n| *n <= 16_777_216)
                    .ok_or_else(|| HostError::format("Invalid Editor offset."))?;
                let max_chars = args
                    .get("maxChars")
                    .and_then(Value::as_u64)
                    .filter(|n| (1..=1024).contains(n))
                    .ok_or_else(|| HostError::format("Invalid Editor page size."))?;
                Ok(Some(Self::Read { offset, max_chars }))
            }
            "search_editor_tab" => {
                let query = required_short(args, "query", 512)?;
                if query.trim().is_empty() {
                    return Err(HostError::format("Empty Editor search query."));
                }
                if let Some(raw) = args.get("gitDiffCursor") {
                    if args.get("pdfCursor").is_some() || args.get("gitCursor").is_some() { return Err(HostError::format("Conflicting search cursors.")); }
                    let cursor = raw.as_str().and_then(GitDiffSearchCursor::parse)
                        .ok_or_else(|| HostError::format("Invalid Git Diff cursor."))?;
                    return Ok(Some(Self::GitDiffSearch(cursor)));
                }
                if let Some(raw) = args.get("gitCursor") {
                    if args.get("pdfCursor").is_some() { return Err(HostError::format("Conflicting search cursors.")); }
                    let cursor = raw.as_str().and_then(GitHistorySearchCursor::parse)
                        .ok_or_else(|| HostError::format("Invalid Git history cursor."))?;
                    return Ok(Some(Self::GitHistorySearch(cursor)));
                }
                if let Some(raw) = args.get("pdfCursor") {
                    let cursor = raw.as_str().and_then(PdfSearchCursor::parse)
                        .ok_or_else(|| HostError::format("Invalid PDF search cursor."))?;
                    return Ok(Some(Self::PdfSearch(cursor)));
                }
                Ok(Some(Self::Search))
            }
            _ => Ok(None),
        }
    }

    fn validate_result(self, value: &Value) -> HostResult<Value> {
        let fail = || HostError::format("Invalid Editor inspection reply.");
        let object = value.as_object().ok_or_else(fail)?;
        if matches!(self, Self::Catalog) {
            if !validate_native_editor_catalog(value)
                || serde_json::to_vec(value).map_err(|_| fail())?.len() > 16 * 1024
            {
                return Err(fail());
            }
            return Ok(value.clone());
        }
        if value["dirty"].as_bool().is_none() {
            return Err(fail());
        }
        match self {
            Self::Catalog => unreachable!(),
            Self::Read { offset, max_chars } => {
                if object.keys().any(|key| {
                    !matches!(
                        key.as_str(),
                        "text" | "offset" | "nextOffset" | "totalChars" | "dirty"
                    )
                }) {
                    return Err(fail());
                }
                let text = value["text"].as_str().ok_or_else(fail)?;
                let len = text.chars().count() as u64;
                let total = value["totalChars"]
                    .as_u64()
                    .filter(|n| *n <= 16_777_216)
                    .ok_or_else(fail)?;
                let end = offset.checked_add(len).ok_or_else(fail)?;
                if value["offset"].as_u64() != Some(offset)
                    || len > max_chars
                    || end > total
                    || (end < total && (len == 0 || value["nextOffset"].as_u64() != Some(end)))
                    || (end == total && !value["nextOffset"].is_null())
                {
                    return Err(fail());
                }
            }
            Self::Search => {
                if object.keys().any(|key| {
                    !matches!(
                        key.as_str(),
                        "found" | "snippet" | "line" | "column" | "dirty"
                    )
                }) {
                    return Err(fail());
                }
                match value["found"].as_bool() {
                    Some(true)
                        if value["snippet"]
                            .as_str()
                            .is_some_and(|s| !s.is_empty() && s.chars().count() <= 512)
                            && value["line"]
                                .as_u64()
                                .is_some_and(|n| n > 0 && n <= 16_777_216)
                            && value["column"]
                                .as_u64()
                                .is_some_and(|n| n > 0 && n <= 16_777_216) => {}
                    Some(false) if object.len() == 2 => {}
                    _ => return Err(fail()),
                }
            }
            Self::PdfSearch(cursor) => {
                if !cursor.validate_result(value) { return Err(fail()); }
            }
            Self::GitHistorySearch(cursor) => {
                if !cursor.validate_result(value) { return Err(fail()); }
            }
            Self::GitDiffSearch(cursor) => {
                if !cursor.validate_result(value) { return Err(fail()); }
            }
        }
        if serde_json::to_vec(value).map_err(|_| fail())?.len() > 16 * 1024 {
            return Err(fail());
        }
        Ok(value.clone())
    }
}

#[cfg(test)]
mod editor_inspection_tests {
    use super::*;
    #[test]
    fn editor_receipts_require_bounded_typed_results() {
        assert!(EditorInspect::Catalog
            .validate_result(
                &json!({"workspaceId":"w","items":[{"instance":7,"title":"buffer","dirty":true}]})
            )
            .is_ok());
        assert!(EditorInspect::Catalog.validate_result(&json!({"workspaceId":"w","items":[{"instance":7,"title":"buffer","dirty":true,"text":"extra"}]})).is_err());
        let read = EditorInspect::Read {
            offset: 1,
            max_chars: 2,
        };
        assert!(read
            .validate_result(
                &json!({"text":"甲😀","offset":1,"nextOffset":3,"totalChars":5,"dirty":true})
            )
            .is_ok());
        assert!(read
            .validate_result(
                &json!({"text":"甲😀","offset":0,"nextOffset":3,"totalChars":5,"dirty":true})
            )
            .is_err());
        assert!(read
            .validate_result(
                &json!({"text":"abc","offset":1,"nextOffset":4,"totalChars":5,"dirty":true})
            )
            .is_err());
        assert!(read
            .validate_result(
                &json!({"text":"","offset":1,"nextOffset":1,"totalChars":5,"dirty":false})
            )
            .is_err());
        assert!(EditorInspect::Search
            .validate_result(
                &json!({"found":true,"snippet":"Rust","line":1,"column":1,"dirty":true})
            )
            .is_ok());
        assert!(EditorInspect::Search
            .validate_result(&json!({"found":false,"dirty":false}))
            .is_ok());
        assert!(EditorInspect::Search
            .validate_result(&json!({"found":false,"dirty":false,"text":"private"}))
            .is_err());
    }
    #[test]
    fn markdown_fallback_has_explicit_read_only_arguments() {
        let mut args = json!({"workspaceId":"ws","projectId":"p","tabId":"t","query":"needle","previewFallback":true});
        assert!(validate_ui_arguments("search_editor_tab", Some(&args)).is_ok());
        args["previewFallback"] = json!(false);
        assert!(validate_ui_arguments("search_editor_tab", Some(&args)).is_err());
        args["previewFallback"] = json!(true);
        args["pdfCursor"] = json!("start");
        assert!(validate_ui_arguments("search_editor_tab", Some(&args)).is_ok());
        args["pdfCursor"] = json!("invalid");
        assert!(validate_ui_arguments("search_editor_tab", Some(&args)).is_err());
        assert_eq!(public_ui_error_code(Some("preview_unmounted")), "preview_unmounted");
    }

    #[test]
    fn editor_arguments_reject_mutations_and_unbounded_pages() {
        let args =
            json!({"workspaceId":"ws","projectId":"p","tabId":"t","offset":0,"maxChars":1024});
        assert!(validate_ui_arguments("read_editor_tab", Some(&args)).is_ok());
        let mut invalid = args.clone();
        invalid["maxChars"] = json!(1025);
        assert!(validate_ui_arguments("read_editor_tab", Some(&invalid)).is_err());
        invalid = args;
        invalid["write"] = json!("new text");
        assert!(validate_ui_arguments("read_editor_tab", Some(&invalid)).is_err());
        assert!(validate_ui_arguments(
            "search_editor_tab",
            Some(&json!({"workspaceId":"ws","tabId":"t","query":"needle"}))
        )
        .is_err());
    }
}

struct McpUiReceipt {
    mobile_navigation: Option<MobileNavigationBinding>,
    session_handle: String,
    target_workspace_id: String,
    expected_project_id: Option<String>,
    existing_workspace_ids: Vec<String>,
    is_creation: bool,
    expected_tab_id: Option<String>,
    target_client_id: u64,
    window_id: String,
    created: Instant,
    status: &'static str,
    tab_id: Option<String>,
    setting_path: Option<String>,
    setting_value: Option<Value>,
    editor_request: Option<EditorInspect>,
    editor_result: Option<Value>,
    error_code: Option<&'static str>,
}

impl McpUiReceipt {
    fn timeout(&self) -> Duration {
        if self.is_creation {
            Duration::from_secs(180)
        } else {
            REQUEST_TTL
        }
    }

    fn report(&mut self) -> Value {
        if self.status == "accepted" && self.created.elapsed() >= self.timeout() {
            self.status = "failed";
            self.error_code = Some("ui_timeout");
        }
        json!({
            "status": self.status,
            "applied": self.status == "applied",
            "windowId": self.window_id,
            "workspaceId": self.target_workspace_id,
            "tabId": self.tab_id,
            "settingPath": self.setting_path,
            "settingValue": self.setting_value,
            "editorResult": self.editor_result,
            "errorCode": self.error_code,
        })
    }
}

impl McpUiControlState {
    pub(super) fn mint_token(&mut self, handle: &str) -> String {
        // Two independent UUIDv4 values form a 64-character per-PTY proof.
        // Replacing the session invalidates the previous proof.
        let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        self.launch_status.remove(handle);
        self.discovered.remove(handle);
        self.discovery_clients
            .retain(|_, source| source.as_str() != handle);
        self.tokens.insert(handle.to_owned(), token.clone());
        token
    }

    pub(super) fn record_launch(&mut self, handle: &str, status: &'static str) {
        self.launch_status.insert(handle.to_owned(), status);
    }

    pub(super) fn record_discovery(&mut self, client_id: u64, handle: &str) -> bool {
        let previous = self.connection_status(handle, true);
        self.discovered.insert(handle.to_owned());
        let old = self.discovery_clients.insert(client_id, handle.to_owned());
        previous != "connected" || old.is_some_and(|source| source != handle)
    }

    pub(super) fn connection_status(&self, handle: &str, running: bool) -> &'static str {
        if !running {
            return "stopped";
        }
        if self
            .discovery_clients
            .values()
            .any(|source| source.as_str() == handle)
        {
            return "connected";
        }
        if self.discovered.contains(handle) {
            return "disconnected";
        }
        self.launch_status.get(handle).copied().unwrap_or("unknown")
    }

    pub(super) fn revoke(&mut self, handle: &str) {
        self.terminal_search_cache.remove_handle(handle);
        self.history_search_cache.remove_handle(handle);
        self.tokens.remove(handle);
        self.launch_status.remove(handle);
        self.discovered.remove(handle);
        self.discovery_clients
            .retain(|_, source| source.as_str() != handle);
        for request in self.requests.values_mut() {
            if request.mobile_navigation.is_none()
                && request.session_handle == handle
                && request.status == "accepted"
            {
                request.status = "failed";
                request.error_code = Some("session_ended");
            }
        }
    }

    pub(super) fn discovery_handle(&self, client_id: u64) -> Option<&str> {
        self.discovery_clients.get(&client_id).map(String::as_str)
    }

    pub(super) fn disconnect(&mut self, client_id: u64) {
        self.windows.remove(&client_id);
        self.window_uses.remove(&client_id);
        self.discovery_clients.remove(&client_id);
        self.requests.retain(|_, receipt| {
            receipt
                .mobile_navigation
                .as_ref()
                .is_none_or(|binding| binding.owner != client_id)
        });
        for receipt in self.requests.values_mut() {
            if receipt.target_client_id == client_id && receipt.status == "accepted" {
                receipt.status = "failed";
                receipt.error_code = Some("ui_disconnected");
            }
        }
    }

    /// An app registers again whenever its window comes to the front.
    fn note_window(&mut self, client_id: u64, focused: Option<bool>) {
        if focused != Some(false) {
            let latest = self.window_uses.values().max().copied().unwrap_or(0);
            self.window_uses.insert(client_id, latest + 1);
        }
    }

    /// The window the user had in front last.
    fn recent_window(&self) -> Option<(u64, String)> {
        self.windows
            .iter()
            .max_by_key(|(id, _)| (self.window_uses.get(id).copied().unwrap_or(0), **id))
            .map(|(id, window)| (*id, window.clone()))
    }

    fn compact(&mut self) {
        // Abandoned requests expire at their action-specific deadlines.
        for receipt in self.requests.values_mut() {
            receipt.report();
        }
        self.requests.retain(|_, receipt| {
            receipt.created.elapsed()
                < if receipt.is_creation {
                    Duration::from_secs(240)
                } else {
                    RECEIPT_TTL
                }
        });
    }
}

impl ServerActor {
    pub(super) async fn handle_mcp_ui_request(
        &mut self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        self.require_auth(client_id)?;
        self.mcp_ui.compact();
        match request_type {
            "uiControl.register" => {
                self.require_mcp_ui_app(client_id)?;
                let window_id = required_short(payload, "windowId", 128)?;
                if self
                    .mcp_ui
                    .windows
                    .iter()
                    .any(|(existing_id, existing_window)| {
                        *existing_id != client_id && existing_window == &window_id
                    })
                {
                    return Err(HostError::state(
                        "Workbench window ID is already registered.",
                    ));
                }
                self.mcp_ui.windows.insert(client_id, window_id.clone());
                self.mcp_ui.note_window(client_id, payload["focused"].as_bool());
                Ok(json!({"registered": true, "windowId": window_id}))
            }
            "uiControl.unregister" => {
                self.require_mcp_ui_app(client_id)?;
                let window_id = required_short(payload, "windowId", 128)?;
                if self.mcp_ui.windows.get(&client_id) != Some(&window_id) {
                    return Err(HostError::unauthorized(
                        "Only the registered Workbench window may unregister itself.",
                    ));
                }
                self.mcp_ui.disconnect(client_id);
                Ok(json!({"registered": false}))
            }
            "uiControl.windows" => {
                let (_, workspace_id) = self.verified_mcp_caller(client_id, payload).await?;
                let windows = self.mcp_ui.windows.values().cloned().collect::<Vec<_>>();
                Ok(json!({"workspaceId": workspace_id, "windows": windows}))
            }
            "uiControl.request" => {
                let (session_handle, workspace_id) = self.verified_mcp_caller(client_id, payload).await?;
                if self
                    .mcp_ui
                    .requests
                    .values()
                    .filter(|value| value.status == "accepted")
                    .count()
                    >= MAX_PENDING_REQUESTS
                {
                    return Err(HostError::state("Workbench UI control queue is full."));
                }
                let action = required_short(payload, "action", 40)?;
                if workspace_id.is_empty() && action != "list_native_editor_tabs" {
                    return Err(HostError::format("An exact active workspaceId is required."));
                }
                let mut arguments = validate_ui_arguments(&action, payload.get("arguments"))?;
                let target_workspace_id = self
                    .validate_navigation_target(&action, &arguments, &workspace_id)
                    .await?;
                // Resolve the default Project using the Host-owned caller Workspace.
                let expected_project_id = if action == "create_workspace" {
                    let caller = self
                        .runtime_store
                        .find_workspace(&workspace_id)
                        .await
                        .map_err(|error| HostError::state(error.to_string()))?
                        .filter(|workspace| {
                            workspace.status == WorkspaceStatus::Active
                                && workspace.archived_at.is_none()
                        })
                        .ok_or_else(|| {
                            HostError::unauthorized("Caller Workspace is unavailable.")
                        })?;
                    let project_id = arguments
                        .get("projectId")
                        .and_then(Value::as_str)
                        .unwrap_or(&caller.project_id)
                        .to_owned();
                    if self
                        .runtime_store
                        .find_project(&project_id)
                        .await
                        .map_err(|error| HostError::state(error.to_string()))?
                        .is_none()
                    {
                        return Err(HostError::unauthorized("Target Project is unavailable."));
                    }
                    if let Some(parent_id) =
                        arguments.get("parentWorkspaceId").and_then(Value::as_str)
                    {
                        let parent = self
                            .runtime_store
                            .find_workspace(parent_id)
                            .await
                            .map_err(|error| HostError::state(error.to_string()))?;
                        if !parent.as_ref().is_some_and(|workspace| {
                            workspace.project_id == project_id
                                && workspace.status == WorkspaceStatus::Active
                                && workspace.archived_at.is_none()
                        }) {
                            return Err(HostError::unauthorized(
                                "Parent Workspace must belong to the active target Project.",
                            ));
                        }
                    }
                    arguments["projectId"] = json!(project_id);
                    Some(project_id)
                } else {
                    None
                };
                // Snapshot known Workspace IDs before invoking the App;
                // timestamps are rounded by some storage backends.
                let existing_workspace_ids = if action == "create_workspace" {
                    self.runtime_store
                        .list_all_workspaces()
                        .await
                        .map_err(|error| HostError::state(error.to_string()))?
                        .into_iter()
                        .map(|workspace| workspace.id)
                        .collect()
                } else {
                    Vec::new()
                };
                let editor_request = EditorInspect::from_args(&action, &arguments)?;
                if editor_request.is_some()
                    && self
                        .mcp_ui
                        .requests
                        .values()
                        .filter(|r| {
                            r.editor_request.is_some()
                                && (r.status == "accepted" || r.editor_result.is_some())
                        })
                        .count()
                        >= 128
                {
                    return Err(HostError::state(
                        "Workbench Editor inspection queue is full.",
                    ));
                }
                let expected_tab_id = if action == "select_tab"
                    || matches!(
                        editor_request,
                        Some(EditorInspect::Read { .. } | EditorInspect::Search | EditorInspect::PdfSearch(_) | EditorInspect::GitHistorySearch(_) | EditorInspect::GitDiffSearch(_))
                    ) {
                    Some(required_short(&arguments, "tabId", 128)?)
                } else {
                    None
                };
                let setting_path = if matches!(action.as_str(), "get_setting" | "update_setting") {
                    Some(required_short(&arguments, "path", 128)?)
                } else {
                    None
                };
                if action == "focus_agent" {
                    // Resolve from the live Host, not an MCP-supplied Tab ID.
                    // A caller may only focus a running Agent in its own
                    // workspace, never guess a foreign Tab or stale PTY.
                    let handle = required_short(&arguments, "handle", 128)?;
                    let target = self
                        .sessions
                        .get(&handle)
                        .filter(|target| {
                            target.running()
                                && target.workspace_id == workspace_id
                                && self.agent_presence.get(&handle).is_some()
                        })
                        .ok_or_else(|| {
                            HostError::unauthorized(
                                "Agent is not running in the authorized workspace.",
                            )
                        })?;
                    arguments["tabId"] = json!(target.tab_id);
                }
                let requested_window = optional_short(payload, "windowId", 128)?;
                let native_target = arguments["tabId"]
                    .as_str()
                    .filter(|id| is_native_content_id(id));
                if let Some(id) = native_target {
                    let (owner, _, _) = parse_native_content_id(id)
                        .ok_or_else(|| HostError::format("Invalid native Editor Tab identity."))?;
                    if requested_window.as_deref() != Some(owner) {
                        return Err(HostError::unauthorized(
                            "Native Editor requires its exact registered window.",
                        ));
                    }
                }
                if action == "list_native_editor_tabs"
                    && !requested_window
                        .as_deref()
                        .is_some_and(|window| window.starts_with("native-"))
                {
                    return Err(HostError::format(
                        "Native Editor inventory requires a native windowId.",
                    ));
                }
                let (target_client_id, window_id) = match requested_window {
                    Some(target) => self
                        .mcp_ui
                        .windows
                        .iter()
                        .find(|(_, id)| *id == &target)
                        .map(|(client_id, id)| (*client_id, id.clone()))
                        .ok_or_else(|| {
                            HostError::state("Requested Workbench window is not connected.")
                        })?,
                    None => self.mcp_ui.recent_window().ok_or_else(|| {
                        HostError::state("No Workbench window is connected.")
                    })?,
                };
                if native_target.is_some() || action == "list_native_editor_tabs" {
                    self.require_mcp_ui_app(target_client_id)?;
                }
                let request_id = Uuid::new_v4().to_string();
                let command = event(
                    "mcpUiCommand",
                    json!({
                        "requestId": request_id,
                        "windowId": window_id,
                        "workspaceId": target_workspace_id,
                        "action": action,
                        "arguments": arguments,
                    }),
                );
                if !self.try_client_write(target_client_id, command) {
                    return Err(HostError::state(
                        "Workbench UI command could not be delivered.",
                    ));
                }
                self.mcp_ui.requests.insert(
                    request_id.clone(),
                    McpUiReceipt {
                        mobile_navigation: None,
                        session_handle,
                        target_workspace_id,
                        expected_project_id,
                        existing_workspace_ids,
                        is_creation: action == "create_workspace",
                        expected_tab_id,
                        target_client_id,
                        window_id,
                        created: Instant::now(),

                        status: "accepted",
                        tab_id: None,
                        setting_path,
                        setting_value: None,
                        editor_request,
                        editor_result: None,
                        error_code: None,
                    },
                );
                Ok(json!({"requestId": request_id, "status": "accepted", "applied": false}))
            }
            "uiControl.status" => {
                let (handle, _) = self.verified_mcp_caller(client_id, payload).await?;
                let request_id = required_short(payload, "requestId", 128)?;
                let receipt = self
                    .mcp_ui
                    .requests
                    .get_mut(&request_id)
                    .filter(|receipt| {
                        receipt.mobile_navigation.is_none() && receipt.session_handle == handle
                    })
                    .ok_or_else(|| {
                        HostError::state("UI control request does not exist in this session.")
                    })?;
                let result = receipt.report();
                // Editor content is ephemeral: once delivered, retain only the receipt.
                if receipt.status == "applied" {
                    receipt.editor_result = None;
                }
                Ok(result)
            }
            "uiControl.complete" => {
                self.require_mcp_ui_app(client_id)?;
                let request_id = required_short(payload, "requestId", 128)?;
                let applied = payload
                    .get("applied")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| HostError::format("applied must be boolean."))?;
                let tab_id = optional_short(payload, "tabId", 128)?;
                let error_code = optional_short(payload, "errorCode", 60)?;
                let created_workspace_id = if applied {
                    let record = self
                        .mcp_ui
                        .requests
                        .get(&request_id)
                        .filter(|receipt| receipt.target_client_id == client_id)
                        .ok_or_else(|| {
                            HostError::unauthorized("UI command is not assigned to this window.")
                        })?;
                    if matches!(record.editor_request, Some(EditorInspect::Catalog)) {
                        let catalog = payload
                            .get("editorResult")
                            .filter(|value| validate_native_editor_catalog(value))
                            .ok_or_else(|| HostError::format("Invalid native Editor catalog."))?;
                        if tab_id.is_some() {
                            return Err(HostError::format(
                                "Unexpected Tab ID for native inventory.",
                            ));
                        }
                        let workspace_id = catalog["workspaceId"].as_str().unwrap_or_default();
                        let workspace = self
                            .runtime_store
                            .find_workspace(workspace_id)
                            .await
                            .map_err(|error| HostError::state(error.to_string()))?;
                        if !workspace.is_some_and(|workspace| {
                            workspace.status == WorkspaceStatus::Active
                                && workspace.archived_at.is_none()
                        }) {
                            return Err(HostError::unauthorized(
                                "Native Editor workspace is unavailable.",
                            ));
                        }
                    }
                    if record.is_creation {
                        let created_id = required_short(payload, "createdWorkspaceId", 128)?;
                        if created_id == record.target_workspace_id {
                            return Err(HostError::format(
                                "Creation must produce a new Workspace.",
                            ));
                        }
                        let created = self
                            .runtime_store
                            .find_workspace(&created_id)
                            .await
                            .map_err(|error| HostError::state(error.to_string()))?
                            .ok_or_else(|| {
                                HostError::state("Created Workspace is not registered.")
                            })?;
                        if record.existing_workspace_ids.contains(&created_id) {
                            return Err(HostError::state(
                                "Workspace existed before the creation request.",
                            ));
                        }
                        if Some(created.project_id.as_str())
                            != record.expected_project_id.as_deref()
                            || created.status != WorkspaceStatus::Active
                            || created.archived_at.is_some()
                        {
                            return Err(HostError::unauthorized(
                                "Created Workspace does not match the authorized Project.",
                            ));
                        }
                        Some(created_id)
                    } else {
                        None
                    }
                } else {
                    None
                };
                let receipt = self
                    .mcp_ui
                    .requests
                    .get_mut(&request_id)
                    .filter(|receipt| receipt.target_client_id == client_id)
                    .ok_or_else(|| {
                        HostError::unauthorized("UI command is not assigned to this window.")
                    })?;
                if receipt.status != "accepted" || receipt.created.elapsed() >= receipt.timeout() {
                    return Err(HostError::state("UI command is no longer pending."));
                }
                let editor_result =
                    match (receipt.editor_request, applied, payload.get("editorResult")) {
                        (Some(request), true, Some(value)) => Some(request.validate_result(value)?),
                        (Some(_), true, None) => {
                            return Err(HostError::format("Editor reply is missing."))
                        }
                        (_, _, Some(_)) => {
                            return Err(HostError::format("Unexpected Editor reply."))
                        }
                        _ => None,
                    };
                let setting_value = match receipt.setting_path.as_deref() {
                    Some(path) if applied => {
                        let value = payload.get("settingValue").ok_or_else(|| {
                            HostError::format("Settings response must include a typed value.")
                        })?;
                        if !mcp_setting_value_valid(path, value) {
                            return Err(HostError::format("Invalid MCP settings reply value."));
                        }
                        Some(value.clone())
                    }
                    _ => None,
                };
                if applied
                    && receipt.expected_tab_id.is_some()
                    && tab_id.as_deref() != receipt.expected_tab_id.as_deref()
                {
                    return Err(HostError::format(
                        "Selected tab does not match the authorized target.",
                    ));
                }
                if let Some(created_id) = created_workspace_id {
                    receipt.target_workspace_id = created_id;
                }
                receipt.status = if applied { "applied" } else { "failed" };
                receipt.tab_id = if applied { tab_id } else { None };
                receipt.setting_value = setting_value;
                receipt.editor_result = editor_result;
                receipt.error_code = if applied {
                    None
                } else {
                    Some(public_ui_error_code(error_code.as_deref()))
                };
                Ok(json!({"acknowledged": true, "status": receipt.status}))
            }
            _ => Err(HostError::state("Unknown Workbench UI operation.")),
        }
    }

    /// Paired phones get two fixed navigation actions, never the PTY/MCP
    /// control capability. Only a live registered local App can acknowledge.
    pub(super) async fn handle_mobile_desktop_navigation(
        &mut self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        self.require_auth(client_id)?;
        if !self.clients.get(&client_id).is_some_and(|client| {
            client.kind == ClientKind::Mobile && client.mobile_device_id.is_some()
        }) {
            return Err(HostError::unauthorized(
                "Desktop navigation requires an authenticated paired phone.",
            ));
        }
        self.mcp_ui.compact();
        let object = payload
            .as_object()
            .ok_or_else(|| HostError::format("Invalid desktop navigation payload."))?;
        match request_type {
            "mobile.desktopNavigation.windows" => {
                if !object.is_empty() {
                    return Err(HostError::format("Unexpected navigation arguments."));
                }
                let mut windows = self
                    .mcp_ui
                    .windows
                    .iter()
                    .filter(|(id, _)| self.require_mcp_ui_app(**id).is_ok())
                    .map(|(_, window)| window.clone())
                    .collect::<Vec<_>>();
                windows.sort();
                if windows.len() > 32 {
                    return Err(HostError::state("Too many desktop windows."));
                }
                Ok(json!({"windows":windows}))
            }
            "mobile.desktopNavigation.request" => {
                const KEYS: &[&str] = &[
                    "workspaceId",
                    "relativePath",
                    "action",
                    "windowId",
                    "confirmed",
                    "includeHidden",
                ];
                if object.len() != KEYS.len()
                    || object.keys().any(|key| !KEYS.contains(&key.as_str()))
                    || payload.get("confirmed") != Some(&Value::Bool(true))
                {
                    return Err(HostError::format(
                        "Desktop navigation requires exact arguments and explicit confirmation.",
                    ));
                }
                let action = required_short(payload, "action", 40)?;
                if !matches!(action.as_str(), "open_file" | "reveal_file") {
                    return Err(HostError::format(
                        "Only built-in file navigation is allowed.",
                    ));
                }
                let workspace_id = required_short(payload, "workspaceId", 128)?;
                let relative_path =
                    validate_relative_path(&required_short(payload, "relativePath", 1024)?)?;
                let include_hidden = payload
                    .get("includeHidden")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| HostError::format("Missing hidden-file policy."))?;
                let window_id = required_short(payload, "windowId", 128)?;
                let target_client_id = self
                    .mcp_ui
                    .windows
                    .iter()
                    .find(|(_, id)| *id == &window_id)
                    .map(|(id, _)| *id)
                    .ok_or_else(|| {
                        HostError::state("Selected desktop window is no longer connected.")
                    })?;
                self.require_mcp_ui_app(target_client_id)?;
                let pending = self
                    .mcp_ui
                    .requests
                    .values()
                    .filter(|r| r.status == "accepted")
                    .count();
                let mut own = 0usize;
                let mut total = 0usize;
                for receipt in self.mcp_ui.requests.values() {
                    if let Some(binding) = receipt.mobile_navigation.as_ref() {
                        total += 1;
                        if binding.owner == client_id {
                            own += 1;
                            if receipt.status == "accepted" {
                                return Err(HostError::state(
                                    "Another desktop navigation request is still pending.",
                                ));
                            }
                        }
                    }
                }
                if pending >= MAX_PENDING_REQUESTS || own >= 16 || total >= 128 {
                    return Err(HostError::state(
                        "Desktop navigation queue is full; try later.",
                    ));
                }
                let workspace =
                    super::mobile_workspace_file_requests::validate_mobile_desktop_file(
                        &self.runtime_store,
                        &workspace_id,
                        &relative_path,
                        include_hidden,
                    )
                    .await?;
                // Recheck the durable workspace and window identities before sending.
                let current = self
                    .runtime_store
                    .find_workspace(&workspace_id)
                    .await
                    .map_err(|e| HostError::state(e.to_string()))?
                    .filter(|current| {
                        current.instance_id == workspace.instance_id
                            && current.path == workspace.path
                            && current.project_id == workspace.project_id
                            && current.status == WorkspaceStatus::Active
                            && current.archived_at.is_none()
                    })
                    .ok_or_else(|| HostError::state("Workspace changed; reopen the file."))?;
                if self.mcp_ui.windows.get(&target_client_id) != Some(&window_id) {
                    return Err(HostError::state("Selected desktop window changed."));
                }
                self.require_mcp_ui_app(target_client_id)?;
                let mut arguments = json!({"relativePath":relative_path,"workspaceId":workspace_id,"projectId":current.project_id});
                if action == "open_file" {
                    arguments["editor"] = json!("alera");
                    arguments["openMode"] = json!("reuse");
                }
                let request_id = Uuid::new_v4().to_string();
                let command = event(
                    "mcpUiCommand",
                    json!({
                        "requestId":request_id,"windowId":window_id,"workspaceId":workspace_id,
                        "action":action,"arguments":arguments,
                    }),
                );
                if !self.try_client_write(target_client_id, command) {
                    return Err(HostError::state(
                        "Desktop navigation could not be delivered.",
                    ));
                }
                self.mcp_ui.requests.insert(
                    request_id.clone(),
                    McpUiReceipt {
                        mobile_navigation: Some(MobileNavigationBinding {
                            owner: client_id,
                            action: action.clone(),
                            relative_path: relative_path.clone(),
                        }),
                        session_handle: String::new(),
                        target_workspace_id: workspace_id.clone(),
                        expected_project_id: None,
                        existing_workspace_ids: Vec::new(),
                        is_creation: false,
                        expected_tab_id: None,
                        target_client_id,
                        window_id: window_id.clone(),
                        created: Instant::now(),
                        status: "accepted",
                        tab_id: None,
                        setting_path: None,
                        setting_value: None,
                        editor_request: None,
                        editor_result: None,
                        error_code: None,
                    },
                );
                Ok(
                    json!({"requestId":request_id,"workspaceId":workspace_id,"windowId":window_id,
                    "relativePath":relative_path,"action":action,"status":"accepted","applied":false,"errorCode":null}),
                )
            }
            "mobile.desktopNavigation.status" => {
                if object.len() != 1 || !object.contains_key("requestId") {
                    return Err(HostError::format("Only requestId is accepted."));
                }
                let request_id = required_short(payload, "requestId", 128)?;
                let receipt = self
                    .mcp_ui
                    .requests
                    .get_mut(&request_id)
                    .filter(|r| {
                        r.mobile_navigation
                            .as_ref()
                            .is_some_and(|b| b.owner == client_id)
                    })
                    .ok_or_else(|| {
                        HostError::state(
                            "Desktop navigation request does not belong to this connection.",
                        )
                    })?;
                let report = receipt.report();
                let binding = receipt.mobile_navigation.as_ref().unwrap();
                Ok(
                    json!({"requestId":request_id,"workspaceId":receipt.target_workspace_id,
                    "windowId":receipt.window_id,"relativePath":binding.relative_path,
                    "action":binding.action,"status":report["status"],"applied":report["applied"],
                    "errorCode":report["errorCode"]}),
                )
            }
            _ => Err(HostError::format("Unknown desktop navigation operation.")),
        }
    }

    /// Distinguish the Host-proven caller PTY from a *navigation-only* target.
    /// A forged target ID never grants agent input, shell launch or a foreign
    /// capability. The destination must remain a live, nonarchived workspace
    /// attached to the explicitly named project before any Flutter event.
    async fn validate_navigation_target(
        &self,
        action: &str,
        args: &Value,
        caller_workspace_id: &str,
    ) -> HostResult<String> {
        let navigation = matches!(
            action,
            "open_file"
                | "reveal_file"
                | "focus_workspace"
                | "select_tab"
                | "read_editor_tab"
                | "search_editor_tab"
        );
        let target_workspace_id = if navigation {
            args.get("workspaceId")
                .and_then(Value::as_str)
                .unwrap_or(caller_workspace_id)
        } else {
            caller_workspace_id
        };
        let project_id = args.get("projectId").and_then(Value::as_str);
        if target_workspace_id != caller_workspace_id && project_id.is_none() {
            return Err(HostError::unauthorized(
                "Cross-workspace navigation requires an explicit projectId.",
            ));
        }
        if navigation && (target_workspace_id != caller_workspace_id || project_id.is_some()) {
            let project_id = project_id.ok_or_else(|| {
                HostError::unauthorized("Target project identity was not provided.")
            })?;
            let project_exists = self
                .runtime_store
                .find_project(project_id)
                .await
                .map_err(|error| HostError::state(error.to_string()))?
                .is_some();
            let workspace = self
                .runtime_store
                .find_workspace(target_workspace_id)
                .await
                .map_err(|error| HostError::state(error.to_string()))?;
            if !project_exists
                || !workspace.as_ref().is_some_and(|workspace| {
                    workspace.project_id == project_id
                        && workspace.status == WorkspaceStatus::Active
                        && workspace.archived_at.is_none()
                })
            {
                return Err(HostError::unauthorized(
                    "Navigation target is unavailable or does not belong to the project.",
                ));
            }
        }
        if matches!(
            action,
            "select_tab" | "read_editor_tab" | "search_editor_tab"
        ) {
            let tab_id = required_short(args, "tabId", 128)?;
            if is_native_content_id(&tab_id) {
                if args.get("previewFallback").is_some() {
                    return Err(HostError::format("Preview fallback requires a registered Classic preview Tab."));
                }
                if args.get("pdfCursor").is_some() || args.get("gitCursor").is_some() || args.get("gitDiffCursor").is_some() {
                    return Err(HostError::format("PDF search requires a Classic PDF Tab."));
                }
                if parse_native_content_id(&tab_id).is_none() || project_id.is_none() {
                    return Err(HostError::format(
                        "Native Editor requires an exact Tab and Project identity.",
                    ));
                }
                // Native instance ownership is validated by the bound live UI
                // window, not by the durable Classic Tab registry.
                return Ok(target_workspace_id.to_owned());
            }
            let tab = self
                .runtime_store
                .find_workspace_tab(&tab_id)
                .await
                .map_err(|error| HostError::state(error.to_string()))?;
            if !tab.as_ref().is_some_and(|tab| {
                tab.workspace_id == target_workspace_id
                    && (args.get("pdfCursor").is_none() || tab.kind == "pdf")
                    && (args.get("gitCursor").is_none() || tab.kind == "gitHistory")
                    && (args.get("gitDiffCursor").is_none() || tab.kind == "gitDiff")
                    && (args.get("previewFallback").is_none() || matches!(tab.kind.as_str(), "editor" | "markdownViewer" | "pdf" | "gitHistory" | "gitDiff"))
                    && (action == "select_tab" || matches!(tab.kind.as_str(), "editor" | "gitDiff" | "markdownViewer" | "pdf" | "gitHistory"))
            }) {
                return Err(HostError::unauthorized(
                    "The selected Tab is not in the authorized target Workspace.",
                ));
            }
        }
        Ok(target_workspace_id.to_owned())
    }

    fn require_mcp_ui_app(&self, client_id: u64) -> HostResult<()> {
        let client = self.clients.get(&client_id);
        if client.is_some_and(|client| {
            client.authenticated
                && client.kind == ClientKind::Local
                && client.local_role == LocalClientRole::App
        }) {
            return Ok(());
        }
        Err(HostError::unauthorized(
            "Only a local Alera App may acknowledge UI commands.",
        ))
    }

    /// Shared command engine with distinct authenticated caller origins.
    pub(super) async fn verified_mcp_caller(
        &self, client_id: u64, payload: &Value,
    ) -> HostResult<(String, String)> {
        if payload.get("generation").is_some() {
            let (generation, workspace) = self.verified_management_mcp_origin(client_id, payload).await?;
            return Ok((format!("management:{generation}"), workspace));
        }
        let session = self.require_mcp_ui_session(payload)?;
        Ok((session.id.clone(), session.workspace_id.clone()))
    }

    pub(super) fn require_mcp_ui_session(&self, payload: &Value) -> HostResult<&Session> {
        let handle = required_short(payload, "sessionId", 128)?;
        let workspace_id = required_short(payload, "workspaceId", 128)?;
        let token = required_short(payload, "capability", 128)?;
        let session = self
            .sessions
            .get(&handle)
            .filter(|session| session.running() && session.workspace_id == workspace_id);
        let stored_token = self.mcp_ui.tokens.get(&handle);
        if stored_token.map(String::as_str) != Some(token.as_str()) || session.is_none() {
            return Err(HostError::unauthorized(
                "MCP UI control requires a live Host-minted Terminal capability.",
            ));
        }
        Ok(session.expect("session existence checked"))
    }
}

fn public_ui_error_code(code: Option<&str>) -> &'static str {
    match code {
        Some("setting_conflict") => "setting_conflict",
        Some("setting_invalid") => "setting_invalid",
        Some("invalid_path") => "invalid_path",
        Some("file_missing") => "file_missing",
        Some("tab_missing") => "tab_missing",
        Some("invalid_position") => "invalid_position",
        Some("invalid_editor") => "invalid_editor",
        Some("external_editor_unavailable") => "external_editor_unavailable",
        Some("external_editor_failed") => "external_editor_failed",
        Some("workspace_create_failed") => "workspace_create_failed",
        Some("workspace_missing") => "workspace_missing",
        Some("git_compare_failed") => "git_compare_failed",
        Some("ui_not_ready") => "ui_not_ready",
        Some("preview_unmounted") => "preview_unmounted",
        Some("not_visible") => "not_visible",
        _ => "ui_operation_failed",
    }
}

fn required_short(payload: &Value, key: &str, max_length: usize) -> HostResult<String> {
    optional_short(payload, key, max_length)?
        .ok_or_else(|| HostError::format(format!("{key} must be a non-empty string.")))
}

fn optional_short(payload: &Value, key: &str, max_length: usize) -> HostResult<Option<String>> {
    let Some(value) = payload.get(key) else {
        return Ok(None);
    };
    let text = value
        .as_str()
        .filter(|value| !value.is_empty() && value.len() <= max_length)
        .ok_or_else(|| HostError::format(format!("{key} is invalid.")))?;
    Ok(Some(text.to_owned()))
}

fn validate_relative_path(value: &str) -> HostResult<String> {
    if value.is_empty() || value.len() > 1024 || value.contains('\\') || value.contains(':') {
        return Err(HostError::format("Invalid workspace-relative file path."));
    }
    if value.split('/').any(|segment| {
        segment.is_empty() || segment == "." || segment == ".." || segment.contains('\0')
    }) {
        return Err(HostError::format("Unsafe workspace-relative file path."));
    }
    Ok(value.to_string())
}

fn validate_git_ref(value: &str) -> HostResult<String> {
    if value.is_empty()
        || value.len() > 128
        || value.starts_with('-')
        || value.contains("..")
        || value.contains("@{")
        || value.ends_with('.')
        || value.ends_with('/')
        || !value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c))
    {
        return Err(HostError::format("Invalid Git ref."));
    }
    Ok(value.to_string())
}

fn validate_ui_arguments(action: &str, raw: Option<&Value>) -> HostResult<Value> {
    let args = raw
        .and_then(Value::as_object)
        .ok_or_else(|| HostError::format("UI command arguments must be an object."))?;
    let allowed: &[&str] = match action {
        "open_file" => &[
            "relativePath",
            "workspaceId",
            "projectId",
            "openMode",
            "line",
            "column",
            "editor",
        ],
        "reveal_file" => &["relativePath", "workspaceId", "projectId"],
        "focus_workspace" => &["workspaceId", "projectId"],
        "create_workspace" => &[
            "projectId",
            "sourceBranch",
            "newBranchName",
            "reuseExistingBranch",
            "name",
            "parentWorkspaceId",
        ],
        "select_tab" => &["workspaceId", "projectId", "tabId"],
        "list_native_editor_tabs" => &[],
        "read_editor_tab" => &["workspaceId", "projectId", "tabId", "offset", "maxChars", "previewFallback"],
        "search_editor_tab" => &["workspaceId", "projectId", "tabId", "query", "pdfCursor", "gitCursor", "gitDiffCursor", "previewFallback"],
        "focus_agent" => &["handle"],
        "get_setting" => &["path"],
        "update_setting" => &["path", "expectedValue", "value"],
        "open_settings" => &["sectionId"],
        "open_git_graph" => &[
            "filePath",
            "gitDiffRoot",
            "allBranches",
            "favoritesOnly",
            "selectedRef",
        ],
        "compare_branches" => &["baseRef", "headRef", "gitDiffRoot"],
        _ => return Err(HostError::format("Unsupported Workbench UI action.")),
    };
    if args.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(HostError::format("Unsupported Workbench UI argument."));
    }
    let mut validated = serde_json::Map::new();
    if matches!(
        action,
        "open_file"
            | "reveal_file"
            | "focus_workspace"
            | "select_tab"
            | "read_editor_tab"
            | "search_editor_tab"
    ) {
        for key in ["workspaceId", "projectId"] {
            if let Some(value) = optional_short(raw.unwrap(), key, 128)? {
                validated.insert(key.to_string(), json!(value));
            }
        }
        if matches!(
            action,
            "focus_workspace" | "select_tab" | "read_editor_tab" | "search_editor_tab"
        ) && !validated.contains_key("workspaceId")
        {
            return Err(HostError::format("Navigation workspaceId is required."));
        }
    }
    if action == "create_workspace" {
        if let Some(project_id) = optional_short(raw.unwrap(), "projectId", 128)? {
            validated.insert("projectId".into(), json!(project_id));
        }
        for key in ["sourceBranch", "newBranchName"] {
            let reference = required_short(raw.unwrap(), key, 128)?;
            validated.insert(key.into(), json!(validate_git_ref(&reference)?));
        }
        for key in ["name", "parentWorkspaceId"] {
            if let Some(value) = optional_short(raw.unwrap(), key, 128)? {
                validated.insert(key.into(), json!(value));
            }
        }
        if let Some(reuse) = args.get("reuseExistingBranch") {
            if !reuse.is_boolean() {
                return Err(HostError::format("reuseExistingBranch must be boolean."));
            }
            validated.insert("reuseExistingBranch".into(), reuse.clone());
        }
    }
    if matches!(
        action,
        "select_tab" | "read_editor_tab" | "search_editor_tab"
    ) {
        validated.insert(
            "tabId".into(),
            json!(required_short(raw.unwrap(), "tabId", 128)?),
        );
    }
    if matches!(action, "read_editor_tab" | "search_editor_tab") {
        required_short(raw.unwrap(), "projectId", 128)?;
        EditorInspect::from_args(action, raw.unwrap())?;
        if let Some(fallback) = args.get("previewFallback") {
            if fallback != true {
                return Err(HostError::format("Invalid preview fallback request."));
            }
            validated.insert("previewFallback".into(), json!(true));
        }
        for key in ["offset", "maxChars", "query", "pdfCursor", "gitCursor", "gitDiffCursor"] {
            if let Some(value) = args.get(key) {
                validated.insert(key.into(), value.clone());
            }
        }
    }
    if action == "open_file" {
        let editor =
            optional_short(raw.unwrap(), "editor", 16)?.unwrap_or_else(|| "alera".to_owned());
        if !matches!(editor.as_str(), "alera" | "zed" | "vscode") {
            return Err(HostError::format("editor must be alera, zed or vscode."));
        }
        validated.insert("editor".into(), json!(editor));
        let mode =
            optional_short(raw.unwrap(), "openMode", 16)?.unwrap_or_else(|| "reuse".to_owned());
        if !matches!(mode.as_str(), "reuse" | "new") {
            return Err(HostError::format("openMode must be reuse or new."));
        }
        if editor != "alera" && mode != "reuse" {
            return Err(HostError::format(
                "openMode new is only supported for Alera's built-in editor.",
            ));
        }
        validated.insert("openMode".into(), json!(mode));
        for key in ["line", "column"] {
            if let Some(value) = args.get(key) {
                let position = value
                    .as_u64()
                    .filter(|position| (1..=1_000_000_000).contains(position))
                    .ok_or_else(|| {
                        HostError::format(format!("{key} must be a positive 1-based integer."))
                    })?;
                validated.insert(key.into(), json!(position));
            }
        }
        if validated.contains_key("column") && !validated.contains_key("line") {
            return Err(HostError::format("column requires a 1-based line."));
        }
    }
    if matches!(action, "open_file" | "reveal_file") {
        let path = required_short(raw.unwrap(), "relativePath", 1024)?;
        validated.insert("relativePath".into(), json!(validate_relative_path(&path)?));
    }
    if action == "focus_agent" {
        let handle = required_short(raw.unwrap(), "handle", 128)?;
        validated.insert("handle".into(), json!(handle));
    }
    if matches!(action, "get_setting" | "update_setting") {
        let path = required_short(raw.unwrap(), "path", 128)?;
        let writable = mcp_setting_writable(&path);
        if writable.is_none() || (action == "update_setting" && writable != Some(true)) {
            return Err(HostError::format("MCP setting path is not permitted."));
        }
        validated.insert("path".into(), json!(path));
        if action == "update_setting" {
            let value = args
                .get("value")
                .ok_or_else(|| HostError::format("MCP setting value is required."))?;
            let expected = args
                .get("expectedValue")
                .ok_or_else(|| HostError::format("MCP setting expectedValue is required."))?;
            if !mcp_setting_value_valid(&path, value) || !mcp_setting_value_valid(&path, expected) {
                return Err(HostError::format("MCP setting value is invalid."));
            }
            validated.insert("value".into(), value.clone());
            validated.insert("expectedValue".into(), expected.clone());
        }
    }
    if action == "open_settings" {
        let section = optional_short(raw.unwrap(), "sectionId", 64)?
            .unwrap_or_else(|| "application".to_string());
        if !matches!(
            section.as_str(),
            "application" | "terminal" | "editor" | "agents" | "agentProfiles"
        ) {
            return Err(HostError::format("Unknown Alera settings section."));
        }
        validated.insert("sectionId".into(), json!(section));
    }
    if action == "compare_branches" {
        for key in ["baseRef", "headRef"] {
            let git_ref = required_short(raw.unwrap(), key, 128)?;
            validated.insert(key.into(), json!(validate_git_ref(&git_ref)?));
        }
    }
    if action == "open_git_graph" {
        for key in ["allBranches", "favoritesOnly"] {
            if let Some(value) = args.get(key) {
                if !value.is_boolean() {
                    return Err(HostError::format(format!("{key} must be boolean.")));
                }
                validated.insert(key.to_owned(), value.clone());
            }
        }
        if let Some(value) = optional_short(raw.unwrap(), "selectedRef", 128)? {
            validated.insert("selectedRef".into(), json!(validate_git_ref(&value)?));
        }
        if let Some(value) = optional_short(raw.unwrap(), "filePath", 1024)? {
            validated.insert("filePath".into(), json!(validate_relative_path(&value)?));
        }
    }
    if let Some(value) = optional_short(raw.unwrap(), "gitDiffRoot", 1024)? {
        validated.insert("gitDiffRoot".into(), json!(validate_relative_path(&value)?));
    }
    Ok(Value::Object(validated))
}

/// Flat settings whitelist. No freeform nested objects, executable paths,
/// credentials, quota provider configs, or arbitrary storage operations.
fn mcp_setting_writable(path: &str) -> Option<bool> {
    match path {
        "general.autoGitFetchEnabled"
        | "general.autoGitFetchIntervalMinutes"
        | "terminal.fontSize"
        | "editor.autosaveEnabled"
        | "editor.tabSize" => Some(true),
        "general.confirmProjectRemoval"
        | "general.confirmWorkspaceRemoval"
        | "general.autoArchiveWorkspacesAfterDays" => Some(false),
        _ => None,
    }
}

fn mcp_setting_value_valid(path: &str, value: &Value) -> bool {
    match path {
        "general.autoGitFetchEnabled"
        | "editor.autosaveEnabled"
        | "general.confirmProjectRemoval"
        | "general.confirmWorkspaceRemoval" => value.is_boolean(),
        "general.autoGitFetchIntervalMinutes" => {
            value.as_u64().is_some_and(|v| (1..=60).contains(&v))
        }
        "editor.tabSize" => value.as_u64().is_some_and(|v| (1..=16).contains(&v)),
        "general.autoArchiveWorkspacesAfterDays" => value.as_u64().is_some_and(|v| v <= 36_500),
        "terminal.fontSize" => value
            .as_f64()
            .is_some_and(|v| v.is_finite() && (8.0..=48.0).contains(&v)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_host::client::ClientHandle;
    use crate::terminal_host::server::actor_test_harness::test_actor;
    use crate::terminal_host::server::ClientState;
    use std::collections::HashMap;
    use tokio::sync::mpsc;

    #[test]
    fn validates_ui_command_paths_refs_and_types() {
        for editor in ["alera", "zed", "vscode"] {
            let valid = validate_ui_arguments(
                "open_file",
                Some(
                    &json!({"relativePath":"lib/main.dart","editor":editor,"line":120,"column":8}),
                ),
            )
            .expect("supported external editor and position should be valid");
            assert_eq!(valid["editor"], editor);
            assert_eq!(valid["column"], 8);
        }
        for invalid in [
            json!("cursor"),
            json!("shell"),
            json!("Zed"),
            json!(""),
            json!(true),
            json!(null),
            json!("/tmp/cmd"),
        ] {
            assert!(
                validate_ui_arguments(
                    "open_file",
                    Some(&json!({"relativePath":"main.dart","editor":invalid}))
                )
                .is_err(),
                "unknown/editor executable input must be rejected: {invalid}"
            );
        }
        for invalid in [
            json!(0),
            json!(-2),
            json!(1.5),
            json!("8"),
            json!(true),
            json!(1_000_000_001_u64),
        ] {
            assert!(
                validate_ui_arguments(
                    "open_file",
                    Some(&json!({"relativePath":"main.dart","line":120,"column":invalid}))
                )
                .is_err(),
                "column must be a bounded positive integer: {invalid}"
            );
        }
        assert!(
            validate_ui_arguments(
                "open_file",
                Some(&json!({"relativePath":"main.dart","column":8}))
            )
            .is_err(),
            "column without line is ambiguous"
        );
        assert!(
            validate_ui_arguments(
                "open_file",
                Some(&json!({"relativePath":"main.dart","editor":"zed","openMode":"new"}))
            )
            .is_err(),
            "internal-only new Tab mode must not be silently applied to external editor"
        );
        for line in [1_u64, 42, 1_000_000_000] {
            let command = validate_ui_arguments(
                "open_file",
                Some(&json!({"relativePath":"src/main.rs","line":line})),
            )
            .expect("valid 1-based line should be accepted");
            assert_eq!(command["line"], line);
        }
        for invalid in [
            json!(0),
            json!(-1),
            json!(1.2),
            json!("42"),
            json!(true),
            json!(1_000_000_001_u64),
        ] {
            assert!(
                validate_ui_arguments(
                    "open_file",
                    Some(&json!({"relativePath":"src/main.rs","line":invalid}))
                )
                .is_err(),
                "invalid line must be rejected: {invalid}"
            );
        }
        for (action, args) in [
            (
                "focus_workspace",
                json!({"workspaceId":"target","projectId":"project-b"}),
            ),
            (
                "select_tab",
                json!({"workspaceId":"target","projectId":"project-b","tabId":"tab-b"}),
            ),
            (
                "open_file",
                json!({"workspaceId":"target","projectId":"project-b","relativePath":"src/main.rs","openMode":"new"}),
            ),
            (
                "reveal_file",
                json!({"workspaceId":"target","projectId":"project-b","relativePath":"src/main.rs"}),
            ),
        ] {
            assert!(
                validate_ui_arguments(action, Some(&args)).is_ok(),
                "{action}: {args}"
            );
        }
        assert!(validate_ui_arguments(
            "open_file",
            Some(&json!({"relativePath":"a.rs","openMode":"execute"}))
        )
        .is_err());
        assert!(validate_ui_arguments(
            "select_tab",
            Some(&json!({"workspaceId":"other","tabId":"tab","stdin":"echo unsafe"}))
        )
        .is_err());
        assert!(
            validate_ui_arguments("open_file", Some(&json!({"relativePath":"src/main.rs"})))
                .is_ok()
        );
        assert!(
            validate_ui_arguments("reveal_file", Some(&json!({"relativePath":"../secret"})))
                .is_err()
        );
        assert!(
            validate_ui_arguments("open_file", Some(&json!({"relativePath":"C:/secret"}))).is_err()
        );
        assert!(validate_ui_arguments(
            "compare_branches",
            Some(&json!({"baseRef":"main","headRef":"feature/one"}))
        )
        .is_ok());
        assert!(validate_ui_arguments(
            "compare_branches",
            Some(&json!({"baseRef":"--exec","headRef":"main"}))
        )
        .is_err());
        assert!(
            validate_ui_arguments("open_git_graph", Some(&json!({"allBranches":"yes"}))).is_err()
        );
        assert!(validate_ui_arguments(
            "create_workspace",
            Some(&json!({"sourceBranch":"main","newBranchName":"feature/agent"}))
        )
        .is_ok());
        assert!(validate_ui_arguments(
            "create_workspace",
            Some(&json!({"sourceBranch":"--exec","newBranchName":"feature/agent"}))
        )
        .is_err());
        assert!(validate_ui_arguments("create_workspace",
            Some(&json!({"sourceBranch":"main","newBranchName":"feature/agent","command":"echo unsafe"}))).is_err());
        assert!(validate_ui_arguments("untrusted", Some(&json!({}))).is_err());
        assert!(validate_ui_arguments(
            "open_file",
            Some(&json!({"relativePath":"src/main.rs","shell":"cmd"}))
        )
        .is_err());
        assert!(validate_ui_arguments(
            "get_setting",
            Some(&json!({
                "path":"terminal.fontSize",
            }))
        )
        .is_ok());
        assert!(validate_ui_arguments(
            "update_setting",
            Some(&json!({
                "path":"terminal.fontSize", "value":16, "expectedValue":13,
            }))
        )
        .is_ok());
        assert!(validate_ui_arguments(
            "update_setting",
            Some(&json!({
                "path":"terminal.fontSize", "value":100, "expectedValue":13,
            }))
        )
        .is_err());
        assert!(validate_ui_arguments(
            "update_setting",
            Some(&json!({
                "path":"general.autoGitFetchIntervalMinutes", "value":0, "expectedValue":5,
            }))
        )
        .is_err());
        assert!(validate_ui_arguments(
            "update_setting",
            Some(&json!({
                "path":"general.confirmProjectRemoval", "value":false,"expectedValue":true,
            }))
        )
        .is_err());
        assert!(validate_ui_arguments(
            "get_setting",
            Some(&json!({
                "path":"agents.quotas",
            }))
        )
        .is_err());
        assert!(validate_ui_arguments(
            "update_setting",
            Some(&json!({
                "path":"terminal.fontSize","value":14,"expectedValue":13,"danger":"shell",
            }))
        )
        .is_err());
        assert!(validate_ui_arguments(
            "open_settings",
            Some(&json!({
                "sectionId":"terminal",
            }))
        )
        .is_ok());
        assert!(validate_ui_arguments(
            "open_settings",
            Some(&json!({
                "sectionId":"secrets",
            }))
        )
        .is_err());
    }

    #[test]
    fn receipts_require_real_ui_ack_and_expire() {
        let mut receipt = McpUiReceipt {
            mobile_navigation: None,
            session_handle: "session".into(),
            target_workspace_id: "workspace".into(),
            expected_project_id: None,
            existing_workspace_ids: Vec::new(),
            is_creation: false,
            expected_tab_id: None,
            target_client_id: 1,
            window_id: "main".into(),
            created: Instant::now(),

            status: "accepted",
            tab_id: None,
            setting_path: None,
            setting_value: None,
            editor_request: None,
            editor_result: None,
            error_code: None,
        };
        assert_eq!(receipt.report()["applied"], false);
        receipt.created = Instant::now() - REQUEST_TTL;
        assert_eq!(receipt.report()["errorCode"], "ui_timeout");
        assert_eq!(receipt.report()["applied"], false);
    }

    #[test]
    fn capability_tokens_rotate_and_disconnection_fails_pending() {
        let mut state = McpUiControlState::default();
        let first = state.mint_token("handle");
        assert_eq!(first.len(), 64);
        assert_ne!(first, state.mint_token("handle"));
        state.windows.insert(5, "window".into());
        state.requests.insert(
            "request".into(),
            McpUiReceipt {
                mobile_navigation: None,
                session_handle: "handle".into(),
                target_workspace_id: "workspace".into(),
                expected_project_id: None,
                existing_workspace_ids: Vec::new(),
                is_creation: false,
                expected_tab_id: None,
                target_client_id: 5,
                window_id: "window".into(),
                created: Instant::now(),

                status: "accepted",
                tab_id: None,
                setting_path: None,
                setting_value: None,
                editor_request: None,
                editor_result: None,
                error_code: None,
            },
        );
        state.disconnect(5);
        assert_eq!(
            state.requests.get_mut("request").unwrap().report()["errorCode"],
            "ui_disconnected"
        );
        state.revoke("handle");
        assert!(!state.tokens.contains_key("handle"));
    }

    #[test]
    fn the_window_used_last_is_chosen_until_it_closes() {
        let mut state = McpUiControlState::default();
        assert!(state.recent_window().is_none());
        for (client, window) in [(1, "classic"), (2, "native"), (3, "hidden")] {
            state.windows.insert(client, window.into());
            // Registering in the background is not being used.
            state.note_window(client, (client == 3).then_some(false));
        }
        let recent = |state: &McpUiControlState| state.recent_window().unwrap().1;
        assert_eq!(recent(&state), "native");
        state.note_window(1, Some(true));
        assert_eq!(recent(&state), "classic");
        state.note_window(2, Some(false));
        assert_eq!(recent(&state), "classic");
        state.disconnect(1);
        assert_eq!(recent(&state), "native");
    }

    #[tokio::test]
    async fn host_accepts_only_proven_pty_and_reports_applied_only_after_correct_app_ack() {
        let dir = tempfile::tempdir().unwrap();
        let (app_events, mut app_output) = mpsc::unbounded_channel();
        let (app_pty, _) = mpsc::channel(4);
        let (cli_events, _cli_output) = mpsc::unbounded_channel();
        let (cli_pty, _) = mpsc::channel(4);
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (
                    1,
                    ClientState::local(ClientHandle::new(app_events, app_pty), true),
                ),
                (
                    2,
                    ClientState::local(ClientHandle::new(cli_events, cli_pty), false),
                ),
            ]),
            HashMap::from([(
                "handle".to_string(),
                Session::driver_test_stub("handle", 80, 24),
            )]),
        )
        .await;
        assert!(actor
            .handle_mcp_ui_request(2, "uiControl.register", &json!({"windowId":"main"}),)
            .await
            .is_err());
        actor
            .handle_mcp_ui_request(1, "uiControl.register", &json!({"windowId":"main"}))
            .await
            .unwrap();
        let token = actor.mcp_ui.mint_token("handle");
        let request = json!({
            "sessionId":"handle",
            "workspaceId":"workspace",
            "action":"reveal_file",
            "arguments":{"relativePath":"src/main.dart"},
            "capability": token,
        });
        let mut forged = request.clone();
        forged["capability"] = json!("not-host-minted");
        assert!(actor
            .handle_mcp_ui_request(2, "uiControl.request", &forged)
            .await
            .is_err());
        forged["capability"] = request["capability"].clone();
        forged["workspaceId"] = json!("foreign-workspace");
        assert!(actor
            .handle_mcp_ui_request(2, "uiControl.request", &forged)
            .await
            .is_err());
        let accepted = actor
            .handle_mcp_ui_request(2, "uiControl.request", &request)
            .await
            .unwrap();
        assert_eq!(accepted["status"], "accepted");
        assert_eq!(accepted["applied"], false);
        assert!(app_output.try_recv().is_ok());
        let request_id = accepted["requestId"].as_str().unwrap();
        let status = json!({
            "sessionId":"handle",
            "workspaceId":"workspace",
            "capability":token,
            "requestId":request_id,
        });
        let waiting = actor
            .handle_mcp_ui_request(2, "uiControl.status", &status)
            .await
            .unwrap();
        assert_eq!(waiting["applied"], false);
        assert_eq!(waiting["status"], "accepted");
        assert!(actor
            .handle_mcp_ui_request(
                2,
                "uiControl.complete",
                &json!({
                    "requestId":request_id, "applied":true
                })
            )
            .await
            .is_err());
        actor
            .handle_mcp_ui_request(
                1,
                "uiControl.complete",
                &json!({
                    "requestId":request_id, "applied":true, "tabId":"file-tab"
                }),
            )
            .await
            .unwrap();
        let applied = actor
            .handle_mcp_ui_request(2, "uiControl.status", &status)
            .await
            .unwrap();
        assert_eq!(applied["applied"], true);
        assert_eq!(applied["tabId"], "file-tab");
        assert!(actor
            .handle_mcp_ui_request(
                1,
                "uiControl.complete",
                &json!({
                    "requestId":request_id, "applied":true
                })
            )
            .await
            .is_err());
        actor.mcp_ui.revoke("handle");
        assert!(actor
            .handle_mcp_ui_request(2, "uiControl.status", &status)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn one_window_gets_a_command_the_named_one_or_the_one_used_last() {
        let dir = tempfile::tempdir().unwrap();
        let (first_events, mut first_output) = mpsc::unbounded_channel();
        let (first_pty, _) = mpsc::channel(4);
        let (second_events, mut second_output) = mpsc::unbounded_channel();
        let (second_pty, _) = mpsc::channel(4);
        let (cli_events, _cli_output) = mpsc::unbounded_channel();
        let (cli_pty, _) = mpsc::channel(4);
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (
                    10,
                    ClientState::local(ClientHandle::new(first_events, first_pty), true),
                ),
                (
                    20,
                    ClientState::local(ClientHandle::new(second_events, second_pty), true),
                ),
                (
                    30,
                    ClientState::local(ClientHandle::new(cli_events, cli_pty), false),
                ),
            ]),
            HashMap::from([(
                "handle".to_string(),
                Session::driver_test_stub("handle", 80, 24),
            )]),
        )
        .await;
        let token = actor.mcp_ui.mint_token("handle");
        let mut request = json!({
            "sessionId":"handle",
            "workspaceId":"workspace",
            "capability": token,
            "action":"open_git_graph",
            "arguments":{},
        });
        assert!(actor
            .handle_mcp_ui_request(30, "uiControl.request", &request)
            .await
            .is_err());
        actor
            .handle_mcp_ui_request(10, "uiControl.register", &json!({"windowId":"first"}))
            .await
            .unwrap();
        actor
            .handle_mcp_ui_request(20, "uiControl.register", &json!({"windowId":"second"}))
            .await
            .unwrap();
        // Without a window, the one the user had in front last is meant.
        let front = json!({"windowId":"first","focused":true});
        actor
            .handle_mcp_ui_request(10, "uiControl.register", &front)
            .await
            .unwrap();
        actor
            .handle_mcp_ui_request(30, "uiControl.request", &request)
            .await
            .unwrap();
        assert!(first_output.try_recv().is_ok());
        assert!(second_output.try_recv().is_err());
        request["windowId"] = json!("missing");
        assert!(actor
            .handle_mcp_ui_request(30, "uiControl.request", &request)
            .await
            .is_err());
        request["windowId"] = json!("second");
        let accepted = actor
            .handle_mcp_ui_request(30, "uiControl.request", &request)
            .await
            .unwrap();
        assert_eq!(accepted["applied"], false);
        assert!(
            first_output.try_recv().is_err(),
            "untargeted Flutter App received a command"
        );
        assert!(
            second_output.try_recv().is_ok(),
            "targeted Flutter App did not receive a command"
        );
        let id = accepted["requestId"].as_str().unwrap();
        assert!(
            actor
                .handle_mcp_ui_request(
                    10,
                    "uiControl.complete",
                    &json!({
                        "requestId":id, "applied":true
                    })
                )
                .await
                .is_err(),
            "wrong App must not ACK other window's command"
        );
        actor
            .handle_mcp_ui_request(
                20,
                "uiControl.complete",
                &json!({
                    "requestId":id, "applied":true, "tabId":"git-history"
                }),
            )
            .await
            .unwrap();
        let mut status = request.clone();
        status["requestId"] = json!(id);
        assert_eq!(
            actor
                .handle_mcp_ui_request(30, "uiControl.status", &status)
                .await
                .unwrap()["tabId"],
            "git-history"
        );
        assert!(
            actor
                .handle_mcp_ui_request(
                    10,
                    "uiControl.unregister",
                    &json!({
                        "windowId":"second"
                    })
                )
                .await
                .is_err(),
            "cannot unregister another window"
        );
    }
}
