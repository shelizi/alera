//! Local desktop-only management relay. A narrow, bounded stdio protocol
//! keeps Host credentials and the authenticated socket inside the CLI.
//! This never starts a Host, accepts arbitrary RPCs or retries mutations.
use crate::{
    cli::RuntimeDirArgs,
    management_mcp_errors::reason,
    mcp::{read_mcp_line, McpLine},
    runtime_host_client::{ConnectionEvent, MultiplexError, SharedHostSession},
    terminal_host::{desktop_request, diagnostics::redaction::redact, DesktopRequest},
};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, Mutex, Semaphore};

#[cfg(test)]
mod request_snapshot_tests;

const MAX_RESPONSE: usize = 2 * 1024 * 1024;
const MAX_IN_FLIGHT_REQUESTS: usize = 64;
fn canonical_uuid(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok_and(|u| u.to_string() == s))
}

/// The three fields of every request. An app that gets these wrong cannot be
/// understood any more, so its connection ends.
fn envelope(value: &Value) -> Result<(u64, &str, &Value)> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("Invalid management request"))?;
    if obj.len() != 3 {
        return Err(anyhow!("Invalid management envelope"));
    }
    let id = value["id"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or_else(|| anyhow!("Invalid request ID"))?;
    let method = value["method"]
        .as_str()
        .ok_or_else(|| anyhow!("Invalid management method"))?;
    let payload = &value["payload"];
    if !payload.is_object() {
        return Err(anyhow!("Invalid management payload"));
    }
    Ok((id, method, payload))
}

/// Whether the app may ask for this. Only the one request is refused, because
/// all others share the connection. What is allowed is in the request table of
/// the Host; here are only the values a table cannot describe.
fn check_scope(method: &str, payload: &Value) -> Result<&'static DesktopRequest> {
    let fields = payload
        .as_object()
        .ok_or_else(|| anyhow!("Invalid management payload"))?;
    let request =
        desktop_request(method).ok_or_else(|| anyhow!("Unsupported management method"))?;
    if method == "executionPlans"
        && !crate::terminal_host::valid_native_execution_workspace(payload)
    {
        return Err(anyhow!("Invalid execution plans workspace"));
    }
    if method == "terminalClaims"
        && crate::terminal_host::native_terminal_claim_query(payload).is_none()
    {
        return Err(anyhow!("Invalid terminal claims workspace"));
    }
    if method == "usageProfiles"
        && (!payload["days"]
            .as_u64()
            .is_some_and(|days| matches!(days, 7 | 30 | 90))
            || (fields.contains_key("includeModels")
                && payload["includeModels"].as_bool() != Some(true)))
    {
        return Err(anyhow!("Invalid usage period"));
    }
    if fields.keys().any(|key| !request.accepts(key))
        || (request.names_session && !canonical_uuid(&payload["managementSessionId"]))
        || (request.names_generation && !canonical_uuid(&payload["generation"]))
    {
        return Err(anyhow!("Invalid named management scope"));
    }
    Ok(request)
}

async fn send(out: &Arc<Mutex<tokio::io::Stdout>>, value: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(value)?;
    if bytes.len() > MAX_RESPONSE {
        return Err(anyhow!("Management response exceeded limit"));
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

const FILE_REASON_TEMPLATES: [&str; 10] = [
    "{name} is larger than 25 MB and cannot be sent.",
    "{name} is empty and cannot be sent.",
    "{name} looks like a secret file and was not sent.",
    "{name} no longer exists.",
    "{name} changed while it was being sent. Send it again.",
    "The other computer does not have enough storage space for {name}.",
    "{name} could not be verified after transfer.",
    "{name} is not a regular file that can be sent.",
    "{name} could not be read.",
    "{name} could not be sent.",
];

/// Checks filename templates before generic Host sentence checks so a
/// relative path starting with an uppercase letter never bypasses the
/// filename guard.
fn host_rejection_reason(message: &str) -> Option<String> {
    let trimmed = message.trim();
    if let Some(name) = FILE_REASON_TEMPLATES.iter().find_map(|template| {
        let (before, after) = template.split_once("{name}")?;
        trimmed.strip_prefix(before)?.strip_suffix(after)
    }) {
        let plain = !name.is_empty()
            && name.chars().count() <= 255
            && !name.contains(['/', '\\', ':'])
            && !name.contains(char::is_control);
        return plain.then(|| redact(trimmed));
    }
    reason(trimmed)
}

/// Only a plain name passes, never something that could hold a path.
fn stable_code(code: &str) -> bool {
    (1..=64).contains(&code.len())
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn refused(id: u64) -> Value {
    json!({
        "id": id,
        "error": "Management request not allowed",
        "reason": null,
        "errorKind": "not_allowed",
        "elapsedMs": 0,
    })
}

/// The name the Host knows an allowed request by, and how long to wait for it.
fn admit(method: &str, payload: &Value) -> Result<(String, u64)> {
    let request = check_scope(method, payload)?;
    Ok((request.host_name.clone(), request.wait.as_millis() as u64))
}

fn connection_event_frame(event: ConnectionEvent) -> Value {
    match event {
        ConnectionEvent::Connected => json!({
            "event": "connectionState",
            "state": "connected",
            // An app next to an older bridge must keep asking.
            "announcesChanges": true,
            "announcesBotAndRoomChanges": true,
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

async fn run_checked(args: RuntimeDirArgs) -> Result<()> {
    let dir = crate::runtime_dir(&args);
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let session = Arc::new(SharedHostSession::new(dir, true, event_tx));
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
            return Err(anyhow!("Invalid management frame"));
        };
        let request: Value = serde_json::from_str(&line)?;
        let (id, method, payload) = envelope(&request)?;
        if id <= previous {
            return Err(anyhow!("Replayed management envelope"));
        }
        previous = id;
        let Ok((request_type, deadline_ms)) = admit(method, payload) else {
            send(&output, &refused(id)).await?;
            continue;
        };
        let payload = payload.clone();
        let permit = semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| anyhow!("Management relay closed"))?;
        let session = session.clone();
        let output = output.clone();
        tasks.spawn(async move {
            let _permit = permit;
            let frame = match session
                .request(&request_type, payload, Duration::from_millis(deadline_ms))
                .await
            {
                Ok(result) => json!({ "id": id, "result": result }),
                Err(error) => {
                    // Never retry mutations or expose raw Host error paths/tokens.
                    // A single timeout leaves the shared socket alive for heartbeat probing.
                    let error_kind = error.error_kind();
                    let elapsed_ms = error.elapsed_ms();
                    let message = if error_kind == "timeout" {
                        "Management request timed out; outcome unknown"
                    } else if matches!(
                        error_kind,
                        "not_running" | "disconnected" | "heartbeat_exhausted"
                    ) {
                        "Runtime host unavailable; refresh before retrying"
                    } else {
                        "Management request rejected or outcome unknown"
                    };
                    // Only a sentence the Host wrote for the user passes.
                    let (reason, code) = match &error {
                        MultiplexError::HostRejected { message, code, .. } => (
                            host_rejection_reason(message),
                            code.as_deref().filter(|code| stable_code(code)),
                        ),
                        _ => (None, None),
                    };
                    json!({
                        "id": id,
                        "error": message,
                        "reason": reason,
                        "errorCode": code,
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

    fn validate(value: &Value) -> Result<()> {
        let (_, method, payload) = envelope(value)?;
        check_scope(method, payload).map(|_| ())
    }

    #[test]
    fn changes_of_the_host_are_passed_on_without_their_content() {
        let frame = connection_event_frame(ConnectionEvent::Connected);
        assert_eq!(frame["announcesChanges"], true);
        assert_eq!(frame["announcesBotAndRoomChanges"], true);
        let changed = ConnectionEvent::ManagementSessionChanged("a".into());
        assert_eq!(
            connection_event_frame(changed),
            json!({"event":"managementSessionChanged","payload":{"managementSessionId":"a"}})
        );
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
    fn remote_room_worker_accepts_attachments_and_refuses_unknown_fields() {
        let request = |payload| json!({"id":1,"method":"startRemoteRoomWorker","payload":payload});
        let fields = json!({
            "messageId":"message-1","runtimeId":"studio","projectId":"app",
            "workspaceId":"main","profileId":"codex","text":"Review this file",
            "attachments":[{"path":"C:/work/notes.txt"}]
        });
        assert!(validate(&request(fields)).is_ok());
        assert!(validate(&request(json!({
            "messageId":"message-1","runtimeId":"studio","projectId":"app",
            "workspaceId":"main","profileId":"codex","text":"Review this file",
            "attachments":[{"path":"C:/work/notes.txt"}],"unexpected":true
        })))
        .is_err());
    }

    #[test]
    fn a_file_problem_passes_with_any_name_but_never_with_a_path() {
        for text in [
            "notes.txt is larger than 25 MB and cannot be sent.",
            "報告.pdf could not be read.",
            "database_dump.sql could not be read.",
            "The other computer does not have enough storage space for database_dump.sql.",
        ] {
            assert_eq!(host_rejection_reason(text).as_deref(), Some(text), "{text}");
        }
        for text in [
            "C:/work/notes.txt could not be read.",
            "C:\\work\\notes.txt could not be read.",
            "Subdir/secret.txt could not be read.",
            "Database/dump.sql could not be sent.",
            "The other computer does not have enough storage space for C:/work/db.sql.",
            "notes\nbad.txt could not be read.",
            " could not be read.",
            "notes.txt: os error 5",
        ] {
            assert_eq!(host_rejection_reason(text), None, "{text}");
        }
        assert_eq!(
            host_rejection_reason("The other computer is not connected.").as_deref(),
            Some("The other computer is not connected.")
        );
    }

    #[test]
    fn a_request_outside_its_scope_is_understood_but_refused() {
        let request = json!({"id":7,"method":"rooms","payload":{"path":"C:/"}});
        let (id, method, payload) = envelope(&request).unwrap();
        assert!(check_scope(method, payload).is_err());
        assert_eq!(refused(id)["id"], 7);
        for broken in [
            json!({"id":0,"method":"rooms","payload":{}}),
            json!({"id":1,"method":"rooms","payload":[]}),
            json!({"id":1,"method":"rooms","payload":{},"token":"x"}),
        ] {
            assert!(envelope(&broken).is_err());
        }
    }
    #[test]
    fn native_execution_plans_allowlist_rejects_wildcard_and_mutation_fields() {
        let envelope = |payload| json!({"id":1,"method":"executionPlans","payload":payload});
        assert!(validate(&envelope(json!({"workspace":"workspace-1"}))).is_ok());
        assert!(validate(&envelope(
            json!({"workspace":"workspace-1","includeStages":true})
        ))
        .is_ok());
        assert!(validate(&envelope(
            json!({"workspace":"workspace-1","includeReview":true})
        ))
        .is_ok());
        for payload in [
            json!({}),
            json!({"workspace":"*"}),
            json!({"workspace":"one","approve":true}),
            json!({"workspace":"one","includeStages":false}),
            json!({"workspace":"one","includeReview":false}),
            json!({"workspace":"one","includeReview":true,"includeStages":true}),
            json!({"workspace":"one","includeReview":true,"revision":"not-authority"}),
            json!({"workspace":"a".repeat(129)}),
        ] {
            assert!(validate(&envelope(payload)).is_err());
        }
        assert!(validate(
            &json!({"id":1,"method":"runPolicyApprove","payload":{"workspace":"one"}})
        )
        .is_err());
    }

    #[test]
    fn local_configuration_backup_stdio_accepts_no_arguments() {
        let request =
            |payload| json!({"id":1,"method":"localConfigurationBackup","payload":payload});
        assert!(validate(&request(json!({}))).is_ok());
        for payload in [
            json!(null),
            json!({"accountId":"other"}),
            json!({"restore":true}),
            json!({"revision":7}),
        ] {
            assert!(validate(&request(payload)).is_err());
        }
    }

    #[test]
    fn terminal_claims_stdio_accepts_only_named_scope() {
        let envelope = |payload| json!({"id":1,"method":"terminalClaims","payload":payload});
        assert!(validate(&envelope(json!({"workspace":"workspace-1"}))).is_ok());
        assert!(validate(&envelope(
            json!({"workspace":"workspace-1","tabId":"tab","sessionId":"id"})
        ))
        .is_ok());
        assert!(validate(&envelope(
            json!({"workspace":"workspace-1","tabId":"tab","sessionId":"bad\n"})
        ))
        .is_err());
        assert!(validate(&envelope(
            json!({"workspace":"workspace-1","tabId":"tab","sessionId":"id","terminate":true})
        ))
        .is_err());
        for payload in [
            json!({}),
            json!({"workspace":"*"}),
            json!({"workspace":"one","terminate":true}),
            json!({"workspace":"one","sessionId":"other"}),
            json!({"workspace":"a".repeat(129)}),
        ] {
            assert!(validate(&envelope(payload)).is_err());
        }
    }

    #[test]
    fn native_usage_profiles_accepts_only_exact_period() {
        let envelope = |payload| json!({"id": 1, "method": "usageProfiles", "payload": payload});
        assert!(validate(&envelope(json!({"days": 30}))).is_ok());
        assert!(validate(&envelope(json!({"days": 30, "includeModels": true}))).is_ok());
        assert!(validate(&envelope(json!({"days": 30, "includeModels": false}))).is_err());
        assert!(validate(&envelope(json!({"days": 30, "includeModels": "true"}))).is_err());
        assert!(validate(&envelope(
            json!({"days": 7, "includeModels": true, "model": "private"})
        ))
        .is_err());
        assert!(validate(&envelope(json!({"days": 31}))).is_err());
        assert!(validate(&envelope(json!({"days": 7, "accountId": "private"}))).is_err());
        assert!(validate(&envelope(json!({}))).is_err());
    }

    #[test]
    fn bot_requests_accept_only_their_own_fields() {
        let session = uuid::Uuid::new_v4().to_string();
        let request = |method: &str, payload| json!({"id":1,"method":method,"payload":payload});
        for (method, payload) in [
            ("bots", json!({})),
            ("saveBots", json!({"expectedRevision":1,"bots":[]})),
            (
                "createBotSession",
                json!({"managementSessionId":session,"botId":session,"provider":"codex","title":"A"}),
            ),
            (
                "switchAgent",
                json!({"managementSessionId":session,"expectedRevision":1,"provider":"codex"}),
            ),
            (
                "forkBotSession",
                json!({"sourceSessionId":session,"managementSessionId":session,"title":"A"}),
            ),
            (
                "rewindSession",
                json!({"managementSessionId":session,"generation":session,"expectedRevision":1,"cursor":1}),
            ),
            (
                "setConfigOption",
                json!({"managementSessionId":session,"generation":session,"configId":"model","value":"A"}),
            ),
            (
                "saveBotSchedule",
                json!({"id":session,"botId":session,"name":"A","prompt":"B","schedule":{},"enabled":true}),
            ),
            ("deleteBotSchedule", json!({"id":session})),
            ("runBotSchedule", json!({"id":session})),
            ("agentActivity", json!({})),
            (
                "markAgentActivityRead",
                json!({"items":[{"tabId":"a","finishedAt":1}]}),
            ),
            ("markAgentActivityUnread", json!({"items":[]})),
            ("clearAgentActivity", json!({"items":[]})),
            ("roomAgents", json!({})),
            ("followRoomAgent", json!({"workspaceId":"w","tabId":"t"})),
            ("unfollowRoomAgent", json!({"assignmentId":session})),
            ("botWork", json!({"botId":session})),
            ("setBotWorkPaused", json!({"botId":session,"paused":true})),
            (
                "acceptAssignment",
                json!({"assignmentId":session,"evidence":"A"}),
            ),
            ("stopAssignment", json!({"assignmentId":session})),
            ("askLeadToCheck", json!({"assignmentId":session})),
        ] {
            assert!(
                validate(&request(method, payload.clone())).is_ok(),
                "{method}"
            );
            let mut extra = payload;
            extra["path"] = json!("C:/");
            assert!(validate(&request(method, extra)).is_err(), "{method}");
        }
        assert!(validate(&request(
            "switchAgent",
            json!({"managementSessionId":"other"})
        ))
        .is_err());
    }

    /// The tests of the GPUI app compare what it builds with the same file.
    #[test]
    fn whole_requests_of_the_gpui_app_pass() {
        let requests: serde_json::Map<String, Value> = serde_json::from_str(include_str!(
            "../../../desktop_gpui/tests/fixtures/management_requests.json"
        ))
        .unwrap();
        for method in [
            "saveBotSchedule",
            "prompt",
            "saveLeadTodo",
            "deleteLeadTodo",
        ] {
            assert!(requests.contains_key(method), "{method}");
        }
        for (method, payloads) in &requests {
            for payload in payloads.as_array().unwrap() {
                let mut request = json!({"id":1,"method":method,"payload":payload});
                assert!(validate(&request).is_ok(), "{method} {payload}");
                request["payload"]["unexpected"] = json!(true);
                assert!(validate(&request).is_err(), "{method}");
            }
        }
    }

    #[test]
    fn management_native_relay_only_accepts_named_exact_scope() {
        let session = uuid::Uuid::new_v4().to_string();
        let generation = uuid::Uuid::new_v4().to_string();
        let request = json!({"id":1,"method":"prompt","payload":{"managementSessionId":session,"generation":generation,"text":"hello"}});
        assert!(validate(&request).is_ok());
        let mut wrong = request.clone();
        wrong["method"] = json!("terminal.write");
        assert!(validate(&wrong).is_err());
        let mut wrong = request.clone();
        wrong["payload"]["managementSessionId"] = Value::Null;
        assert!(validate(&wrong).is_err());
        let mut wrong = request.clone();
        wrong["payload"]["command"] = json!("other");
        assert!(validate(&wrong).is_err());
        assert!(validate(&json!({"id":2,"method":"startSession","payload":{"managementSessionId":session,"provider":"claude"}})).is_err());
        assert!(validate(&json!({"id":2,"method":"start","payload":{}})).is_err());
    }
}
