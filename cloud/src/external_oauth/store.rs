//! What the authorization server keeps. SQLite and PostgreSQL share one body
//! of SQL (`$n` parameters work in both); only the transactions differ.
use super::policy;
use crate::{
    auth::{hash_secret, random_secret},
    local_credentials::CredentialRepository,
    private_postgres_store::PrivatePostgresStore,
    sqlite_store::SqliteStore,
};
use async_trait::async_trait;
use sqlx::{Postgres, Sqlite, Transaction};
use uuid::Uuid;

/// Bounded retention, run with the other private cleanup. `$1` is now and `$2`
/// the time before which a finished grant is forgotten.
pub(crate) const CLEANUP: [&str; 4] = [
    "DELETE FROM external_oauth_requests WHERE expires_at<=$1 AND $2<=$1",
    "DELETE FROM external_oauth_codes WHERE expires_at<=$1-86400 AND $2<=$1",
    "UPDATE external_oauth_grants SET revoked_at=$1,revoke_reason='inactive' WHERE revoked_at IS NULL AND $2<=$1 AND (absolute_expires_at<=$1 OR NOT EXISTS (SELECT 1 FROM external_oauth_refresh_tokens t WHERE t.grant_id=external_oauth_grants.id AND t.used_at IS NULL AND t.inactivity_expires_at>$1))",
    "DELETE FROM external_oauth_grants WHERE revoked_at<=$2 AND $2<=$1",
];

#[derive(sqlx::FromRow)]
pub(crate) struct ClientRow {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) secret_hash: Vec<u8>,
    pub(crate) redirect_uris: String,
    pub(crate) created_at: i64,
    pub(crate) revoked_at: Option<i64>,
}
impl ClientRow {
    pub(crate) fn redirects(&self) -> Vec<String> {
        serde_json::from_str(&self.redirect_uris).unwrap_or_default()
    }
}

#[derive(sqlx::FromRow)]
pub(crate) struct GrantRow {
    pub(crate) id: String,
    pub(crate) account_id: String,
    pub(crate) client_name: String,
    pub(crate) runtime_id: String,
    pub(crate) can_write: i64,
    pub(crate) created_at: i64,
    pub(crate) last_used_at: i64,
}

#[derive(Clone, sqlx::FromRow)]
pub(crate) struct PendingRequest {
    pub(crate) ticket_hash: Vec<u8>,
    pub(crate) browser_hash: Vec<u8>,
    pub(crate) csrf_hash: Vec<u8>,
    pub(crate) client_id: String,
    pub(crate) redirect_uri: String,
    pub(crate) client_state: Option<String>,
    pub(crate) code_challenge: String,
    pub(crate) write_requested: i64,
    pub(crate) account_id: Option<String>,
    pub(crate) provider: Option<String>,
    pub(crate) provider_nonce: Option<String>,
    pub(crate) created_at: i64,
    pub(crate) expires_at: i64,
}

/// A computer the account may offer to an external agent.
#[derive(sqlx::FromRow)]
pub(crate) struct DeviceChoice {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) mcp_access: String,
}

pub(crate) struct Approval<'a> {
    pub(crate) ticket_hash: &'a [u8],
    pub(crate) runtime_id: &'a str,
    pub(crate) write: bool,
    pub(crate) code_hash: &'a [u8],
    pub(crate) now: i64,
}

pub(crate) struct Redemption<'a> {
    pub(crate) code_hash: &'a [u8],
    pub(crate) client_id: &'a str,
    pub(crate) redirect_uri: &'a str,
    pub(crate) code_challenge: &'a str,
    pub(crate) grant_id: Uuid,
    pub(crate) refresh_hash: &'a [u8],
    pub(crate) now: i64,
}

pub(crate) struct Rotation<'a> {
    pub(crate) old_hash: &'a [u8],
    pub(crate) client_id: &'a str,
    pub(crate) new_hash: &'a [u8],
    /// A narrower scope may be asked for, never a wider one.
    pub(crate) wants_write: bool,
    pub(crate) now: i64,
}

#[derive(sqlx::FromRow)]
pub(crate) struct IssuedGrant {
    pub(crate) grant_id: String,
    pub(crate) account_id: String,
    pub(crate) runtime_id: String,
    pub(crate) can_write: i64,
}

#[derive(sqlx::FromRow)]
pub(crate) struct LiveCall {
    pub(crate) client_id: String,
    pub(crate) client_name: String,
    pub(crate) runtime_id: String,
    pub(crate) can_write: i64,
    pub(crate) mcp_access: String,
}

#[async_trait]
pub(crate) trait ClientStore: Send + Sync {
    async fn insert_client(
        &self,
        id: &str,
        name: &str,
        secret_hash: &[u8],
        redirect_uris: &str,
        now: i64,
    ) -> Result<(), sqlx::Error>;
    async fn client(&self, id: &str) -> Result<Option<ClientRow>, sqlx::Error>;
    async fn clients(&self) -> Result<Vec<ClientRow>, sqlx::Error>;
    /// Ends the client and every grant it holds.
    async fn revoke_client(&self, id: &str, now: i64) -> Result<bool, sqlx::Error>;
    async fn account_grants(&self, account: &str) -> Result<Vec<GrantRow>, sqlx::Error>;
    /// `account` and `client` limit whose grant may be ended.
    async fn revoke_external_grant(
        &self,
        grant: &str,
        account: Option<&str>,
        client: Option<&str>,
        reason: &str,
        now: i64,
    ) -> Result<bool, sqlx::Error>;
    async fn pending_revocations(&self) -> Result<Vec<GrantRow>, sqlx::Error>;
    async fn mark_notified(&self, grant: &str, now: i64) -> Result<(), sqlx::Error>;
}

#[async_trait]
pub(crate) trait FlowStore: Send + Sync {
    async fn insert_request(&self, request: &PendingRequest) -> Result<(), sqlx::Error>;
    async fn request(
        &self,
        ticket_hash: &[u8],
        now: i64,
    ) -> Result<Option<PendingRequest>, sqlx::Error>;
    /// Binds the signed-in account once and replaces the CSRF token.
    async fn bind_account(
        &self,
        ticket_hash: &[u8],
        account: &str,
        csrf_hash: &[u8],
    ) -> Result<bool, sqlx::Error>;
    async fn start_federation(
        &self,
        ticket_hash: &[u8],
        provider: &str,
        nonce: Option<&str>,
    ) -> Result<(), sqlx::Error>;
    async fn delete_request(&self, ticket_hash: &[u8]) -> Result<bool, sqlx::Error>;
    async fn linked_account(
        &self,
        provider: &str,
        subject: &str,
    ) -> Result<Option<String>, sqlx::Error>;
    async fn account_email(&self, account: &str) -> Result<Option<String>, sqlx::Error>;
    async fn computers(&self, account: &str) -> Result<Vec<DeviceChoice>, sqlx::Error>;
    /// Consumes the request and records a code, if the choice is still allowed.
    async fn approve(&self, approval: Approval<'_>) -> Result<bool, sqlx::Error>;
}

#[async_trait]
pub(crate) trait TokenStore: Send + Sync {
    /// `None` is every kind of invalid grant. A second use of a code ends the
    /// grant made with it.
    async fn redeem_code(
        &self,
        redemption: Redemption<'_>,
    ) -> Result<Option<IssuedGrant>, sqlx::Error>;
    /// Reuse of a replaced refresh token ends the whole grant.
    async fn rotate_refresh(
        &self,
        rotation: Rotation<'_>,
    ) -> Result<Option<IssuedGrant>, sqlx::Error>;
    async fn grant_of_refresh(&self, token_hash: &[u8]) -> Result<Option<String>, sqlx::Error>;
    async fn live_call(
        &self,
        grant: &str,
        account: &str,
        now: i64,
    ) -> Result<Option<LiveCall>, sqlx::Error>;
}

pub(crate) trait OAuthStore:
    ClientStore + FlowStore + TokenStore + CredentialRepository
{
}
impl<T: ClientStore + FlowStore + TokenStore + CredentialRepository> OAuthStore for T {}

/// The write transaction of a private store, with its usual locking.
#[async_trait]
pub(super) trait Transactions {
    type Db: sqlx::Database;
    async fn oauth_write(&self) -> Result<Transaction<'_, Self::Db>, sqlx::Error>;
}

#[async_trait]
impl Transactions for SqliteStore {
    type Db = Sqlite;
    async fn oauth_write(&self) -> Result<Transaction<'_, Sqlite>, sqlx::Error> {
        self.pool().begin_with("BEGIN IMMEDIATE").await
    }
}

#[async_trait]
impl Transactions for PrivatePostgresStore {
    type Db = Postgres;
    async fn oauth_write(&self) -> Result<Transaction<'_, Postgres>, sqlx::Error> {
        self.write().await
    }
}

/// Registers a client. The secret is returned once and only its hash is kept.
pub(crate) async fn add_client<S: ClientStore + ?Sized>(
    store: &S,
    name: &str,
    redirect_uris: &[String],
) -> anyhow::Result<(String, String)> {
    anyhow::ensure!(policy::valid_client_name(name), "invalid client name");
    anyhow::ensure!(
        policy::valid_redirect_list(redirect_uris),
        "give one to five exact HTTPS redirect URIs"
    );
    let id = format!("alera-client-{}", Uuid::new_v4().simple());
    let secret = random_secret("acs_");
    store
        .insert_client(
            &id,
            name,
            &hash_secret(&secret),
            &serde_json::to_string(redirect_uris)?,
            chrono::Utc::now().timestamp(),
        )
        .await?;
    Ok((id, secret))
}
