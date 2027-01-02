use chrono::Utc;
use serde_json::{json, Value};

use crate::mobile_access::{
    authenticate_mobile_device_from, negotiate_mobile_protocol, MOBILE_MIN_PROTOCOL_VERSION,
    MOBILE_PROTOCOL_VERSION,
};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::{event, ok_response};

use super::mobile_gateway_surface::mobile_hello_capabilities;
use super::request_payloads::parse_payload;
use super::{ServerActor, ServerCommand};

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MobileHelloRequest {
    protocol_version: i64,
    #[serde(default)]
    min_protocol_version: Option<i64>,
    #[serde(default)]
    max_protocol_version: Option<i64>,
    device_id: String,
    device_token: String,
    #[serde(default)]
    pub(super) cloud_device_id: Option<String>,
    #[serde(default)]
    relay_client_id: Option<String>,
    #[serde(default)]
    supported_tab_kinds: Vec<String>,
}

impl ServerActor {
    pub(super) async fn mobile_access_snapshot(&self, payload: &Value) -> HostResult<Value> {
        let include_network = payload
            .get("includeNetworkStatus")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let status = crate::mobile_access::mobile_status_with_network(
            &self.runtime_store,
            Some(true),
            include_network,
        )
        .await
        .map_err(|error| HostError::state(error.to_string()))?;
        let mut value =
            serde_json::to_value(status).map_err(|error| HostError::state(error.to_string()))?;
        value["connectedRelayDevices"] = self.connected_relay_devices();
        value["relayStatus"] = self.account_push.relay_status.clone();
        Ok(value)
    }

    fn connected_relay_devices(&self) -> Value {
        let mut devices = std::collections::BTreeMap::new();
        for (numeric_id, client) in self
            .clients
            .iter()
            .filter(|(_, client)| client.authenticated)
        {
            let Some(id) = &client.relay_client_id else {
                continue;
            };
            let presence = self.account_push.relay_presence.get(numeric_id);
            devices.insert(
                id.clone(),
                json!({
                    "id": id,
                    "displayName": client.mobile_device_name.as_deref().unwrap_or("Remote Mobile"),
                    "permission": "fullControl",
                    "pairedAt": presence.map(|(connected, _)| *connected).unwrap_or(chrono::DateTime::UNIX_EPOCH),
                    "connectedAt": presence.map(|(connected, _)| connected),
                    "lastSeenAt": presence.map(|(_, activity)| self.access_desk.last_asked(*numeric_id).max(Some(*activity))),
                    "transport": "relay",
                }),
            );
        }
        // Relay authorization belongs to Cloud, never to the local QR-pairing table.
        json!(devices.into_values().collect::<Vec<_>>())
    }

    pub(super) async fn start_mobile_network_snapshot(
        &self,
        client_id: u64,
        request_id: i64,
    ) -> HostResult<()> {
        let mut payload = self
            .mobile_access_snapshot(&json!({"includeNetworkStatus": false}))
            .await?;
        let inbox = self.inbox.clone();
        // Desktop presence refreshes must not block the actor behind overlay CLIs.
        self.deferred_admission.schedule(
            super::deferred_admission::DeferredRequestClass::Bulk,
            "mobile.status.get",
            Some(client_id),
            async move {
                let (tailscale, netbird) =
                    tokio::join!(crate::tailscale::detect(), crate::netbird::detect());
                payload["tailscale"] = json!(tailscale);
                payload["netbird"] = json!(netbird);
                payload["lanAddresses"] =
                    json!(crate::mobile_access::lan_tls::available_addresses()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|ip| ip.to_string())
                        .collect::<Vec<_>>());
                let _ = inbox.send(ServerCommand::MobileStatusFinished {
                    client_id,
                    request_id,
                    payload,
                });
            },
        )?;
        Ok(())
    }

    pub(super) fn finish_mobile_network_snapshot(
        &self,
        client_id: u64,
        request_id: i64,
        mut payload: Value,
    ) {
        if self.require_auth(client_id).is_err() {
            return;
        }
        payload["connectedRelayDevices"] = self.connected_relay_devices();
        payload["relayStatus"] = self.account_push.relay_status.clone();
        self.client_write(client_id, ok_response(request_id, payload));
    }

    pub(super) async fn handle_mobile_hello(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        if !self.is_mobile_client(client_id) {
            return Err(HostError::state(
                "mobile authentication is only available on the mobile gateway.",
            ));
        }
        let request: MobileHelloRequest = parse_payload(payload)?;
        if let Some(relay_id) = self
            .clients
            .get(&client_id)
            .and_then(|c| c.relay_client_id.as_deref())
        {
            if request.relay_client_id.as_deref() != Some(relay_id)
                || request
                    .cloud_device_id
                    .as_deref()
                    .is_some_and(|id| id != relay_id)
            {
                return Err(HostError::unauthorized(
                    "The relay mobile identity is invalid.",
                ));
            }
        }
        let has_range = payload.get("minProtocolVersion").is_some()
            || payload.get("maxProtocolVersion").is_some();
        let client_range = match (request.min_protocol_version, request.max_protocol_version) {
            (Some(min), Some(max)) => Some((min, max)),
            (None, None) if !has_range => None,
            _ => return Err(HostError::state("Invalid mobile protocol version range.")),
        };
        let negotiated_version = negotiate_mobile_protocol(
            request.protocol_version,
            client_range,
            MOBILE_MIN_PROTOCOL_VERSION,
            MOBILE_PROTOCOL_VERSION,
        )
        .ok_or_else(|| {
            if has_range {
                HostError::state(format!(
                    "No compatible mobile protocol version (Host supports {}-{}).",
                    MOBILE_MIN_PROTOCOL_VERSION, MOBILE_PROTOCOL_VERSION
                ))
            } else {
                HostError::state(format!(
                    "Unsupported mobile protocol version: {}",
                    request.protocol_version
                ))
            }
        })?;
        let (device_id, device_name, device) = if let Some(relay_client_id) = request
            .relay_client_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            let client = self
                .clients
                .get(&client_id)
                .ok_or_else(|| HostError::state("Client disconnected."))?;
            if client.relay_client_id.as_deref() != Some(relay_client_id)
                || !request.device_token.trim().is_empty()
            {
                return Err(HostError::state("The relay mobile identity is invalid."));
            }
            (
                relay_client_id.to_string(),
                client
                    .mobile_device_name
                    .clone()
                    .unwrap_or_else(|| "Remote Mobile".to_string()),
                json!({
                    "id": relay_client_id,
                    "displayName": "Remote Mobile",
                    "permission": "fullControl",
                    "pairedAt": Utc::now(),
                    "lastSeenAt": Utc::now(),
                    "revokedAt": Value::Null,
                }),
            )
        } else {
            let peer_ip = self
                .clients
                .get(&client_id)
                .and_then(|client| client.peer_ip.clone());
            let device = authenticate_mobile_device_from(
                &self.runtime_store,
                &request.device_id,
                &request.device_token,
                peer_ip.as_deref(),
            )
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
            (
                device.id.clone(),
                device.display_name.clone(),
                json!(device),
            )
        };
        let binary_frames = payload
            .get("binaryFrames")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if let Some(client) = self.clients.get_mut(&client_id) {
            client.authenticated = true;
            client.binary_frames = binary_frames;
            self.access_desk.admit(
                client_id,
                client.handle.clone(),
                self.runtime_store.clone(),
                device_id.clone(),
                client.relay_client_id.is_some(),
            );
            client.mobile_device_id = Some(device_id);
            client.mobile_device_name = Some(device_name);
            client.cloud_device_id = request
                .cloud_device_id
                .filter(|cloud_device_id| !cloud_device_id.trim().is_empty())
                .or_else(|| client.relay_client_id.clone());
        }
        self.cancel_shutdown_timer();
        self.notice_client_for_lead();
        if binary_frames {
            // The response stays ahead of the in-band frame upgrade.
            self.upgrade_client_to_binary(client_id);
        }
        self.broadcast_authenticated(event("mobileDevicesChanged", json!({})));
        let mut response = json!({
            "protocolVersion": negotiated_version,
            "runtime": "alera",
            "hostName": crate::mobile_access::host_name(),
            "runtimeCapabilities": mobile_hello_capabilities(crate::terminal_host::relay_connection::renewal_enabled()),
            "authenticated": true,
            "binaryFrames": binary_frames,
            "supportedTabKinds": request.supported_tab_kinds,
            "device": device,
        });
        // Keep the exact legacy response shape for clients that do not opt in.
        if has_range {
            response["minProtocolVersion"] = json!(MOBILE_MIN_PROTOCOL_VERSION);
            response["maxProtocolVersion"] = json!(MOBILE_PROTOCOL_VERSION);
        }
        Ok(response)
    }
}
