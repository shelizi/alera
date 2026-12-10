//! Hosted pairing adapter. The enrollment row is single-use; the new
//! refresh family, mobile device and redeemed_at commit together.
use super::{
    enrollment::{self, EnrollmentRepository, EnrollmentService, CODE_SECONDS},
    postgres_access,
    sessions::PreparedSession,
    AuthContext,
};
use crate::{
    accounts::postgres_summary_in,
    api_models::{
        ClientKind, CreateEnrollmentRequest, EnrollmentResponse, MobileEnrollmentTokenResponse,
        RedeemEnrollmentRequest,
    },
    error::ApiError,
    state::AppState,
};
use async_trait::async_trait;
use chrono::{DateTime, TimeDelta, Utc};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

#[derive(FromRow, PartialEq, Eq)]
struct EnrollmentRow {
    account_id: Uuid,
    runtime_id: String,
    device_id: String,
    expires_at: DateTime<Utc>,
    redeemed_at: Option<DateTime<Utc>>,
}
impl EnrollmentRow {
    fn validate(&self, device_id: &str, now: DateTime<Utc>) -> Result<(), ApiError> {
        if self.redeemed_at.is_some() {
            return Err(ApiError::bad_request(
                "enrollment_used",
                "The enrollment code was already used.",
            ));
        }
        if self.expires_at <= now {
            return Err(ApiError::bad_request(
                "enrollment_expired",
                "The enrollment code expired.",
            ));
        }
        enrollment::check_device(&self.device_id, device_id)
    }
}
async fn load(conn: &mut PgConnection, hash: &[u8], lock: bool) -> Result<EnrollmentRow, ApiError> {
    let sql = if lock {
        "SELECT account_id,runtime_id,device_id,expires_at,redeemed_at FROM mobile_enrollments WHERE code_hash=$1 FOR UPDATE"
    } else {
        "SELECT account_id,runtime_id,device_id,expires_at,redeemed_at FROM mobile_enrollments WHERE code_hash=$1"
    };
    sqlx::query_as(sql)
        .bind(hash)
        .fetch_optional(conn)
        .await?
        .ok_or_else(enrollment::invalid)
}
async fn lock_live_runtime(
    conn: &mut PgConnection,
    account: Uuid,
    runtime: &str,
) -> Result<(), ApiError> {
    // Lock account first, then runtime. Prevent deletion/transfer from
    // invalidating ownership during the redemption transaction.
    let account_live=sqlx::query_scalar::<_,Uuid>("SELECT id FROM accounts WHERE id=$1 AND deleted_at IS NULL AND banned_at IS NULL FOR UPDATE")
        .bind(account).fetch_optional(&mut *conn).await?.is_some();
    if !account_live {
        return Err(enrollment::invalid());
    }
    let runtime_live = sqlx::query_scalar::<_, String>(
        "SELECT id FROM runtimes WHERE id=$1 AND account_id=$2 FOR SHARE",
    )
    .bind(runtime)
    .bind(account)
    .fetch_optional(conn)
    .await?
    .is_some();
    if !runtime_live {
        return Err(enrollment::invalid());
    }
    Ok(())
}
struct PostgresEnrollment<'a>(&'a AppState);
#[async_trait]
impl EnrollmentRepository for PostgresEnrollment<'_> {
    async fn create_hashed(
        &self,
        auth: &AuthContext,
        request: &CreateEnrollmentRequest,
        hash: &[u8],
    ) -> Result<DateTime<Utc>, ApiError> {
        let mut tx = self.0.pool.begin().await?;
        postgres_access::require_live(&mut tx, auth).await?;
        lock_live_runtime(&mut tx, auth.account_id, &request.runtime_id).await?;
        postgres_access::require_live(&mut tx, auth).await?;
        let now = Utc::now();
        let expires = now + TimeDelta::seconds(CODE_SECONDS);
        sqlx::query("INSERT INTO mobile_enrollments(id,code_hash,account_id,runtime_id,device_id,device_name,created_at,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(Uuid::now_v7()).bind(hash).bind(auth.account_id).bind(&request.runtime_id).bind(&request.device_id).bind(&request.device_name).bind(now).bind(expires).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(expires)
    }
    async fn redeem_hashed(
        &self,
        hash: &[u8],
        device_id: &str,
        device_name: &str,
    ) -> Result<MobileEnrollmentTokenResponse, ApiError> {
        let mut conn = self.0.pool.acquire().await?;
        let initial = load(&mut conn, hash, false).await?;
        drop(conn);
        initial.validate(device_id, Utc::now())?;
        // Signing can use a remote KMS. Do it before taking database locks.
        let prepared = PreparedSession::new(
            &self.0.tokens,
            initial.account_id,
            device_id,
            ClientKind::Mobile,
            Utc::now(),
        )
        .await?;
        let mut tx = self.0.pool.begin().await?;
        lock_live_runtime(&mut tx, initial.account_id, &initial.runtime_id).await?;
        let current = load(&mut tx, hash, true).await?;
        let now = Utc::now();
        current.validate(device_id, now)?;
        if current != initial {
            return Err(enrollment::invalid());
        }
        let existing:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM mobile_devices WHERE account_id=$1 AND id=$2 AND revoked_at IS NULL)")
            .bind(current.account_id).bind(device_id).fetch_one(&mut *tx).await?;
        if !existing {
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM mobile_devices WHERE account_id=$1 AND revoked_at IS NULL",
            )
            .bind(current.account_id)
            .fetch_one(&mut *tx)
            .await?;
            if count >= self.0.config.limits.max_mobile_devices_per_account {
                return Err(enrollment::device_limit());
            }
        }
        // Preserve hosted re-pairing policy; private mode still refuses
        // revoked installations and requires separate operator approval.
        sqlx::query("INSERT INTO mobile_devices(account_id,id,name,created_at,last_seen_at) VALUES($1,$2,$3,$4,$4) ON CONFLICT(account_id,id) DO UPDATE SET name=EXCLUDED.name,last_seen_at=EXCLUDED.last_seen_at,revoked_at=NULL")
            .bind(current.account_id).bind(device_id).bind(device_name).bind(now).execute(&mut *tx).await?;
        let result=sqlx::query("UPDATE mobile_enrollments SET redeemed_at=$2 WHERE code_hash=$1 AND redeemed_at IS NULL AND expires_at>$2")
            .bind(hash).bind(now).execute(&mut *tx).await?;
        if result.rows_affected() != 1 {
            return Err(enrollment::invalid());
        }
        prepared.persist(&mut tx, device_name, now).await?;
        let account = postgres_summary_in(&mut tx, current.account_id).await?;
        let tokens = prepared.finish(&self.0.tokens, account);
        tx.commit().await?;
        Ok(MobileEnrollmentTokenResponse {
            runtime_id: current.runtime_id,
            tokens,
        })
    }
}
pub(crate) async fn create(
    state: &AppState,
    auth: &AuthContext,
    request: CreateEnrollmentRequest,
) -> Result<EnrollmentResponse, ApiError> {
    EnrollmentService(PostgresEnrollment(state))
        .create(auth, request)
        .await
}
pub(crate) async fn redeem(
    state: &AppState,
    request: RedeemEnrollmentRequest,
) -> Result<MobileEnrollmentTokenResponse, ApiError> {
    EnrollmentService(PostgresEnrollment(state))
        .redeem(request)
        .await
}
