//! Shared device identity and runtime discovery service. Deployment-specific
//! device approval, online presence and storage transactions belong to adapters.
use crate::{
    api_models::{
        ClientKind, RegisterRelayIdentityRequest, RelayIdentityResponse, RuntimeDiscoveryResponse,
        RuntimeRelaySummary,
    },
    auth::AuthContext,
    error::ApiError,
};
use async_trait::async_trait;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Utc};

pub(crate) struct DeviceKey {
    pub bytes: Vec<u8>,
    pub version: i32,
    /// A new name of a computer, already cut to what is shown elsewhere.
    pub name: Option<String>,
}

fn device_name(name: Option<String>) -> Option<String> {
    let name: String = name?.chars().filter(|c| !c.is_control()).take(64).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

impl DeviceKey {
    fn parse(request: RegisterRelayIdentityRequest) -> Result<Self, ApiError> {
        if !(1..=1_000_000).contains(&request.key_version) {
            return Err(ApiError::bad_request(
                "invalid_relay_key_version",
                "The relay identity key version is invalid.",
            ));
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(&request.public_key)
            .ok()
            .filter(|b| b.len() == 32 && URL_SAFE_NO_PAD.encode(b) == request.public_key)
            .ok_or_else(|| {
                ApiError::bad_request(
                    "invalid_relay_public_key",
                    "The relay identity public key must contain 32 bytes.",
                )
            })?;
        Ok(Self {
            bytes,
            version: request.key_version,
            name: device_name(request.name),
        })
    }
    // Call within the adapter's write transaction, after serializing writers.
    // A keyless pending device is a first registration, not a rotation.
    pub(crate) fn check_existing(
        &self,
        old_key: Option<&[u8]>,
        old_version: Option<i32>,
    ) -> Result<bool, ApiError> {
        match (old_key, old_version) {
            (None, None) => Ok(false),
            (Some(key), Some(version)) => {
                if self.version < version
                    || (self.version == version && self.bytes.as_slice() != key)
                {
                    return Err(ApiError::conflict(
                        "relay_key_rotation_conflict",
                        "The relay identity key version conflicts with the registered key.",
                    ));
                }
                Ok(self.version != version || self.bytes.as_slice() != key)
            }
            _ => Err(ApiError::internal(anyhow::anyhow!(
                "inconsistent stored device key"
            ))),
        }
    }
}

#[derive(sqlx::FromRow)]
pub(crate) struct RuntimeRecord {
    pub id: String,
    pub name: String,
    pub last_seen_at: DateTime<Utc>,
    pub public_key: Vec<u8>,
    pub key_version: i32,
}

#[async_trait]
pub(crate) trait DeviceIdentityRepository: Send + Sync {
    async fn register(&self, auth: &AuthContext, key: &DeviceKey) -> Result<(), ApiError>;
    async fn discover(&self, auth: &AuthContext) -> Result<Vec<RuntimeRecord>, ApiError>;
}

pub(crate) struct DeviceIdentityService<R>(pub R);
impl<R: DeviceIdentityRepository> DeviceIdentityService<R> {
    pub(crate) async fn register(
        &self,
        auth: &AuthContext,
        request: RegisterRelayIdentityRequest,
    ) -> Result<RelayIdentityResponse, ApiError> {
        auth.require_scope("relay:identity")?;
        let key = DeviceKey::parse(request)?;
        self.0.register(auth, &key).await?;
        Ok(RelayIdentityResponse {
            client_id: auth.client_id.clone(),
            client_kind: auth.client_kind.as_str().into(),
            public_key: URL_SAFE_NO_PAD.encode(key.bytes),
            key_version: key.version,
        })
    }
    pub(crate) async fn discover(
        &self,
        auth: &AuthContext,
    ) -> Result<RuntimeDiscoveryResponse, ApiError> {
        auth.require_scope("runtime:discover")?;
        if auth.client_kind != ClientKind::Mobile {
            return Err(ApiError::forbidden(
                "mobile_client_required",
                "Runtime discovery is available only to mobile clients.",
            ));
        }
        let runtimes = self
            .0
            .discover(auth)
            .await?
            .into_iter()
            .map(|row| RuntimeRelaySummary {
                id: row.id,
                name: row.name,
                last_seen_at: row.last_seen_at,
                relay_public_key: URL_SAFE_NO_PAD.encode(row.public_key),
                relay_key_version: row.key_version,
            })
            .collect();
        Ok(RuntimeDiscoveryResponse { runtimes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_device_key_rules_reject_invalid_downgrades_and_same_version_replacement() {
        let make = |bytes: Vec<u8>, version| {
            DeviceKey::parse(RegisterRelayIdentityRequest {
                public_key: URL_SAFE_NO_PAD.encode(bytes),
                key_version: version,
                name: None,
            })
        };
        assert!(make(vec![1; 31], 1).is_err());
        assert!(make(vec![1; 32], 0).is_err());
        assert!(make(vec![1; 32], 1_000_001).is_err());
        let key = make(vec![1; 32], 2).unwrap();
        assert!(!key.check_existing(None, None).unwrap());
        assert!(!key.check_existing(Some(&[1; 32]), Some(2)).unwrap());
        assert!(key.check_existing(Some(&[2; 32]), Some(2)).is_err());
        assert!(key.check_existing(Some(&[1; 32]), Some(3)).is_err());
        assert!(key.check_existing(Some(&[2; 32]), Some(1)).unwrap());
        assert!(key.check_existing(Some(&[1; 32]), None).is_err());
        assert!(DeviceKey::parse(RegisterRelayIdentityRequest {
            public_key: format!("{}=", URL_SAFE_NO_PAD.encode([1; 32])),
            key_version: 1,
            name: None
        })
        .is_err());
    }
}
