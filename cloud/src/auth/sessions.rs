use chrono::{DateTime, TimeDelta, Utc};
use sqlx::{FromRow, PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    accounts::load_account_summary,
    api_models::{AccountSummary, ClientKind, TokenEnvelope},
    error::ApiError,
};

use super::{
    refresh::{self, random_refresh_token, RefreshRepository, ABSOLUTE_SECONDS, IDLE_SECONDS},
    validation::hash_secret,
    TokenService,
};

#[derive(FromRow)]
struct SessionRow {
    token_id: Uuid,
    family_id: Uuid,
    account_id: Uuid,
    client_id: String,
    client_kind: String,
    authenticated_at: DateTime<Utc>,
    absolute_expires_at: DateTime<Utc>,
    family_revoked_at: Option<DateTime<Utc>>,
    inactivity_expires_at: DateTime<Utc>,
    used_at: Option<DateTime<Utc>>,
    token_revoked_at: Option<DateTime<Utc>>,
}

struct SessionDescriptor<'a> {
    account_id: Uuid,
    family_id: Uuid,
    client_id: &'a str,
    client_kind: ClientKind,
    authenticated_at: DateTime<Utc>,
}

/// A signed but not-yet-persisted session. Keep this private to auth
/// adapters; the caller must commit the transaction before returning it.
pub(super) struct PreparedSession {
    account_id: Uuid,
    family_id: Uuid,
    client_id: String,
    client_kind: ClientKind,
    authenticated_at: DateTime<Utc>,
    access_token: String,
    refresh_token: String,
}
impl PreparedSession {
    pub(super) async fn new(
        tokens: &TokenService,
        account_id: Uuid,
        client_id: &str,
        client_kind: ClientKind,
        authenticated_at: DateTime<Utc>,
    ) -> Result<Self, ApiError> {
        let family_id = Uuid::now_v7();
        let access_token = tokens
            .issue(
                account_id,
                family_id,
                client_id,
                client_kind,
                authenticated_at,
            )
            .await?;
        Ok(Self {
            account_id,
            family_id,
            client_id: client_id.to_owned(),
            client_kind,
            authenticated_at,
            access_token,
            refresh_token: random_refresh_token(),
        })
    }
    pub(super) async fn persist(
        &self,
        conn: &mut PgConnection,
        label: &str,
        now: DateTime<Utc>,
    ) -> Result<(), ApiError> {
        let absolute_expires_at = now + TimeDelta::seconds(ABSOLUTE_SECONDS);
        let inactivity_expires_at = now + TimeDelta::seconds(IDLE_SECONDS);
        sqlx::query("INSERT INTO refresh_token_families(id,account_id,client_id,client_kind,label,authenticated_at,created_at,last_used_at,absolute_expires_at) VALUES($1,$2,$3,$4,$5,$6,$7,$7,$8)")
            .bind(self.family_id).bind(self.account_id).bind(&self.client_id).bind(self.client_kind.as_str()).bind(label)
            .bind(self.authenticated_at).bind(now).bind(absolute_expires_at).execute(&mut *conn).await?;
        sqlx::query("INSERT INTO refresh_tokens(id,family_id,token_hash,issued_at,inactivity_expires_at) VALUES($1,$2,$3,$4,$5)")
            .bind(Uuid::now_v7()).bind(self.family_id).bind(hash_secret(&self.refresh_token)).bind(now).bind(inactivity_expires_at).execute(conn).await?;
        Ok(())
    }
    pub(super) fn finish(self, tokens: &TokenService, account: AccountSummary) -> TokenEnvelope {
        refresh::envelope(
            tokens,
            account,
            &self.client_id,
            self.client_kind,
            self.access_token,
            self.refresh_token,
        )
    }
}
pub async fn create_session(
    pool: &PgPool,
    tokens: &TokenService,
    account_id: Uuid,
    client_id: &str,
    client_kind: ClientKind,
    label: &str,
    authenticated_at: DateTime<Utc>,
) -> Result<TokenEnvelope, ApiError> {
    let prepared =
        PreparedSession::new(tokens, account_id, client_id, client_kind, authenticated_at).await?;
    let mut tx = pool.begin().await?;
    prepared.persist(&mut tx, label, Utc::now()).await?;
    let summary = crate::accounts::postgres_summary_in(&mut tx, account_id).await?;
    let result = prepared.finish(tokens, summary);
    tx.commit().await?;
    Ok(result)
}

pub async fn rotate_session(
    pool: &PgPool,
    tokens: &TokenService,
    refresh_token: &str,
) -> Result<TokenEnvelope, ApiError> {
    refresh::rotate(&PostgresRefresh(pool), tokens, refresh_token).await
}

struct PostgresRefresh<'a>(&'a PgPool);

#[async_trait::async_trait]
impl RefreshRepository for PostgresRefresh<'_> {
    async fn rotate_hashed(
        &self,
        tokens: &TokenService,
        token_hash: &[u8],
    ) -> Result<TokenEnvelope, ApiError> {
        let pool = self.0;
        let now = Utc::now();
        let mut transaction = pool.begin().await?;
        let row = sqlx::query_as::<_, SessionRow>(
            r#"
        SELECT
            t.id AS token_id,
            t.family_id,
            f.account_id,
            f.client_id,
            f.client_kind,
            f.authenticated_at,
            f.absolute_expires_at,
            f.revoked_at AS family_revoked_at,
            t.inactivity_expires_at,
            t.used_at,
            t.revoked_at AS token_revoked_at
        FROM refresh_tokens t
        JOIN refresh_token_families f ON f.id = t.family_id
        WHERE t.token_hash = $1
        FOR UPDATE
        "#,
        )
        .bind(token_hash)
        .fetch_optional(&mut *transaction)
        .await?
        .ok_or_else(|| {
            ApiError::unauthorized("invalid_refresh_token", "The refresh token is invalid.")
        })?;

        let replayed = row.used_at.is_some();
        let expired = row.inactivity_expires_at <= now || row.absolute_expires_at <= now;
        if replayed || expired || row.family_revoked_at.is_some() || row.token_revoked_at.is_some()
        {
            if replayed && row.family_revoked_at.is_none() {
                sqlx::query(
                "UPDATE refresh_token_families SET revoked_at = $2, revoke_reason = $3 WHERE id = $1",
            )
            .bind(row.family_id)
            .bind(now)
            .bind("refresh_token_replay")
            .execute(&mut *transaction)
            .await?;
            }
            transaction.commit().await?;
            return Err(if replayed {
                refresh::replay()
            } else {
                ApiError::unauthorized("refresh_token_expired", "The account session has expired.")
            });
        }

        let new_token_id = Uuid::now_v7();
        let new_refresh_token = random_refresh_token();
        let inactivity_expires_at =
            (now + TimeDelta::seconds(IDLE_SECONDS)).min(row.absolute_expires_at);
        sqlx::query(
            r#"
        INSERT INTO refresh_tokens (
            id, family_id, token_hash, issued_at, inactivity_expires_at
        ) VALUES ($1, $2, $3, $4, $5)
        "#,
        )
        .bind(new_token_id)
        .bind(row.family_id)
        .bind(hash_secret(&new_refresh_token))
        .bind(now)
        .bind(inactivity_expires_at)
        .execute(&mut *transaction)
        .await?;
        sqlx::query("UPDATE refresh_tokens SET used_at = $2, replaced_by_id = $3 WHERE id = $1")
            .bind(row.token_id)
            .bind(now)
            .bind(new_token_id)
            .execute(&mut *transaction)
            .await?;
        sqlx::query("UPDATE refresh_token_families SET last_used_at = $2 WHERE id = $1")
            .bind(row.family_id)
            .bind(now)
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await?;
        let client_kind = row.client_kind.parse()?;
        envelope(
            pool,
            tokens,
            SessionDescriptor {
                account_id: row.account_id,
                family_id: row.family_id,
                client_id: &row.client_id,
                client_kind,
                authenticated_at: row.authenticated_at,
            },
            new_refresh_token,
        )
        .await
    }

    async fn revoke_hashed(&self, hash: &[u8], reason: &str) -> Result<(), ApiError> {
        let pool = self.0;
        sqlx::query(
            r#"
        UPDATE refresh_token_families f
        SET revoked_at = COALESCE(f.revoked_at, $2), revoke_reason = COALESCE(f.revoke_reason, $3)
        FROM refresh_tokens t
        WHERE t.family_id = f.id AND t.token_hash = $1
        "#,
        )
        .bind(hash)
        .bind(Utc::now())
        .bind(reason)
        .execute(pool)
        .await?;
        Ok(())
    }
}

pub async fn revoke_by_refresh_token(
    pool: &PgPool,
    refresh_token: &str,
    reason: &str,
) -> Result<(), ApiError> {
    refresh::revoke(&PostgresRefresh(pool), refresh_token, reason).await
}

pub async fn revoke_family(pool: &PgPool, family_id: Uuid, reason: &str) -> Result<(), ApiError> {
    sqlx::query(
        r#"
        UPDATE refresh_token_families
        SET revoked_at = COALESCE(revoked_at, $2), revoke_reason = COALESCE(revoke_reason, $3)
        WHERE id = $1
        "#,
    )
    .bind(family_id)
    .bind(Utc::now())
    .bind(reason)
    .execute(pool)
    .await?;
    Ok(())
}

async fn envelope(
    pool: &PgPool,
    tokens: &TokenService,
    session: SessionDescriptor<'_>,
    refresh_token: String,
) -> Result<TokenEnvelope, ApiError> {
    let account = load_account_summary(pool, session.account_id).await?;
    let access_token = tokens
        .issue(
            session.account_id,
            session.family_id,
            session.client_id,
            session.client_kind,
            session.authenticated_at,
        )
        .await?;
    Ok(refresh::envelope(
        tokens,
        account,
        session.client_id,
        session.client_kind,
        access_token,
        refresh_token,
    ))
}
