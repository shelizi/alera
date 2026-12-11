//! Shared access-token policy; SQL adapters decide whether the bound
//! account and session are still live. A valid signature is never sufficient.
use super::{validation::validate_identifier, AccessClaims, AuthContext, TokenService};
use crate::{api_models::ClientKind, error::ApiError};
use async_trait::async_trait;
use axum::http::{header::AUTHORIZATION, HeaderMap};
use chrono::DateTime;
use uuid::Uuid;

#[async_trait]
pub(super) trait AccessSessionRepository: Send + Sync {
    async fn require_live(&self, auth: &AuthContext) -> Result<(), ApiError>;
}

pub(super) fn invalid_session() -> ApiError {
    ApiError::unauthorized(
        "invalid_session",
        "The account session is invalid or revoked.",
    )
}

fn bearer_token(headers: &HeaderMap) -> Result<&str, ApiError> {
    if headers.get_all(AUTHORIZATION).iter().count() > 1 {
        return Err(invalid_session());
    }
    let value = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| {
            ApiError::unauthorized("missing_bearer", "Authorization bearer token is required.")
        })?;
    let token = value.strip_prefix("Bearer ").ok_or_else(|| {
        ApiError::unauthorized("invalid_bearer", "Authorization bearer token is invalid.")
    })?;
    if token.is_empty() || token.len() > 16 * 1024 {
        return Err(invalid_session());
    }
    Ok(token)
}

fn context(claims: AccessClaims, lifetime: i64) -> Result<AuthContext, ApiError> {
    let uuid = |value: &str| {
        Uuid::parse_str(value)
            .ok()
            .filter(|id| !id.is_nil())
            .ok_or_else(invalid_session)
    };
    let account_id = uuid(&claims.sub)?;
    let family_id = uuid(&claims.sid)?;
    let client_kind: ClientKind = claims.client_kind.parse().map_err(|_| invalid_session())?;
    validate_identifier(&claims.client_id, "clientId").map_err(|_| invalid_session())?;
    if claims.exp <= claims.iat
        || claims.exp.saturating_sub(claims.iat) > lifetime
        || claims.nbf > claims.exp
        || claims.auth_time > claims.iat
    {
        return Err(invalid_session());
    }
    let allowed = client_kind.scopes();
    Ok(AuthContext {
        account_id,
        client_id: claims.client_id,
        client_kind,
        family_id,
        auth_time: DateTime::from_timestamp(claims.auth_time, 0).ok_or_else(invalid_session)?,
        scopes: claims
            .scope
            .split_whitespace()
            .filter(|scope| allowed.iter().any(|a| a == scope))
            .map(str::to_owned)
            .collect(),
    })
}

pub(super) async fn authenticate<R: AccessSessionRepository>(
    repository: &R,
    tokens: &TokenService,
    headers: &HeaderMap,
    scope: &str,
) -> Result<AuthContext, ApiError> {
    let token = bearer_token(headers)?;
    let auth = context(tokens.verify(token)?, tokens.expires_in_seconds())?;
    repository.require_live(&auth).await?;
    auth.require_scope(scope)?;
    Ok(auth)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signing::LocalEd25519Signer;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use chrono::Utc;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    struct Fixture {
        expected_account: Uuid,
        calls: AtomicUsize,
    }
    #[async_trait]
    impl AccessSessionRepository for Fixture {
        async fn require_live(&self, auth: &AuthContext) -> Result<(), ApiError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if auth.account_id != self.expected_account {
                return Err(invalid_session());
            }
            Ok(())
        }
    }
    fn headers(token: &str) -> HeaderMap {
        let mut result = HeaderMap::new();
        result.insert(AUTHORIZATION, format!("Bearer {token}").parse().unwrap());
        result
    }
    #[tokio::test]
    async fn verified_claims_require_repository_and_role_scope() {
        let signer = LocalEd25519Signer::from_seed_b64url(
            "access-fixture".into(),
            &URL_SAFE_NO_PAD.encode([7u8; 32]),
        )
        .unwrap();
        let tokens = TokenService::new(
            Arc::new(signer),
            "https://issuer.test".into(),
            "alera-cloud".into(),
        );
        let account = Uuid::new_v4();
        let repository = Fixture {
            expected_account: account,
            calls: AtomicUsize::new(0),
        };
        let family = Uuid::new_v4();
        let token = tokens
            .issue(account, family, "phone", ClientKind::Mobile, Utc::now())
            .await
            .unwrap();
        let auth = authenticate(&repository, &tokens, &headers(&token), "account:read")
            .await
            .unwrap();
        assert_eq!(auth.account_id, account);
        assert_eq!(auth.family_id, family);
        let mut claims = tokens.verify(&token).unwrap();
        claims.scope.push_str(" runtime:write");
        let elevated = tokens.sign_jwt("at+jwt", &claims).await.unwrap();
        assert!(
            authenticate(&repository, &tokens, &headers(&elevated), "runtime:write")
                .await
                .is_err()
        );
        claims.sub = Uuid::new_v4().to_string();
        let foreign = tokens.sign_jwt("at+jwt", &claims).await.unwrap();
        assert!(
            authenticate(&repository, &tokens, &headers(&foreign), "account:read")
                .await
                .is_err()
        );
        assert_eq!(repository.calls.load(Ordering::SeqCst), 3);
        claims.sub = account.to_string();
        claims.exp = claims.iat + 3600;
        let long = tokens.sign_jwt("at+jwt", &claims).await.unwrap();
        assert!(
            authenticate(&repository, &tokens, &headers(&long), "account:read")
                .await
                .is_err()
        );
        claims.exp = claims.iat + 900;
        claims.sid = Uuid::nil().to_string();
        let nil = tokens.sign_jwt("at+jwt", &claims).await.unwrap();
        assert!(
            authenticate(&repository, &tokens, &headers(&nil), "account:read")
                .await
                .is_err()
        );
        let mut duplicate = headers(&token);
        duplicate.append(AUTHORIZATION, "Bearer duplicate".parse().unwrap());
        assert!(
            authenticate(&repository, &tokens, &duplicate, "account:read")
                .await
                .is_err()
        );
        assert!(authenticate(
            &repository,
            &tokens,
            &headers(&"x".repeat(16385)),
            "account:read"
        )
        .await
        .is_err());
        assert!(
            authenticate(&repository, &tokens, &headers("invalid"), "account:read")
                .await
                .is_err()
        );
        assert_eq!(repository.calls.load(Ordering::SeqCst), 3);
    }
}
