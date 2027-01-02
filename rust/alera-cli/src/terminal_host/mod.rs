pub(crate) mod agent_profile_capabilities;
pub(crate) mod ai_assist_capabilities;
pub(crate) mod ai_dictation_capabilities;
#[path = "../alera_account/mod.rs"]
pub(crate) mod alera_account;
pub mod buffer;
pub mod client;
mod client_write_failure;
// Kept for re-enabling cloud services; the portable privacy build does not call it.
#[allow(dead_code)]
mod client_budget;
pub(crate) mod connectors;
#[cfg(windows)]
pub(crate) mod process_group;
pub mod control_file;
pub mod demand_driven_ticker;
pub mod diagnostics;
mod external_agent;
pub mod frame_codec;
pub(crate) mod history_repository;
mod history_store;
pub(crate) mod host_capabilities;
pub mod host_error;
pub(crate) mod host_notices;
pub(crate) mod log_repeats;
pub mod mobile_gateway;
pub mod orchestration;
pub(crate) mod peer_access;
pub mod protocol;
#[path = "../push_notifications/mod.rs"]
pub(crate) mod push_notifications;
// The relay modules are kept for re-enabling cloud services; the portable
// privacy build does not start the Internet relay.
#[allow(dead_code)]
mod relay_connection;
#[allow(dead_code)]
pub mod relay_crypto;
#[allow(dead_code)]
mod relay_runtime;
#[allow(dead_code)]
mod relay_runtime_auth;
#[allow(dead_code)]
mod relay_mcp;
#[allow(dead_code)]
mod relay_send_window;
// Admission foundation for the future Remote MCP gateway; no dispatch yet.
#[allow(dead_code)]
mod remote_mcp_policy;
#[allow(dead_code)]
pub(crate) mod remote_mcp_catalog;
#[allow(dead_code)]
mod remote_mcp_executor;
#[allow(dead_code)]
pub mod relay_wire;
pub mod resources;
pub(crate) mod restart;
pub(crate) mod runtime_build_info;
pub(crate) mod runtime_owner;
pub mod server;

/// Exact, named workspace scope for the native local Execution Plans read.
pub(crate) fn valid_native_execution_workspace(payload: &serde_json::Value) -> bool {
    payload.as_object().filter(|fields| {
        fields.len() == 1 || (fields.len() == 2
            && ["includeStages", "includeReview"].iter().any(|key|
                fields.get(*key).and_then(serde_json::Value::as_bool) == Some(true)))
    })
        .and_then(|fields| fields.get("workspace"))
        .and_then(serde_json::Value::as_str)
        .is_some_and(|key| !key.is_empty() && key.len() <= 128
            && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')))
}
pub(crate) use server::{desktop_request, DesktopRequest};
#[cfg(test)]
pub(crate) use server::mobile_management_fields;

/// A workspace count or an opt-in exact saved-link verification. Both
/// are App-only reads; tab and session must be supplied together.
pub(crate) fn native_terminal_claim_query(
    payload: &serde_json::Value,
) -> Option<(&str, Option<(&str, &str)>)> {
    let fields = payload.as_object()?;
    let workspace = fields.get("workspace")?.as_str().filter(|key| {
        !key.is_empty()
            && key.len() <= 128
            && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    })?;
    let target = match fields.len() {
        1 => None,
        3 => {
            let link_id = |key| {
                fields.get(key)?.as_str().filter(|id| {
                    !id.trim().is_empty() && id.len() <= 256 && !id.contains(char::is_control)
                })
            };
            Some((link_id("tabId")?, link_id("sessionId")?))
        }
        _ => return None,
    };
    Some((workspace, target))
}

pub mod session;
pub mod sleep_detector;
