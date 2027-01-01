//! Private relay grants must be recorded before admission. The existing
//! one-use grant and live approval rules are unchanged.
use super::grant::{changed, unavailable, GrantKeys, IssuedGrant, RelayGrantRepository};
use crate::{
    auth::{sqlite::require_live, AuthContext},
    error::ApiError,
    sqlite_store::SqliteStore,
};
use async_trait::async_trait;
use chrono::Utc;
use sqlx::SqliteConnection;
const MAX_ISSUED_GRANTS: i64 = 8192;

pub(crate) struct SqliteGrant<'a>(pub &'a SqliteStore);
async fn keys(
    conn: &mut SqliteConnection,
    auth: &AuthContext,
    runtime: &str,
) -> Result<GrantKeys, ApiError> {
    require_live(conn, auth).await?;
    sqlx::query_as("SELECT c.public_key AS client_key,c.key_version AS client_version,r.public_key AS runtime_key,r.key_version AS runtime_version,c.mcp_access<>'off' AS proof_required FROM relay_devices c JOIN relay_devices r ON r.account_id=c.account_id AND r.kind='runtime' AND r.id=? WHERE c.account_id=? AND c.kind=? AND c.id=? AND c.revoked_at IS NULL AND c.relay_enabled=1 AND c.public_key IS NOT NULL AND r.revoked_at IS NULL AND r.relay_enabled=1 AND r.public_key IS NOT NULL")
        .bind(runtime).bind(auth.account_id.to_string()).bind(auth.client_kind.as_str()).bind(&auth.client_id)
        .fetch_optional(conn).await?.ok_or_else(unavailable)
}

#[async_trait]
impl RelayGrantRepository for SqliteGrant<'_> {
    fn connects_hosts(&self) -> bool {
        true
    }
    async fn keys(&self, auth: &AuthContext, runtime: &str) -> Result<GrantKeys, ApiError> {
        let mut tx = self.0.pool().begin().await?;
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
        let mut tx = self.0.pool().begin_with("BEGIN IMMEDIATE").await?;
        let now = Utc::now().timestamp();
        if keys(&mut tx, auth, runtime).await? != *previous || issued.expires_at <= now {
            return Err(changed());
        }
        sqlx::query("DELETE FROM relay_issued_grants WHERE expires_at<=?")
            .bind(now)
            .execute(&mut *tx)
            .await?;
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_issued_grants")
            .fetch_one(&mut *tx)
            .await?;
        if count >= MAX_ISSUED_GRANTS {
            return Err(ApiError::too_many(
                "relay_grant_limit",
                "Too many outstanding relay grants.",
            ));
        }
        sqlx::query(
            "INSERT INTO relay_issued_grants(jti,family_id,runtime_id,expires_at) VALUES(?,?,?,?)",
        )
        .bind(issued.jti)
        .bind(auth.family_id.to_string())
        .bind(runtime)
        .bind(issued.expires_at)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE relay_devices SET updated_at=? WHERE account_id=? AND kind=? AND id=?")
            .bind(now)
            .bind(auth.account_id.to_string())
            .bind(auth.client_kind.as_str())
            .bind(&auth.client_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
}
