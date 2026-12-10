//! One-use mobile pairing bound to the originating live runtime session.
use super::*;
use crate::api_models::{
    CreateEnrollmentRequest, EnrollmentResponse, MobileEnrollmentTokenResponse,
    RedeemEnrollmentRequest,
};
use crate::auth::enrollment::{
    self, invalid, EnrollmentRepository, EnrollmentService, CODE_SECONDS,
};
use async_trait::async_trait;

const MAX_CODES: i64 = 1024;
const MAX_CODES_PER_ACCOUNT: i64 = 64;
const MAX_MOBILE_DEVICES: i64 = 32;

#[derive(FromRow, PartialEq, Eq)]
struct Enrollment {
    account_id: String,
    family_id: String,
    runtime_id: String,
    device_id: String,
    expires_at: i64,
    runtime_key_version: i32,
}

// Every redemption, including the final writer transaction, requires the
// issuing runtime account, key, approval and login family to still be live.
async fn load(conn: &mut PgConnection, hash: &[u8], now: i64) -> Result<Enrollment, ApiError> {
    sqlx::query_as("SELECT f.account_id,e.family_id,e.runtime_id,e.device_id,e.expires_at,e.runtime_key_version
        FROM mobile_enrollments e
        JOIN refresh_token_families f ON f.id=e.family_id AND f.client_kind='runtime' AND f.client_id=e.runtime_id
        JOIN accounts a ON a.id=f.account_id
        JOIN relay_devices d ON d.account_id=f.account_id AND d.kind='runtime' AND d.id=e.runtime_id
        JOIN refresh_tokens t ON t.family_id=f.id AND t.used_at IS NULL
        WHERE e.code_hash=$1 AND e.redeemed_at IS NULL AND e.expires_at>$2
          AND a.revoked_at IS NULL AND d.revoked_at IS NULL AND d.relay_enabled=TRUE
          AND d.key_version=e.runtime_key_version AND d.public_key IS NOT NULL
          AND f.revoked_at IS NULL AND f.absolute_expires_at>$3 AND t.inactivity_expires_at>$4")
        .bind(hash).bind(now).bind(now).bind(now).fetch_optional(conn).await?.ok_or_else(invalid)
}

struct PrivatePostgresEnrollment<'a>(&'a PrivatePostgresAuth);
#[async_trait]
impl EnrollmentRepository for PrivatePostgresEnrollment<'_> {
    async fn create_hashed(
        &self,
        auth: &AuthContext,
        request: &CreateEnrollmentRequest,
        hash: &[u8],
    ) -> Result<DateTime<Utc>, ApiError> {
        let mut tx = self.0.store.write().await?;
        require_live(&mut tx, auth).await?;
        let version:Option<i32>=sqlx::query_scalar("SELECT key_version FROM relay_devices WHERE account_id=$1 AND kind='runtime' AND id=$2 AND relay_enabled=TRUE AND revoked_at IS NULL AND public_key IS NOT NULL")
            .bind(auth.account_id.to_string()).bind(&auth.client_id).fetch_optional(&mut *tx).await?;
        let version = version.ok_or_else(denied)?;
        let now = Utc::now().timestamp();
        sqlx::query("DELETE FROM mobile_enrollments WHERE expires_at<=$1")
            .bind(now)
            .execute(&mut *tx)
            .await?;
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mobile_enrollments")
            .fetch_one(&mut *tx)
            .await?;
        let account_count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM mobile_enrollments e JOIN refresh_token_families f ON f.id=e.family_id WHERE f.account_id=$1")
            .bind(auth.account_id.to_string()).fetch_one(&mut *tx).await?;
        if total >= MAX_CODES || account_count >= MAX_CODES_PER_ACCOUNT {
            return Err(ApiError::too_many(
                "enrollment_limit",
                "Too many recent enrollment codes.",
            ));
        }
        // Do not allow pairing to revive a revoked installation.
        let revoked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM relay_devices WHERE account_id=$1 AND kind='mobile' AND id=$2 AND revoked_at IS NOT NULL)")
            .bind(auth.account_id.to_string()).bind(&request.device_id).fetch_one(&mut *tx).await?;
        if revoked {
            return Err(denied());
        }
        let expires = now + CODE_SECONDS;
        sqlx::query("INSERT INTO mobile_enrollments(code_hash,family_id,runtime_id,runtime_key_version,device_id,created_at,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7)")
            .bind(hash).bind(auth.family_id.to_string()).bind(&auth.client_id).bind(version)
            .bind(&request.device_id).bind(now).bind(expires).execute(&mut *tx).await?;
        tx.commit().await?;
        timestamp(expires)
    }
    async fn redeem_hashed(
        &self,
        hash: &[u8],
        device_id: &str,
        device_name: &str,
    ) -> Result<MobileEnrollmentTokenResponse, ApiError> {
        let mut conn = self.0.store.pool().acquire().await?;
        let initial = load(&mut conn, hash, Utc::now().timestamp()).await?;
        drop(conn);
        enrollment::check_device(&initial.device_id, device_id)?;
        let account = uuid(&initial.account_id)?;
        let session = Session {
            account,
            family: Uuid::now_v7(),
            client: device_id.to_owned(),
            kind: ClientKind::Mobile,
            authenticated_at: Utc::now().timestamp(),
        };
        // A signer failure leaves the pairing code redeemable. No network
        // signing call holds a PostgreSQL write transaction.
        let access_token = session.sign(&self.0.tokens).await?;
        let refresh_token = random_refresh_token();
        let mut tx = self.0.store.write().await?;
        let now = Utc::now().timestamp();
        let current = load(&mut tx, hash, now).await?;
        if current != initial {
            return Err(invalid());
        }
        let existing: Option<(Option<i64>,)> = sqlx::query_as(
            "SELECT revoked_at FROM relay_devices WHERE account_id=$1 AND kind='mobile' AND id=$2",
        )
        .bind(&current.account_id)
        .bind(device_id)
        .fetch_optional(&mut *tx)
        .await?;
        match existing {
            Some((Some(_),)) => return Err(denied()),
            Some((None,)) => {} // Preserve existing key, name and approval.
            None => {
                let count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM relay_devices WHERE account_id=$1 AND kind='mobile' AND revoked_at IS NULL")
                    .bind(&current.account_id).fetch_one(&mut *tx).await?;
                if count >= MAX_MOBILE_DEVICES {
                    return Err(enrollment::device_limit());
                }
                sqlx::query("INSERT INTO relay_devices(account_id,kind,id,name,created_at,updated_at) VALUES($1,'mobile',$2,$3,$4,$5)")
                    .bind(&current.account_id).bind(device_id).bind(device_name).bind(now).bind(now).execute(&mut *tx).await?;
            }
        }
        let result=sqlx::query("UPDATE mobile_enrollments SET redeemed_at=$1 WHERE code_hash=$2 AND redeemed_at IS NULL AND expires_at>$3")
            .bind(now).bind(hash).bind(now).execute(&mut *tx).await?;
        if result.rows_affected() != 1 {
            return Err(invalid());
        }
        insert_family(&mut tx, &session, &refresh_token, now).await?;
        let summary = account_summary(&mut tx, account).await?;
        tx.commit().await?;
        Ok(MobileEnrollmentTokenResponse {
            runtime_id: current.runtime_id,
            tokens: session.envelope(&self.0.tokens, summary, access_token, refresh_token),
        })
    }
}

impl PrivatePostgresAuth {
    pub(crate) async fn create_enrollment(
        &self,
        auth: &AuthContext,
        request: CreateEnrollmentRequest,
    ) -> Result<EnrollmentResponse, ApiError> {
        EnrollmentService(PrivatePostgresEnrollment(self))
            .create(auth, request)
            .await
    }
    pub(crate) async fn redeem_enrollment(
        &self,
        request: RedeemEnrollmentRequest,
    ) -> Result<MobileEnrollmentTokenResponse, ApiError> {
        EnrollmentService(PrivatePostgresEnrollment(self))
            .redeem(request)
            .await
    }
}
