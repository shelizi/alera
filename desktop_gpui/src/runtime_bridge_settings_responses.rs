//! Shape validation for readbacks from desktop settings CLI operations.

use super::{
    parse_agent_hook_settings_snapshot, parse_git_favorites_reply,
    parse_versioned_agent_hook_settings, parse_workspace_git_favorites,
    validate_catalog_identifier,
};
use crate::sidebar_manual_order::SidebarOrderPrefs;
use serde_json::{json, Value};
use std::io::{self, ErrorKind};

// Each private preference RPC has its own deliberately narrow readback.
// Do not accept the generic desktopSettings.values response for a cloud action.
pub(super) fn validate_private_preference_response(action: &str, response: &Value) -> io::Result<()> {
    fn exact(value: &Value, keys: &[&str]) -> bool {
        value.as_object().is_some_and(|object|
            object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key)))
    }
    fn hash(value: &Value) -> bool {
        value.as_str().is_some_and(|v| v.len() == 64 &&
            v.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    }
    fn revision(value: &Value) -> bool {
        value.is_null() || value.as_u64().is_some_and(|v| v > 0)
    }
    fn scalar(value: &Value) -> bool {
        value.is_null() || value.is_boolean()
            || value.as_f64().is_some_and(|v|v.is_finite() && (0.0..=10_000.0).contains(&v))
            || value.as_str().is_some_and(|v|matches!(v,
                "block"|"bar"|"underline"|"topLeft"|"topRight"|"bottomLeft"|"bottomRight"))
    }
    let valid = match action {
        "review" => exact(response, &["fingerprint","reviewStamp","headRevision","sourceRevision","differences","pending"])
            && hash(&response["fingerprint"]) && hash(&response["reviewStamp"])
            && revision(&response["headRevision"]) && revision(&response["sourceRevision"])
            && response["pending"].is_boolean()
            && response["differences"].as_array().is_some_and(|rows| {
                let mut paths = std::collections::HashSet::new();
                rows.len() <= 64 && rows.iter().all(|row| {
                    exact(row,&["path","local","remote","defaultChoice"])
                    && row["path"].as_str().is_some_and(|path| {
                        path.starts_with("/desktop/settings/")
                        && path.len() <= 128
                        && path.split('/').count() == 5
                        && path.bytes().all(|b| b == b'/' || b.is_ascii_alphanumeric())
                        && paths.insert(path)
                    })
                    && scalar(&row["local"]) && scalar(&row["remote"])
                    && row["local"] != row["remote"]
                    && (row["defaultChoice"].is_null() || row["defaultChoice"].as_str().is_some_and(|v|matches!(v,"local"|"remote")))
                })
            }),
        "history" => exact(response,&["revisions"]) &&
            response["revisions"].as_array().is_some_and(|items|{
                items.len() <= 100
                    && items.iter().all(|v|v.as_u64().is_some_and(|n|n>0))
                    && items.windows(2).all(|pair|pair[0].as_u64() > pair[1].as_u64())
            }),
        "apply" => exact(response,&["localApplied","pending"]) && response["localApplied"]==true && response["pending"].is_boolean(),
        "retry" => exact(response,&["pending"]) && response["pending"]==false,
        "bots-review" | "bots-history" | "bots-apply" | "bots-retry" => {
            response["reply"].is_object() || response["error"].is_string() || response["hostTooOld"] == true
        }
        _ => false,
    };
    if valid { Ok(()) } else {
        Err(io::Error::new(ErrorKind::InvalidData,"Host returned invalid private preference response"))
    }
}

pub(super) fn validate_desktop_settings_response(verb: Option<&str>, response: &Value) -> io::Result<()> {
    let valid = match verb {
        Some("private-cloud-get" | "private-cloud-set-origin" | "private-cloud-set-enabled") => {
            response["activeOrigin"].as_str().is_some()
                && response["nextStartOrigin"].as_str().is_some()
                && ["cloudEnabled","canEnable","restartRequired","accountOperationPending","signInPending"].iter().all(|key| response[*key].is_boolean())
                && response["relayStatus"]["state"].as_str().is_some()
        }
        Some("private-cloud-sign-in") => response["authorizationUrl"].as_str().is_some(),
        Some("private-cloud-sign-in-local") => response["connected"] == true && response["account"]["accountId"].as_str().is_some(),
        Some("private-cloud-sign-out") => response["connected"] == false,
        Some("private-cloud-cancel-sign-in") => response["cancelled"].is_boolean(),
        Some("sidebar-order-get" | "sidebar-order-move" | "sidebar-sort-set") => {
            SidebarOrderPrefs::from_json(response).is_ok()
        }
        Some("account-status") => response.as_object().is_some_and(|o| o.len() == 4)
            && response["cloudEnabled"] == false && response["signInPending"].is_boolean()
            && response.get("identity").is_some_and(|v| v.is_null() || (v["email"].is_string() && v["runtimeId"].is_string() && v["providers"].is_array()))
            && response["push"]["enabled"] == false && ["attention","done","terminalExit"].iter().all(|k| response["push"][*k].is_boolean()),
        Some("automations") => {
            let row=|v:&Value| v["id"].as_str().is_some_and(|s|validate_catalog_identifier(s).is_ok())
                && v["name"].is_string() && v["revision"].as_i64().is_some_and(|r|r>=0)
                && v["updatedAt"].is_string() && v["approved"].is_boolean() && v["circuitOpened"].is_boolean()
                && matches!(v["state"].as_str(),Some("draft"|"active"|"paused"|"blocked"|"archived"|"trashed"));
            let policy=response.as_object().is_some_and(|o|o.len()==4)
                &&response["id"].as_str().is_some_and(|id|validate_catalog_identifier(id).is_ok())
                &&response["policy"].as_object().is_some_and(|p|p.len()==2&&match response["policyKind"].as_str(){
                    Some("agent")=>response["repoDeclared"].is_null()&&["mayActivateOrEditActive","mayExecute"].iter().all(|k|p.get(*k).is_some_and(Value::is_boolean)),
                    Some("project")=>response["repoDeclared"].is_boolean()&&["restrictive","localApproved"].iter().all(|k|p.get(*k).is_some_and(Value::is_boolean)),
                    _=>false,
                });
            policy||(response["bundle"].is_object()&&response["bundle"]["schemaVersion"]=="1"&&response["bundle"]["definitions"].is_array())
                || (response["keys"].as_array().is_some_and(|a|a.len()<=800&&a.iter().all(Value::is_string))&&["definitions","templates","tags"].iter().all(|k|response[*k].as_u64().is_some_and(|n|n<=200)))
                || (response["items"].as_array().is_some_and(|a|a.len()<=200&&a.iter().all(row)&&response["imported"].as_u64()==Some(a.len() as u64)))
                || (response["items"].as_array().is_some_and(|a|a.len()<=200&&a.iter().all(row)&&response["total"].as_u64().is_some_and(|t|t>=a.len() as u64)))
                || (row(&response["automation"])&&response["runs"].as_array().is_some_and(|a|a.len()<=100)
                    &&response["audit"].as_array().is_some_and(|a|a.len()<=100)&&response["occurrences"].as_array().is_some_and(|a|a.len()<=6))
        },
        Some("quota-settings") => response.as_object().is_some_and(|o|o.len()==5)
            && response["revision"].as_i64().is_some_and(|n|n>=0)
            && response["claudeDefaultEnabled"].is_boolean() && response["claudeDefaultShowInUsage"].is_boolean()
            && response["claudeProfiles"].as_array().is_some_and(|rows|rows.len()<=128&&rows.iter().all(|r|r["alias"].is_string()&&r["profile"].is_string()&&r["showInUsage"].is_boolean()&&(r["usageDisplayName"].is_null()||r["usageDisplayName"].is_string())))
            && response["environment"].as_object().is_some_and(|v|v.len()==5&&["kimiApiKey","zaiApiKey","zaiBaseUrl","minimaxApiKey","minimaxApiHost"].iter().all(|k|v.get(*k).is_some_and(Value::is_string))),
        Some("skill-install") => response.as_object().is_some_and(|o|o.len()==4)
            && response["skill"].as_str().is_some_and(|s|crate::skill_install::package(s).is_some())
            && response["succeeded"].is_boolean()
            && (response["hookWarningCount"].is_null()||response["hookWarningCount"].as_u64().is_some_and(|n|n<=128))
            && response["attempts"].as_array().is_some_and(|rows|(1..=2).contains(&rows.len())
                &&rows.iter().all(|a|matches!(a["runner"].as_str(),Some("npx"|"bunx"))&&a["exitCode"].as_i64().is_some()&&a["runnerMissing"].is_boolean()&&a["output"].as_str().is_some_and(|s|s.len()<=4096))
                &&(rows.last().and_then(|a|a["exitCode"].as_i64())==Some(0))==(response["succeeded"]==true)),
        Some("remote-hosts") => response.as_object().is_some_and(|o|o.len()==3)
            && response["targets"].as_array().is_some_and(|rows|rows.len()<=256&&rows.iter().all(|r|r["id"].as_str().is_some_and(|s|validate_catalog_identifier(s).is_ok())&&r["alias"].is_string()&&r["host"].is_string()&&r["updatedAt"].is_string()&&r["port"].as_u64().is_some_and(|p|(1..=65535).contains(&p))))
            && (response["plan"].is_null()||response["plan"].is_object())
            && (response["selectedId"].is_null()||response["selectedId"].is_string()),
        Some("mobile-pairing-create") => crate::mobile_pairing::valid_grant(response),
        Some("mobile-status" | "mobile-gateway-set" | "mobile-device-action" | "mobile-gateway-configure") => response.as_object().is_some_and(|o| o.len() == 5 + usize::from(o.contains_key("connectedRelayDevices")))
            && (response["connectedRelayDevices"].is_null() || response["connectedRelayDevices"].as_array().is_some_and(|rows| rows.len() <= 512))
            && response["lanAddresses"].as_array().is_some_and(|rows|rows.len()<=256&&rows.iter().all(|v|v.as_str().and_then(|s|s.parse::<std::net::Ipv4Addr>().ok()).is_some_and(|ip|ip.is_private())))
            && response["gatewayRunning"].is_boolean() && response["gateway"]["enabled"].is_boolean()
            && response["gateway"]["bindHost"].is_string() && response["gateway"]["port"].as_u64().is_some_and(|p| (1..=65535).contains(&p))
            && response["gateway"]["endpointMode"].is_string()
            && response["devices"].as_array().is_some_and(|rows| rows.len() <= 512 && rows.iter().all(|r| r["id"].as_str().is_some_and(|s| validate_catalog_identifier(s).is_ok()) && r["displayName"].is_string()))
            && response["activePairings"].as_array().is_some_and(|rows| rows.len() <= 128 && rows.iter().all(|r|r["id"].as_str().is_some_and(|s|validate_catalog_identifier(s).is_ok()) && r["expiresAt"].is_string())),
        Some("auto-archive-idle") => response.as_object().is_some_and(|o| o.len() == 1)
            && response["archivedWorkspaceIds"].as_array().is_some_and(|ids| ids.len() <= 32 && ids.iter().all(|id| id.as_str().is_some_and(|s| validate_catalog_identifier(s).is_ok()))),
        Some("runtime-quit") => match response["status"].as_str() {
            Some("notRunning" | "leftOpen" | "stopped" | "unknown") => response.as_object().is_some_and(|o| o.len() == 1),
            Some("busy") => response["instance"].as_str().is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
                && ["agents","sessions","jobs","push"].iter().all(|key| response[*key].as_u64().is_some())
                && response.as_object().is_some_and(|o| o.len() == 6),
            _ => false,
        },
        Some("shell-environment-reload")=>response.as_object().is_some_and(|o|o.len()==3)
            && response["supported"].is_boolean() && response["pathEntryCount"].as_u64().is_some()
            && response["variableCount"].as_u64().is_some()
            && (response["supported"]==true || (response["pathEntryCount"]==0 && response["variableCount"]==0)),
        Some("workspace-directory-get" | "workspace-directory-set") => {
            response.as_object().is_some_and(|object| object.len() == 2)
                && response["revision"].as_i64().is_some_and(|revision| revision >= 0)
                && response.get("workspaceDirectory").is_some_and(|value| value.is_null() || value.as_str().is_some_and(|path| !path.trim().is_empty() && path.len() <= 4096 && !path.chars().any(char::is_control)))
        }
        Some("agent-hooks-get") => parse_agent_hook_settings_snapshot(response).is_ok(),
        Some("mobile-language-approval") => {
            // The typed operation-specific callers validate identity, review
            // mode and exact acknowledgement before exposing any result.
            response.is_object()
        }
        Some("agent-hooks-cas") => parse_versioned_agent_hook_settings(response).is_ok(),
        Some("publish-agent-executables") => {
            response["published"] == true && response["count"].as_u64().is_some()
        }
        Some("pin-list") => response.is_array(),
        Some("pin-set" | "title-set" | "title-generate" | "title-automatic") => response.is_object(),
        Some("favorites-scoped-get"|"favorites-scoped-set")=>parse_git_favorites_reply(response).is_ok(),
        Some(verb) if verb.starts_with("favorites-") => {
            parse_workspace_git_favorites(response).is_ok()
        }
        _ => response["values"].is_object(),
    };
    if !valid {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Host returned invalid Settings/Tab pin response for requested verb",
        ));
    }
    Ok(())
}

fn mobile_safe_text(value: &Value, limit: usize) -> Option<&str> {
    value
        .as_str()
        .filter(|text| !text.trim().is_empty() && text.len() <= limit && !text.chars().any(char::is_control))
}

fn mobile_optional_text(value: &Value, limit: usize) -> Option<Value> {
    if value.is_null() {
        Some(Value::Null)
    } else {
        mobile_safe_text(value, limit).map(|text| json!(text))
    }
}

fn mobile_optional_timestamp(value: &Value) -> Option<Value> {
    if value.is_null() {
        return Some(Value::Null);
    }
    let timestamp = mobile_safe_text(value, 64)?;
    chrono::DateTime::parse_from_rfc3339(timestamp).ok()?;
    Some(json!(timestamp))
}

fn mobile_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('-')
        && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// Keep the native RPC snapshot on the same narrow, credential-free shape as
/// the settings CLI projection used by older Hosts.
pub(super) fn project_mobile_status(data: &Value, host_status: &Value) -> io::Result<Value> {
    let invalid = || io::Error::new(ErrorKind::InvalidData, "Host returned invalid mobile status");
    let settings = &data["settings"];
    let mode = settings["endpointMode"].as_str().ok_or_else(invalid)?;
    let endpoint = settings["netbirdEndpoint"].as_str().ok_or_else(invalid)?;
    if !matches!(mode, "loopback" | "tailscale" | "netbird" | "lan" | "manual")
        || !matches!(endpoint, "ip" | "dns" | "interface")
    {
        return Err(invalid());
    }
    let gateway = json!({
        "enabled": settings["enabled"].as_bool().ok_or_else(invalid)?,
        "bindHost": mobile_safe_text(&settings["bindHost"], 256).ok_or_else(invalid)?,
        "port": settings["port"].as_u64().filter(|port| (1..=65535).contains(port)).ok_or_else(invalid)?,
        "endpointMode": mode,
        "netbirdEndpoint": endpoint,
        "remoteAccessEnabled": settings["remoteAccessEnabled"].as_bool().ok_or_else(invalid)?,
    });

    let source_devices = data["devices"].as_array().filter(|rows| rows.len() <= 512).ok_or_else(invalid)?;
    let mut seen = std::collections::HashSet::new();
    let mut devices = Vec::with_capacity(source_devices.len());
    for device in source_devices {
        let id = mobile_safe_text(&device["id"], 128).filter(|id| mobile_valid_id(id)).ok_or_else(invalid)?;
        if !seen.insert(id) {
            return Err(invalid());
        }
        devices.push(json!({
            "id": id,
            "displayName": mobile_safe_text(&device["displayName"], 256).ok_or_else(invalid)?,
            "permission": mobile_safe_text(&device["permission"], 64).ok_or_else(invalid)?,
            "pairedAt": mobile_safe_text(&device["pairedAt"], 64).ok_or_else(invalid)?,
            "lastSeenAt": mobile_optional_text(&device["lastSeenAt"], 64).ok_or_else(invalid)?,
            "lastIp": mobile_optional_text(&device["lastIp"], 64).ok_or_else(invalid)?,
            "revokedAt": mobile_optional_text(&device["revokedAt"], 64).ok_or_else(invalid)?,
        }));
    }

    let source_pairings = data["activePairings"].as_array().filter(|rows| rows.len() <= 128).ok_or_else(invalid)?;
    seen.clear();
    let mut active_pairings = Vec::with_capacity(source_pairings.len());
    for pairing in source_pairings {
        let id = mobile_safe_text(&pairing["id"], 128).filter(|id| mobile_valid_id(id)).ok_or_else(invalid)?;
        if !seen.insert(id) {
            return Err(invalid());
        }
        active_pairings.push(json!({
            "id": id,
            "endpoint": mobile_safe_text(&pairing["endpoint"], 512).ok_or_else(invalid)?,
            "expectedDeviceName": mobile_optional_text(&pairing["expectedDeviceName"], 256).ok_or_else(invalid)?,
            "expiresAt": mobile_safe_text(&pairing["expiresAt"], 64).ok_or_else(invalid)?,
        }));
    }

    let connected_relay_devices = data["connectedRelayDevices"].as_array().and_then(|rows| {
        if rows.len() > 512 {
            return None;
        }
        let mut relay_ids = std::collections::HashSet::new();
        rows.iter().map(|device| {
            let id = mobile_safe_text(&device["id"], 128)?;
            if device["transport"] != "relay" || !relay_ids.insert(id) {
                return None;
            }
            Some(json!({
                "displayName": mobile_safe_text(&device["displayName"], 256)?,
                "connectedAt": mobile_optional_timestamp(&device["connectedAt"] )?,
                "lastSeenAt": mobile_optional_timestamp(&device["lastSeenAt"] )?,
            }))
        }).collect::<Option<Vec<_>>>()
    });
    let lan_addresses = match data.get("lanAddresses") {
        Some(value) => value
            .as_array()
            .filter(|rows| rows.len() <= 256)
            .ok_or_else(invalid)?
            .iter()
            .filter_map(Value::as_str)
            .filter(|address| {
                address
                    .parse::<std::net::Ipv4Addr>()
                    .is_ok_and(|ip| ip.is_private())
            })
            .map(str::to_owned)
            .collect::<Vec<_>>(),
        None => Vec::new(),
    };
    let result = json!({
        "gateway": gateway,
        "gatewayRunning": host_status["mobileGatewayEnabled"].as_bool().ok_or_else(invalid)?,
        "devices": devices,
        "activePairings": active_pairings,
        "connectedRelayDevices": connected_relay_devices,
        "lanAddresses": lan_addresses,
    });
    validate_desktop_settings_response(Some("mobile-status"), &result)?;
    Ok(result)
}

#[cfg(test)]
mod mobile_status_projection_tests {
    use super::*;

    #[test]
    fn rpc_mobile_snapshot_matches_the_local_settings_projection() {
        let data = json!({
            "settings": {
                "enabled": true,
                "bindHost": "192.168.1.10",
                "port": 43127,
                "endpointMode": "lan",
                "netbirdEndpoint": "ip",
                "remoteAccessEnabled": false,
                "privateKey": "never-forward"
            },
            "devices": [{
                "id": "device-1",
                "displayName": "Phone",
                "permission": "fullControl",
                "pairedAt": "2026-12-30T01:00:00Z",
                "lastSeenAt": null,
                "lastIp": "192.168.1.20",
                "revokedAt": null,
                "deviceToken": "never-forward"
            }],
            "activePairings": [{
                "id": "offer-1",
                "endpoint": "wss://example.test/relay",
                "expectedDeviceName": null,
                "expiresAt": "2026-12-30T02:00:00Z",
                "secret": "never-forward"
            }],
            "connectedRelayDevices": [{
                "id": "relay-1",
                "displayName": "Remote Phone",
                "transport": "relay",
                "connectedAt": null,
                "lastSeenAt": "2026-12-30T01:15:00Z",
                "deviceToken": "never-forward"
            }],
            "lanAddresses": ["192.168.1.10", "203.0.113.8"]
        });
        let status = json!({"mobileGatewayEnabled": true});

        let projected = project_mobile_status(&data, &status).unwrap();

        assert_eq!(projected["gatewayRunning"], true);
        assert_eq!(projected["devices"][0]["displayName"], "Phone");
        assert_eq!(projected["activePairings"][0]["id"], "offer-1");
        assert_eq!(projected["connectedRelayDevices"][0]["displayName"], "Remote Phone");
        assert_eq!(projected["lanAddresses"], json!(["192.168.1.10"]));
        assert!(projected["devices"][0].get("deviceToken").is_none());
        assert!(projected["activePairings"][0].get("secret").is_none());
        assert!(projected["gateway"].get("privateKey").is_none());
    }

    #[test]
    fn missing_lan_addresses_defaults_empty_but_wrong_type_fails() {
        let mut data = json!({
            "settings": {
                "enabled": true,
                "bindHost": "127.0.0.1",
                "port": 43127,
                "endpointMode": "loopback",
                "netbirdEndpoint": "ip",
                "remoteAccessEnabled": false
            },
            "devices": [],
            "activePairings": []
        });
        let status = json!({"mobileGatewayEnabled": false});

        let projected = project_mobile_status(&data, &status).unwrap();
        assert_eq!(projected["lanAddresses"], json!([]));

        data["lanAddresses"] = json!("192.168.1.10");
        assert!(project_mobile_status(&data, &status).is_err());
    }
}
