//! Local desktop-only management relay. A narrow, bounded stdio protocol
//! keeps Host credentials and the authenticated socket inside the CLI.
//! This never starts a Host, accepts arbitrary RPCs or retries mutations.
use crate::{
    cli::RuntimeDirArgs,
    mcp::{read_mcp_line, McpLine},
    runtime_host_client::RuntimeHostRpcClient,
};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use tokio::io::{AsyncWriteExt, BufReader};

const MAX_RESPONSE: usize = 2 * 1024 * 1024;
fn canonical_uuid(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok_and(|u| u.to_string() == s))
}

fn validate(value: &Value) -> Result<(u64, &str, &Value)> {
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
    let fields = payload
        .as_object()
        .ok_or_else(|| anyhow!("Invalid management payload"))?;
    let (allowed, session, live): (&[&str], bool, bool) = match method {
        "sessions" => (&["includeArchived"], false, false),
        "usageProfiles" => (&["days", "includeModels"], false, false),
        "executionPlans" => (&["workspace", "includeStages", "includeReview"], false, false),
        "terminalClaims" => (&["workspace", "tabId", "sessionId"], false, false),
        "localConfigurationBackup" => (&[], false, false),
        "preferences" | "providers" => (&[], false, false),
        "probeProvider" => (&["provider", "expectedRevision"], false, false),
        "attention" => (&[], false, false),
        "setPreferences" => (&["expectedRevision", "preferences"], false, false),
        "createSession" => (
            &["managementSessionId", "provider", "title", "mcpEnabled"],
            true,
            false,
        ),
        "updateSession" => (
            &[
                "managementSessionId",
                "expectedRevision",
                "title",
                "pinned",
                "archived",
            ],
            true,
            false,
        ),
        "sessionStatus" | "startSession" | "flushHistory" => {
            (&["managementSessionId"], true, false)
        }
        "bots" => (&[], false, false),
        "saveBots" => (&["expectedRevision", "bots"], false, false),
        "createBotSession" => (
            &["botId", "managementSessionId", "provider", "title"],
            true,
            false,
        ),
        "switchAgent" => (
            &["managementSessionId", "expectedRevision", "provider"],
            true,
            false,
        ),
        "rewindSession" => (
            &["managementSessionId", "expectedRevision", "generation", "cursor"],
            true,
            true,
        ),
        "forkBotSession" => (
            &["sourceSessionId", "managementSessionId", "title", "generation", "cursor"],
            true,
            false,
        ),
        "toolDetail" => (
            &["managementSessionId", "generation", "toolCallId"],
            true,
            true,
        ),
        "uploadAttachment" => (
            &["managementSessionId", "uploadId", "name", "offset", "data"],
            true,
            false,
        ),
        "saveBotSchedule" => (
            &["id", "botId", "name", "prompt", "schedule", "enabled"],
            false,
            false,
        ),
        "deleteBotSchedule" | "runBotSchedule" => (&["id"], false, false),
        "rooms" => (&[], false, false),
        "roomRelations" => (&["messageId"], false, false),
        "roomMessages" => (
            &["projectId", "workspaceId", "beforeSequence", "limit"],
            false,
            false,
        ),
        "postRoomMessage" => (
            &["messageId", "projectId", "workspaceId", "text", "replyTo", "target", "note"],
            false,
            false,
        ),
        "answerRoomQuestion" => (&["messageId", "questionId", "choices"], false, false),
        "startRoomWorker" => (
            &["messageId", "projectId", "workspaceId", "profileId", "text"],
            false,
            false,
        ),
        "cancelRoomMessage" | "retryRoomMessage" | "sendRoomMessageNow" => {
            (&["messageId"], false, false)
        }
        "markRoomRead" => (&["projectId", "sequence"], false, false),
        "setRoomLiveReplies" => (&["live"], false, false),
        "setRoomLead" => (&["projectId", "botId"], false, false),
        "saveRoomLead" => (
            &["name", "instructions", "provider", "asksFirst", "model"],
            false,
            false,
        ),
        "roomLeadOptions" => (&["provider", "load"], false, false),
        "setRoomLeadOption" => (&["configId", "value"], false, false),
        "agentActivity" => (&[], false, false),
        "markAgentActivityRead" | "markAgentActivityUnread" | "clearAgentActivity" => {
            (&["items"], false, false)
        }
        "botWork" => (&["botId"], false, false),
        "setBotWorkPaused" => (&["botId", "paused"], false, false),
        "acceptAssignment" => (&["assignmentId", "evidence"], false, false),
        "stopAssignment" => (&["assignmentId"], false, false),
        "setSessionInstructions" => (
            &["managementSessionId", "botId", "name", "purpose"],
            true,
            false,
        ),
        "actionReceipts" => (
            &["managementSessionId", "beforeActionId", "actionId", "limit"],
            true,
            false,
        ),
        "sessionHistory" => (
            &[
                "managementSessionId",
                "beforeSequence",
                "afterSequence",
                "limit",
            ],
            true,
            false,
        ),
        "events" => (
            &["managementSessionId", "generation", "afterCursor", "limit"],
            true,
            true,
        ),
        "prompt" => (
            &["managementSessionId", "generation", "text", "attachments"],
            true,
            true,
        ),
        "setConfigOption" => (
            &["managementSessionId", "generation", "configId", "value"],
            true,
            true,
        ),
        "cancel" => (&["managementSessionId", "generation", "turnId"], true, true),
        "permission" => (
            &[
                "managementSessionId",
                "generation",
                "turnId",
                "permissionKey",
                "optionId",
            ],
            true,
            true,
        ),
        "stop" => (&["managementSessionId", "generation"], true, true),
        "actionDecision" => (
            &[
                "managementSessionId",
                "generation",
                "turnId",
                "actionId",
                "approved",
            ],
            true,
            true,
        ),
        _ => return Err(anyhow!("Unsupported management method")),
    };
    if method == "executionPlans" && !crate::terminal_host::valid_native_execution_workspace(payload) {
        return Err(anyhow!("Invalid execution plans workspace"));
    }
    if method == "terminalClaims"
        && crate::terminal_host::native_terminal_claim_query(payload).is_none()
    {
        return Err(anyhow!("Invalid terminal claims workspace"));
    }
    if method == "usageProfiles"
        && (!payload["days"].as_u64().is_some_and(|days| matches!(days, 7 | 30 | 90))
            || (fields.contains_key("includeModels") && payload["includeModels"].as_bool() != Some(true)))
    {
        return Err(anyhow!("Invalid usage period"));
    }
    if fields.keys().any(|key| !allowed.contains(&key.as_str()))
        || (session && !canonical_uuid(&payload["managementSessionId"]))
        || (live && !canonical_uuid(&payload["generation"]))
    {
        return Err(anyhow!("Invalid named management scope"));
    }
    Ok((id, method, payload))
}

async fn send(out: &mut tokio::io::Stdout, value: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(value)?;
    if bytes.len() > MAX_RESPONSE {
        return Err(anyhow!("Management response exceeded limit"));
    }
    bytes.push(b'\n');
    out.write_all(&bytes).await?;
    out.flush().await?;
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
    let mut client = RuntimeHostRpcClient::connect_native_ui_app(&dir)
        .await?
        .ok_or_else(|| anyhow!("Host is not running"))?;
    let mut input = BufReader::new(tokio::io::stdin());
    let mut output = tokio::io::stdout();
    let mut previous = 0u64;
    while let Some(line) = read_mcp_line(&mut input).await? {
        let McpLine::Data(line) = line else {
            return Err(anyhow!("Invalid management frame"));
        };
        let request: Value = serde_json::from_str(&line)?;
        let (id, method, payload) = validate(&request)?;
        if id <= previous {
            return Err(anyhow!("Replayed management envelope"));
        }
        previous = id;
        let (request_type, deadline) = match method {
            "usageProfiles" => ("agentUsage.nativeProfiles".to_owned(), 90_000),
            "executionPlans" => ("orchestration.nativeExecutionPlans".to_owned(), 15_000),
            "terminalClaims" => ("resources.nativeTerminalClaims".to_owned(), 3_000),
            "localConfigurationBackup" => ("desktopSettings.nativeLocalBackup".to_owned(), 3_000),
            "agentActivity" => ("agentActivity.list".to_owned(), 5_000),
            "markAgentActivityRead" => ("agentActivity.markRead".to_owned(), 5_000),
            "markAgentActivityUnread" => ("agentActivity.markUnread".to_owned(), 5_000),
            "clearAgentActivity" => ("agentActivity.clear".to_owned(), 5_000),
            "actionDecision" => (format!("managementAgent.{method}"), 180_000),
            "startRoomWorker" => (format!("managementAgent.{method}"), 60_000),
            _ => (format!("managementAgent.{method}"), 15_000),
        };
        match client.request_value_with_deadline(&request_type, payload, deadline).await
        {
            Ok(result) => send(&mut output, &json!({"id":id,"result":result})).await?,
            Err(_) => {
                // After any error the caller must refresh. In particular a
                // timeout must not reuse the same socket or retry a mutation.
                send(
                    &mut output,
                    &json!({"id":id,"error":"Management request rejected or outcome unknown"}),
                )
                .await?;
                return Ok(());
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_execution_plans_allowlist_rejects_wildcard_and_mutation_fields() {
        let envelope = |payload| json!({"id":1,"method":"executionPlans","payload":payload});
        assert!(validate(&envelope(json!({"workspace":"workspace-1"}))).is_ok());
        assert!(validate(&envelope(json!({"workspace":"workspace-1","includeStages":true}))).is_ok());
        assert!(validate(&envelope(json!({"workspace":"workspace-1","includeReview":true}))).is_ok());
        for payload in [json!({}),json!({"workspace":"*"}),json!({"workspace":"one","approve":true}),json!({"workspace":"one","includeStages":false}),json!({"workspace":"one","includeReview":false}),json!({"workspace":"one","includeReview":true,"includeStages":true}),json!({"workspace":"one","includeReview":true,"revision":"not-authority"}),json!({"workspace":"a".repeat(129)})] {
            assert!(validate(&envelope(payload)).is_err());
        }
        assert!(validate(&json!({"id":1,"method":"runPolicyApprove","payload":{"workspace":"one"}})).is_err());
    }

    #[test]
    fn local_configuration_backup_stdio_accepts_no_arguments() {
        let request = |payload| json!({"id":1,"method":"localConfigurationBackup","payload":payload});
        assert!(validate(&request(json!({}))).is_ok());
        for payload in [json!(null), json!({"accountId":"other"}), json!({"restore":true}), json!({"revision":7})] {
            assert!(validate(&request(payload)).is_err());
        }
    }

    #[test]
    fn terminal_claims_stdio_accepts_only_named_scope() {
        let envelope = |payload| json!({"id":1,"method":"terminalClaims","payload":payload});
        assert!(validate(&envelope(json!({"workspace":"workspace-1"}))).is_ok());
        assert!(validate(&envelope(json!({"workspace":"workspace-1","tabId":"tab","sessionId":"id"}))).is_ok());
        assert!(validate(&envelope(json!({"workspace":"workspace-1","tabId":"tab","sessionId":"bad\n"}))).is_err());
        assert!(validate(&envelope(json!({"workspace":"workspace-1","tabId":"tab","sessionId":"id","terminate":true}))).is_err());
        for payload in [
            json!({}), json!({"workspace":"*"}), json!({"workspace":"one","terminate":true}),
            json!({"workspace":"one","sessionId":"other"}), json!({"workspace":"a".repeat(129)}),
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
        assert!(validate(&envelope(json!({"days": 7, "includeModels": true, "model": "private"}))).is_err());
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
            ("markAgentActivityRead", json!({"items":[{"tabId":"a","finishedAt":1}]})),
            ("markAgentActivityUnread", json!({"items":[]})),
            ("clearAgentActivity", json!({"items":[]})),
            ("botWork", json!({"botId":session})),
            ("setBotWorkPaused", json!({"botId":session,"paused":true})),
            ("acceptAssignment", json!({"assignmentId":session,"evidence":"A"})),
            ("stopAssignment", json!({"assignmentId":session})),
        ] {
            assert!(validate(&request(method, payload.clone())).is_ok(), "{method}");
            let mut extra = payload;
            extra["path"] = json!("C:/");
            assert!(validate(&request(method, extra)).is_err(), "{method}");
        }
        assert!(validate(&request("switchAgent", json!({"managementSessionId":"other"}))).is_err());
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
