//! One-use mobile pairing bound to the originating live runtime session.
use super::*;
use crate::api_models::{
    CreateEnrollmentRequest, EnrollmentResponse, MobileEnrollmentTokenResponse,
    RedeemEnrollmentRequest,
};

const CODE_SECONDS: i64 = 300;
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

fn invalid() -> ApiError {
    ApiError::bad_request(
        "invalid_enrollment",
        "The enrollment code is invalid, expired or unavailable.",
    )
}
fn code_hash(code: &str) -> Result<Vec<u8>, ApiError> {
    let encoded = code.strip_prefix("ame_").ok_or_else(invalid)?;
    if encoded.len() != 43
        || !URL_SAFE_NO_PAD
            .decode(encoded)
            .is_ok_and(|b| b.len() == 32 && URL_SAFE_NO_PAD.encode(b) == encoded)
    {
        return Err(invalid());
    }
    Ok(hash_secret(code))
}

// Every redemption, including the final writer transaction, requires the
// issuing runtime account, key, approval and login family to still be live.
async fn load(conn: &mut SqliteConnection, hash: &[u8], now: i64) -> Result<Enrollment, ApiError> {
    sqlx::query_as("SELECT f.account_id,e.family_id,e.runtime_id,e.device_id,e.expires_at,e.runtime_key_version
        FROM mobile_enrollments e
        JOIN refresh_token_families f ON f.id=e.family_id AND f.client_kind='runtime' AND f.client_id=e.runtime_id
        JOIN accounts a ON a.id=f.account_id
        JOIN relay_devices d ON d.account_id=f.account_id AND d.kind='runtime' AND d.id=e.runtime_id
        JOIN refresh_tokens t ON t.family_id=f.id AND t.used_at IS NULL
        WHERE e.code_hash=? AND e.redeemed_at IS NULL AND e.expires_at>?
          AND a.revoked_at IS NULL AND d.revoked_at IS NULL AND d.relay_enabled=1
          AND d.key_version=e.runtime_key_version AND d.public_key IS NOT NULL
          AND f.revoked_at IS NULL AND f.absolute_expires_at>? AND t.inactivity_expires_at>?")
        .bind(hash).bind(now).bind(now).bind(now).fetch_optional(conn).await?.ok_or_else(invalid)
}

impl SqliteAuth {
    pub(crate) async fn create_enrollment(
        &self,
        auth: &AuthContext,
        request: CreateEnrollmentRequest,
    ) -> Result<EnrollmentResponse, ApiError> {
        auth.require_scope("enrollment:write")?;
        validate_client(&request.device_id, &request.device_name)?;
        if auth.client_kind != ClientKind::Runtime || request.runtime_id != auth.client_id {
            return Err(ApiError::forbidden(
                "runtime_not_owned",
                "The runtime does not belong to this account session.",
            ));
        }
        let code = random_secret("ame_");
        let mut tx = self.store.pool().begin_with("BEGIN IMMEDIATE").await?;
        require_live(&mut tx, auth).await?;
        let version:Option<i32>=sqlx::query_scalar("SELECT key_version FROM relay_devices WHERE account_id=? AND kind='runtime' AND id=? AND relay_enabled=1 AND revoked_at IS NULL AND public_key IS NOT NULL")
            .bind(auth.account_id.to_string()).bind(&auth.client_id).fetch_optional(&mut *tx).await?;
        let version = version.ok_or_else(denied)?;
        let now = Utc::now().timestamp();
        sqlx::query("DELETE FROM mobile_enrollments WHERE expires_at<=?")
            .bind(now)
            .execute(&mut *tx)
            .await?;
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mobile_enrollments")
            .fetch_one(&mut *tx)
            .await?;
        let account_count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM mobile_enrollments e JOIN refresh_token_families f ON f.id=e.family_id WHERE f.account_id=?")
            .bind(auth.account_id.to_string()).fetch_one(&mut *tx).await?;
        if total >= MAX_CODES || account_count >= MAX_CODES_PER_ACCOUNT {
            return Err(ApiError::too_many(
                "enrollment_limit",
                "Too many recent enrollment codes.",
            ));
        }
        // Do not allow pairing to revive a revoked installation.
        let revoked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM relay_devices WHERE account_id=? AND kind='mobile' AND id=? AND revoked_at IS NOT NULL)")
            .bind(auth.account_id.to_string()).bind(&request.device_id).fetch_one(&mut *tx).await?;
        if revoked {
            return Err(denied());
        }
        let expires = now + CODE_SECONDS;
        sqlx::query("INSERT INTO mobile_enrollments(code_hash,family_id,runtime_id,runtime_key_version,device_id,created_at,expires_at) VALUES(?,?,?,?,?,?,?)")
            .bind(hash_secret(&code)).bind(auth.family_id.to_string()).bind(&auth.client_id).bind(version)
            .bind(&request.device_id).bind(now).bind(expires).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(EnrollmentResponse {
            code,
            expires_at: timestamp(expires)?,
            runtime_id: request.runtime_id,
            account_id: auth.account_id,
        })
    }

    pub(crate) async fn redeem_enrollment(
        &self,
        request: RedeemEnrollmentRequest,
    ) -> Result<MobileEnrollmentTokenResponse, ApiError> {
        validate_client(&request.device_id, &request.device_name)?;
        let hash = code_hash(&request.code)?;
        let mut conn = self.store.pool().acquire().await?;
        let initial = load(&mut conn, &hash, Utc::now().timestamp()).await?;
        drop(conn);
        if initial.device_id != request.device_id {
            return Err(ApiError::forbidden(
                "enrollment_device_mismatch",
                "The enrollment belongs to a different mobile installation.",
            ));
        }
        let account = uuid(&initial.account_id)?;
        let session = Session {
            account,
            family: Uuid::now_v7(),
            client: request.device_id.clone(),
            kind: ClientKind::Mobile,
            authenticated_at: Utc::now().timestamp(),
        };
        // A signer failure leaves the pairing code redeemable. No network
        // signing call holds a SQLite write transaction.
        let access_token = session.sign(&self.tokens).await?;
        let refresh_token = random_secret("art_");
        let mut tx = self.store.pool().begin_with("BEGIN IMMEDIATE").await?;
        let now = Utc::now().timestamp();
        let current = load(&mut tx, &hash, now).await?;
        if current != initial {
            return Err(invalid());
        }
        let existing: Option<(Option<i64>,)> = sqlx::query_as(
            "SELECT revoked_at FROM relay_devices WHERE account_id=? AND kind='mobile' AND id=?",
        )
        .bind(&current.account_id)
        .bind(&request.device_id)
        .fetch_optional(&mut *tx)
        .await?;
        match existing {
            Some((Some(_),)) => return Err(denied()),
            Some((None,)) => {} // Preserve existing key, name and approval.
            None => {
                let count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM relay_devices WHERE account_id=? AND kind='mobile' AND revoked_at IS NULL")
                    .bind(&current.account_id).fetch_one(&mut *tx).await?;
                if count >= MAX_MOBILE_DEVICES {
                    return Err(ApiError::forbidden(
                        "mobile_device_limit_reached",
                        "This account has reached its mobile installation limit.",
                    ));
                }
                sqlx::query("INSERT INTO relay_devices(account_id,kind,id,name,created_at,updated_at) VALUES(?,'mobile',?,?,?,?)")
                    .bind(&current.account_id).bind(&request.device_id).bind(&request.device_name).bind(now).bind(now).execute(&mut *tx).await?;
            }
        }
        let result=sqlx::query("UPDATE mobile_enrollments SET redeemed_at=? WHERE code_hash=? AND redeemed_at IS NULL AND expires_at>?")
            .bind(now).bind(&hash).bind(now).execute(&mut *tx).await?;
        if result.rows_affected() != 1 {
            return Err(invalid());
        }
        insert_family(&mut tx, &session, &refresh_token, now).await?;
        let summary = account_summary(&mut tx, account).await?;
        tx.commit().await?;
        Ok(MobileEnrollmentTokenResponse {
            runtime_id: current.runtime_id,
            tokens: session.envelope(&self.tokens, summary, access_token, refresh_token),
        })
    }
}
