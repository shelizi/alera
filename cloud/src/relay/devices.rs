//! Device management by the account owner. A password alone must never approve
//! a device, and device ids are visible to any session of the account, so each
//! change also needs proof of an approved device's private relay key.
use super::challenges::{proof_required, Purpose};
pub(crate) use super::challenges::{DeviceChallenge, DeviceChallenges};
use crate::{
    api_models::{ClientKind, PeerHostSummary, PeerHostsResponse},
    auth::AuthContext,
    error::ApiError,
    mcp_relay::McpRelay,
};
use async_trait::async_trait;
#[cfg(test)]
use aws_lc_rs::agreement::{agree, PrivateKey, UnparsedPublicKey, X25519};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::DateTime;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_NAME: usize = 64;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum DeviceAction {
    Approve,
    Disable,
    Rename,
    Remove,
}
impl DeviceAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Disable => "disable",
            Self::Rename => "rename",
            Self::Remove => "remove",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ChangeDeviceRequest {
    pub challenge_id: Uuid,
    pub proof: String,
    pub action: DeviceAction,
    pub kind: ClientKind,
    pub id: String,
    /// The reviewed public key when approving, the new name when renaming.
    #[serde(default)]
    pub value: String,
}

#[derive(sqlx::FromRow)]
pub(crate) struct DeviceRecord {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub public_key: Option<Vec<u8>>,
    pub relay_enabled: bool,
    pub created_at: i64,
    #[allow(dead_code)] // Both engines select it with the row; nothing reads it yet.
    pub updated_at: i64,
    pub last_connected_at: Option<i64>,
    pub last_ip: Option<String>,
}

impl DeviceRecord {
    fn last_connection_time(&self) -> Result<Option<DateTime<chrono::Utc>>, ApiError> {
        self.last_connected_at
            .map(|timestamp| {
                DateTime::from_timestamp(timestamp, 0)
                    .ok_or_else(|| ApiError::internal(anyhow::anyhow!("invalid timestamp")))
            })
            .transpose()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DeviceSummary {
    kind: String,
    platform: &'static str,
    id: String,
    name: String,
    public_key: Option<String>,
    approved: bool,
    online: bool,
    created_at: DateTime<chrono::Utc>,
    last_seen_at: Option<DateTime<chrono::Utc>>,
    last_ip: Option<String>,
}
#[derive(Serialize)]
pub(crate) struct DeviceList {
    devices: Vec<DeviceSummary>,
}

/// What a device calls itself, for display only: browsers and phones share one
/// kind and the same rights. Browsers from before the `web-` ids go by name.
pub(crate) fn device_platform(kind: &str, id: &str, name: &str) -> &'static str {
    if kind == ClientKind::Runtime.as_str() {
        "desktop"
    } else if id.starts_with("web-") || name == "Alera Web" {
        "web"
    } else {
        "phone"
    }
}

/// The calling device as the owner approved it.
#[derive(sqlx::FromRow)]
pub(crate) struct ApprovedDevice {
    pub public_key: Vec<u8>,
    /// A computer that MCP clients may reach has to prove its key.
    pub proof_required: bool,
}

/// A change whose proof was verified against `actor_key`. The adapter must
/// apply it only while that key is still the actor's approved key.
pub(crate) struct ProvenChange {
    pub actor_key: Vec<u8>,
    pub kind: ClientKind,
    pub id: String,
    pub change: DeviceChange,
}
pub(crate) enum DeviceChange {
    Approve { reviewed_key: Vec<u8> },
    Disable,
    Rename { name: String },
    Remove,
}

#[async_trait]
pub(crate) trait DeviceRepository: Send + Sync {
    /// Refused unless the calling device is approved.
    async fn approved_device(&self, auth: &AuthContext) -> Result<ApprovedDevice, ApiError>;
    /// Every device not removed; refused unless the caller is approved.
    async fn list(&self, auth: &AuthContext) -> Result<Vec<DeviceRecord>, ApiError>;
    /// Returns false when the device is gone or no longer matches the review.
    async fn apply(&self, auth: &AuthContext, change: &ProvenChange) -> Result<bool, ApiError>;
}

pub(crate) fn not_approved() -> ApiError {
    ApiError::forbidden(
        "relay_disabled",
        "This requires an approved registered device.",
    )
}
fn invalid_change() -> ApiError {
    ApiError::bad_request("invalid_device_change", "The device change is invalid.")
}
/// Devices are approved at a desktop. A browser may list, rename and turn off
/// devices, so a stolen browser session cannot let another device in.
fn require_approver(auth: &AuthContext, action: DeviceAction) -> Result<(), ApiError> {
    if action == DeviceAction::Approve && auth.client_kind != ClientKind::Runtime {
        return Err(ApiError::forbidden(
            "desktop_approval_required",
            "Approve this device in the Alera desktop app.",
        ));
    }
    Ok(())
}

fn verify(
    challenges: &DeviceChallenges,
    auth: &AuthContext,
    device_key: &[u8],
    request: &ChangeDeviceRequest,
) -> Result<(), ApiError> {
    challenges.verify(
        auth,
        Purpose::DeviceChange,
        device_key,
        request.challenge_id,
        &request.proof,
        &[
            request.action.as_str(),
            request.kind.as_str(),
            &request.id,
            &request.value,
        ],
    )
}

fn parse_change(
    auth: &AuthContext,
    request: &ChangeDeviceRequest,
) -> Result<DeviceChange, ApiError> {
    let own = request.kind == auth.client_kind && request.id == auth.client_id;
    if own && request.action != DeviceAction::Rename {
        return Err(ApiError::conflict(
            "own_device",
            "Use another approved device to change this one.",
        ));
    }
    match request.action {
        DeviceAction::Approve => URL_SAFE_NO_PAD
            .decode(&request.value)
            .ok()
            .filter(|key| key.len() == 32)
            .map(|reviewed_key| DeviceChange::Approve { reviewed_key })
            .ok_or_else(invalid_change),
        DeviceAction::Rename => {
            let name = request.value.trim();
            if name.is_empty()
                || name.chars().count() > MAX_NAME
                || name.chars().any(char::is_control)
            {
                return Err(ApiError::bad_request(
                    "invalid_device_name",
                    format!("Use a name of 1 to {MAX_NAME} characters."),
                ));
            }
            Ok(DeviceChange::Rename { name: name.into() })
        }
        _ if !request.value.is_empty() => Err(invalid_change()),
        DeviceAction::Disable => Ok(DeviceChange::Disable),
        // Removal is permanent for a device id. A phone or browser can enroll
        // under a new one, but a Host keeps its id and would be locked out.
        DeviceAction::Remove if request.kind == ClientKind::Runtime => Err(ApiError::bad_request(
            "host_not_removable",
            "Turn off access to this Host instead.",
        )),
        DeviceAction::Remove => Ok(DeviceChange::Remove),
    }
}

pub(crate) struct DeviceService<'a, R> {
    pub repository: R,
    pub relay: &'a McpRelay,
    pub challenges: &'a DeviceChallenges,
}
impl<R: DeviceRepository> DeviceService<'_, R> {
    pub(crate) async fn list(&self, auth: &AuthContext) -> Result<DeviceList, ApiError> {
        auth.require_scope("relay:identity")?;
        self.require_approved(auth).await?;
        let records = self.repository.list(auth).await?;
        let online = self.relay.online_runtimes(auth.account_id);
        let devices = records
            .into_iter()
            .map(|r| {
                Ok(DeviceSummary {
                    online: r.kind == ClientKind::Runtime.as_str() && online.contains(&r.id),
                    created_at: DateTime::from_timestamp(r.created_at, 0)
                        .ok_or_else(|| ApiError::internal(anyhow::anyhow!("invalid timestamp")))?,
                    last_seen_at: r.last_connection_time()?,
                    last_ip: r.last_ip,
                    public_key: r.public_key.map(|key| URL_SAFE_NO_PAD.encode(key)),
                    approved: r.relay_enabled,
                    platform: device_platform(&r.kind, &r.id, &r.name),
                    kind: r.kind,
                    id: r.id,
                    name: r.name,
                })
            })
            .collect::<Result<_, ApiError>>()?;
        Ok(DeviceList { devices })
    }
    /// The other approved Hosts of the account. Only an approved Host may ask.
    pub(crate) async fn peer_hosts(
        &self,
        auth: &AuthContext,
    ) -> Result<PeerHostsResponse, ApiError> {
        auth.require_scope("relay:identity")?;
        if auth.client_kind != ClientKind::Runtime {
            return Err(ApiError::forbidden(
                "runtime_client_required",
                "Only a Host can look for other Hosts.",
            ));
        }
        self.require_approved(auth).await?;
        let records = self.repository.list(auth).await?;
        let online = self.relay.online_runtimes(auth.account_id);
        let hosts = records
            .into_iter()
            .filter(|r| r.kind == ClientKind::Runtime.as_str() && r.relay_enabled)
            .filter(|r| r.id != auth.client_id)
            .filter_map(|r| {
                let last_seen_at = r.last_connection_time().ok()?;
                Some(PeerHostSummary {
                    online: online.contains(&r.id),
                    last_seen_at,
                    relay_public_key: URL_SAFE_NO_PAD.encode(r.public_key?),
                    id: r.id,
                    name: r.name,
                })
            })
            .collect();
        Ok(PeerHostsResponse { hosts })
    }
    pub(crate) async fn require_approved(&self, auth: &AuthContext) -> Result<(), ApiError> {
        let device = self.repository.approved_device(auth).await?;
        if device.proof_required && !self.challenges.has_proven(auth, &device.public_key)? {
            return Err(proof_required());
        }
        Ok(())
    }
    pub(crate) async fn challenge(&self, auth: &AuthContext) -> Result<DeviceChallenge, ApiError> {
        auth.require_scope("relay:identity")?;
        let device = self.repository.approved_device(auth).await?;
        self.challenges
            .issue(auth, Purpose::DeviceChange, &device.public_key)
    }
    /// For a computer that is about to ask for a relay grant.
    pub(crate) async fn relay_challenge(
        &self,
        auth: &AuthContext,
    ) -> Result<DeviceChallenge, ApiError> {
        auth.require_scope("relay:grant")?;
        if auth.client_kind != ClientKind::Runtime {
            return Err(ApiError::forbidden(
                "runtime_client_required",
                "Only a Host proves its key for a connection.",
            ));
        }
        let device = self.repository.approved_device(auth).await?;
        self.challenges
            .issue(auth, Purpose::RelayGrant, &device.public_key)
    }
    pub(crate) async fn change(
        &self,
        auth: &AuthContext,
        request: ChangeDeviceRequest,
    ) -> Result<(), ApiError> {
        auth.require_scope("relay:identity")?;
        require_approver(auth, request.action)?;
        let actor_key = self.repository.approved_device(auth).await?.public_key;
        verify(self.challenges, auth, &actor_key, &request)?;
        let proven = ProvenChange {
            actor_key,
            change: parse_change(auth, &request)?,
            kind: request.kind,
            id: request.id,
        };
        if !self.repository.apply(auth, &proven).await? {
            return Err(ApiError::conflict(
                "device_changed",
                "This device has changed. Refresh the list and review it again.",
            ));
        }
        tracing::info!(
            action = request.action.as_str(),
            "account owner changed a device"
        );
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn test_proof(
    device: &PrivateKey,
    challenge_key: &[u8],
    fields: &[&str],
) -> Result<String, ApiError> {
    use super::challenges::{invalid_proof, proof_mac};
    use hmac::Mac;
    let failed = |_| invalid_proof();
    let device_key = device.compute_public_key().map_err(failed)?;
    let mac = agree(
        device,
        UnparsedPublicKey::new(&X25519, challenge_key),
        invalid_proof(),
        |shared| proof_mac(shared, challenge_key, device_key.as_ref(), fields),
    )?;
    Ok(URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `device_key_proof_test.dart` pins the same bytes, so the browser and
    /// the server cannot drift apart.
    #[test]
    fn proof_matches_the_fixed_vector_shared_with_dart() {
        let device = PrivateKey::from_private_key(&X25519, &[1; 32]).unwrap();
        let challenge = PrivateKey::from_private_key(&X25519, &[2; 32]).unwrap();
        let fields = [
            "challenge",
            "account",
            "browser",
            "rename",
            "mobile",
            "phone",
            "手機",
        ];
        let public = challenge.compute_public_key().unwrap();
        assert_eq!(
            test_proof(&device, public.as_ref(), &fields).unwrap(),
            "NQzqiWMZPEf_DESggT1OARHfjT2MlYccIULauuQM_rQ"
        );
    }

    #[test]
    fn browser_with_model_name_keeps_web_platform() {
        assert_eq!(
            device_platform("mobile", "web-123", "Chrome・Windows"),
            "web"
        );
        assert_eq!(
            device_platform("mobile", "inst-1", "Google Pixel 8"),
            "phone"
        );
        assert_eq!(device_platform("runtime", "rt-1", "Office"), "desktop");
    }

    #[test]
    fn missing_last_connection_stays_unknown_after_other_device_updates() {
        let record = DeviceRecord {
            kind: "runtime".into(),
            id: "host-1".into(),
            name: "Host".into(),
            public_key: None,
            relay_enabled: true,
            created_at: 1_700_000_000,
            updated_at: 1_700_000_900,
            last_connected_at: None,
            last_ip: None,
        };
        assert!(record.last_connection_time().unwrap().is_none());
    }
}
