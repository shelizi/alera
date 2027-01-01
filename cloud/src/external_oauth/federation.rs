//! Sign-in with Google or GitHub on the consent page. Only identities the
//! operator already linked are admitted; nothing is created here.
use super::{
    authorize::{bound, browser_cookie, pending, problem, unavailable, EXPIRED},
    pages, policy,
    store::PendingRequest,
    ExternalOAuth,
};
use crate::{
    accounts::provisioning::{validate_identity, IdentityPolicy},
    api_models::ProviderKind,
    auth::{hash_secret, pkce_challenge, random_secret},
    oauth::{AuthorizationInput, ExchangeInput},
};
use axum::{
    extract::{RawQuery, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

/// Our own PKCE verifier for the identity provider, derived from the cookie so
/// that nothing needs to be stored or shown.
fn upstream_verifier(browser: &str) -> String {
    URL_SAFE_NO_PAD.encode(hash_secret(&format!("alera-upstream-pkce:{browser}")))
}

fn callback_uri(server: &ExternalOAuth) -> String {
    format!("{}/oauth/callback", server.issuer())
}

pub(super) async fn federate(
    server: &ExternalOAuth,
    request: &PendingRequest,
    provider: &str,
    ticket: &str,
    browser: &str,
) -> Response {
    let Ok(kind) = provider.parse::<ProviderKind>() else {
        return problem(StatusCode::BAD_REQUEST, "The request is invalid.");
    };
    let Ok(identity) = server.settings().providers.get(kind) else {
        return problem(StatusCode::BAD_REQUEST, "That sign-in is not available.");
    };
    let nonce = (kind == ProviderKind::Google).then(|| random_secret("an_"));
    if server
        .store()
        .start_federation(&request.ticket_hash, provider, nonce.as_deref())
        .await
        .is_err()
    {
        return unavailable();
    }
    let challenge = pkce_challenge(&upstream_verifier(browser));
    match identity.authorization_url(AuthorizationInput {
        redirect_uri: &callback_uri(server),
        state: ticket,
        code_challenge: &challenge,
        nonce: nonce.as_deref(),
    }) {
        Ok(url) => pages::continue_to(url.as_str()),
        Err(_) => unavailable(),
    }
}

pub(super) async fn callback(
    State(server): State<ExternalOAuth>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let params = policy::parameters(query.unwrap_or_default().as_bytes()).unwrap_or_default();
    let value = |name: &str| params.get(name).map_or("", String::as_str);
    let Some(browser) = browser_cookie(&server, &headers) else {
        return problem(StatusCode::FORBIDDEN, EXPIRED);
    };
    let (request, client) = match pending(&server, value("state"), &browser).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let refused = || {
        problem(
            StatusCode::FORBIDDEN,
            "This account cannot sign in here. Start again from the application you are connecting.",
        )
    };
    let Some(kind) = request
        .provider
        .as_deref()
        .and_then(|value| value.parse::<ProviderKind>().ok())
    else {
        return refused();
    };
    let code = value("code");
    let (Ok(provider), false) = (server.settings().providers.get(kind), code.is_empty()) else {
        return refused();
    };
    let identity = provider
        .exchange(ExchangeInput {
            code,
            code_verifier: &upstream_verifier(&browser),
            redirect_uri: &callback_uri(&server),
            expected_nonce: request.provider_nonce.as_deref(),
        })
        .await;
    let Ok(identity) = identity else {
        return refused();
    };
    if validate_identity(IdentityPolicy::Private, kind, &identity).is_err() {
        return refused();
    }
    // Only identities linked by the operator; nothing is created here.
    match server
        .store()
        .linked_account(kind.as_str(), &identity.provider_user_id)
        .await
    {
        Ok(Some(account)) => bound(&server, &request, &client, value("state"), &account).await,
        Ok(None) => refused(),
        Err(_) => unavailable(),
    }
}
