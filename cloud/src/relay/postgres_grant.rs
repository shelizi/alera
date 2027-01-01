//! Hosted grant adapter. No private admission ledger is imposed on the
//! hosted relay. Recheck the live session and both key versions after signing.
use super::grant::{changed, unavailable, GrantKeys, IssuedGrant, RelayGrantRepository};
use crate::{
    api_models::ClientKind,
    auth::{postgres_access, AuthContext},
    error::ApiError,
};
use async_trait::async_trait;
use chrono::Utc;
use sqlx::{PgConnection, PgPool};

pub(super) struct PostgresGrant<'a>(pub &'a PgPool);
async fn keys(
    conn: &mut PgConnection,
    auth: &AuthContext,
    runtime: &str,
) -> Result<GrantKeys, ApiError> {
    postgres_access::require_live(conn, auth).await?;
    let (runtime_key,runtime_version):(Vec<u8>,i32)=sqlx::query_as(
        "SELECT i.public_key,i.key_version FROM runtimes r JOIN relay_identities i ON i.account_id=r.account_id AND i.client_kind='runtime' AND i.client_id=r.id AND i.revoked_at IS NULL WHERE r.id=$1 AND r.account_id=$2 AND r.transferred_at IS NULL")
        .bind(runtime).bind(auth.account_id).fetch_optional(&mut *conn).await?.ok_or_else(unavailable)?;
    let (client_key,client_version):(Vec<u8>,i32)=sqlx::query_as(
        "SELECT public_key,key_version FROM relay_identities WHERE account_id=$1 AND client_kind=$2 AND client_id=$3 AND revoked_at IS NULL")
        .bind(auth.account_id).bind(auth.client_kind.as_str()).bind(&auth.client_id).fetch_optional(&mut *conn).await?
        .ok_or_else(||ApiError::forbidden("relay_identity_required","Register a relay identity before requesting a connection grant."))?;
    if auth.client_kind == ClientKind::Mobile {
        let registered:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM mobile_devices WHERE account_id=$1 AND id=$2 AND revoked_at IS NULL)")
            .bind(auth.account_id).bind(&auth.client_id).fetch_one(&mut *conn).await?;
        if !registered {
            return Err(ApiError::forbidden(
                "mobile_device_required",
                "The mobile device is not registered for this account.",
            ));
        }
    }
    Ok(GrantKeys {
        client_key,
        client_version,
        runtime_key,
        runtime_version,
        // The hosted server has no access by MCP clients.
        proof_required: false,
    })
}

#[async_trait]
impl RelayGrantRepository for PostgresGrant<'_> {
    async fn keys(&self, auth: &AuthContext, runtime: &str) -> Result<GrantKeys, ApiError> {
        let mut tx = self.0.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let result = keys(&mut tx, auth, runtime).await?;
        tx.commit().await?;
        Ok(result)
    }
    async fn finalize(
        &self,
        auth: &AuthContext,
        runtime: &str,
        previous: &GrantKeys,
        issued: IssuedGrant<'_>,
    ) -> Result<(), ApiError> {
        let mut tx = self.0.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
            .execute(&mut *tx)
            .await?;
        if keys(&mut tx, auth, runtime).await? != *previous
            || issued.expires_at <= Utc::now().timestamp()
        {
            return Err(changed());
        }
        if auth.client_kind == ClientKind::Runtime {
            sqlx::query("UPDATE runtimes SET last_seen_at=$2 WHERE id=$1 AND account_id=$3 AND transferred_at IS NULL")
                .bind(runtime).bind(Utc::now()).bind(auth.account_id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }
}
