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

#[derive(Debug, serde::Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub(super) struct Overview {
    pub schema_version: i64,
    pub accounts: i64,
    pub active_accounts: i64,
    pub runtimes: i64,
    pub mobiles: i64,
    pub relay_enabled_devices: i64,
    pub devices_without_key: i64,
    pub devices_awaiting_approval_or_disabled: i64,
    pub revoked_devices: i64,
    pub mcp_read_runtimes: i64,
    pub mcp_full_runtimes: i64,
    pub live_login_families: i64,
    pub configuration_revisions: i64,
    pub bots_configuration_revisions: i64,
}

// One statement gives a consistent persisted view, not a socket count.
macro_rules! overview_sql {
    ($clock:literal) => {
        concat!(
            "WITH clock(now) AS (VALUES (", $clock, ")), ",
            "live_devices AS (SELECT d.* FROM relay_devices d JOIN accounts a ON a.id=d.account_id ",
            "WHERE d.revoked_at IS NULL AND a.revoked_at IS NULL) ",
            "SELECT ",
            "(SELECT MAX(version) FROM _sqlx_migrations WHERE success) AS schema_version,",
            "(SELECT COUNT(*) FROM accounts) AS accounts,",
            "(SELECT COUNT(*) FROM accounts WHERE revoked_at IS NULL) AS active_accounts,",
            "(SELECT COUNT(*) FROM live_devices WHERE kind='runtime') AS runtimes,",
            "(SELECT COUNT(*) FROM live_devices WHERE kind='mobile') AS mobiles,",
            "(SELECT COUNT(*) FROM live_devices WHERE relay_enabled) AS relay_enabled_devices,",
            "(SELECT COUNT(*) FROM live_devices WHERE public_key IS NULL) AS devices_without_key,",
            "(SELECT COUNT(*) FROM live_devices WHERE public_key IS NOT NULL AND NOT relay_enabled) AS devices_awaiting_approval_or_disabled,",
            "(SELECT COUNT(*) FROM relay_devices d JOIN accounts a ON a.id=d.account_id WHERE d.revoked_at IS NOT NULL OR a.revoked_at IS NOT NULL) AS revoked_devices,",
            "(SELECT COUNT(*) FROM live_devices WHERE kind='runtime' AND relay_enabled AND mcp_access='read') AS mcp_read_runtimes,",
            "(SELECT COUNT(*) FROM live_devices WHERE kind='runtime' AND relay_enabled AND mcp_access='full') AS mcp_full_runtimes,",
            "(SELECT COUNT(*) FROM refresh_token_families f JOIN live_devices d ON d.account_id=f.account_id AND d.kind=f.client_kind AND d.id=f.client_id CROSS JOIN clock ",
            "WHERE f.revoked_at IS NULL AND f.absolute_expires_at>clock.now AND EXISTS(SELECT 1 FROM refresh_tokens t WHERE t.family_id=f.id AND t.used_at IS NULL AND t.inactivity_expires_at>clock.now)) AS live_login_families,",
            "(SELECT COUNT(*) FROM configuration_revisions) AS configuration_revisions,",
            "(SELECT COUNT(*) FROM bots_configuration_revisions) AS bots_configuration_revisions"
        )
    };
}

pub(super) async fn sqlite_overview(
    connection: &mut sqlx::SqliteConnection,
    now: i64,
) -> anyhow::Result<Overview> {
    Ok(sqlx::query_as(overview_sql!("?"))
        .bind(now)
        .fetch_one(connection)
        .await?)
}

#[async_trait]
pub(super) trait PrivateStore:
    CredentialRepository
    + crate::external_oauth::OAuthStore
    + super::migration::MigrationSource
    + Clone
    + Send
    + Sync
    + 'static
{
    fn driver(&self) -> DatabaseDriver;
    async fn overview(&self, now: i64) -> anyhow::Result<Overview>;
    async fn set_reviewed_policy(
        &self,
        account: Uuid,
        reviewed: &DeviceRow,
        enabled: bool,
        mcp: McpAccess,
    ) -> anyhow::Result<()>;
    async fn add_identity_account(
        &self,
        id: Uuid,
        email: &str,
        provider: &str,
        subject: &str,
    ) -> anyhow::Result<()>;
    async fn link(&self, account: Uuid, provider: &str, subject: &str) -> anyhow::Result<()>;
    async fn accounts(&self) -> anyhow::Result<Vec<AccountRow>>;
    async fn local_accounts(&self) -> anyhow::Result<Vec<String>>;
    async fn reset_local_password(
        &self,
        account: Uuid,
        salt: &[u8],
        hash: &[u8],
    ) -> anyhow::Result<()>;
    async fn device_login_counts(
        &self,
        account: Uuid,
        now: i64,
    ) -> anyhow::Result<Vec<(String, String, i64)>>;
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
    /// Forgets every device key and approval of the account, so the next desktop
    /// that connects becomes its first approved one again.
    async fn reset_device_approvals(&self, account: Uuid) -> anyhow::Result<()>;
    fn router(
        &self,
        tokens: TokenService,
        oauth: OAuthProviderRegistry,
        relay: Url,
        trust: bool,
        monitor: crate::mcp_websocket::RelayMonitor,
        external: Option<crate::external_oauth::ExternalSettings>,
    ) -> anyhow::Result<Router>;
    async fn cleanup(&self) -> anyhow::Result<()>;
    fn spawn_cleanup(&self) -> JoinHandle<()>;
    async fn close_store(&self);
}
fn kind(role: Role) -> &'static str {
    match role {
        Role::Runtime | Role::Host => "runtime",
        Role::Mobile => "mobile",
    }
}

fn reviewed_policy(
    reviewed: &DeviceRow,
    enabled: bool,
    mcp: McpAccess,
) -> anyhow::Result<(&[u8], i32, &'static str)> {
    let role = super::role(&reviewed.0)?;
    anyhow::ensure!(
        super::valid(&reviewed.1, 128) && reviewed.7.is_none(),
        "device is unavailable"
    );
    anyhow::ensure!(
        (role != Role::Mobile && enabled) || mcp == McpAccess::Off,
        "invalid device policy"
    );
    let key = reviewed
        .3
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("device has no registered key"))?;
    let version = reviewed
        .4
        .ok_or_else(|| anyhow::anyhow!("device has no key version"))?;
    anyhow::ensure!(key.len() == 32 && version > 0, "invalid device key");
    let access = match mcp {
        McpAccess::Off => "off",
        McpAccess::Read => "read",
        McpAccess::Full => "full",
    };
    Ok((key, version, access))
}

#[async_trait]
impl PrivateStore for SqliteStore {
    async fn local_accounts(&self) -> anyhow::Result<Vec<String>> {
        Ok(
            sqlx::query_scalar("SELECT account_id FROM local_credentials")
                .fetch_all(self.pool())
                .await?,
        )
    }
    async fn reset_local_password(
        &self,
        account: Uuid,
        salt: &[u8],
        hash: &[u8],
    ) -> anyhow::Result<()> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let now = chrono::Utc::now().timestamp();
        let updated=sqlx::query("UPDATE local_credentials SET salt=?,password_hash=? WHERE account_id=? AND EXISTS(SELECT 1 FROM accounts WHERE id=local_credentials.account_id AND revoked_at IS NULL)")
            .bind(salt).bind(hash).bind(account.to_string()).execute(&mut *tx).await?;
        anyhow::ensure!(
            updated.rows_affected() == 1,
            "active local credential not found"
        );
        sqlx::query("UPDATE refresh_token_families SET revoked_at=? WHERE account_id=? AND revoked_at IS NULL").bind(now).bind(account.to_string()).execute(&mut *tx).await?;
        sqlx::query("UPDATE external_oauth_grants SET revoked_at=?,revoke_reason='password_reset' WHERE account_id=? AND revoked_at IS NULL").bind(now).bind(account.to_string()).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM external_oauth_codes WHERE account_id=?")
            .bind(account.to_string())
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM external_oauth_requests WHERE account_id=?")
            .bind(account.to_string())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
    async fn device_login_counts(
        &self,
        account: Uuid,
        now: i64,
    ) -> anyhow::Result<Vec<(String, String, i64)>> {
        Ok(sqlx::query_as("SELECT f.client_kind,f.client_id,COUNT(*) FROM refresh_token_families f JOIN accounts a ON a.id=f.account_id JOIN relay_devices d ON d.account_id=f.account_id AND d.kind=f.client_kind AND d.id=f.client_id WHERE f.account_id=? AND a.revoked_at IS NULL AND d.revoked_at IS NULL AND f.revoked_at IS NULL AND f.absolute_expires_at>? AND EXISTS(SELECT 1 FROM refresh_tokens t WHERE t.family_id=f.id AND t.used_at IS NULL AND t.inactivity_expires_at>?) GROUP BY f.client_kind,f.client_id").bind(account.to_string()).bind(now).bind(now).fetch_all(self.pool()).await?)
    }
    fn driver(&self) -> DatabaseDriver {
        DatabaseDriver::Sqlite
    }
    async fn overview(&self, now: i64) -> anyhow::Result<Overview> {
        Ok(sqlx::query_as(overview_sql!("?"))
            .bind(now)
            .fetch_one(self.pool())
            .await?)
    }
    async fn set_reviewed_policy(
        &self,
        account: Uuid,
        reviewed: &DeviceRow,
        enabled: bool,
        mcp: McpAccess,
    ) -> anyhow::Result<()> {
        let (key, version, access) = reviewed_policy(reviewed, enabled, mcp)?;
        let result = sqlx::query("UPDATE relay_devices SET relay_enabled=?,mcp_access=?,updated_at=? WHERE account_id=? AND kind=? AND id=? AND revoked_at IS NULL AND public_key=? AND key_version=? AND relay_enabled=? AND mcp_access=? AND EXISTS(SELECT 1 FROM accounts WHERE id=relay_devices.account_id AND revoked_at IS NULL)")
            .bind(enabled).bind(access).bind(chrono::Utc::now().timestamp())
            .bind(account.to_string()).bind(&reviewed.0).bind(&reviewed.1)
            .bind(key).bind(version).bind(reviewed.5).bind(&reviewed.6)
            .execute(self.pool()).await?;
        anyhow::ensure!(
            result.rows_affected() == 1,
            "device changed; refresh and review again"
        );
        Ok(())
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
    async fn reset_device_approvals(&self, account: Uuid) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.forget_device_keys(account).await?,
            "account has no devices"
        );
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
        monitor: crate::mcp_websocket::RelayMonitor,
        external: Option<crate::external_oauth::ExternalSettings>,
    ) -> anyhow::Result<Router> {
        crate::sqlite_api::router(self.clone(), tokens, oauth, relay, trust, monitor, external)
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
    async fn local_accounts(&self) -> anyhow::Result<Vec<String>> {
        Ok(
            sqlx::query_scalar("SELECT account_id FROM local_credentials")
                .fetch_all(self.pool())
                .await?,
        )
    }
    async fn reset_local_password(
        &self,
        account: Uuid,
        salt: &[u8],
        hash: &[u8],
    ) -> anyhow::Result<()> {
        let mut tx = self.write().await?;
        let now = chrono::Utc::now().timestamp();
        let updated=sqlx::query("UPDATE local_credentials SET salt=$1,password_hash=$2 WHERE account_id=$3 AND EXISTS(SELECT 1 FROM accounts WHERE id=local_credentials.account_id AND revoked_at IS NULL)")
            .bind(salt).bind(hash).bind(account.to_string()).execute(&mut *tx).await?;
        anyhow::ensure!(
            updated.rows_affected() == 1,
            "active local credential not found"
        );
        sqlx::query("UPDATE refresh_token_families SET revoked_at=$1 WHERE account_id=$2 AND revoked_at IS NULL").bind(now).bind(account.to_string()).execute(&mut *tx).await?;
        sqlx::query("UPDATE external_oauth_grants SET revoked_at=$1,revoke_reason='password_reset' WHERE account_id=$2 AND revoked_at IS NULL").bind(now).bind(account.to_string()).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM external_oauth_codes WHERE account_id=$1")
            .bind(account.to_string())
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM external_oauth_requests WHERE account_id=$1")
            .bind(account.to_string())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }
    async fn device_login_counts(
        &self,
        account: Uuid,
        now: i64,
    ) -> anyhow::Result<Vec<(String, String, i64)>> {
        Ok(sqlx::query_as("SELECT f.client_kind,f.client_id,COUNT(*) FROM refresh_token_families f JOIN accounts a ON a.id=f.account_id JOIN relay_devices d ON d.account_id=f.account_id AND d.kind=f.client_kind AND d.id=f.client_id WHERE f.account_id=$1 AND a.revoked_at IS NULL AND d.revoked_at IS NULL AND f.revoked_at IS NULL AND f.absolute_expires_at>$2 AND EXISTS(SELECT 1 FROM refresh_tokens t WHERE t.family_id=f.id AND t.used_at IS NULL AND t.inactivity_expires_at>$2) GROUP BY f.client_kind,f.client_id").bind(account.to_string()).bind(now).fetch_all(self.pool()).await?)
    }
    fn driver(&self) -> DatabaseDriver {
        DatabaseDriver::Postgres
    }
    async fn overview(&self, now: i64) -> anyhow::Result<Overview> {
        Ok(sqlx::query_as(overview_sql!("$1::BIGINT"))
            .bind(now)
            .fetch_one(self.pool())
            .await?)
    }
    async fn set_reviewed_policy(
        &self,
        account: Uuid,
        reviewed: &DeviceRow,
        enabled: bool,
        mcp: McpAccess,
    ) -> anyhow::Result<()> {
        let (key, version, access) = reviewed_policy(reviewed, enabled, mcp)?;
        let mut tx = self.write().await?;
        let result = sqlx::query("UPDATE relay_devices SET relay_enabled=$1,mcp_access=$2,updated_at=$3 WHERE account_id=$4 AND kind=$5 AND id=$6 AND revoked_at IS NULL AND public_key=$7 AND key_version=$8 AND relay_enabled=$9 AND mcp_access=$10 AND EXISTS(SELECT 1 FROM accounts WHERE id=relay_devices.account_id AND revoked_at IS NULL)")
            .bind(enabled).bind(access).bind(chrono::Utc::now().timestamp())
            .bind(account.to_string()).bind(&reviewed.0).bind(&reviewed.1)
            .bind(key).bind(version).bind(reviewed.5).bind(&reviewed.6)
            .execute(&mut *tx).await?;
        anyhow::ensure!(
            result.rows_affected() == 1,
            "device changed; refresh and review again"
        );
        tx.commit().await?;
        Ok(())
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
    async fn reset_device_approvals(&self, account: Uuid) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.forget_device_keys(account).await?,
            "account has no devices"
        );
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
        monitor: crate::mcp_websocket::RelayMonitor,
        external: Option<crate::external_oauth::ExternalSettings>,
    ) -> anyhow::Result<Router> {
        crate::private_postgres_api::router(
            self.clone(),
            tokens,
            oauth,
            relay,
            trust,
            monitor,
            external,
        )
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
