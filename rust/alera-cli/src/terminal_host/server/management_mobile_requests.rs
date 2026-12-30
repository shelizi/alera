//! Explicit mobile Management Agent surface. The desktop's machine-local
//! policy grants access only to already authenticated mobile identities.
//! Never forwards desktop adapter paths, arbitrary RPCs or unscoped runs.
use super::{ClientKind, ServerActor};
use crate::management_native::resolve_launch;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::{
    management_acp::ManagementProvider,
    runtime::{
        ManagementMobileAccess, ManagementPreferences, ManagementPreferencesSnapshot,
        MobileDevicePermission,
    },
};
use serde_json::{json, Value};

const PREFIX: &str = "mobile.management.";
fn denied() -> HostError {
    HostError::unauthorized("Mobile Management Agent access is not authorized.")
}

pub(crate) fn mobile_fields(method: &str) -> Option<(&'static [&'static str], bool, bool)> {
    // (exact accepted fields, named session required, live generation required)
    Some(match method {
        "access" => (&[], false, false),
        "attention" | "bots" => (&[], false, false),
        "saveBots" => (&["expectedRevision", "bots"], false, false),
        "createBotSession" => (
            &["botId", "managementSessionId", "provider", "title"],
            true,
            false,
        ),
        "saveBotSchedule" => (
            &[
                "id",
                "botId",
                "name",
                "prompt",
                "schedule",
                "enabled",
                "deliverToGroupChat",
                "countdownSeconds",
            ],
            false,
            false,
        ),
        "deleteBotSchedule" | "runBotSchedule" => (&["id"], false, false),
        "leadTodos" => (&["botId"], false, false),
        "saveLeadTodo" => (
            &[
                "botId",
                "id",
                "content",
                "status",
                "order",
                "assignmentId",
                "waitForAssignmentId",
            ],
            false,
            false,
        ),
        "deleteLeadTodo" => (&["botId", "id"], false, false),
        "rooms" => (&["have"], false, false),
        "roomNotices" => (&["after", "only"], false, false),
        "roomBoard" => (&["projectId"], false, false),
        "acceptAssignment" => (&["assignmentId", "evidence"], false, false),
        "stopAssignment" | "askLeadToCheck" => (&["assignmentId"], false, false),
        "stopRoomAnswer" => (&["botId"], false, false),
        "searchRoomMessages" => (
            &[
                "text",
                "author",
                "projectId",
                "from",
                "until",
                "beforeSequence",
                "fuzzy",
                "searchSnapshot",
                "searchOffset",
                "limit",
            ],
            false,
            false,
        ),
        "setRoomSearchFuzzy" => (&["enabled"], false, false),
        "pinRoomMessage" => (&["messageId", "pinned"], false, false),
        "roomChangeDiff" => (&["messageId", "path"], false, false),
        "roomReview" => (
            &[
                "workspaceId",
                "workspaceInstanceId",
                "assignmentId",
                "messageId",
            ],
            false,
            false,
        ),
        "roomCommands" => (&["botId"], false, false),
        "roomRelations" => (&["messageId"], false, false),
        "roomMessages" => (
            &[
                "projectId",
                "workspaceId",
                "beforeSequence",
                "limit",
                "have",
            ],
            false,
            false,
        ),
        "postRoomMessage" => (
            &[
                "messageId",
                "projectId",
                "workspaceId",
                "text",
                "replyTo",
                "target",
                "alsoTo",
                "note",
                "attachments",
                "undo",
            ],
            false,
            false,
        ),
        "dismissRoomQuestion" => (&["messageId", "questionId", "text"], false, false),
        "answerRoomQuestion" => (&["messageId", "questionId", "choices", "own"], false, false),
        "resolveBotCreationQuestion" => (&["messageId", "questionId", "approved"], false, false),
        "startRoomWorker" => (
            &[
                "messageId",
                "projectId",
                "workspaceId",
                "profileId",
                "text",
                "attachments",
                "model",
                "effort",
            ],
            false,
            false,
        ),
        "roomAgents" => (&[], false, false),
        "followRoomAgent" => (&["workspaceId", "tabId"], false, false),
        "unfollowRoomAgent" => (&["assignmentId"], false, false),
        "cancelRoomMessage" | "retryRoomMessage" | "sendRoomMessageNow" | "recallRoomMessage" => {
            (&["messageId"], false, false)
        }
        "markRoomRead" => (&["projectId", "sequence"], false, false),
        "setRoomLiveReplies" => (&["live"], false, false),
        "setRoomUndo" => (&["enabled"], false, false),
        "setBotWakesADay" | "setBotWorkerLimit" => (&["limit"], false, false),
        "setBotDispatchOrder" => (&["order", "leadOrder"], false, false),
        "setBotReportFormat" => (&["format"], false, false),
        "setRoomReminder" => (&["minutes"], false, false),
        "setRoomKeepWarm" => (
            &["enabled", "idleHours", "silentMinutes", "agents"],
            false,
            false,
        ),
        "setRoomLead" => (&["projectId", "botId"], false, false),
        "ensureRoomLead" => (&["name", "instructions", "recheck"], false, false),
        "saveRoomLead" => (
            &["name", "instructions", "provider", "asksFirst", "model"],
            false,
            false,
        ),
        "roomAgentModels" => (&["profileId"], false, false),
        "roomLeadOptions" => (&["provider", "load"], false, false),
        "setRoomLeadOption" => (&["configId", "value"], false, false),
        "sessions" => (&["includeArchived"], false, false),
        "sessionStatus" | "startSession" | "flushHistory" => {
            (&["managementSessionId"], true, false)
        }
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
        "switchAgent" => (
            &["managementSessionId", "expectedRevision", "provider"],
            true,
            false,
        ),
        "rewindSession" => (
            &[
                "managementSessionId",
                "expectedRevision",
                "generation",
                "cursor",
            ],
            true,
            true,
        ),
        "forkBotSession" => (
            &[
                "sourceSessionId",
                "managementSessionId",
                "title",
                "generation",
                "cursor",
            ],
            true,
            false,
        ),
        "toolDetail" => (
            &["managementSessionId", "generation", "toolCallId"],
            true,
            true,
        ),
        "attachmentContent" => (
            &["messageId", "managementSessionId", "ref", "offset"],
            false,
            false,
        ),
        "uploadAttachment" => (
            &["managementSessionId", "uploadId", "name", "offset", "data"],
            true,
            false,
        ),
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
        "events" => (
            &["managementSessionId", "generation", "afterCursor", "limit"],
            true,
            true,
        ),
        "prompt" => (
            &[
                "managementSessionId",
                "generation",
                "text",
                "attachments",
                "meanwhile",
                "projectId",
            ],
            true,
            true,
        ),
        "setConfigOption" => (
            &["managementSessionId", "generation", "configId", "value"],
            true,
            true,
        ),
        "cancel" => (&["managementSessionId", "generation", "turnId"], true, true),
        "stop" => (&["managementSessionId", "generation"], true, true),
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
        _ => return None,
    })
}
fn canonical(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok_and(|u| u.to_string() == s))
}
fn validate(method: &str, payload: &Value) -> HostResult<()> {
    let (fields, session, live) = mobile_fields(method).ok_or_else(denied)?;
    if payload
        .as_object()
        .is_none_or(|p| p.keys().any(|key| !fields.contains(&key.as_str())))
        || session && !canonical(&payload["managementSessionId"])
        || live && !canonical(&payload["generation"])
    {
        return Err(HostError::format(
            "Invalid named mobile management scope or request field.",
        ));
    }
    Ok(())
}
pub(super) fn permits_session_status(mode: ManagementMobileAccess) -> bool {
    permitted(mode, "sessionStatus")
}

fn permitted(mode: ManagementMobileAccess, method: &str) -> bool {
    use ManagementMobileAccess::*;
    match method {
        "access" => true,
        "sessions" | "sessionStatus" | "sessionHistory" | "actionReceipts" | "attention"
        | "bots" | "leadTodos" | "rooms" | "roomNotices" | "roomMessages" | "roomRelations"
        | "roomBoard" | "roomAgents" | "roomCommands" | "roomChangeDiff" | "roomReview"
        | "searchRoomMessages" | "toolDetail" | "attachmentContent" | "events" => mode != Disabled,
        "permission" | "actionDecision" => mode == Review,
        "createSession"
        | "updateSession"
        | "startSession"
        | "prompt"
        | "cancel"
        | "stopRoomAnswer"
        | "stop"
        | "flushHistory"
        | "setConfigOption"
        | "saveBots"
        | "createBotSession"
        | "saveBotSchedule"
        | "deleteBotSchedule"
        | "runBotSchedule"
        | "saveLeadTodo"
        | "deleteLeadTodo"
        | "switchAgent"
        | "rewindSession"
        | "forkBotSession"
        | "uploadAttachment"
        | "postRoomMessage"
        | "answerRoomQuestion"
        | "resolveBotCreationQuestion"
        | "dismissRoomQuestion"
        | "pinRoomMessage"
        | "acceptAssignment"
        | "stopAssignment"
        | "followRoomAgent"
        | "unfollowRoomAgent"
        | "askLeadToCheck"
        | "startRoomWorker"
        | "roomAgentModels"
        | "sendRoomMessageNow"
        | "cancelRoomMessage"
        | "retryRoomMessage"
        | "markRoomRead"
        | "setRoomLiveReplies"
        | "setRoomUndo"
        | "setRoomSearchFuzzy"
        | "setBotWakesADay"
        | "setBotWorkerLimit"
        | "setBotDispatchOrder"
        | "setBotReportFormat"
        | "setRoomReminder"
        | "setRoomKeepWarm"
        | "recallRoomMessage"
        | "setRoomLead"
        | "ensureRoomLead"
        | "saveRoomLead"
        | "roomLeadOptions"
        | "setRoomLeadOption" => matches!(mode, Control | Review),
        _ => false,
    }
}
fn project_status(view: &mut Value, review: bool) {
    if let Some(live) = view.get_mut("live").and_then(Value::as_object_mut) {
        // The native ID is an internal provider identifier; mobile only
        // addresses Alera's saved session ID and live generation.
        live.remove("sessionId");
        let pending = live
            .get("actions")
            .and_then(Value::as_array)
            .map_or(0, |rows| {
                rows.iter()
                    .filter(|r| r["status"] == "pendingApproval")
                    .count()
            })
            + live
                .get("permissions")
                .and_then(Value::as_array)
                .map_or(0, |rows| {
                    rows.iter().filter(|r| r["submitted"] != true).count()
                });
        if !live.contains_key("pendingApprovals") {
            live.insert("pendingApprovals".into(), json!(pending));
        }
        if !review {
            live.remove("permissions");
            live.remove("actions");
        }
    }
    if let Some(record) = view.get_mut("record").and_then(Value::as_object_mut) {
        // Preserve whether an original conversation exists without returning
        // the provider's internal identifier to the phone.
        let bound = record.get("nativeSessionId").is_some_and(Value::is_string);
        record.remove("nativeSessionId");
        record.insert("nativeSessionBound".into(), json!(bound));
    }
}
fn project_events(page: &mut Value) {
    if let Some(items) = page["items"].as_array_mut() {
        for row in items {
            // Keep every cursor, including omitted/replay updates, so the
            // shared cache can validate contiguous incremental pages.
            row["event"] = crate::management_agent::history_event(&row["event"])
                .unwrap_or_else(|| json!({"kind":"remoteOmitted"}));
            // Where a file lies on the desktop is of no use to a phone.
            if let Some(items) = row["event"]["attachments"].as_array_mut() {
                for item in items.iter_mut().filter_map(Value::as_object_mut) {
                    item.remove("path");
                }
            }
            if row["event"]["kind"] == "managementActionResult" {
                // Full review payloads are only exposed in live Review-mode
                // status, never the cached remote transcript. Apply this
                // projection identically to durable and incremental events.
                row["event"] = json!({"kind":"managementActionResult",
                    "actionId":row["event"]["actionId"],"status":row["event"]["status"]});
            }
        }
    }
}
/// A phone asks for its access every few seconds; searching PATH that often
/// would be slow on Windows.
const INSTALLED_FOR: std::time::Duration = std::time::Duration::from_secs(60);

impl ServerActor {
    /// Offering an Agent that cannot start only leads to an error.
    pub(super) async fn installed_providers(
        &mut self,
        revision: u64,
        preferences: &ManagementPreferences,
    ) -> Vec<ManagementProvider> {
        if let Some((at, known, found)) = &self.management_agent.installed {
            if *known == revision && at.elapsed() < INSTALLED_FOR {
                return found.clone();
            }
        }
        let paths = preferences.adapter_paths.clone();
        let found = tokio::task::spawn_blocking(move || {
            ManagementProvider::ALL
                .into_iter()
                .filter(|provider| {
                    let configured = paths.get(provider).map(std::path::PathBuf::from);
                    resolve_launch(*provider, configured, None).is_some()
                })
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        self.management_agent.installed =
            Some((tokio::time::Instant::now(), revision, found.clone()));
        found
    }

    async fn require_management_mobile(&self, client_id: u64) -> HostResult<()> {
        self.require_auth(client_id)?;
        let client = self
            .clients
            .get(&client_id)
            .filter(|c| c.kind == ClientKind::Mobile)
            .ok_or_else(denied)?;
        let id = client
            .mobile_device_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(denied)?;
        if let Some(relay) = client.relay_client_id.as_deref() {
            // Relay expiry/revocation is enforced by the existing encrypted
            // transport before handle_line. Never trust cloudDeviceId alone.
            if relay != id {
                return Err(denied());
            }
        } else {
            self.runtime_store
                .find_mobile_device(id)
                .await
                .map_err(|_| HostError::state("Paired device unavailable."))?
                .filter(|d| {
                    d.revoked_at.is_none() && d.permission == MobileDevicePermission::FullControl
                })
                .ok_or_else(denied)?;
        }
        Ok(())
    }
    /// The name of the request and what the desktop allows a phone.
    pub(super) async fn admit_mobile_management<'a>(
        &self,
        client_id: u64,
        request_type: &'a str,
        payload: &Value,
    ) -> HostResult<(&'a str, ManagementPreferencesSnapshot)> {
        self.require_request_allowed(client_id, request_type)?;
        self.require_management_mobile(client_id).await?;
        let method = request_type.strip_prefix(PREFIX).ok_or_else(denied)?;
        validate(method, payload)?;
        let stored = self
            .runtime_store
            .management_preferences()
            .await
            .map_err(|_| HostError::state("Management preferences unavailable."))?;
        if !permitted(stored.preferences.mobile_access, method) {
            return Err(denied());
        }
        Ok((method, stored))
    }

    pub(super) async fn handle_mobile_management_request(
        &mut self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        let (method, stored) = self
            .admit_mobile_management(client_id, request_type, payload)
            .await?;
        let mode = stored.preferences.mobile_access;
        let review = mode == ManagementMobileAccess::Review;
        let control = matches!(
            mode,
            ManagementMobileAccess::Control | ManagementMobileAccess::Review
        );
        if method == "access" {
            let enabled = mode != ManagementMobileAccess::Disabled;
            let providers = if enabled {
                self.installed_providers(stored.revision, &stored.preferences)
                    .await
            } else {
                Vec::new()
            };
            return Ok(
                json!({"enabled":enabled,"mode":mode,"canControl":control,"canReview":review,
                "defaultProvider":if enabled{json!(stored.preferences.default_provider)}else{Value::Null},
                "mcpEnabled":enabled&&stored.preferences.mcp_enabled,
                "providers":providers}),
            );
        }
        if method == "roomNotices" {
            return self.room_notices_for(client_id, payload).await;
        }
        if method == "createSession"
            && payload["mcpEnabled"] == true
            && !stored.preferences.mcp_enabled
        {
            return Err(HostError::unauthorized(
                "Mobile cannot enable MCP beyond the Host's configured default.",
            ));
        }
        if matches!(method, "prompt" | "postRoomMessage" | "startRoomWorker")
            && payload["attachments"]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item.get("path").is_some()))
        {
            return Err(denied());
        }
        // Only the computer sends work to another one.
        if method == "retryRoomMessage" {
            let id = payload["messageId"].as_str().unwrap_or_default();
            if self.is_remote_work(id).await? {
                return Err(HostError::state("Send this again on the computer."));
            }
        }
        if method == "actionDecision" {
            // Exact named generation and one-time turn/action receipt are
            // verified by the same desktop owner. No replacement payload.
            return self
                .dispatch_management_action_decision(client_id, payload)
                .await;
        }
        // What it has is compared with what a phone may see.
        let (payload, have) = super::room_updates::take_have(method, payload);
        let payload = &payload;
        let mut result = self
            .dispatch_management_agent(&format!("managementAgent.{method}"), payload)
            .await?;
        match method {
            "sessions" => {
                if let Some(items) = result["items"].as_array_mut() {
                    for row in items {
                        project_status(row, review);
                    }
                }
            }
            "sessionStatus" | "createSession" | "updateSession" | "createBotSession"
            | "switchAgent" | "rewindSession" | "forkBotSession" => {
                project_status(&mut result, review)
            }
            // All work of the Bot, which only the desktop shows.
            "acceptAssignment" | "stopAssignment" => result = json!({}),
            "rooms" => {
                // Its own chat shows it to a phone that may answer.
                if let Some(lead) = result["room"]["lead"].as_object_mut() {
                    lead.remove("approval");
                }
                for list in ["pins", "questions"] {
                    let shown = result["room"][list].as_array_mut();
                    for message in shown.into_iter().flatten() {
                        super::room_attachments::hide_message_paths(message);
                    }
                }
                // What is asked for can name a command or a file.
                let waiting = result["room"]["waiting"].as_array_mut();
                for row in waiting.into_iter().flatten() {
                    row["title"] = Value::Null;
                }
                // Accounts are synchronized at the computer.
                if let Some(room) = result["room"].as_object_mut() {
                    room.remove("settingsNews");
                    room.remove("peers");
                }
                if let Some(features) = result["room"]["features"].as_array_mut() {
                    features.retain(|name| {
                        let name = name.as_str().unwrap_or_default();
                        !super::room_requests::DESKTOP_FEATURES.contains(&name)
                    });
                }
            }
            "roomMessages" | "roomRelations" | "searchRoomMessages" | "postRoomMessage"
            | "startRoomWorker" | "sendRoomMessageNow" | "cancelRoomMessage"
            | "retryRoomMessage" | "recallRoomMessage" | "answerRoomQuestion" => {
                super::room_attachments::hide_paths(&mut result)
            }
            "events" | "sessionHistory" => project_events(&mut result),
            "startSession" | "stop" | "flushHistory" => {
                if let Some(obj) = result.as_object_mut() {
                    obj.remove("sessionId");
                    if !review {
                        obj.remove("permissions");
                        obj.remove("actions");
                    }
                }
            }
            _ => {}
        }
        Ok(self.rooms.updates.since(have, result))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_host::server::ClientState;
    use crate::terminal_host::{
        client::ClientHandle,
        server::actor_test_harness::{local_client, mobile_client, test_actor},
    };
    use alera_core::runtime::MobileDevice;
    use std::collections::HashMap;
    fn uuid() -> String {
        uuid::Uuid::new_v4().to_string()
    }
    #[test]
    fn management_mobile_cached_action_events_exclude_full_review_payload() {
        let event = json!({"kind":"managementActionResult","actionId":"action","status":"delivered",
            "receipt":{"action":{"kind":"agentMessage","text":"private reviewed instruction","target":{"conversationId":"internal"}}}});
        let mut live = json!({"items":[{"cursor":7,"event":event}]});
        let mut stored = json!({"items":[{"sequence":22,"cursor":7,"event":event}]});
        project_events(&mut live);
        project_events(&mut stored);
        assert_eq!(live["items"][0]["event"], stored["items"][0]["event"]);
        assert_eq!(
            live["items"][0]["event"],
            json!({"kind":"managementActionResult","actionId":"action","status":"delivered"})
        );
        assert_eq!(stored["items"][0]["sequence"], 22);
        assert!(!stored.to_string().contains("private reviewed instruction"));
    }
    #[tokio::test]
    async fn management_mobile_desktop_share_one_exact_action_decision() {
        let dir = tempfile::tempdir().unwrap();
        let (app, _) = ClientHandle::test_channels();
        let (cli, _) = ClientHandle::test_channels();
        let (phone, _) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, ClientState::local(app, true)),
                (2, local_client(cli)),
                (3, mobile_client(phone, "phone")),
            ]),
            HashMap::new(),
        )
        .await;
        actor
            .runtime_store
            .upsert_mobile_device(MobileDevice {
                id: "phone".into(),
                display_name: "Phone".into(),
                token_hash: "hash".into(),
                public_key_b64: None,
                permission: MobileDevicePermission::FullControl,
                paired_at: chrono::Utc::now(),
                last_seen_at: None,
                last_ip: None,
                revoked_at: None,
            })
            .await
            .unwrap();
        let id = uuid();
        let other = uuid();
        for session in [&id, &other] {
            actor.handle_management_agent_request(1,"managementAgent.createSession",
                &json!({"managementSessionId":session,"provider":"claude","title":session,"mcpEnabled":true})).await.unwrap();
        }
        let (generation, token) = actor.management_agent.test_named_capability(&id);
        let mut prefs = actor.runtime_store.management_preferences().await.unwrap();
        prefs.preferences.mcp_auto_approve = false;
        actor
            .runtime_store
            .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
            .await
            .unwrap();
        let (other_generation, _) = actor.management_agent.test_named_capability(&other);
        actor
            .runtime_store
            .begin_management_native_open(&id, &generation, None)
            .await
            .unwrap();
        actor
            .runtime_store
            .bind_management_native_session(&id, &generation, "mobile-fixture-native", true)
            .await
            .unwrap();
        actor
            .runtime_store
            .begin_management_native_open(&other, &other_generation, None)
            .await
            .unwrap();
        actor
            .runtime_store
            .bind_management_native_session(
                &other,
                &other_generation,
                "mobile-other-fixture-native",
                true,
            )
            .await
            .unwrap();
        let turn = actor.management_agent.test_begin_action_turn(&generation);
        actor
            .management_agent
            .test_begin_action_turn(&other_generation);
        let proposal = actor
            .handle_management_mcp_request(
                2,
                "managementMcp.call",
                &json!({"generation":generation,"capability":token,"tool":"alera.propose_settings",
                "arguments":{"changes":[{"path":"editor.tabSize","value":2}]}}),
            )
            .await
            .unwrap();
        let decision = json!({"managementSessionId":id,"generation":generation,"turnId":turn,
            "actionId":proposal["actionId"],"approved":true});
        let mut prefs = actor.runtime_store.management_preferences().await.unwrap();
        prefs.preferences.mobile_access = ManagementMobileAccess::Control;
        prefs = actor
            .runtime_store
            .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
            .await
            .unwrap();
        assert!(actor
            .handle_mobile_management_request(3, "mobile.management.actionDecision", &decision)
            .await
            .is_err());
        let view = actor
            .handle_mobile_management_request(
                3,
                "mobile.management.sessionStatus",
                &json!({"managementSessionId":id}),
            )
            .await
            .unwrap();
        assert_eq!(view["live"]["pendingApprovals"], 1);
        assert!(view["live"].get("actions").is_none());
        let attention = actor
            .handle_mobile_management_request(3, "mobile.management.attention", &json!({}))
            .await
            .unwrap();
        assert_eq!(attention["pendingCount"], 1);
        assert_eq!(attention["pendingSessions"][0]["managementSessionId"], id);
        assert_eq!(attention["results"], json!([]));
        prefs.preferences.mobile_access = ManagementMobileAccess::Review;
        actor
            .runtime_store
            .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
            .await
            .unwrap();
        let view = actor
            .handle_mobile_management_request(
                3,
                "mobile.management.sessionStatus",
                &json!({"managementSessionId":id}),
            )
            .await
            .unwrap();
        assert_eq!(view["live"]["actions"][0]["actionId"], proposal["actionId"]);
        let list = actor
            .handle_mobile_management_request(3, "mobile.management.sessions", &json!({}))
            .await
            .unwrap();
        assert_eq!(
            list["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["record"]["id"].as_str() == Some(id.as_str()))
                .unwrap()["live"]["pendingApprovals"],
            1
        );
        let mut wrong = decision.clone();
        wrong["managementSessionId"] = json!(other);
        assert!(actor
            .handle_mobile_management_request(3, "mobile.management.actionDecision", &wrong)
            .await
            .is_err());
        wrong = decision.clone();
        wrong["generation"] = json!(other_generation);
        assert!(actor
            .handle_mobile_management_request(3, "mobile.management.actionDecision", &wrong)
            .await
            .is_err());
        wrong = decision.clone();
        wrong["turnId"] = json!(uuid());
        assert!(actor
            .handle_mobile_management_request(3, "mobile.management.actionDecision", &wrong)
            .await
            .is_err());
        wrong = decision.clone();
        wrong["action"] = json!({"kind":"settings","changes":[]});
        assert!(actor
            .handle_mobile_management_request(3, "mobile.management.actionDecision", &wrong)
            .await
            .is_err());
        let receipt = actor
            .handle_mobile_management_request(3, "mobile.management.actionDecision", &decision)
            .await
            .unwrap();
        assert_eq!(receipt["status"], "applied");
        assert_eq!(receipt["durableReceiptStored"], true);
        let durable = actor
            .runtime_store
            .recent_management_action_receipts(&id, None)
            .await
            .unwrap();
        assert_eq!(durable[0]["status"], "applied");
        assert_eq!(durable[0]["actionId"], proposal["actionId"]);
        let attention = actor
            .handle_mobile_management_request(3, "mobile.management.attention", &json!({}))
            .await
            .unwrap();
        assert_eq!(attention["pendingCount"], 0);
        assert_eq!(attention["results"][0]["actionId"], proposal["actionId"]);
        assert_eq!(attention["results"][0]["status"], "applied");
        assert!(attention["results"][0].get("action").is_none());
        let archive = actor
            .handle_mobile_management_request(
                3,
                "mobile.management.actionReceipts",
                &json!({"managementSessionId":id,"actionId":proposal["actionId"]}),
            )
            .await
            .unwrap();
        assert_eq!(archive["items"][0]["status"], "applied");
        assert!(archive["items"][0].get("action").is_none());
        let cross = actor
            .handle_mobile_management_request(
                3,
                "mobile.management.actionReceipts",
                &json!({"managementSessionId":other,"actionId":proposal["actionId"]}),
            )
            .await
            .unwrap();
        assert_eq!(cross["items"], json!([]));
        assert_eq!(
            actor
                .runtime_store
                .desktop_shared_setting("editor.tabSize")
                .await
                .unwrap(),
            2
        );
        // A second UI's stale click, even with all original identifiers,
        // cannot consume the same action or apply settings again.
        assert!(actor
            .handle_management_action_decision(1, &decision)
            .await
            .is_err());
        assert!(actor
            .handle_mobile_management_request(3, "mobile.management.actionDecision", &decision)
            .await
            .is_err());
        let view = actor
            .handle_management_agent_request(
                1,
                "managementAgent.sessionStatus",
                &json!({"managementSessionId":id}),
            )
            .await
            .unwrap();
        assert_eq!(view["live"]["actions"][0]["status"], "applied");
        actor
            .runtime_store
            .revoke_mobile_device("phone")
            .await
            .unwrap();
        assert!(actor
            .handle_mobile_management_request(
                3,
                "mobile.management.sessionStatus",
                &json!({"managementSessionId":id})
            )
            .await
            .is_err());
    }
    #[test]
    fn management_mobile_exact_routes_and_projection() {
        let s = uuid();
        let g = uuid();
        assert!(validate(
            "prompt",
            &json!({"managementSessionId":s,"generation":g,"text":"hi"})
        )
        .is_ok());
        assert!(validate("prompt", &json!({"generation":g,"text":"hi"})).is_err());
        assert!(validate(
            "startSession",
            &json!({"managementSessionId":s,"executable":"evil"})
        )
        .is_err());
        assert!(validate(
            "actionDecision",
            &json!({"managementSessionId":s,"generation":g,"approved":true,"action":{}})
        )
        .is_err());
        for name in [
            "start",
            "status",
            "setPreferences",
            "providers",
            "preferences",
            "managementMcp.toolsCall",
        ] {
            assert!(!permitted(ManagementMobileAccess::Review, name));
        }
        assert!(!permitted(ManagementMobileAccess::Control, "permission"));
        let mut page = json!({"items":[{"cursor":1,"event":{"kind":"update","update":{"sessionUpdate":"tool_call","title":"Test","rawInput":{"secret":"no"}}}},
            {"cursor":2,"event":{"kind":"update","replay":true,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"old"}}}}]});
        project_events(&mut page);
        assert!(page["items"][0]["event"]["update"]
            .get("rawInput")
            .is_none());
        assert_eq!(page["items"][1]["cursor"], 2);
        assert_eq!(page["items"][1]["event"]["kind"], "remoteOmitted");
        let mut status = json!({"record":{"nativeSessionId":"internal"},"live":{"sessionId":"internal","actions":[{"status":"pendingApproval"}],"permissions":[{"params":{"secret":"hidden"},"submitted":false}]}});
        project_status(&mut status, false);
        assert_eq!(status["live"]["pendingApprovals"], 2);
        assert!(status["live"].get("permissions").is_none());
        assert_eq!(status["record"]["nativeSessionBound"], true);
        assert!(status["record"].get("nativeSessionId").is_none());
    }

    #[tokio::test]
    async fn management_mobile_lists_only_agents_that_can_start() {
        let dir = tempfile::tempdir().unwrap();
        let mut actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
        let program = |provider: ManagementProvider| {
            dir.path().join(format!(
                "{}{}",
                provider.launch_preset().executable,
                std::env::consts::EXE_SUFFIX
            ))
        };
        let mut preferences = ManagementPreferences::default();
        for provider in ManagementProvider::ALL {
            preferences
                .adapter_paths
                .insert(provider, program(provider).display().to_string());
        }
        assert!(actor.installed_providers(1, &preferences).await.is_empty());
        std::fs::write(program(ManagementProvider::Devin), b"").unwrap();
        // Remembered until the preferences change.
        assert!(actor.installed_providers(1, &preferences).await.is_empty());
        assert_eq!(
            actor.installed_providers(2, &preferences).await,
            [ManagementProvider::Devin]
        );
    }

    #[tokio::test]
    async fn management_mobile_opt_in_scope_and_revocation() {
        let dir = tempfile::tempdir().unwrap();
        let (app, _) = ClientHandle::test_channels();
        let (cli, _) = ClientHandle::test_channels();
        let (phone, _) = ClientHandle::test_channels();
        let (other, _) = ClientHandle::test_channels();
        let (relay, _) = ClientHandle::test_channels();
        let (forged, _) = ClientHandle::test_channels();
        let mut relay = mobile_client(relay, "relay");
        relay.relay_client_id = Some("relay".into());
        let mut forged = mobile_client(forged, "other");
        forged.relay_client_id = Some("relay".into());
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, ClientState::local(app, true)),
                (2, local_client(cli)),
                (3, mobile_client(phone, "phone")),
                (4, mobile_client(other, "other")),
                (5, relay),
                (6, forged),
            ]),
            HashMap::new(),
        )
        .await;
        actor
            .runtime_store
            .upsert_mobile_device(MobileDevice {
                id: "phone".into(),
                display_name: "Phone".into(),
                token_hash: "hash".into(),
                public_key_b64: None,
                permission: MobileDevicePermission::FullControl,
                paired_at: chrono::Utc::now(),
                last_seen_at: None,
                last_ip: None,
                revoked_at: None,
            })
            .await
            .unwrap();
        let access = "mobile.management.access";
        let sessions = "mobile.management.sessions";
        let create = "mobile.management.createSession";
        assert_eq!(
            actor
                .handle_mobile_management_request(3, access, &json!({}))
                .await
                .unwrap()["enabled"],
            false
        );
        assert!(actor
            .handle_mobile_management_request(3, sessions, &json!({}))
            .await
            .is_err());
        for client in [1, 2, 4, 6] {
            assert!(actor
                .handle_mobile_management_request(client, access, &json!({}))
                .await
                .is_err());
        }
        let id = uuid();
        let creation = json!({"managementSessionId":id,"provider":"claude","title":"Phone","mcpEnabled":false});
        let mut snapshot = actor.runtime_store.management_preferences().await.unwrap();
        for mode in [
            ManagementMobileAccess::ReadOnly,
            ManagementMobileAccess::Control,
            ManagementMobileAccess::Review,
        ] {
            snapshot.preferences.mobile_access = mode;
            snapshot = actor
                .runtime_store
                .compare_and_set_management_preferences(snapshot.revision, snapshot.preferences)
                .await
                .unwrap();
            assert!(actor
                .handle_mobile_management_request(3, sessions, &json!({}))
                .await
                .is_ok());
            let access = actor
                .handle_mobile_management_request(5, access, &json!({}))
                .await
                .unwrap();
            assert_eq!(
                access["canControl"],
                mode != ManagementMobileAccess::ReadOnly
            );
            assert_eq!(access["canReview"], mode == ManagementMobileAccess::Review);
            assert!(access.get("adapterPaths").is_none());
            assert_eq!(
                actor
                    .handle_mobile_management_request(3, create, &creation)
                    .await
                    .is_ok(),
                mode != ManagementMobileAccess::ReadOnly
            );
        }
        assert_eq!(
            actor
                .handle_mobile_management_request(3, sessions, &json!({}))
                .await
                .unwrap()["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(actor
            .handle_management_agent_request(3, "managementAgent.sessions", &json!({}))
            .await
            .is_err());
        assert!(actor
            .handle_management_mcp_request(3, "managementMcp.inventory", &json!({}))
            .await
            .is_err());
        actor
            .runtime_store
            .revoke_mobile_device("phone")
            .await
            .unwrap();
        assert!(actor
            .handle_mobile_management_request(3, sessions, &json!({}))
            .await
            .is_err());
        assert!(actor
            .handle_mobile_management_request(5, sessions, &json!({}))
            .await
            .is_ok());
        snapshot.preferences.mobile_access = ManagementMobileAccess::Disabled;
        actor
            .runtime_store
            .compare_and_set_management_preferences(snapshot.revision, snapshot.preferences)
            .await
            .unwrap();
        assert!(actor
            .handle_mobile_management_request(5, sessions, &json!({}))
            .await
            .is_err());
    }

    fn drain_session_changed(
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::terminal_host::client::ClientFrame>,
    ) -> Vec<Value> {
        use crate::terminal_host::client::ClientFrame;
        let mut out = Vec::new();
        while let Ok(frame) = rx.try_recv() {
            let inner = match frame {
                ClientFrame::OrderedControl { frame, .. } => *frame,
                other => other,
            };
            let value = match inner {
                ClientFrame::SharedJson(shared) => shared.value().clone(),
                ClientFrame::Json(value) => value,
                _ => continue,
            };
            if value["event"] == "managementSessionChanged" {
                out.push(value);
            }
        }
        out
    }

    #[tokio::test]
    async fn management_session_changed_respects_permissions_and_excludes_content() {
        let dir = tempfile::tempdir().unwrap();
        let (app, mut app_rx) = ClientHandle::test_channels();
        let (cli, mut cli_rx) = ClientHandle::test_channels();
        let (phone, mut phone_rx) = ClientHandle::test_channels();
        let (unpaired, mut unpaired_rx) = ClientHandle::test_channels();
        let (relay, mut relay_rx) = ClientHandle::test_channels();
        let (forged, mut forged_rx) = ClientHandle::test_channels();
        let (unauth, mut unauth_rx) = ClientHandle::test_channels();
        let (notice_only, mut notice_only_rx) = ClientHandle::test_channels();
        let mut relay = mobile_client(relay, "relay");
        relay.relay_client_id = Some("relay".into());
        let mut forged = mobile_client(forged, "other");
        forged.relay_client_id = Some("relay".into());
        let mut unauth = mobile_client(unauth, "phone");
        unauth.authenticated = false;
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, ClientState::local(app, true)),
                (2, local_client(cli)),
                (3, mobile_client(phone, "phone")),
                (4, mobile_client(unpaired, "unpaired")),
                (5, relay),
                (6, forged),
                (7, unauth),
                (8, mobile_client(notice_only, "notice")),
            ]),
            HashMap::new(),
        )
        .await;
        for (id, permission) in [
            ("phone", MobileDevicePermission::FullControl),
            ("notice", MobileDevicePermission::FullControl),
        ] {
            actor
                .runtime_store
                .upsert_mobile_device(MobileDevice {
                    id: id.into(),
                    display_name: id.into(),
                    token_hash: format!("hash-{id}"),
                    public_key_b64: None,
                    permission,
                    paired_at: chrono::Utc::now(),
                    last_seen_at: None,
                    last_ip: None,
                    revoked_at: None,
                })
                .await
                .unwrap();
        }
        let session_id = uuid();
        actor
            .runtime_store
            .create_management_session(
                &session_id,
                alera_core::management_acp::ManagementProvider::Claude,
                "Secret title",
                false,
            )
            .await
            .unwrap();
        let (generation, _) = actor.management_agent.test_named_capability(&session_id);

        // Mobile access disabled: only authenticated local desktop app receives it.
        actor.notice_management_session(&session_id).await;
        let expected = json!({
            "event": "managementSessionChanged",
            "payload": {"managementSessionId": session_id},
        });
        assert_eq!(drain_session_changed(&mut app_rx), vec![expected.clone()]);
        assert!(drain_session_changed(&mut cli_rx).is_empty());
        assert!(drain_session_changed(&mut phone_rx).is_empty());
        assert!(drain_session_changed(&mut unpaired_rx).is_empty());
        assert!(drain_session_changed(&mut relay_rx).is_empty());
        assert!(drain_session_changed(&mut forged_rx).is_empty());
        assert!(drain_session_changed(&mut unauth_rx).is_empty());
        assert!(drain_session_changed(&mut notice_only_rx).is_empty());

        // Enable mobile control and mark device 8 as notice-only.
        let mut snapshot = actor.runtime_store.management_preferences().await.unwrap();
        snapshot.preferences.mobile_access = ManagementMobileAccess::Control;
        actor
            .runtime_store
            .compare_and_set_management_preferences(snapshot.revision, snapshot.preferences)
            .await
            .unwrap();
        actor
            .handle_mobile_management_request(
                8,
                "mobile.management.roomNotices",
                &json!({"only": true}),
            )
            .await
            .unwrap();

        // Another device sends a prompt; only authorized clients hear the ID, never the text.
        actor
            .handle_mobile_management_request(
                5,
                "mobile.management.prompt",
                &json!({
                    "managementSessionId": session_id,
                    "generation": generation,
                    "text": "secret from another device",
                }),
            )
            .await
            .unwrap();
        for rx in [&mut app_rx, &mut phone_rx, &mut relay_rx] {
            let events = drain_session_changed(rx);
            assert_eq!(events, vec![expected.clone()]);
            assert!(!events[0].to_string().contains("secret from another device"));
            assert!(!events[0].to_string().contains("Secret title"));
        }
        assert!(drain_session_changed(&mut cli_rx).is_empty());
        assert!(drain_session_changed(&mut unpaired_rx).is_empty());
        assert!(drain_session_changed(&mut forged_rx).is_empty());
        assert!(drain_session_changed(&mut unauth_rx).is_empty());
        assert!(drain_session_changed(&mut notice_only_rx).is_empty());

        // Revoking a device stops delivery immediately.
        actor
            .runtime_store
            .revoke_mobile_device("phone")
            .await
            .unwrap();
        actor.notice_management_session(&session_id).await;
        assert_eq!(drain_session_changed(&mut app_rx), vec![expected.clone()]);
        assert_eq!(drain_session_changed(&mut relay_rx), vec![expected]);
        assert!(drain_session_changed(&mut phone_rx).is_empty());
    }
}
