//! Desktop-owned management conversation RPC, separate from Terminal MCP.
use crate::management_agent::{AboutProject, 
    adapter_discovery_details, AdapterFileStamp, ManagerError,
};
use crate::management_native::{find_launch, Patience};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::management_acp::ManagementProvider;
use alera_core::runtime::ManagementPreferences;
use serde_json::{json, Value};
use std::path::PathBuf;

use super::{client_delivery::LocalClientRole, ClientKind, ServerActor, ServerCommand};

fn manager_error(error: ManagerError) -> HostError {
    match error {
        ManagerError::Input => HostError::format(error.to_string()),
        _ => HostError::state(error.to_string()),
    }
}

fn required<'a>(payload: &'a Value, key: &str) -> HostResult<&'a str> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| HostError::format(format!("{key} is required.")))
}

fn session_id_for_change(
    management_agent: &crate::management_agent::ManagementAgent,
    payload: &Value,
) -> Option<String> {
    payload
        .get("managementSessionId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            payload
                .get("generation")
                .and_then(Value::as_str)
                .and_then(|generation| management_agent.session_id_of(generation))
        })
}

fn optional(payload: &Value, key: &str) -> HostResult<Option<String>> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if !s.is_empty() => Ok(Some(s.clone())),
        _ => Err(HostError::format(format!(
            "{key} must be a non-empty string."
        ))),
    }
}

impl ServerActor {
    pub(super) async fn handle_management_agent_request(
        &mut self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        self.require_desktop_app(client_id)?;
        if request_type == super::editor_assistant::METHOD {
            return self.handle_editor_assistant_request(payload).await;
        }
        // Needs to know who pressed, and nothing inside the Host may call it.
        if request_type.strip_prefix("managementAgent.") == Some(super::question_agents::METHOD) {
            return self.send_question_to_agent(client_id, payload).await;
        }
        let mut answer = self
            .dispatch_management_agent(request_type, payload)
            .await?;
        self.after_editor_assistant_request(request_type, payload, &mut answer)
            .await;
        Ok(answer)
    }

    /// Not a new security boundary against the logged-in OS user.
    /// Only the authenticated desktop app surface is exposed here;
    /// mobile, relay, CLI and Terminal MCP are not enabled implicitly.
    pub(super) fn require_desktop_app(&self, client_id: u64) -> HostResult<()> {
        self.require_auth(client_id)?;
        if !self
            .clients
            .get(&client_id)
            .is_some_and(|c| c.kind == ClientKind::Local && c.local_role == LocalClientRole::App)
        {
            return Err(HostError::unauthorized(
                "Management agent requires an authenticated desktop app.",
            ));
        }
        Ok(())
    }

    pub(super) async fn dispatch_management_agent(
        &mut self,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        let mut answer = self
            .dispatch_management_request(request_type, payload)
            .await?;
        if matches!(
            request_type,
            "managementAgent.events" | "managementAgent.sessionHistory"
        ) {
            if let Some(id) = payload["managementSessionId"].as_str() {
                self.refer_to_files(id, &mut answer).await?;
            }
        }
        if request_type == "managementAgent.sessionStatus" {
            if let Some(id) = payload["managementSessionId"].as_str() {
                self.look_at_caches(Some(id));
                answer["cache"] = self.rooms.warm.cache(id);
            }
        }
        Ok(answer)
    }

    /// Internal dispatch only. Both desktop and the separately scoped mobile
    /// admission layer authorize before reaching this shared owner.
    async fn dispatch_management_request(
        &mut self,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        if super::management_session_requests::is_session_request(request_type) {
            let mut answer = self
                .handle_management_session_request(request_type, payload)
                .await;
            if let Ok(answer) = &mut answer {
                self.name_bot_chats(answer).await?;
            }
            if request_type == "managementAgent.switchAgent" && answer.is_ok() {
                if let Some(id) = payload["managementSessionId"].as_str() {
                    self.manual_lead_choice(id).await.map_err(super::room_requests::stored)?;
                }
                self.follow_lead_change();
            }
            return answer;
        }
        if super::bot_work_requests::is_bot_work_request(request_type) {
            return self.handle_bot_work_request(request_type, payload).await;
        }
        if super::lead_todo_requests::is_lead_todo_request(request_type) {
            return self.handle_lead_todo_request(request_type, payload).await;
        }
        if super::room_requests::is_room_request(request_type) {
            let method = request_type.trim_start_matches("managementAgent.");
            let (payload, have) = super::room_updates::take_have(method, payload);
            // Boxed, like the other large arms here: the frames add up.
            let answer = Box::pin(self.handle_room_request(request_type, &payload)).await?;
            return Ok(self.rooms.updates.since(have, answer));
        }
        if super::management_bot_requests::is_bot_request(request_type) {
            return self
                .handle_management_bot_request(request_type, payload)
                .await;
        }
        // The interim unscoped panel can never act on a named session.
        if matches!(
            request_type,
            "managementAgent.events"
                | "managementAgent.prompt"
                | "managementAgent.setConfigOption"
                | "managementAgent.cancel"
                | "managementAgent.permission"
                | "managementAgent.stop"
        ) {
            let id = optional(payload, "managementSessionId")?;
            if request_type == "managementAgent.setConfigOption" && id.is_none() {
                return Err(HostError::format("Named management session is required."));
            }
            if !self
                .management_agent
                .matches_scope(id.as_deref(), required(payload, "generation")?)
            {
                return Err(manager_error(ManagerError::Stale));
            }
        }
        let result = match request_type {
            "managementAgent.status" => Ok(self.management_agent.status()),
            "managementAgent.preferences" => {
                let stored = self
                    .runtime_store
                    .management_preferences()
                    .await
                    .map_err(|_| HostError::state("Management preferences unavailable."))?;
                return Ok(json!(stored));
            }
            "managementAgent.setPreferences" => {
                let object = payload
                    .as_object()
                    .ok_or_else(|| HostError::format("Expected management preferences object."))?;
                if object
                    .keys()
                    .any(|k| !matches!(k.as_str(), "expectedRevision" | "preferences"))
                {
                    return Err(HostError::format("Unknown management preferences field."));
                }
                let revision = payload["expectedRevision"]
                    .as_u64()
                    .ok_or_else(|| HostError::format("Expected management preference revision."))?;
                let preferences: ManagementPreferences =
                    serde_json::from_value(payload["preferences"].clone())
                        .map_err(|_| HostError::format("Invalid management preferences."))?;
                preferences
                    .validate()
                    .map_err(|_| HostError::format("Invalid configured ACP adapter path."))?;
                let stored=self.runtime_store.compare_and_set_management_preferences(revision,preferences).await.map_err(|error|{
                    if error.to_string().contains("management_preferences_revision_conflict"){
                        HostError::conflict("management_preferences_revision_conflict","Management preferences changed elsewhere. Refresh before retrying.",json!({}))
                    }else{HostError::state("Management preferences could not be stored.")}
                })?;
                if stored.revision != revision {
                    self.access_desk.saved(&stored);
                }
                return Ok(json!(stored));
            }
            "managementAgent.providers" => {
                let stored = self
                    .runtime_store
                    .management_preferences()
                    .await
                    .map_err(|_| HostError::state("Management preferences unavailable."))?;
                // Discovery only inspects executable paths, never runs an
                // adapter, installer or login flow. PATH can be slow on Windows.
                let revision = stored.revision;
                let discovered = tokio::task::spawn_blocking(move || {
                    let path = crate::management_native::search_path();
                    ManagementProvider::ALL
                        .into_iter()
                        .map(|provider| {
                            let preset = provider.launch_preset();
                            let configured = stored
                                .preferences
                                .adapter_paths
                                .get(&provider)
                                .map(PathBuf::from);
                            let found =
                                find_launch(provider, configured.clone(), None, Patience::Look);
                            let problem = found.problem.map(|problem| problem.details());
                            let launch = found.launch;
                            let connection = launch.as_ref().map(|launch| launch.connection);
                            let resolved = launch.map(|launch| launch.executable);
                            let stamp = resolved.as_deref().and_then(AdapterFileStamp::read);
                            (
                                provider,
                                configured.clone(),
                                stamp,
                                json!({"provider":provider,"executableName":preset.executable,
                        "arguments":preset.arguments,"primary":preset.primary,
                        "configuredPath":configured,"resolvedPath":resolved,
                        "available":resolved.is_some(),"connection":connection,"nativeProblem":problem,"handshakeVerified":false,
                        "discovery":adapter_discovery_details(provider, configured.is_some(), resolved.is_some(), &path)}),
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .await
                .map_err(|_| HostError::state("ACP adapter discovery failed."))?;
                let mut entries = Vec::with_capacity(discovered.len());
                for (provider, configured, stamp, mut entry) in discovered {
                    let probe = self.management_agent.probe_status(
                        provider,
                        revision,
                        configured.as_deref(),
                        stamp.as_ref(),
                    );
                    entry["handshakeVerified"] = probe["handshakeVerified"].clone();
                    entry["probe"] = probe;
                    entries.push(entry);
                }
                return Ok(
                    json!({"items":entries,"probeVersion":1,"preferencesRevision":revision}),
                );
            }
            "managementAgent.probeProvider" => {
                let fields = payload
                    .as_object()
                    .ok_or_else(|| HostError::format("Invalid ACP probe request."))?;
                if fields.len() != 2
                    || fields
                        .keys()
                        .any(|k| !matches!(k.as_str(), "provider" | "expectedRevision"))
                {
                    return Err(HostError::format(
                        "Only an exact saved provider configuration can be tested.",
                    ));
                }
                let provider: ManagementProvider =
                    serde_json::from_value(payload["provider"].clone())
                        .map_err(|_| HostError::format("Unknown management Agent."))?;
                let revision = payload["expectedRevision"]
                    .as_u64()
                    .ok_or_else(|| HostError::format("Expected saved preference revision."))?;
                let stored = self
                    .runtime_store
                    .management_preferences()
                    .await
                    .map_err(|_| HostError::state("Management preferences unavailable."))?;
                if revision != stored.revision {
                    return Err(HostError::state(
                        "Saved adapter settings changed. Refresh before testing.",
                    ));
                }
                let configured = stored
                    .preferences
                    .adapter_paths
                    .get(&provider)
                    .map(PathBuf::from);
                let cwd = self.runtime_dir.join("management-agent-probe");
                let inbox = self.inbox.clone();
                let result = self
                    .management_agent
                    .start_adapter_probe(provider, revision, configured, cwd, move || {
                        let _ = inbox.send(ServerCommand::ManagementAgentFinished);
                    })
                    .map_err(manager_error)?;
                self.cancel_shutdown_timer();
                return Ok(result);
            }
            "managementAgent.start" => {
                let stored = self
                    .runtime_store
                    .management_preferences()
                    .await
                    .map_err(|_| HostError::state("Management preferences unavailable."))?;
                let provider: ManagementProvider = match payload.get("provider") {
                    None => stored.preferences.default_provider.ok_or_else(|| {
                        HostError::format("Choose a default management Agent first.")
                    })?,
                    Some(value) => serde_json::from_value(value.clone())
                        .map_err(|_| HostError::format("Unknown management agent provider."))?,
                };
                let executable =
                    optional(payload, "executable")?
                        .map(PathBuf::from)
                        .or_else(|| {
                            stored
                                .preferences
                                .adapter_paths
                                .get(&provider)
                                .map(PathBuf::from)
                        });
                let resume = optional(payload, "resumeSessionId")?;
                let enable_mcp = match payload.get("mcpEnabled") {
                    None => stored.preferences.mcp_enabled,
                    Some(v) => v
                        .as_bool()
                        .ok_or_else(|| HostError::format("mcpEnabled must be boolean."))?,
                };
                // A global conversation has a dedicated cwd. Never select
                // the active coding workspace or inherit its Terminal.
                let cwd = self.runtime_dir.join("management-agent");
                let inbox = self.inbox.clone();
                let result = self.management_agent.start(
                    provider,
                    executable,
                    cwd,
                    resume,
                    enable_mcp,
                    move || {
                        let _ = inbox.send(ServerCommand::ManagementAgentFinished);
                    },
                );
                if result.is_ok() {
                    self.cancel_shutdown_timer();
                }
                result
            }
            "managementAgent.events" => {
                let after = match payload.get("afterCursor") {
                    None => 0,
                    Some(v) => v
                        .as_u64()
                        .ok_or_else(|| HostError::format("Invalid afterCursor."))?,
                };
                let limit = match payload.get("limit") {
                    None => 64,
                    Some(v) => v
                        .as_u64()
                        .and_then(|v| usize::try_from(v).ok())
                        .ok_or_else(|| HostError::format("Invalid event limit."))?,
                };
                self.management_agent
                    .events(required(payload, "generation")?, after, limit)
            }
            "managementAgent.setConfigOption" => {
                if payload.as_object().is_none_or(|fields| {
                    fields.len() != 4
                        || fields.keys().any(|key| {
                            !matches!(
                                key.as_str(),
                                "managementSessionId" | "generation" | "configId" | "value"
                            )
                        })
                }) {
                    return Err(HostError::format(
                        "Invalid management configuration request.",
                    ));
                }
                self.follow_lead_change();
                let res = self.management_agent.set_config_option(
                    required(payload, "generation")?,
                    required(payload, "configId")?,
                    required(payload, "value")?,
                );
                if res.is_ok() {
                    if let Some(id) = session_id_for_change(&self.management_agent, payload) {
                        self.notice_management_session(&id).await;
                    }
                }
                res
            }
            "managementAgent.prompt" => {
                self.rooms.warm.user_wrote = Some(chrono::Utc::now());
                let attached = self.attachments_for(payload).await?;
                let text = match attached.is_empty() {
                    true => required(payload, "text")?,
                    false => payload["text"].as_str().unwrap_or_default(),
                };
                let project = self.project_of_prompt(payload).await?;
                let generation = required(payload, "generation")?;
                let text = text.to_owned();
                let quiet = if payload["meanwhile"] != true && !text.trim_start().starts_with('/') {
                    match self.management_agent.session_id_of(generation) {
                        Some(chat)
                            if self
                                .management_agent
                                .named_status(&chat)
                                .is_some_and(|live| live["phase"] == "ready") =>
                        {
                            self.pending_wake_appendix(text.len(), &chat, None, chrono::Utc::now())
                                .await
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                let wire_appendix = quiet.as_ref().map_or("", |(appendix, _)| appendix.as_str());
                let res: HostResult<Value> = if payload["meanwhile"] == true {
                    self.management_agent
                        .tell_meanwhile(generation, text, attached, project)
                        .map_err(|error| HostError::state(error.to_string()))
                } else {
                    self.management_agent
                        .prompt_about(generation, text, attached, project, wire_appendix)
                        .map_err(manager_error)
                };
                if let Some((_, claim)) = quiet {
                    if let Err(error) = self.finish_wake_batch(claim, res.is_ok()).await {
                        tracing::warn!(
                            "Quiet notices in the lead's message could not be settled: {error}"
                        );
                    }
                }
                if res.is_ok() {
                    if let Some(id) = session_id_for_change(&self.management_agent, payload) {
                        self.notice_management_session(&id).await;
                    }
                }
                return res;
            }
            "managementAgent.cancel" => {
                let res = self.management_agent.cancel(
                    required(payload, "generation")?,
                    required(payload, "turnId")?,
                );
                if res.is_ok() {
                    if let Some(id) = session_id_for_change(&self.management_agent, payload) {
                        self.notice_management_session(&id).await;
                    }
                }
                res
            }
            "managementAgent.permission" => {
                let res = self.management_agent.permission(
                    required(payload, "generation")?,
                    required(payload, "turnId")?,
                    required(payload, "permissionKey")?,
                    optional(payload, "optionId")?,
                );
                if res.is_ok() {
                    if let Some(id) = session_id_for_change(&self.management_agent, payload) {
                        self.notice_management_session(&id).await;
                    }
                }
                res
            }
            "managementAgent.stop" => {
                let changed_id = session_id_for_change(&self.management_agent, payload);
                let result = self.management_agent.stop(required(payload, "generation")?);
                if result.is_ok() {
                    if let Some(id) = changed_id.as_deref() {
                        self.notice_management_session(id).await;
                    }
                    if let Some(id) = optional(payload, "managementSessionId")? {
                        let _ = tokio::time::timeout(
                            std::time::Duration::from_secs(5),
                            self.management_agent.flush_named(&id),
                        )
                        .await;
                        return Ok(self
                            .management_agent
                            .named_status(&id)
                            .unwrap_or(result.map_err(manager_error)?));
                    }
                }
                result
            }
            _ => return Err(HostError::format("Unknown management agent request.")),
        };
        result.map_err(manager_error)
    }
}

impl ServerActor {
    /// What the user chose with a `#`.
    async fn project_of_prompt(&self, payload: &Value) -> HostResult<Option<AboutProject>> {
        let Some(id) = optional(payload, "projectId")? else {
            return Ok(None);
        };
        let project = self.runtime_store.find_project(&id).await;
        let project = project.map_err(|_| HostError::state("Project unavailable."))?;
        let project = project.ok_or_else(|| HostError::state("Project not found."))?;
        Ok(Some(AboutProject {
            id: project.id,
            name: project.name,
        }))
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
    async fn management_preferences_route_is_desktop_only_and_revision_guarded() {
        let dir = tempfile::tempdir().unwrap();
        let (app, _) = ClientHandle::test_channels();
        let (cli, _) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, super::super::ClientState::local(app, true)),
                (2, local_client(cli)),
            ]),
            HashMap::new(),
        )
        .await;
        let initial = actor
            .handle_management_agent_request(1, "managementAgent.preferences", &json!({}))
            .await
            .unwrap();
        assert_eq!(initial["revision"], 0);
        assert!(actor
            .handle_management_agent_request(2, "managementAgent.preferences", &json!({}))
            .await
            .is_err());
        let edit = json!({"expectedRevision":0,"preferences":{"defaultProvider":"agy","mcpEnabled":false,"adapterPaths":{}}});
        assert!(actor
            .handle_management_agent_request(2, "managementAgent.setPreferences", &edit)
            .await
            .is_err());
        let saved = actor
            .handle_management_agent_request(1, "managementAgent.setPreferences", &edit)
            .await
            .unwrap();
        assert_eq!(saved["revision"], 1);
        assert_eq!(saved["preferences"]["defaultProvider"], "agy");
        assert!(actor
            .handle_management_agent_request(1, "managementAgent.setPreferences", &edit)
            .await
            .is_err());
        assert_eq!(
            actor
                .handle_management_agent_request(1, "managementAgent.preferences", &json!({}))
                .await
                .unwrap(),
            saved
        );
        let providers = actor
            .handle_management_agent_request(1, "managementAgent.providers", &json!({}))
            .await
            .unwrap();
        assert_eq!(
            providers["items"].as_array().unwrap().len(),
            alera_core::management_acp::ManagementProvider::ALL.len()
        );
        assert!(providers["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["handshakeVerified"] == false));
        assert_eq!(providers["probeVersion"], 1);
        let rows = providers["items"].as_array().unwrap();
        assert_eq!(
            rows.iter().find(|p| p["provider"] == "pi").unwrap()["discovery"]["adapterPackage"],
            "@openma/pi-acp"
        );
        assert_eq!(
            rows.iter().find(|p| p["provider"] == "claude").unwrap()["discovery"]["adapterPackage"],
            "@agentclientprotocol/claude-agent-acp"
        );
        assert_eq!(
            rows.iter().find(|p| p["provider"] == "codex").unwrap()["discovery"]["adapterPackage"],
            "@agentclientprotocol/codex-acp"
        );
        assert!(
            rows.iter().find(|p| p["provider"] == "devin").unwrap()["discovery"]["adapterPackage"]
                .is_null()
        );
        assert!(providers["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["probe"]["status"] == "notTested"));
        for (client, payload) in [
            (2, json!({"provider":"agy","expectedRevision":1})),
            (1, json!({"provider":"agy","expectedRevision":0})),
            (
                1,
                json!({"provider":"agy","expectedRevision":1,"executable":"other"}),
            ),
            (1, json!({"provider":"unknown","expectedRevision":1})),
        ] {
            assert!(actor
                .handle_management_agent_request(client, "managementAgent.probeProvider", &payload)
                .await
                .is_err());
        }
        assert!(!actor.management_agent.is_active());
    }

    #[tokio::test]
    async fn management_agent_surface_is_desktop_only_and_starts_inactive() {
        let dir = tempfile::tempdir().unwrap();
        let (app, _) = ClientHandle::test_channels();
        let (cli, _) = ClientHandle::test_channels();
        let (phone, _) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, super::super::ClientState::local(app, true)),
                (2, local_client(cli)),
                (3, mobile_client(phone, "device")),
            ]),
            HashMap::new(),
        )
        .await;
        let status = actor
            .handle_management_agent_request(1, "managementAgent.status", &json!({}))
            .await
            .unwrap();
        assert_eq!(status["phase"], "stopped");
        assert_eq!(status["mcpConnected"], false);
        for id in [2, 3, 4] {
            assert!(actor
                .handle_management_agent_request(id, "managementAgent.status", &json!({}))
                .await
                .is_err());
        }
        assert!(actor
            .handle_management_agent_request(
                1,
                "managementAgent.start",
                &json!({"provider":"unknown"})
            )
            .await
            .is_err());
        assert!(actor
            .handle_management_agent_request(
                1,
                "managementAgent.start",
                &json!({"provider":"claude","executable":"not-an-absolute-path"})
            )
            .await
            .is_err());
        assert!(!actor.management_agent.is_active());
    }
}
