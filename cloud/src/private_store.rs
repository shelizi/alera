//! Private operator repository and deployment lifecycle. Both engines
//! implement the same management commands without exposing admin HTTP.
use crate::{
    auth::TokenService, database::DatabaseDriver, local_credentials::CredentialRepository,
    mcp_relay::McpAccess, mobile_relay::Role, oauth::OAuthProviderRegistry,
    private_postgres_store::PrivatePostgresStore, sqlite_store::SqliteStore,
};
use async_trait::async_trait;
use axum::Router;
use tokio::task::JoinHandle;
use url::Url;
use uuid::Uuid;

pub(super) type AccountRow = (String, String, Option<i64>);
pub(super) type DeviceRow = (
    String,
    String,
    String,
    Option<Vec<u8>>,
    Option<i32>,
    bool,
    String,
    Option<i64>,
);

#[async_trait]
pub(super) trait PrivateStore: CredentialRepository + Clone + Send + Sync + 'static {
    fn driver(&self) -> DatabaseDriver;
    async fn add_identity_account(
        &self,
        id: Uuid,
        email: &str,
        provider: &str,
        subject: &str,
    ) -> anyhow::Result<()>;
    async fn link(&self, account: Uuid, provider: &str, subject: &str) -> anyhow::Result<()>;
    async fn accounts(&self) -> anyhow::Result<Vec<AccountRow>>;
    async fn devices(&self, account: Uuid) -> anyhow::Result<Vec<DeviceRow>>;
    async fn set_device_policy(
        &self,
        account: Uuid,
        role: Role,
        id: &str,
        enabled: bool,
        mcp: McpAccess,
    ) -> anyhow::Result<()>;
    async fn revoke_device_checked(
        &self,
        account: Uuid,
        role: Role,
        id: &str,
    ) -> anyhow::Result<()>;
    async fn revoke_account_checked(&self, account: Uuid) -> anyhow::Result<()>;
    fn router(
        &self,
        tokens: TokenService,
        oauth: OAuthProviderRegistry,
        relay: Url,
        trust: bool,
    ) -> anyhow::Result<Router>;
    async fn cleanup(&self) -> anyhow::Result<()>;
    fn spawn_cleanup(&self) -> JoinHandle<()>;
    async fn close_store(&self);
}
fn kind(role: Role) -> &'static str {
    match role {
        Role::Runtime => "runtime",
        Role::Mobile => "mobile",
    }
}

#[async_trait]
impl PrivateStore for SqliteStore {
    fn driver(&self) -> DatabaseDriver {
        DatabaseDriver::Sqlite
    }
    async fn add_identity_account(
        &self,
        id: Uuid,
        email: &str,
        provider: &str,
        subject: &str,
    ) -> anyhow::Result<()> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("INSERT INTO accounts(id,primary_email,created_at) VALUES(?,?,?)")
            .bind(id.to_string())
            .bind(email)
            .bind(chrono::Utc::now().timestamp())
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO account_identities(provider,provider_user_id,account_id) VALUES(?,?,?)",
        )
        .bind(provider)
        .bind(subject)
        .bind(id.to_string())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
    async fn link(&self, account: Uuid, provider: &str, subject: &str) -> anyhow::Result<()> {
        self.link_identity(account, provider, subject).await?;
        Ok(())
    }
    async fn accounts(&self) -> anyhow::Result<Vec<AccountRow>> {
        Ok(sqlx::query_as(
            "SELECT id,primary_email,revoked_at FROM accounts ORDER BY created_at,id",
        )
        .fetch_all(self.pool())
        .await?)
    }
    async fn devices(&self, account: Uuid) -> anyhow::Result<Vec<DeviceRow>> {
        Ok(sqlx::query_as("SELECT kind,id,name,public_key,key_version,relay_enabled,mcp_access,revoked_at FROM relay_devices WHERE account_id=? ORDER BY kind,id").bind(account.to_string()).fetch_all(self.pool()).await?)
    }
    async fn set_device_policy(
        &self,
        account: Uuid,
        role: Role,
        id: &str,
        enabled: bool,
        mcp: McpAccess,
    ) -> anyhow::Result<()> {
        self.set_policy(account, role, id, enabled, mcp).await?;
        Ok(())
    }
    async fn revoke_device_checked(
        &self,
        account: Uuid,
        role: Role,
        id: &str,
    ) -> anyhow::Result<()> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM relay_devices WHERE account_id=? AND kind=? AND id=?)",
        )
        .bind(account.to_string())
        .bind(kind(role))
        .bind(id)
        .fetch_one(self.pool())
        .await?;
        anyhow::ensure!(exists, "device not found");
        self.revoke_device(account, role, id).await?;
        Ok(())
    }
    async fn revoke_account_checked(&self, account: Uuid) -> anyhow::Result<()> {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM accounts WHERE id=?)")
            .bind(account.to_string())
            .fetch_one(self.pool())
            .await?;
        anyhow::ensure!(exists, "account not found");
        self.revoke_account(account).await?;
        Ok(())
    }
    fn router(
        &self,
        tokens: TokenService,
        oauth: OAuthProviderRegistry,
        relay: Url,
        trust: bool,
    ) -> anyhow::Result<Router> {
        crate::sqlite_api::router(self.clone(), tokens, oauth, relay, trust)
    }
    async fn cleanup(&self) -> anyhow::Result<()> {
        crate::private_maintenance::run_once(self, chrono::Utc::now().timestamp()).await?;
        Ok(())
    }
    fn spawn_cleanup(&self) -> JoinHandle<()> {
        crate::private_maintenance::spawn(self.clone())
    }
    async fn close_store(&self) {
        self.close().await
    }
}

#[async_trait]
impl PrivateStore for PrivatePostgresStore {
    fn driver(&self) -> DatabaseDriver {
        DatabaseDriver::Postgres
    }
    async fn add_identity_account(
        &self,
        id: Uuid,
        email: &str,
        provider: &str,
        subject: &str,
    ) -> anyhow::Result<()> {
        let mut tx = self.write().await?;
        sqlx::query("INSERT INTO accounts(id,primary_email,created_at) VALUES($1,$2,$3)")
            .bind(id.to_string())
            .bind(email)
            .bind(chrono::Utc::now().timestamp())
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO account_identities(provider,provider_user_id,account_id) VALUES($1,$2,$3)",
        )
        .bind(provider)
        .bind(subject)
        .bind(id.to_string())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
    async fn link(&self, account: Uuid, provider: &str, subject: &str) -> anyhow::Result<()> {
        self.link_identity(account, provider, subject).await?;
        Ok(())
    }
    async fn accounts(&self) -> anyhow::Result<Vec<AccountRow>> {
        Ok(sqlx::query_as(
            "SELECT id,primary_email,revoked_at FROM accounts ORDER BY created_at,id",
        )
        .fetch_all(self.pool())
        .await?)
    }
    async fn devices(&self, account: Uuid) -> anyhow::Result<Vec<DeviceRow>> {
        Ok(sqlx::query_as("SELECT kind,id,name,public_key,key_version,relay_enabled,mcp_access,revoked_at FROM relay_devices WHERE account_id=$1 ORDER BY kind,id").bind(account.to_string()).fetch_all(self.pool()).await?)
    }
    async fn set_device_policy(
        &self,
        account: Uuid,
        role: Role,
        id: &str,
        enabled: bool,
        mcp: McpAccess,
    ) -> anyhow::Result<()> {
        self.set_policy(account, role, id, enabled, mcp).await?;
        Ok(())
    }
    async fn revoke_device_checked(
        &self,
        account: Uuid,
        role: Role,
        id: &str,
    ) -> anyhow::Result<()> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM relay_devices WHERE account_id=$1 AND kind=$2 AND id=$3)",
        )
        .bind(account.to_string())
        .bind(kind(role))
        .bind(id)
        .fetch_one(self.pool())
        .await?;
        anyhow::ensure!(exists, "device not found");
        self.revoke_device(account, role, id).await?;
        Ok(())
    }
    async fn revoke_account_checked(&self, account: Uuid) -> anyhow::Result<()> {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM accounts WHERE id=$1)")
            .bind(account.to_string())
            .fetch_one(self.pool())
            .await?;
        anyhow::ensure!(exists, "account not found");
        self.revoke_account(account).await?;
        Ok(())
    }
    fn router(
        &self,
        tokens: TokenService,
        oauth: OAuthProviderRegistry,
        relay: Url,
        trust: bool,
    ) -> anyhow::Result<Router> {
        crate::private_postgres_api::router(self.clone(), tokens, oauth, relay, trust)
    }
    async fn cleanup(&self) -> anyhow::Result<()> {
        crate::private_postgres_maintenance::run_once(self, chrono::Utc::now().timestamp()).await?;
        Ok(())
    }
    fn spawn_cleanup(&self) -> JoinHandle<()> {
        crate::private_postgres_maintenance::spawn(self.clone())
    }
    async fn close_store(&self) {
        self.close().await
    }
}
