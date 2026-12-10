//! Hosted access-session adapter. Do not impose private enrollment policy
//! on hosted runtimes; hosted device authorization remains endpoint-specific.
use super::{
    access::{invalid_session, AccessSessionRepository},
    AuthContext,
};
use crate::error::ApiError;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection, PgPool};

pub(super) struct PostgresAccess<'a>(pub &'a PgPool);

#[derive(FromRow)]
struct SessionStatus {
    banned_at: Option<DateTime<Utc>>,
    deleted_at: Option<DateTime<Utc>>,
    revoked_at: Option<DateTime<Utc>>,
    active: bool,
}

#[async_trait]
impl AccessSessionRepository for PostgresAccess<'_> {
    async fn require_live(&self, auth: &AuthContext) -> Result<(), ApiError> {
        let mut conn = self.0.acquire().await?;
        require_live(&mut conn, auth).await
    }
}

pub(crate) async fn require_live(
    conn: &mut PgConnection,
    auth: &AuthContext,
) -> Result<(), ApiError> {
    // JWT auth_time has second precision. Existing PostgreSQL rows retain
    // their native microsecond timestamps and need no migration.
    let now = Utc::now();
    let status: SessionStatus = sqlx::query_as(
        r#"SELECT a.banned_at,a.deleted_at,f.revoked_at,
                (f.absolute_expires_at > $6 AND EXISTS (
                    SELECT 1 FROM refresh_tokens t
                    WHERE t.family_id=f.id AND t.used_at IS NULL
                    AND t.revoked_at IS NULL AND t.inactivity_expires_at > $6
                )) AS active
               FROM accounts a JOIN refresh_token_families f ON f.account_id=a.id
               WHERE a.id=$1 AND f.id=$2 AND f.client_id=$3 AND f.client_kind=$4
               AND date_trunc('second', f.authenticated_at)=$5"#,
    )
    .bind(auth.account_id)
    .bind(auth.family_id)
    .bind(&auth.client_id)
    .bind(auth.client_kind.as_str())
    .bind(auth.auth_time)
    .bind(now)
    .fetch_optional(conn)
    .await?
    .ok_or_else(invalid_session)?;
    if status.banned_at.is_some() {
        return Err(ApiError::forbidden(
            "account_banned",
            "This Alera account is disabled.",
        ));
    }
    if status.deleted_at.is_some() || status.revoked_at.is_some() || !status.active {
        return Err(ApiError::unauthorized(
            "session_revoked",
            "The account session has been revoked.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api_models::ClientKind,
        auth::{access, create_session, TokenService},
        signing::LocalEd25519Signer,
    };
    use axum::http::{header::AUTHORIZATION, HeaderMap};
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use chrono::TimeDelta;
    use sqlx::postgres::PgPoolOptions;
    use std::sync::Arc;
    use uuid::Uuid;

    fn header(token: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, format!("Bearer {token}").parse().unwrap());
        headers
    }

    #[tokio::test]
    #[ignore = "requires TEST_DATABASE_URL pointing to an isolated PostgreSQL database"]
    async fn postgres_access_session_binding_expiry_and_revocation() -> anyhow::Result<()> {
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .connect(&std::env::var("TEST_DATABASE_URL")?)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        let account = Uuid::new_v4();
        let now = Utc::now();
        sqlx::query("INSERT INTO accounts(id,primary_email,created_at,updated_at,last_seen_at) VALUES($1,$2,$3,$3,$3)")
            .bind(account).bind(format!("{account}@example.test")).bind(now).execute(&pool).await?;
        let result: anyhow::Result<()> = async {
            let signer = LocalEd25519Signer::from_seed_b64url("pg-access-fixture".into(), &URL_SAFE_NO_PAD.encode([19u8;32]))?;
            let tokens = TokenService::new(Arc::new(signer),"https://issuer.test".into(),"alera-cloud".into());
            let repo = PostgresAccess(&pool);
            let session = create_session(&pool,&tokens,account,"runtime-fixture",ClientKind::Runtime,"Runtime",now).await?;
            let auth = access::authenticate(&repo,&tokens,&header(&session.access_token),"account:read").await?;
            assert_eq!(auth.account_id,account);
            for (client,kind,time) in [
                ("another-runtime",ClientKind::Runtime,auth.auth_time),
                ("runtime-fixture",ClientKind::Mobile,auth.auth_time),
                ("runtime-fixture",ClientKind::Runtime,auth.auth_time-TimeDelta::seconds(1)),
            ] {
                let wrong=tokens.issue(account,auth.family_id,client,kind,time).await?;
                assert!(access::authenticate(&repo,&tokens,&header(&wrong),"account:read").await.is_err());
            }
            sqlx::query("UPDATE accounts SET banned_at=now() WHERE id=$1").bind(account).execute(&pool).await?;
            assert!(matches!(repo.require_live(&auth).await, Err(ApiError::Request{code:"account_banned",..})));
            sqlx::query("UPDATE accounts SET banned_at=NULL WHERE id=$1").bind(account).execute(&pool).await?;
            sqlx::query("UPDATE refresh_tokens SET inactivity_expires_at=now()-interval '1 second' WHERE family_id=$1").bind(auth.family_id).execute(&pool).await?;
            assert!(matches!(repo.require_live(&auth).await, Err(ApiError::Request{code:"session_revoked",..})));
            sqlx::query("UPDATE refresh_tokens SET inactivity_expires_at=now()+interval '1 day' WHERE family_id=$1").bind(auth.family_id).execute(&pool).await?;
            repo.require_live(&auth).await?;
            sqlx::query("UPDATE refresh_token_families SET revoked_at=now() WHERE id=$1").bind(auth.family_id).execute(&pool).await?;
            assert!(matches!(repo.require_live(&auth).await, Err(ApiError::Request{code:"session_revoked",..})));
            Ok(())
        }.await;
        sqlx::query("DELETE FROM accounts WHERE id=$1")
            .bind(account)
            .execute(&pool)
            .await?;
        pool.close().await;
        result
    }
}
