//! Local MCP stdio server with read-only discovery and capability-bound
//! Workbench navigation and Agent collaboration using the authenticated Host.
//!
//! Keep all stdout traffic as newline-delimited JSON-RPC. In particular, do
//! not delegate to the existing human-oriented CLI printing paths.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ignore::WalkBuilder;
use serde_json::{json, Map, Value};
use tokio::io::{self, AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::cli::{McpAction, McpCommand, RuntimeDirArgs};
use crate::runtime_host_client::RuntimeHostRpcClient;

const PROTOCOL_VERSION: &str = "2025-06-18";
const MAX_LINE_BYTES: usize = 1_048_576;
const MAX_RESULT_COUNT: usize = 100;
const MAX_TERMINAL_OUTPUT_BYTES: u64 = 8_192;
const MAX_FILE_SCAN_ENTRIES: usize = 20_000;
const MCP_UI_WAIT: Duration = Duration::from_secs(13);

pub(crate) async fn run(command: McpCommand) -> i32 {
    match command.action {
        McpAction::Serve => serve(&command.runtime).await,
        McpAction::ServeManagement => crate::management_mcp::serve(&command.runtime).await,
        McpAction::RemoteTools => {
            println!("{}", crate::terminal_host::remote_mcp_catalog::catalog_json());
            0
        }
    }
}

async fn serve(runtime: &RuntimeDirArgs) -> i32 {
    serve_scoped(runtime, None).await
}

pub(crate) async fn serve_scoped(
    runtime: &RuntimeDirArgs,
    management: Option<(&crate::management_mcp::Auth, crate::management_mcp::Program)>,
) -> i32 {
    let stdin = io::stdin();
    let mut input = BufReader::new(stdin);
    let mut output = io::stdout();
    // Do not start a Host as a side effect of a read-only MCP tool.
    let mut client = None;

    loop {
        let response = match read_mcp_line(&mut input).await {
            Ok(Some(McpLine::Data(line))) => {
                if let Some((auth, program)) = management {
                    crate::management_mcp::dispatch(&line, runtime, auth, &mut client, program).await
                } else {
                    dispatch(&line, runtime, &mut client).await
                }
            }
            Ok(Some(McpLine::Oversized)) => {
                Some(rpc_error(Value::Null, -32600, "MCP request is too large"))
            }
            Ok(Some(McpLine::InvalidUtf8)) => Some(rpc_error(
                Value::Null,
                -32700,
                "Invalid UTF-8 in MCP request",
            )),
            Ok(None) => break,
            Err(error) => {
                eprintln!("Alera MCP stdin closed: {error}");
                return 1;
            }
        };
        if let Some(response) = response {
            let mut frame = match serde_json::to_vec(&response) {
                Ok(bytes) => bytes,
                Err(error) => {
                    eprintln!("Alera MCP could not encode response: {error}");
                    return 1;
                }
            };
            frame.push(b'\n');
            if let Err(error) = output.write_all(&frame).await {
                eprintln!("Alera MCP stdout closed: {error}");
                return 1;
            }
            if let Err(error) = output.flush().await {
                eprintln!("Alera MCP stdout flush failed: {error}");
                return 1;
            }
        }
    }
    0
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum McpLine {
    Data(String),
    Oversized,
    InvalidUtf8,
}

/// Read a newline-delimited JSON-RPC frame without buffering an unbounded
/// request. Oversized input is drained to the next newline so a subsequent
/// valid request on the same stdio channel remains usable.
pub(crate) async fn read_mcp_line<R: AsyncBufRead + Unpin>(reader: &mut R) -> io::Result<Option<McpLine>> {
    let mut content = Vec::new();
    let mut oversized = false;
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            if content.is_empty() && !oversized {
                return Ok(None);
            }
            break;
        }
        let separator = available.iter().position(|byte| *byte == b'\n');
        let content_len = separator.unwrap_or(available.len());
        if !oversized {
            if content.len().saturating_add(content_len) > MAX_LINE_BYTES {
                oversized = true;
                content.clear();
            } else {
                content.extend_from_slice(&available[..content_len]);
            }
        }
        reader.consume(content_len + usize::from(separator.is_some()));
        if separator.is_some() {
            break;
        }
    }
    if oversized {
        return Ok(Some(McpLine::Oversized));
    }
    if content.last() == Some(&b'\r') {
        content.pop();
    }
    Ok(Some(match String::from_utf8(content) {
        Ok(line) => McpLine::Data(line),
        Err(_) => McpLine::InvalidUtf8,
    }))
}

async fn dispatch(
    line: &str,
    runtime: &RuntimeDirArgs,
    client: &mut Option<RuntimeHostRpcClient>,
) -> Option<Value> {
    let request: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => return Some(rpc_error(Value::Null, -32700, "Invalid JSON")),
    };
    let Some(object) = request.as_object() else {
        return Some(rpc_error(Value::Null, -32600, "Expected a JSON-RPC object"));
    };
    let id = object.get("id").cloned();
    let Some(id) = id else {
        // MCP notifications have no response. Do not let a notification
        // accidentally invoke tools, even if it claims tools/call as a method.
        return None;
    };
    if !id.is_string() && !id.is_number() {
        return Some(rpc_error(
            Value::Null,
            -32600,
            "Invalid JSON-RPC request id",
        ));
    }
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Some(rpc_error(id, -32600, "Expected JSON-RPC 2.0"));
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return Some(rpc_error(id, -32600, "Missing JSON-RPC method"));
    };
    let params = object.get("params").unwrap_or(&Value::Null);
    let result = match method {
        "initialize" => {
            if params.as_object().is_none() {
                return Some(rpc_error(id, -32602, "initialize params must be an object"));
            }
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "alera", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "Alera MCP reads the local runtime. UI controls require a live Host-minted Terminal capability and an explicit Flutter applied acknowledgment."
            })
        }
        "ping" => json!({}),
        "tools/list" => {
            // Only a real stdio tool discovery with a live, Host-issued proof
            // may mark a session connected. Metadata discovery outside an
            // Agent remains available and never starts a Host.
            if std::env::var("ALERA_MCP_UI_TOKEN").is_ok_and(|token| token.len() == 64) {
                let probe = tokio::time::timeout(Duration::from_secs(2), async {
                    if client.is_none() {
                        *client = RuntimeHostRpcClient::connect(&crate::runtime_dir(runtime))
                            .await
                            .map_err(host_error)?;
                    }
                    let connected = client.as_mut().ok_or("Alera Runtime Host is unavailable")?;
                    agent_identity(connected).await
                })
                .await;
                if !matches!(probe, Ok(Ok(_))) {
                    *client = None;
                }
            }
            json!({"tools": tool_definitions()})
        }
        "tools/call" => {
            let Some(params) = params.as_object() else {
                return Some(rpc_error(id, -32602, "tools/call params must be an object"));
            };
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(rpc_error(id, -32602, "Missing tool name"));
            };
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            if !arguments.is_object() {
                return Some(rpc_error(id, -32602, "Tool arguments must be an object"));
            }
            if !supported_tool(name) {
                return Some(rpc_error(
                    id,
                    -32602,
                    "Unknown or unavailable Alera MCP tool",
                ));
            }
            let result = execute_tool(name, &arguments, runtime, client).await;
            match result {
                Ok(value) => json!({
                    "content": [{"type": "text", "text": value.to_string()}],
                    "structuredContent": value,
                    "isError": false
                }),
                Err(error) => json!({
                    "content": [{"type": "text", "text": error}],
                    "isError": true
                }),
            }
        }
        _ => return Some(rpc_error(id, -32601, "Unknown MCP method")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

pub(crate) fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

pub(crate) fn tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "alera.list_projects",
            "description": "List visible Alera projects; read-only. Filters by name or path.",
            "inputSchema": {"type": "object", "properties": {
                "query": {"type": "string"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100}
            }, "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "alera.list_workspaces",
            "description": "List Alera workspaces, optionally including archived ones.",
            "inputSchema": {"type": "object", "properties": {
                "projectId": {"type": "string"},
                "includeArchived": {"type": "boolean", "default": false},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100}
            }, "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "alera.get_context",
            "description": "Identify calling Agent's current Project and Workspace",
            "inputSchema": {"type":"object","properties":{},"additionalProperties":false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "alera.list_tabs",
            "description": "List open tabs across all active Alera projects and workspaces, including live GPUI Editor tabs, by default. Optional project/workspace filters narrow the inventory; payloads are not exposed.",
            "inputSchema": {"type": "object", "properties": {
                "workspaceId": {"type": "string"},
                "projectId": {"type": "string"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100},
                "afterTabId": {"type": "string"}
            }, "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "alera.read_tab",
            "description": "Read an open Tab in any active Alera project. Editor, Git Diff, Git History, Markdown and PDF Viewer tabs default to their loaded text (offset/maxChars); Terminal tabs default to retained output (cursor/maxBytes); agentHistory uses before/maxMessages. Text snapshot windowId is optional.",
            "inputSchema": {"type":"object","properties":{
                "tabId":{"type":"string","minLength":1},
                "source":{"type":"string","enum":["terminal","agentHistory","editor","gitDiff","markdown","pdf","gitHistory"]},
                "offset":{"type":"integer","minimum":0,"maximum":16777216},
                "maxChars":{"type":"integer","minimum":1,"maximum":1024},
                "windowId":{"type":"string"},
                "cursor":{"type":"integer","minimum":0},
                "maxBytes":{"type":"integer","minimum":1,"maximum":8192},
                "before":{"type":"integer","minimum":1},
                "maxMessages":{"type":"integer","minimum":1,"maximum":20}
            },"required":["tabId"],"additionalProperties":false},
            "annotations":{"readOnlyHint":true}
        }),
        json!({
            "name": "alera.search_tabs",
            "description": "Search open tab titles, verified Claude/Codex messages, retained Terminal output, live Editor buffers, Git Diff and Git History snapshots and Markdown/PDF text across Alera. source narrows it. To continue, keep the same query and filters and pass whatever is not null: nextAfterTabId as afterTabId, nextSource as resumeSource, nextBeforeCursor as beforeCursor, nextPdfCursor as pdfCursor, nextGitCursor as gitCursor, nextGitDiffCursor as gitDiffCursor. PDF returns pageNumber, Git History commitId and commitNumber, Git Diff filePath and fileNumber. Incomplete patch previews are reported even on a final miss. Restart live Git scans after repository changes.",
            "inputSchema": {"type":"object","properties":{
                "query":{"type":"string","minLength":1,"maxLength":512},
                "projectId":{"type":"string"},"workspaceId":{"type":"string"},
                "source":{"type":"string","enum":["all","title","agentHistory","terminal","editor","gitDiff","markdown","pdf","gitHistory"],"default":"all"},
                "windowId":{"type":"string"},
                "afterTabId":{"type":"string"},"resumeSource":{"type":"string","enum":["agentHistory","terminal","editor","gitDiff","markdown","pdf","gitHistory"]},"beforeCursor":{"type":"integer","minimum":1},"pdfCursor":{"type":"string","maxLength":48},"gitCursor":{"type":"string","maxLength":71},"gitDiffCursor":{"type":"string","maxLength":77},"limit":{"type":"integer","minimum":1,"maximum":100}
            },"required":["query"],"additionalProperties":false},
            "annotations":{"readOnlyHint":true}
        }),
        json!({
            "name": "alera.search_files",
            "description": "Search file names and relative paths in the caller's live workspace. Bounded and Git-ignore aware; does not open files.",
            "inputSchema": {"type": "object", "properties": {
                "query": {"type": "string", "minLength": 1},
                "includeHidden": {"type": "boolean", "default": false},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100}
            }, "required": ["query"], "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "alera.open_file",
            "description": "Open an existing file in the caller's or a target project/workspace. editor defaults to Alera's built-in editor; zed/vscode launch explicitly in the installed external editor instead, without creating an Alera Tab. Optional 1-based line/column select the caret position. openMode reuse/new applies only to the built-in editor. Requires Host authorization and App acknowledgment.",
            "inputSchema": {"type": "object", "properties": {
                "relativePath": {"type": "string", "minLength": 1},
                "workspaceId": {"type": "string"},
                "projectId": {"type": "string"},
                "openMode": {"type": "string", "enum": ["reuse", "new"]},
                "editor": {"type": "string", "enum": ["alera", "zed", "vscode"], "default": "alera", "description": "Built-in Alera editor (default), Zed, or Visual Studio Code. External editors must be installed; no implicit fallback or executable override."},
                "line": {"type": "integer", "minimum": 1, "maximum": 1000000000, "description": "Optional 1-based destination line. Out-of-file-range lines clamp to the last line."},
                "column": {"type": "integer", "minimum": 1, "maximum": 1000000000, "description": "Optional 1-based destination column; requires line."},
                "windowId": {"type": "string"}
            }, "required": ["relativePath"], "additionalProperties": false},
            "annotations": {"readOnlyHint": false}
        }),
        json!({
            "name": "alera.reveal_file",
            "description": "Locate an existing file in Alera Explorer without opening a Tab; confirms Explorer selection and scroll.",
            "inputSchema": {"type": "object", "properties": {
                "relativePath": {"type": "string", "minLength": 1},
                "workspaceId": {"type": "string"},
                "projectId": {"type": "string"},
                "windowId": {"type": "string"}
            }, "required": ["relativePath"], "additionalProperties": false},
            "annotations": {"readOnlyHint": false}
        }),
        json!({
            "name": "alera.focus_workspace",
            "description": "Switch the Alera UI to an existing active Workspace, including another Project, without spawning a Terminal. Cross-workspace navigation requires projectId.",
            "inputSchema": {"type": "object", "properties": {
                "workspaceId": {"type": "string", "minLength": 1},
                "projectId": {"type": "string"},
                "windowId": {"type": "string"}
            }, "required": ["workspaceId"], "additionalProperties": false},
            "annotations": {"readOnlyHint": false}
        }),
        json!({
            "name": "alera.create_workspace",
            "description": "Create and open a new Alera-managed Workspace, defaulting to the calling Agent's Project; use projectId for cross-project creation. Uses Workbench creation and Host authorization.",
            "inputSchema": {"type":"object","properties":{
                "projectId":{"type":"string"},
                "sourceBranch":{"type":"string","minLength":1},
                "newBranchName":{"type":"string","minLength":1},
                "reuseExistingBranch":{"type":"boolean","default":false},
                "name":{"type":"string"},
                "parentWorkspaceId":{"type":"string"},
                "skipSetup":{"type":"boolean","default":false,"description":"Run no setup and copy nothing. Needed for a worktree an external Agent works in. The Workspace is not opened in a window."},
                "windowId":{"type":"string"}
            },"required":["sourceBranch","newBranchName"],"additionalProperties":false},
            "annotations":{"readOnlyHint":false}
        }),
        json!({
            "name": "alera.select_tab",
            "description": "Select an existing tab in an active Alera Workspace, including another Project. Never sends Terminal input or remints a PTY. Cross-workspace and GPUI Editor selection require projectId; GPUI IDs bind to the owning window.",
            "inputSchema": {"type": "object", "properties": {
                "workspaceId": {"type": "string", "minLength": 1},
                "projectId": {"type": "string"},
                "tabId": {"type": "string", "minLength": 1},
                "windowId": {"type": "string"}
            }, "required": ["workspaceId", "tabId"], "additionalProperties": false},
            "annotations": {"readOnlyHint": false}
        }),
        json!({
            "name": "alera.open_git_graph",
            "description": "Open or reuse Alera Git Graph Tab; wait for actual UI acknowledgment.",
            "inputSchema": {"type": "object", "properties": {
                "windowId": {"type": "string"},
                "gitDiffRoot": {"type": "string"},
                "filePath": {"type": "string"},
                "allBranches": {"type": "boolean"},
                "favoritesOnly": {"type": "boolean"},
                "selectedRef": {"type": "string"}
            }, "additionalProperties": false},
            "annotations": {"readOnlyHint": false}
        }),
        json!({
            "name": "alera.compare_branches",
            "description": "Compare two Git refs with existing Alera Git engine and display Diff Tab.",
            "inputSchema": {"type": "object", "properties": {
                "windowId": {"type": "string"},
                "gitDiffRoot": {"type": "string"},
                "baseRef": {"type": "string", "minLength": 1},
                "headRef": {"type": "string", "minLength": 1}
            }, "required": ["baseRef", "headRef"], "additionalProperties": false},
            "annotations": {"readOnlyHint": false}
        }),
        json!({
            "name": "alera.search_agents",
            "description": "Search running agents inside the caller's live workspace by prompt, type, activity or state.",
            "inputSchema": {"type": "object", "properties": {
                "query": {"type": "string"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100}
            }, "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "alera.get_agent_activity",
            "description": "Read bounded structured activity for an agent in the caller's live workspace.",
            "inputSchema": {"type": "object", "properties": {
                "handle": {"type": "string"}
            }, "required": ["handle"], "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "alera.read_agent_output",
            "description": "Read bounded, cursor-paged terminal output of a session in the caller's live workspace. Output is not a completion receipt.",
            "inputSchema": {"type": "object", "properties": {
                "handle": {"type": "string"},
                "cursor": {"type": "integer", "minimum": 0},
                "maxBytes": {"type": "integer", "minimum": 1, "maximum": 8192}
            }, "required": ["handle"], "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "alera.focus_agent",
            "description": "Focus an existing running same-workspace Agent Terminal; requires Host capability and Flutter applied ACK, never recreates PTY.",
            "inputSchema": {"type": "object", "properties": {
                "handle": {"type": "string", "minLength": 1},
                "windowId": {"type": "string"}
            }, "required": ["handle"], "additionalProperties": false},
            "annotations": {"readOnlyHint": false}
        }),
        json!({
            "name": "alera.send_agent_message",
            "description": "Queue one durable Orchestration v2 message to a different live same-workspace Agent. Busy Agents receive it when idle; queued/delivered is not task completion.",
            "inputSchema": {"type": "object", "properties": {
                "toHandle": {"type": "string", "minLength": 1, "maxLength": 128},
                "subject": {"type": "string", "minLength": 1, "maxLength": 128},
                "body": {"type": "string", "minLength": 1, "maxLength": 8192},
                "clientMutationId": {"type": "string", "minLength": 1, "maxLength": 128}
            }, "required": ["toHandle", "subject", "body", "clientMutationId"], "additionalProperties": false},
            "annotations": {"readOnlyHint": false}
        }),
        json!({
            "name": "alera.get_agent_message_status",
            "description": "Read queued/delivered/read status for this Agent's own message. Delivery or read is not task completion.",
            "inputSchema": {"type": "object", "properties": {
                "messageId": {"type": "string", "minLength": 1, "maxLength": 128}
            }, "required": ["messageId"], "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "alera.list_settings",
            "description": "Discover supported, strictly typed Alera settings including ownership and write limits. Sensitive settings are excluded.",
            "inputSchema": {"type": "object", "properties": {
                "query": {"type": "string"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100}
            }, "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "alera.get_setting",
            "description": "Read one allowlisted non-sensitive setting from the live Alera Flutter SettingsController with a Host-verified Agent capability.",
            "inputSchema": {"type": "object", "properties": {
                "path": {"type": "string", "minLength": 1},
                "windowId": {"type": "string"}
            }, "required": ["path"], "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "alera.update_setting",
            "description": "Update one allowlisted safe setting through its real Alera UI settings owner; requires expectedValue compare-and-set and readback confirmation. Rejects unsafe/secret options.",
            "inputSchema": {"type": "object", "properties": {
                "path": {"type": "string", "minLength": 1},
                "value": {"type": ["boolean", "integer", "number"]},
                "expectedValue": {"type": ["boolean", "integer", "number"]},
                "windowId": {"type": "string"}
            }, "required": ["path", "value", "expectedValue"], "additionalProperties": false},
            "annotations": {"readOnlyHint": false}
        }),
        json!({
            "name": "alera.open_settings",
            "description": "Open the existing Alera settings dialog at an allowed section and confirm the Flutter UI rendered it.",
            "inputSchema": {"type": "object", "properties": {
                "sectionId": {"type": "string", "enum": ["application", "terminal", "editor", "agents", "agentProfiles"]},
                "windowId": {"type": "string"}
            }, "additionalProperties": false},
            "annotations": {"readOnlyHint": false}
        }),
    ]
}

/// Only explicitly reviewed non-secret settings are discoverable over MCP.
/// Host and Flutter each independently enforce the exact path/type allowlist.
fn mcp_settings_catalog() -> Vec<Value> {
    vec![
        json!({"path":"general.autoGitFetchEnabled",
            "owner":"localOnlyUi","sectionId":"application","type":"boolean",
            "writable":true,"default":true}),
        json!({"path":"general.autoGitFetchIntervalMinutes",
            "owner":"localOnlyUi","sectionId":"application","type":"integer",
            "minimum":1,"maximum":60,"writable":true,"default":5}),
        json!({"path":"terminal.fontSize",
            "owner":"portableConfiguration","sectionId":"terminal","type":"number",
            "minimum":8,"maximum":48,"writable":true,"default":13}),
        json!({"path":"editor.autosaveEnabled",
            "owner":"portableConfiguration","sectionId":"editor","type":"boolean",
            "writable":true,"default":false}),
        json!({"path":"editor.tabSize",
            "owner":"portableConfiguration","sectionId":"editor","type":"integer",
            "minimum":1,"maximum":16,"writable":true,"default":4}),
        json!({"path":"general.confirmProjectRemoval",
            "owner":"runtimeOperational+portableConfiguration","sectionId":"application",
            "type":"boolean","writable":false,"default":true}),
        json!({"path":"general.confirmWorkspaceRemoval",
            "owner":"runtimeOperational+portableConfiguration","sectionId":"application",
            "type":"boolean","writable":false,"default":true}),
        json!({"path":"general.autoArchiveWorkspacesAfterDays",
            "owner":"runtimeOperational+portableConfiguration","sectionId":"application",
            "type":"integer","writable":false,"default":30}),
    ]
}

pub(crate) fn supported_tool(name: &str) -> bool {
    matches!(
        name,
        "alera.list_projects"
            | "alera.list_workspaces"
            | "alera.get_context"
            | "alera.list_tabs"
            | "alera.read_tab"
            | "alera.search_tabs"
            | "alera.search_files"
            | "alera.open_file"
            | "alera.reveal_file"
            | "alera.focus_workspace"
            | "alera.create_workspace"
            | "alera.select_tab"
            | "alera.open_git_graph"
            | "alera.compare_branches"
            | "alera.search_agents"
            | "alera.get_agent_activity"
            | "alera.read_agent_output"
            | "alera.focus_agent"
            | "alera.send_agent_message"
            | "alera.get_agent_message_status"
            | "alera.list_settings"
            | "alera.get_setting"
            | "alera.update_setting"
            | "alera.open_settings"
    )
}

async fn execute_tool(
    name: &str,
    args: &Value,
    runtime: &RuntimeDirArgs,
    client: &mut Option<RuntimeHostRpcClient>,
) -> Result<Value, String> {
    execute_scoped_tool(name, args, runtime, client, None).await
}

// Shared tool implementation with an explicit, independently verified
// management origin. No synthetic Terminal identity is introduced.
pub(crate) fn management_workspace_argument(name: &str) -> bool {
    matches!(name, "alera.get_context" | "alera.search_files" | "alera.create_workspace"
        | "alera.open_git_graph" | "alera.compare_branches" | "alera.search_agents"
        | "alera.get_agent_activity" | "alera.read_agent_output" | "alera.focus_agent"
        | "alera.send_agent_message" | "alera.get_agent_message_status"
        | "alera.update_setting" | "alera.open_settings" | "alera.get_setting")
}

// Navigation already has a workspaceId field in the ordinary MCP schema,
// where a Terminal caller can omit it. A global Agent has no such default.
pub(crate) fn management_requires_workspace(name: &str) -> bool {
    // A message to a worker of a Bot is found without a workspace.
    (management_workspace_argument(name)
        && !matches!(name, "alera.get_context" | "alera.get_agent_message_status"))
        || matches!(name, "alera.open_file" | "alera.reveal_file" |
            "alera.focus_workspace" | "alera.select_tab")
}

struct ScopedMcpClient<'a> {
    inner: &'a mut RuntimeHostRpcClient,
    management: Option<&'a crate::management_mcp::Auth>,
    workspace: Option<String>,
}
impl std::ops::Deref for ScopedMcpClient<'_> {
    type Target = RuntimeHostRpcClient;
    fn deref(&self) -> &Self::Target { self.inner }
}
impl std::ops::DerefMut for ScopedMcpClient<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target { self.inner }
}
struct McpIdentity {
    workspace: String,
    proof: Value,
}
impl McpIdentity {
    fn payload(&self, mut arguments: Value) -> Value {
        for (key, value) in self.proof.as_object().expect("MCP identity object") {
            arguments[key] = value.clone();
        }
        arguments
    }
    fn require_workspace(&self) -> Result<&str, String> {
        if self.workspace.is_empty() {
            Err("Specify an exact active workspaceId for this global Agent operation".into())
        } else {
            Ok(&self.workspace)
        }
    }
}

async fn scoped_identity(
    client: &mut ScopedMcpClient<'_>,
    target: Option<&str>,
) -> Result<McpIdentity, String> {
    if let Some(auth) = client.management {
        let workspace = target.map(str::to_owned).or_else(|| client.workspace.clone()).unwrap_or_default();
        let mut proof = auth.proof();
        if !workspace.is_empty() {
            proof["workspaceId"] = json!(workspace);
        }
        let verified = client.request_value("managementMcp.scope", &proof).await.map_err(host_error)?;
        if verified["authorized"] != true || verified["generation"] != proof["generation"] {
            return Err("Alera management capability is missing or stale".into());
        }
        return Ok(McpIdentity { workspace, proof });
    }
    let (session, workspace, capability) = agent_identity(client.inner).await?;
    Ok(McpIdentity {
        proof: json!({"sessionId":session,"workspaceId":workspace,"capability":capability}),
        workspace,
    })
}

/// The Host ended before it answered, so what was asked may have happened.
pub(crate) const HOST_LEFT: &str = "Alera was replaced before it answered. Check the current state before you try again; the request may have been carried out.";

pub(crate) async fn execute_scoped_tool(
    name: &str,
    args: &Value,
    runtime: &RuntimeDirArgs,
    client: &mut Option<RuntimeHostRpcClient>,
    management: Option<&crate::management_mcp::Auth>,
) -> Result<Value, String> {
    let result = execute_tool_connected(name, args, runtime, client, management).await;
    if result.is_err() {
        // A Host may have restarted. Reconnect on the next request; do not
        // automatically repeat it, even when later write tools are added.
        if let Some(open) = client.as_mut() {
            if open.is_closed().await {
                *client = None;
                return Err(HOST_LEFT.to_string());
            }
        }
        *client = None;
    }
    result
}

async fn execute_tool_connected(
    name: &str,
    args: &Value,
    runtime: &RuntimeDirArgs,
    client: &mut Option<RuntimeHostRpcClient>,
    management: Option<&crate::management_mcp::Auth>,
) -> Result<Value, String> {
    let mut validated = args.clone();
    if management.is_some() && management_workspace_argument(name) {
        validated.as_object_mut().ok_or("Tool arguments must be an object")?.remove("workspaceId");
    }
    check_keys(name, &validated)?;
    let workspace = if management.is_some() {
        let workspace = optional_str(args, "workspaceId")?;
        if management_requires_workspace(name) && workspace.is_none() {
            return Err("Specify an exact active workspaceId for this global Agent operation".into());
        }
        workspace
    } else {
        None
    };
    if client.is_none() {
        *client = RuntimeHostRpcClient::connect(&crate::runtime_dir(runtime))
            .await
            .map_err(|_| "Cannot connect to the authorized Alera runtime host".to_string())?;
    }
    let inner = client
        .as_mut()
        .ok_or_else(|| "Alera runtime host is not running; open Alera first".to_string())?;
    let mut scoped = ScopedMcpClient { inner, management, workspace };
    let client = &mut scoped;
    if management.is_some() {
        scoped_identity(client, None).await?;
    }
    match name {
        "alera.list_settings" => {
            let query = optional_str(args, "query")?.unwrap_or_default();
            let limit = limit(args)?;
            let items = mcp_settings_catalog();
            let filtered = items
                .iter()
                .filter(|item| matches_query(item, &query, &["path", "owner", "type", "sectionId"]))
                .collect::<Vec<_>>();
            let count = filtered.len();
            Ok(json!({
                "kind": "settingsCatalog",
                "items": filtered.into_iter().take(limit).collect::<Vec<_>>(),
                "totalMatches": count,
                "truncated": count > limit,
            }))
        }
        "alera.list_projects" => {
            let limit = limit(args)?;
            let query = optional_str(args, "query")?.unwrap_or_default();
            let projects = host_array(client, "project.list", &json!({})).await?;
            let matched = projects
                .iter()
                .filter(|project| matches_query(project, &query, &["name", "repoPath"]))
                .count();
            let items = projects
                .iter()
                .filter(|project| matches_query(project, &query, &["name", "repoPath"]))
                .take(limit)
                .map(project_fields)
                .collect::<Vec<_>>();
            Ok(
                json!({"kind": "projects", "items": items, "totalMatches": matched, "truncated": matched > limit}),
            )
        }
        "alera.list_workspaces" => {
            let limit = limit(args)?;
            let project_id = optional_str(args, "projectId")?;
            let include_archived = args
                .get("includeArchived")
                .map(|value| {
                    value
                        .as_bool()
                        .ok_or("includeArchived must be boolean".to_string())
                })
                .transpose()?
                .unwrap_or(false);
            let workspaces = host_array(client, "workspace.listAll", &json!({})).await?;
            let filtered = workspaces
                .iter()
                .filter(|w| {
                    project_id
                        .as_ref()
                        .is_none_or(|id| w["projectId"].as_str() == Some(id))
                        && (include_archived || w["status"].as_str() == Some("active"))
                })
                .collect::<Vec<_>>();
            let items = filtered
                .iter()
                .take(limit)
                .map(|item| workspace_fields(item))
                .collect::<Vec<_>>();
            Ok(
                json!({"kind": "workspaces", "items": items, "totalMatches": filtered.len(), "truncated": filtered.len() > limit}),
            )
        }
        "alera.get_context" => {
            let identity = scoped_identity(client, None).await?;
            if client.management.is_some() && identity.workspace.is_empty() {
                return Ok(json!({"kind":"managementContext","scope":"allActiveWorkspaces",
                    "workspaceId":null,"note":"Use list_workspaces to select an explicit target; this Agent is not a Terminal."}));
            }
            let caller_id = identity.require_workspace()?.to_owned();
            let workspaces = host_array(client, "workspace.listAll", &json!({})).await?;
            let workspace = workspaces
                .iter()
                .find(|entry| {
                    entry["id"] == caller_id
                        && entry["status"] == "active"
                        && entry["archivedAt"].is_null()
                })
                .ok_or("The caller Workspace is not active")?;
            let project_id = workspace["projectId"]
                .as_str()
                .ok_or("The caller Workspace has no Project")?;
            let projects = host_array(client, "project.list", &json!({})).await?;
            let project = projects
                .iter()
                .find(|entry| entry["id"] == project_id)
                .ok_or("The caller Project is missing")?;
            Ok(json!({
                "kind": "workspaceContext",
                "project": project_fields(project),
                "workspace": workspace_fields(workspace),
                "defaultProjectId": project_id
            }))
        }
        "alera.list_tabs" | "alera.search_tabs" | "alera.read_tab" => {
            // Global read access is intentional for a Host-authenticated Alera
            // Agent. It does not grant any foreign Agent/PTY mutation capability.
            let identity = scoped_identity(client, None).await?;
            global_tab_tool(client, name, args, &identity).await
        }
        "alera.search_files" => {
            let workspace = caller_workspace(client).await?;
            let query = required_str(args, "query")?;
            let limit = limit(args)?;
            let include_hidden = args
                .get("includeHidden")
                .map(|value| {
                    value
                        .as_bool()
                        .ok_or("includeHidden must be boolean".to_string())
                })
                .transpose()?
                .unwrap_or(false);
            let workspaces = host_array(client, "workspace.listAll", &json!({})).await?;
            let current = workspaces
                .iter()
                .find(|item| {
                    item["id"].as_str() == Some(workspace.as_str()) && item["status"] == "active"
                })
                .ok_or("The caller's workspace is not active")?;
            let path = current["path"]
                .as_str()
                .filter(|path| !path.is_empty())
                .ok_or("Alera workspace path is missing")?;
            let root = PathBuf::from(path);
            let result = tokio::task::spawn_blocking(move || {
                search_workspace_files(&root, &query, limit, include_hidden)
            })
            .await
            .map_err(|_| "File search task failed".to_string())??;
            Ok(json!({
                "kind": "fileMatches", "workspaceId": workspace,
                "items": result.items, "totalMatches": result.matches,
                "scanned": result.scanned, "scanTruncated": result.scan_truncated,
                "truncated": result.matches > limit
            }))
        }
        "alera.create_workspace" if args["skipSetup"] == true => {
            create_without_setup(client, args).await
        }
        "alera.open_file"
        | "alera.reveal_file"
        | "alera.focus_workspace"
        | "alera.create_workspace"
        | "alera.select_tab"
        | "alera.open_git_graph"
        | "alera.compare_branches"
        | "alera.focus_agent"
        | "alera.get_setting"
        | "alera.update_setting"
        | "alera.open_settings" => execute_ui_tool(client, name, args).await,
        "alera.send_agent_message" => {
            let identity = scoped_identity(client, None).await?;
            identity.require_workspace()?;
            let to_handle = required_str(args, "toHandle")?;
            let subject = required_str(args, "subject")?;
            let body = args
                .get("body")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty() && value.len() <= 8192)
                .ok_or("body must be non-empty text no longer than 8192 bytes")?;
            let mutation_id = required_str(args, "clientMutationId")?;
            client
                .request_value(
                    "agentControl.send",
                    &identity.payload(json!({
                        "toHandle": to_handle,
                        "subject": subject, "body": body, "clientMutationId": mutation_id
                    })),
                )
                .await
                .map_err(host_error)
        }
        "alera.get_agent_message_status" => {
            let identity = scoped_identity(client, None).await?;
            if client.management.is_none() {
                identity.require_workspace()?;
            }
            let message_id = required_str(args, "messageId")?;
            client
                .request_value(
                    "agentControl.messageStatus",
                    &identity.payload(json!({"messageId": message_id})),
                )
                .await
                .map_err(host_error)
        }
        "alera.search_agents" => {
            let workspace = scoped_identity(client, None).await?.require_workspace()?.to_owned();
            let limit = limit(args)?;
            let query = optional_str(args, "query")?.unwrap_or_default();
            let agents = workspace_agents(client, &workspace).await?;
            let filtered = agents
                .iter()
                .filter(|a| {
                    matches_query(
                        a,
                        &query,
                        &[
                            "agentType",
                            "agentState",
                            "prompt",
                            "toolName",
                            "lastAssistantMessage",
                        ],
                    )
                })
                .collect::<Vec<_>>();
            let items = filtered
                .iter()
                .take(limit)
                .map(|a| agent_fields(a, false))
                .collect::<Vec<_>>();
            Ok(
                json!({"kind": "agents", "workspaceId": workspace, "items": items, "totalMatches": filtered.len(), "truncated": filtered.len() > limit}),
            )
        }
        "alera.get_agent_activity" => {
            let workspace = scoped_identity(client, None).await?.require_workspace()?.to_owned();
            let handle = required_str(args, "handle")?;
            let agents = workspace_agents(client, &workspace).await?;
            let agent = find_agent(&agents, &handle)?;
            Ok(json!({"kind": "agentActivity", "agent": agent_fields(agent, true)}))
        }
        "alera.read_agent_output" => {
            let workspace = scoped_identity(client, None).await?.require_workspace()?.to_owned();
            let handle = required_str(args, "handle")?;
            let agents = workspace_agents(client, &workspace).await?;
            find_agent(&agents, &handle)?;
            let max_bytes = args
                .get("maxBytes")
                .map(|value| {
                    value
                        .as_u64()
                        .ok_or("maxBytes must be a positive integer".to_string())
                })
                .transpose()?
                .unwrap_or(4096);
            if !(1..=MAX_TERMINAL_OUTPUT_BYTES).contains(&max_bytes) {
                return Err("maxBytes must be between 1 and 8192".to_string());
            }
            let cursor = args
                .get("cursor")
                .map(|value| {
                    value
                        .as_u64()
                        .ok_or("cursor must be non-negative integer".to_string())
                })
                .transpose()?;
            let output = client
                .request_value(
                    "terminal.read",
                    &json!({"sessionId": handle, "cursor": cursor, "maxBytes": max_bytes}),
                )
                .await
                .map_err(host_error)?;
            Ok(json!({
                "kind": "agentOutput",
                "handle": handle,
                "running": output["running"],
                "text": output["text"],
                "baseCursor": output["baseCursor"],
                "cursor": output["cursor"],
                "nextCursor": output["nextCursor"],
                "truncated": output["truncated"]
            }))
        }
        _ => Err("Tool is not enabled".to_string()),
    }
}

/// The window runs the setup of a Workspace it creates, so this asks the Host.
async fn create_without_setup(
    client: &mut ScopedMcpClient<'_>,
    args: &Value,
) -> Result<Value, String> {
    let project = match optional_str(args, "projectId")? {
        Some(project) => project,
        None => {
            let caller = caller_workspace(client).await?;
            let workspaces = host_array(client, "workspace.listAll", &json!({})).await?;
            workspaces
                .iter()
                .find(|workspace| workspace["id"] == caller.as_str())
                .and_then(|workspace| workspace["projectId"].as_str())
                .ok_or("Specify the projectId")?
                .to_owned()
        }
    };
    let mut request = json!({"projectId":project,
        "branch":required_str(args, "newBranchName")?,"skipSetup":true});
    if args["reuseExistingBranch"] == true {
        request["reuseExistingBranch"] = json!(true);
    } else {
        request["sourceBranch"] = json!(required_str(args, "sourceBranch")?);
    }
    for name in ["name", "parentWorkspaceId"] {
        if let Some(value) = optional_str(args, name)? {
            request[name] = json!(value);
        }
    }
    let created = client
        .request_value_with_deadline("workspace.createManaged", &request, 180_000)
        .await
        .map_err(host_error)?;
    let id = created["workspace"]["id"]
        .as_str()
        .ok_or("Host did not confirm a new Workspace")?;
    Ok(json!({"kind":"workspaceCreated","workspaceId":id,"projectId":project,"setupSkipped":true}))
}

async fn execute_ui_tool(
    client: &mut ScopedMcpClient<'_>,
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    let identity = scoped_identity(client, args["workspaceId"].as_str()).await?;
    let workspace = identity.workspace.clone();
    if name != "alera.__list_native_editor_tabs" {
        identity.require_workspace()?;
    }
    let action = match name {
        "alera.open_file" => "open_file",
        "alera.reveal_file" => "reveal_file",
        "alera.focus_workspace" => "focus_workspace",
        "alera.create_workspace" => "create_workspace",
        "alera.select_tab" => "select_tab",
        "alera.open_git_graph" => "open_git_graph",
        "alera.compare_branches" => "compare_branches",
        "alera.focus_agent" => "focus_agent",
        "alera.get_setting" => "get_setting",
        "alera.update_setting" => "update_setting",
        "alera.open_settings" => "open_settings",
        "alera.__read_editor_tab" => "read_editor_tab",
        "alera.__search_editor_tab" => "search_editor_tab",
        "alera.__list_native_editor_tabs" => "list_native_editor_tabs",
        _ => return Err("Unknown MCP UI tool".to_string()),
    };
    let mut arguments = args.as_object().cloned().unwrap_or_default();
    // False is the ordinary creation, which the window does not know about.
    if name == "alera.create_workspace" {
        arguments.remove("skipSetup");
    }
    if client.management.is_some() && management_workspace_argument(name) {
        arguments.remove("workspaceId");
    }
    let mut window_id = arguments.remove("windowId");
    if matches!(
        action,
        "select_tab" | "read_editor_tab" | "search_editor_tab"
    ) {
        if let Some(id) = arguments
            .get("tabId")
            .and_then(Value::as_str)
            .filter(|id| alera_core::mcp_editor::is_native_content_id(id))
        {
            let (window, _, _) = alera_core::mcp_editor::parse_native_content_id(id)
                .ok_or("Invalid native Editor Tab identity")?;
            if window_id.as_ref().is_some_and(|value| value != window) {
                return Err("Native Editor Tab belongs to another window".into());
            }
            if arguments.get("projectId").and_then(Value::as_str).is_none() {
                return Err("Native Editor Tab requires projectId".into());
            }
            window_id = Some(json!(window));
        }
    }
    let mut request = identity.payload(json!({
        "action": action,
        "arguments": arguments
    }));
    if let Some(window_id) = window_id {
        request["windowId"] = window_id;
    }
    let accepted = client
        .request_value("uiControl.request", &request)
        .await
        .map_err(host_error)?;
    let request_id = accepted["requestId"]
        .as_str()
        .ok_or("Host did not return a UI command request ID")?
        .to_owned();
    if accepted["status"] != "accepted" || accepted["applied"] != false {
        return Err("Host returned an invalid UI receipt".to_string());
    }
    let deadline = Instant::now()
        + if action == "create_workspace" {
            Duration::from_secs(180)
        } else {
            MCP_UI_WAIT
        };
    loop {
        if Instant::now() >= deadline {
            return Err("Alera UI did not confirm the command in time".to_string());
        }
        tokio::time::sleep(Duration::from_millis(75)).await;
        let status = client
            .request_value(
                "uiControl.status",
                &identity.payload(json!({"requestId": request_id})),
            )
            .await
            .map_err(host_error)?;
        match status["status"].as_str() {
            Some("accepted") => continue,
            Some("applied") if status["applied"] == true => {
                let expected_workspace = if matches!(
                    action,
                    "open_file"
                        | "reveal_file"
                        | "focus_workspace"
                        | "select_tab"
                        | "read_editor_tab"
                        | "search_editor_tab"
                ) {
                    args.get("workspaceId")
                        .and_then(Value::as_str)
                        .unwrap_or(&workspace)
                } else {
                    &workspace
                };
                if action == "create_workspace" {
                    if status["workspaceId"].as_str().is_none_or(str::is_empty)
                        || status["workspaceId"] == workspace
                    {
                        return Err("Host did not confirm a new Workspace".into());
                    }
                } else if status["workspaceId"].as_str() != Some(expected_workspace) {
                    return Err("Alera Host acknowledged a different destination Workspace".into());
                }
                if action == "list_native_editor_tabs" {
                    if !alera_core::mcp_editor::validate_native_editor_catalog(
                        &status["editorResult"],
                    ) || status["windowId"] != args["windowId"]
                    {
                        return Err(
                            "Host did not return the requested native Editor catalog".into()
                        );
                    }
                    return Ok(
                        json!({"kind":"nativeEditorCatalog","windowId":status["windowId"],"result":status["editorResult"]}),
                    );
                }
                if action == "select_tab"
                    && (status["tabId"] != args["tabId"]
                        || request
                            .get("windowId")
                            .is_some_and(|window| status["windowId"] != *window))
                {
                    return Err("Host acknowledged another Tab or window".into());
                }
                if matches!(action, "read_editor_tab" | "search_editor_tab") {
                    if status["tabId"] != args["tabId"]
                        || !status["editorResult"].is_object()
                        || args
                            .get("windowId")
                            .is_some_and(|id| status["windowId"] != *id)
                    {
                        return Err("Host did not return the requested Editor inspection".into());
                    }
                    return Ok(
                        json!({"kind":"editorInspection","windowId":status["windowId"],
                        "tabId":status["tabId"],"result":status["editorResult"]}),
                    );
                }
                if matches!(action, "get_setting" | "update_setting") {
                    let path = required_str(args, "path")?;
                    if status["settingPath"] != path || status["settingValue"].is_null() {
                        return Err("Alera Host did not acknowledge the requested setting".into());
                    }
                    if action == "update_setting"
                        && !mcp_setting_values_equal(&status["settingValue"], &args["value"])
                    {
                        return Err(
                            "Alera setting readback differs from the requested value".into()
                        );
                    }
                    return Ok(json!({
                        "kind":"setting","path":path,
                        "value":status["settingValue"],
                        "status":"applied",
                    }));
                }
                return Ok(json!({
                    "kind": "uiOperation", "action": action, "workspaceId": status["workspaceId"],
                    "requestId": request_id, "status": "applied",
                    "windowId": status["windowId"], "tabId": status["tabId"]
                }));
            }
            Some("failed") => {
                let code = status["errorCode"]
                    .as_str()
                    .unwrap_or("ui_operation_failed");
                return Err(format!("Alera UI operation failed: {code}"));
            }
            _ => return Err("Invalid Alera UI operation status".to_string()),
        }
    }
}

/// Flutter stores numeric terminal settings as double, whereas a caller can
/// send integral JSON (16). The two finite numeric values are equivalent;
/// booleans and all other types still compare exactly.
fn mcp_setting_values_equal(actual: &Value, expected: &Value) -> bool {
    actual == expected
        || actual
            .as_f64()
            .zip(expected.as_f64())
            .is_some_and(|(a, b)| a.is_finite() && b.is_finite() && a == b)
}

/// Validates a Host-minted per-PTY proof before any Agent write or UI action.
/// Caller-provided environment IDs alone never authorize these operations.
async fn agent_identity(
    client: &mut RuntimeHostRpcClient,
) -> Result<(String, String, String), String> {
    let session = std::env::var("ALERA_TERMINAL_HANDLE")
        .ok()
        .filter(|value| !value.is_empty())
        .ok_or("Alera MCP requires a Host-managed Agent Terminal")?;
    let workspace = std::env::var("ALERA_WORKSPACE_ID")
        .ok()
        .filter(|value| !value.is_empty())
        .ok_or("Alera MCP requires a Host-managed Agent workspace")?;
    let capability = std::env::var("ALERA_MCP_UI_TOKEN")
        .ok()
        .filter(|value| value.len() == 64)
        .ok_or("Alera MCP Agent capability is unavailable")?;
    let proof = client
        .request_value(
            "agentControl.scope",
            &json!({
                "sessionId": session, "workspaceId": workspace, "capability": capability,
                "mcpDiscovery": true
            }),
        )
        .await
        .map_err(host_error)?;
    if proof["authorized"] != true
        || proof["sessionId"] != session
        || proof["workspaceId"] != workspace
    {
        return Err("Alera Host rejected the Agent identity or workspace".into());
    }
    Ok((session, workspace, capability))
}

fn check_keys(tool: &str, args: &Value) -> Result<(), String> {
    let allowed: &[&str] = match tool {
        "alera.list_projects" => &["query", "limit"],
        "alera.list_workspaces" => &["projectId", "includeArchived", "limit"],
        "alera.get_context" => &[],
        "alera.create_workspace" => &[
            "projectId",
            "sourceBranch",
            "newBranchName",
            "reuseExistingBranch",
            "name",
            "parentWorkspaceId",
            "skipSetup",
            "windowId",
        ],
        "alera.list_tabs" => &["workspaceId", "projectId", "limit", "afterTabId"],
        "alera.read_tab" => &[
            "tabId",
            "source",
            "cursor",
            "maxBytes",
            "before",
            "maxMessages",
            "offset",
            "maxChars",
            "windowId",
        ],
        "alera.search_tabs" => &[
            "query",
            "workspaceId",
            "projectId",
            "limit",
            "source",
            "afterTabId",
            "resumeSource",
            "beforeCursor",
            "pdfCursor",
            "gitCursor",
            "gitDiffCursor",
            "windowId",
        ],
        "alera.search_files" => &["query", "includeHidden", "limit"],
        "alera.open_file" => &[
            "relativePath",
            "workspaceId",
            "projectId",
            "openMode",
            "line",
            "column",
            "editor",
            "windowId",
        ],
        "alera.reveal_file" => &["relativePath", "workspaceId", "projectId", "windowId"],
        "alera.focus_workspace" => &["workspaceId", "projectId", "windowId"],
        "alera.select_tab" => &["workspaceId", "projectId", "tabId", "windowId"],
        "alera.open_git_graph" => &[
            "windowId",
            "gitDiffRoot",
            "filePath",
            "allBranches",
            "favoritesOnly",
            "selectedRef",
        ],
        "alera.compare_branches" => &["windowId", "gitDiffRoot", "baseRef", "headRef"],
        "alera.focus_agent" => &["handle", "windowId"],
        "alera.list_settings" => &["query", "limit"],
        "alera.get_setting" => &["path", "windowId"],
        "alera.update_setting" => &["path", "value", "expectedValue", "windowId"],
        "alera.open_settings" => &["sectionId", "windowId"],
        "alera.search_agents" => &["query", "limit"],
        "alera.get_agent_activity" => &["handle"],
        "alera.read_agent_output" => &["handle", "cursor", "maxBytes"],
        "alera.send_agent_message" => &["toHandle", "subject", "body", "clientMutationId"],
        "alera.get_agent_message_status" => &["messageId"],
        _ => return Err("Unknown tool".to_string()),
    };
    let args = args.as_object().ok_or("Tool arguments must be an object")?;
    if let Some(key) = args.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(format!("Unsupported argument: {key}"));
    }
    Ok(())
}

fn limit(args: &Value) -> Result<usize, String> {
    let limit = args
        .get("limit")
        .map(|value| {
            value
                .as_u64()
                .ok_or("limit must be a positive integer".to_string())
        })
        .transpose()?
        .unwrap_or(50);
    if limit == 0 || limit > MAX_RESULT_COUNT as u64 {
        return Err("limit must be between 1 and 100".to_string());
    }
    Ok(limit as usize)
}

fn optional_str(args: &Value, key: &str) -> Result<Option<String>, String> {
    args.get(key)
        .map(|value| {
            let value = value
                .as_str()
                .ok_or_else(|| format!("{key} must be a string"))?;
            if value.len() > 512 {
                return Err(format!("{key} is too long"));
            }
            Ok(value.trim().to_owned())
        })
        .transpose()
}

fn required_str(args: &Value, key: &str) -> Result<String, String> {
    optional_str(args, key)?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{key} is required"))
}

fn require_navigation_project(
    caller: &str,
    target: &str,
    project_id: Option<&str>,
) -> Result<(), String> {
    if target != caller && !project_id.is_some_and(|value| !value.is_empty()) {
        return Err("Cross-workspace navigation requires projectId".to_owned());
    }
    Ok(())
}

/// Cross-project navigation is an explicit choice, not a side effect of
/// discovering another workspace ID. This read-only path never changes the
/// caller's live PTY identity or grants agent-control authority.
async fn resolve_navigation_workspace(
    client: &mut RuntimeHostRpcClient,
    caller: &str,
    requested: Option<String>,
    project_id: Option<String>,
) -> Result<String, String> {
    let target = requested.unwrap_or_else(|| caller.to_owned());
    require_navigation_project(caller, &target, project_id.as_deref())?;
    if target == caller && project_id.is_none() {
        return Ok(target);
    }
    let project_id = project_id
        .filter(|value| !value.is_empty())
        .ok_or("Cross-workspace navigation requires projectId")?;
    let workspaces = host_array(client, "workspace.listAll", &json!({})).await?;
    let valid = workspaces.iter().any(|workspace| {
        workspace["id"] == target
            && workspace["projectId"] == project_id
            && workspace["status"] == "active"
            && workspace["archivedAt"].is_null()
    });
    if !valid {
        return Err("Target workspace is missing, archived or belongs to another project".into());
    }
    Ok(target)
}

async fn caller_workspace(client: &mut ScopedMcpClient<'_>) -> Result<String, String> {
    if client.management.is_some() {
        return Ok(scoped_identity(client, None).await?.require_workspace()?.to_owned());
    }
    let handle = std::env::var("ALERA_TERMINAL_HANDLE")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or("ALERA_TERMINAL_HANDLE is missing; a live Alera terminal is required")?;
    let workspace = std::env::var("ALERA_WORKSPACE_ID")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or("ALERA_WORKSPACE_ID is missing; a live Alera terminal is required")?;
    // A claimed environment variable alone is not sufficient even for
    // read-only Terminal observations: cross-check against the live Host.
    let session = client
        .request_value("orchestration.terminalShow", &json!({"handle": handle}))
        .await
        .map_err(|_| "Alera cannot validate the caller's live terminal handle".to_string())?;
    if session["workspaceId"].as_str() != Some(workspace.as_str()) || session["running"] != true {
        return Err(
            "Alera MCP session is stale or its workspace does not match the Host".to_string(),
        );
    }
    Ok(workspace)
}

// Global read-only Tab discovery is separate from Agent-control scope. Only
// return live, registered, nonarchived workspace tabs, not arbitrary payloads.
fn active_tab_workspace(workspace: &Value) -> bool {
    workspace["status"] == "active"
        && workspace["archivedAt"].is_null()
        && workspace["id"].is_string()
        && workspace["projectId"].is_string()
}

fn global_tab_metadata(tab: &Value, workspace: &Value) -> Value {
    let mut item = tab_fields(tab);
    item["tabId"] = tab["id"].clone();
    item["projectId"] = workspace["projectId"].clone();
    item["workspaceName"] = workspace["name"].clone();
    item
}

async fn native_editor_window_inventory(
    client: &mut ScopedMcpClient<'_>,
    window: &str,
    workspaces: &[Value],
) -> Result<Vec<(Value, Value)>, String> {
    use alera_core::mcp_editor::{
        native_content_id, validate_native_editor_catalog, NativeContentKind,
    };
    let result = execute_ui_tool(
        client,
        "alera.__list_native_editor_tabs",
        &json!({"windowId":window}),
    )
    .await?;
    let catalog = &result["result"];
    if result["windowId"] != window || !validate_native_editor_catalog(catalog) {
        return Err("Invalid native Editor catalog".into());
    }
    let workspace = workspaces
        .iter()
        .find(|w| active_tab_workspace(w) && w["id"] == catalog["workspaceId"])
        .ok_or("Native Editor Workspace is not active")?;
    let mut items = Vec::new();
    for item in catalog["items"]
        .as_array()
        .ok_or("Invalid native Editor catalog items")?
    {
        let kind = NativeContentKind::from_catalog(item).ok_or("Invalid native content kind")?;
        let id = native_content_id(
            window,
            kind,
            item["instance"]
                .as_u64()
                .ok_or("Invalid native Editor instance")?,
        )
        .ok_or("Invalid native Editor Tab identity")?;
        let tab = json!({"id":id,"workspaceId":workspace["id"],"kind":kind.tab_kind(),"title":item["title"]});
        let mut meta = global_tab_metadata(&tab, workspace);
        meta["windowId"] = json!(window);
        meta["nativeContent"] = json!(true);
        if kind == NativeContentKind::Editor {
            meta["nativeEditor"] = json!(true);
        } else {
            if kind != NativeContentKind::GitHistory {
                meta["diffKind"] = json!(kind.catalog_kind());
            }
            meta["coverage"] = json!(kind.snapshot_coverage());
        }
        meta["dirty"] = item["dirty"].clone();
        items.push((meta, tab));
    }
    Ok(items)
}

async fn registered_mcp_windows(client: &mut ScopedMcpClient<'_>) -> Result<Vec<String>, String> {
    let identity = scoped_identity(client, None).await?;
    let result = client
        .request_value(
            "uiControl.windows",
            &identity.payload(json!({})),
        )
        .await
        .map_err(host_error)?;
    let mut windows: Vec<String> = result["windows"]
        .as_array()
        .ok_or("Invalid Workbench window inventory")?
        .iter()
        .filter_map(|v| {
            v.as_str()
                .filter(|s| !s.is_empty() && s.len() <= 128)
                .map(str::to_owned)
        })
        .collect();
    windows.sort();
    windows.dedup();
    Ok(windows)
}

async fn global_tab_inventory(
    client: &mut ScopedMcpClient<'_>,
    args: &Value,
) -> Result<(Vec<(Value, Value)>, usize, bool), String> {
    let project = optional_str(args, "projectId")?;
    let requested_workspace = optional_str(args, "workspaceId")?;
    let workspaces = host_array(client, "workspace.listAll", &json!({})).await?;
    let mut inventory = Vec::new();
    let mut found_workspace = false;
    for workspace in workspaces
        .iter()
        .filter(|workspace| active_tab_workspace(workspace))
    {
        let id = workspace["id"].as_str().unwrap_or_default();
        if project
            .as_deref()
            .is_some_and(|p| workspace["projectId"] != p)
            || requested_workspace.as_deref().is_some_and(|w| w != id)
        {
            continue;
        }
        found_workspace = true;
        let tabs = host_array(client, "tab.list", &json!({"workspaceId": id})).await?;
        for tab in tabs.into_iter().filter(|tab| {
            tab["workspaceId"] == id && tab["id"].as_str().is_some_and(|s| !s.is_empty())
        }) {
            inventory.push((global_tab_metadata(&tab, workspace), tab));
        }
    }
    if requested_workspace.is_some() && !found_workspace {
        return Err("Target workspace is missing, archived or belongs to another project".into());
    }
    let mut unavailable_native_windows = 0;
    let mut native_discovery_available = true;
    if !matches!(args["source"].as_str(), Some("terminal" | "agentHistory")) {
        match registered_mcp_windows(client).await {
            Ok(windows) => {
                for window in windows.into_iter().filter(|window| {
                    window.starts_with("native-")
                        && args["windowId"].as_str().is_none_or(|id| id == window)
                }) {
                    match native_editor_window_inventory(client, &window, &workspaces).await {
                        Ok(items) => inventory.extend(items.into_iter().filter(|(meta, _)| {
                            project.as_deref().is_none_or(|p| meta["projectId"] == p)
                                && requested_workspace
                                    .as_deref()
                                    .is_none_or(|w| meta["workspaceId"] == w)
                        })),
                        Err(_) => unavailable_native_windows += 1,
                    }
                }
            }
            Err(_) => native_discovery_available = false,
        }
    }
    inventory.sort_by(|a, b| a.0["tabId"].as_str().cmp(&b.0["tabId"].as_str()));
    inventory.dedup_by(|a, b| a.0["tabId"] == b.0["tabId"]);
    Ok((
        inventory,
        unavailable_native_windows,
        native_discovery_available,
    ))
}

fn tab_read_page_args(args: &Value) -> Result<(Option<u64>, u64), String> {
    let cursor = args
        .get("cursor")
        .map(|value| {
            value
                .as_u64()
                .ok_or_else(|| "cursor must be a non-negative integer".to_string())
        })
        .transpose()?;
    let bytes = args
        .get("maxBytes")
        .map(|value| {
            value
                .as_u64()
                .ok_or_else(|| "maxBytes must be a positive integer".to_string())
        })
        .transpose()?
        .unwrap_or(4096);
    if !(1..=MAX_TERMINAL_OUTPUT_BYTES).contains(&bytes) {
        return Err("maxBytes must be between 1 and 8192".into());
    }
    Ok((cursor, bytes))
}

async fn read_global_terminal_tab(
    client: &mut RuntimeHostRpcClient,
    tab: &Value,
    cursor: Option<u64>,
    max_bytes: u64,
) -> Result<Value, String> {
    if tab["kind"] != "terminal" {
        return Err("This Tab content source is not supported yet".into());
    }
    let handle = tab["payload"]["terminalSessionId"]
        .as_str()
        .filter(|handle| !handle.is_empty())
        .ok_or("Tab has no retained Terminal session")?;
    // Resolve the handle from Host-owned tab metadata and independently
    // verify session ownership. Never accept a caller-supplied PTY handle.
    let session = client
        .request_value("orchestration.terminalShow", &json!({"handle":handle}))
        .await
        .map_err(host_error)?;
    if session["handle"] != handle
        || session["tabId"] != tab["id"]
        || session["workspaceId"] != tab["workspaceId"]
    {
        return Err("Tab Terminal session no longer matches its owner".into());
    }
    let result = client
        .request_value(
            "terminal.read",
            &json!({
                "sessionId":handle,"cursor":cursor,"maxBytes":max_bytes
            }),
        )
        .await
        .map_err(host_error)?;
    if result["handle"] != handle || !result["text"].is_string() {
        return Err("Invalid Terminal output response".into());
    }
    Ok(selected(
        &result,
        &[
            "text",
            "running",
            "baseCursor",
            "cursor",
            "nextCursor",
            "truncated",
        ],
    ))
}

// Map lowercase characters back to the original text so Unicode case folds
// and multibyte characters cannot produce an invalid substring boundary.
fn tab_match_snippet(text: &str, query: &str) -> Option<String> {
    let folded_query = query.to_lowercase();
    if folded_query.is_empty() {
        return None;
    }
    let mut folded = String::new();
    let mut positions = Vec::new();
    for (index, ch) in text.char_indices() {
        for lower in ch.to_lowercase() {
            let start = folded.len();
            folded.push(lower);
            positions.resize(positions.len() + folded.len() - start, index);
        }
    }
    let hit = folded.find(&folded_query)?;
    let start = positions[hit];
    let end = positions[hit + folded_query.len() - 1];
    let prefix: String = text[..start]
        .chars()
        .rev()
        .take(80)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let matched_end = end + text[end..].chars().next()?.len_utf8();
    let suffix: String = text[matched_end..].chars().take(80).collect();
    Some(format!("{prefix}{}{suffix}", &text[start..matched_end]))
}

const MAX_TAB_HISTORY_MESSAGES: u64 = 20;
const MAX_TAB_HISTORY_PAGES_PER_SEARCH: usize = 2;

fn tab_has_agent_history(tab: &Value) -> bool {
    tab["kind"] == "terminal"
        && tab["payload"]["automationOwned"] != true
        && ["agentTitleConversationId", "terminalSessionId"]
            .iter()
            .all(|key| {
                tab["payload"][*key]
                    .as_str()
                    .is_some_and(|id| !id.is_empty())
            })
}

fn tab_history_page_args(args: &Value) -> Result<(Option<u64>, u64), String> {
    let before = positive_tab_cursor(args, "before")?;
    let count = args
        .get("maxMessages")
        .map(|v| {
            v.as_u64()
                .filter(|n| (1..=MAX_TAB_HISTORY_MESSAGES).contains(n))
                .ok_or_else(|| "maxMessages must be between 1 and 20".to_owned())
        })
        .transpose()?
        .unwrap_or(10);
    Ok((before, count))
}

fn positive_tab_cursor(args: &Value, key: &str) -> Result<Option<u64>, String> {
    args.get(key)
        .map(|v| {
            v.as_u64()
                .filter(|n| *n > 0)
                .ok_or_else(|| format!("{key} must be a positive integer"))
        })
        .transpose()
}

async fn read_global_agent_history_tab(
    client: &mut RuntimeHostRpcClient,
    tab: &Value,
    before: Option<u64>,
    max_messages: u64,
) -> Result<Value, String> {
    if !tab_has_agent_history(tab) {
        return Err("Tab has no available Agent conversation identity".into());
    }
    // The existing Host reader independently verifies provider-native UUID,
    // account, workspace and current conversation owner. Never accept file
    // paths, account names or provider identities from an MCP caller.
    let page = client
        .request_value_with_deadline(
            "agentHistory.messages",
            &json!({
                "workspaceId":tab["workspaceId"],"tabId":tab["id"],
                "sessionId":tab["payload"]["terminalSessionId"],
                "conversationId":tab["payload"]["agentTitleConversationId"],
                "before":before,"maxMessages":max_messages,"consentToReadMessages":true
            }),
            30_000,
        )
        .await
        .map_err(host_error)?;
    checked_tab_history_page(&page, before, max_messages)
}

/// Native transcript cache is only a positive accelerator. The verified
/// provider's authoritative pager still handles all misses and continuations.
async fn search_indexed_agent_history_tab(
    client: &mut RuntimeHostRpcClient,
    tab: &Value,
    query: &str,
    identity: &McpIdentity,
) -> Option<(Option<Value>, u64, u64, u64)> {
    let result = client
        .request_value_with_deadline(
            "agentControl.searchTabAgentHistory",
            &identity.payload(json!({
                "tabId":tab["id"],"targetWorkspaceId":tab["workspaceId"],
                "targetSessionId":tab["payload"]["terminalSessionId"],
                "conversationId":tab["payload"]["agentTitleConversationId"],"query":query
            })),
            30_000,
        )
        .await
        .ok()?;
    if result["available"] != true
        || result["tabId"] != tab["id"]
        || result["workspaceId"] != tab["workspaceId"]
    {
        return None;
    }
    let indexed = result["indexedMessages"].as_u64().filter(|n| *n <= 64)?;
    let read_bytes = result["readBytes"].as_u64().filter(|n| *n <= 256 * 1024)?;
    let verified_bytes = result["verifiedBytes"]
        .as_u64()
        .filter(|n| *n <= 128 * 1024)?;
    if result["hit"].is_null() {
        return Some((None, indexed, read_bytes, verified_bytes));
    }
    let message = &result["hit"]["message"];
    let before = result["hit"]["before"].as_u64().filter(|n| *n > 0)?;
    if verified_bytes == 0 || !matches!(message["role"].as_str(), Some("user" | "assistant")) {
        return None;
    }
    let text = message["text"].as_str()?;
    if text.chars().count() > 8000 {
        return None;
    }
    let snippet = tab_match_snippet(text, query)?;
    let timestamp = message["timestamp"].as_str().filter(|s| s.len() <= 64);
    Some((
        Some(
            json!({"source":"agentHistory","snippet":snippet,"role":message["role"],
        "timestamp":timestamp,"before":before}),
        ),
        indexed,
        read_bytes,
        verified_bytes,
    ))
}

fn checked_tab_history_page(
    page: &Value,
    before: Option<u64>,
    max_messages: u64,
) -> Result<Value, String> {
    let messages = page["messages"]
        .as_array()
        .ok_or("Invalid Agent conversation page")?;
    let has_more = page["hasMore"]
        .as_bool()
        .ok_or("Invalid Agent conversation cursor")?;
    let next = page["nextBefore"].as_u64();
    if messages.len() > max_messages as usize
        || has_more != next.is_some()
        || next.is_some_and(|n| n == 0 || before.is_some_and(|b| n >= b))
    {
        return Err("Agent conversation pagination did not progress".into());
    }
    let mut visible = Vec::with_capacity(messages.len());
    for message in messages {
        if !matches!(message["role"].as_str(), Some("user" | "assistant")) {
            continue;
        }
        let Some(text) = message["text"].as_str() else {
            continue;
        };
        let mut entry =
            json!({"role":message["role"], "text":text.chars().take(8000).collect::<String>()});
        if let Some(timestamp) = message["timestamp"].as_str().filter(|s| s.len() <= 64) {
            entry["timestamp"] = json!(timestamp);
        }
        visible.push(entry);
    }
    Ok(json!({"messages":visible, "hasMore":has_more,"nextBefore":next,"readOnly":true}))
}

fn global_tab_history_hit(page: &Value, query: &str) -> Option<Value> {
    page["messages"]
        .as_array()?
        .iter()
        .rev()
        .find_map(|message| {
            let snippet = tab_match_snippet(message["text"].as_str()?, query)?;
            Some(
                json!({"source":"agentHistory","snippet":snippet,"role":message["role"],
            "timestamp":message["timestamp"]}),
            )
        })
}

const MAX_EDITOR_INSPECTIONS_PER_SEARCH: usize = 4;

fn editor_page_args(args: &Value) -> Result<(u64, u64), String> {
    let offset = match args.get("offset") {
        None => 0,
        Some(value) => value
            .as_u64()
            .filter(|n| *n <= 16_777_216)
            .ok_or("Invalid Editor offset")?,
    };
    let max_chars = match args.get("maxChars") {
        None => 1024,
        Some(value) => value
            .as_u64()
            .filter(|n| (1..=1024).contains(n))
            .ok_or("maxChars must be between 1 and 1024")?,
    };
    Ok((offset, max_chars))
}

async fn inspect_global_editor_tab(
    client: &mut ScopedMcpClient<'_>,
    meta: &Value,
    action: &str,
    arguments: &Value,
    window: Option<&str>,
) -> Result<Value, String> {
    if !matches!(
        meta["kind"].as_str(),
        Some("editor" | "gitDiff" | "markdownViewer" | "pdf" | "gitHistory")
    ) {
        return Err("Tab has no readable text snapshot".into());
    }
    let windows = if let Some(owner) = meta["windowId"]
        .as_str()
        .filter(|_| meta["nativeContent"] == true || meta["nativeEditor"] == true)
    {
        if window.is_some_and(|requested| requested != owner) {
            return Err("Native Editor belongs to another window".into());
        }
        vec![owner.to_owned()]
    } else if let Some(window) = window {
        if window.starts_with("native-") {
            return Err("Classic Editor Tab requires a Classic window".into());
        }
        vec![window.to_owned()]
    } else {
        let mut windows = registered_mcp_windows(client).await?;
        windows.retain(|id| !id.starts_with("native-"));
        windows
    };
    let mut no_match = None;
    let classic_editor = meta["kind"] == "editor" && meta["nativeContent"] != true && meta["nativeEditor"] != true;
    let mut editor_snapshot: Option<Value> = None;
    let mut clean_conflict = false;
    let markdown = meta["kind"] == "markdownViewer";
    let pdf = meta["kind"] == "pdf";
    let git = matches!(meta["kind"].as_str(), Some("gitHistory" | "gitDiff"));
    let mut unmounted_windows = Vec::new();
    // Never infer that all owners are absent from an incomplete window scan.
    let mut fallback_safe = (markdown || pdf || git || classic_editor) && windows.len() <= 8;
    for window_id in windows.into_iter().take(8) {
        let mut request = arguments.clone();
        request["tabId"] = meta["tabId"].clone();
        request["workspaceId"] = meta["workspaceId"].clone();
        request["projectId"] = meta["projectId"].clone();
        request["windowId"] = json!(window_id);
        match execute_ui_tool(client, action, &request).await {
            Ok(mut result) if classic_editor => {
                let dirty = result["result"]["dirty"].as_bool().ok_or("Invalid Editor snapshot")?;
                if let Some(previous) = editor_snapshot.as_ref() {
                    let previous_dirty = previous["result"]["dirty"] == true;
                    if previous_dirty && dirty { return Err("Multiple windows own unsaved Editor buffers; specify windowId".into()); }
                    if previous_dirty { continue; }
                    if !dirty && previous["result"] != result["result"] { clean_conflict = true; continue; }
                }
                result["coverage"] = json!("liveOrRetainedEditorBuffer");
                editor_snapshot = Some(result);
            }
            Ok(_) if arguments.get("gitCursor").is_some() || arguments.get("gitDiffCursor").is_some() => {
                fallback_safe = false;
                continue;
            }
            Ok(result) if arguments.get("pdfCursor").is_some() => {
                // A legacy prefix-only result is not a full-document miss.
                let valid = arguments["pdfCursor"].as_str()
                    .and_then(alera_core::mcp_editor::PdfSearchCursor::parse)
                    .is_some_and(|cursor| cursor.validate_result(&result["result"]));
                if !valid { continue; }
                // Bind continuation to the responding document rather than
                // silently replacing its progress with another window.
                return Ok(result);
            }
            Ok(result)
                if action == "alera.__search_editor_tab" && result["result"]["found"] == false =>
            {
                no_match = Some(result);
            }
            Ok(result) => return Ok(result),
            Err(error) => {
                if (markdown || pdf || git || classic_editor) && error == "Alera UI operation failed: preview_unmounted" {
                    unmounted_windows.push(request["windowId"].clone());
                } else if !matches!(error.as_str(), "Alera UI operation failed: workspace_missing" | "Alera UI operation failed: tab_missing") {
                    fallback_safe = false;
                }
                continue;
            }
        }
    }
    if classic_editor {
        if !fallback_safe { return Err("Editor ownership could not be verified in every requested window; specify windowId or retry".into()); }
        if let Some(result) = editor_snapshot {
            if clean_conflict && result["result"]["dirty"] != true { return Err("Editor snapshots disagree between windows; specify windowId".into()); }
            return Ok(result);
        }
    }
    if no_match.is_none() && fallback_safe && !unmounted_windows.is_empty() {
        let mut selected: Option<Value> = None;
        for window_id in unmounted_windows {
            let mut request = arguments.clone();
            request["tabId"] = meta["tabId"].clone();
            request["workspaceId"] = meta["workspaceId"].clone();
            request["projectId"] = meta["projectId"].clone();
            request["windowId"] = window_id;
            request["previewFallback"] = json!(true);
            if classic_editor {
                let mut result = execute_ui_tool(client, action, &request).await?;
                let dirty = result["result"]["dirty"].as_bool().ok_or("Invalid Editor source snapshot")?;
                result["coverage"] = json!(if dirty { "recoveredUntitledDraft" } else { "unmountedEditorSource" });
                if selected.as_ref().is_some_and(|previous| previous["result"] != result["result"]) {
                    return Err("Editor source changed between window inspections; retry or specify windowId".into());
                }
                selected = Some(result);
                continue;
            }
            if git {
                if meta["kind"] == "gitHistory" && action == "alera.__search_editor_tab" && request.get("gitCursor").is_none() {
                    request["gitCursor"] = json!("start");
                }
                if meta["kind"] == "gitDiff" && action == "alera.__search_editor_tab" && request.get("gitDiffCursor").is_none() {
                    request["gitDiffCursor"] = json!("start");
                }
                let Ok(mut result) = execute_ui_tool(client, action, &request).await else { continue; };
                if result["result"]["dirty"] != false { continue; }
                if let Some(cursor) = request.get("gitCursor") {
                    if !cursor.as_str().and_then(alera_core::mcp_editor::GitHistorySearchCursor::parse)
                        .is_some_and(|cursor| cursor.validate_result(&result["result"])) { continue; }
                }
                if let Some(cursor) = request.get("gitDiffCursor") {
                    if !cursor.as_str().and_then(alera_core::mcp_editor::GitDiffSearchCursor::parse)
                        .is_some_and(|cursor| cursor.validate_result(&result["result"])) { continue; }
                }
                result["coverage"] = json!(if meta["kind"] == "gitHistory" { "queriedGitHistoryRows" } else { "queriedGitDiffSnapshot" });
                return Ok(result);
            }
            if pdf {
                // PDF fallback is immutable file text, not a window's unsaved
                // editor. On continuation, only its exact revision can match.
                let Ok(mut result) = execute_ui_tool(client, action, &request).await else { continue; };
                if result["result"]["dirty"] != false { continue; }
                if let Some(cursor) = arguments.get("pdfCursor") {
                    let valid = cursor.as_str().and_then(alera_core::mcp_editor::PdfSearchCursor::parse)
                        .is_some_and(|cursor| cursor.validate_result(&result["result"]));
                    if !valid { continue; }
                }
                result["coverage"] = json!(if action == "alera.__search_editor_tab" {
                    "unmountedPdfPageText"
                } else { "boundedUnmountedPdfText" });
                return Ok(result);
            }
            let mut result = execute_ui_tool(client, action, &request).await?;
            let dirty = result["result"]["dirty"].as_bool().ok_or("Invalid Markdown snapshot")?;
            result["coverage"] = json!(if dirty { "unmountedMarkdownDirtyBuffer" } else { "unmountedMarkdownFile" });
            if let Some(previous) = selected.as_ref() {
                let previous_dirty = previous["result"]["dirty"] == true;
                if dirty && previous_dirty {
                    return Err("Multiple windows own unsaved Markdown buffers; specify windowId".into());
                }
                if !dirty && previous_dirty { continue; }
                if !dirty && !previous_dirty && previous["result"] != result["result"] {
                    return Err("Markdown file changed between window inspections; retry".into());
                }
            }
            selected = Some(result);
        }
        if let Some(result) = selected { return Ok(result); }
    }
    no_match
        .ok_or_else(|| "No registered Workbench window has the requested live Editor buffer".into())
}

/// Older Hosts and unavailable/incomplete caches preserve the original pager.
enum IndexedTerminalSearch {
    Hit {
        snippet: String,
        start: u64,
        end: u64,
        indexed_pages: u64,
    },
    Miss {
        complete: bool,
        indexed_pages: u64,
    },
}

async fn search_indexed_terminal_tab(
    client: &mut RuntimeHostRpcClient,
    tab: &Value,
    query: &str,
    identity: &McpIdentity,
) -> Option<IndexedTerminalSearch> {
    let result = client
        .request_value(
            "agentControl.searchTabTerminal",
            &identity.payload(json!({
                "tabId":tab["id"],"targetWorkspaceId":tab["workspaceId"],"query":query
            })),
        )
        .await
        .ok()?;
    if result["available"] != true
        || result["tabId"] != tab["id"]
        || result["workspaceId"] != tab["workspaceId"]
    {
        return None;
    }
    let indexed_pages = result["indexedPages"].as_u64().filter(|n| *n <= 4)?;
    let base = result["baseCursor"].as_u64()?;
    let end = result["endCursor"].as_u64()?;
    if base > end {
        return None;
    }
    let complete = result["complete"].as_bool()?;
    if result["hit"].is_null() {
        return Some(IndexedTerminalSearch::Miss {
            complete,
            indexed_pages,
        });
    }
    let hit = &result["hit"];
    let start = hit["cursor"].as_u64()?;
    let next = hit["nextCursor"].as_u64()?;
    let text = hit["text"].as_str()?;
    if start < base || next > end || start >= next || text.len() > 64 * 1024 {
        return None;
    }
    let snippet = tab_match_snippet(text, query)?;
    Some(IndexedTerminalSearch::Hit {
        snippet,
        start,
        end: next,
        indexed_pages,
    })
}

async fn global_tab_tool(
    client: &mut ScopedMcpClient<'_>,
    name: &str,
    args: &Value,
    identity: &McpIdentity,
) -> Result<Value, String> {
    if name == "alera.read_tab" {
        let id = required_str(args, "tabId")?;
        let requested_source = optional_str(args, "source")?;
        let workspaces = host_array(client, "workspace.listAll", &json!({})).await?;
        let (meta, tab) = if alera_core::mcp_editor::is_native_content_id(&id) {
            let (window, _, _) = alera_core::mcp_editor::parse_native_content_id(&id)
                .ok_or("Invalid native Editor Tab identity")?;
            if args["windowId"]
                .as_str()
                .is_some_and(|requested| requested != window)
            {
                return Err("Native Editor Tab belongs to another window".into());
            }
            native_editor_window_inventory(client, window, &workspaces)
                .await?
                .into_iter()
                .find(|(meta, _)| meta["tabId"] == id)
                .ok_or("Native Editor Tab is no longer open")?
        } else {
            let tab = client
                .request_value("tab.find", &json!({"id":id}))
                .await
                .map_err(host_error)?;
            if tab["id"] != id {
                return Err("Open Tab not found".into());
            }
            let workspace = workspaces
                .iter()
                .find(|w| active_tab_workspace(w) && w["id"] == tab["workspaceId"])
                .ok_or("Tab workspace is not active")?;
            (global_tab_metadata(&tab, workspace), tab)
        };
        let source = requested_source.unwrap_or_else(|| match tab["kind"].as_str() {
            Some("editor") => "editor".into(),
            Some("gitDiff") => "gitDiff".into(),
            Some("markdownViewer") => "markdown".into(),
            Some("pdf") => "pdf".into(),
            Some("gitHistory") => "gitHistory".into(),
            _ => "terminal".into(),
        });
        if !matches!(
            source.as_str(),
            "terminal" | "agentHistory" | "editor" | "gitDiff" | "markdown" | "pdf" | "gitHistory"
        ) {
            return Err(
                "source must be terminal, agentHistory, editor, gitDiff, markdown, pdf or gitHistory".into(),
            );
        }
        if matches!(
            source.as_str(),
            "editor" | "gitDiff" | "markdown" | "pdf" | "gitHistory"
        ) {
            let expected_kind = if source == "markdown" {
                "markdownViewer"
            } else {
                source.as_str()
            };
            if tab["kind"] != expected_kind {
                return Err("Requested content source does not match Tab kind".into());
            }
            if ["cursor", "maxBytes", "before", "maxMessages"]
                .iter()
                .any(|key| args.get(*key).is_some())
            {
                return Err("Editor uses offset and maxChars".into());
            }
            let (offset, max_chars) = editor_page_args(args)?;
            let window = optional_str(args, "windowId")?;
            let result = inspect_global_editor_tab(
                client,
                &meta,
                "alera.__read_editor_tab",
                &json!({"offset":offset,"maxChars":max_chars}),
                window.as_deref(),
            )
            .await?;
            let mut reply = json!({"kind":"tabContent","tab":meta,"source":source,
                "windowId":result["windowId"],"page":result["result"]});
            if source == "editor" {
                reply["coverage"] = result.get("coverage").cloned().unwrap_or_else(||json!("liveEditorBuffer"));
            }
            if source == "gitDiff" {
                reply["coverage"] = result.get("coverage").cloned().unwrap_or_else(|| reply["tab"]["coverage"]
                    .as_str()
                    .map(Value::from)
                    .unwrap_or_else(|| json!("loadedDiffSnapshot")));
            }
            if source == "markdown" {
                reply["coverage"] = result.get("coverage").cloned().unwrap_or_else(||json!("loadedMarkdownSource"));
            } else if source == "pdf" {
                reply["coverage"] = result.get("coverage").cloned().unwrap_or_else(||json!("boundedOpenedPdfText"));
            } else if source == "gitHistory" {
                reply["coverage"] = result.get("coverage").cloned().unwrap_or_else(||json!("loadedGitHistoryRows"));
            }
            return Ok(reply);
        }
        if ["offset", "maxChars", "windowId"]
            .iter()
            .any(|key| args.get(*key).is_some())
        {
            return Err(
                "Text page arguments require source=editor, gitDiff, markdown, pdf or gitHistory"
                    .into(),
            );
        }
        if source == "agentHistory" {
            if args.get("cursor").is_some() || args.get("maxBytes").is_some() {
                return Err("Agent history uses before and maxMessages".into());
            }
            let (before, count) = tab_history_page_args(args)?;
            let page = read_global_agent_history_tab(client, &tab, before, count).await?;
            return Ok(json!({"kind":"tabContent","tab":meta,"source":"agentHistory","page":page}));
        }
        if args.get("before").is_some() || args.get("maxMessages").is_some() {
            return Err("Terminal output uses cursor and maxBytes".into());
        }
        let (cursor, max_bytes) = tab_read_page_args(args)?;
        let page = read_global_terminal_tab(client, &tab, cursor, max_bytes).await?;
        return Ok(
            json!({"kind":"tabContent","tab":meta,"source":"retainedTerminalOutput","output":page}),
        );
    }
    let search = name == "alera.search_tabs";
    let query = if search {
        Some(required_str(args, "query")?)
    } else {
        None
    };
    let after = optional_str(args, "afterTabId")?;
    let source = optional_str(args, "source")?.unwrap_or_else(|| "all".into());
    if !matches!(
        source.as_str(),
        "all"
            | "terminal"
            | "agentHistory"
            | "title"
            | "editor"
            | "gitDiff"
            | "markdown"
            | "pdf"
            | "gitHistory"
    ) {
        return Err("Invalid Tab search source".into());
    }
    let resume_before = if search {
        positive_tab_cursor(args, "beforeCursor")?
    } else {
        None
    };
    let resume_source =
        optional_str(args, "resumeSource")?.or_else(|| resume_before.map(|_| "terminal".into()));
    let pdf_cursor = optional_str(args, "pdfCursor")?;
    let git_cursor = optional_str(args, "gitCursor")?;
    let git_diff_cursor = optional_str(args, "gitDiffCursor")?;
    if git_diff_cursor.as_deref().is_some_and(|cursor| cursor == "start" || resume_source.as_deref() != Some("gitDiff")
        || pdf_cursor.is_some() || git_cursor.is_some() || alera_core::mcp_editor::GitDiffSearchCursor::parse(cursor).is_none()) {
        return Err("Invalid Git Diff continuation; use nextGitDiffCursor with resumeSource=gitDiff and afterTabId".into());
    }
    if git_cursor.as_deref().is_some_and(|cursor| cursor == "start" || resume_source.as_deref() != Some("gitHistory")
        || pdf_cursor.is_some() || alera_core::mcp_editor::GitHistorySearchCursor::parse(cursor).is_none()) {
        return Err("Invalid Git history continuation; use nextGitCursor with resumeSource=gitHistory and afterTabId".into());
    }
    if pdf_cursor.as_deref().is_some_and(|cursor| {
        cursor == "start" || resume_source.as_deref() != Some("pdf")
            || alera_core::mcp_editor::PdfSearchCursor::parse(cursor).is_none()
    }) {
        return Err("Invalid PDF continuation; use nextPdfCursor with resumeSource=pdf and afterTabId".into());
    }
    if let Some(phase) = resume_source.as_deref() {
        if after.as_deref().is_none_or(str::is_empty)
            || !matches!(
                phase,
                "terminal"
                    | "agentHistory"
                    | "editor"
                    | "gitDiff"
                    | "markdown"
                    | "pdf"
                    | "gitHistory"
            )
            || (matches!(
                phase,
                "editor" | "gitDiff" | "markdown" | "pdf" | "gitHistory"
            ) && resume_before.is_some())
            || (source != "all" && source != phase)
        {
            return Err("Invalid search continuation source or missing afterTabId".into());
        }
    }
    let requested_limit = limit(args)?;
    let page_limit = if search {
        requested_limit.min(20)
    } else {
        requested_limit
    };
    let (inventory, unavailable_native_windows, native_discovery_available) =
        global_tab_inventory(client, args).await?;
    if pdf_cursor.is_some() && !inventory.iter().any(|(meta, tab)| {
        meta["tabId"].as_str() == after.as_deref() && tab["kind"] == "pdf"
    }) {
        return Err("PDF continuation Tab is no longer open; restart the search".into());
    }
    if git_cursor.is_some() && !inventory.iter().any(|(meta, tab)| {
        meta["tabId"].as_str() == after.as_deref() && tab["kind"] == "gitHistory" && meta["nativeContent"] != true
    }) {
        return Err("Git history continuation Tab is no longer open; restart the search".into());
    }
    if git_diff_cursor.is_some() && !inventory.iter().any(|(meta, tab)| {
        meta["tabId"].as_str() == after.as_deref() && tab["kind"] == "gitDiff" && meta["nativeContent"] != true
    }) {
        return Err("Git Diff continuation Tab is no longer open; restart the search".into());
    }
    let total = inventory.len();
    let mut items = Vec::new();
    let mut unavailable = 0;
    let mut history_unavailable = 0;
    let mut scanned = 0;
    let mut terminal_pages = 0;
    let mut index_attempts = 0;
    let mut indexed_pages = 0;
    let mut index_hits = 0;
    let mut index_complete_misses = 0;
    let mut history_pages = 0;
    let mut history_index_attempts = 0;
    let mut history_index_hits = 0;
    let mut indexed_history_messages = 0;
    let mut history_index_read_bytes = 0;
    let mut history_index_verified_bytes = 0;
    let mut editor_inspections = 0;
    let mut pdf_inspections = 0;
    let mut pdf_pages_scanned = 0u64;
    let mut pdf_unavailable = 0;
    let mut editor_unavailable = 0;
    let editor_window = optional_str(args, "windowId")?;
    let mut last_completed = after.clone();
    // No phase means continue after a completed tab; an explicit phase means
    // resume the same tab, including at the beginning of that content source.
    let mut continuation: Option<(String, Option<&str>, Option<u64>)> = None;
    let mut next_pdf_cursor: Option<String> = None;
    let mut next_git_cursor: Option<String> = None;
    let mut next_git_diff_cursor: Option<String> = None;
    let mut git_diff_files_scanned = 0u64;
    let mut git_diff_incomplete_files = 0u64;
    let mut git_diff_incomplete_tabs = 0u64;
    let mut git_commits_scanned = 0u64;
    'tabs: for (meta, tab) in &inventory {
        let id = meta["tabId"].as_str().unwrap_or_default();
        let resume_this_tab = resume_source.is_some() && after.as_deref() == Some(id);
        if !resume_this_tab && after.as_deref().is_some_and(|key| id <= key) {
            continue;
        }
        if scanned >= page_limit {
            continuation = last_completed.clone().map(|id| (id, None, None));
            break;
        }
        scanned += 1;
        if let Some(query) = query.as_deref() {
            let mut found = false;
            if !resume_this_tab && matches!(source.as_str(), "all" | "title") {
                if let Some(snippet) =
                    tab_match_snippet(meta["title"].as_str().unwrap_or_default(), query)
                {
                    items.push(json!({"tab":meta,"source":"title","snippet":snippet}));
                    found = true;
                }
            }
            let mut editor_attempted = false;
            let text_source = match tab["kind"].as_str() {
                Some("editor") => Some("editor"),
                Some("gitDiff") => Some("gitDiff"),
                Some("markdownViewer") => Some("markdown"),
                Some("pdf") => Some("pdf"),
                Some("gitHistory") => Some("gitHistory"),
                _ => None,
            };
            if !found && text_source.is_some_and(|kind| source == "all" || source == kind) {
                let text_source = text_source.unwrap();
                editor_attempted = true;
                if editor_inspections >= MAX_EDITOR_INSPECTIONS_PER_SEARCH {
                    continuation = Some((id.to_owned(), Some(text_source), None));
                    break 'tabs;
                }
                editor_inspections += 1;
                if text_source == "pdf" {
                    pdf_inspections += 1;
                }
                let mut text_arguments = json!({"query":query});
                if text_source == "gitHistory" && resume_this_tab {
                    if let Some(cursor) = git_cursor.as_deref() { text_arguments["gitCursor"] = json!(cursor); }
                }
                if text_source == "gitDiff" && resume_this_tab {
                    if let Some(cursor) = git_diff_cursor.as_deref() { text_arguments["gitDiffCursor"] = json!(cursor); }
                }
                if text_source == "pdf" {
                    text_arguments["pdfCursor"] = json!(if resume_this_tab {
                        pdf_cursor.as_deref().unwrap_or("start")
                    } else { "start" });
                }
                match inspect_global_editor_tab(
                    client,
                    meta,
                    "alera.__search_editor_tab",
                    &text_arguments,
                    editor_window.as_deref(),
                )
                .await
                {
                    Ok(result) if result["result"]["found"] == true => {
                        let mut hit = json!({"tab":meta,"source":text_source,"windowId":result["windowId"],
                            "snippet":result["result"]["snippet"],"line":result["result"]["line"],
                            "column":result["result"]["column"],"dirty":result["result"]["dirty"]});
                        if text_source == "editor" {
                            hit["coverage"] = result.get("coverage").cloned().unwrap_or_else(||json!("liveEditorBuffer"));
                        }
                        if text_source == "gitDiff" {
                            hit["coverage"] = result.get("coverage").cloned().unwrap_or_else(|| meta["coverage"]
                                .as_str()
                                .map(Value::from)
                                .unwrap_or_else(|| json!("loadedDiffSnapshot")));
                            if let Some(path) = result["result"].get("filePath") {
                                hit["filePath"] = path.clone();
                                hit["fileNumber"] = result["result"]["unitNumber"].clone();
                                hit["fileCount"] = result["result"]["unitCount"].clone();
                                hit["incompleteFiles"] = result["result"]["incompleteUnits"].clone();
                                git_diff_files_scanned += result["result"]["scannedUnits"].as_u64().unwrap_or(0);
                                let incomplete = result["result"]["incompleteUnits"].as_u64().unwrap_or(0);
                                git_diff_incomplete_files += incomplete;
                                if incomplete > 0 { git_diff_incomplete_tabs += 1; }
                            }
                        }
                        if text_source == "markdown" {
                            hit["coverage"] = result.get("coverage").cloned().unwrap_or_else(||json!("loadedMarkdownSource"));
                        } else if text_source == "pdf" {
                            hit["coverage"] = result.get("coverage").cloned().unwrap_or_else(||json!("openedPdfPageText"));
                            hit["pageNumber"] = result["result"]["pageNumber"].clone();
                            hit["pageCount"] = result["result"]["pageCount"].clone();
                            pdf_pages_scanned += result["result"]["scannedPages"].as_u64().unwrap_or(0);
                        } else if text_source == "gitHistory" {
                            hit["coverage"] = result.get("coverage").cloned().unwrap_or_else(||json!("loadedGitHistoryRows"));
                            if let Some(commit) = result["result"].get("commitId") {
                                hit["commitId"] = commit.clone();
                                hit["commitNumber"] = result["result"]["unitNumber"].clone();
                                git_commits_scanned += result["result"]["scannedUnits"].as_u64().unwrap_or(0);
                            }
                        }
                        items.push(hit);
                        found = true;
                    }
                    Ok(result) if text_source == "pdf" => {
                        pdf_pages_scanned += result["result"]["scannedPages"].as_u64().unwrap_or(0);
                        if let Some(cursor) = result["result"]["nextPdfCursor"].as_str() {
                            next_pdf_cursor = Some(cursor.to_owned());
                            continuation = Some((id.to_owned(), Some("pdf"), None));
                            break 'tabs;
                        }
                    }
                    Ok(result) if text_source == "gitHistory" => {
                        git_commits_scanned += result["result"]["scannedUnits"].as_u64().unwrap_or(0);
                        if let Some(cursor) = result["result"]["nextGitCursor"].as_str() {
                            next_git_cursor = Some(cursor.to_owned());
                            continuation = Some((id.to_owned(), Some("gitHistory"), None));
                            break 'tabs;
                        }
                    }
                    Ok(result) if text_source == "gitDiff" => {
                        git_diff_files_scanned += result["result"]["scannedUnits"].as_u64().unwrap_or(0);
                        let incomplete = result["result"]["incompleteUnits"].as_u64().unwrap_or(0);
                        git_diff_incomplete_files += incomplete;
                        if incomplete > 0 { git_diff_incomplete_tabs += 1; }
                        if let Some(cursor) = result["result"]["nextGitDiffCursor"].as_str() {
                            next_git_diff_cursor = Some(cursor.to_owned());
                            continuation = Some((id.to_owned(), Some("gitDiff"), None));
                            break 'tabs;
                        }
                    }
                    Ok(_) => {}
                    Err(_) => {
                        editor_unavailable += 1;
                        if text_source == "gitDiff" && resume_this_tab && git_diff_cursor.is_some() {
                            return Err("Git Diff continuation unavailable: comparison changed, closed or inspection failed; restart the search".into());
                        }
                        if text_source == "gitHistory" && resume_this_tab && git_cursor.is_some() {
                            return Err("Git history continuation unavailable: live history changed, closed or inspection failed; restart the search".into());
                        }
                        if text_source == "pdf" {
                            if resume_this_tab && pdf_cursor.is_some() {
                                return Err("PDF continuation unavailable: document changed, closed or page extraction failed; retry or restart the search".into());
                            }
                            pdf_unavailable += 1;
                        }
                    }
                }
            }
            let mut history_attempted = false;
            if !found
                && matches!(source.as_str(), "all" | "agentHistory")
                && !(resume_this_tab && resume_source.as_deref() == Some("terminal"))
                && tab_has_agent_history(tab)
            {
                history_attempted = true;
                let mut before = if resume_this_tab { resume_before } else { None };
                if !resume_this_tab && history_index_attempts < MAX_TAB_HISTORY_PAGES_PER_SEARCH {
                    history_index_attempts += 1;
                    if let Some((hit, indexed, read_bytes, verified_bytes)) =
                        search_indexed_agent_history_tab(client, tab, query, identity).await
                    {
                        indexed_history_messages += indexed;
                        history_index_read_bytes += read_bytes;
                        history_index_verified_bytes += verified_bytes;
                        if let Some(mut hit) = hit {
                            history_index_hits += 1;
                            hit["tab"] = meta.clone();
                            items.push(hit);
                            last_completed = Some(id.to_owned());
                            continue 'tabs;
                        }
                    }
                }
                loop {
                    if history_pages >= MAX_TAB_HISTORY_PAGES_PER_SEARCH {
                        continuation = Some((id.to_owned(), Some("agentHistory"), before));
                        break 'tabs;
                    }
                    history_pages += 1;
                    match read_global_agent_history_tab(
                        client,
                        tab,
                        before,
                        MAX_TAB_HISTORY_MESSAGES,
                    )
                    .await
                    {
                        Ok(page) => {
                            if let Some(mut hit) = global_tab_history_hit(&page, query) {
                                hit["tab"] = meta.clone();
                                hit["before"] = json!(before);
                                items.push(hit);
                                found = true;
                                break;
                            }
                            if page["hasMore"] != true {
                                break;
                            }
                            before = page["nextBefore"].as_u64();
                        }
                        Err(_) => {
                            history_unavailable += 1;
                            break;
                        }
                    }
                }
            }
            if !found && matches!(source.as_str(), "all" | "terminal") && tab["kind"] == "terminal"
            {
                let mut before = if resume_this_tab && resume_source.as_deref() == Some("terminal")
                {
                    resume_before
                } else {
                    None
                };
                // Try the shared Host cache only on a fresh tab search. A
                // partial miss must continue through the existing raw pager;
                // a resumed cursor keeps its original backward-page semantics.
                if before.is_none() && index_attempts < 4 {
                    index_attempts += 1;
                    match search_indexed_terminal_tab(client, tab, query, identity).await {
                        Some(IndexedTerminalSearch::Hit {
                            snippet,
                            start,
                            end,
                            indexed_pages: added,
                        }) => {
                            indexed_pages += added;
                            index_hits += 1;
                            items.push(json!({"tab":meta,"source":"retainedTerminalOutput",
                                "snippet":snippet,"cursor":start,"nextCursor":end}));
                            last_completed = Some(id.to_owned());
                            continue 'tabs;
                        }
                        Some(IndexedTerminalSearch::Miss {
                            complete,
                            indexed_pages: added,
                        }) => {
                            indexed_pages += added;
                            if complete {
                                index_complete_misses += 1;
                                last_completed = Some(id.to_owned());
                                continue 'tabs;
                            }
                        }
                        None => {}
                    }
                }
                // Overlap retained pages so a match spanning a page boundary
                // is not lost. Cursors must move strictly backward.
                loop {
                    if terminal_pages >= 20 {
                        continuation = Some((id.to_owned(), Some("terminal"), before));
                        break 'tabs;
                    }
                    terminal_pages += 1;
                    let cursor = before.map(|cursor| older_tab_search_cursor(cursor, query));
                    let output = match read_global_terminal_tab(
                        client,
                        tab,
                        cursor,
                        MAX_TERMINAL_OUTPUT_BYTES,
                    )
                    .await
                    {
                        Ok(output) => output,
                        Err(_) => {
                            unavailable += 1;
                            break;
                        }
                    };
                    let (Some(base), Some(start), Some(end)) = (
                        output["baseCursor"].as_u64(),
                        output["cursor"].as_u64(),
                        output["nextCursor"].as_u64(),
                    ) else {
                        unavailable += 1;
                        break;
                    };
                    if base > start
                        || start > end
                        || before.is_some_and(|previous| start >= previous)
                    {
                        unavailable += 1;
                        break;
                    }
                    if let Some(snippet) =
                        tab_match_snippet(output["text"].as_str().unwrap_or_default(), query)
                    {
                        items.push(json!({"tab":meta,"source":"retainedTerminalOutput",
                            "snippet":snippet,"cursor":start,"nextCursor":end}));
                        break;
                    }
                    if start == base {
                        break;
                    }
                    before = Some(start);
                }
            } else if !found && source != "title" && !history_attempted && !editor_attempted {
                unavailable += 1;
            }
        } else {
            items.push(meta.clone());
        }
        last_completed = Some(id.to_owned());
    }
    let truncated = continuation.is_some();
    let next = continuation.as_ref().map(|(id, _, _)| id);
    let next_source = continuation.as_ref().and_then(|(_, phase, _)| *phase);
    let next_before = continuation.as_ref().and_then(|(_, _, before)| *before);
    if search {
        Ok(json!({"kind":"tabSearch","scope":"allActiveWorkspaces",
            "coverage":"titlesVerifiedAgentHistoryRetainedTerminalLiveEditorsLoadedGitDiffAndBoundedPreviews","source":source,
            "unavailableNativeWindows":unavailable_native_windows,"nativeWindowDiscoveryAvailable":native_discovery_available,
            "items":items,"totalTabs":total,"scannedTabs":scanned,"scannedTerminalPages":terminal_pages,
            "terminalIndexAttempts":index_attempts,"indexedTerminalPages":indexed_pages,
            "terminalIndexHits":index_hits,"terminalIndexCompleteMisses":index_complete_misses,
            "scannedHistoryPages":history_pages,"unavailableHistoryTabs":history_unavailable,
            "historyIndexAttempts":history_index_attempts,"historyIndexHits":history_index_hits,
            "indexedHistoryMessages":indexed_history_messages,"historyIndexReadBytes":history_index_read_bytes,
            "historyIndexVerifiedBytes":history_index_verified_bytes,
            "scannedEditorTabs":editor_inspections,"unavailableEditorTabs":editor_unavailable,
            "boundedPdfInspections":pdf_inspections,"scannedPdfPages":pdf_pages_scanned,
            "unavailablePdfTabs":pdf_unavailable,"pdfTextCoverage":"continuedOpenedPdfPagesNoOcr",
            "gitHistoryCoverage":"loadedFilteredOrBoundedQueriedRows","scannedGitCommits":git_commits_scanned,
            "gitDiffCoverage":"loadedOrBoundedQueriedFilePreviews","scannedGitDiffFiles":git_diff_files_scanned,"incompleteGitDiffFiles":git_diff_incomplete_files,"incompleteGitDiffTabs":git_diff_incomplete_tabs,
            "unavailableContentTabs":unavailable,"truncated":truncated,
            "nextAfterTabId":next,"nextSource":next_source,"nextBeforeCursor":next_before,"nextPdfCursor":next_pdf_cursor,"nextGitCursor":next_git_cursor,"nextGitDiffCursor":next_git_diff_cursor}))
    } else {
        Ok(
            json!({"kind":"tabs","scope":"allActiveWorkspaces","workspaceId":args["workspaceId"],
            "unavailableNativeWindows":unavailable_native_windows,"nativeWindowDiscoveryAvailable":native_discovery_available,
            "items":items,"totalMatches":total,"truncated":truncated,"nextAfterTabId":next}),
        )
    }
}

fn older_tab_search_cursor(before: u64, query: &str) -> u64 {
    let overlap =
        (query.to_lowercase().chars().count() as u64 * 4 + 8).min(MAX_TERMINAL_OUTPUT_BYTES / 2);
    before.saturating_sub(MAX_TERMINAL_OUTPUT_BYTES - overlap)
}

async fn workspace_agents(
    client: &mut RuntimeHostRpcClient,
    workspace: &str,
) -> Result<Vec<Value>, String> {
    let envelope = client
        .request_value("orchestration.terminals", &json!({"workspace": workspace}))
        .await
        .map_err(host_error)?;
    let items = envelope["items"]
        .as_array()
        .ok_or("Invalid agent inventory response from Alera Host")?;
    Ok(items
        .iter()
        .filter(|item| {
            item["workspaceId"].as_str() == Some(workspace)
                && item["agentType"].is_string()
                && item["agentState"].is_string()
        })
        .cloned()
        .collect())
}

fn find_agent<'a>(agents: &'a [Value], handle: &str) -> Result<&'a Value, String> {
    agents
        .iter()
        .find(|agent| agent["handle"].as_str() == Some(handle))
        .ok_or_else(|| "No Agent has reported from this Terminal yet, or the Terminal is not in this workspace".to_string())
}

async fn host_array(
    client: &mut RuntimeHostRpcClient,
    request: &str,
    payload: &Value,
) -> Result<Vec<Value>, String> {
    let result = client
        .request_value(request, payload)
        .await
        .map_err(host_error)?;
    result
        .as_array()
        .cloned()
        .ok_or_else(|| format!("Invalid response to {request}"))
}

fn host_error(error: anyhow::Error) -> String {
    // Host errors can contain paths, credentials or other privileged
    // diagnostics. Classify only exact known messages; never return raw text.
    let message = error.to_string();
    let public = match message.as_str() {
        "MCP UI control requires a live Host-minted Terminal capability."
        | "MCP Agent control requires an authenticated local Agent CLI." => {
            "Alera MCP capability is missing or stale (capability_required); open or restart the Agent Terminal in Alera."
        }
        "Requested Workbench window is not connected." => {
            "Alera Workbench window is not connected (ui_not_connected); retry after the window reconnects."
        }
        "No Workbench window is connected." => {
            "No Alera window is open on the computer (ui_window_required)."
        }
        "Workbench UI command could not be delivered." => {
            "Alera could not deliver the UI command (ui_delivery_failed); verify the window connection."
        }
        "Workbench UI control queue is full." => {
            "Alera Workbench UI is busy (ui_busy); retry after pending requests finish."
        }
        "UI control request does not exist in this session." => {
            "Alera UI request is no longer available (ui_request_unavailable)."
        }
        "FormatException: MCP Agent messages must target one other live Agent." => {
            "Alera Agent messages must target one other live Agent (invalid_recipient)."
        }
        "Recipient Agent is stopped, missing, or in another workspace."
        | "Agent is not running in the authorized workspace."
        | "Agent message is missing or belongs to another caller." => {
            "Alera Agent target or message is unavailable in the authorized scope (agent_unavailable)."
        }
        "Unknown MCP Agent operation." => {
            "Alera Runtime Host does not support this MCP operation (unsupported_operation); check the Host version."
        }
        "runtime host closed the connection" => {
            "Alera Runtime Host disconnected (host_disconnected); verify the previous operation's result before retrying."
        }
        _ => match error.downcast_ref::<std::io::Error>().map(|e| e.kind()) {
            Some(std::io::ErrorKind::TimedOut) => {
                "Alera Runtime Host request timed out (host_timeout); verify the previous operation's result before retrying."
            }
            Some(
                std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::ConnectionAborted
                | std::io::ErrorKind::ConnectionRefused
                | std::io::ErrorKind::BrokenPipe
                | std::io::ErrorKind::NotConnected
                | std::io::ErrorKind::UnexpectedEof,
            ) => {
                "Alera Runtime Host disconnected (host_disconnected); verify the previous operation's result before retrying."
            }
            _ => "Alera runtime host request failed",
        },
    };
    public.to_string()
}

fn matches_query(value: &Value, query: &str, keys: &[&str]) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || keys.iter().any(|key| {
            value[*key]
                .as_str()
                .is_some_and(|text| text.to_lowercase().contains(&query))
        })
}

fn selected(value: &Value, keys: &[&str]) -> Value {
    let mut fields = Map::new();
    for key in keys {
        if let Some(value) = value.get(key).filter(|value| !value.is_null()) {
            fields.insert((*key).to_string(), value.clone());
        }
    }
    Value::Object(fields)
}

fn project_fields(value: &Value) -> Value {
    selected(value, &["id", "name", "kind", "repoPath"])
}

fn workspace_fields(value: &Value) -> Value {
    selected(
        value,
        &[
            "id",
            "projectId",
            "name",
            "path",
            "branch",
            "kind",
            "status",
        ],
    )
}

fn tab_fields(value: &Value) -> Value {
    selected(value, &["id", "workspaceId", "kind", "title"])
}

fn agent_fields(value: &Value, details: bool) -> Value {
    let mut fields = selected(
        value,
        &[
            "handle",
            "workspaceId",
            "tabId",
            "running",
            "agentType",
            "agentState",
            "toolName",
            "updatedAt",
        ],
    );
    let extra = if details {
        [("prompt", 512usize), ("lastAssistantMessage", 512usize)]
    } else {
        [("prompt", 128usize), ("lastAssistantMessage", 128usize)]
    };
    if let Some(fields) = fields.as_object_mut() {
        for (key, max_chars) in extra {
            if let Some(text) = value[key].as_str() {
                fields.insert(
                    key.to_owned(),
                    json!(text.chars().take(max_chars).collect::<String>()),
                );
            }
        }
    }
    fields
}

struct FileSearchResult {
    items: Vec<Value>,
    scanned: usize,
    matches: usize,
    scan_truncated: bool,
}

fn search_workspace_files(
    root: &Path,
    query: &str,
    limit: usize,
    include_hidden: bool,
) -> Result<FileSearchResult, String> {
    if !root.is_dir() {
        return Err("Alera workspace directory is unavailable".to_string());
    }
    let mut walker = WalkBuilder::new(root);
    walker
        .hidden(!include_hidden)
        .git_ignore(true)
        .git_exclude(true)
        .follow_links(false)
        .max_depth(Some(64));
    let needle = query.to_lowercase();
    let mut result = FileSearchResult {
        items: Vec::new(),
        scanned: 0,
        matches: 0,
        scan_truncated: false,
    };
    for entry in walker.build() {
        result.scanned += 1;
        if result.scanned > MAX_FILE_SCAN_ENTRIES {
            result.scan_truncated = true;
            break;
        }
        let Ok(entry) = entry else {
            continue;
        };
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(root) else {
            continue;
        };
        let name = relative
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        if name.to_lowercase().contains(&needle) {
            result.matches += 1;
            if result.items.len() < limit {
                result.items.push(json!({"relativePath": name}));
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
#[path = "mcp_agent_security_tests.rs"]
mod agent_security_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::Parser;

    fn runtime() -> RuntimeDirArgs {
        RuntimeDirArgs { runtime_dir: None }
    }

    #[tokio::test]
    async fn oversized_stdio_frame_is_bounded_drained_and_followed_by_valid_frame() {
        let oversized = vec![b'x'; MAX_LINE_BYTES + 1];
        let valid = br#"{"jsonrpc":"2.0","id":42,"method":"ping"}"#;
        let mut frames = oversized;
        frames.push(b'\n');
        frames.extend_from_slice(valid);
        frames.push(b'\n');
        let mut reader = BufReader::with_capacity(7, std::io::Cursor::new(frames));
        assert_eq!(
            read_mcp_line(&mut reader).await.unwrap(),
            Some(McpLine::Oversized)
        );
        assert_eq!(
            read_mcp_line(&mut reader).await.unwrap(),
            Some(McpLine::Data(
                std::str::from_utf8(valid).unwrap().to_string()
            ))
        );
        assert_eq!(read_mcp_line(&mut reader).await.unwrap(), None);
    }

    #[tokio::test]
    async fn invalid_utf8_and_crlf_frames_do_not_break_stdio_reader() {
        let mut reader = BufReader::with_capacity(
            2,
            std::io::Cursor::new(b"\xff\n{\"jsonrpc\":\"2.0\"}\r\n".to_vec()),
        );
        assert_eq!(
            read_mcp_line(&mut reader).await.unwrap(),
            Some(McpLine::InvalidUtf8)
        );
        assert_eq!(
            read_mcp_line(&mut reader).await.unwrap(),
            Some(McpLine::Data(r#"{"jsonrpc":"2.0"}"#.to_string()))
        );
        assert_eq!(read_mcp_line(&mut reader).await.unwrap(), None);
    }

    #[test]
    fn clap_accepts_mcp_stdio_command() {
        assert!(matches!(
            Cli::try_parse_from(["alera", "mcp", "serve"])
                .unwrap()
                .command,
            crate::cli::Command::Mcp(_)
        ));
        assert!(Cli::try_parse_from(["alera", "mcp", "--runtime-dir", "custom", "serve"]).is_ok());
    }

    #[tokio::test]
    async fn stdio_initialize_and_tools_listing_are_valid_jsonrpc() {
        let mut host = None;
        let response = dispatch(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
            &runtime(),
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(response["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert_eq!(response["id"], 1);
        let listed = dispatch(
            r#"{"jsonrpc":"2.0","id":"list","method":"tools/list"}"#,
            &runtime(),
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(listed["id"], "list");
        let tools = listed["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 24);
        assert_eq!(
            tools
                .iter()
                .filter(|tool| tool["annotations"]["readOnlyHint"] == true)
                .count(),
            13
        );
        assert!(tools
            .iter()
            .all(|tool| supported_tool(tool["name"].as_str().unwrap())));
    }

    #[tokio::test]
    async fn notifications_are_ignored_and_invalid_requests_return_errors() {
        let mut host = None;
        assert!(dispatch(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            &runtime(),
            &mut host
        )
        .await
        .is_none());
        assert!(dispatch(
            r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"alera.list_projects"}}"#,
            &runtime(),
            &mut host
        )
        .await
        .is_none());
        let parse_error = dispatch("{", &runtime(), &mut host).await.unwrap();
        assert_eq!(parse_error["error"]["code"], -32700);
        let unknown = dispatch(
            r#"{"jsonrpc":"2.0","id":2,"method":"unknown"}"#,
            &runtime(),
            &mut host,
        )
        .await
        .unwrap();
        assert_eq!(unknown["error"]["code"], -32601);
        let unknown_tool = dispatch(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"alera.send_agent_input"}}"#, &runtime(), &mut host)
            .await
            .unwrap();
        assert_eq!(unknown_tool["error"]["code"], -32602);
        assert!(supported_tool("alera.send_agent_message"));
        assert!(supported_tool("alera.focus_agent"));
        assert!(supported_tool("alera.get_agent_message_status"));
        assert!(supported_tool("alera.get_context"));
        assert!(supported_tool("alera.create_workspace"));
        assert!(check_keys("alera.get_context", &json!({})).is_ok());
        assert!(check_keys("alera.get_context", &json!({"projectId":"forged"})).is_err());
        assert!(check_keys(
            "alera.create_workspace",
            &json!({"sourceBranch":"main","newBranchName":"feature/mcp"})
        )
        .is_ok());
        assert!(!supported_tool("alera.send_agent_input"));
        for name in [
            "alera.list_settings",
            "alera.get_setting",
            "alera.update_setting",
            "alera.open_settings",
        ] {
            assert!(supported_tool(name), "{name}");
        }
    }

    #[test]
    fn tool_arguments_fail_closed_on_unknown_or_unbounded_values() {
        assert!(
            check_keys(
                "alera.open_file",
                &json!({
                    "relativePath":"lib/main.dart", "line":120, "column":8, "editor":"vscode"
                })
            )
            .is_ok(),
            "MCP tool must accept supported editor and caret column arguments"
        );
        assert!(check_keys(
            "alera.open_file",
            &json!({"relativePath":"src/main.rs","line":42,"workspaceId":"other","projectId":"project-b"})
        ).is_ok(), "MCP open_file must accept a 1-based destination line");
        for (tool, arguments) in [
            (
                "alera.focus_workspace",
                json!({"workspaceId":"other","projectId":"project-b"}),
            ),
            (
                "alera.select_tab",
                json!({"workspaceId":"other","projectId":"project-b","tabId":"tab-b"}),
            ),
            (
                "alera.open_file",
                json!({"relativePath":"src/main.rs","workspaceId":"other","projectId":"project-b","openMode":"new"}),
            ),
            (
                "alera.list_tabs",
                json!({"workspaceId":"other","projectId":"project-b"}),
            ),
        ] {
            assert!(supported_tool(tool), "missing MCP navigation tool: {tool}");
            assert!(check_keys(tool, &arguments).is_ok(), "{tool}: {arguments}");
        }
        assert!(check_keys(
            "alera.select_tab",
            &json!({"workspaceId":"other","tabId":"tab-b","ptyInput":"whoami"})
        )
        .is_err());
        assert!(check_keys("alera.list_projects", &json!({"secret": "x"})).is_err());
        assert!(limit(&json!({"limit": 0})).is_err());
        assert!(limit(&json!({"limit": 101})).is_err());
        assert!(limit(&json!({"limit": -1})).is_err());
        assert!(require_navigation_project("current", "foreign", None).is_err());
        assert!(require_navigation_project("current", "foreign", Some("project-b")).is_ok());
        assert!(require_navigation_project("current", "current", None).is_ok());
        assert!(check_keys(
            "alera.send_agent_message",
            &json!({"toHandle":"agent", "body":"hi", "subject":"status",
                "clientMutationId":"id", "arbitraryPtyInput":"rm -rf"}),
        )
        .is_err());
        assert!(check_keys(
            "alera.focus_agent",
            &json!({"handle":"agent", "tabId":"foreign-tab"}),
        )
        .is_err());
        assert!(check_keys(
            "alera.update_setting",
            &json!({
                "path":"terminal.fontSize", "value":16, "expectedValue":13,
                "secret":"forbidden",
            })
        )
        .is_err());
        let catalog = mcp_settings_catalog();
        assert_eq!(catalog.len(), 8);
        assert!(catalog
            .iter()
            .all(|entry| entry["path"].is_string() && entry["owner"].is_string()));
        assert!(catalog.iter().all(|entry| {
            let path = entry["path"].as_str().unwrap();
            !path.contains("quota") && !path.contains("token") && !path.contains("executable")
        }));
    }

    #[test]
    fn host_error_reports_only_allowlisted_mcp_diagnostics() {
        for (internal, code) in [
            (
                "MCP UI control requires a live Host-minted Terminal capability.",
                "capability_required",
            ),
            (
                "Requested Workbench window is not connected.",
                "ui_not_connected",
            ),
            (
                "No Workbench window is connected.",
                "ui_window_required",
            ),
            (
                "Workbench UI command could not be delivered.",
                "ui_delivery_failed",
            ),
            ("Workbench UI control queue is full.", "ui_busy"),
            (
                "FormatException: MCP Agent messages must target one other live Agent.",
                "invalid_recipient",
            ),
            (
                "Recipient Agent is stopped, missing, or in another workspace.",
                "agent_unavailable",
            ),
            ("runtime host closed the connection", "host_disconnected"),
        ] {
            let public = host_error(anyhow::anyhow!("{internal}"));
            assert!(public.contains(code), "{public}");
        }
        for internal in [
            "secret-token in C:/private/runtime",
            "MCP UI control requires a live Host-minted Terminal capability. secret-token",
            "database failed",
        ] {
            assert_eq!(
                host_error(anyhow::anyhow!("{internal}")),
                "Alera runtime host request failed"
            );
        }
        let disconnected = host_error(
            std::io::Error::new(std::io::ErrorKind::BrokenPipe, "private socket diagnostic").into(),
        );
        assert!(disconnected.contains("host_disconnected"));
        assert!(!disconnected.contains("private socket diagnostic"));
    }

    #[test]
    fn settings_readback_accepts_equivalent_finite_numbers_only() {
        assert!(mcp_setting_values_equal(&json!(16.0), &json!(16)));
        assert!(mcp_setting_values_equal(&json!(13), &json!(13.0)));
        assert!(!mcp_setting_values_equal(&json!(16.5), &json!(16)));
        assert!(!mcp_setting_values_equal(&json!(true), &json!(1)));
        assert!(!mcp_setting_values_equal(&json!("16"), &json!(16)));
    }

    #[test]
    fn tab_and_agent_projection_do_not_disclose_internal_payload() {
        let tab = tab_fields(&json!({
            "id": "tab1", "workspaceId": "w", "kind": "terminal", "title": "Terminal",
            "payload": {"token": "do-not-leak"}
        }));
        assert!(tab.get("payload").is_none());
        let agent = agent_fields(
            &json!({
                "handle": "s", "workspaceId": "w", "agentType": "codex", "agentState": "working",
                "toolInput": {"apiKey": "do-not-leak"}, "prompt": "p".repeat(1000)
            }),
            false,
        );
        assert!(agent.get("toolInput").is_none());
        assert!(agent["prompt"].as_str().unwrap().len() <= 128);
    }

    #[test]
    fn global_tab_search_matches_unicode_and_bounded_context() {
        let text = format!(
            "{}Rust 編譯錯誤 İSTANBUL{}",
            "x".repeat(1000),
            "y".repeat(1000)
        );
        let snippet = tab_match_snippet(&text, "rust 編譯錯誤").unwrap();
        assert!(snippet.contains("Rust 編譯錯誤"));
        assert!(snippet.chars().count() <= 180);
        assert!(tab_match_snippet(&text, "i\u{307}stanbul")
            .unwrap()
            .contains("İSTANBUL"));
        assert!(tab_match_snippet(&text, "not found").is_none());
        assert!(tab_match_snippet(&text, "").is_none());
        assert_eq!(
            tab_read_page_args(&json!({"cursor":0,"maxBytes":8192})).unwrap(),
            (Some(0), 8192)
        );
        assert!(tab_read_page_args(&json!({"cursor":-1})).is_err());
        assert!(tab_read_page_args(&json!({"maxBytes":8193})).is_err());
        assert!(check_keys("alera.read_tab", &json!({"tabId":"t","handle":"foreign"})).is_err());
        assert!(check_keys("alera.search_tabs", &json!({"query":"q","ptyInput":"x"})).is_err());
        assert!(active_tab_workspace(
            &json!({"id":"w","projectId":"p","status":"active"})
        ));
        assert!(!active_tab_workspace(
            &json!({"id":"w","projectId":"p","status":"active","archivedAt":"old"})
        ));
        let before = 12000;
        let start = older_tab_search_cursor(before, "編譯錯誤");
        assert!(start < before && start + MAX_TERMINAL_OUTPUT_BYTES > before);
        assert_eq!(older_tab_search_cursor(42, "needle"), 0);
    }

    #[test]
    fn agent_history_page_has_only_visible_messages_and_progressing_cursors() {
        let page = json!({"messages":[
            {"role":"assistant","text":"編譯完成","toolInput":"private"},
            {"role":"tool","text":"not visible"},
            {"role":"user","text":"Run Rust test","timestamp":"2026-01-01"}
        ],"hasMore":true,"nextBefore":50});
        let checked = checked_tab_history_page(&page, Some(100), 3).unwrap();
        assert_eq!(checked["messages"].as_array().unwrap().len(), 2);
        assert!(checked["messages"][0].get("toolInput").is_none());
        assert_eq!(
            global_tab_history_hit(&checked, "RUST TEST").unwrap()["role"],
            "user"
        );
        assert!(checked_tab_history_page(&page, Some(50), 3).is_err());
        assert!(checked_tab_history_page(&page, None, 2).is_err());
        assert!(tab_history_page_args(&json!({"before":0})).is_err());
        assert!(tab_history_page_args(&json!({"maxMessages":21})).is_err());
        assert!(check_keys(
            "alera.search_tabs",
            &json!({"query":"needle","resumeSource":"agentHistory","beforeCursor":50})
        )
        .is_ok());
    }

    #[test]
    fn file_search_is_bounded_and_returns_only_relative_paths() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("src")).unwrap();
        std::fs::write(root.path().join("src").join("terminal_session.rs"), b"test").unwrap();
        std::fs::write(root.path().join("src").join("other.rs"), b"test").unwrap();
        let results = search_workspace_files(root.path(), "session", 5, false).unwrap();
        assert_eq!(results.matches, 1);
        assert_eq!(
            results.items,
            vec![json!({"relativePath": "src/terminal_session.rs"})]
        );
        assert!(!results.scan_truncated);
    }
}
