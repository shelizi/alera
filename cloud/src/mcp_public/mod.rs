//! Public `/mcp`: stateless Streamable HTTP in front of the relay. It checks
//! the caller, signs one call and forwards it. Neither arguments nor results
//! are stored or logged here.
mod call;
pub(crate) mod errors;
mod protocol;
mod tools;

use crate::{
    auth::McpToolAccess,
    external_oauth::{Denied, ExternalOAuth},
};
use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};

/// Only POST is routed, so GET and DELETE answer 405.
pub(crate) fn router(server: ExternalOAuth) -> Router {
    Router::new()
        .route("/mcp", post(endpoint))
        .with_state(server)
}

async fn endpoint(
    State(server): State<ExternalOAuth>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !protocol::origin_allowed(&headers, server.issuer()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !protocol::is_json(&headers) {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }
    let message = serde_json::from_slice::<Value>(&body)
        .ok()
        .filter(Value::is_object);
    let access = message
        .as_ref()
        .and_then(protocol::called_tool)
        .and_then(tools::find)
        .map_or(McpToolAccess::Read, |tool| tool.access);
    // Held until the answer is complete: it is one of the four calls at once.
    let call = match server.authorize_call(&headers, access).await {
        Ok(call) => call,
        Err(denied) => return denial(&server, &headers, message.as_ref(), denied),
    };
    match message {
        Some(message) => protocol::answer(&server, &call, &headers, message).await,
        None => protocol::error(
            StatusCode::BAD_REQUEST,
            Value::Null,
            -32600,
            "The body is not one JSON-RPC message.",
        ),
    }
}

/// A refused `tools/call` also answers with a tool result: ChatGPT starts its
/// sign-in from `_meta`, and shows limits and policy to the model.
fn denial(
    server: &ExternalOAuth,
    headers: &HeaderMap,
    message: Option<&Value>,
    denied: Denied,
) -> Response {
    let Some(id) = message
        .filter(|message| message["method"] == "tools/call")
        .and_then(|message| message.get("id"))
    else {
        return server.refusal(denied);
    };
    let modern = protocol::claims_modern(headers);
    let reply = |result: Value| {
        Json(json!({"jsonrpc":"2.0","id":id,"result":protocol::complete(result, modern)}))
    };
    let (status, error, description) = match denied {
        Denied::Unauthenticated => (
            StatusCode::UNAUTHORIZED,
            "invalid_token",
            "Sign in to Alera to use this tool.",
        ),
        Denied::InsufficientScope => (
            StatusCode::FORBIDDEN,
            "insufficient_scope",
            "Allow changes to use this tool.",
        ),
        Denied::RateLimited => return reply(call::failed(errors::RATE_LIMITED)).into_response(),
        Denied::Busy => return reply(call::failed(errors::RUNTIME_BUSY)).into_response(),
        // Signing in again would not change what the computer allows.
        Denied::AccessDenied => return reply(call::failed(errors::ACCESS_DENIED)).into_response(),
        Denied::Unavailable => return server.refusal(denied),
    };
    let challenge = server.challenge(denied);
    let mut detailed = challenge.clone();
    if denied == Denied::Unauthenticated {
        detailed.push_str(&format!(", error=\"{error}\""));
    }
    detailed.push_str(&format!(", error_description=\"{description}\""));
    let result = json!({
        "content": [{"type":"text","text":description}],
        "isError": true,
        "_meta": {"mcp/www_authenticate": [detailed]},
    });
    let mut response = (status, reply(result)).into_response();
    if let Ok(value) = HeaderValue::from_str(&challenge) {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, value);
    }
    response
}
