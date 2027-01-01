//! Clients and grants as the operator and the account owner see them.
use super::store::{ClientRow, ClientStore, GrantRow, Transactions};
use crate::{private_postgres_store::PrivatePostgresStore, sqlite_store::SqliteStore};
use async_trait::async_trait;

const CLIENT: &str =
    "SELECT id,name,secret_hash,redirect_uris,created_at,revoked_at FROM external_oauth_clients";
const GRANT: &str = "SELECT g.id,g.account_id,c.name AS client_name,g.runtime_id,g.can_write,g.created_at,g.last_used_at FROM external_oauth_grants g JOIN external_oauth_clients c ON c.id=g.client_id";

macro_rules! client_store {
    ($store:ty) => {
        #[async_trait]
        impl ClientStore for $store {
            async fn insert_client(
                &self,
                id: &str,
                name: &str,
                secret_hash: &[u8],
                redirect_uris: &str,
                now: i64,
            ) -> Result<(), sqlx::Error> {
                let mut tx = self.oauth_write().await?;
                sqlx::query("INSERT INTO external_oauth_clients(id,name,secret_hash,redirect_uris,created_at) VALUES($1,$2,$3,$4,$5)")
                    .bind(id).bind(name).bind(secret_hash).bind(redirect_uris).bind(now)
                    .execute(&mut *tx).await?;
                tx.commit().await
            }

            async fn client(&self, id: &str) -> Result<Option<ClientRow>, sqlx::Error> {
                sqlx::query_as(sqlx::AssertSqlSafe(format!("{CLIENT} WHERE id=$1")))
                    .bind(id)
                    .fetch_optional(self.pool())
                    .await
            }

            async fn clients(&self) -> Result<Vec<ClientRow>, sqlx::Error> {
                sqlx::query_as(sqlx::AssertSqlSafe(format!("{CLIENT} ORDER BY created_at,id")))
                    .fetch_all(self.pool())
                    .await
            }

            async fn revoke_client(&self, id: &str, now: i64) -> Result<bool, sqlx::Error> {
                let mut tx = self.oauth_write().await?;
                let changed = sqlx::query("UPDATE external_oauth_clients SET revoked_at=$1 WHERE id=$2 AND revoked_at IS NULL")
                    .bind(now).bind(id).execute(&mut *tx).await?.rows_affected();
                sqlx::query("UPDATE external_oauth_grants SET revoked_at=$1,revoke_reason='client_revoked' WHERE client_id=$2 AND revoked_at IS NULL")
                    .bind(now).bind(id).execute(&mut *tx).await?;
                sqlx::query("DELETE FROM external_oauth_codes WHERE client_id=$1")
                    .bind(id).execute(&mut *tx).await?;
                sqlx::query("DELETE FROM external_oauth_requests WHERE client_id=$1")
                    .bind(id).execute(&mut *tx).await?;
                tx.commit().await?;
                Ok(changed == 1)
            }

            async fn account_grants(&self, account: &str) -> Result<Vec<GrantRow>, sqlx::Error> {
                sqlx::query_as(sqlx::AssertSqlSafe(format!("{GRANT} WHERE g.account_id=$1 AND g.revoked_at IS NULL ORDER BY g.created_at DESC,g.id LIMIT 50")))
                    .bind(account)
                    .fetch_all(self.pool())
                    .await
            }

            async fn revoke_external_grant(
                &self,
                grant: &str,
                account: Option<&str>,
                client: Option<&str>,
                reason: &str,
                now: i64,
            ) -> Result<bool, sqlx::Error> {
                let mut tx = self.oauth_write().await?;
                let changed = sqlx::query("UPDATE external_oauth_grants SET revoked_at=$1,revoke_reason=$2 WHERE id=$3 AND revoked_at IS NULL AND account_id=COALESCE($4,account_id) AND client_id=COALESCE($5,client_id)")
                    .bind(now).bind(reason).bind(grant).bind(account).bind(client)
                    .execute(&mut *tx).await?.rows_affected();
                tx.commit().await?;
                Ok(changed == 1)
            }

            async fn pending_revocations(&self) -> Result<Vec<GrantRow>, sqlx::Error> {
                sqlx::query_as(sqlx::AssertSqlSafe(format!("{GRANT} WHERE g.revoked_at IS NOT NULL AND g.notified_at IS NULL ORDER BY g.revoked_at,g.id LIMIT 512")))
                    .fetch_all(self.pool())
                    .await
            }

            async fn mark_notified(&self, grant: &str, now: i64) -> Result<(), sqlx::Error> {
                let mut tx = self.oauth_write().await?;
                sqlx::query("UPDATE external_oauth_grants SET notified_at=$1 WHERE id=$2")
                    .bind(now).bind(grant).execute(&mut *tx).await?;
                tx.commit().await
            }
        }
    };
}

client_store!(SqliteStore);
client_store!(PrivatePostgresStore);
