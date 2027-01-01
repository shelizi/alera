//! The token and revocation endpoints (RFC 6749, 7009). Clients always
//! authenticate with their secret, and a code also needs its PKCE verifier.
use super::{
    policy,
    store::{ClientRow, IssuedGrant, Redemption, Rotation},
    ExternalOAuth,
};
use crate::auth::{
    hash_secret, pkce_challenge, random_secret, McpAccessInput, MCP_ACCESS_TOKEN_SECONDS,
};
use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::json;
use std::collections::HashMap;
use subtle::ConstantTimeEq;
use uuid::Uuid;

fn failure(status: StatusCode, error: &'static str) -> Response {
    (status, Json(json!({ "error": error }))).into_response()
}
fn invalid_request() -> Response {
    failure(StatusCode::BAD_REQUEST, "invalid_request")
}
fn invalid_grant() -> Response {
    failure(StatusCode::BAD_REQUEST, "invalid_grant")
}
fn unavailable() -> Response {
    tracing::warn!("external token storage failed");
    failure(StatusCode::SERVICE_UNAVAILABLE, "temporarily_unavailable")
}
fn invalid_client() -> Response {
    let mut response = failure(StatusCode::UNAUTHORIZED, "invalid_client");
    response.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Basic realm=\"alera\""),
    );
    response
}

fn decode_component(value: &str) -> Option<String> {
    if value.contains(['&', '=']) {
        return None;
    }
    url::form_urlencoded::parse(format!("v={value}").as_bytes())
        .next()
        .map(|(_, decoded)| decoded.into_owned())
}

/// `client_secret_basic` or `client_secret_post`, never both.
fn credentials(headers: &HeaderMap, form: &HashMap<String, String>) -> Option<(String, String)> {
    let Some(authorization) = headers.get(header::AUTHORIZATION) else {
        return Some((
            form.get("client_id")?.clone(),
            form.get("client_secret")?.clone(),
        ));
    };
    if headers.get_all(header::AUTHORIZATION).iter().count() > 1
        || form.contains_key("client_secret")
    {
        return None;
    }
    let encoded = authorization.to_str().ok()?.strip_prefix("Basic ")?;
    let decoded = String::from_utf8(STANDARD.decode(encoded).ok()?).ok()?;
    let (id, secret) = decoded.split_once(':')?;
    let id = decode_component(id)?;
    if form.get("client_id").is_some_and(|other| *other != id) {
        return None;
    }
    Some((id, decode_component(secret)?))
}

#[allow(clippy::result_large_err)] // The error is the response itself.
async fn authenticate(
    server: &ExternalOAuth,
    headers: &HeaderMap,
    form: &HashMap<String, String>,
) -> Result<ClientRow, Response> {
    let (id, secret) = credentials(headers, form).ok_or_else(invalid_client)?;
    let client = server
        .store()
        .client(&id)
        .await
        .map_err(|_| unavailable())?;
    client
        .filter(|client| {
            client.revoked_at.is_none()
                && bool::from(hash_secret(&secret).ct_eq(&client.secret_hash))
        })
        .ok_or_else(invalid_client)
}

pub(super) async fn token(
    State(server): State<ExternalOAuth>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(form) = policy::parameters(&body) else {
        return invalid_request();
    };
    let client = match authenticate(&server, &headers, &form).await {
        Ok(client) => client,
        Err(response) => return response,
    };
    let value = |name: &str| form.get(name).map_or("", String::as_str);
    if form
        .get("resource")
        .is_some_and(|resource| *resource != server.resource())
    {
        return failure(StatusCode::BAD_REQUEST, "invalid_target");
    }
    let refresh = random_secret("amr_");
    let refresh_hash = hash_secret(&refresh);
    let now = chrono::Utc::now().timestamp();
    let (issued, narrowed) = match value("grant_type") {
        "authorization_code" => {
            let verifier = value("code_verifier");
            if !(43..=128).contains(&verifier.len())
                || !verifier
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
            {
                return invalid_grant();
            }
            let redeemed = server
                .store()
                .redeem_code(Redemption {
                    code_hash: &hash_secret(value("code")),
                    client_id: &client.id,
                    redirect_uri: value("redirect_uri"),
                    code_challenge: &pkce_challenge(verifier),
                    grant_id: Uuid::now_v7(),
                    refresh_hash: &refresh_hash,
                    now,
                })
                .await;
            (redeemed, None)
        }
        "refresh_token" => {
            let scope = match form.get("scope") {
                Some(scope) => match policy::parse_scope(Some(scope)) {
                    Some(scope) => Some(scope),
                    None => return failure(StatusCode::BAD_REQUEST, "invalid_scope"),
                },
                None => None,
            };
            let rotated = server
                .store()
                .rotate_refresh(Rotation {
                    old_hash: &hash_secret(value("refresh_token")),
                    client_id: &client.id,
                    new_hash: &refresh_hash,
                    wants_write: scope.is_some_and(|scope| scope.write),
                    now,
                })
                .await;
            (rotated, scope)
        }
        _ => return failure(StatusCode::BAD_REQUEST, "unsupported_grant_type"),
    };
    let issued = match issued {
        Ok(Some(issued)) => issued,
        Ok(None) => return invalid_grant(),
        Err(_) => return unavailable(),
    };
    respond(&server, &client, issued, narrowed, refresh).await
}

async fn respond(
    server: &ExternalOAuth,
    client: &ClientRow,
    issued: IssuedGrant,
    narrowed: Option<policy::Scope>,
    refresh: String,
) -> Response {
    let (Ok(account_id), Ok(grant_id)) = (
        Uuid::parse_str(&issued.account_id),
        Uuid::parse_str(&issued.grant_id),
    ) else {
        return unavailable();
    };
    let scope = narrowed.unwrap_or(policy::Scope {
        write: issued.can_write != 0,
    });
    let access = server
        .tokens()
        .issue_mcp_access(McpAccessInput {
            account_id,
            grant_id,
            client_id: &client.id,
            runtime_id: &issued.runtime_id,
            scope: scope.as_str(),
            resource: &server.resource(),
        })
        .await;
    let Ok(access) = access else {
        return unavailable();
    };
    Json(json!({
        "access_token": access,
        "token_type": "Bearer",
        "expires_in": MCP_ACCESS_TOKEN_SECONDS,
        "refresh_token": refresh,
        "scope": scope.as_str(),
    }))
    .into_response()
}

/// Ends the whole grant, whichever of its tokens is presented. An unknown
/// token answers the same, so nothing can be probed.
pub(super) async fn revoke(
    State(server): State<ExternalOAuth>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(form) = policy::parameters(&body) else {
        return invalid_request();
    };
    let client = match authenticate(&server, &headers, &form).await {
        Ok(client) => client,
        Err(response) => return response,
    };
    let Some(token) = form.get("token") else {
        return invalid_request();
    };
    let grant = match server.store().grant_of_refresh(&hash_secret(token)).await {
        Ok(Some(grant)) => Some(grant),
        Ok(None) => server
            .tokens()
            .verify_mcp_access(token, &server.resource())
            .map(|claims| claims.grant_id.to_string()),
        Err(_) => return unavailable(),
    };
    if let Some(grant) = grant {
        let now = chrono::Utc::now().timestamp();
        if server
            .store()
            .revoke_external_grant(&grant, None, Some(&client.id), "client", now)
            .await
            .is_err()
        {
            return unavailable();
        }
    }
    StatusCode::OK.into_response()
}
