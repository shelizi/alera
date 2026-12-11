//! Shared pairing protocol. Only a hash of the pairing credential crosses
//! the storage boundary. Adapters own atomic redemption and session creation.
use super::{
    validation::{hash_secret, random_secret, validate_identifier, validate_label},
    AuthContext,
};
use crate::{
    api_models::{
        ClientKind, CreateEnrollmentRequest, EnrollmentResponse, MobileEnrollmentTokenResponse,
        RedeemEnrollmentRequest,
    },
    error::ApiError,
};
use async_trait::async_trait;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{DateTime, Utc};

pub(super) const CODE_SECONDS: i64 = 300;
pub(super) fn invalid() -> ApiError {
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
fn validate_device(id: &str, name: &str) -> Result<(), ApiError> {
    validate_identifier(id, "deviceId")?;
    validate_label(name, "deviceName")?;
    if id.trim() != id || id.is_empty() || id == "~mcp" {
        return Err(ApiError::bad_request(
            "invalid_identifier",
            "The client ID is invalid.",
        ));
    }
    Ok(())
}
pub(super) fn check_device(expected: &str, actual: &str) -> Result<(), ApiError> {
    if expected != actual {
        return Err(ApiError::forbidden(
            "enrollment_device_mismatch",
            "The enrollment belongs to a different mobile installation.",
        ));
    }
    Ok(())
}
pub(super) fn device_limit() -> ApiError {
    ApiError::forbidden(
        "mobile_device_limit_reached",
        "This account has reached its mobile installation limit.",
    )
}

#[async_trait]
pub(super) trait EnrollmentRepository: Send + Sync {
    async fn create_hashed(
        &self,
        auth: &AuthContext,
        request: &CreateEnrollmentRequest,
        hash: &[u8],
    ) -> Result<DateTime<Utc>, ApiError>;
    /// Consume the code, update device state, and persist the new session in
    /// one transaction. Never expose a session from a rolled-back redemption.
    async fn redeem_hashed(
        &self,
        hash: &[u8],
        device_id: &str,
        device_name: &str,
    ) -> Result<MobileEnrollmentTokenResponse, ApiError>;
}
pub(super) struct EnrollmentService<R>(pub R);
impl<R: EnrollmentRepository> EnrollmentService<R> {
    pub(super) async fn create(
        &self,
        auth: &AuthContext,
        request: CreateEnrollmentRequest,
    ) -> Result<EnrollmentResponse, ApiError> {
        auth.require_scope("enrollment:write")?;
        validate_identifier(&request.runtime_id, "runtimeId")?;
        validate_device(&request.device_id, &request.device_name)?;
        if auth.client_kind != ClientKind::Runtime || request.runtime_id != auth.client_id {
            return Err(ApiError::forbidden(
                "runtime_not_owned",
                "The runtime does not belong to this account session.",
            ));
        }
        let code = random_secret("ame_");
        let expires_at = self
            .0
            .create_hashed(auth, &request, &code_hash(&code)?)
            .await?;
        Ok(EnrollmentResponse {
            code,
            expires_at,
            runtime_id: request.runtime_id,
            account_id: auth.account_id,
        })
    }
    pub(super) async fn redeem(
        &self,
        request: RedeemEnrollmentRequest,
    ) -> Result<MobileEnrollmentTokenResponse, ApiError> {
        validate_device(&request.device_id, &request.device_name)?;
        self.0
            .redeem_hashed(
                &code_hash(&request.code)?,
                &request.device_id,
                &request.device_name,
            )
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_pairing_codes_and_device_binding() {
        let code = random_secret("ame_");
        assert_eq!(code_hash(&code).unwrap(), hash_secret(&code));
        for bad in [
            String::new(),
            format!("{code}="),
            format!("art_{}", &code[4..]),
            format!("ame_{}", "a".repeat(43)),
        ] {
            assert!(code_hash(&bad).is_err());
        }
        assert!(check_device("phone", "phone").is_ok());
        assert!(check_device("phone", "other").is_err());
        assert!(validate_device("~mcp", "Phone").is_err());
        assert!(validate_device(" phone", "Phone").is_err());
        assert!(validate_device("phone", "").is_err());
        assert_eq!(CODE_SECONDS, 300);
    }
}
