//! Local-only desktop account and device projections. Cloud operations remain
//! disabled by the privacy portable Host. Status never returns credentials.
//! Only explicit pairing creation returns a one-time grant through a local pipe.
use crate::runtime_host_client::RuntimeHostRpcClient;
use serde_json::{json, Value};

fn safe_text(value: &Value, limit: usize) -> Option<&str> {
    value
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= limit && !s.chars().any(char::is_control))
}

fn optional_text(value: &Value, limit: usize) -> Option<Value> {
    if value.is_null() {
        Some(Value::Null)
    } else {
        safe_text(value, limit).map(|s| json!(s))
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn account_projection(account: &Value, settings: &Value) -> Option<Value> {
    let connected = account["connected"].as_bool()?;
    let identity = if connected {
        let a = &account["account"];
        let providers = a["providers"].as_array()?;
        if providers.len() > 2
            || providers
                .iter()
                .any(|p| !matches!(p.as_str(), Some("google" | "github")))
        {
            return None;
        }
        json!({"email":safe_text(&a["email"],320)?, "providers":providers, "runtimeId":safe_text(&a["runtimeId"],128)?})
    } else {
        if !account["account"].is_null() {
            return None;
        }
        Value::Null
    };
    let push = &settings["mobilePushNotifications"];
    Some(json!({
        "identity":identity,
        "cloudEnabled":false,
        "signInPending":account["signInPending"].as_bool()?,
        "push":{"enabled":false,"attention":push["attention"].as_bool()?,
            "done":push["done"].as_bool()?, "terminalExit":push["terminalExit"].as_bool()?},
    }))
}

fn gateway_projection(settings: &Value) -> Option<Value> {
    let mode = settings["endpointMode"].as_str()?;
    let endpoint = settings["netbirdEndpoint"].as_str()?;
    if !matches!(
        mode,
        "loopback" | "tailscale" | "netbird" | "lan" | "manual"
    ) || !matches!(endpoint, "ip" | "dns" | "interface")
    {
        return None;
    }
    Some(json!({"enabled":settings["enabled"].as_bool()?,
        "bindHost":safe_text(&settings["bindHost"],256)?,
        "port":settings["port"].as_u64().filter(|n|(1..=65535).contains(n))?,
        "endpointMode":mode,"netbirdEndpoint":endpoint,
        "remoteAccessEnabled":settings["remoteAccessEnabled"].as_bool()?}))
}

// Relay presence is a read-only snapshot, not part of the local pairing
// inventory. Never forward credentials or derive local device permissions.
// Missing or invalid snapshots are unknown, not an empty device list.
fn relay_presence_projection(data: &Value) -> Option<Vec<Value>> {
    let rows = data.get("connectedRelayDevices")?.as_array()?;
    if rows.len() > 512 {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let mut devices = Vec::with_capacity(rows.len());
    for row in rows {
        let id = safe_text(&row["id"], 128)?;
        if row["transport"] != "relay" || !seen.insert(id) {
            return None;
        }
        let timestamp = |value: &Value| -> Option<Value> {
            if value.is_null() {
                return Some(Value::Null);
            }
            let text = safe_text(value, 64)?;
            chrono::DateTime::parse_from_rfc3339(text).ok()?;
            Some(json!(text))
        };
        devices.push(json!({
            "displayName": safe_text(&row["displayName"], 256)?,
            "connectedAt": timestamp(&row["connectedAt"])?,
            "lastSeenAt": timestamp(&row["lastSeenAt"])?
        }));
    }
    Some(devices)
}

fn mobile_projection(data: &Value, status: &Value) -> Option<Value> {
    let gateway = gateway_projection(&data["settings"])?;
    let mut devices = Vec::new();
    let mut offers = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let all = data["devices"].as_array()?;
    let pending = data["activePairings"].as_array()?;
    if all.len() > 512 || pending.len() > 128 {
        return None;
    }
    for d in all {
        let id = safe_text(&d["id"], 128).filter(|id| valid_id(id))?;
        if !seen.insert(id) {
            return None;
        }
        devices.push(
            json!({"id":id,"displayName":safe_text(&d["displayName"],256)?,
            "permission":safe_text(&d["permission"],64)?,
            "pairedAt":safe_text(&d["pairedAt"],64)?,
            "lastSeenAt":optional_text(&d["lastSeenAt"],64)?,
            "lastIp":optional_text(&d["lastIp"],64)?,
            "revokedAt":optional_text(&d["revokedAt"],64)?}),
        );
    }
    seen.clear();
    for o in pending {
        let id = safe_text(&o["id"], 128).filter(|id| valid_id(id))?;
        if !seen.insert(id) {
            return None;
        }
        offers.push(json!({"id":id,"endpoint":safe_text(&o["endpoint"],512)?,
            "expectedDeviceName":optional_text(&o["expectedDeviceName"],256)?,
            "expiresAt":safe_text(&o["expiresAt"],64)?}));
    }
    Some(
        json!({"gateway":gateway,"gatewayRunning":status["mobileGatewayEnabled"].as_bool()?,
        "devices":devices,"activePairings":offers,
        "connectedRelayDevices":relay_presence_projection(data)}),
    )
}

async fn mobile_status(client: &mut RuntimeHostRpcClient) -> Result<Value, String> {
    let invalid = || "Local mobile status unavailable".to_owned();
    let data = client
        .request_value("mobile.status.get", &json!({"includeNetworkStatus":false}))
        .await
        .map_err(|_| invalid())?;
    let status = client
        .request_value("status.get", &json!({}))
        .await
        .map_err(|_| invalid())?;
    let mut projection = mobile_projection(&data, &status).ok_or_else(invalid)?;
    projection["lanAddresses"] = json!(crate::mobile_access::lan_tls::available_addresses()
        .unwrap_or_default()
        .into_iter()
        .map(|ip| ip.to_string())
        .collect::<Vec<_>>());
    Ok(projection)
}

pub(super) async fn account_status(client: &mut RuntimeHostRpcClient) -> Result<Value, String> {
    let account = client
        .request_value("account.status", &json!({}))
        .await
        .map_err(|_| "Local account status unavailable".to_owned())?;
    let settings = client
        .request_value("runtimeSettings.get", &json!({}))
        .await
        .map_err(|_| "Local push preferences unavailable".to_owned())?;
    account_projection(&account, &settings).ok_or_else(|| "Invalid local account status".into())
}

pub(super) async fn read_mobile(client: &mut RuntimeHostRpcClient) -> Result<Value, String> {
    mobile_status(client).await
}

pub(super) async fn toggle_gateway(
    client: &mut RuntimeHostRpcClient,
    expected: &str,
    enabled: bool,
) -> Result<Value, String> {
    let before = mobile_status(client).await?;
    let expected: Value =
        serde_json::from_str(expected).map_err(|_| "Invalid reviewed gateway settings")?;
    if before["gateway"] != expected {
        return Err("Gateway settings changed; refresh first".into());
    }
    // Only the enabled flag changes; all address, mode and port rules stay in
    // the existing Host resolver. No cloud or wildcard bind is requested here.
    client
        .request_value("mobile.settings.update", &json!({"enabled":enabled}))
        .await
        .map_err(|_| "Gateway change refused".to_owned())?;
    let after = mobile_status(client).await?;
    if after["gateway"]["enabled"] != enabled || after["gatewayRunning"] != enabled {
        return Err("Gateway change not confirmed".into());
    }
    Ok(after)
}

fn gateway_change_payload(
    mode: &str,
    host: Option<&str>,
    port: u16,
    netbird: &str,
) -> Result<Value, String> {
    if !matches!(
        mode,
        "loopback" | "tailscale" | "netbird" | "lan" | "manual"
    ) || port == 0
        || !matches!(netbird, "ip" | "dns" | "interface")
    {
        return Err("Invalid local gateway settings".into());
    }
    let host = host.map(str::trim).filter(|s| !s.is_empty());
    let bind = match mode {
        "loopback" => Some("127.0.0.1"),
        "tailscale" | "netbird" => None,
        "lan" => {
            let ip = host
                .ok_or("Select a private LAN IPv4 address")?
                .parse::<std::net::Ipv4Addr>()
                .map_err(|_| "Invalid LAN IPv4 address")?;
            if !ip.is_private() {
                return Err("LAN must use a private IPv4 address".into());
            }
            host
        }
        "manual" => {
            let ip = host
                .ok_or("Enter a bind IP address")?
                .parse::<std::net::IpAddr>()
                .map_err(|_| "Invalid bind IP address")?;
            if ip.is_unspecified() || ip.is_multicast() {
                return Err("Select a specific local interface".into());
            }
            host
        }
        _ => unreachable!(),
    };
    Ok(json!({"endpointMode":mode,"bindHost":bind,"port":port,"netbirdEndpoint":netbird}))
}

pub(super) async fn configure_gateway(
    client: &mut RuntimeHostRpcClient,
    expected: &str,
    mode: &str,
    host: Option<&str>,
    port: u16,
    netbird: &str,
) -> Result<Value, String> {
    let before = mobile_status(client).await?;
    let expected: Value =
        serde_json::from_str(expected).map_err(|_| "Invalid reviewed gateway settings")?;
    if before["gateway"] != expected {
        return Err("Gateway settings changed; refresh first".into());
    }
    let payload = gateway_change_payload(mode, host, port, netbird)?;
    client
        .request_value("mobile.settings.update", &payload)
        .await
        .map_err(|_| "Gateway configuration refused".to_owned())?;
    let after = mobile_status(client).await?;
    if after["gateway"]["endpointMode"] != mode
        || after["gateway"]["port"] != port
        || after["gateway"]["enabled"] != before["gateway"]["enabled"]
        || (mode == "netbird" && after["gateway"]["netbirdEndpoint"] != netbird)
        || (matches!(mode, "loopback" | "lan" | "manual")
            && after["gateway"]["bindHost"] != payload["bindHost"])
    {
        return Err("Gateway configuration not confirmed".into());
    }
    Ok(after)
}

pub(super) async fn pairing_create(
    client: &mut RuntimeHostRpcClient,
    expected: &str,
    name: Option<&str>,
    endpoint: Option<&str>,
    minutes: u16,
) -> Result<Value, String> {
    let before = mobile_status(client).await?;
    let expected: Value =
        serde_json::from_str(expected).map_err(|_| "Invalid reviewed gateway settings")?;
    if before["gateway"] != expected || !(1..=60).contains(&minutes) {
        return Err("Pairing settings changed or invalid".into());
    }
    let name = name.map(str::trim).filter(|s| !s.is_empty());
    let endpoint = endpoint.map(str::trim).filter(|s| !s.is_empty());
    if name.is_some_and(|s| s.len() > 256 || s.chars().any(char::is_control))
        || endpoint.is_some_and(|s| s.len() > 512 || s.chars().any(char::is_control))
        || (matches!(
            before["gateway"]["endpointMode"].as_str(),
            Some("lan" | "tailscale" | "netbird")
        ) && endpoint.is_some())
    {
        return Err("Invalid pairing inputs".into());
    }
    let value = client
        .request_value(
            "mobile.pairing.create",
            &json!({"deviceName":name,"endpoint":endpoint,"expiresMinutes":minutes}),
        )
        .await
        .map_err(|_| "Pairing offer creation refused".to_owned())?;
    let grant: crate::mobile_access::MobilePairingOfferPayload =
        serde_json::from_value(value).map_err(|_| "Invalid pairing grant".to_owned())?;
    if grant.pairing_secret.is_empty()
        || grant.pairing_secret.len() > 512
        || !valid_id(&grant.pairing_id)
        || grant.expires_at <= chrono::Utc::now()
    {
        return Err("Invalid pairing grant".into());
    }
    serde_json::to_value(grant).map_err(|_| "Invalid pairing grant".into())
}

pub(super) async fn device_action(
    client: &mut RuntimeHostRpcClient,
    action: &str,
    id: &str,
    name: Option<&str>,
) -> Result<Value, String> {
    if !valid_id(id) {
        return Err("Invalid device or pairing identity".into());
    }
    let before = mobile_status(client).await?;
    let device = before["devices"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["id"] == id));
    let offer = before["activePairings"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["id"] == id));
    let (request, payload) = match action {
        "cancel" if offer.is_some() && name.is_none() => {
            ("mobile.pairing.cancel", json!({"id":id}))
        }
        "revoke" if device.is_some_and(|d| d["revokedAt"].is_null()) && name.is_none() => {
            ("mobile.device.revoke", json!({"id":id}))
        }
        "delete" if device.is_some_and(|d| !d["revokedAt"].is_null()) && name.is_none() => {
            ("mobile.device.delete", json!({"id":id}))
        }
        "rename" if device.is_some_and(|d| d["revokedAt"].is_null()) => {
            let name = name
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
                .ok_or("Invalid device name")?;
            ("mobile.device.rename", json!({"id":id,"displayName":name}))
        }
        _ => return Err("Device or pairing state changed; refresh first".into()),
    };
    client
        .request_value(request, &payload)
        .await
        .map_err(|_| "Local device operation refused".to_owned())?;
    let after = mobile_status(client).await?;
    let device = after["devices"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["id"] == id));
    let offer = after["activePairings"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["id"] == id));
    let confirmed = match action {
        "cancel" => offer.is_none(),
        "revoke" => device.is_some_and(|d| !d["revokedAt"].is_null()),
        "delete" => device.is_none(),
        "rename" => device.is_some_and(|d| d["displayName"].as_str() == name.map(str::trim)),
        _ => false,
    };
    if !confirmed {
        return Err("Device change not confirmed".into());
    }
    Ok(after)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_gateway_modes_reuse_owner_validation() {
        let lan = gateway_change_payload("lan", Some("192.168.1.20"), 6768, "ip").unwrap();
        assert_eq!(
            lan,
            json!({"endpointMode":"lan","bindHost":"192.168.1.20","port":6768,"netbirdEndpoint":"ip"})
        );
        assert!(gateway_change_payload("lan", Some("8.8.8.8"), 6768, "ip").is_err());
        assert!(gateway_change_payload("manual", Some("0.0.0.0"), 6768, "ip").is_err());
        assert!(gateway_change_payload("manual", Some("10.8.0.2"), 0, "ip").is_err());
        let vpn = gateway_change_payload("netbird", None, 6768, "dns").unwrap();
        assert!(vpn["bindHost"].is_null());
        assert!(vpn.get("remoteAccessEnabled").is_none());
    }
    #[test]
    fn privacy_projection_never_exports_credentials_or_enables_push() {
        let account = json!({"connected":true,"signInPending":false,
            "account":{"email":"fixture@example.test","providers":["github"],"runtimeId":"runtime-test","refreshToken":"SECRET","cloudBaseUrl":"private"}});
        let settings = json!({"mobilePushNotifications":{"enabled":true,"attention":true,"done":false,"terminalExit":true},"aiTextGeneration":{"token":"SECRET"}});
        let result = account_projection(&account, &settings).unwrap();
        assert_eq!(result["cloudEnabled"], false);
        assert_eq!(result["push"]["enabled"], false);
        assert!(!result.to_string().contains("SECRET"));
        assert!(result["identity"].get("cloudBaseUrl").is_none());
    }
    #[test]
    fn relay_presence_is_read_only_bounded_and_never_exports_credentials() {
        let row = json!({
            "id": "relay-peer-1",
            "displayName": "Remote phone",
            "transport": "relay",
            "permission": "fullControl",
            "connectedAt": "2026-12-11T00:00:00Z",
            "lastSeenAt": "2026-12-11T00:01:00Z",
            "deviceToken": "fixture-private"
        });
        assert_eq!(
            relay_presence_projection(&json!({"connectedRelayDevices":[row.clone()]})),
            Some(vec![json!({
                "displayName":"Remote phone",
                "connectedAt":"2026-12-11T00:00:00Z",
                "lastSeenAt":"2026-12-11T00:01:00Z"
            })])
        );
        assert_eq!(
            relay_presence_projection(&json!({"connectedRelayDevices":[]})),
            Some(vec![])
        );
        assert_eq!(relay_presence_projection(&json!({})), None);
        assert_eq!(
            relay_presence_projection(&json!({"connectedRelayDevices":[row.clone(),row.clone()]})),
            None
        );
        assert_eq!(
            relay_presence_projection(&json!({"connectedRelayDevices":vec![row.clone();513]})),
            None
        );
        let mut bad = row.clone();
        bad["transport"] = json!("local");
        assert_eq!(
            relay_presence_projection(&json!({"connectedRelayDevices":[bad]})),
            None
        );
        let mut bad = row.clone();
        bad["lastSeenAt"] = json!("not a timestamp");
        assert_eq!(
            relay_presence_projection(&json!({"connectedRelayDevices":[bad]})),
            None
        );
        let mut no_time = row;
        no_time["connectedAt"] = Value::Null;
        no_time["lastSeenAt"] = Value::Null;
        assert_eq!(
            relay_presence_projection(&json!({"connectedRelayDevices":[no_time]})),
            Some(vec![
                json!({"displayName":"Remote phone","connectedAt":null,"lastSeenAt":null})
            ])
        );
    }
    #[test]
    fn local_mobile_projection_omits_all_credential_material() {
        let data = json!({"settings":{"enabled":true,"remoteAccessEnabled":false,"bindHost":"127.0.0.1","port":6768,"endpointMode":"loopback","netbirdEndpoint":"ip","serverPublicKeyB64":"KEY"},
        "devices":[{"id":"fixture","displayName":"Test phone","permission":"fullControl","pairedAt":"2026-01-01T00:00:00Z","revokedAt":null,"lastSeenAt":null,"lastIp":"203.0.113.42","deviceToken":"SECRET"}],
        "activePairings":[{"id":"offer","endpoint":"ws://127.0.0.1:6768","expectedDeviceName":null,"expiresAt":"2026-01-01T00:00:00Z","pairingSecret":"SECRET"}]});
        let result = mobile_projection(&data, &json!({"mobileGatewayEnabled":true})).unwrap();
        assert_eq!(result["devices"][0]["id"], "fixture");
        assert_eq!(result["devices"][0]["lastIp"], "203.0.113.42");
        assert!(result["connectedRelayDevices"].is_null());
        assert!(result["gatewayRunning"].as_bool().unwrap());
        assert!(!result.to_string().contains("SECRET"));
        assert!(!result.to_string().contains("KEY"));
    }
}
