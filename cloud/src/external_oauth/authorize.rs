//! The authorization endpoint, sign-in and consent. Every form needs the
//! cookie of the browser that started the request and a CSRF token.
use super::{
    federation,
    pages::{self, Consent},
    policy::{self, REQUEST_SECONDS},
    store::{Approval, ClientRow, PendingRequest},
    ExternalOAuth,
};
use crate::{
    auth::{hash_secret, random_secret},
    local_credentials,
};
use axum::{
    body::Bytes,
    extract::{RawQuery, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use std::collections::HashMap;
use subtle::ConstantTimeEq;

pub(super) const EXPIRED: &str =
    "This sign-in request has expired. Start again from the application you are connecting.";

pub(super) fn problem(status: StatusCode, message: &str) -> Response {
    pages::error(status, message)
}

pub(super) fn unavailable() -> Response {
    tracing::warn!("external authorization storage failed");
    problem(
        StatusCode::SERVICE_UNAVAILABLE,
        "The service could not complete the request. Try again later.",
    )
}

fn cookie_name(server: &ExternalOAuth) -> &'static str {
    if server.issuer().starts_with("https://") {
        "__Host-alera_oauth"
    } else {
        "alera_oauth"
    }
}

pub(super) fn browser_cookie(server: &ExternalOAuth, headers: &HeaderMap) -> Option<String> {
    let name = cookie_name(server);
    let mut found = None;
    for header in headers.get_all(header::COOKIE) {
        for item in header.to_str().ok()?.split(';') {
            let Some((key, value)) = item.trim().split_once('=') else {
                continue;
            };
            if key == name {
                if found.is_some() || value.len() != 47 || !value.starts_with("aob_") {
                    return None;
                }
                found = Some(value.to_owned());
            }
        }
    }
    found
}

fn matches_hash(value: &str, hash: &[u8]) -> bool {
    bool::from(hash_secret(value).as_slice().ct_eq(hash))
}

/// `iss` goes with every answer, errors included (RFC 9207).
fn answer(server: &ExternalOAuth, redirect_uri: &str, pairs: &[(&str, Option<&str>)]) -> Response {
    let mut all = pairs.to_vec();
    all.push(("iss", Some(server.issuer())));
    let target = policy::redirect_target(redirect_uri, &all)
        .and_then(|target| HeaderValue::from_str(&target).ok());
    let Some(target) = target else {
        return problem(StatusCode::BAD_REQUEST, "The redirect address is invalid.");
    };
    let mut response = StatusCode::SEE_OTHER.into_response();
    response.headers_mut().insert(header::LOCATION, target);
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

pub(super) async fn authorize(
    State(server): State<ExternalOAuth>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let Some(params) = policy::parameters(query.unwrap_or_default().as_bytes()) else {
        return problem(StatusCode::BAD_REQUEST, "The request is invalid.");
    };
    let value = |name: &str| params.get(name).map(String::as_str);
    let client = match server
        .store()
        .client(value("client_id").unwrap_or(""))
        .await
    {
        Ok(Some(client)) if client.revoked_at.is_none() => client,
        Ok(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "This application is not registered.",
            )
        }
        Err(_) => return unavailable(),
    };
    // Never redirect anywhere that is not registered, not even with an error.
    let redirect_uri = value("redirect_uri").unwrap_or("");
    if !client.redirects().iter().any(|uri| uri == redirect_uri) {
        return problem(
            StatusCode::BAD_REQUEST,
            "The redirect address is not registered for this application.",
        );
    }
    let state = value("state");
    let refuse = |error: &str| {
        answer(
            &server,
            redirect_uri,
            &[("error", Some(error)), ("state", state)],
        )
    };
    if value("response_type") != Some("code") {
        return refuse("unsupported_response_type");
    }
    let challenge = value("code_challenge").unwrap_or("");
    if value("code_challenge_method") != Some("S256")
        || challenge.len() != 43
        || !challenge
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return refuse("invalid_request");
    }
    if value("resource") != Some(server.resource().as_str()) {
        return refuse("invalid_target");
    }
    let Some(scope) = policy::parse_scope(value("scope")) else {
        return refuse("invalid_scope");
    };
    let browser = browser_cookie(&server, &headers).unwrap_or_else(|| random_secret("aob_"));
    let ticket = random_secret("aor_");
    let csrf = random_secret("aoc_");
    let now = chrono::Utc::now().timestamp();
    let request = PendingRequest {
        ticket_hash: hash_secret(&ticket),
        browser_hash: hash_secret(&browser),
        csrf_hash: hash_secret(&csrf),
        client_id: client.id.clone(),
        redirect_uri: redirect_uri.to_owned(),
        client_state: state.map(str::to_owned),
        code_challenge: challenge.to_owned(),
        write_requested: i64::from(scope.write),
        account_id: None,
        provider: None,
        provider_nonce: None,
        created_at: now,
        expires_at: now + REQUEST_SECONDS,
    };
    if server.store().insert_request(&request).await.is_err() {
        return unavailable();
    }
    let mut response = pages::sign_in(
        server.settings(),
        &client,
        redirect_uri,
        &ticket,
        &csrf,
        None,
        StatusCode::OK,
    );
    let secure = if cookie_name(&server).starts_with("__Host-") {
        "; Secure"
    } else {
        ""
    };
    // Lax, so the browser returning from an identity provider still sends it.
    let cookie = format!(
        "{}={browser}; Path=/; HttpOnly; SameSite=Lax; Max-Age={REQUEST_SECONDS}{secure}",
        cookie_name(&server)
    );
    if let Ok(cookie) = HeaderValue::from_str(&cookie) {
        response.headers_mut().insert(header::SET_COOKIE, cookie);
    }
    response
}

/// The request of this browser, with its client still registered.
#[allow(clippy::result_large_err)] // The error is the page to show.
pub(super) async fn pending(
    server: &ExternalOAuth,
    ticket: &str,
    browser: &str,
) -> Result<(PendingRequest, ClientRow), Response> {
    let now = chrono::Utc::now().timestamp();
    let request = server
        .store()
        .request(&hash_secret(ticket), now)
        .await
        .map_err(|_| unavailable())?
        .filter(|request| matches_hash(browser, &request.browser_hash))
        .ok_or_else(|| problem(StatusCode::FORBIDDEN, EXPIRED))?;
    let client = server
        .store()
        .client(&request.client_id)
        .await
        .map_err(|_| unavailable())?
        .filter(|client| {
            client.revoked_at.is_none() && client.redirects().contains(&request.redirect_uri)
        })
        .ok_or_else(|| problem(StatusCode::FORBIDDEN, EXPIRED))?;
    Ok((request, client))
}

pub(super) async fn consent(
    State(server): State<ExternalOAuth>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    // Browsers send Origin with every form submission.
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok());
    if origin != Some(server.issuer()) {
        return problem(
            StatusCode::FORBIDDEN,
            "This form was not sent from this server.",
        );
    }
    let Some(form) = policy::parameters(&body) else {
        return problem(StatusCode::BAD_REQUEST, "The request is invalid.");
    };
    let value = |name: &str| form.get(name).map_or("", String::as_str);
    let Some(browser) = browser_cookie(&server, &headers) else {
        return problem(StatusCode::FORBIDDEN, EXPIRED);
    };
    let (request, client) = match pending(&server, value("request"), &browser).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    if !matches_hash(value("csrf"), &request.csrf_hash) {
        return problem(StatusCode::FORBIDDEN, EXPIRED);
    }
    match value("action") {
        "login" => sign_in(&server, &request, &client, &form).await,
        provider @ ("google" | "github") => {
            federation::federate(&server, &request, provider, value("request"), &browser).await
        }
        "deny" => {
            if server
                .store()
                .delete_request(&request.ticket_hash)
                .await
                .is_err()
            {
                return unavailable();
            }
            answer(
                &server,
                &request.redirect_uri,
                &[
                    ("error", Some("access_denied")),
                    ("state", request.client_state.as_deref()),
                ],
            )
        }
        "approve" => approve(&server, &request, &form).await,
        "revoke" => {
            let Some(account) = request.account_id.as_deref() else {
                return problem(StatusCode::FORBIDDEN, EXPIRED);
            };
            let now = chrono::Utc::now().timestamp();
            if server
                .store()
                .revoke_external_grant(value("grant"), Some(account), None, "owner", now)
                .await
                .is_err()
            {
                return unavailable();
            }
            consent_page(&server, &request, &client, value("request"), value("csrf")).await
        }
        _ => problem(StatusCode::BAD_REQUEST, "The request is invalid."),
    }
}

async fn sign_in(
    server: &ExternalOAuth,
    request: &PendingRequest,
    client: &ClientRow,
    form: &HashMap<String, String>,
) -> Response {
    let value = |name: &str| form.get(name).map_or("", String::as_str);
    let verified = local_credentials::authenticate(
        server.store(),
        value("login"),
        value("password").to_owned(),
    )
    .await;
    let account = match verified {
        Ok(credential) => credential.account,
        // One message for a wrong password and an unknown account.
        Err(_) => {
            return pages::sign_in(
                server.settings(),
                client,
                &request.redirect_uri,
                value("request"),
                value("csrf"),
                Some("The login or password is invalid, or the service is busy."),
                StatusCode::UNAUTHORIZED,
            )
        }
    };
    bound(server, request, client, value("request"), &account).await
}

/// Binds the account and shows what it is about to allow.
pub(super) async fn bound(
    server: &ExternalOAuth,
    request: &PendingRequest,
    client: &ClientRow,
    ticket: &str,
    account: &str,
) -> Response {
    let csrf = random_secret("aoc_");
    match server
        .store()
        .bind_account(&request.ticket_hash, account, &hash_secret(&csrf))
        .await
    {
        Ok(true) => {}
        Ok(false) => return problem(StatusCode::FORBIDDEN, EXPIRED),
        Err(_) => return unavailable(),
    }
    let mut request = request.clone();
    request.account_id = Some(account.to_owned());
    let mut response = consent_page(server, &request, client, ticket, &csrf).await;
    // The sign-in proved who this is; see `private_admission`.
    response
        .extensions_mut()
        .insert(crate::private_admission::Authenticated);
    response
}

async fn consent_page(
    server: &ExternalOAuth,
    request: &PendingRequest,
    client: &ClientRow,
    ticket: &str,
    csrf: &str,
) -> Response {
    let Some(account) = request.account_id.as_deref() else {
        return problem(StatusCode::FORBIDDEN, EXPIRED);
    };
    let store = server.store();
    let (Ok(Some(email)), Ok(computers), Ok(grants)) = (
        store.account_email(account).await,
        store.computers(account).await,
        store.account_grants(account).await,
    ) else {
        return unavailable();
    };
    pages::consent(Consent {
        client,
        redirect_uri: &request.redirect_uri,
        ticket,
        csrf,
        email: &email,
        write_requested: request.write_requested != 0,
        computers: &computers,
        grants: &grants,
    })
}

async fn approve(
    server: &ExternalOAuth,
    request: &PendingRequest,
    form: &HashMap<String, String>,
) -> Response {
    let value = |name: &str| form.get(name).map_or("", String::as_str);
    let write = match value("access") {
        "read" => false,
        // Never more than the application asked for; it has to ask again.
        "write" if request.write_requested != 0 => true,
        _ => return problem(StatusCode::BAD_REQUEST, "Choose what to allow."),
    };
    let code = random_secret("aac_");
    let approved = server
        .store()
        .approve(Approval {
            ticket_hash: &request.ticket_hash,
            runtime_id: value("runtime"),
            write,
            code_hash: &hash_secret(&code),
            now: chrono::Utc::now().timestamp(),
        })
        .await;
    match approved {
        Ok(true) => answer(
            server,
            &request.redirect_uri,
            &[
                ("code", Some(&code)),
                ("state", request.client_state.as_deref()),
            ],
        ),
        Ok(false) => problem(
            StatusCode::CONFLICT,
            "That computer does not allow this access. Go back and choose another, or ask the administrator to change its access.",
        ),
        Err(_) => unavailable(),
    }
}
