//! Codes, refresh rotation and the check made for every call.
use super::{
    policy::{GRANT_ABSOLUTE_SECONDS, REFRESH_IDLE_SECONDS},
    store::{IssuedGrant, LiveCall, Redemption, Rotation, TokenStore, Transactions},
};
use crate::{private_postgres_store::PrivatePostgresStore, sqlite_store::SqliteStore};
use async_trait::async_trait;
use subtle::ConstantTimeEq;

#[derive(sqlx::FromRow)]
struct CodeRow {
    client_id: String,
    redirect_uri: String,
    code_challenge: String,
    account_id: String,
    runtime_id: String,
    can_write: i64,
    expires_at: i64,
    used_at: Option<i64>,
    grant_id: Option<String>,
}

#[derive(sqlx::FromRow)]
struct RefreshRow {
    grant_id: String,
    client_id: String,
    account_id: String,
    runtime_id: String,
    can_write: i64,
    absolute_expires_at: i64,
    revoked_at: Option<i64>,
    inactivity_expires_at: i64,
    used_at: Option<i64>,
}

/// The account and the computer may still be offered to this client.
const LIVE_TARGET: &str = "SELECT EXISTS(SELECT 1 FROM relay_devices d JOIN accounts a ON a.id=d.account_id WHERE d.account_id=$1 AND d.kind='runtime' AND d.id=$2 AND d.revoked_at IS NULL AND d.relay_enabled AND d.mcp_access IN ('read','full') AND a.revoked_at IS NULL)";
const INSERT_REFRESH: &str = "INSERT INTO external_oauth_refresh_tokens(token_hash,grant_id,issued_at,inactivity_expires_at) VALUES($1,$2,$3,$4)";

macro_rules! token_store {
    ($store:ty) => {
        #[async_trait]
        impl TokenStore for $store {
            async fn redeem_code(
                &self,
                redemption: Redemption<'_>,
            ) -> Result<Option<IssuedGrant>, sqlx::Error> {
                let mut tx = self.oauth_write().await?;
                let row: Option<CodeRow> = sqlx::query_as("SELECT client_id,redirect_uri,code_challenge,account_id,runtime_id,can_write,expires_at,used_at,grant_id FROM external_oauth_codes WHERE code_hash=$1")
                    .bind(redemption.code_hash)
                    .fetch_optional(&mut *tx).await?;
                let Some(code) = row else {
                    return Ok(None);
                };
                // Another client can neither use nor spoil the code.
                if code.client_id != redemption.client_id {
                    return Ok(None);
                }
                if code.used_at.is_some() {
                    if let Some(grant) = code.grant_id.as_deref() {
                        sqlx::query("UPDATE external_oauth_grants SET revoked_at=$1,revoke_reason='code_replay' WHERE id=$2 AND revoked_at IS NULL")
                            .bind(redemption.now).bind(grant)
                            .execute(&mut *tx).await?;
                        tx.commit().await?;
                    }
                    return Ok(None);
                }
                let matches = code.expires_at > redemption.now
                    && code.redirect_uri == redemption.redirect_uri
                    && bool::from(
                        code.code_challenge
                            .as_bytes()
                            .ct_eq(redemption.code_challenge.as_bytes()),
                    );
                let live: bool = sqlx::query_scalar(LIVE_TARGET)
                    .bind(&code.account_id).bind(&code.runtime_id)
                    .fetch_one(&mut *tx).await?;
                // One attempt per code, whatever its outcome.
                sqlx::query("UPDATE external_oauth_codes SET used_at=$1 WHERE code_hash=$2")
                    .bind(redemption.now).bind(redemption.code_hash)
                    .execute(&mut *tx).await?;
                if !matches || !live {
                    tx.commit().await?;
                    return Ok(None);
                }
                let grant = redemption.grant_id.to_string();
                sqlx::query("INSERT INTO external_oauth_grants(id,account_id,client_id,runtime_id,can_write,created_at,last_used_at,absolute_expires_at) VALUES($1,$2,$3,$4,$5,$6,$6,$7)")
                    .bind(&grant).bind(&code.account_id).bind(&code.client_id).bind(&code.runtime_id)
                    .bind(code.can_write).bind(redemption.now).bind(redemption.now + GRANT_ABSOLUTE_SECONDS)
                    .execute(&mut *tx).await?;
                sqlx::query(INSERT_REFRESH)
                    .bind(redemption.refresh_hash).bind(&grant).bind(redemption.now)
                    .bind(redemption.now + REFRESH_IDLE_SECONDS)
                    .execute(&mut *tx).await?;
                sqlx::query("UPDATE external_oauth_codes SET grant_id=$1 WHERE code_hash=$2")
                    .bind(&grant).bind(redemption.code_hash)
                    .execute(&mut *tx).await?;
                tx.commit().await?;
                Ok(Some(IssuedGrant {
                    grant_id: grant,
                    account_id: code.account_id,
                    runtime_id: code.runtime_id,
                    can_write: code.can_write,
                }))
            }

            async fn rotate_refresh(
                &self,
                rotation: Rotation<'_>,
            ) -> Result<Option<IssuedGrant>, sqlx::Error> {
                let mut tx = self.oauth_write().await?;
                let row: Option<RefreshRow> = sqlx::query_as("SELECT g.id AS grant_id,g.client_id,g.account_id,g.runtime_id,g.can_write,g.absolute_expires_at,g.revoked_at,t.inactivity_expires_at,t.used_at FROM external_oauth_refresh_tokens t JOIN external_oauth_grants g ON g.id=t.grant_id WHERE t.token_hash=$1")
                    .bind(rotation.old_hash)
                    .fetch_optional(&mut *tx).await?;
                let Some(row) = row else {
                    return Ok(None);
                };
                if row.client_id != rotation.client_id {
                    return Ok(None);
                }
                if row.used_at.is_some() {
                    sqlx::query("UPDATE external_oauth_grants SET revoked_at=$1,revoke_reason='refresh_replay' WHERE id=$2 AND revoked_at IS NULL")
                        .bind(rotation.now).bind(&row.grant_id)
                        .execute(&mut *tx).await?;
                    tx.commit().await?;
                    return Ok(None);
                }
                let live: bool = sqlx::query_scalar(LIVE_TARGET)
                    .bind(&row.account_id).bind(&row.runtime_id)
                    .fetch_one(&mut *tx).await?;
                if !live
                    || row.revoked_at.is_some()
                    || row.absolute_expires_at <= rotation.now
                    || row.inactivity_expires_at <= rotation.now
                    || (rotation.wants_write && row.can_write == 0)
                {
                    return Ok(None);
                }
                sqlx::query("UPDATE external_oauth_refresh_tokens SET used_at=$1 WHERE token_hash=$2")
                    .bind(rotation.now).bind(rotation.old_hash)
                    .execute(&mut *tx).await?;
                sqlx::query(INSERT_REFRESH)
                    .bind(rotation.new_hash).bind(&row.grant_id).bind(rotation.now)
                    .bind((rotation.now + REFRESH_IDLE_SECONDS).min(row.absolute_expires_at))
                    .execute(&mut *tx).await?;
                sqlx::query("UPDATE external_oauth_grants SET last_used_at=$1 WHERE id=$2")
                    .bind(rotation.now).bind(&row.grant_id)
                    .execute(&mut *tx).await?;
                tx.commit().await?;
                Ok(Some(IssuedGrant {
                    grant_id: row.grant_id,
                    account_id: row.account_id,
                    runtime_id: row.runtime_id,
                    can_write: row.can_write,
                }))
            }

            async fn grant_of_refresh(
                &self,
                token_hash: &[u8],
            ) -> Result<Option<String>, sqlx::Error> {
                sqlx::query_scalar("SELECT grant_id FROM external_oauth_refresh_tokens WHERE token_hash=$1")
                    .bind(token_hash)
                    .fetch_optional(self.pool()).await
            }

            async fn live_call(
                &self,
                grant: &str,
                account: &str,
                now: i64,
            ) -> Result<Option<LiveCall>, sqlx::Error> {
                sqlx::query_as("SELECT g.client_id,c.name AS client_name,g.runtime_id,g.can_write,d.mcp_access FROM external_oauth_grants g JOIN external_oauth_clients c ON c.id=g.client_id JOIN accounts a ON a.id=g.account_id JOIN relay_devices d ON d.account_id=g.account_id AND d.kind='runtime' AND d.id=g.runtime_id WHERE g.id=$1 AND g.account_id=$2 AND g.revoked_at IS NULL AND g.absolute_expires_at>$3 AND c.revoked_at IS NULL AND a.revoked_at IS NULL AND d.revoked_at IS NULL AND d.relay_enabled")
                    .bind(grant).bind(account).bind(now)
                    .fetch_optional(self.pool()).await
            }
        }
    };
}

token_store!(SqliteStore);
token_store!(PrivatePostgresStore);
