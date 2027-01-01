//! The authorization request from its start to the code.
use super::{
    policy::CODE_SECONDS,
    store::{Approval, DeviceChoice, FlowStore, PendingRequest, Transactions},
};
use crate::{private_postgres_store::PrivatePostgresStore, sqlite_store::SqliteStore};
use async_trait::async_trait;

const REQUEST: &str = "SELECT ticket_hash,browser_hash,csrf_hash,client_id,redirect_uri,client_state,code_challenge,write_requested,account_id,provider,provider_nonce,created_at,expires_at FROM external_oauth_requests";
/// Requests need no sign-in, so the oldest give way instead of filling storage,
/// and those nobody signed in to go first. The cap is above what admission lets
/// all strangers start within one lifetime.
const MAX_REQUESTS: i64 = 8192;

macro_rules! flow_store {
    ($store:ty) => {
        #[async_trait]
        impl FlowStore for $store {
            async fn insert_request(&self, request: &PendingRequest) -> Result<(), sqlx::Error> {
                let mut tx = self.oauth_write().await?;
                sqlx::query("DELETE FROM external_oauth_requests WHERE expires_at<=$1")
                    .bind(request.created_at).execute(&mut *tx).await?;
                let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM external_oauth_requests")
                    .fetch_one(&mut *tx).await?;
                if count >= MAX_REQUESTS {
                    sqlx::query("DELETE FROM external_oauth_requests WHERE ticket_hash IN (SELECT ticket_hash FROM external_oauth_requests ORDER BY account_id IS NOT NULL, created_at LIMIT $1)")
                        .bind(count - MAX_REQUESTS + 1).execute(&mut *tx).await?;
                }
                sqlx::query("INSERT INTO external_oauth_requests(ticket_hash,browser_hash,csrf_hash,client_id,redirect_uri,client_state,code_challenge,write_requested,created_at,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)")
                    .bind(&request.ticket_hash[..]).bind(&request.browser_hash[..]).bind(&request.csrf_hash[..])
                    .bind(&request.client_id).bind(&request.redirect_uri).bind(request.client_state.as_deref())
                    .bind(&request.code_challenge).bind(request.write_requested)
                    .bind(request.created_at).bind(request.expires_at)
                    .execute(&mut *tx).await?;
                tx.commit().await
            }

            async fn request(
                &self,
                ticket_hash: &[u8],
                now: i64,
            ) -> Result<Option<PendingRequest>, sqlx::Error> {
                sqlx::query_as(sqlx::AssertSqlSafe(format!("{REQUEST} WHERE ticket_hash=$1 AND expires_at>$2")))
                    .bind(ticket_hash)
                    .bind(now)
                    .fetch_optional(self.pool())
                    .await
            }

            async fn bind_account(
                &self,
                ticket_hash: &[u8],
                account: &str,
                csrf_hash: &[u8],
            ) -> Result<bool, sqlx::Error> {
                let mut tx = self.oauth_write().await?;
                let changed = sqlx::query("UPDATE external_oauth_requests SET account_id=$1,csrf_hash=$2,provider=NULL,provider_nonce=NULL WHERE ticket_hash=$3 AND account_id IS NULL")
                    .bind(account).bind(csrf_hash).bind(ticket_hash)
                    .execute(&mut *tx).await?.rows_affected();
                tx.commit().await?;
                Ok(changed == 1)
            }

            async fn start_federation(
                &self,
                ticket_hash: &[u8],
                provider: &str,
                nonce: Option<&str>,
            ) -> Result<(), sqlx::Error> {
                let mut tx = self.oauth_write().await?;
                sqlx::query("UPDATE external_oauth_requests SET provider=$1,provider_nonce=$2 WHERE ticket_hash=$3 AND account_id IS NULL")
                    .bind(provider).bind(nonce).bind(ticket_hash)
                    .execute(&mut *tx).await?;
                tx.commit().await
            }

            async fn delete_request(&self, ticket_hash: &[u8]) -> Result<bool, sqlx::Error> {
                let mut tx = self.oauth_write().await?;
                let changed = sqlx::query("DELETE FROM external_oauth_requests WHERE ticket_hash=$1")
                    .bind(ticket_hash).execute(&mut *tx).await?.rows_affected();
                tx.commit().await?;
                Ok(changed == 1)
            }

            async fn linked_account(
                &self,
                provider: &str,
                subject: &str,
            ) -> Result<Option<String>, sqlx::Error> {
                sqlx::query_scalar("SELECT a.id FROM accounts a JOIN account_identities i ON i.account_id=a.id WHERE i.provider=$1 AND i.provider_user_id=$2 AND a.revoked_at IS NULL")
                    .bind(provider).bind(subject)
                    .fetch_optional(self.pool()).await
            }

            async fn account_email(&self, account: &str) -> Result<Option<String>, sqlx::Error> {
                sqlx::query_scalar("SELECT primary_email FROM accounts WHERE id=$1 AND revoked_at IS NULL")
                    .bind(account)
                    .fetch_optional(self.pool()).await
            }

            async fn computers(&self, account: &str) -> Result<Vec<DeviceChoice>, sqlx::Error> {
                sqlx::query_as("SELECT id,name,mcp_access FROM relay_devices WHERE account_id=$1 AND kind='runtime' AND revoked_at IS NULL AND relay_enabled AND mcp_access IN ('read','full') ORDER BY name,id")
                    .bind(account)
                    .fetch_all(self.pool()).await
            }

            async fn approve(&self, approval: Approval<'_>) -> Result<bool, sqlx::Error> {
                let mut tx = self.oauth_write().await?;
                let request: Option<PendingRequest> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{REQUEST} WHERE ticket_hash=$1 AND expires_at>$2")))
                    .bind(approval.ticket_hash).bind(approval.now)
                    .fetch_optional(&mut *tx).await?;
                let Some(request) = request else {
                    return Ok(false);
                };
                let Some(account) = request.account_id.as_deref() else {
                    return Ok(false);
                };
                // Checked again here: the page may be older than a change.
                let access: Option<String> = sqlx::query_scalar("SELECT d.mcp_access FROM relay_devices d JOIN accounts a ON a.id=d.account_id WHERE d.account_id=$1 AND d.kind='runtime' AND d.id=$2 AND d.revoked_at IS NULL AND d.relay_enabled AND a.revoked_at IS NULL")
                    .bind(account).bind(approval.runtime_id)
                    .fetch_optional(&mut *tx).await?;
                let allowed = match access.as_deref() {
                    Some("full") => true,
                    Some("read") => !approval.write,
                    _ => false,
                };
                if !allowed {
                    return Ok(false);
                }
                sqlx::query("DELETE FROM external_oauth_requests WHERE ticket_hash=$1")
                    .bind(approval.ticket_hash).execute(&mut *tx).await?;
                sqlx::query("INSERT INTO external_oauth_codes(code_hash,client_id,redirect_uri,code_challenge,account_id,runtime_id,can_write,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
                    .bind(approval.code_hash).bind(&request.client_id).bind(&request.redirect_uri)
                    .bind(&request.code_challenge).bind(account).bind(approval.runtime_id)
                    .bind(i64::from(approval.write)).bind(approval.now + CODE_SECONDS)
                    .execute(&mut *tx).await?;
                tx.commit().await?;
                Ok(true)
            }
        }
    };
}

flow_store!(SqliteStore);
flow_store!(PrivatePostgresStore);
