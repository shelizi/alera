//! Private PostgreSQL local credential repository. No passwords cross this boundary.
use super::{CredentialRepository, VerifiedCredential, ITERATIONS};
use crate::{error::ApiError, private_postgres_store::PrivatePostgresStore};
use async_trait::async_trait;
use uuid::Uuid;

#[async_trait]
impl CredentialRepository for PrivatePostgresStore {
    async fn insert(
        &self,
        account: Uuid,
        login: &str,
        salt: &[u8],
        hash: &[u8],
    ) -> anyhow::Result<()> {
        let now = chrono::Utc::now().timestamp();
        let mut tx = self.write().await?;
        sqlx::query("INSERT INTO accounts(id,primary_email,created_at) VALUES($1,$2,$3)")
            .bind(account.to_string())
            .bind(login)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO local_credentials(account_id,login,salt,password_hash,iterations,created_at) VALUES($1,$2,$3,$4,$5,$6)")
            .bind(account.to_string()).bind(login).bind(salt).bind(hash).bind(ITERATIONS as i32).bind(now).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    async fn find_live(&self, login: &str) -> Result<Option<VerifiedCredential>, ApiError> {
        Ok(sqlx::query_as("SELECT c.account_id AS account,c.salt,c.password_hash AS hash FROM local_credentials c JOIN accounts a ON a.id=c.account_id WHERE c.login=$1 AND a.revoked_at IS NULL")
            .bind(login).fetch_optional(self.pool()).await?)
    }
    async fn has_live(&self) -> anyhow::Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM local_credentials c JOIN accounts a ON a.id=c.account_id WHERE a.revoked_at IS NULL)")
            .fetch_one(self.pool()).await?)
    }
}
