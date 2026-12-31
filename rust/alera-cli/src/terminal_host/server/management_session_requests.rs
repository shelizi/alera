//! Persistent, explicitly addressed management conversations. The Host actor
//! is the single live owner. UI selection is never an execution target.
use super::ServerActor;
use crate::management_agent::ManagerError;
use crate::management_bot_instructions::{conversation_folder, BotInstructions};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::management_acp::ManagementProvider;
use alera_core::runtime::ManagementSessionRecord;
use serde_json::{json, Value};
use std::path::PathBuf;

pub(super) fn input<'a>(payload: &'a Value, key: &str) -> HostResult<&'a str> {
    payload[key]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| HostError::format(format!("Invalid {key}.")))
}
pub(super) fn id(payload: &Value) -> HostResult<&str> {
    let value = input(payload, "managementSessionId")?;
    if !uuid::Uuid::parse_str(value).is_ok_and(|u| u.to_string() == value) {
        return Err(HostError::format("Invalid management session ID."));
    }
    Ok(value)
}
fn flag(payload: &Value, key: &str, default: Option<bool>) -> HostResult<bool> {
    match payload.get(key) {
        None => default.ok_or_else(|| HostError::format(format!("Missing {key}."))),
        Some(value) => value
            .as_bool()
            .ok_or_else(|| HostError::format(format!("Invalid {key}."))),
    }
}
pub(super) fn fields(payload: &Value, allowed: &[&str]) -> HostResult<()> {
    if payload
        .as_object()
        .is_none_or(|obj| obj.keys().any(|key| !allowed.contains(&key.as_str())))
    {
        return Err(HostError::format(
            "Unknown management session request field.",
        ));
    }
    Ok(())
}
fn manager_error(error: ManagerError) -> HostError {
    HostError::state(error.to_string())
}
pub(super) fn view(record: &ManagementSessionRecord, live: Option<Value>, compact: bool) -> Value {
    let live =
        live.unwrap_or_else(|| json!({"phase":"stopped","mcpConnected":false,"latestCursor":0}));
    let live = if compact {
        let pending = live["actions"].as_array().map_or(0, |a| {
            a.iter()
                .filter(|x| x["status"] == "pendingApproval")
                .count()
        }) + live["permissions"]
            .as_array()
            .map_or(0, |a| a.iter().filter(|x| x["submitted"] != true).count());
        json!({"phase":live["phase"],"generation":live["generation"],"latestCursor":live["latestCursor"],
            "pendingApprovals":pending,"mcpConnected":live["mcpConnected"],"historyError":live["historyError"]})
    } else {
        live
    };
    // `chatVersion` tells clients that details, attachments, rewind and forks
    // are available. `changesAnnounced` promises `managementSessionChanged` for
    // everything shown here, so an idle chat need not be asked about.
    json!({"record":record,"live":live,"chatVersion":1,"changesAnnounced":true,
        "recoveryRequired":record.launch_attempted&&record.native_session_id.is_none(),
        "canResume":record.native_session_id.is_some()&&record.load_session&&!record.archived})
}

pub(super) fn is_session_request(method: &str) -> bool {
    matches!(
        method,
        "managementAgent.sessions"
            | "managementAgent.createSession"
            | "managementAgent.updateSession"
            | "managementAgent.sessionStatus"
            | "managementAgent.actionReceipts"
            | "managementAgent.attention"
            | "managementAgent.sessionHistory"
            | "managementAgent.startSession"
            | "managementAgent.setSessionInstructions"
            | "managementAgent.flushHistory"
            | "managementAgent.switchAgent"
            | "managementAgent.rewindSession"
            | "managementAgent.toolDetail"
            | "managementAgent.uploadAttachment"
    )
}
impl ServerActor {
    async fn create_editor_session(
        &mut self,
        id: &str,
        provider: ManagementProvider,
        title: &str,
        workspace: &str,
    ) -> HostResult<ManagementSessionRecord> {
        if !matches!(
            provider,
            ManagementProvider::Claude | ManagementProvider::Codex
        ) {
            return Err(HostError::state(
                "Only Claude Code and Codex can be limited to reading.",
            ));
        }
        self.runtime_store
            .find_workspace(workspace)
            .await
            .ok()
            .flatten()
            .ok_or_else(|| HostError::state("Worktree not found."))?;
        // Refused here rather than made and then unable to start.
        let found = tokio::task::spawn_blocking(move || {
            crate::management_native::read_only_program(provider)
        })
        .await
        .ok()
        .flatten();
        if found.is_none() {
            return Err(HostError::state(
                "The editor assistant needs Claude Code 2.1.358 or Codex 0.178.0 or newer.",
            ));
        }
        self.runtime_store
            .create_editor_session(id, provider, title, workspace)
            .await
            .map_err(|_| HostError::state("The editor assistant could not be created."))
    }

    /// An editor assistant stays what it is: no other Agent, no Bot, no work.
    pub(super) async fn refuse_for_editor_session(&self, payload: &Value) -> HostResult<()> {
        let Some(id) = payload["managementSessionId"].as_str() else {
            return Ok(());
        };
        let editor = self
            .runtime_store
            .management_session(id)
            .await
            .ok()
            .flatten()
            .is_some_and(|record| record.editor_workspace_id.is_some());
        if editor {
            return Err(HostError::state(
                "This conversation only answers the editor on the computer.",
            ));
        }
        Ok(())
    }

    pub(super) fn wire_management_session_listener(&mut self) {
        let inbox = self.inbox.clone();
        self.management_agent.set_on_session_changed(move |id| {
            let _ = inbox.send(super::ServerCommand::ManagementSessionChanged(id));
        });
    }

    /// The Agent gets a new conversation of its own and is told what was said
    /// before.
    pub(super) async fn continue_with(
        &mut self,
        id: &str,
        revision: i64,
        provider: ManagementProvider,
    ) -> HostResult<ManagementSessionRecord> {
        self.refuse_for_editor_session(&json!({"managementSessionId":id}))
            .await?;
        if !self.management_agent.release(id).await {
            return Err(HostError::state(
                "Wait for the current response, or cancel it, before changing the Agent.",
            ));
        }
        let owner = self.owner_of(id).await?;
        let mut work = self
            .runtime_store
            .open_bot_assignments()
            .await
            .map_err(|_| HostError::state("The conversation could not be handed over."))?;
        work.retain(|item| Some(&item.bot_id) == owner.as_ref());
        self.hand_over(id, Some(work)).await?;
        let record = self
            .runtime_store
            .switch_management_provider(id, revision, provider)
            .await
            .map_err(|_| HostError::state("The Agent could not be changed."))?;
        self.notice_management_session(id).await;
        Ok(record)
    }

    /// Reached only after the managementAgent desktop-role admission check.
    pub(super) async fn handle_management_session_request(
        &mut self,
        method: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        match method {
            "managementAgent.attention" => {
                fields(payload, &[])?;
                let records = self
                    .runtime_store
                    .list_management_sessions(false)
                    .await
                    .map_err(|_| HostError::state("Management attention unavailable."))?;
                let mut pending = Vec::new();
                let mut total = 0u64;
                for record in records {
                    if let Some(live) = self.management_agent.named_status(&record.id) {
                        let count = view(&record, Some(live), true)["live"]["pendingApprovals"]
                            .as_u64()
                            .unwrap_or(0);
                        if count > 0 {
                            total += count;
                            pending.push(json!({"managementSessionId":record.id,"count":count}));
                        }
                    }
                }
                let results = self
                    .runtime_store
                    .management_attention_results()
                    .await
                    .map_err(|_| HostError::state("Management attention unavailable."))?;
                Ok(
                    json!({"version":1,"pendingCount":total,"pendingSessions":pending,"results":results}),
                )
            }
            "managementAgent.sessions" => {
                fields(payload, &["includeArchived"])?;
                let include = flag(payload, "includeArchived", Some(false))?;
                let records = self
                    .runtime_store
                    .list_management_sessions(include)
                    .await
                    .map_err(|_| HostError::state("Management sessions unavailable."))?;
                let items = records
                    .iter()
                    .map(|r| view(r, self.management_agent.named_status(&r.id), true))
                    .collect::<Vec<_>>();
                Ok(json!({"items":items,"running":self.management_agent.active_count()}))
            }
            "managementAgent.createSession" => {
                fields(
                    payload,
                    &[
                        "managementSessionId",
                        "provider",
                        "title",
                        "mcpEnabled",
                        "editorWorkspaceId",
                    ],
                )?;
                let id = id(payload)?;
                let stored = self
                    .runtime_store
                    .management_preferences()
                    .await
                    .map_err(|_| HostError::state("Management preferences unavailable."))?;
                let provider: ManagementProvider = match payload.get("provider") {
                    Some(value) => serde_json::from_value(value.clone())
                        .map_err(|_| HostError::format("Unknown management Agent."))?,
                    None => stored
                        .preferences
                        .default_provider
                        .ok_or_else(|| HostError::format("Choose a management Agent."))?,
                };
                let title = input(payload, "title")?;
                if payload.get("editorWorkspaceId").is_some() {
                    let workspace = input(payload, "editorWorkspaceId")?;
                    let record = self
                        .create_editor_session(id, provider, title, workspace)
                        .await?;
                    self.notice_management_session(&record.id).await;
                    let live = self.management_agent.named_status(&record.id);
                    return Ok(view(&record, live, false));
                }
                let mcp = flag(payload, "mcpEnabled", Some(stored.preferences.mcp_enabled))?;
                let record=self.runtime_store.create_management_session(id,provider,title,mcp).await
                    .map_err(|_|HostError::state("Management session could not be created; verify its identity and title."))?;
                self.notice_management_session(id).await;
                Ok(view(&record, self.management_agent.named_status(id), false))
            }
            "managementAgent.updateSession" => {
                fields(
                    payload,
                    &[
                        "managementSessionId",
                        "expectedRevision",
                        "title",
                        "pinned",
                        "archived",
                    ],
                )?;
                let id = id(payload)?;
                let revision = payload["expectedRevision"]
                    .as_i64()
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| HostError::format("Expected management session revision."))?;
                let title = input(payload, "title")?;
                let pinned = flag(payload, "pinned", None)?;
                let archived = flag(payload, "archived", None)?;
                let changes_bot = self.check_bot_chat(id, title, pinned).await?;
                if archived {
                    self.management_agent.close_for_archive(id).map_err(|_| {
                        HostError::state(
                            "Wait for the current response, or cancel it, before archiving.",
                        )
                    })?;
                }
                let record = self
                    .runtime_store
                    .update_management_session(id, revision, title, pinned, archived)
                    .await
                    .map_err(|error| {
                        if error
                            .to_string()
                            .contains("management_session_revision_conflict")
                        {
                            HostError::conflict(
                                "management_session_revision_conflict",
                                "Management session changed elsewhere.",
                                json!({}),
                            )
                        } else {
                            HostError::state("Management session update failed.")
                        }
                    })?;
                if changes_bot {
                    self.change_bot_of(id, title, pinned).await?;
                }
                self.notice_management_session(id).await;
                Ok(view(&record, self.management_agent.named_status(id), false))
            }
            "managementAgent.sessionStatus" => {
                fields(payload, &["managementSessionId"])?;
                let id = id(payload)?;
                let record = self
                    .runtime_store
                    .management_session(id)
                    .await
                    .map_err(|_| HostError::state("Management session unavailable."))?
                    .ok_or_else(|| HostError::state("Management session not found."))?;
                let live = self.management_agent.named_status(id);
                let live_generation = live
                    .as_ref()
                    .filter(|v| {
                        matches!(
                            v["phase"].as_str(),
                            Some("starting" | "ready" | "queued" | "running" | "cancelling")
                        )
                    })
                    .and_then(|v| v["generation"].as_str());
                let mut receipts = self
                    .runtime_store
                    .recent_management_action_receipts(id, live_generation)
                    .await
                    .map_err(|_| HostError::state("Management action receipts unavailable."))?;
                if let Some(actions) = live.as_ref().and_then(|v| v["actions"].as_array()) {
                    for receipt in &mut receipts {
                        if matches!(receipt["status"].as_str(), Some("applying" | "queued"))
                            && actions.iter().any(|a| {
                                a["actionId"] == receipt["actionId"]
                                    && matches!(
                                        a["status"].as_str(),
                                        Some("applied" | "delivered" | "failed" | "uncertain")
                                    )
                            })
                        {
                            receipt["previousStatus"] = receipt["status"].clone();
                            receipt["status"] = json!("uncertain");
                            receipt["verifyBeforeRetry"] = json!(true);
                            receipt["note"]=json!("A final live result is not present in durable storage. Inspect the target before retrying.");
                        }
                    }
                }
                let mut result = view(&record, live, false);
                result["recentActionReceipts"] = json!(receipts);
                result["receiptArchiveVersion"] = json!(1);
                Ok(result)
            }
            "managementAgent.actionReceipts" => {
                fields(
                    payload,
                    &["managementSessionId", "beforeActionId", "actionId", "limit"],
                )?;
                let id = id(payload)?;
                let optional_id = |key: &str| -> HostResult<Option<&str>> {
                    match payload.get(key) {
                        None => Ok(None),
                        Some(v) => v
                            .as_str()
                            .filter(|s| uuid::Uuid::parse_str(s).is_ok_and(|u| u.to_string() == *s))
                            .map(Some)
                            .ok_or_else(|| HostError::format("Invalid receipt action identity.")),
                    }
                };
                let before = optional_id("beforeActionId")?;
                let action = optional_id("actionId")?;
                if before.is_some() && action.is_some() {
                    return Err(HostError::format(
                        "Choose an archive page or one exact action.",
                    ));
                }
                let limit = payload
                    .get("limit")
                    .map_or(Some(16), Value::as_i64)
                    .filter(|n| (1..=32).contains(n))
                    .ok_or_else(|| HostError::format("Invalid receipt archive page limit."))?;
                let live = self.management_agent.named_status(id);
                let live_generation = live
                    .as_ref()
                    .filter(|v| {
                        matches!(
                            v["phase"].as_str(),
                            Some("starting" | "ready" | "queued" | "running" | "cancelling")
                        )
                    })
                    .and_then(|v| v["generation"].as_str());
                self.runtime_store
                    .management_action_receipt_page(id, live_generation, before, action, limit)
                    .await
                    .map_err(|_| HostError::state("Management receipt archive unavailable."))
            }
            "managementAgent.sessionHistory" => {
                fields(
                    payload,
                    &[
                        "managementSessionId",
                        "afterSequence",
                        "beforeSequence",
                        "limit",
                    ],
                )?;
                let id = id(payload)?;
                let limit = payload
                    .get("limit")
                    .map_or(Some(64), Value::as_i64)
                    .filter(|n| (1..=128).contains(n))
                    .ok_or_else(|| HostError::format("Invalid history page limit."))?;
                let result = if let Some(after) = payload.get("afterSequence") {
                    if payload.get("beforeSequence").is_some() {
                        return Err(HostError::format("Choose one history direction."));
                    }
                    let after = after
                        .as_i64()
                        .filter(|n| *n >= 0)
                        .ok_or_else(|| HostError::format("Invalid history cursor."))?;
                    self.runtime_store
                        .management_history_page(id, after, limit)
                        .await
                } else {
                    let before = match payload.get("beforeSequence") {
                        None => None,
                        Some(value) => Some(
                            value
                                .as_i64()
                                .filter(|n| *n > 0)
                                .ok_or_else(|| HostError::format("Invalid history cursor."))?,
                        ),
                    };
                    self.runtime_store
                        .management_history_tail(id, before, limit)
                        .await
                };
                result.map_err(|_| HostError::state("Management history unavailable."))
            }
            "managementAgent.startSession" => {
                // Provider, executable and native identity always come from
                // saved Host records, not the opening client's input.
                fields(payload, &["managementSessionId"])?;
                let id = id(payload)?;
                if !self.management_agent.named_is_active(id) {
                    self.runtime_store
                        .forget_unused_native_session(id)
                        .await
                        .map_err(|_| HostError::state("Management session unavailable."))?;
                    // An earlier Host may have written other instructions.
                    let mut bots = self.bots().await?.bots.into_iter();
                    let owner = bots.find(|bot| bot.session_ids.iter().any(|own| own == id));
                    if let Some(bot) = owner {
                        if let Err(error) = self.instruct(&bot, id).await {
                            tracing::warn!("Bot instructions were not updated: {error}");
                        }
                    }
                }
                let record = self
                    .runtime_store
                    .management_session(id)
                    .await
                    .map_err(|_| HostError::state("Management session unavailable."))?
                    .ok_or_else(|| HostError::state("Management session not found."))?;
                let stored = self
                    .runtime_store
                    .management_preferences()
                    .await
                    .map_err(|_| HostError::state("Management preferences unavailable."))?;
                let executable = stored
                    .preferences
                    .adapter_paths
                    .get(&record.provider)
                    .map(PathBuf::from);
                let cwd = conversation_folder(&self.runtime_dir, id);
                let inbox = self.inbox.clone();
                self.wire_management_session_listener();
                self.tell_tool_caller(id).await;
                let result = self.management_agent.start_named(
                    &record,
                    self.runtime_store.clone(),
                    executable,
                    cwd,
                    move || {
                        let _ = inbox.send(super::ServerCommand::ManagementAgentFinished);
                    },
                );
                if result.is_ok() {
                    self.cancel_shutdown_timer();
                    self.notice_management_session(id).await;
                }
                result.map_err(manager_error)
            }
            "managementAgent.setSessionInstructions" => {
                self.refuse_for_editor_session(payload).await?;
                fields(
                    payload,
                    &[
                        "managementSessionId",
                        "botId",
                        "name",
                        "purpose",
                        "leadAsksFirst",
                    ],
                )?;
                let id = id(payload)?;
                let purpose = payload["purpose"]
                    .as_str()
                    .ok_or_else(|| HostError::format("Invalid purpose."))?;
                let mut bot = BotInstructions::new(
                    input(payload, "botId")?,
                    input(payload, "name")?,
                    purpose,
                )
                .ok_or_else(|| HostError::format("Invalid Bot instructions."))?;
                bot.lead = payload["leadAsksFirst"].as_bool();
                let record = self
                    .runtime_store
                    .management_session(id)
                    .await
                    .map_err(|_| HostError::state("Management session unavailable."))?
                    .ok_or_else(|| HostError::state("Management session not found."))?;
                let unused = !record.launch_attempted && record.native_session_id.is_none();
                let runtime = self.runtime_dir.clone();
                let session = id.to_owned();
                let changed =
                    tokio::task::spawn_blocking(move || bot.write(&runtime, &session, unused))
                        .await
                        .ok()
                        .and_then(Result::ok)
                        .ok_or_else(|| HostError::state("Bot instructions could not be saved."))?;
                self.management_agent.reload_instructions(id, changed);
                Ok(json!({"saved":true}))
            }
            "managementAgent.switchAgent" => {
                fields(
                    payload,
                    &["managementSessionId", "expectedRevision", "provider"],
                )?;
                let id = id(payload)?;
                let revision = payload["expectedRevision"]
                    .as_i64()
                    .ok_or_else(|| HostError::format("Expected management session revision."))?;
                let provider: ManagementProvider =
                    serde_json::from_value(payload["provider"].clone())
                        .map_err(|_| HostError::format("Unknown management Agent."))?;
                let unavailable = |_| HostError::state("Management session unavailable.");
                let record = self
                    .runtime_store
                    .management_session(id)
                    .await
                    .map_err(unavailable)?
                    .filter(|record| !record.archived && record.revision == revision)
                    .ok_or_else(|| {
                        HostError::conflict(
                            "management_session_revision_conflict",
                            "Management session changed elsewhere.",
                            json!({}),
                        )
                    })?;
                if record.provider == provider {
                    return Ok(view(&record, self.management_agent.named_status(id), false));
                }
                let previous = record.provider;
                let record = self.continue_with(id, revision, provider).await?;
                self.keep_agent_choices(id, previous, provider).await;
                Ok(view(&record, None, false))
            }
            "managementAgent.rewindSession" => self.rewind_session(payload).await,
            "managementAgent.toolDetail" => self.tool_detail(payload).await,
            "managementAgent.uploadAttachment" => self.upload_attachment(payload).await,
            "managementAgent.flushHistory" => {
                fields(payload, &["managementSessionId"])?;
                let id = id(payload)?;
                if self.management_agent.named_is_active(id) {
                    return Err(HostError::state(
                        "The active session checkpoints automatically.",
                    ));
                }
                self.management_agent
                    .flush_named(id)
                    .await
                    .map_err(manager_error)?;
                Ok(self
                    .management_agent
                    .named_status(id)
                    .unwrap_or_else(|| json!({"phase":"stopped"})))
            }
            _ => Err(HostError::format("Unknown management session request.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::terminal_host::{
        client::ClientHandle,
        server::actor_test_harness::{local_client, mobile_client, test_actor},
    };
    use serde_json::json;
    use std::collections::HashMap;
    #[tokio::test]
    async fn management_session_routes_persist_and_do_not_select_globally() {
        let dir = tempfile::tempdir().unwrap();
        let (app, _) = ClientHandle::test_channels();
        let (other, _) = ClientHandle::test_channels();
        let (cli, _) = ClientHandle::test_channels();
        let (phone, _) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, super::super::ClientState::local(app, true)),
                (2, super::super::ClientState::local(other, true)),
                (3, local_client(cli)),
                (4, mobile_client(phone, "phone")),
            ]),
            HashMap::new(),
        )
        .await;
        let id = uuid::Uuid::new_v4().to_string();
        let second = uuid::Uuid::new_v4().to_string();
        let create = json!({"managementSessionId":id,"provider":"claude","title":"Daily"});
        let item = actor
            .handle_management_agent_request(1, "managementAgent.createSession", &create)
            .await
            .unwrap();
        assert_eq!(item["record"]["provider"], "claude");
        assert_eq!(item["live"]["phase"], "stopped");
        assert_eq!(
            actor
                .handle_management_agent_request(2, "managementAgent.createSession", &create)
                .await
                .unwrap()["record"]["id"],
            id
        );
        actor
            .handle_management_agent_request(
                2,
                "managementAgent.createSession",
                &json!({"managementSessionId":second,"provider":"codex","title":"Settings"}),
            )
            .await
            .unwrap();
        let list = actor
            .handle_management_agent_request(1, "managementAgent.sessions", &json!({}))
            .await
            .unwrap();
        assert_eq!(list["items"].as_array().unwrap().len(), 2);
        assert!(!actor.management_agent.is_active());
        for client in [3, 4] {
            assert!(actor
                .handle_management_agent_request(client, "managementAgent.sessions", &json!({}))
                .await
                .is_err());
        }
        assert!(actor
            .handle_management_agent_request(
                2,
                "managementAgent.startSession",
                &json!({"managementSessionId":id,"provider":"codex"})
            )
            .await
            .is_err());
        let edit = json!({"managementSessionId":id,"expectedRevision":0,"title":"Pinned","pinned":true,"archived":false});
        let saved = actor
            .handle_management_agent_request(2, "managementAgent.updateSession", &edit)
            .await
            .unwrap();
        assert_eq!(saved["record"]["revision"], 1);
        assert!(actor
            .handle_management_agent_request(1, "managementAgent.updateSession", &edit)
            .await
            .is_err());
        assert_eq!(
            actor
                .handle_management_agent_request(
                    1,
                    "managementAgent.sessionStatus",
                    &json!({"managementSessionId":id})
                )
                .await
                .unwrap()["record"]["title"],
            "Pinned"
        );
        assert_eq!(
            actor
                .handle_management_agent_request(
                    1,
                    "managementAgent.sessionHistory",
                    &json!({"managementSessionId":second})
                )
                .await
                .unwrap()["items"],
            json!([])
        );
    }
    #[tokio::test]
    async fn bot_instructions_are_written_for_one_known_session_from_the_desktop_only() {
        let dir = tempfile::tempdir().unwrap();
        let (app, _) = ClientHandle::test_channels();
        let (phone, _) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, super::super::ClientState::local(app, true)),
                (2, mobile_client(phone, "phone")),
            ]),
            HashMap::new(),
        )
        .await;
        let session = uuid::Uuid::new_v4().to_string();
        let bot = uuid::Uuid::new_v4().to_string();
        const METHOD: &str = "managementAgent.setSessionInstructions";
        let write =
            json!({"managementSessionId":session,"botId":bot,"name":"Scout","purpose":"Watch CI"});
        let folder = actor.runtime_dir.join("bots").join(&bot);
        // The conversation must exist first.
        assert!(actor
            .handle_management_agent_request(1, METHOD, &write)
            .await
            .is_err());
        assert!(!folder.exists());
        actor
            .handle_management_agent_request(
                1,
                "managementAgent.createSession",
                &json!({"managementSessionId":session,"provider":"claude","title":"Scout"}),
            )
            .await
            .unwrap();
        assert!(actor
            .handle_management_agent_request(2, METHOD, &write)
            .await
            .is_err());
        let mut unknown = write.clone();
        unknown["path"] = json!("elsewhere");
        let mut foreign = write.clone();
        foreign["botId"] = json!("../escape");
        for refused in [unknown, foreign] {
            assert!(actor
                .handle_management_agent_request(1, METHOD, &refused)
                .await
                .is_err());
        }
        assert!(!folder.exists());
        assert_eq!(
            actor
                .handle_management_agent_request(1, METHOD, &write)
                .await
                .unwrap(),
            json!({"saved":true})
        );
        let text = std::fs::read_to_string(folder.join("AGENTS.md")).unwrap();
        assert!(text.contains("Watch CI"));
        assert!(!actor.management_agent.is_active());
    }
}
