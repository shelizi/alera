//! Explicit Remote MCP allowlist. Schemas, validation and routing derive from
//! the same descriptors; no caller can supply a raw RPC method or shell command.
//! This first catalog is read-only and separate from PTY-scoped local MCP.

use super::remote_mcp_policy::ToolAccess;
use serde_json::{json, Map, Value};

const MAX_ID_BYTES: usize = 256;
const MAX_LIST_ITEMS: u64 = 100;
const MAX_OFFSET: u64 = 100_000;
const MAX_CURSOR: u64 = 9_007_199_254_740_991;
const MAX_TERMINAL_BYTES: u64 = 8192;
const MAX_ARGUMENT_BYTES: usize = 8192;
const MAX_RESULT_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Id,
    Integer { min: u64, max: u64 },
}

#[derive(Clone, Copy, Debug)]
struct Argument {
    name: &'static str,
    description: &'static str,
    kind: Kind,
    required: bool,
}

const fn id(name: &'static str, description: &'static str, required: bool) -> Argument {
    Argument {
        name,
        description,
        kind: Kind::Id,
        required,
    }
}

const fn number(name: &'static str, description: &'static str, min: u64, max: u64) -> Argument {
    Argument {
        name,
        description,
        kind: Kind::Integer { min, max },
        required: false,
    }
}

const LIMIT: Argument = number(
    "limit",
    "Maximum number of items (default 50).",
    1,
    MAX_LIST_ITEMS,
);
const OFFSET: Argument = number(
    "offset",
    "Zero-based page offset (default 0).",
    0,
    MAX_OFFSET,
);
const WORKSPACE: Argument = id("workspaceId", "Exact workspace ID.", true);
const HANDLE: Argument = id("handle", "Exact terminal handle from list_terminals.", true);
const PAGE: &[Argument] = &[LIMIT, OFFSET];
const PROJECT_PAGE: &[Argument] = &[
    id("projectId", "Optional project ID.", false),
    LIMIT,
    OFFSET,
];
const TAB_PAGE: &[Argument] = &[WORKSPACE, LIMIT, OFFSET];
const TERMINAL_PAGE: &[Argument] = &[
    id("workspaceId", "Optional workspace ID.", false),
    LIMIT,
    OFFSET,
];
const TERMINAL_READ: &[Argument] = &[
    HANDLE,
    number("cursor", "Previous nextCursor.", 0, MAX_CURSOR),
    number(
        "maxBytes",
        "Maximum retained output bytes (default 8192).",
        1,
        MAX_TERMINAL_BYTES,
    ),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RemoteTool {
    Projects,
    Workspaces,
    Tabs,
    Profiles,
    Terminals,
    Terminal,
    TerminalOutput,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ToolSpec {
    kind: RemoteTool,
    pub(super) name: &'static str,
    title: &'static str,
    description: &'static str,
    arguments: &'static [Argument],
}

const TOOLS: &[ToolSpec] = &[
    ToolSpec { kind: RemoteTool::Projects, name: "list_projects", title: "List Projects", description: "List project identities, not filesystem paths.", arguments: PAGE },
    ToolSpec { kind: RemoteTool::Workspaces, name: "list_workspaces", title: "List Workspaces", description: "List active workspace identities and branches, optionally for a project.", arguments: PROJECT_PAGE },
    ToolSpec { kind: RemoteTool::Tabs, name: "list_tabs", title: "List Tabs", description: "List tab identities for an explicitly named workspace, without tab payloads.", arguments: TAB_PAGE },
    ToolSpec { kind: RemoteTool::Profiles, name: "list_agent_profiles", title: "List Agent Profiles", description: "List agent profile identities, without commands or configuration.", arguments: PAGE },
    ToolSpec { kind: RemoteTool::Terminals, name: "list_terminals", title: "List Terminals", description: "List retained terminal identities and current state, optionally for a workspace.", arguments: TERMINAL_PAGE },
    ToolSpec { kind: RemoteTool::Terminal, name: "show_terminal", title: "Show Terminal", description: "Inspect a terminal's lifecycle state without prompts or internal dispatch data.", arguments: &[HANDLE] },
    ToolSpec { kind: RemoteTool::TerminalOutput, name: "read_terminal", title: "Read Terminal", description: "Read a bounded page of retained terminal text. May contain sensitive terminal output. Pass nextCursor on the next call.", arguments: TERMINAL_READ },
];

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub(super) enum CatalogError {
    #[error("Unknown or unsupported remote MCP tool.")]
    UnknownTool,
    #[error("Tool arguments do not match the allowed schema.")]
    InvalidArguments,
    #[error("The runtime returned an invalid response.")]
    InvalidResponse,
    #[error("The tool result exceeds the response limit.")]
    ResultTooLarge,
}

impl ToolSpec {
    pub(super) fn access(&self) -> ToolAccess {
        ToolAccess::Read
    }

    pub(super) fn timeout_seconds(&self) -> u64 {
        15
    }

    fn definition(&self) -> Value {
        let mut properties = Map::new();
        let mut required = Vec::new();
        for arg in self.arguments {
            let schema = match arg.kind {
                Kind::Id => {
                    json!({"type":"string","minLength":1,"maxLength":MAX_ID_BYTES,"description":arg.description})
                }
                Kind::Integer { min, max } => {
                    json!({"type":"integer","minimum":min,"maximum":max,"description":arg.description})
                }
            };
            properties.insert(arg.name.to_owned(), schema);
            if arg.required {
                required.push(arg.name);
            }
        }
        json!({
            "name":self.name, "title":self.title, "description":self.description,
            "access":self.access(), "timeoutSeconds":self.timeout_seconds(),
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
            "annotations":{"readOnlyHint":true,"destructiveHint":false,"openWorldHint":false}
        })
    }

    pub(super) fn prepare(&self, args: &Value) -> Result<PreparedRead, CatalogError> {
        let values = args.as_object().ok_or(CatalogError::InvalidArguments)?;
        if values.len() > self.arguments.len() {
            return Err(CatalogError::InvalidArguments);
        }
        for (name, value) in values {
            let arg = self
                .arguments
                .iter()
                .find(|a| a.name == name)
                .ok_or(CatalogError::InvalidArguments)?;
            let valid = match arg.kind {
                Kind::Id => value.as_str().is_some_and(|s| {
                    !s.trim().is_empty()
                        && s.len() <= MAX_ID_BYTES
                        && s.trim() == s
                        && !s.chars().any(char::is_control)
                }),
                Kind::Integer { min, max } => value.as_u64().is_some_and(|v| v >= min && v <= max),
            };
            if !valid {
                return Err(CatalogError::InvalidArguments);
            }
        }
        if self
            .arguments
            .iter()
            .any(|a| a.required && !values.contains_key(a.name))
        {
            return Err(CatalogError::InvalidArguments);
        }
        if serde_json::to_vec(args)
            .map_err(|_| CatalogError::InvalidArguments)?
            .len()
            > MAX_ARGUMENT_BYTES
        {
            return Err(CatalogError::InvalidArguments);
        }
        let (method, payload) = match self.kind {
            RemoteTool::Projects => ("project.list", json!({})),
            RemoteTool::Workspaces => match values.get("projectId") {
                Some(id) => ("workspace.list", json!({"projectId":id})),
                None => ("workspace.listAll", json!({})),
            },
            RemoteTool::Tabs => ("tab.list", json!({"workspaceId":args["workspaceId"]})),
            RemoteTool::Profiles => ("agentProfile.list", json!({})),
            RemoteTool::Terminals => (
                "orchestration.terminals",
                json!({"workspace":args["workspaceId"]}),
            ),
            RemoteTool::Terminal => (
                "orchestration.terminalShow",
                json!({"handle":args["handle"]}),
            ),
            RemoteTool::TerminalOutput => {
                let mut payload = json!({"sessionId":args["handle"],"maxBytes":args["maxBytes"].as_u64().unwrap_or(MAX_TERMINAL_BYTES)});
                if let Some(cursor) = values.get("cursor") {
                    payload["cursor"] = cursor.clone();
                }
                ("terminal.read", payload)
            }
        };
        Ok(PreparedRead {
            kind: self.kind,
            method,
            payload,
            limit: args["limit"].as_u64().unwrap_or(50) as usize,
            offset: args["offset"].as_u64().unwrap_or(0) as usize,
        })
    }
}

pub(super) fn find_tool(name: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().find(|tool| tool.name == name)
}

pub(crate) fn catalog_json() -> Value {
    json!({"version":1,"tools":TOOLS.iter().map(ToolSpec::definition).collect::<Vec<_>>()})
}

/// Only created through a known descriptor's validated arguments.
#[derive(Debug)]
pub(super) struct PreparedRead {
    kind: RemoteTool,
    method: &'static str,
    payload: Value,
    limit: usize,
    offset: usize,
}

impl PreparedRead {
    pub(super) fn method(&self) -> &'static str {
        self.method
    }
    pub(super) fn payload(&self) -> &Value {
        &self.payload
    }

    pub(super) fn project_result(&self, raw: Value) -> Result<Value, CatalogError> {
        const TERMINAL_FIELDS: &[&str] = &[
            "handle",
            "workspaceId",
            "tabId",
            "running",
            "agentType",
            "agentState",
            "startupState",
            "stateStartedAt",
            "updatedAt",
        ];
        let projected = match self.kind {
            RemoteTool::Terminal => {
                if raw["handle"] != self.payload["handle"] {
                    return Err(CatalogError::InvalidResponse);
                }
                project_fields(&raw, TERMINAL_FIELDS)?
            }
            RemoteTool::TerminalOutput => {
                let max = self.payload["maxBytes"]
                    .as_u64()
                    .ok_or(CatalogError::InvalidResponse)?;
                let text = raw["text"].as_str().ok_or(CatalogError::InvalidResponse)?;
                // Lossy UTF-8 may expand one invalid byte into three bytes.
                if raw["handle"] != self.payload["sessionId"] || text.len() > (max as usize * 3) {
                    return Err(CatalogError::InvalidResponse);
                }
                for field in ["baseCursor", "cursor", "nextCursor"] {
                    if !raw[field].as_u64().is_some_and(|v| v <= MAX_CURSOR) {
                        return Err(CatalogError::InvalidResponse);
                    }
                }
                if raw["baseCursor"].as_u64() > raw["cursor"].as_u64()
                    || raw["cursor"].as_u64() > raw["nextCursor"].as_u64()
                    || !raw["running"].is_boolean()
                    || !raw["truncated"].is_boolean()
                {
                    return Err(CatalogError::InvalidResponse);
                }
                let mut result = project_fields(
                    &raw,
                    &[
                        "handle",
                        "running",
                        "baseCursor",
                        "cursor",
                        "nextCursor",
                        "truncated",
                    ],
                )?;
                result["text"] = json!(text);
                result
            }
            kind => {
                let (items, fields, id_key): (&Vec<Value>, &[&str], &str) = match kind {
                    RemoteTool::Projects => (
                        raw.as_array().ok_or(CatalogError::InvalidResponse)?,
                        &["id", "name", "kind"],
                        "id",
                    ),
                    RemoteTool::Workspaces => (
                        raw.as_array().ok_or(CatalogError::InvalidResponse)?,
                        &["id", "projectId", "name", "branch", "kind", "status"],
                        "id",
                    ),
                    RemoteTool::Tabs => (
                        raw.as_array().ok_or(CatalogError::InvalidResponse)?,
                        &["id", "workspaceId", "kind"],
                        "id",
                    ),
                    RemoteTool::Profiles => (
                        raw["items"]
                            .as_array()
                            .ok_or(CatalogError::InvalidResponse)?,
                        &["id", "name", "agentType", "launchMode"],
                        "id",
                    ),
                    RemoteTool::Terminals => (
                        raw["items"]
                            .as_array()
                            .ok_or(CatalogError::InvalidResponse)?,
                        TERMINAL_FIELDS,
                        "handle",
                    ),
                    _ => unreachable!(),
                };
                let mut items: Vec<_> = items
                    .iter()
                    .filter(|item| match kind {
                        RemoteTool::Workspaces => {
                            item["status"] == "active"
                                && item["archivedAt"].is_null()
                                && self
                                    .payload
                                    .get("projectId")
                                    .is_none_or(|id| item["projectId"] == *id)
                        }
                        RemoteTool::Tabs => item["workspaceId"] == self.payload["workspaceId"],
                        RemoteTool::Terminals => {
                            self.payload["workspace"].is_null()
                                || item["workspaceId"] == self.payload["workspace"]
                        }
                        _ => true,
                    })
                    .collect();
                if items.iter().any(|item| {
                    !item[id_key]
                        .as_str()
                        .is_some_and(|id| !id.is_empty() && id.len() <= MAX_ID_BYTES)
                }) {
                    return Err(CatalogError::InvalidResponse);
                }
                items.sort_by(|a, b| a[id_key].as_str().cmp(&b[id_key].as_str()));
                let total = items.len();
                let page = items
                    .into_iter()
                    .skip(self.offset)
                    .take(self.limit)
                    .map(|item| project_fields(item, fields))
                    .collect::<Result<Vec<_>, _>>()?;
                let end = self.offset.saturating_add(page.len());
                json!({"items":page,"totalMatches":total,"offset":self.offset,"nextOffset":if end < total {Some(end)} else {None}})
            }
        };
        if serde_json::to_vec(&projected)
            .map_err(|_| CatalogError::InvalidResponse)?
            .len()
            > MAX_RESULT_BYTES
        {
            return Err(CatalogError::ResultTooLarge);
        }
        Ok(projected)
    }
}

fn project_fields(raw: &Value, fields: &[&str]) -> Result<Value, CatalogError> {
    let source = raw.as_object().ok_or(CatalogError::InvalidResponse)?;
    let mut projected = Map::new();
    for field in fields {
        if let Some(value) = source.get(*field) {
            // Allow only scalar fields, not nested configs, payloads or tokens.
            if value.is_null()
                || value.is_boolean()
                || value.is_number()
                || value.as_str().is_some_and(|s| s.len() <= 1024)
            {
                projected.insert((*field).into(), value.clone());
            } else {
                return Err(CatalogError::InvalidResponse);
            }
        }
    }
    Ok(Value::Object(projected))
}

#[cfg(test)]
#[path = "remote_mcp_catalog_tests.rs"]
mod tests;
