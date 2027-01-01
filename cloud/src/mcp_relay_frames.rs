//! The reserved MCP channel: how frames are written and results are read.
use super::{CallResult, RelayError, CLIENT, MAX_RESULT_FRAME};
use crate::mcp_public::errors::ToolError;
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

pub(super) fn encode_frame(value: &Value, limit: usize) -> Result<Vec<u8>, RelayError> {
    let payload = serde_json::to_vec(value).map_err(|_| RelayError::InvalidArguments)?;
    if payload.len() + 2 + CLIENT.len() > limit {
        return Err(RelayError::InvalidArguments);
    }
    let mut frame = Vec::with_capacity(payload.len() + 2 + CLIENT.len());
    frame.extend_from_slice(&(CLIENT.len() as u16).to_be_bytes());
    frame.extend_from_slice(CLIENT);
    frame.extend_from_slice(&payload);
    Ok(frame)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireResult {
    #[serde(rename = "type")]
    kind: String,
    id: Uuid,
    result: Option<Value>,
    error: Option<WireError>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireError {
    code: String,
    #[serde(default, rename = "message")]
    _message: String,
}
pub(super) fn decode_result(frame: &[u8]) -> Result<(Uuid, CallResult), RelayError> {
    if frame.len() > MAX_RESULT_FRAME
        || frame.len() < 2 + CLIENT.len()
        || frame[..2] != (CLIENT.len() as u16).to_be_bytes()
        || &frame[2..2 + CLIENT.len()] != CLIENT
    {
        return Err(RelayError::InvalidResult);
    }
    let message: WireResult = serde_json::from_slice(&frame[2 + CLIENT.len()..])
        .map_err(|_| RelayError::InvalidResult)?;
    if message.kind != "mcp.result" || message.id.is_nil() {
        return Err(RelayError::InvalidResult);
    }
    let result = match (message.result, message.error) {
        (Some(result), None) if result.is_object() && result["content"].is_array() => Ok(result),
        (None, Some(error)) => Err(match error.code.as_str() {
            "access_denied" => RelayError::AccessDenied,
            "runtime_busy" => RelayError::Busy,
            "runtime_offline" => RelayError::Offline,
            "timeout" => RelayError::Timeout,
            "call_grant_invalid" => RelayError::InvalidGrant,
            "invalid_call" | "invalid_arguments" => RelayError::InvalidArguments,
            "invalid_result" => RelayError::InvalidResult,
            "result_too_large" => RelayError::TooLarge,
            other => {
                ToolError::from_code(other).map_or(RelayError::RuntimeError, RelayError::Refused)
            }
        }),
        _ => return Err(RelayError::InvalidResult),
    };
    Ok((message.id, result))
}
