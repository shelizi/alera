//! Local desktop-only multiplexed RPC relay for Alera Native GPUI.
//! Keeps Host credentials and the single persistent TCP socket inside the CLI.
//! Never starts a Host, accepts arbitrary RPCs, or leaks raw Host paths/tokens.
use crate::{
    agent_quota_commands::quota_display_config,
    cli::RuntimeDirArgs,
    desktop_settings_commands::hook_cas_contract::native_agent_hooks_projection,
    mcp::{read_mcp_line, McpLine},
    runtime_host_client::{ConnectionEvent, SharedHostSession, REQUEST_TIMEOUT},
};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::sync::Arc;
#[cfg(test)]
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, Mutex, Semaphore};

const MAX_RESPONSE: usize = 2 * 1024 * 1024;
const MAX_IN_FLIGHT_REQUESTS: usize = 64;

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
        | "workspaceSection.list" => &[],
        "orchestration.terminals" => &["workspace"],
        "terminal.read" => &["sessionId", "cursor", "maxBytes"],
        "terminal.write" => &["sessionId", "dataBase64", "deferredEnter", "bracketedPaste"],
        "resize" => &["sessionId", "cols", "rows"],
        "desktopSettings.compareAndSet" => &["path", "expectedValue", "value"],
        "resources.snapshot" => &["appPid", "intervalMs", "appCreationFiletime"],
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
        _ => return Err(anyhow!("Unsupported RPC method")),
    };
    if fields.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(anyhow!("Unexpected RPC payload field"));
    }
    match method {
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
            if fields.get("cursor").is_some_and(|v| !v.is_null() && v.as_u64().is_none()) {
                return Err(anyhow!("Invalid cursor"));
            }
            if fields
                .get("maxBytes")
                .is_some_and(|v| !v.is_null() && !v.as_u64().is_some_and(|n| (1..=512 * 1024).contains(&n)))
            {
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
                || fields.get("bracketedPaste").is_some_and(|v| !v.is_boolean())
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
            let (Some(expected), Some(next)) =
                (fields.get("expectedValue"), fields.get("value"))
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
                if !created
                    .as_str()
                    .is_some_and(|s| !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_digit()))
                {
                    return Err(anyhow!("Invalid app creation timestamp"));
                }
            }
        }
        "gitFavorites.forWorkspace" => {
            if !payload["rootPath"]
                .as_str()
                .is_some_and(|s| !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control))
            {
                return Err(anyhow!("Invalid rootPath"));
            }
        }
        "gitFavorites.forDirectory" => {
            if !payload["rootPath"]
                .as_str()
                .is_some_and(|s| !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control))
                || !payload["directory"]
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
            if !valid_id(&payload["workspaceId"], 128)
                || !valid_display_name(&payload["name"], 256)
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
            if !valid_id(&payload["workspaceId"], 128)
                || !valid_display_name(&payload["name"], 256)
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
        _ => {}
    }
    Ok((id, method, payload))
}

fn translate_method(method: &str) -> &'static str {
    match method {
        "terminal.write" => "write",
        "runtimeSettings.agentHooksGet" | "runtimeSettings.quotaConfigGet" => "runtimeSettings.get",
        "status.get" => "status.get",
        "orchestration.terminals" => "orchestration.terminals",
        "terminal.read" => "terminal.read",
        "resize" => "resize",
        "desktopSettings.get" => "desktopSettings.get",
        "desktopSettings.compareAndSet" => "desktopSettings.compareAndSet",
        "resources.snapshot" => "resources.snapshot",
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
        _ => unreachable!("validated allowlist"),
    }
}

fn project_response(method: &str, data: Value) -> Result<Value, (&'static str, &'static str)> {
    match method {
        "runtimeSettings.agentHooksGet" => native_agent_hooks_projection(&data)
            .map_err(|_| ("invalid_response", "Host hook settings projection failed")),
        "runtimeSettings.quotaConfigGet" => quota_display_config(&data)
            .map_err(|_| ("invalid_response", "Host quota config projection failed")),
        "resources.snapshot" => {
            if data["sessions"].is_array() && data["host"].is_object() {
                Ok(data)
            } else {
                Err(("invalid_response", "Invalid resource snapshot"))
            }
        }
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
                if let Some(id) = request.get("id").and_then(Value::as_u64).filter(|n| *n > previous) {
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
        let host_method = translate_method(&method);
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
            let frame = match session.request(host_method, payload, REQUEST_TIMEOUT).await {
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
                    } else if matches!(error_kind, "not_running" | "disconnected" | "heartbeat_exhausted") {
                        "Runtime host unavailable"
                    } else if error_kind == "response_too_large" {
                        "Runtime host response exceeded size limit"
                    } else {
                        "Runtime host request failed"
                    };
                    json!({
                        "id": id,
                        "ok": false,
                        "error": message,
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
    fn allowlist_accepts_only_scoped_rpc_methods() {
        assert!(validate_envelope(&json!({"id":1,"method":"status.get","payload":{}})).is_ok());
        assert!(validate_envelope(&json!({"id":2,"method":"orchestration.terminals","payload":{"workspace":"ws-1"}})).is_ok());
        assert!(validate_envelope(&json!({"id":3,"method":"terminal.read","payload":{"sessionId":"s-1","maxBytes":4096}})).is_ok());
        assert!(validate_envelope(&json!({"id":4,"method":"resize","payload":{"sessionId":"s-1","cols":80,"rows":24}})).is_ok());
        assert!(validate_envelope(&json!({"id":5,"method":"runtimeSettings.agentHooksGet","payload":{}})).is_ok());
        assert!(validate_envelope(&json!({"id":6,"method":"runtimeSettings.quotaConfigGet","payload":{}})).is_ok());
        assert!(validate_envelope(&json!({"id":7,"method":"project.list","payload":{}})).is_ok());
        assert!(validate_envelope(&json!({"id":8,"method":"workspace.listAll","payload":{}})).is_ok());
        assert!(validate_envelope(&json!({"id":9,"method":"workspaceTag.list","payload":{}})).is_ok());
        assert!(validate_envelope(&json!({"id":10,"method":"workspaceSection.list","payload":{}})).is_ok());
        assert!(validate_envelope(&json!({"id":15,"method":"workspace.setPinned","payload":{"id":"ws-1","isPinned":true}})).is_ok());
        assert!(validate_envelope(&json!({"id":16,"method":"workspace.setArchived","payload":{"id":"ws-1","archived":false}})).is_ok());
        assert!(validate_envelope(&json!({"id":17,"method":"workspaceTag.create","payload":{"name":"urgent"}})).is_ok());
        assert!(validate_envelope(&json!({"id":18,"method":"projectConfig.effective","payload":{"projectId":"p-1"}})).is_ok());
        assert!(validate_envelope(&json!({"id":19,"method":"workspaceRelation.link","payload":{"parentWorkspaceId":"a","childWorkspaceId":"a"}})).is_err());

        assert!(validate_envelope(&json!({"id":11,"method":"host.shutdown","payload":{}})).is_err());
        assert!(validate_envelope(&json!({"id":12,"method":"status.get","payload":{"extra":true}})).is_err());
        assert!(validate_envelope(&json!({"id":13,"method":"resize","payload":{"sessionId":"s-1","cols":10,"rows":24}})).is_err());
        assert!(validate_envelope(&json!({"id":14,"method":"resources.snapshot","payload":{"appPid":0,"intervalMs":2000}})).is_err());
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
                                let _ = w.lock().await.write_all(format!("{reply}\n").as_bytes()).await;
                            }
                            ("single_timeout_recovers", "orchestration.terminals") => {
                                let w = w.clone();
                                tokio::spawn(async move {
                                    tokio::time::sleep(Duration::from_millis(120)).await;
                                    let reply = json!({"id": id, "ok": true, "payload": {"items": []}});
                                    let _ = w.lock().await.write_all(format!("{reply}\n").as_bytes()).await;
                                });
                            }
                            ("single_timeout_recovers", "status.get") => {
                                let reply = json!({"id": id, "ok": true, "payload": {"activeSessions": 2}});
                                let _ = w.lock().await.write_all(format!("{reply}\n").as_bytes()).await;
                            }
                            ("heartbeat_disconnect", "status.get") => {
                                status_probes += 1;
                                let _ = status_probes;
                            }
                            ("multiplex", "slow") => {
                                let w = w.clone();
                                tokio::spawn(async move {
                                    tokio::time::sleep(Duration::from_millis(180)).await;
                                    let reply = json!({"id": id, "ok": true, "payload": {"which": "slow"}});
                                    let _ = w.lock().await.write_all(format!("{reply}\n").as_bytes()).await;
                                });
                            }
                            ("multiplex", "fast") => {
                                let reply = json!({"id": id, "ok": true, "payload": {"which": "fast"}});
                                let _ = w.lock().await.write_all(format!("{reply}\n").as_bytes()).await;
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
            .request("orchestration.terminals", json!({}), Duration::from_millis(35))
            .await
            .unwrap_err();
        assert_eq!(timeout_err.error_kind(), "timeout");

        let status = session
            .request("status.get", json!({}), Duration::from_millis(500))
            .await
            .unwrap();
        assert_eq!(status["activeSessions"], 2);
        assert_eq!(accepts.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(matches!(event_rx.try_recv(), Ok(ConnectionEvent::Connected)));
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
            if let Ok(event) = tokio::time::timeout(Duration::from_millis(100), event_rx.recv()).await {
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
