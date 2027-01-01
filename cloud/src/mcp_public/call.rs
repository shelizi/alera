//! One `tools/call`: sign exactly these argument bytes, forward them and turn
//! whatever happens into a tool result.
use super::{
    errors::{self, ToolError},
    tools::Tool,
};
use crate::{
    auth::McpCallGrantInput,
    external_oauth::{ExternalCall, ExternalOAuth},
    mcp_relay::{RelayError, MAX_TIMEOUT_MS},
};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const MAX_RESULT_BODY: usize = 256 * 1024;

pub(super) fn failed(error: ToolError) -> Value {
    let content = json!({"error":{
        "code":error.code,"message":error.message,"retryable":error.retryable}});
    json!({
        "content": [{"type":"text","text":content.to_string()}],
        "structuredContent": content,
        "isError": true,
    })
}

pub(super) async fn run(
    server: &ExternalOAuth,
    caller: &ExternalCall,
    tool: &Tool,
    arguments: Option<&Value>,
) -> Value {
    match forward(server, caller, tool, arguments).await {
        Ok(result) => result,
        Err(error) => failed(error),
    }
}

async fn forward(
    server: &ExternalOAuth,
    caller: &ExternalCall,
    tool: &Tool,
    arguments: Option<&Value>,
) -> Result<Value, ToolError> {
    let none = Value::Object(Map::new());
    let arguments = arguments.unwrap_or(&none);
    if !arguments.is_object() {
        return Err(errors::INVALID_ARGUMENTS);
    }
    let arguments = serde_json::to_string(arguments).map_err(|_| errors::INTERNAL)?;
    if arguments.len() > tool.max_argument_bytes {
        return Err(errors::TOO_LARGE);
    }
    let grant = server
        .tokens()
        .issue_mcp_call_grant(McpCallGrantInput {
            call_id: Uuid::new_v4(),
            account_id: caller.account_id,
            runtime_id: &caller.runtime_id,
            grant_id: caller.grant_id,
            client_id: &caller.client_id,
            client_name: &caller.client_name,
            tool: &tool.name,
            access: tool.access,
            can_write: caller.can_write,
            args_sha256: &hex::encode(Sha256::digest(arguments.as_bytes())),
        })
        .await
        .map_err(|_| errors::INTERNAL)?;
    let result = server
        .relay()
        .dispatch(&grant, &arguments, MAX_TIMEOUT_MS)
        .await
        .map_err(published)?;
    passed_on(result)
}

/// The computer's result, reduced to the parts of a tool result. A change
/// that failed half way arrives here too, with the paths it wrote.
fn passed_on(mut result: Value) -> Result<Value, ToolError> {
    let size = serde_json::to_vec(&result["structuredContent"]).map_or(usize::MAX, |v| v.len());
    if size > MAX_RESULT_BODY {
        return Err(errors::TOO_LARGE);
    }
    let mut kept = Map::new();
    for key in ["content", "structuredContent", "isError"] {
        if let Some(value) = result.get_mut(key) {
            kept.insert(key.to_owned(), value.take());
        }
    }
    Ok(Value::Object(kept))
}

fn published(error: RelayError) -> ToolError {
    match error {
        RelayError::Offline => errors::RUNTIME_OFFLINE,
        RelayError::HostOutdated => errors::HOST_OUTDATED,
        RelayError::Timeout => errors::TIMEOUT,
        RelayError::Busy => errors::RUNTIME_BUSY,
        RelayError::AccessDenied => errors::ACCESS_DENIED,
        RelayError::InvalidGrant | RelayError::InvalidCredential | RelayError::Replay => {
            errors::CALL_GRANT_INVALID
        }
        RelayError::InvalidArguments => errors::INVALID_ARGUMENTS,
        RelayError::TooLarge => errors::TOO_LARGE,
        RelayError::Refused(error) => error,
        RelayError::InvalidResult | RelayError::RuntimeError => errors::INTERNAL,
    }
}
