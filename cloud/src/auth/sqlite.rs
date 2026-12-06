//! Private-cloud sign-in/session engine. HTTP mounting is separate from this
//! storage implementation. Reuses provider verification and the hosted JWT
//! format without allowing automatic account creation or email linking.
use super::{
    validation::{
        hash_secret, pkce_challenge, random_secret, validate_code_challenge,
        validate_code_verifier, validate_identifier, validate_label, validate_loopback_redirect,
        validate_short_secret,
    },
    AuthContext, TokenService,
};
use crate::{
    api_models::{
        AccountSummary, AuthTransactionResponse, ClientKind, ClientSummary,
        CreateAuthTransactionRequest, ExchangeAuthRequest, IdentitySummary, ProviderKind,
        TokenEnvelope,
    },
    error::ApiError,
    oauth::{AuthorizationInput, ExchangeInput, OAuthProviderRegistry},
    sqlite_store::SqliteStore,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{DateTime, Utc};
use sqlx::{FromRow, SqliteConnection};
use subtle::ConstantTimeEq;
use uuid::Uuid;

const TRANSACTION_SECONDS: i64 = 300;
const MAX_TRANSACTIONS: i64 = 1024;
const IDLE_SECONDS: i64 = 30 * 86400;
const ABSOLUTE_SECONDS: i64 = 365 * 86400;
const MAX_ACTIVE_FAMILIES_PER_DEVICE: i64 = 32;

#[path = "sqlite_enrollment.rs"]
mod enrollment;

fn invalid_session() -> ApiError {
    ApiError::unauthorized(
        "invalid_session",
        "The account session is invalid or revoked.",
    )
}
fn invalid_refresh() -> ApiError {
    ApiError::unauthorized(
        "invalid_refresh_token",
        "The refresh token is invalid or expired.",
    )
}
fn replay() -> ApiError {
    ApiError::unauthorized(
        "refresh_token_reuse",
        "Refresh token reuse revoked the entire session.",
    )
}
fn invalid_transaction() -> ApiError {
    ApiError::bad_request(
        "invalid_auth_transaction",
        "The authorization transaction is invalid, expired or already used.",
    )
}
fn denied() -> ApiError {
    ApiError::forbidden(
        "private_account_required",
        "This account or device is not authorized on this server.",
    )
}
fn timestamp(value: i64) -> Result<DateTime<Utc>, ApiError> {
    DateTime::from_timestamp(value, 0).ok_or_else(invalid_session)
}
fn uuid(value: &str) -> Result<Uuid, ApiError> {
    let id = Uuid::parse_str(value).map_err(|_| invalid_session())?;
    if id.is_nil() {
        return Err(invalid_session());
    }
    Ok(id)
}
fn validate_client(id: &str, name: &str) -> Result<(), ApiError> {
    validate_identifier(id, "clientId")?;
    validate_label(name, "deviceName")?;
    if id.trim() != id || id == "~mcp" || id.trim().is_empty() {
        return Err(ApiError::bad_request(
            "invalid_identifier",
            "The client ID is invalid.",
        ));
    }
    Ok(())
}
fn refresh_hash(value: &str) -> Result<Vec<u8>, ApiError> {
    let encoded = value.strip_prefix("art_").ok_or_else(invalid_refresh)?;
    if encoded.len() != 43
        || !URL_SAFE_NO_PAD
            .decode(encoded)
            .is_ok_and(|v| v.len() == 32 && URL_SAFE_NO_PAD.encode(v) == encoded)
    {
        return Err(invalid_refresh());
    }
    Ok(hash_secret(value))
}
#[derive(Clone)]
pub(crate) struct SqliteAuth {
    store: SqliteStore,
    tokens: TokenService,
    oauth: OAuthProviderRegistry,
}

#[derive(FromRow)]
struct LoginTransaction {
    state_hash: Vec<u8>,
    provider: String,
    redirect_uri: String,
    code_challenge: String,
    nonce: Option<String>,
    client_id: String,
    client_kind: String,
    device_name: String,
    expires_at: i64,
    used_at: Option<i64>,
}
#[derive(FromRow, PartialEq, Eq)]
struct RefreshRow {
    token_id: String,
    family_id: String,
    account_id: String,
    client_id: String,
    client_kind: String,
    authenticated_at: i64,
    absolute_expires_at: i64,
    family_revoked_at: Option<i64>,
    account_revoked_at: Option<i64>,
    device_revoked_at: Option<i64>,
    inactivity_expires_at: i64,
    used_at: Option<i64>,
}
impl RefreshRow {
    fn is_live(&self, now: i64) -> bool {
        self.family_revoked_at.is_none()
            && self.account_revoked_at.is_none()
            && self.device_revoked_at.is_none()
            && self.absolute_expires_at > now
            && self.inactivity_expires_at > now
    }
}
struct Session {
    account: Uuid,
    family: Uuid,
    client: String,
    kind: ClientKind,
    authenticated_at: i64,
}
impl Session {
    async fn sign(&self, tokens: &TokenService) -> Result<String, ApiError> {
        tokens
            .issue(
                self.account,
                self.family,
                &self.client,
                self.kind,
                timestamp(self.authenticated_at)?,
            )
            .await
    }
    fn envelope(
        &self,
        tokens: &TokenService,
        account: AccountSummary,
        access_token: String,
        refresh_token: String,
    ) -> TokenEnvelope {
        TokenEnvelope {
            access_token,
            refresh_token,
            token_type: "Bearer",
            expires_in: tokens.expires_in_seconds(),
            account,
            client: ClientSummary {
                id: self.client.clone(),
                kind: self.kind.as_str().into(),
            },
        }
    }
}

impl SqliteAuth {
    pub(crate) fn new(
        store: SqliteStore,
        tokens: TokenService,
        oauth: OAuthProviderRegistry,
    ) -> Self {
        Self {
            store,
            tokens,
            oauth,
        }
    }

    pub(crate) async fn create_transaction(
        &self,
        request: CreateAuthTransactionRequest,
    ) -> Result<AuthTransactionResponse, ApiError> {
        validate_client(&request.client_id, &request.device_name)?;
        validate_loopback_redirect(&request.redirect_uri)?;
        validate_code_challenge(&request.code_challenge)?;
        let provider = self
            .oauth
            .get(request.provider)
            .map_err(ApiError::internal)?;
        let id = Uuid::now_v7();
        let state = random_secret("ast_");
        let nonce = (request.provider == ProviderKind::Google).then(|| random_secret("an_"));
        let url = provider
            .authorization_url(AuthorizationInput {
                redirect_uri: &request.redirect_uri,
                state: &state,
                code_challenge: &request.code_challenge,
                nonce: nonce.as_deref(),
            })
            .map_err(ApiError::internal)?;
        let mut tx = self.store.pool().begin_with("BEGIN IMMEDIATE").await?;
        let now = Utc::now().timestamp();
        sqlx::query("DELETE FROM auth_transactions WHERE expires_at<=?")
            .bind(now)
            .execute(&mut *tx)
            .await?;
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM auth_transactions")
            .fetch_one(&mut *tx)
            .await?;
        if count >= MAX_TRANSACTIONS {
            return Err(ApiError::too_many(
                "auth_transaction_limit",
                "Too many pending login transactions.",
            ));
        }
        let expires = now + TRANSACTION_SECONDS;
        sqlx::query("INSERT INTO auth_transactions(id,state_hash,provider,redirect_uri,code_challenge,nonce,client_id,client_kind,device_name,created_at,expires_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)")
            .bind(id.to_string()).bind(hash_secret(&state)).bind(request.provider.as_str()).bind(&request.redirect_uri)
            .bind(&request.code_challenge).bind(nonce).bind(&request.client_id).bind(request.client_kind.as_str()).bind(&request.device_name)
            .bind(now).bind(expires).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(AuthTransactionResponse {
            transaction_id: id,
            state,
            authorization_url: url.to_string(),
            expires_at: timestamp(expires)?,
        })
    }

    pub(crate) async fn exchange(
        &self,
        request: ExchangeAuthRequest,
    ) -> Result<TokenEnvelope, ApiError> {
        validate_short_secret(&request.state, "invalid_state")?;
        validate_short_secret(&request.code, "invalid_authorization_code")?;
        validate_code_verifier(&request.code_verifier)?;
        // Consume only a correctly verified transaction. Never hold a
        // SQLite writer across the provider's HTTP/token verification.
        let mut tx = self.store.pool().begin_with("BEGIN IMMEDIATE").await?;
        let now = Utc::now().timestamp();
        let row:LoginTransaction=sqlx::query_as("SELECT state_hash,provider,redirect_uri,code_challenge,nonce,client_id,client_kind,device_name,expires_at,used_at FROM auth_transactions WHERE id=?")
            .bind(request.transaction_id.to_string()).fetch_optional(&mut *tx).await?.ok_or_else(invalid_transaction)?;
        if row.used_at.is_some()
            || row.expires_at <= now
            || !bool::from(
                row.state_hash
                    .as_slice()
                    .ct_eq(hash_secret(&request.state).as_slice()),
            )
            || !bool::from(
                row.code_challenge
                    .as_bytes()
                    .ct_eq(pkce_challenge(&request.code_verifier).as_bytes()),
            )
        {
            return Err(invalid_transaction());
        }
        let changed=sqlx::query("UPDATE auth_transactions SET used_at=? WHERE id=? AND used_at IS NULL AND expires_at>?")
            .bind(now).bind(request.transaction_id.to_string()).bind(now).execute(&mut *tx).await?;
        if changed.rows_affected() != 1 {
            return Err(invalid_transaction());
        }
        tx.commit().await?;

        let provider: ProviderKind = row.provider.parse()?;
        let identity = self
            .oauth
            .get(provider)
            .map_err(ApiError::internal)?
            .exchange(ExchangeInput {
                code: &request.code,
                code_verifier: &request.code_verifier,
                redirect_uri: &row.redirect_uri,
                expected_nonce: row.nonce.as_deref(),
            })
            .await
            .map_err(ApiError::upstream)?;
        if identity.provider != provider
            || !identity.email_verified
            || identity.email.trim().is_empty()
            || identity.email.len() > 320
            || identity.email.chars().any(char::is_control)
            || identity.provider_user_id.trim().is_empty()
            || identity.provider_user_id.len() > 512
            || identity.provider_user_id.chars().any(char::is_control)
        {
            return Err(denied());
        }
        // Private deployments admit only pre-linked provider subjects, not
        // users with the same email and not every user of Google/GitHub.
        let account: String=sqlx::query_scalar("SELECT a.id FROM accounts a JOIN account_identities i ON i.account_id=a.id WHERE i.provider=? AND i.provider_user_id=? AND a.revoked_at IS NULL")
            .bind(provider.as_str()).bind(&identity.provider_user_id).fetch_optional(self.store.pool()).await?.ok_or_else(denied)?;
        let session = Session {
            account: uuid(&account)?,
            family: Uuid::now_v7(),
            client: row.client_id,
            kind: row.client_kind.parse()?,
            authenticated_at: Utc::now().timestamp(),
        };
        let access_token = session.sign(&self.tokens).await?;
        let refresh_token = random_secret("art_");
        let mut tx = self.store.pool().begin_with("BEGIN IMMEDIATE").await?;
        let now = Utc::now().timestamp();
        if row.expires_at <= now {
            return Err(invalid_transaction());
        }
        let updated=sqlx::query("UPDATE account_identities SET email=?,email_verified=1 WHERE provider=? AND provider_user_id=? AND account_id=? AND EXISTS(SELECT 1 FROM accounts WHERE id=? AND revoked_at IS NULL)")
            .bind(&identity.email).bind(provider.as_str()).bind(&identity.provider_user_id).bind(&account).bind(&account)
            .execute(&mut *tx).await?;
        if updated.rows_affected() != 1 {
            return Err(denied());
        }
        // A new login registers a pending client only. A trusted admin or
        // future authenticated enrollment must register its key/enable relay.
        if session.kind == ClientKind::Runtime {
            let owner: Option<String> = sqlx::query_scalar(
                "SELECT account_id FROM relay_devices WHERE kind='runtime' AND id=?",
            )
            .bind(&session.client)
            .fetch_optional(&mut *tx)
            .await?;
            if owner.is_some_and(|owner| owner != account) {
                return Err(denied());
            }
        }
        sqlx::query("INSERT INTO relay_devices(account_id,kind,id,name,created_at,updated_at) VALUES(?,?,?,?,?,?) ON CONFLICT(account_id,kind,id) DO NOTHING")
            .bind(&account).bind(session.kind.as_str()).bind(&session.client).bind(&row.device_name).bind(now).bind(now).execute(&mut *tx).await?;
        insert_family(&mut tx, &session, &refresh_token, now).await?;
        let summary = account_summary(&mut tx, session.account).await?;
        tx.commit().await?;
        Ok(session.envelope(&self.tokens, summary, access_token, refresh_token))
    }

    /// Trusted entry point for the future mobile enrollment flow. Only
    /// already registered non-revoked devices on live accounts are admitted.
    pub(crate) async fn create_session(
        &self,
        account: Uuid,
        client: &str,
        kind: ClientKind,
    ) -> Result<TokenEnvelope, ApiError> {
        validate_client(client, client)?;
        let session = Session {
            account,
            family: Uuid::now_v7(),
            client: client.into(),
            kind,
            authenticated_at: Utc::now().timestamp(),
        };
        let access_token = session.sign(&self.tokens).await?;
        let refresh_token = random_secret("art_");
        let mut tx = self.store.pool().begin_with("BEGIN IMMEDIATE").await?;
        insert_family(&mut tx, &session, &refresh_token, Utc::now().timestamp()).await?;
        let summary = account_summary(&mut tx, account).await?;
        tx.commit().await?;
        Ok(session.envelope(&self.tokens, summary, access_token, refresh_token))
    }

    pub(crate) async fn rotate(&self, refresh: &str) -> Result<TokenEnvelope, ApiError> {
        let hash = refresh_hash(refresh)?;
        let mut conn = self.store.pool().acquire().await?;
        let before = load_refresh(&mut conn, &hash)
            .await?
            .ok_or_else(invalid_refresh)?;
        drop(conn);
        if before.used_at.is_some() {
            self.revoke_family(uuid(&before.family_id)?, "refresh_token_replay")
                .await?;
            return Err(replay());
        }
        if !before.is_live(Utc::now().timestamp()) {
            return Err(invalid_refresh());
        }
        let session = Session {
            account: uuid(&before.account_id)?,
            family: uuid(&before.family_id)?,
            client: before.client_id.clone(),
            kind: before.client_kind.parse()?,
            authenticated_at: before.authenticated_at,
        };
        // Signing may use remote KMS. Do it before the write transaction so
        // a signing failure cannot consume the old refresh token.
        let access_token = session.sign(&self.tokens).await?;
        let refresh_token = random_secret("art_");
        let next_id = Uuid::now_v7().to_string();
        let mut tx = self.store.pool().begin_with("BEGIN IMMEDIATE").await?;
        let now = Utc::now().timestamp();
        let row = load_refresh(&mut tx, &hash)
            .await?
            .ok_or_else(invalid_refresh)?;
        if row.used_at.is_some() {
            revoke_family_conn(&mut tx, &row.family_id, "refresh_token_replay", now).await?;
            tx.commit().await?;
            return Err(replay());
        }
        if row != before || !row.is_live(now) {
            return Err(invalid_refresh());
        }
        let expires = (now + IDLE_SECONDS).min(row.absolute_expires_at);
        // The partial unique index enforces one unused token per family.
        // Mark old used, insert successor, then link; one atomic transaction.
        let updated =
            sqlx::query("UPDATE refresh_tokens SET used_at=? WHERE id=? AND used_at IS NULL")
                .bind(now)
                .bind(&row.token_id)
                .execute(&mut *tx)
                .await?;
        if updated.rows_affected() != 1 {
            return Err(invalid_refresh());
        }
        sqlx::query("INSERT INTO refresh_tokens(id,family_id,token_hash,issued_at,inactivity_expires_at) VALUES(?,?,?,?,?)")
            .bind(&next_id).bind(&row.family_id).bind(hash_secret(&refresh_token)).bind(now).bind(expires).execute(&mut *tx).await?;
        sqlx::query("UPDATE refresh_tokens SET replaced_by_id=? WHERE id=?")
            .bind(&next_id)
            .bind(&row.token_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE refresh_token_families SET last_used_at=? WHERE id=?")
            .bind(now)
            .bind(&row.family_id)
            .execute(&mut *tx)
            .await?;
        let summary = account_summary(&mut tx, session.account).await?;
        tx.commit().await?;
        Ok(session.envelope(&self.tokens, summary, access_token, refresh_token))
    }

    pub(crate) async fn authenticate(
        &self,
        headers: &axum::http::HeaderMap,
        scope: &str,
    ) -> Result<AuthContext, ApiError> {
        if headers
            .get_all(axum::http::header::AUTHORIZATION)
            .iter()
            .count()
            != 1
        {
            return Err(invalid_session());
        }
        let token = super::bearer_token(headers)?;
        if token.len() > 16 * 1024 {
            return Err(invalid_session());
        }
        let claims = self.tokens.verify(token)?;
        let account = uuid(&claims.sub)?;
        let family = uuid(&claims.sid)?;
        let client_kind: ClientKind = claims.client_kind.parse()?;
        let now = Utc::now().timestamp();
        if claims.exp <= claims.iat
            || claims.exp.saturating_sub(claims.iat) > self.tokens.expires_in_seconds()
            || claims.nbf > claims.exp
            || claims.auth_time > claims.iat
        {
            return Err(invalid_session());
        }
        let live:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM refresh_token_families f JOIN accounts a ON a.id=f.account_id JOIN relay_devices d ON d.account_id=f.account_id AND d.kind=f.client_kind AND d.id=f.client_id JOIN refresh_tokens t ON t.family_id=f.id AND t.used_at IS NULL WHERE f.id=? AND f.account_id=? AND f.client_kind=? AND f.client_id=? AND f.authenticated_at=? AND a.revoked_at IS NULL AND d.revoked_at IS NULL AND f.revoked_at IS NULL AND f.absolute_expires_at>? AND t.inactivity_expires_at>?)")
            .bind(family.to_string()).bind(account.to_string()).bind(client_kind.as_str()).bind(&claims.client_id)
            .bind(claims.auth_time).bind(now).bind(now).fetch_one(self.store.pool()).await?;
        if !live {
            return Err(invalid_session());
        }
        let allowed = client_kind.scopes();
        let context = AuthContext {
            account_id: account,
            client_id: claims.client_id,
            client_kind,
            family_id: family,
            auth_time: timestamp(claims.auth_time)?,
            scopes: claims
                .scope
                .split_whitespace()
                .filter(|scope| allowed.iter().any(|a| a == scope))
                .map(str::to_owned)
                .collect(),
        };
        context.require_scope(scope)?;
        Ok(context)
    }

    pub(crate) async fn revoke_refresh(&self, refresh: &str) -> Result<(), ApiError> {
        let hash = refresh_hash(refresh)?;
        let now = Utc::now().timestamp();
        sqlx::query("UPDATE refresh_token_families SET revoked_at=COALESCE(revoked_at,?),revoke_reason=COALESCE(revoke_reason,'signed_out') WHERE id IN (SELECT family_id FROM refresh_tokens WHERE token_hash=?)")
            .bind(now).bind(hash).execute(self.store.pool()).await?;
        Ok(())
    }

    pub(crate) async fn revoke_family(
        &self,
        family: Uuid,
        reason: &'static str,
    ) -> Result<(), ApiError> {
        let mut conn = self.store.pool().acquire().await?;
        revoke_family_conn(
            &mut conn,
            &family.to_string(),
            reason,
            Utc::now().timestamp(),
        )
        .await
    }
}

async fn revoke_family_conn(
    conn: &mut SqliteConnection,
    family: &str,
    reason: &str,
    now: i64,
) -> Result<(), ApiError> {
    sqlx::query("UPDATE refresh_token_families SET revoked_at=COALESCE(revoked_at,?),revoke_reason=COALESCE(revoke_reason,?) WHERE id=?")
        .bind(now).bind(reason).bind(family).execute(conn).await?;
    Ok(())
}

async fn insert_family(
    conn: &mut SqliteConnection,
    session: &Session,
    refresh: &str,
    now: i64,
) -> Result<(), ApiError> {
    let account = session.account.to_string();
    let live:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM relay_devices d JOIN accounts a ON a.id=d.account_id WHERE d.account_id=? AND d.kind=? AND d.id=? AND d.revoked_at IS NULL AND a.revoked_at IS NULL)")
        .bind(&account).bind(session.kind.as_str()).bind(&session.client).fetch_one(&mut *conn).await?;
    if !live {
        return Err(denied());
    }
    let count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM refresh_token_families f JOIN refresh_tokens t ON t.family_id=f.id AND t.used_at IS NULL WHERE f.account_id=? AND f.client_kind=? AND f.client_id=? AND f.revoked_at IS NULL AND f.absolute_expires_at>? AND t.inactivity_expires_at>?")
        .bind(&account).bind(session.kind.as_str()).bind(&session.client).bind(now).bind(now).fetch_one(&mut *conn).await?;
    if count >= MAX_ACTIVE_FAMILIES_PER_DEVICE {
        return Err(ApiError::too_many(
            "session_limit",
            "This device has too many active sessions.",
        ));
    }
    sqlx::query("INSERT INTO refresh_token_families(id,account_id,client_kind,client_id,authenticated_at,created_at,last_used_at,absolute_expires_at) VALUES(?,?,?,?,?,?,?,?)")
        .bind(session.family.to_string()).bind(account).bind(session.kind.as_str()).bind(&session.client).bind(session.authenticated_at)
        .bind(now).bind(now).bind(now+ABSOLUTE_SECONDS).execute(&mut *conn).await?;
    sqlx::query("INSERT INTO refresh_tokens(id,family_id,token_hash,issued_at,inactivity_expires_at) VALUES(?,?,?,?,?)")
        .bind(Uuid::now_v7().to_string()).bind(session.family.to_string()).bind(hash_secret(refresh)).bind(now).bind(now+IDLE_SECONDS).execute(conn).await?;
    Ok(())
}

async fn load_refresh(
    conn: &mut SqliteConnection,
    hash: &[u8],
) -> Result<Option<RefreshRow>, ApiError> {
    Ok(sqlx::query_as("SELECT t.id AS token_id,t.family_id,f.account_id,f.client_id,f.client_kind,f.authenticated_at,f.absolute_expires_at,f.revoked_at AS family_revoked_at,a.revoked_at AS account_revoked_at,d.revoked_at AS device_revoked_at,t.inactivity_expires_at,t.used_at FROM refresh_tokens t JOIN refresh_token_families f ON f.id=t.family_id JOIN accounts a ON a.id=f.account_id JOIN relay_devices d ON d.account_id=f.account_id AND d.kind=f.client_kind AND d.id=f.client_id WHERE t.token_hash=?")
        .bind(hash).fetch_optional(conn).await?)
}

pub(crate) async fn account_summary(
    conn: &mut SqliteConnection,
    account: Uuid,
) -> Result<AccountSummary, ApiError> {
    let email: String =
        sqlx::query_scalar("SELECT primary_email FROM accounts WHERE id=? AND revoked_at IS NULL")
            .bind(account.to_string())
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(denied)?;
    let identities:Vec<(String,String,bool)>=sqlx::query_as("SELECT provider,COALESCE(email,''),email_verified FROM account_identities WHERE account_id=? ORDER BY provider,provider_user_id")
        .bind(account.to_string()).fetch_all(conn).await?;
    Ok(AccountSummary {
        id: account,
        email,
        identities: identities
            .into_iter()
            .map(|(provider, email, email_verified)| IdentitySummary {
                provider,
                email,
                email_verified,
            })
            .collect(),
    })
}

pub(crate) async fn require_live(
    conn: &mut SqliteConnection,
    auth: &AuthContext,
) -> Result<(), ApiError> {
    let now = Utc::now().timestamp();
    let live: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM refresh_token_families f JOIN accounts a ON a.id=f.account_id JOIN relay_devices d ON d.account_id=f.account_id AND d.kind=f.client_kind AND d.id=f.client_id JOIN refresh_tokens t ON t.family_id=f.id AND t.used_at IS NULL WHERE f.id=? AND f.account_id=? AND f.client_kind=? AND f.client_id=? AND f.authenticated_at=? AND a.revoked_at IS NULL AND d.revoked_at IS NULL AND f.revoked_at IS NULL AND f.absolute_expires_at>? AND t.inactivity_expires_at>?)")
        .bind(auth.family_id.to_string()).bind(auth.account_id.to_string()).bind(auth.client_kind.as_str()).bind(&auth.client_id)
        .bind(auth.auth_time.timestamp()).bind(now).bind(now).fetch_one(conn).await?;
    if !live {
        return Err(ApiError::unauthorized(
            "invalid_session",
            "The account session is invalid or revoked.",
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "sqlite_tests.rs"]
mod tests;
