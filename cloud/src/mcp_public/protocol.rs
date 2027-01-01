//! The two eras of MCP over one stateless endpoint: `initialize` (2025-06-18,
//! 2025-11-25) and per-request metadata (2026-07-28).
use super::{call, tools};
use crate::external_oauth::{ExternalCall, ExternalOAuth};
use axum::{
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use url::Url;

const MODERN: &str = "2026-07-28";
const LEGACY: [&str; 2] = ["2025-11-25", "2025-06-18"];
const VERSION_HEADER: &str = "mcp-protocol-version";
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const CHATGPT_ORIGINS: [&str; 2] = ["https://chatgpt.com", "https://chat.openai.com"];
const LIST_TTL_MS: u64 = 300_000;

/// A request without `Origin` is not from a browser page.
pub(super) fn origin_allowed(headers: &HeaderMap, issuer: &str) -> bool {
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let Some(origin) = origins.next() else {
        return true;
    };
    let own = Url::parse(issuer).map(|url| url.origin().ascii_serialization());
    origins.next().is_none()
        && origin.to_str().is_ok_and(|origin| {
            CHATGPT_ORIGINS.contains(&origin) || own.is_ok_and(|own| own == origin)
        })
}

pub(super) fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
}

pub(super) fn called_tool(message: &Value) -> Option<&str> {
    (message["method"] == "tools/call")
        .then(|| message["params"]["name"].as_str())
        .flatten()
}

pub(super) fn claims_modern(headers: &HeaderMap) -> bool {
    headers
        .get(VERSION_HEADER)
        .is_some_and(|value| value.as_bytes() == MODERN.as_bytes())
}

fn server_info() -> Value {
    json!({"name":"alera","title":"Alera","version":env!("CARGO_PKG_VERSION")})
}

/// The fields every result of the newer protocol carries.
pub(super) fn complete(mut result: Value, modern: bool) -> Value {
    if modern {
        result["resultType"] = json!("complete");
        result["_meta"]["io.modelcontextprotocol/serverInfo"] = server_info();
    }
    result
}

pub(super) fn error(status: StatusCode, id: Value, code: i64, message: &str) -> Response {
    let body = json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    (status, Json(body)).into_response()
}

/// One header value, or `Err` when it is repeated or not text.
fn single<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, ()> {
    let mut values = headers.get_all(name).iter();
    let first = values.next().map(|value| value.to_str()).transpose();
    match (first, values.next()) {
        (Ok(first), None) => Ok(first),
        _ => Err(()),
    }
}

/// `Mcp-Name` may carry a Base64 form of the name.
fn header_name(value: &str) -> Option<String> {
    match value
        .strip_prefix("=?base64?")
        .and_then(|value| value.strip_suffix("?="))
    {
        Some(encoded) => String::from_utf8(STANDARD.decode(encoded).ok()?).ok(),
        None => Some(value.to_owned()),
    }
}

/// Whether the request is of the newer era, or how to refuse it.
#[allow(clippy::result_large_err)] // The error is the answer itself.
fn era(headers: &HeaderMap, id: &Value, method: &str, params: &Value) -> Result<bool, Response> {
    let refuse = |code, message| error(StatusCode::BAD_REQUEST, id.clone(), code, message);
    let mismatch = || refuse(-32020, "The headers do not match the request.");
    let unsupported = |requested: &str| {
        let supported = [MODERN, LEGACY[0], LEGACY[1]];
        let body = json!({"jsonrpc":"2.0","id":id,"error":{
            "code":-32022,"message":"Unsupported protocol version",
            "data":{"supported":supported,"requested":requested}}});
        (StatusCode::BAD_REQUEST, Json(body)).into_response()
    };
    let version = single(headers, VERSION_HEADER).map_err(|()| mismatch())?;
    let Some(declared) = params["_meta"][META_VERSION].as_str() else {
        return match version {
            _ if method == "initialize" => Ok(false),
            None => Ok(false),
            Some(version) if LEGACY.contains(&version) => Ok(false),
            Some(MODERN) => Err(refuse(-32602, "The request metadata is missing.")),
            Some(version) => Err(unsupported(version)),
        };
    };
    if version != Some(declared) {
        return Err(mismatch());
    }
    if declared != MODERN {
        return Err(unsupported(declared));
    }
    if single(headers, "mcp-method") != Ok(Some(method)) {
        return Err(mismatch());
    }
    if method == "tools/call" {
        let name = single(headers, "mcp-name")
            .ok()
            .flatten()
            .and_then(header_name);
        if name.as_deref() != params["name"].as_str() {
            return Err(mismatch());
        }
    }
    if !params["_meta"][META_CAPABILITIES].is_object() {
        return Err(refuse(-32602, "The request metadata is missing."));
    }
    Ok(true)
}

/// Answers one message of a caller that may already use the tools.
pub(super) async fn answer(
    server: &ExternalOAuth,
    caller: &ExternalCall,
    headers: &HeaderMap,
    message: Value,
) -> Response {
    let invalid = || {
        error(
            StatusCode::BAD_REQUEST,
            Value::Null,
            -32600,
            "The message is not a request.",
        )
    };
    if message["jsonrpc"] != "2.0" {
        return invalid();
    }
    let Some(method) = message["method"].as_str() else {
        // A response of the client needs no answer.
        let response = message.get("result").is_some() || message.get("error").is_some();
        return match response {
            true => StatusCode::ACCEPTED.into_response(),
            false => invalid(),
        };
    };
    let Some(id) = message.get("id") else {
        return StatusCode::ACCEPTED.into_response();
    };
    if !(id.is_string() || id.is_number()) {
        return invalid();
    }
    let params = &message["params"];
    let modern = match era(headers, id, method, params) {
        Ok(modern) => modern,
        Err(response) => return response,
    };
    let result = match (method, modern) {
        ("initialize", false) => {
            let requested = params["protocolVersion"].as_str().unwrap_or_default();
            let version = LEGACY
                .iter()
                .find(|version| **version == requested)
                .unwrap_or(&LEGACY[0]);
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":server_info()})
        }
        ("ping", false) => json!({}),
        ("server/discover", true) => json!({
            "supportedVersions":[MODERN],"capabilities":{"tools":{}},
            "ttlMs":LIST_TTL_MS,"cacheScope":"private"}),
        ("tools/list", _) => {
            let mut list = json!({"tools":tools::descriptors()});
            if modern {
                list["ttlMs"] = json!(LIST_TTL_MS);
                list["cacheScope"] = json!("private");
            }
            list
        }
        ("tools/call", _) => {
            let Some(tool) = params["name"].as_str().and_then(tools::find) else {
                return error(StatusCode::OK, id.clone(), -32602, "Unknown tool.");
            };
            call::run(server, caller, tool, params.get("arguments")).await
        }
        // The older protocol reads 404 as an ended session.
        _ => {
            let status = match modern {
                true => StatusCode::NOT_FOUND,
                false => StatusCode::OK,
            };
            return error(status, id.clone(), -32601, "Method not found.");
        }
    };
    Json(json!({"jsonrpc":"2.0","id":id,"result":complete(result, modern)})).into_response()
}
