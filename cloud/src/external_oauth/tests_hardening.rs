//! Races, password resets and a sign-in finished in another browser.
use super::*;
use crate::{
    api_models::ProviderKind,
    oauth::{OAuthProviderRegistry, ProviderIdentity},
    private_store::PrivateStore,
    test_support::FakeOAuthProvider,
};
use std::sync::Arc;

/// Exactly one of two racing requests may win; the loser is a replay, which
/// ends the whole grant, including what the winner received.
fn one_winner(first: (u16, serde_json::Value), second: (u16, serde_json::Value)) -> String {
    let mut results = [first, second];
    results.sort_by_key(|(status, _)| *status);
    let [(won, body), (lost, refusal)] = results;
    assert_eq!((won, lost), (200, 400), "{body} {refusal}");
    assert_eq!(refusal["error"], "invalid_grant");
    body["refresh_token"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_code_redeemed_twice_at_once_is_honoured_once() {
    let (_dir, store) = sqlite().await;
    let f = Fixture::new(store, true).await;
    let code = f.code("write").await;
    let (first, second) = tokio::join!(f.redeem(&code, VERIFIER), f.redeem(&code, VERIFIER));
    let refresh = one_winner(first, second);
    assert_eq!(f.refresh(&refresh).await.0, 400);
}

#[tokio::test]
async fn a_refresh_token_used_twice_at_once_ends_the_grant() {
    let (_dir, store) = sqlite().await;
    let f = Fixture::new(store, true).await;
    let (access, refresh) = f.grant("write").await;
    let (first, second) = tokio::join!(f.refresh(&refresh), f.refresh(&refresh));
    let next = one_winner(first, second);
    assert_eq!(f.refresh(&next).await.0, 400);
    assert!(f.call(&access, McpToolAccess::Read).await.is_err());
}

#[tokio::test]
async fn a_password_reset_ends_the_grants() {
    let (_dir, store) = sqlite().await;
    let f = Fixture::new(store, true).await;
    let (access, refresh) = f.grant("write").await;
    assert!(f.call(&access, McpToolAccess::Read).await.is_ok());
    f.store
        .reset_local_password(f.account, &[1; 16], &[2; 32])
        .await
        .unwrap();
    assert!(f.call(&access, McpToolAccess::Read).await.is_err());
    assert_eq!(f.refresh(&refresh).await.0, 400);
}

#[tokio::test]
async fn a_provider_callback_in_another_browser_is_refused() {
    for kind in [ProviderKind::Google, ProviderKind::Github] {
        let (_dir, store) = sqlite().await;
        let identity = ProviderIdentity {
            provider: kind,
            provider_user_id: "unlinked".to_owned(),
            email: LOGIN.to_owned(),
            email_verified: true,
        };
        let provider = Arc::new(FakeOAuthProvider::new(kind, identity));
        let settings = ExternalSettings {
            providers: OAuthProviderRegistry::new(vec![provider]),
            google: kind == ProviderKind::Google,
            github: kind == ProviderKind::Github,
        };
        let f = Fixture::mounted(store, Some(settings)).await;
        let (cookie, ticket, csrf) = f.start_request().await;
        let (other, _, _) = f.start_request().await;
        let form = [
            ("request", ticket.as_str()),
            ("csrf", csrf.as_str()),
            ("action", kind.as_str()),
        ];
        assert_eq!(f.form(&cookie, Some(&f.base), &form).await.status(), 200);
        let callback = format!("{}/oauth/callback?state={ticket}&code=upstream", f.base);
        for cookie in [None, Some(other.as_str())] {
            let mut request = f.http.get(&callback);
            if let Some(cookie) = cookie {
                request = request.header(header::COOKIE, cookie);
            }
            let response = request.send().await.unwrap();
            assert_eq!(response.status(), 403);
            assert!(!response.headers().contains_key(header::LOCATION));
            let page = response.text().await.unwrap();
            assert!(!page.contains("value=\"approve\""));
        }
        // The browser that started gets as far as the account check.
        let response = f
            .http
            .get(&callback)
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap();
        let page = response.text().await.unwrap();
        assert!(page.contains("This account cannot sign in here."));
    }
}
