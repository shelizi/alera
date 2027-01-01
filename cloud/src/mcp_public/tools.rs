//! The tool list, from the one file the Host checks arguments against too.
use crate::auth::McpToolAccess;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::LazyLock;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Tool {
    pub(super) name: String,
    title: String,
    description: String,
    pub(super) access: McpToolAccess,
    input_schema: Value,
    annotations: Value,
    pub(super) max_argument_bytes: usize,
}

// A file that does not parse offers nothing; the tests require every tool.
static TOOLS: LazyLock<Vec<Tool>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("external_mcp_tools.json")).unwrap_or_default()
});

pub(super) fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// What `tools/list` returns, with the sign-in each tool needs.
pub(super) fn descriptors() -> Vec<Value> {
    TOOLS
        .iter()
        .map(|tool| {
            let scopes: &[&str] = match tool.access {
                McpToolAccess::Read => &["alera.read"],
                McpToolAccess::Execute => &["alera.read", "alera.write"],
            };
            let security = json!([{"type":"oauth2","scopes":scopes}]);
            json!({
                "name": tool.name,
                "title": tool.title,
                "description": tool.description,
                "inputSchema": tool.input_schema,
                "annotations": tool.annotations,
                "securitySchemes": security,
                "_meta": {"securitySchemes": security},
            })
        })
        .collect()
}
