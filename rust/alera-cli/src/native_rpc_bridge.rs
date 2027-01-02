//! Local desktop-only multiplexed RPC relay for Alera Native GPUI.
//! Keeps Host credentials and the single persistent TCP socket inside the CLI.
//! Never starts a Host, accepts arbitrary RPCs, or leaks raw Host paths/tokens.
use crate::{
    agent_quota_commands::{
        quota_display_config, valid_quota_filter, validate_quota_response, QUOTA_DEADLINE_MS,
    },
    cli::RuntimeDirArgs,
    desktop_settings_commands::hook_cas_contract::native_agent_hooks_projection,
    mcp::{read_mcp_line, McpLine},
    runtime_host_client::{ConnectionEvent, MultiplexError, SharedHostSession, REQUEST_TIMEOUT},
    sidebar_order_commands::{projection_with_activity, read_prefs},
};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, Mutex, Semaphore};

mod external_agent_methods;
mod host_refusal;

const MAX_RESPONSE: usize = 2 * 1024 * 1024;
const MAX_IN_FLIGHT_REQUESTS: usize = 64;
const MAX_WORKSPACE_SCRATCH_BYTES: usize = 256 * 1024;

/// Opening the connection to another computer and a few requests over it.
const PEER_TIMEOUT: Duration = Duration::from_secs(70);

fn valid_id(value: &Value, max_len: usize) -> bool {
    value.as_str().is_some_and(|s| {
        !s.is_empty()
            && s.len() <= max_len
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
    })
}

fn valid_display_name(value: &Value, max_len: usize) -> bool {
    value.as_str().is_some_and(|s| {
        !s.is_empty() && s.len() <= max_len && s.trim() == s && !s.chars().any(char::is_control)
    })
}

fn valid_scratch_tab_id(value: &Value) -> bool {
    value.as_str().is_some_and(|id| {
        !id.is_empty()
            && id.len() <= 256
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    })
}

fn valid_scratch_title(value: &Value) -> bool {
    value.as_str().is_some_and(|title| {
        let title = title.trim();
        !title.is_empty() && title.len() <= 512 && !title.chars().any(char::is_control)
    })
}

fn valid_peer_risk_marker(value: &Value) -> bool {
    value.as_str().is_some_and(|s| {
        !s.is_empty()
            && s.len() <= 128
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_'))
    })
}

/// One reviewed change of an account device. Only an approval carries a value:
/// the public key that was on screen, which the server compares again.
fn valid_account_device_change(payload: &Value) -> bool {
    let value = payload["value"].as_str().unwrap_or("-");
    let value_ok = match payload["action"].as_str() {
        Some("approve") => {
            value.len() == 43
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        }
        Some("disable" | "remove") => value.is_empty(),
        _ => false,
    };
    value_ok
        && matches!(payload["kind"].as_str(), Some("runtime" | "mobile"))
        && valid_id(&payload["id"], 256)
}

/// The password is optional: a provider account has none.
fn valid_account_admin_change(payload: &Value) -> bool {
    valid_id(&payload["accountId"], 64)
        && matches!(
            payload["action"].as_str(),
            Some("grantAdmin" | "revokeAdmin" | "remove")
        )
        && payload
            .get("password")
            .is_none_or(|value| value.as_str().is_some_and(|text| text.len() <= 1024))
}

/// Whether the private cloud is on and signed in, without saying who signed in.
fn project_account_status(data: &Value) -> Option<Value> {
    Some(json!({
        "connected": data.get("connected")?.as_bool()?,
        "privateCloudEnabled": data.get("privateCloudEnabled")?.as_bool()?,
    }))
}

fn project_account_devices(data: &Value) -> Option<Value> {
    const FIELDS: [&str; 11] = [
        "kind",
        "id",
        "name",
        "platform",
        "approved",
        "online",
        "createdAt",
        "lastSeenAt",
        "lastIp",
        "publicKey",
        "fingerprint",
    ];
    let devices: Vec<Value> = data
        .get("devices")?
        .as_array()?
        .iter()
        .map(|device| {
            FIELDS
                .iter()
                .map(|field| ((*field).to_owned(), device[*field].clone()))
                .collect::<serde_json::Map<_, _>>()
                .into()
        })
        .collect();
    Some(json!({
        "approved": data.get("approved")?.as_bool()?,
        "runtimeId": data.get("runtimeId")?.as_str()?,
        "fingerprint": data.get("fingerprint")?.as_str()?,
        "devices": devices,
    }))
}

fn valid_optional_id_list(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Null) => true,
        Some(Value::Array(items)) if items.len() <= 256 => {
            items.iter().all(|item| valid_id(item, 256))
        }
        _ => false,
    }
}

fn valid_peer_access_settings(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    const KEYS: [&str; 5] = [
        "enabled",
        "projectIds",
        "profiles",
        "maxConcurrent",
        "dailyLimit",
    ];
    // Only sent when on.
    let all = ["allProjects", "allAgents"].map(|key| obj.get(key));
    if all.iter().flatten().any(|all| !all.is_boolean())
        || obj.len() != KEYS.len() + all.iter().flatten().count()
        || !KEYS.iter().all(|key| obj.contains_key(*key))
    {
        return false;
    }
    if !obj["enabled"].is_boolean() {
        return false;
    }
    if !obj["projectIds"]
        .as_array()
        .is_some_and(|items| items.len() <= 256 && items.iter().all(|id| valid_id(id, 256)))
    {
        return false;
    }
    if !obj["profiles"].as_object().is_some_and(|profiles| {
        profiles.len() <= 256
            && profiles.iter().all(|(id, risks)| {
                valid_id(&Value::String(id.clone()), 256)
                    && risks.as_array().is_some_and(|items| {
                        items.len() <= 64 && items.iter().all(valid_peer_risk_marker)
                    })
            })
    }) {
        return false;
    }
    let concurrent_ok = obj["maxConcurrent"]
        .as_u64()
        .is_some_and(|n| (1..=8).contains(&n));
    let daily_ok = obj["dailyLimit"]
        .as_u64()
        .is_some_and(|n| (1..=1000).contains(&n));
    concurrent_ok && daily_ok
}

fn project_peer_access_status(data: &Value) -> Option<Value> {
    let settings = data.get("settings")?.as_object()?;
    let mut projected_settings = json!({
        "enabled": settings.get("enabled")?.as_bool()?,
        "projectIds": settings.get("projectIds")?.as_array()?,
        "profiles": settings.get("profiles")?.as_object()?,
        "maxConcurrent": settings.get("maxConcurrent")?.as_u64()?,
        "dailyLimit": settings.get("dailyLimit")?.as_u64()?,
    });
    // Only when on, as the Host writes it, because it goes back as `expected`.
    for key in ["allProjects", "allAgents"] {
        if settings.get(key).and_then(Value::as_bool) == Some(true) {
            projected_settings[key] = json!(true);
        }
    }
    let relay_state = data
        .get("relay")
        .and_then(|relay| relay.get("state"))
        .and_then(Value::as_str)
        .unwrap_or("disabled");
    let projects: Vec<Value> = data
        .get("projects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            Some(json!({
                "id": item.get("id")?.as_str()?,
                "name": item.get("name")?.as_str()?,
            }))
        })
        .collect();
    let profiles: Vec<Value> = data
        .get("profiles")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let risks: Vec<Value> = item
                .get("risks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|risk| risk.as_str().map(|s| Value::String(s.to_owned())))
                .collect();
            Some(json!({
                "id": item.get("id")?.as_str()?,
                "name": item.get("name")?.as_str()?,
                "agentType": item.get("agentType")?.as_str()?,
                "risks": risks,
                "saved": item.get("saved").and_then(Value::as_bool).unwrap_or(true),
            }))
        })
        .collect();
    // Omit publicKey so key material never crosses the native RPC bridge.
    let sources: Vec<Value> = data
        .get("sources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            Some(json!({
                "runtimeId": item.get("runtimeId")?.as_str()?,
                "name": item.get("name")?.as_str()?,
                "state": item.get("state")?.as_str()?,
                "projectIds": item.get("projectIds").cloned().unwrap_or(Value::Null),
                "profileIds": item.get("profileIds").cloned().unwrap_or(Value::Null),
                "approvedAt": item.get("approvedAt")?.as_str()?,
                "lastSeenAt": item.get("lastSeenAt").cloned().unwrap_or(Value::Null),
            }))
        })
        .collect();
    let question = match data.get("question") {
        Some(Value::Object(q)) => json!({
            "runtimeId": q.get("runtimeId")?.as_str()?,
            "name": q.get("name")?.as_str()?,
            "requestId": q.get("requestId")?.as_str()?,
            "code": q.get("code")?.as_str()?,
            "expiresAt": q.get("expiresAt")?.as_str()?,
        }),
        _ => Value::Null,
    };
    let mut out = json!({
        "settings": projected_settings,
        "open": data.get("open").and_then(Value::as_bool).unwrap_or(false),
        "cloudEnabled": data.get("cloudEnabled").and_then(Value::as_bool).unwrap_or(false),
        "signedIn": data.get("signedIn").and_then(Value::as_bool).unwrap_or(false),
        "relay": { "state": relay_state },
        "projects": projects,
        "profiles": profiles,
        "sources": sources,
        "question": question,
    });
    // Why the relay is not connected, and what this computer is called.
    if let Some(error) = data["relay"]["lastError"].as_str() {
        out["relay"]["lastError"] = json!(error.chars().take(300).collect::<String>());
    }
    for key in ["computerName", "customName", "systemName"] {
        if let Some(name) = data[key].as_str() {
            out[key] = json!(name);
        }
    }
    if let Some(target) = out.as_object_mut() {
        if let Some(active) = data.get("activeWork").and_then(Value::as_array) {
            let items: Vec<Value> = active
                .iter()
                .filter_map(|item| {
                    Some(json!({
                        "assignmentId": item.get("assignmentId")?.as_str()?,
                        "title": item.get("title").and_then(Value::as_str),
                    }))
                })
                .collect();
            target.insert("activeWork".into(), Value::Array(items));
        }
        if let Some(action) = data.get("activeWorkAction") {
            if action.is_null() || action.is_string() {
                target.insert("activeWorkAction".into(), action.clone());
            }
        }
        if let Some(stopped) = data.get("stoppedAssignmentIds").and_then(Value::as_array) {
            let ids: Vec<Value> = stopped
                .iter()
                .filter_map(|id| id.as_str().map(|s| Value::String(s.to_owned())))
                .collect();
            target.insert("stoppedAssignmentIds".into(), Value::Array(ids));
        }
        if let Some(waiting) = data.get("cancelledWaiting").and_then(Value::as_array) {
            let items: Vec<Value> = waiting
                .iter()
                .filter_map(|item| {
                    Some(json!({"assignmentId": item.get("assignmentId")?.as_str()?}))
                })
                .collect();
            target.insert("cancelledWaiting".into(), Value::Array(items));
        }
        if let Some(question_id) = data.get("activeWorkQuestionId").and_then(Value::as_str) {
            target.insert(
                "activeWorkQuestionId".into(),
                Value::String(question_id.to_owned()),
            );
        }
    }
    Some(out)
}

fn project_peer_access_audit(data: &Value) -> Option<Value> {
    let items: Vec<Value> = data
        .get("items")?
        .as_array()?
        .iter()
        .filter_map(|item| {
            Some(json!({
                "at": item.get("at")?.as_str()?,
                "runtimeId": item.get("runtimeId")?.as_str()?,
                "name": item.get("name")?.as_str()?,
                "action": item.get("action")?.as_str()?,
                "workId": item.get("workId").cloned().unwrap_or(Value::Null),
                "outcome": item.get("outcome")?.as_str()?,
                "reason": item.get("reason").cloned().unwrap_or(Value::Null),
            }))
        })
        .collect();
    Some(json!({ "items": items }))
}

/// Only how many projects a computer offers leaves the bridge, never what
/// its catalog lists.
fn offered_projects(data: &Value) -> Value {
    match data.get("catalog").filter(|catalog| catalog.is_object()) {
        Some(catalog) => json!(catalog["projects"].as_array().map_or(0, Vec::len)),
        None => Value::Null,
    }
}

fn project_peer_hosts(data: &Value) -> Option<Value> {
    let hosts: Vec<Value> = data
        .get("hosts")?
        .as_array()?
        .iter()
        .filter_map(|host| {
            Some(json!({
                "runtimeId": host.get("runtimeId")?.as_str()?,
                "name": host.get("name")?.as_str()?,
                "online": host.get("online")?.as_bool()?,
                "state": host.get("state")?.as_str()?,
                "offered": offered_projects(host),
            }))
        })
        .collect();
    Some(json!({"server": data.get("server")?.as_str()?, "hosts": hosts}))
}

fn project_peer_question(data: &Value) -> Option<Value> {
    Some(json!({
        "name": data.get("name")?.as_str()?,
        "requestId": data.get("requestId")?.as_str()?,
        "code": data.get("code")?.as_str()?,
    }))
}

fn project_peer_look(data: &Value) -> Option<Value> {
    Some(json!({
        "state": data.get("state")?.as_str()?,
        "offered": offered_projects(data),
    }))
}

fn validate_envelope(value: &Value) -> Result<(u64, &str, &Value)> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("Invalid RPC request"))?;
    if obj.len() != 3 {
        return Err(anyhow!("Invalid RPC envelope"));
    }
    let id = value["id"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or_else(|| anyhow!("Invalid request ID"))?;
    let method = value["method"]
        .as_str()
        .ok_or_else(|| anyhow!("Invalid RPC method"))?;
    let payload = &value["payload"];
    let fields = payload
        .as_object()
        .ok_or_else(|| anyhow!("Invalid RPC payload"))?;
    let allowed: &[&str] = match method {
        "status.get"
        | "desktopSettings.get"
        | "runtimeSettings.agentHooksGet"
        | "runtimeSettings.quotaConfigGet"
        | "project.list"
        | "workspace.listAll"
        | "workspaceTag.list"
        | "workspaceSection.list"
        | "sidebarOrder.get" => &[],
        "mobile.status.get" => &["includeNetworkStatus"],
        "tab.list" => &["workspaceId"],
        "tab.upsert" => &[
            "id",
            "workspaceId",
            "kind",
            "title",
            "createdAt",
            "updatedAt",
            "payload",
        ],
        "tab.remove" => &["id"],
        "tab.scratch.ensure" => &["workspaceId", "tabId", "title"],
        "tab.scratch.read" | "tab.scratch.remove" => &["workspaceId", "tabId"],
        "tab.scratch.rename" => &["workspaceId", "tabId", "expectedTitle", "title"],
        "tab.scratch.write" => &["workspaceId", "tabId", "expectedRevision", "content"],
        "orchestration.terminals" => &["workspace"],
        "terminal.read" => &["sessionId", "cursor", "maxBytes"],
        "terminal.write" => &["sessionId", "dataBase64", "deferredEnter", "bracketedPaste"],
        "resize" => &["sessionId", "cols", "rows"],
        "desktopSettings.compareAndSet" => &["path", "expectedValue", "value"],
        "resources.snapshot" => &["appPid", "intervalMs", "appCreationFiletime"],
        "agentQuota.snapshot" => &["forceRefresh", "provider", "accountId"],
        "agentQuota.history" => &["provider", "accountId", "periodLabel"],
        "agentQuota.restoreForecast" => &["provider", "periodLabel"],
        "agentQuota.consumeCodexResetCredit" => &["offerRevision", "clientMutationId"],
        "gitFavorites.forWorkspace" => &["rootPath"],
        "gitFavorites.forDirectory" => &["rootPath", "directory"],
        "tab.pin.list" => &["workspaceId", "includeTitles", "includeTitleGeneration"],
        "workspace.setArchived" => &["id", "archived"],
        "workspace.setPinned" => &["id", "isPinned"],
        "workspace.rename" => &["workspaceId", "name"],
        "workspaceSection.create" => &["workspaceId", "name"],
        "workspaceSection.setForWorkspace" => &["workspaceId", "sectionId"],
        "workspaceSection.remove"
        | "workspaceTag.remove"
        | "project.remove.preview"
        | "project.remove" => &["id"],
        "workspaceRelation.link" | "workspaceRelation.unlink" => {
            &["parentWorkspaceId", "childWorkspaceId"]
        }
        "workspaceTag.create" => &["name"],
        "workspaceTag.assign" | "workspaceTag.unassign" => &["workspaceId", "tagId"],
        "project.rename" => &["id", "name"],
        "projectConfig.effective" | "projectConfig.remove" => &["projectId"],
        "projectConfig.upsert" => &["projectId", "config"],
        "account.status" | "account.devices.list" | "account.admin.list" => &[],
        "account.admin.change" => &["accountId", "action", "password"],
        "account.devices.change" => &["action", "kind", "id", "value"],
        "peerAccess.status" | "peerAccess.audit" => &[],
        "peerAccess.update" => &["expected", "settings", "activeWork"],
        "peerAccess.answer" => &["requestId", "code", "agreed"],
        "peerAccess.setName" => &["name"],
        "peerAccess.limitSource" => &["runtimeId", "projectIds", "profileIds"],
        "peerAccess.revoke" | "peerAccess.forgetSource" => &["runtimeId", "activeWork"],
        "peerHosts.list" => &[],
        "peerHosts.connect" | "peerHosts.refresh" | "peerHosts.forget" => &["runtimeId"],
        "peerHosts.confirm" => &["requestId", "code", "agreed"],
        "terminalModel.get" | "terminalModel.cancel" => &["workspaceId", "tabId", "sessionId"],
        "terminalModel.switch" => &["workspaceId", "tabId", "sessionId", "model", "effort"],
        _ => external_agent_methods::allowed_fields(method)
            .ok_or_else(|| anyhow!("Unsupported RPC method"))?,
    };
    if fields.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(anyhow!("Unexpected RPC payload field"));
    }
    match method {
        "mobile.status.get" => {
            if fields
                .get("includeNetworkStatus")
                .is_some_and(|value| !value.is_boolean())
            {
                return Err(anyhow!("Invalid includeNetworkStatus"));
            }
        }
        "agentQuota.history" => {
            if !valid_id(&payload["provider"], 32)
                || !valid_display_name(&payload["accountId"], 256)
                || !valid_display_name(&payload["periodLabel"], 128)
            {
                return Err(anyhow!("Invalid quota history filter"));
            }
        }
        "agentQuota.restoreForecast" => {
            if !valid_id(&payload["provider"], 32)
                || !valid_display_name(&payload["periodLabel"], 128)
            {
                return Err(anyhow!("Invalid quota forecast"));
            }
        }
        "agentQuota.consumeCodexResetCredit" => {
            if !valid_id(&payload["offerRevision"], 128)
                || !valid_id(&payload["clientMutationId"], 128)
            {
                return Err(anyhow!("Invalid Codex reset request"));
            }
        }
        "agentQuota.snapshot" => {
            if !payload["forceRefresh"].is_boolean()
                || !valid_quota_filter(&payload["provider"], &payload["accountId"])
            {
                return Err(anyhow!("Invalid quota filter"));
            }
        }
        "tab.list" => {
            if !valid_id(&payload["workspaceId"], 256) {
                return Err(anyhow!("Invalid workspaceId"));
            }
        }
        "tab.upsert" => {
            if !valid_id(&payload["id"], 256) || !valid_id(&payload["workspaceId"], 256) {
                return Err(anyhow!("Invalid workspace tab identity"));
            }
        }
        "tab.remove" => {
            if !valid_id(&payload["id"], 256) {
                return Err(anyhow!("Invalid workspace tab id"));
            }
        }
        "tab.scratch.read" | "tab.scratch.remove" => {
            if !valid_id(&payload["workspaceId"], 256) || !valid_scratch_tab_id(&payload["tabId"]) {
                return Err(anyhow!("Invalid scratch target"));
            }
        }
        "tab.scratch.ensure" => {
            if !valid_id(&payload["workspaceId"], 256)
                || !valid_scratch_tab_id(&payload["tabId"])
                || !valid_scratch_title(&payload["title"])
            {
                return Err(anyhow!("Invalid scratch tab"));
            }
        }
        "tab.scratch.rename" => {
            if !valid_id(&payload["workspaceId"], 256)
                || !valid_scratch_tab_id(&payload["tabId"])
                || !valid_scratch_title(&payload["expectedTitle"])
                || !valid_scratch_title(&payload["title"])
            {
                return Err(anyhow!("Invalid scratch rename"));
            }
        }
        "tab.scratch.write" => {
            if !valid_id(&payload["workspaceId"], 256)
                || !valid_scratch_tab_id(&payload["tabId"])
                || !payload["expectedRevision"]
                    .as_u64()
                    .is_some_and(|revision| revision < i64::MAX as u64)
                || !payload["content"].as_str().is_some_and(|content| {
                    content.len() <= MAX_WORKSPACE_SCRATCH_BYTES && !content.contains('\0')
                })
            {
                return Err(anyhow!("Invalid scratch document"));
            }
        }
        "orchestration.terminals" => {
            if let Some(workspace) = fields.get("workspace") {
                if !workspace.is_null() && !valid_id(workspace, 256) {
                    return Err(anyhow!("Invalid workspace filter"));
                }
            }
        }
        "terminal.read" => {
            if !valid_id(&payload["sessionId"], 128) {
                return Err(anyhow!("Invalid sessionId"));
            }
            if fields
                .get("cursor")
                .is_some_and(|v| !v.is_null() && v.as_u64().is_none())
            {
                return Err(anyhow!("Invalid cursor"));
            }
            if fields.get("maxBytes").is_some_and(|v| {
                !v.is_null() && !v.as_u64().is_some_and(|n| (1..=512 * 1024).contains(&n))
            }) {
                return Err(anyhow!("Invalid maxBytes"));
            }
        }
        "terminal.write" => {
            if !valid_id(&payload["sessionId"], 128)
                || !payload["dataBase64"]
                    .as_str()
                    .is_some_and(|s| s.len() <= 1024 * 1024)
            {
                return Err(anyhow!("Invalid terminal write payload"));
            }
            if fields.get("deferredEnter").is_some_and(|v| !v.is_boolean())
                || fields
                    .get("bracketedPaste")
                    .is_some_and(|v| !v.is_boolean())
            {
                return Err(anyhow!("Invalid terminal write flags"));
            }
        }
        "resize" => {
            let cols = payload["cols"].as_u64().unwrap_or(0);
            let rows = payload["rows"].as_u64().unwrap_or(0);
            if !valid_id(&payload["sessionId"], 128)
                || !(20..=512).contains(&cols)
                || !(5..=200).contains(&rows)
            {
                return Err(anyhow!("Invalid resize payload"));
            }
        }
        "desktopSettings.compareAndSet" => {
            let Some(path) = payload["path"].as_str() else {
                return Err(anyhow!("Missing desktop setting path"));
            };
            let (Some(expected), Some(next)) = (fields.get("expectedValue"), fields.get("value"))
            else {
                return Err(anyhow!("Missing desktop setting values"));
            };
            if !alera_core::desktop_settings_contract::cli_writable(path)
                || !alera_core::desktop_settings_contract::cli_set_value_allowed(path, expected)
                || !alera_core::desktop_settings_contract::cli_set_value_allowed(path, next)
            {
                return Err(anyhow!("Unsupported or invalid shared setting value"));
            }
        }
        "resources.snapshot" => {
            if !payload["appPid"].as_u64().is_some_and(|pid| pid > 0)
                || !matches!(payload["intervalMs"].as_u64(), Some(2000 | 15000))
            {
                return Err(anyhow!("Invalid resource snapshot payload"));
            }
            if let Some(created) = fields.get("appCreationFiletime") {
                if !created.as_str().is_some_and(|s| {
                    !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_digit())
                }) {
                    return Err(anyhow!("Invalid app creation timestamp"));
                }
            }
        }
        "gitFavorites.forWorkspace" => {
            if !payload["rootPath"].as_str().is_some_and(|s| {
                !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control)
            }) {
                return Err(anyhow!("Invalid rootPath"));
            }
        }
        "gitFavorites.forDirectory" => {
            if !payload["rootPath"].as_str().is_some_and(|s| {
                !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control)
            }) || !payload["directory"]
                .as_str()
                .is_some_and(|s| s.len() <= 4096 && !s.chars().any(char::is_control))
            {
                return Err(anyhow!("Invalid directory favorites payload"));
            }
        }
        "tab.pin.list" => {
            if !valid_id(&payload["workspaceId"], 256) {
                return Err(anyhow!("Invalid workspaceId"));
            }
            if fields.get("includeTitles").is_some_and(|v| !v.is_boolean())
                || fields
                    .get("includeTitleGeneration")
                    .is_some_and(|v| !v.is_boolean())
            {
                return Err(anyhow!("Invalid tab pin flags"));
            }
        }
        "workspace.setArchived" => {
            if !valid_id(&payload["id"], 128) || !payload["archived"].is_boolean() {
                return Err(anyhow!("Invalid workspace archive payload"));
            }
        }
        "workspace.setPinned" => {
            if !valid_id(&payload["id"], 128) || !payload["isPinned"].is_boolean() {
                return Err(anyhow!("Invalid workspace pin payload"));
            }
        }
        "workspace.rename" => {
            if !valid_id(&payload["workspaceId"], 128) || !valid_display_name(&payload["name"], 256)
            {
                return Err(anyhow!("Invalid workspace rename payload"));
            }
        }
        "project.rename" => {
            if !valid_id(&payload["id"], 128) || !valid_display_name(&payload["name"], 256) {
                return Err(anyhow!("Invalid project rename payload"));
            }
        }
        "workspaceSection.create" => {
            if !valid_id(&payload["workspaceId"], 128) || !valid_display_name(&payload["name"], 256)
            {
                return Err(anyhow!("Invalid workspace section create payload"));
            }
        }
        "workspaceSection.setForWorkspace" => {
            let section_ok = match payload.get("sectionId") {
                Some(Value::Null) => true,
                Some(value) => valid_id(value, 128),
                None => false,
            };
            if !valid_id(&payload["workspaceId"], 128) || !section_ok {
                return Err(anyhow!("Invalid workspace section assignment payload"));
            }
        }
        "workspaceSection.remove"
        | "workspaceTag.remove"
        | "project.remove.preview"
        | "project.remove" => {
            if !valid_id(&payload["id"], 128) {
                return Err(anyhow!("Invalid record id"));
            }
        }
        "workspaceRelation.link" | "workspaceRelation.unlink" => {
            if !valid_id(&payload["parentWorkspaceId"], 128)
                || !valid_id(&payload["childWorkspaceId"], 128)
                || payload["parentWorkspaceId"] == payload["childWorkspaceId"]
            {
                return Err(anyhow!("Invalid workspace relation payload"));
            }
        }
        "workspaceTag.create" => {
            if !valid_display_name(&payload["name"], 64) {
                return Err(anyhow!("Invalid tag name"));
            }
        }
        "workspaceTag.assign" | "workspaceTag.unassign" => {
            if !valid_id(&payload["workspaceId"], 128) || !valid_id(&payload["tagId"], 128) {
                return Err(anyhow!("Invalid workspace tag assignment payload"));
            }
        }
        "projectConfig.effective" | "projectConfig.remove" => {
            if !valid_id(&payload["projectId"], 128) {
                return Err(anyhow!("Invalid projectId"));
            }
        }
        "projectConfig.upsert" => {
            if !valid_id(&payload["projectId"], 128) || !payload["config"].is_object() {
                return Err(anyhow!("Invalid project config upsert payload"));
            }
        }
        "account.admin.change" => {
            if !valid_account_admin_change(payload) {
                return Err(anyhow!("Invalid account change"));
            }
        }
        "account.devices.change" => {
            if !valid_account_device_change(payload) {
                return Err(anyhow!("Invalid account device change"));
            }
        }
        "peerAccess.update" => {
            if !valid_peer_access_settings(&payload["expected"])
                || !valid_peer_access_settings(&payload["settings"])
            {
                return Err(anyhow!("Invalid peer access settings payload"));
            }
            if let Some(action) = fields.get("activeWork") {
                if !matches!(action.as_str(), Some("stop" | "keep")) {
                    return Err(anyhow!("Invalid peer access activeWork action"));
                }
            }
        }
        "terminalModel.get" | "terminalModel.switch" | "terminalModel.cancel" => {
            if !valid_id(&payload["workspaceId"], 256)
                || !valid_id(&payload["tabId"], 256)
                || !valid_id(&payload["sessionId"], 256)
            {
                return Err(anyhow!("Invalid terminal model target"));
            }
            // The Host checks which models and levels the Agent offers.
            if ["model", "effort"]
                .iter()
                .filter_map(|key| fields.get(*key))
                .any(|value| !valid_display_name(value, 256))
            {
                return Err(anyhow!("Invalid terminal model choice"));
            }
        }
        "peerAccess.setName" => {
            if fields
                .get("name")
                .is_some_and(|name| !name.is_null() && !valid_display_name(name, 256))
                && payload["name"] != ""
            {
                return Err(anyhow!("Invalid computer name"));
            }
        }
        "peerAccess.answer" | "peerHosts.confirm" => {
            let code_ok = payload["code"]
                .as_str()
                .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_digit()));
            if !valid_id(&payload["requestId"], 128) || !code_ok || !payload["agreed"].is_boolean()
            {
                return Err(anyhow!("Invalid peer access answer payload"));
            }
        }
        "peerHosts.connect" | "peerHosts.refresh" | "peerHosts.forget" => {
            if !valid_id(&payload["runtimeId"], 128) {
                return Err(anyhow!("Invalid peer host runtimeId"));
            }
        }
        "peerAccess.limitSource" => {
            if !valid_id(&payload["runtimeId"], 128)
                || !valid_optional_id_list(fields.get("projectIds"))
                || !valid_optional_id_list(fields.get("profileIds"))
            {
                return Err(anyhow!("Invalid peer source limit payload"));
            }
        }
        "peerAccess.revoke" | "peerAccess.forgetSource" => {
            if !valid_id(&payload["runtimeId"], 128) {
                return Err(anyhow!("Invalid peer source runtimeId"));
            }
            if let Some(action) = fields.get("activeWork") {
                if !matches!(action.as_str(), Some("stop" | "keep")) {
                    return Err(anyhow!("Invalid peer access activeWork action"));
                }
            }
        }
        _ => external_agent_methods::validate(method, payload)?,
    }
    Ok((id, method, payload))
}

fn translate_method(method: &str) -> &'static str {
    match method {
        "terminal.write" => "write",
        "runtimeSettings.agentHooksGet" | "runtimeSettings.quotaConfigGet" => "runtimeSettings.get",
        "status.get" => "status.get",
        "mobile.status.get" => "mobile.status.get",
        "tab.list" => "tab.list",
        "tab.upsert" => "tab.upsert",
        "tab.remove" => "tab.remove",
        "tab.scratch.ensure" => "tab.scratch.ensure",
        "tab.scratch.read" => "tab.scratch.read",
        "tab.scratch.remove" => "tab.scratch.remove",
        "tab.scratch.rename" => "tab.scratch.rename",
        "tab.scratch.write" => "tab.scratch.write",
        "orchestration.terminals" => "orchestration.terminals",
        "terminal.read" => "terminal.read",
        "resize" => "resize",
        "desktopSettings.get" => "desktopSettings.get",
        "desktopSettings.compareAndSet" => "desktopSettings.compareAndSet",
        "resources.snapshot" => "resources.snapshot",
        "agentQuota.snapshot" => "agentQuota.snapshot",
        "agentQuota.history" => "agentQuota.history",
        "agentQuota.restoreForecast" => "agentQuota.restoreForecast",
        "agentQuota.consumeCodexResetCredit" => "agentQuota.consumeCodexResetCredit",
        "gitFavorites.forWorkspace" => "gitFavorites.forWorkspace",
        "gitFavorites.forDirectory" => "gitFavorites.forDirectory",
        "tab.pin.list" => "tab.pin.list",
        "project.list" => "project.list",
        "workspace.listAll" => "workspace.listAll",
        "workspaceTag.list" => "workspaceTag.list",
        "workspaceSection.list" => "workspaceSection.list",
        "workspace.setArchived" => "workspace.setArchived",
        "workspace.setPinned" => "workspace.setPinned",
        "workspace.rename" => "workspace.rename",
        "workspaceSection.create" => "workspaceSection.create",
        "workspaceSection.setForWorkspace" => "workspaceSection.setForWorkspace",
        "workspaceSection.remove" => "workspaceSection.remove",
        "workspaceRelation.link" => "workspaceRelation.link",
        "workspaceRelation.unlink" => "workspaceRelation.unlink",
        "workspaceTag.create" => "workspaceTag.create",
        "workspaceTag.assign" => "workspaceTag.assign",
        "workspaceTag.unassign" => "workspaceTag.unassign",
        "workspaceTag.remove" => "workspaceTag.remove",
        "project.remove.preview" => "project.remove.preview",
        "project.remove" => "project.remove",
        "project.rename" => "project.rename",
        "projectConfig.effective" => "projectConfig.effective",
        "projectConfig.remove" => "projectConfig.remove",
        "projectConfig.upsert" => "projectConfig.upsert",
        "account.status" => "account.status",
        "account.devices.list" => "account.devices.list",
        "account.devices.change" => "account.devices.change",
        "account.admin.list" => "account.admin.list",
        "account.admin.change" => "account.admin.change",
        "peerAccess.status" => "peerAccess.status",
        "peerAccess.audit" => "peerAccess.audit",
        "peerAccess.update" => "peerAccess.update",
        "peerAccess.answer" => "peerAccess.answer",
        "peerAccess.setName" => "peerAccess.setName",
        "peerAccess.limitSource" => "peerAccess.limitSource",
        "peerAccess.revoke" => "peerAccess.revoke",
        "peerAccess.forgetSource" => "peerAccess.forgetSource",
        "peerHosts.list" => "peerHosts.list",
        "peerHosts.connect" => "peerHosts.connect",
        "peerHosts.confirm" => "peerHosts.confirm",
        "peerHosts.refresh" => "peerHosts.refresh",
        "peerHosts.forget" => "peerHosts.forget",
        "terminalModel.get" => "terminalModel.get",
        "terminalModel.switch" => "terminalModel.switch",
        "terminalModel.cancel" => "terminalModel.cancel",
        _ => external_agent_methods::method_name(method).expect("validated allowlist"),
    }
}

/// What the Host says for one request of the bridge. The sidebar order is not a
/// Host request: it is read and cut down here as `alera settings` prints it, so
/// that neither the whole preferences nor the activity list pass the bridge.
async fn host_data(
    session: &SharedHostSession,
    method: &str,
    payload: Value,
    timeout: Duration,
) -> Result<Value, MultiplexError> {
    if method != "sidebarOrder.get" {
        return session
            .request(translate_method(method), payload, timeout)
            .await;
    }
    let record = session
        .request("workbenchViewPrefs.get", json!({}), timeout)
        .await?;
    let Some((prefs, revision)) = read_prefs(&record) else {
        return Ok(Value::Null);
    };
    let activity = async {
        session
            .request("workspaceActivity.list", json!({}), timeout)
            .await
            .ok()
    };
    Ok(projection_with_activity(revision, &prefs, activity).await)
}

/// Reading quotas asks the providers, which takes longer than a stored value.
fn request_timeout(method: &str) -> Duration {
    match method {
        "agentQuota.snapshot" => Duration::from_millis(QUOTA_DEADLINE_MS),
        // The Host reads the account again before it uses the credit.
        "agentQuota.consumeCodexResetCredit" => Duration::from_secs(45),
        // These cross the relay to another computer.
        "peerHosts.list" | "peerHosts.connect" | "peerHosts.refresh" => PEER_TIMEOUT,
        _ => external_agent_methods::request_timeout(method).unwrap_or(REQUEST_TIMEOUT),
    }
}

fn project_response(method: &str, data: Value) -> Result<Value, (&'static str, &'static str)> {
    match method {
        "runtimeSettings.agentHooksGet" => native_agent_hooks_projection(&data)
            .map_err(|_| ("invalid_response", "Host hook settings projection failed")),
        "runtimeSettings.quotaConfigGet" => quota_display_config(&data)
            .map_err(|_| ("invalid_response", "Host quota config projection failed")),
        "agentQuota.snapshot" => match validate_quota_response(&data) {
            Ok(()) => Ok(data),
            Err(message) => Err(("invalid_response", message)),
        },
        "agentQuota.history" if data["points"].is_array() => Ok(data),
        "agentQuota.history" => Err(("invalid_response", "Invalid quota history")),
        "agentQuota.restoreForecast" if data["restored"].is_boolean() => Ok(data),
        "agentQuota.restoreForecast" => Err(("invalid_response", "Invalid restore reply")),
        "resources.snapshot" => {
            if data["sessions"].is_array() && data["host"].is_object() {
                Ok(data)
            } else {
                Err(("invalid_response", "Invalid resource snapshot"))
            }
        }
        "account.status" => project_account_status(&data)
            .ok_or(("invalid_response", "Invalid account status response")),
        "account.devices.list" => project_account_devices(&data)
            .ok_or(("invalid_response", "Invalid account device response")),
        "peerAccess.status"
        | "peerAccess.update"
        | "peerAccess.answer"
        | "peerAccess.setName"
        | "peerAccess.limitSource"
        | "peerAccess.revoke"
        | "peerAccess.forgetSource" => project_peer_access_status(&data)
            .ok_or(("invalid_response", "Invalid peer access status response")),
        "peerHosts.list" => {
            project_peer_hosts(&data).ok_or(("invalid_response", "Invalid peer host list response"))
        }
        "peerHosts.connect" => project_peer_question(&data)
            .ok_or(("invalid_response", "Invalid peer pairing response")),
        "peerHosts.refresh" => {
            project_peer_look(&data).ok_or(("invalid_response", "Invalid peer host state response"))
        }
        "peerHosts.confirm" | "peerHosts.forget" => Ok(json!({})),
        "peerAccess.audit" => project_peer_access_audit(&data)
            .ok_or(("invalid_response", "Invalid peer access audit response")),
        "sidebarOrder.get" if data["kind"] == "sidebarOrder" => Ok(data),
        "sidebarOrder.get" => Err((
            "invalid_response",
            "Host returned invalid shared sidebar order preferences",
        )),
        _ => Ok(data),
    }
}

fn connection_event_frame(event: ConnectionEvent) -> Value {
    match event {
        ConnectionEvent::Connected => json!({
            "event": "connectionState",
            "state": "connected",
        }),
        ConnectionEvent::Busy { reason, elapsed_ms } => json!({
            "event": "connectionState",
            "state": "busy",
            "reason": reason,
            "elapsedMs": elapsed_ms,
        }),
        ConnectionEvent::Disconnected { reason, elapsed_ms } => json!({
            "event": "connectionState",
            "state": "disconnected",
            "reason": reason,
            "elapsedMs": elapsed_ms,
        }),
        ConnectionEvent::ManagementSessionChanged(id) => json!({
            "event": "managementSessionChanged",
            "payload": {"managementSessionId": id},
        }),
        ConnectionEvent::ManagementBotsChanged => json!({"event": "managementBotsChanged"}),
        ConnectionEvent::RoomsChanged => json!({"event": "roomsChanged"}),
        ConnectionEvent::WorkspaceTabsChanged(workspace_id) => json!({
            "event": "workspaceTabsChanged",
            "payload": workspace_id.map_or_else(|| json!({}), |id| json!({"workspaceId": id})),
        }),
    }
}

async fn send(out: &Arc<Mutex<tokio::io::Stdout>>, value: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(value)?;
    if bytes.len() > MAX_RESPONSE {
        return Err(anyhow!("RPC response exceeded limit"));
    }
    bytes.push(b'\n');
    let mut guard = out.lock().await;
    guard.write_all(&bytes).await?;
    guard.flush().await?;
    Ok(())
}

pub(crate) async fn run(args: RuntimeDirArgs) -> i32 {
    if run_checked(args).await.is_ok() {
        0
    } else {
        1
    }
}

async fn run_checked(args: RuntimeDirArgs) -> Result<()> {
    let dir = crate::runtime_dir(&args);
    let (event_tx, event_rx) = mpsc::unbounded_channel();
    let session = Arc::new(SharedHostSession::new(dir, false, event_tx));
    run_with_session(session, event_rx).await
}

async fn run_with_session(
    session: Arc<SharedHostSession>,
    mut event_rx: mpsc::UnboundedReceiver<ConnectionEvent>,
) -> Result<()> {
    let output = Arc::new(Mutex::new(tokio::io::stdout()));
    let event_output = output.clone();
    let event_task = tokio::spawn(async move {
        while let Some(event) = event_rx.recv().await {
            if send(&event_output, &connection_event_frame(event))
                .await
                .is_err()
            {
                break;
            }
        }
    });

    let semaphore = Arc::new(Semaphore::new(MAX_IN_FLIGHT_REQUESTS));
    let mut input = BufReader::new(tokio::io::stdin());
    let mut previous = 0u64;
    let mut tasks = tokio::task::JoinSet::new();
    while let Some(line) = read_mcp_line(&mut input).await? {
        let McpLine::Data(line) = line else {
            return Err(anyhow!("Invalid RPC frame"));
        };
        let request: Value = match serde_json::from_str(&line) {
            Ok(request) => request,
            Err(_) => {
                return Err(anyhow!("Invalid RPC JSON"));
            }
        };
        let (id, method, payload) = match validate_envelope(&request) {
            Ok(parsed) => parsed,
            Err(_) => {
                if let Some(id) = request
                    .get("id")
                    .and_then(Value::as_u64)
                    .filter(|n| *n > previous)
                {
                    previous = id;
                    let _ = send(
                        &output,
                        &json!({
                            "id": id,
                            "ok": false,
                            "error": "RPC request rejected by allowlist",
                            "errorKind": "invalid_request",
                            "elapsedMs": 0,
                        }),
                    )
                    .await;
                    continue;
                }
                return Err(anyhow!("Invalid RPC envelope"));
            }
        };
        if id <= previous {
            return Err(anyhow!("Replayed RPC envelope"));
        }
        previous = id;
        let method = method.to_owned();
        let payload = payload.clone();
        let permit = semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| anyhow!("RPC relay closed"))?;
        let session = session.clone();
        let output = output.clone();
        tasks.spawn(async move {
            let _permit = permit;
            let started = tokio::time::Instant::now();
            let timeout = request_timeout(&method);
            let secret = payload["value"].as_str().map(str::to_owned);
            let frame = match host_data(&session, &method, payload, timeout).await {
                Ok(data) => {
                    let elapsed_ms = started.elapsed().as_millis() as u64;
                    match project_response(&method, data) {
                        Ok(result) => json!({
                            "id": id,
                            "ok": true,
                            "result": result,
                            "elapsedMs": elapsed_ms,
                        }),
                        Err((kind, message)) => json!({
                            "id": id,
                            "ok": false,
                            "error": message,
                            "errorKind": kind,
                            "elapsedMs": elapsed_ms,
                        }),
                    }
                }
                Err(error) => {
                    let error_kind = error.error_kind();
                    let elapsed_ms = error.elapsed_ms();
                    let message = if error_kind == "timeout" && error.is_disconnected() {
                        "The Runtime Host is running but did not answer in time"
                    } else if error_kind == "timeout" {
                        "Runtime host request timed out"
                    } else if matches!(
                        error_kind,
                        "not_running" | "disconnected" | "heartbeat_exhausted"
                    ) {
                        "Runtime host unavailable"
                    } else if error_kind == "response_too_large" {
                        "Runtime host response exceeded size limit"
                    } else {
                        "Runtime host request failed"
                    };
                    let refusal = host_refusal::shown(&method, secret.as_deref(), &error);
                    json!({
                        "id": id,
                        "ok": false,
                        "error": refusal.as_deref().unwrap_or(message),
                        "errorKind": error_kind,
                        "elapsedMs": elapsed_ms,
                    })
                }
            };
            let _ = send(&output, &frame).await;
        });
    }
    while tasks.join_next().await.is_some() {}
    drop(session);
    event_task.abort();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_host_client::HeartbeatConfig;
    use tokio::io::AsyncBufReadExt;
    use tokio::net::TcpListener;

    #[test]
    fn management_change_frames_only_forward_the_event_identity() {
        assert_eq!(
            connection_event_frame(ConnectionEvent::ManagementBotsChanged),
            json!({"event":"managementBotsChanged"})
        );
        assert_eq!(
            connection_event_frame(ConnectionEvent::RoomsChanged),
            json!({"event":"roomsChanged"})
        );
        assert_eq!(
            connection_event_frame(ConnectionEvent::WorkspaceTabsChanged(Some("ws-1".into()))),
            json!({"event":"workspaceTabsChanged","payload":{"workspaceId":"ws-1"}})
        );
        assert_eq!(
            connection_event_frame(ConnectionEvent::WorkspaceTabsChanged(None)),
            json!({"event":"workspaceTabsChanged","payload":{}})
        );
    }

    #[test]
    fn allowlist_accepts_only_scoped_rpc_methods() {
        assert!(validate_envelope(&json!({"id":1,"method":"status.get","payload":{}})).is_ok());
        assert!(
            validate_envelope(&json!({"id":34,"method":"mobile.status.get","payload":{}})).is_ok()
        );
        assert!(validate_envelope(
            &json!({"id":35,"method":"mobile.status.get","payload":{"includeNetworkStatus":false}})
        )
        .is_ok());
        assert!(validate_envelope(&json!({"id":36,"method":"mobile.status.get","payload":{"includeNetworkStatus":"false"}})).is_err());
        assert!(validate_envelope(
            &json!({"id":37,"method":"tab.list","payload":{"workspaceId":"ws-1"}})
        )
        .is_ok());
        let tab = json!({
            "id":"tab-1",
            "workspaceId":"ws-1",
            "kind":"webPreview",
            "title":"Report",
            "createdAt":"2026-12-31T00:00:00Z",
            "updatedAt":"2026-12-31T00:00:00Z",
            "payload":{"url":"https://example.test/report"}
        });
        assert!(validate_envelope(&json!({"id":38,"method":"tab.upsert","payload":tab})).is_ok());
        assert!(validate_envelope(
            &json!({"id":39,"method":"tab.remove","payload":{"id":"tab-1"}})
        )
        .is_ok());
        assert!(validate_envelope(
            &json!({"id":40,"method":"tab.remove","payload":{"id":"../bad"}})
        )
        .is_err());
        assert!(validate_envelope(
            &json!({"id":2,"method":"orchestration.terminals","payload":{"workspace":"ws-1"}})
        )
        .is_ok());
        assert!(validate_envelope(
            &json!({"id":3,"method":"terminal.read","payload":{"sessionId":"s-1","maxBytes":4096}})
        )
        .is_ok());
        assert!(validate_envelope(
            &json!({"id":4,"method":"resize","payload":{"sessionId":"s-1","cols":80,"rows":24}})
        )
        .is_ok());
        assert!(validate_envelope(
            &json!({"id":5,"method":"runtimeSettings.agentHooksGet","payload":{}})
        )
        .is_ok());
        assert!(validate_envelope(
            &json!({"id":6,"method":"runtimeSettings.quotaConfigGet","payload":{}})
        )
        .is_ok());
        assert!(validate_envelope(&json!({"id":7,"method":"project.list","payload":{}})).is_ok());
        assert!(
            validate_envelope(&json!({"id":8,"method":"workspace.listAll","payload":{}})).is_ok()
        );
        assert!(
            validate_envelope(&json!({"id":9,"method":"workspaceTag.list","payload":{}})).is_ok()
        );
        assert!(
            validate_envelope(&json!({"id":10,"method":"workspaceSection.list","payload":{}}))
                .is_ok()
        );
        assert!(validate_envelope(
            &json!({"id":15,"method":"workspace.setPinned","payload":{"id":"ws-1","isPinned":true}})
        )
        .is_ok());
        assert!(validate_envelope(&json!({"id":16,"method":"workspace.setArchived","payload":{"id":"ws-1","archived":false}})).is_ok());
        assert!(validate_envelope(
            &json!({"id":17,"method":"workspaceTag.create","payload":{"name":"urgent"}})
        )
        .is_ok());
        assert!(validate_envelope(
            &json!({"id":18,"method":"projectConfig.effective","payload":{"projectId":"p-1"}})
        )
        .is_ok());
        assert!(validate_envelope(&json!({"id":19,"method":"workspaceRelation.link","payload":{"parentWorkspaceId":"a","childWorkspaceId":"a"}})).is_err());

        assert!(
            validate_envelope(&json!({"id":11,"method":"host.shutdown","payload":{}})).is_err()
        );
        assert!(validate_envelope(
            &json!({"id":12,"method":"status.get","payload":{"extra":true}})
        )
        .is_err());
        assert!(validate_envelope(
            &json!({"id":13,"method":"resize","payload":{"sessionId":"s-1","cols":10,"rows":24}})
        )
        .is_err());
        assert!(validate_envelope(
            &json!({"id":14,"method":"resources.snapshot","payload":{"appPid":0,"intervalMs":2000}})
        )
        .is_err());

        let valid_settings = json!({
            "enabled": true,
            "projectIds": ["proj-1"],
            "profiles": {"prof-1": ["bypassPermissions"]},
            "maxConcurrent": 2,
            "dailyLimit": 20
        });
        assert!(
            validate_envelope(&json!({"id":20,"method":"peerAccess.status","payload":{}})).is_ok()
        );
        assert!(
            validate_envelope(&json!({"id":21,"method":"peerAccess.audit","payload":{}})).is_ok()
        );
        assert!(validate_envelope(&json!({"id":22,"method":"peerAccess.update","payload":{"expected":valid_settings,"settings":valid_settings,"activeWork":"stop"}})).is_ok());
        assert!(validate_envelope(&json!({"id":23,"method":"peerAccess.answer","payload":{"requestId":"req-1","code":"123456","agreed":true}})).is_ok());
        assert!(validate_envelope(&json!({"id":24,"method":"peerAccess.limitSource","payload":{"runtimeId":"rt-1","projectIds":["proj-1"],"profileIds":null}})).is_ok());
        assert!(validate_envelope(&json!({"id":25,"method":"peerAccess.revoke","payload":{"runtimeId":"rt-1","activeWork":"keep"}})).is_ok());
        assert!(validate_envelope(
            &json!({"id":26,"method":"peerAccess.forgetSource","payload":{"runtimeId":"rt-1"}})
        )
        .is_ok());

        // Reject wildcard methods, extra fields, out-of-range limits, bad codes, and bad activeWork.
        assert!(
            validate_envelope(&json!({"id":27,"method":"peerHosts.dispatch","payload":{}}))
                .is_err()
        );
        assert!(validate_envelope(
            &json!({"id":28,"method":"peerAccess.status","payload":{"extra":true}})
        )
        .is_err());
        assert!(validate_envelope(&json!({"id":29,"method":"peerAccess.answer","payload":{"requestId":"req-1","code":"12ab56","agreed":true}})).is_err());
        assert!(validate_envelope(&json!({"id":30,"method":"peerAccess.revoke","payload":{"runtimeId":"rt-1","activeWork":"drop"}})).is_err());
        assert!(validate_envelope(&json!({"id":31,"method":"peerAccess.limitSource","payload":{"runtimeId":"rt-1","projectIds":["proj-1"]}})).is_err());
        let mut bad_settings = valid_settings.clone();
        bad_settings["maxConcurrent"] = json!(9);
        assert!(validate_envelope(&json!({"id":32,"method":"peerAccess.update","payload":{"expected":valid_settings,"settings":bad_settings}})).is_err());
        let mut extra_settings = valid_settings.clone();
        extra_settings["token"] = json!("secret");
        assert!(validate_envelope(&json!({"id":33,"method":"peerAccess.update","payload":{"expected":valid_settings,"settings":extra_settings}})).is_err());
    }

    #[test]
    fn pairing_requests_pass_and_the_catalog_stays_behind() {
        let accepts = |method: &str, payload: Value| {
            validate_envelope(&json!({"id":1,"method":method,"payload":payload})).is_ok()
        };
        assert!(accepts("peerHosts.list", json!({})));
        assert!(accepts("peerHosts.connect", json!({"runtimeId":"studio"})));
        assert!(accepts(
            "peerHosts.confirm",
            json!({"requestId":"req-1","code":"123456","agreed":false})
        ));
        assert!(!accepts("peerHosts.forget", json!({})));
        assert!(!accepts(
            "peerHosts.refresh",
            json!({"runtimeId":"studio","x":1})
        ));
        let listed = project_peer_hosts(&json!({"server":"ok","hosts":[{
            "runtimeId":"studio","name":"Studio","online":true,"state":"confirmed",
            "catalog":{"projects":[{"id":"p","name":"Secret"}]}
        }]}))
        .unwrap();
        assert_eq!(listed["hosts"][0]["offered"], 1);
        assert!(!listed.to_string().contains("Secret"));
    }

    #[test]
    fn account_device_requests_are_reviewed_changes_only() {
        let accepts = |method: &str, payload: Value| {
            validate_envelope(&json!({"id":1,"method":method,"payload":payload})).is_ok()
        };
        let key = "A".repeat(43);
        assert!(accepts("account.status", json!({})));
        assert!(accepts("account.devices.list", json!({})));
        assert!(accepts(
            "account.admin.change",
            json!({"accountId":"a","action":"remove","password":"twelve chars long"})
        ));
        assert!(!accepts(
            "account.admin.change",
            json!({"accountId":"a","action":"delete"})
        ));
        assert!(accepts(
            "account.devices.change",
            json!({"action":"approve","kind":"mobile","id":"web-1","value":key}),
        ));
        for action in ["disable", "remove"] {
            assert!(accepts(
                "account.devices.change",
                json!({"action":action,"kind":"runtime","id":"rt-1","value":""}),
            ));
        }
        for payload in [
            json!({"action":"approve","kind":"mobile","id":"web-1","value":""}),
            json!({"action":"approve","kind":"mobile","id":"web-1"}),
            json!({"action":"rename","kind":"mobile","id":"web-1","value":"Phone"}),
            json!({"action":"remove","kind":"account","id":"web-1","value":""}),
            json!({"action":"remove","kind":"mobile","id":"../web","value":""}),
            json!({"action":"remove","kind":"mobile","id":"web-1","value":"","all":true}),
        ] {
            assert!(
                !accepts("account.devices.change", payload.clone()),
                "{payload}"
            );
        }
        for method in ["account.signOut", "account.delete", "account.signIn.local"] {
            assert!(!accepts(method, json!({})), "{method}");
        }
    }

    #[test]
    fn account_projections_keep_only_what_the_device_list_shows() {
        let status = json!({
            "connected": true, "privateCloudEnabled": true, "cloudBaseUrl": "https://secret",
            "account": {"email": "secret@example.com"}
        });
        assert_eq!(
            project_response("account.status", status).unwrap(),
            json!({"connected": true, "privateCloudEnabled": true})
        );
        let list = json!({
            "approved": true, "runtimeId": "rt-1", "fingerprint": "ab", "token": "secret",
            "devices": [{"kind": "mobile", "id": "web-1", "name": "Chrome", "platform": "web",
                "approved": false, "online": false, "createdAt": "2026-12-31T00:00:00Z",
                "lastSeenAt": null, "lastIp": "10.0.0.2", "publicKey": "key",
                "fingerprint": "cd", "session": "secret"}]
        });
        let projected = project_response("account.devices.list", list).unwrap();
        assert!(!projected.to_string().contains("secret"));
        assert_eq!(projected["devices"][0]["publicKey"], "key");
        assert_eq!(projected["devices"][0]["lastSeenAt"], Value::Null);
        assert!(project_response("account.devices.list", json!({})).is_err());
    }

    #[test]
    fn shared_scratch_requests_are_scoped_and_bounded() {
        let request = |method, payload| json!({"id":40,"method":method,"payload":payload});
        for (method, payload) in [
            (
                "tab.scratch.ensure",
                json!({"workspaceId":"ws-1","tabId":"scratch-1","title":"Notes"}),
            ),
            (
                "tab.scratch.read",
                json!({"workspaceId":"ws-1","tabId":"scratch-1"}),
            ),
            (
                "tab.scratch.write",
                json!({"workspaceId":"ws-1","tabId":"scratch-1","expectedRevision":0,"content":"notes"}),
            ),
            (
                "tab.scratch.remove",
                json!({"workspaceId":"ws-1","tabId":"scratch-1"}),
            ),
            (
                "tab.scratch.rename",
                json!({"workspaceId":"ws-1","tabId":"scratch-1","expectedTitle":"Notes","title":"Plan"}),
            ),
        ] {
            assert!(
                validate_envelope(&request(method, payload)).is_ok(),
                "{method}"
            );
        }
        assert!(validate_envelope(&json!({"id":41,"method":"tab.scratch.ensure","payload":{"workspaceId":"ws-1","tabId":"../scratch","title":"Notes"}})).is_err());
        assert!(validate_envelope(&json!({"id":42,"method":"tab.scratch.write","payload":{"workspaceId":"ws-1","tabId":"scratch-1","expectedRevision":0,"content":"bad\0text"}})).is_err());
        assert!(validate_envelope(&json!({"id":43,"method":"tab.scratch.rename","payload":{"workspaceId":"ws-1","tabId":"scratch-1","expectedTitle":"Notes","title":"  "}})).is_err());
    }

    #[test]
    fn terminal_model_menu_requests_are_bounded() {
        let target = json!({"workspaceId":"ws-1","tabId":"tab-1","sessionId":"s-1"});
        let with = |extra: Value| {
            let mut payload = target.clone();
            payload
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            payload
        };
        let accepts = |method: &str, payload: Value| {
            validate_envelope(&json!({"id":1,"method":method,"payload":payload})).is_ok()
        };
        assert!(accepts("terminalModel.get", target.clone()));
        assert!(accepts("terminalModel.cancel", target.clone()));
        assert!(accepts(
            "terminalModel.switch",
            with(json!({"model":"claude-opus-5[1m]","effort":"high"}))
        ));
        assert!(accepts(
            "terminalModel.switch",
            with(json!({"effort":"high"}))
        ));
        assert!(!accepts("terminalModel.get", with(json!({"model":"opus"}))));
        assert!(!accepts("terminalModel.get", json!({"sessionId":"s-1"})));
        assert!(!accepts(
            "terminalModel.switch",
            with(json!({"model":"a\nb"}))
        ));
        assert!(!accepts("terminalModel.switch", with(json!({"text":"rm"}))));
    }

    /// GPUI got "rejected by allowlist" for a menu whose Host side was ready.
    #[test]
    fn every_host_request_named_by_gpui_passes_the_allowlist() {
        // The bridge of GPUI is split by domain: a new file of it belongs here.
        let gpui = concat!(
            include_str!("../../../desktop_gpui/src/runtime_bridge.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_account_devices.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_agent_hooks.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_automations.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_catalog.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_desktop_settings.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_git_favorites.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_host_status.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_mobile.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_polled_reads.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_private_cloud.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_project_responses.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_projects.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_quota.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_settings_command.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_settings_responses.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_tabs.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_terminal_shapes.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_terminal_verbs.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_terminal_verbs_tests.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_workspaces.rs"),
            include_str!("../../../desktop_gpui/src/runtime_bridge_worktrees.rs"),
        );
        let host = concat!(
            include_str!("terminal_host/server/request_table/shared.rs"),
            include_str!("terminal_host/server/requests.rs")
        );
        let methods: std::collections::BTreeSet<&str> = gpui
            .split('"')
            .filter(|text| {
                text.contains('.')
                    && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
                    && host.contains(&format!("\"{text}\""))
            })
            .collect();
        assert!(
            methods.contains("terminalModel.switch") && methods.len() > 20,
            "the names of the requests were not found: {methods:?}"
        );
        for method in methods {
            let request = json!({"id":1,"method":method,"payload":{}});
            if let Err(error) = validate_envelope(&request) {
                assert_ne!(
                    error.to_string(),
                    "Unsupported RPC method",
                    "{method} is used by GPUI but not allowed here"
                );
            }
            assert_eq!(translate_method(method), method);
        }
    }

    #[test]
    fn peer_access_projections_strip_keys_tokens_and_paths() {
        let status = json!({
            "settings": {
                "enabled": false,
                "projectIds": ["p1"],
                "profiles": {"a1": ["skipPermissions"]},
                "maxConcurrent": 2,
                "dailyLimit": 20,
                "secret": "drop"
            },
            "open": false,
            "cloudEnabled": true,
            "signedIn": true,
            "relay": {"state": "connected", "token": "relay-secret", "endpoint": "wss://secret"},
            "projects": [{"id": "p1", "name": "Repo", "path": "C:/secret/repo"}],
            "profiles": [{"id": "a1", "name": "Agent", "agentType": "claude", "risks": ["skipPermissions"], "command": "secret-cmd"}],
            "sources": [{"runtimeId": "rt-2", "name": "Laptop", "publicKey": "base64-pubkey", "state": "allowed", "projectIds": null, "profileIds": null, "approvedAt": "2026-12-30T00:00:00Z", "lastSeenAt": null}],
            "question": null,
            "activeWork": [{"assignmentId": "w1", "title": "Fix", "workspacePath": "C:/secret/ws"}],
            "activeWorkAction": "stop",
            "stoppedAssignmentIds": ["w1"],
            "cancelledWaiting": [{"assignmentId": "w2", "workspacePath": "C:/secret/ws"}]
        });
        let projected = project_response("peerAccess.status", status).unwrap();
        let text = projected.to_string();
        assert!(!text.contains("base64-pubkey"));
        assert!(!text.contains("publicKey"));
        assert!(!text.contains("relay-secret"));
        assert!(!text.contains("C:/secret"));
        assert!(!text.contains("secret-cmd"));
        assert!(!text.contains("\"secret\""));
        assert_eq!(projected["relay"], json!({"state": "connected"}));
        assert_eq!(projected["sources"][0]["runtimeId"], "rt-2");
        assert_eq!(projected["stoppedAssignmentIds"], json!(["w1"]));
        assert_eq!(
            projected["cancelledWaiting"],
            json!([{"assignmentId": "w2"}])
        );

        let audit = json!({
            "items": [{
                "at": "2026-12-30T00:00:00Z",
                "runtimeId": "rt-2",
                "name": "Laptop",
                "action": "peerAccess.revoke",
                "workId": "w1",
                "outcome": "ok",
                "reason": null,
                "path": "C:/secret/path"
            }]
        });
        let projected_audit = project_response("peerAccess.audit", audit).unwrap();
        assert!(!projected_audit.to_string().contains("C:/secret"));
        assert_eq!(projected_audit["items"][0]["action"], "peerAccess.revoke");
    }

    #[test]
    fn polled_reads_carry_what_the_cli_prints() {
        let data: Value =
            serde_json::from_str(include_str!("../tests/fixtures/polled_host_reads.json")).unwrap();
        for (method, name) in [
            ("workspace.listAll", "workspaces"),
            ("agentQuota.snapshot", "quota"),
        ] {
            let host = data[name]["host"].clone();
            assert_eq!(project_response(method, host.clone()).unwrap(), host);
        }
        assert_eq!(data["quota"]["host"], data["quota"]["cli"]);
        assert!(project_response("agentQuota.snapshot", json!({"error":"x"})).is_err());
    }

    #[test]
    fn quota_reads_take_one_known_account_and_more_time() {
        let accepts = |payload: Value| {
            validate_envelope(&json!({"id":1,"method":"agentQuota.snapshot","payload":payload}))
                .is_ok()
        };
        assert!(accepts(
            json!({"forceRefresh":false,"provider":null,"accountId":null})
        ));
        assert!(accepts(
            json!({"forceRefresh":true,"provider":"claude","accountId":"work"})
        ));
        for payload in [
            json!({}),
            json!({"forceRefresh":"yes"}),
            json!({"forceRefresh":true,"provider":"unknown"}),
            json!({"forceRefresh":true,"provider":"claude","accountId":" "}),
            json!({"forceRefresh":true,"accountId":"work"}),
            json!({"forceRefresh":true,"environmentValues":{}}),
        ] {
            assert!(!accepts(payload.clone()), "{payload}");
        }
        assert_eq!(
            translate_method("agentQuota.snapshot"),
            "agentQuota.snapshot"
        );
        assert_eq!(
            request_timeout("agentQuota.snapshot"),
            Duration::from_secs(60)
        );
        assert_eq!(request_timeout("workspace.listAll"), REQUEST_TIMEOUT);
    }

    #[test]
    fn projections_strip_secrets_from_runtime_settings() {
        let raw = json!({
            "revision": 7,
            "agentStatusHooks": {"claude": true, "codex": false},
            "agentQuotas": {"enabledProviders": ["claude", "codex"], "secret": "drop-me"},
            "aiTextGeneration": {"apiKey": "must-not-leak"}
        });
        let hooks = project_response("runtimeSettings.agentHooksGet", raw.clone()).unwrap();
        assert_eq!(hooks["revision"], 7);
        assert!(hooks.get("aiTextGeneration").is_none());
        let quota = project_response("runtimeSettings.quotaConfigGet", raw).unwrap();
        assert_eq!(quota, json!({"enabledProviders": ["claude", "codex"]}));
    }

    #[test]
    fn the_sidebar_order_is_the_only_way_to_its_host_data() {
        let accepts = |method: &str, payload: Value| {
            validate_envelope(&json!({"id":1,"method":method,"payload":payload})).is_ok()
        };
        assert!(accepts("sidebarOrder.get", json!({})));
        assert!(!accepts("sidebarOrder.get", json!({"kind":"project"})));
        for method in [
            "workbenchViewPrefs.get",
            "workbenchViewPrefs.update",
            "workspaceActivity.list",
            "sidebarOrder.set",
        ] {
            assert!(!accepts(method, json!({})), "{method}");
        }
        assert!(project_response("sidebarOrder.get", Value::Null).is_err());
    }

    #[tokio::test]
    async fn the_sidebar_order_is_what_the_cli_prints() {
        let data: Value =
            serde_json::from_str(include_str!("../tests/fixtures/polled_host_reads.json")).unwrap();
        let (dir, _) = spawn_mock_host("sidebar_order").await;
        let (events, _received) = mpsc::unbounded_channel();
        let session = SharedHostSession::new(dir.path().to_path_buf(), false, events);
        let answer = host_data(&session, "sidebarOrder.get", json!({}), REQUEST_TIMEOUT)
            .await
            .unwrap();
        assert_eq!(answer, data["sidebarOrder"]["cli"]);
        assert_eq!(
            project_response("sidebarOrder.get", answer.clone()).unwrap(),
            answer
        );
    }

    async fn spawn_mock_host(
        mode: &'static str,
    ) -> (tempfile::TempDir, Arc<std::sync::atomic::AtomicUsize>) {
        let dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let accepts_bg = accepts.clone();
        std::fs::write(
            dir.path().join("host.json"),
            serde_json::to_string(&json!({
                "protocolVersion": crate::terminal_host::protocol::PROTOCOL_VERSION,
                "port": port,
                "token": "test-token",
                "runtimeCapabilities": [
                    crate::terminal_host::protocol::RUNTIME_HOST_CAPABILITY,
                    crate::terminal_host::protocol::RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
                    crate::terminal_host::protocol::RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
                ],
            }))
            .unwrap(),
        )
        .unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
                };
                accepts_bg.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                tokio::spawn(async move {
                    let (r, w) = socket.into_split();
                    let w = Arc::new(tokio::sync::Mutex::new(w));
                    let mut lines = tokio::io::BufReader::new(r).lines();
                    let mut status_probes = 0usize;
                    while let Ok(Some(line)) = lines.next_line().await {
                        let Ok(req) = serde_json::from_str::<Value>(&line) else {
                            break;
                        };
                        let id = req["id"].as_i64().unwrap_or(0);
                        let kind = req["type"].as_str().unwrap_or("");
                        match (mode, kind) {
                            (_, "hello") => {
                                let reply = json!({"id": id, "ok": true, "payload": {}});
                                let _ = w
                                    .lock()
                                    .await
                                    .write_all(format!("{reply}\n").as_bytes())
                                    .await;
                            }
                            ("single_timeout_recovers", "orchestration.terminals") => {
                                let w = w.clone();
                                tokio::spawn(async move {
                                    tokio::time::sleep(Duration::from_millis(120)).await;
                                    let reply =
                                        json!({"id": id, "ok": true, "payload": {"items": []}});
                                    let _ = w
                                        .lock()
                                        .await
                                        .write_all(format!("{reply}\n").as_bytes())
                                        .await;
                                });
                            }
                            (
                                "sidebar_order",
                                "workbenchViewPrefs.get" | "workspaceActivity.list",
                            ) => {
                                let data: Value = serde_json::from_str(include_str!(
                                    "../tests/fixtures/polled_host_reads.json"
                                ))
                                .unwrap();
                                let part = if kind == "workbenchViewPrefs.get" {
                                    "record"
                                } else {
                                    "activity"
                                };
                                let reply = json!({"id": id, "ok": true, "payload": data["sidebarOrder"][part]});
                                let _ = w
                                    .lock()
                                    .await
                                    .write_all(format!("{reply}\n").as_bytes())
                                    .await;
                            }
                            ("single_timeout_recovers", "status.get") => {
                                let reply =
                                    json!({"id": id, "ok": true, "payload": {"activeSessions": 2}});
                                let _ = w
                                    .lock()
                                    .await
                                    .write_all(format!("{reply}\n").as_bytes())
                                    .await;
                            }
                            ("heartbeat_disconnect", "status.get") => {
                                status_probes += 1;
                                let _ = status_probes;
                            }
                            ("multiplex", "slow") => {
                                let w = w.clone();
                                tokio::spawn(async move {
                                    tokio::time::sleep(Duration::from_millis(180)).await;
                                    let reply =
                                        json!({"id": id, "ok": true, "payload": {"which": "slow"}});
                                    let _ = w
                                        .lock()
                                        .await
                                        .write_all(format!("{reply}\n").as_bytes())
                                        .await;
                                });
                            }
                            ("multiplex", "fast") => {
                                let reply =
                                    json!({"id": id, "ok": true, "payload": {"which": "fast"}});
                                let _ = w
                                    .lock()
                                    .await
                                    .write_all(format!("{reply}\n").as_bytes())
                                    .await;
                            }
                            _ => {}
                        }
                    }
                });
            }
        });
        (dir, accepts)
    }

    #[tokio::test]
    async fn single_timeout_keeps_shared_socket_and_recovers() {
        let (dir, accepts) = spawn_mock_host("single_timeout_recovers").await;
        let (event_tx, mut event_rx) = mpsc::unbounded_channel();
        let session = SharedHostSession::with_heartbeat(
            dir.path().to_path_buf(),
            false,
            HeartbeatConfig {
                interval: Duration::from_millis(60),
                probe_timeout: Duration::from_millis(40),
                failure_limit: 3,
            },
            event_tx,
        );
        let timeout_err = session
            .request(
                "orchestration.terminals",
                json!({}),
                Duration::from_millis(35),
            )
            .await
            .unwrap_err();
        assert_eq!(timeout_err.error_kind(), "timeout");

        let status = session
            .request("status.get", json!({}), Duration::from_millis(500))
            .await
            .unwrap();
        assert_eq!(status["activeSessions"], 2);
        assert_eq!(accepts.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(matches!(
            event_rx.try_recv(),
            Ok(ConnectionEvent::Connected)
        ));
        assert!(event_rx.try_recv().is_err());
    }

    #[tokio::test]
    async fn three_consecutive_probe_failures_disconnect_session() {
        let (dir, accepts) = spawn_mock_host("heartbeat_disconnect").await;
        let (event_tx, mut event_rx) = mpsc::unbounded_channel();
        let session = SharedHostSession::with_heartbeat(
            dir.path().to_path_buf(),
            false,
            HeartbeatConfig {
                interval: Duration::from_millis(30),
                probe_timeout: Duration::from_millis(30),
                failure_limit: 3,
            },
            event_tx,
        );
        let err = session
            .request("status.get", json!({}), Duration::from_millis(25))
            .await
            .unwrap_err();
        assert_eq!(err.error_kind(), "timeout");

        let mut disconnected_reason = None;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while tokio::time::Instant::now() < deadline {
            if let Ok(event) =
                tokio::time::timeout(Duration::from_millis(100), event_rx.recv()).await
            {
                if let Some(ConnectionEvent::Disconnected { reason, .. }) = event {
                    disconnected_reason = Some(reason);
                    break;
                }
            }
        }
        assert_eq!(disconnected_reason, Some("heartbeat_exhausted"));
        assert_eq!(accepts.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn multiplexed_fast_request_finishes_before_slow_request() {
        let (dir, accepts) = spawn_mock_host("multiplex").await;
        let (event_tx, _event_rx) = mpsc::unbounded_channel();
        let session = Arc::new(SharedHostSession::new(
            dir.path().to_path_buf(),
            false,
            event_tx,
        ));
        // The order counts, not the time: a busy computer is slow as a whole.
        let (answered, mut answers) = mpsc::unbounded_channel();
        for method in ["slow", "fast"] {
            let (session, answered) = (session.clone(), answered.clone());
            tokio::spawn(async move {
                let answer = session
                    .request(method, json!({}), Duration::from_secs(10))
                    .await
                    .unwrap();
                let _ = answered.send(answer["which"].clone());
            });
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        assert_eq!(answers.recv().await.unwrap(), "fast");
        assert_eq!(answers.recv().await.unwrap(), "slow");
        assert_eq!(accepts.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}
