//! PostgreSQL local credential repository. This only provides persistence;
//! the hosted router deliberately has no local password login endpoint.
use super::{CredentialRepository, VerifiedCredential, ITERATIONS};
use crate::error::ApiError;
use async_trait::async_trait;
use sqlx::PgPool;
use uuid::Uuid;

#[async_trait]
impl CredentialRepository for PgPool {
    async fn insert(
        &self,
        account: Uuid,
        login: &str,
        salt: &[u8],
        hash: &[u8],
    ) -> anyhow::Result<()> {
        let now = chrono::Utc::now();
        let mut tx = self.begin().await?;
        sqlx::query("INSERT INTO accounts(id,primary_email,created_at,updated_at,last_seen_at) VALUES($1,$2,$3,$3,$3)")
            .bind(account).bind(login).bind(now).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO local_credentials(account_id,login,salt,password_hash,iterations,created_at) VALUES($1,$2,$3,$4,$5,$6)")
            .bind(account).bind(login).bind(salt).bind(hash).bind(ITERATIONS as i32).bind(now).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    async fn find_live(&self, login: &str) -> Result<Option<VerifiedCredential>, ApiError> {
        Ok(sqlx::query_as("SELECT c.account_id::text AS account,c.salt,c.password_hash AS hash FROM local_credentials c JOIN accounts a ON a.id=c.account_id WHERE c.login=$1 AND a.banned_at IS NULL AND a.deleted_at IS NULL")
            .bind(login).fetch_optional(self).await?)
    }
    async fn has_live(&self) -> anyhow::Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM local_credentials c JOIN accounts a ON a.id=c.account_id WHERE a.banned_at IS NULL AND a.deleted_at IS NULL)")
            .fetch_one(self).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_credentials::{add, authenticate, has_live_accounts, LOGIN_FIXTURE_LOCK};
    use sqlx::postgres::PgPoolOptions;

    #[tokio::test]
    #[ignore = "requires TEST_DATABASE_URL pointing to an isolated PostgreSQL database"]
    async fn postgres_local_credentials_use_shared_password_policy() -> anyhow::Result<()> {
        let _fixture = LOGIN_FIXTURE_LOCK.lock().await;
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .connect(&std::env::var("TEST_DATABASE_URL")?)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        let login = format!("{}@example.test", Uuid::new_v4());
        let password = "fixture local passphrase 2026";
        let account = add(&pool, &login, password.into()).await?;
        assert!(has_live_accounts(&pool).await?);
        let verified = authenticate(&pool, &login.to_ascii_uppercase(), password.into()).await?;
        assert_eq!(verified.account, account.to_string());
        let stored: (Vec<u8>, Vec<u8>, i32) = sqlx::query_as(
            "SELECT salt,password_hash,iterations FROM local_credentials WHERE account_id=$1",
        )
        .bind(account)
        .fetch_one(&pool)
        .await?;
        assert_eq!(stored.0, verified.salt);
        assert_eq!(stored.1, verified.hash);
        assert_eq!(stored.2, 600_000);
        assert_ne!(stored.1, password.as_bytes());
        assert!(add(&pool, &login.to_ascii_uppercase(), password.into())
            .await
            .is_err());
        let accounts: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM accounts WHERE primary_email=$1")
                .bind(&login)
                .fetch_one(&pool)
                .await?;
        assert_eq!(accounts, 1);
        let identities: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM account_identities WHERE account_id=$1")
                .bind(account)
                .fetch_one(&pool)
                .await?;
        assert_eq!(identities, 0);
        assert!(
            authenticate(&pool, &login, "incorrect fixture password".into())
                .await
                .is_err()
        );
        sqlx::query("UPDATE accounts SET banned_at=now() WHERE id=$1")
            .bind(account)
            .execute(&pool)
            .await?;
        assert!(authenticate(&pool, &login, password.into()).await.is_err());
        sqlx::query("DELETE FROM accounts WHERE id=$1")
            .bind(account)
            .execute(&pool)
            .await?;
        let remaining: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM local_credentials WHERE account_id=$1")
                .bind(account)
                .fetch_one(&pool)
                .await?;
        assert_eq!(remaining, 0);
        pool.close().await;
        Ok(())
    }
}
