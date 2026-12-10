//! MCP can prepare an action; only a local desktop decision consumes its
//! exact Host-reviewed payload. Do not route arbitrary model commands.
use super::{client_delivery::LocalClientRole, ClientKind, ServerActor};
use crate::management_actions::{
    Decision, ManagementAction, Outcome, ResumeTarget, WorkspaceTarget,
};
use crate::management_mcp::ExtraRequest;
use crate::management_settings::{self, ReviewedChange};
use crate::terminal_host::{
    host_error::{HostError, HostResult},
    protocol::event,
};
use alera_core::runtime::DesktopSettingChange;
use serde_json::{json, Value};

fn denied() -> HostError {
    HostError::unauthorized("A live management MCP capability is required.")
}
fn action_error(_: crate::management_agent::ManagerError) -> HostError {
    HostError::state(
        "Management action is stale, unavailable, or not permitted in the current turn.",
    )
}
fn failed(message: &str) -> Outcome {
    Outcome::Failed(json!({"message":message,"applied":false}))
}
fn uncertain(message: &str) -> Outcome {
    Outcome::Uncertain(json!({"message":message,"verifyBeforeRetry":true}))
}
fn exact<'a>(value: &'a Value, key: &str) -> HostResult<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
        .ok_or_else(|| HostError::format(format!("Invalid management {key}.")))
}

impl ServerActor {
    async fn management_workspace_target(&self, id: &str) -> HostResult<WorkspaceTarget> {
        let workspace = self
            .runtime_store
            .find_workspace(id)
            .await
            .map_err(|_| HostError::state("Workspace unavailable."))?
            .ok_or_else(|| HostError::state("Registered workspace not found."))?;
        WorkspaceTarget::capture(&workspace).map_err(HostError::format)
    }

    async fn management_workspace_still_matches(&self, target: &WorkspaceTarget) -> bool {
        self.runtime_store
            .find_workspace(&target.workspace_id)
            .await
            .ok()
            .flatten()
            .is_some_and(|workspace| target.matches(&workspace))
    }

    pub(super) async fn handle_management_extra_request(
        &mut self,
        generation: &str,
        token: &str,
        request: ExtraRequest,
    ) -> HostResult<Value> {
        if !self
            .management_agent
            .authorize_mcp(generation, token, false)
        {
            return Err(denied());
        }
        let result = match request {
            ExtraRequest::SearchAgentSessions(_) => return Err(HostError::state("History search requires a deferred request with an explicit request ID.")),
            ExtraRequest::ListSettings { query, limit } => {
                let snapshot = self
                    .runtime_store
                    .desktop_shared_settings_snapshot()
                    .await
                    .map_err(|_| HostError::state("Shared settings unavailable."))?;
                management_settings::list(&snapshot, &query, limit).map_err(HostError::format)?
            }
            ExtraRequest::GetSetting { path } => {
                let snapshot = self
                    .runtime_store
                    .desktop_shared_settings_snapshot()
                    .await
                    .map_err(|_| HostError::state("Shared settings unavailable."))?;
                management_settings::get(&snapshot, &path).map_err(HostError::format)?
            }
            ExtraRequest::ProposeSettings { changes } => {
                let snapshot = self
                    .runtime_store
                    .desktop_shared_settings_snapshot()
                    .await
                    .map_err(|_| HostError::state("Shared settings unavailable."))?;
                let reviewed =
                    management_settings::review(&snapshot, &changes).map_err(HostError::format)?;
                if reviewed.is_empty() {
                    json!({"kind":"settingsUnchanged","status":"noChange","applied":false})
                } else {
                    self.management_agent
                        .propose_action(
                            generation,
                            ManagementAction::Settings { changes: reviewed },
                        )
                        .map_err(action_error)?
                }
            }
            ExtraRequest::OpenTerminal { workspace_id } => {
                let workspace = self.management_workspace_target(&workspace_id).await?;
                self.management_agent
                    .propose_action(generation, ManagementAction::OpenTerminal { workspace })
                    .map_err(action_error)?
            }
            ExtraRequest::ResumeSession {
                provider,
                account_id,
                project_id,
                workspace_id,
                profile_id,
                provider_session_id,
            } => {
                let workspace = self.management_workspace_target(&workspace_id).await?;
                if workspace.project_id != project_id {
                    return Err(HostError::format(
                        "Historical session project does not match its workspace.",
                    ));
                }
                let profile = self
                    .runtime_store
                    .find_agent_profile(&profile_id)
                    .await
                    .map_err(|_| HostError::state("Agent profile unavailable."))?
                    .ok_or_else(|| HostError::state("Configured Agent profile not found."))?;
                if profile.agent_type != provider {
                    return Err(HostError::format(
                        "Configured profile provider does not match the historical session.",
                    ));
                }
                let target = ResumeTarget {
                    workspace,
                    provider,
                    account_id,
                    provider_session_id,
                    profile_id,
                    profile_revision: profile.revision,
                    profile_name: profile.name,
                };
                self.management_agent
                    .propose_action(generation, ManagementAction::ResumeSession { target })
                    .map_err(action_error)?
            }
            ExtraRequest::ActionStatus { action_id } => self
                .management_agent
                .action_status(generation, &action_id)
                .map_err(action_error)?,
        };
        if !self.management_agent.authorize_mcp(generation, token, true) {
            return Err(denied());
        }
        Ok(result)
    }

    pub(super) async fn handle_management_action_decision(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        self.require_auth(client_id)?;
        if !self
            .clients
            .get(&client_id)
            .is_some_and(|c| c.kind == ClientKind::Local && c.local_role == LocalClientRole::App)
        {
            return Err(HostError::unauthorized(
                "Only an authenticated desktop app may decide a management action.",
            ));
        }
        self.dispatch_management_action_decision(client_id, payload).await
    }

    /// All callers must authorize an explicit human decision before entering.
    pub(super) async fn dispatch_management_action_decision(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        let obj = payload
            .as_object()
            .ok_or_else(|| HostError::format("Expected management decision object."))?;
        if obj.keys().any(|k| {
            !matches!(
                k.as_str(),
                "generation" | "turnId" | "actionId" | "approved" | "managementSessionId"
            )
        }) {
            return Err(HostError::format(
                "A decision cannot replace the reviewed action payload.",
            ));
        }
        let generation = exact(payload, "generation")?;
        let management_id = match payload.get("managementSessionId") {
            None => None,
            Some(value) => Some(
                value
                    .as_str()
                    .ok_or_else(|| HostError::format("Invalid management session ID."))?,
            ),
        };
        if !self
            .management_agent
            .matches_scope(management_id, generation)
        {
            return Err(HostError::state(
                "Management session or generation changed.",
            ));
        }
        let turn = exact(payload, "turnId")?;
        let id = exact(payload, "actionId")?;
        let approved = payload["approved"]
            .as_bool()
            .ok_or_else(|| HostError::format("Explicit approved boolean is required."))?;
        match self
            .management_agent
            .decide_action(generation, turn, id, approved)
            .map_err(action_error)?
        {
            Decision::Declined(receipt) => Ok(receipt),
            Decision::Apply(action) => {
                let outcome = self.apply_management_action(client_id, id, action).await;
                self.management_agent
                    .settle_action(generation, id, outcome)
                    .map_err(action_error)
            }
        }
    }

    async fn apply_management_action(
        &mut self,
        client_id: u64,
        id: &str,
        action: ManagementAction,
    ) -> Outcome {
        match action {
            ManagementAction::Settings { changes } => {
                self.apply_management_settings(&changes).await
            }
            ManagementAction::OpenTerminal { workspace } => {
                if !self.management_workspace_still_matches(&workspace).await {
                    return failed("Workspace changed since review; request a new proposal.");
                }
                if !self
                    .mutation_queue
                    .permits_workspace_execution(&self.runtime_store, &workspace.workspace_id, None)
                    .await
                {
                    return failed(
                        "Workspace is currently being mutated; refresh before proposing again.",
                    );
                }
                let result = if cfg!(windows) {
                    self.create_desktop_shell_terminal(client_id,&json!({"workspaceId":workspace.workspace_id,"desktopShell":"auto","ifEmpty":false})).await
                } else {
                    self.create_mobile_terminal(
                        client_id,
                        &json!({"workspaceId":workspace.workspace_id,"title":"Terminal"}),
                    )
                    .await
                };
                match result{
                    Ok(result)=>self.management_terminal_receipt(&workspace.workspace_id,&result,false),
                    Err(_)=>uncertain("Terminal creation did not return a verified receipt; inspect the workspace before retrying."),
                }
            }
            ManagementAction::ResumeSession { target } => {
                if !self
                    .management_workspace_still_matches(&target.workspace)
                    .await
                {
                    return failed("Original worktree changed since review.");
                }
                let profile = self
                    .runtime_store
                    .find_agent_profile(&target.profile_id)
                    .await
                    .ok()
                    .flatten();
                if !profile.is_some_and(|p| {
                    p.revision == target.profile_revision && p.agent_type == target.provider
                }) {
                    return failed("Agent profile changed since review; request a new proposal.");
                }
                if !self
                    .mutation_queue
                    .permits_workspace_execution(
                        &self.runtime_store,
                        &target.workspace.workspace_id,
                        None,
                    )
                    .await
                {
                    return failed("Original worktree is currently being mutated.");
                }
                let mut request = json!({"provider":target.provider,"accountId":target.account_id,
                    "projectId":target.workspace.project_id,"workspaceId":target.workspace.workspace_id,
                    "profileId":target.profile_id,"providerSessionId":target.provider_session_id});
                match self.locate_exact_agent_history(&request).await{
                    Ok(located) if located["found"]==true=>{
                        return Outcome::Applied(json!({"kind":"existingSessionTab","workspaceId":target.workspace.workspace_id,
                            "tabId":located["tabId"],"created":false,"conversationResumed":false,
                            "note":"Original native conversation already owns this tab; no duplicate was started."}));
                    }
                    Ok(located) if located["found"]==false=>{}
                    _=>return failed("Could not verify the exact original provider account, conversation and worktree."),
                }
                // Confirmations are generated only after consuming the exact
                // human-approved request; MCP cannot supply either field.
                request["confirmResume"] = json!(true);
                request["confirmProviderAccount"] = json!(true);
                request["clientMutationId"] = json!(id);
                match self.resume_exact_agent_history(client_id,&request).await{
                    Ok(result)=>self.management_terminal_receipt(&target.workspace.workspace_id,&result,true),
                    Err(_)=>uncertain("Historical launch did not return a verified receipt; inspect the original workspace before retrying."),
                }
            }
        }
    }

    async fn apply_management_settings(&mut self, changes: &[ReviewedChange]) -> Outcome {
        if changes.is_empty()
            || changes.iter().any(|c| {
                !management_settings::valid_writable_value(&c.path, &c.expected_value)
                    || !management_settings::valid_writable_value(&c.path, &c.value)
            })
        {
            return failed("Reviewed settings are invalid or no longer writable.");
        }
        let edits = changes
            .iter()
            .map(|c| DesktopSettingChange {
                path: c.path.clone(),
                expected_value: c.expected_value.clone(),
                value: c.value.clone(),
            })
            .collect::<Vec<_>>();
        let snapshot=match self.runtime_store.desktop_shared_compare_and_set_batch(&edits).await{
            Ok(snapshot)=>snapshot,
            Err(error) if error.to_string().contains("desktop_settings_revision_conflict")=>{
                return failed("Settings changed since review. No changes in this batch were applied; request a new proposal.");
            }
            Err(_)=>return uncertain("The shared settings owner did not confirm the transaction; read current settings before retrying."),
        };
        self.apply_shared_terminal_host_settings(&snapshot).await;
        self.broadcast_authenticated(event("runtimeSettingsChanged", json!({})));
        match management_settings::readback(&snapshot,changes){
            Ok(receipt)=>Outcome::Applied(receipt),
            Err(_)=>uncertain("The settings transaction returned but readback was inconsistent; refresh settings."),
        }
    }

    fn management_terminal_receipt(
        &self,
        workspace_id: &str,
        result: &Value,
        resume: bool,
    ) -> Outcome {
        let tab = &result["tab"];
        let Some(tab_id) = tab["id"].as_str() else {
            return uncertain("Host did not return a terminal tab identity.");
        };
        if tab["workspaceId"].as_str() != Some(workspace_id) {
            return uncertain("Host returned an unexpected workspace identity.");
        }
        let Some(session) = self
            .sessions
            .values()
            .find(|s| s.tab_id == tab_id && s.workspace_id == workspace_id)
        else {
            return uncertain("A tab was returned but the live Terminal session was not verified.");
        };
        if !session.running() {
            return uncertain("The new Terminal is not running; inspect the tab before retrying.");
        }
        Outcome::Applied(
            json!({"kind":if resume{"historicalTerminalStarted"}else{"terminalCreated"},
            "workspaceId":workspace_id,"tabId":tab_id,"sessionId":session.id,"running":true,
            "nativeSourceVerified":resume,"conversationResumed":false,"initialPromptSent":false,
            "note":if resume{"Exact native source verified and Terminal running; Agent conversation readiness is not yet acknowledged."}
                else{"Real Host Terminal is running; no shell command was sent."}}),
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::terminal_host::{
        client::ClientHandle,
        server::actor_test_harness::{local_client, test_actor},
    };
    use serde_json::{json, Value};
    use std::collections::HashMap;

    fn call(generation: &str, token: &str, tool: &str, arguments: Value) -> Value {
        json!({"generation":generation,"capability":token,"tool":tool,"arguments":arguments})
    }

    #[tokio::test]
    async fn settings_management_reads_and_applies_only_exact_human_approved_cas_batch() {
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
        let (generation, token) = actor.management_agent.test_capability();
        let turn = actor.management_agent.test_begin_action_turn(&generation);
        let query = call(
            &generation,
            &token,
            "alera.list_settings",
            json!({"query":"fontSize"}),
        );
        let listed = actor
            .handle_management_mcp_request(2, "managementMcp.call", &query)
            .await
            .unwrap();
        assert_eq!(listed["items"][0]["value"], 13.0);
        let changes = call(
            &generation,
            &token,
            "alera.propose_settings",
            json!({"changes":[{"path":"terminal.fontSize","value":16},{"path":"editor.tabSize","value":2}]}),
        );
        let proposal = actor
            .handle_management_mcp_request(2, "managementMcp.call", &changes)
            .await
            .unwrap();
        assert_eq!(proposal["status"], "pendingApproval");
        assert_eq!(
            actor
                .runtime_store
                .desktop_shared_setting("editor.tabSize")
                .await
                .unwrap(),
            4
        );
        let decision = json!({"generation":generation,"turnId":turn,"actionId":proposal["actionId"],"approved":true});
        assert!(actor
            .handle_management_action_decision(2, &decision)
            .await
            .is_err());
        let mut forged = decision.clone();
        forged["value"] = json!(8);
        assert!(actor
            .handle_management_action_decision(1, &forged)
            .await
            .is_err());
        let receipt = actor
            .handle_management_action_decision(1, &decision)
            .await
            .unwrap();
        assert_eq!(receipt["status"], "applied");
        assert_eq!(receipt["result"]["stored"], true);
        assert_eq!(receipt["result"]["liveUiApplied"], false);
        assert_eq!(
            actor
                .runtime_store
                .desktop_shared_setting("editor.tabSize")
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            actor
                .runtime_store
                .desktop_shared_setting("terminal.fontSize")
                .await
                .unwrap()
                .as_f64(),
            Some(16.0)
        );
        assert!(actor
            .handle_management_action_decision(1, &decision)
            .await
            .is_err());
        let status = actor
            .handle_management_mcp_request(
                2,
                "managementMcp.call",
                &call(
                    &generation,
                    &token,
                    "alera.get_action_status",
                    json!({"actionId":proposal["actionId"]}),
                ),
            )
            .await
            .unwrap();
        assert_eq!(status["status"], "applied");
    }

    #[tokio::test]
    async fn settings_management_conflict_never_partially_applies_reviewed_batch() {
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
        let (generation, token) = actor.management_agent.test_capability();
        let turn = actor.management_agent.test_begin_action_turn(&generation);
        let proposal=actor.handle_management_mcp_request(2,"managementMcp.call",&call(&generation,&token,"alera.propose_settings",json!({"changes":[{"path":"editor.tabSize","value":2},{"path":"terminal.fontSize","value":16}]}))).await.unwrap();
        actor
            .runtime_store
            .desktop_shared_compare_and_set("editor.tabSize", &json!(4), &json!(8))
            .await
            .unwrap();
        let receipt=actor.handle_management_action_decision(1,&json!({"generation":generation,"turnId":turn,"actionId":proposal["actionId"],"approved":true})).await.unwrap();
        assert_eq!(receipt["status"], "failed");
        assert_eq!(
            actor
                .runtime_store
                .desktop_shared_setting("editor.tabSize")
                .await
                .unwrap(),
            8
        );
        assert_eq!(
            actor
                .runtime_store
                .desktop_shared_setting("terminal.fontSize")
                .await
                .unwrap()
                .as_f64(),
            Some(13.0)
        );
    }
}
