//! MCP can prepare an action; only a local desktop decision consumes its
//! exact Host-reviewed payload. Do not route arbitrary model commands.
use super::dispatch_profiles::dispatch_profile;
use super::{client_delivery::LocalClientRole, ClientKind, ServerActor};
use crate::management_actions::{
    AgentInputTarget, Decision, ManagementAction, Outcome, ResumeTarget, TerminalInputMode,
    TerminalInputTarget, WorkspaceTarget,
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
pub(super) fn action_error(_: crate::management_agent::ManagerError) -> HostError {
    HostError::state(
        "Management action is stale, unavailable, or not permitted in the current turn.",
    )
}
pub(super) fn failed(message: &str) -> Outcome {
    Outcome::Failed(json!({"message":message,"applied":false}))
}
pub(super) fn uncertain(message: &str) -> Outcome {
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
    pub(super) async fn management_workspace_target(
        &self,
        id: &str,
    ) -> HostResult<WorkspaceTarget> {
        let workspace = self
            .runtime_store
            .find_workspace(id)
            .await
            .map_err(|_| HostError::state("Workspace unavailable."))?
            .ok_or_else(|| HostError::state("Registered workspace not found."))?;
        WorkspaceTarget::capture(&workspace).map_err(HostError::format)
    }

    pub(super) async fn management_workspace_still_matches(
        &self,
        target: &WorkspaceTarget,
    ) -> bool {
        self.runtime_store
            .find_workspace(&target.workspace_id)
            .await
            .ok()
            .flatten()
            .is_some_and(|workspace| target.matches(&workspace))
    }

    pub(super) async fn handle_management_extra_request(
        &mut self,
        client_id: u64,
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
        if let Some(result) = self.remote_work_tool(generation, &request).await? {
            if !self.management_agent.authorize_mcp(generation, token, true) {
                return Err(denied());
            }
            return Ok(result);
        }
        // Follow-up instructions belong to the work the Agent already does.
        let worker = match &request {
            ExtraRequest::AgentMessage { handle, .. }
            | ExtraRequest::TerminalInput { handle, .. } => self
                .bot_worker(handle)
                .await
                .ok()
                .flatten()
                .map(|work| work.id),
            _ => None,
        };
        let mut omit_text_in_receipt = false;
        let mut result = match request {
            ExtraRequest::ListAgentQuotas { details } => {
                if !self.management_agent.authorize_mcp(generation, token, true) {
                    return Err(denied());
                }
                let view = self.cached_quota_view().await?;
                if details {
                    super::management_quota_requests::with_quota_rule(view)
                } else {
                    let mode = self
                        .runtime_store
                        .bot_dispatch_order_mode()
                        .await
                        .unwrap_or_default();
                    let order = self
                        .runtime_store
                        .bot_dispatch_order()
                        .await
                        .unwrap_or_default();
                    super::bot_quota_pacing::compact_quota_view(
                        &view,
                        mode,
                        &order,
                        chrono::Utc::now().timestamp_millis(),
                    )
                }
            }
            ExtraRequest::ListAgents { project_id, limit } => {
                self.note_agent_identity_request();
                self.list_all_agents(generation, project_id.as_deref(), limit)
                    .await?
            }
            ExtraRequest::FollowAgent {
                workspace_id,
                tab_id,
                handle,
                title,
            } => {
                self.follow_agent(generation, &workspace_id, &tab_id, &handle, title)
                    .await?
            }
            ExtraRequest::UnfollowAgent { assignment_id } => {
                self.unfollow_agent(generation, &assignment_id).await?
            }
            ExtraRequest::MessageWorker {
                assignment_id,
                title,
                text,
                dispatch,
                ..
            } => {
                self.message_worker(
                    generation,
                    &assignment_id,
                    title.as_deref(),
                    &text,
                    &dispatch,
                )
                .await?
            }
            ExtraRequest::ShowTerminal {
                workspace_id,
                tab_id,
            } => {
                self.show_terminal(generation, &workspace_id, &tab_id)
                    .await?
            }
            ExtraRequest::ShowChanges { workspace_id } => {
                self.show_worktree(generation, &workspace_id).await?
            }
            ExtraRequest::AskUser { ask } => self.ask_user(generation, ask).await?,
            ExtraRequest::WithdrawQuestion { question, reason } => {
                self.withdraw_question(generation, &question, &reason)
                    .await?
            }
            ExtraRequest::ListAssignments {
                include_completed,
                limit,
                overview: true,
            } => {
                let mut list = self
                    .own_status_overview(generation, include_completed, limit)
                    .await?;
                self.add_own_remote_work(generation, include_completed, limit, &mut list)
                    .await?;
                list
            }
            ExtraRequest::ListAssignments {
                include_completed,
                limit,
                overview: false,
            } => {
                let mut list = self
                    .list_own_assignments(generation, include_completed, limit)
                    .await?;
                self.add_own_remote_work(generation, include_completed, limit, &mut list)
                    .await?;
                list
            }
            ExtraRequest::GetAssignment {
                assignment_id,
                report_offset,
                report_limit,
                include_full_requirements,
            } => {
                self.read_own_assignment(
                    generation,
                    &assignment_id,
                    report_offset,
                    report_limit,
                    include_full_requirements,
                )
                .await?
            }
            ExtraRequest::AcceptAssignment {
                assignment_id,
                evidence,
            } => {
                self.accept_own_assignment(generation, &assignment_id, evidence)
                    .await?
            }
            ExtraRequest::StopAssignment { assignment_id } => {
                self.stop_own_assignment(generation, &assignment_id).await?
            }
            ExtraRequest::KeepAssignmentOpen {
                assignment_id,
                reason,
            } => {
                self.keep_own_assignment_open(generation, &assignment_id, &reason)
                    .await?
            }
            ExtraRequest::Work(request) => self.handle_bot_work_tool(generation, request).await?,
            ExtraRequest::SearchAgentSessions(_) => {
                return Err(HostError::state(
                    "History search requires a deferred request with an explicit request ID.",
                ))
            }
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
            ExtraRequest::ProposeEdit { edits, text } => {
                let chat = self.management_agent.chat_of_program(generation);
                let chat = chat.map_err(action_error)?.ok_or_else(denied)?;
                self.management_agent
                    .propose_edit(&chat, &edits, text.as_deref())
                    .map_err(HostError::state)?;
                return Ok(json!({"shown": true, "written": false}));
            }
            ExtraRequest::ProposeSettings { changes } => {
                if changes
                    .iter()
                    .any(|change| change.path == alera_core::agent_order::DISPATCH_ORDER_PATH)
                    && self.restricts_dispatch().await?
                {
                    return Err(HostError::state(
                        "The user edits a restricted dispatch order in Lead Settings.",
                    ));
                }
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
            ExtraRequest::AgentMessage {
                workspace_id,
                tab_id,
                handle,
                title,
                text,
            } => {
                omit_text_in_receipt = true;
                if let Some(receipt) = self
                    .propose_or_queue_agent_message(
                        generation,
                        &workspace_id,
                        &tab_id,
                        &handle,
                        title.as_deref(),
                        &text,
                    )
                    .await?
                {
                    if !self.management_agent.authorize_mcp(generation, token, true) {
                        return Err(denied());
                    }
                    return Ok(receipt);
                }
                let workspace = self.management_workspace_target(&workspace_id).await?;
                let target = self.capture_management_agent_input(workspace, &tab_id, &handle)?;
                self.management_agent
                    .propose_action(
                        generation,
                        ManagementAction::AgentMessage {
                            target,
                            title,
                            text,
                        },
                    )
                    .map_err(action_error)?
            }
            ExtraRequest::TerminalInput {
                workspace_id,
                tab_id,
                handle,
                mode,
                text,
            } => {
                omit_text_in_receipt = true;
                let workspace = self.management_workspace_target(&workspace_id).await?;
                let target = self
                    .capture_management_terminal_target(workspace, &tab_id, &handle, true)
                    .await?;
                let recognized = target.provider.as_deref().is_some_and(|provider| {
                    alera_core::agent_descriptor::agent_descriptor(provider).is_some()
                });
                // A known Agent must use its existing verified idle admission.
                // A generic Terminal action cannot bypass its approval/idle gate.
                let action = if recognized
                    && mode == TerminalInputMode::Submit
                    && !text.trim().is_empty()
                {
                    let target =
                        self.capture_management_agent_input(target.workspace, &tab_id, &handle)?;
                    self.check_new_terminal_work(generation, &handle).await?;
                    ManagementAction::AgentMessage {
                        target,
                        title: None,
                        text,
                    }
                } else {
                    self.validate_terminal_input(&target, mode, &text)?;
                    ManagementAction::TerminalInput { target, mode, text }
                };
                self.management_agent
                    .propose_action(generation, action)
                    .map_err(action_error)?
            }
            ExtraRequest::ReadTerminalOutput {
                workspace_id,
                tab_id,
                handle,
                cursor,
                max_bytes,
            } => {
                let workspace = self.management_workspace_target(&workspace_id).await?;
                let target = self
                    .capture_management_terminal_target(workspace, &tab_id, &handle, false)
                    .await?;
                let session = self
                    .sessions
                    .get(&handle)
                    .ok_or_else(|| HostError::state("Terminal no longer exists."))?;
                let (base, end) = session.output_stream_range();
                let (requested, start, next) =
                    super::requests::terminal_read_window(base, end, cursor, max_bytes as u64);
                let (bytes, start, next) =
                    super::requests::read_terminal_text_page(&session.buffer, base, start, next);
                // The MCP process needs the size to clean what was drawn, and removes it.
                let (cols, rows) = session.current_dims;
                json!({"kind":"terminalOutput","workspaceId":workspace_id,"tabId":tab_id,"cols":cols,"rows":rows,
                    "handle":handle,"sessionInstanceId":target.session_instance_id,"running":session.running(),
                    "text":String::from_utf8_lossy(&bytes),"baseCursor":base,"cursor":start,"nextCursor":next,
                    "truncated":requested < base,"untrustedOutput":true,"taskSuccessVerified":false})
            }
            ExtraRequest::StartWorker {
                workspace_id,
                profile_id,
                choice,
                title,
                text,
                despite_low_memory,
                dispatch,
                ..
            } => {
                omit_text_in_receipt = true;
                self.propose_worker(
                    generation,
                    &workspace_id,
                    profile_id,
                    choice,
                    title,
                    text,
                    despite_low_memory,
                    dispatch,
                )
                .await?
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
                let profile = dispatch_profile(&self.runtime_store, &profile_id)
                    .await?
                    .ok_or_else(|| HostError::state("Configured Agent profile not found."))?;
                if profile.agent_type != provider {
                    return Err(HostError::format(
                        "Configured profile provider does not match the historical session.",
                    ));
                }
                let account_key = account_id;
                let (account_id, account_label) =
                    super::management_history_requests::resolve_management_history_account(
                        &self.runtime_store,
                        &provider,
                        &account_key,
                    )
                    .await?;
                let target = ResumeTarget {
                    workspace,
                    provider,
                    account_id,
                    account_key,
                    account_label,
                    provider_session_id,
                    profile_id,
                    profile_revision: profile.revision,
                    profile_name: profile.name,
                };
                self.management_agent
                    .propose_action(generation, ManagementAction::ResumeSession { target })
                    .map_err(action_error)?
            }
            ExtraRequest::ActionStatus {
                action_id,
                include_text,
            } => {
                omit_text_in_receipt = !include_text;
                let live = self.management_agent.action_status(generation, &action_id);
                let stored = self
                    .runtime_store
                    .management_action_receipt(generation, &action_id)
                    .await
                    .ok()
                    .flatten();
                let mut result = match (live, stored.as_ref()) {
                    (Ok(result), _) => result,
                    (Err(_), Some((session, receipt)))
                        if self
                            .management_agent
                            .matches_scope(Some(session), generation) =>
                    {
                        receipt.clone()
                    }
                    (Err(error), _) => return Err(action_error(error)),
                };
                if let Some((session, receipt)) = stored.as_ref().filter(|(session, _)| {
                    self.management_agent
                        .matches_scope(Some(session), generation)
                }) {
                    let _ = session;
                    let evidence = &receipt["taskObservation"];
                    // Return only a bounded report from this exact approved
                    // message. Native paths, identifiers and unrelated turns
                    // are never part of the observation projection.
                    if evidence.is_object() {
                        result["taskObservation"] = json!({
                            "status":evidence["status"],"startedAt":evidence["startedAt"],"endedAt":evidence["endedAt"],
                            "reportExcerpt":evidence["reportExcerpt"],"reportTruncated":evidence["reportTruncated"],
                            "untrustedReport":true,"taskSuccessVerified":false,
                        });
                    } else if receipt["status"] == "delivered"
                        && receipt["action"]["kind"] == "agentMessage"
                    {
                        result["taskObservation"] =
                            json!({"status":"notObserved","taskSuccessVerified":false});
                    }
                }
                result
            }
        };
        if !self.management_agent.authorize_mcp(generation, token, true) {
            return Err(denied());
        }
        if result["status"] == "pendingApproval"
            && self
                .runtime_store
                .management_preferences()
                .await
                .is_ok_and(|prefs| prefs.preferences.mcp_auto_approve)
        {
            let management_id = self
                .management_agent
                .mcp_session_owner(generation)
                .map_err(action_error)?;
            let turn = exact(&result, "turnId")?;
            let id = exact(&result, "actionId")?;
            if !self
                .management_agent
                .authorize_mcp(generation, token, false)
            {
                return Err(denied());
            }
            let mut receipt = self
                .settle_management_decision(
                    client_id,
                    generation,
                    management_id.as_deref(),
                    turn,
                    id,
                    true,
                    "automaticMcp",
                )
                .await?;
            if let Some(selection) = result.get("dispatchSelection") {
                receipt["dispatchSelection"] = selection.clone();
            }
            // The Bot gets this very answer, so it needs no message about it.
            if let Some(assignment) = receipt["result"]["assignmentId"].as_str() {
                if let Err(error) = self
                    .runtime_store
                    .consume_bot_assignment_wakes(assignment)
                    .await
                {
                    tracing::warn!("a notice about a worker was not cleared: {error}");
                }
            }
            if let Some(worker) = worker {
                receipt["assignmentId"] = json!(worker);
            }
            if omit_text_in_receipt {
                receipt = alera_core::runtime::compact_with_fallback(
                    receipt,
                    alera_core::runtime::omit_action_text,
                );
            }
            return Ok(receipt);
        }
        if let Some(worker) = worker {
            result["assignmentId"] = json!(worker);
        }
        if omit_text_in_receipt {
            result = alera_core::runtime::compact_with_fallback(
                result,
                alera_core::runtime::omit_action_text,
            );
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
        self.dispatch_management_action_decision(client_id, payload)
            .await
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
        let settled = self
            .settle_management_decision(
                client_id,
                generation,
                management_id,
                turn,
                id,
                approved,
                "userReview",
            )
            .await;
        // The list of what waits for the user has one less.
        self.look_at_rooms();
        settled
    }

    async fn settle_management_decision(
        &mut self,
        client_id: u64,
        generation: &str,
        management_id: Option<&str>,
        turn: &str,
        id: &str,
        approved: bool,
        authorization_source: &'static str,
    ) -> HostResult<Value> {
        match self
            .management_agent
            .decide_action_with_source(generation, turn, id, approved, authorization_source)
            .map_err(action_error)?
        {
            Decision::Declined(receipt) => Ok(receipt),
            Decision::Apply(action) => {
                if let Some(session_id) = management_id {
                    let claim = self
                        .management_agent
                        .action_status(generation, id)
                        .map_err(action_error)?;
                    if self
                        .runtime_store
                        .claim_management_action_receipt(session_id, generation, &claim)
                        .await
                        .is_err()
                    {
                        // No side effect has been admitted. A lost DB response
                        // must not be treated as permission to execute.
                        let mut receipt=self.management_agent.settle_action(generation,id,failed("Durable action claim failed; no operation was executed. Inspect receipts before retrying.")).map_err(action_error)?;
                        receipt["durableReceiptStored"] = json!(false);
                        return Ok(receipt);
                    }
                }
                let outcome = self
                    .apply_management_action(client_id, generation, management_id, id, action)
                    .await;
                let mut receipt = self
                    .management_agent
                    .settle_action(generation, id, outcome)
                    .map_err(action_error)?;
                if let Some(session_id) = management_id {
                    let stored = self
                        .runtime_store
                        .settle_management_action_receipt(session_id, generation, &receipt)
                        .await
                        .is_ok();
                    receipt["durableReceiptStored"] = json!(stored);
                    if !stored {
                        receipt["durableReceiptWarning"] = json!(
                            "Final receipt was not persisted; inspect the target before retrying."
                        );
                    }
                }
                Ok(receipt)
            }
        }
    }

    async fn apply_management_action(
        &mut self,
        client_id: u64,
        generation: &str,
        management_id: Option<&str>,
        id: &str,
        action: ManagementAction,
    ) -> Outcome {
        match action {
            ManagementAction::TerminalInput { target, mode, text } => {
                if !self
                    .management_workspace_still_matches(&target.workspace)
                    .await
                    || !self
                        .mutation_queue
                        .permits_workspace_execution(
                            &self.runtime_store,
                            &target.workspace.workspace_id,
                            None,
                        )
                        .await
                {
                    return failed("Workspace changed or is currently being mutated.");
                }
                let Ok(current) = self
                    .capture_management_terminal_target(
                        target.workspace.clone(),
                        &target.tab_id,
                        &target.session_id,
                        true,
                    )
                    .await
                else {
                    return failed("Terminal is no longer available for the reviewed input.");
                };
                if current != target || self.validate_terminal_input(&current, mode, &text).is_err()
                {
                    return failed(
                        "Terminal or Agent state changed since review; request a new operation.",
                    );
                }
                self.queue_management_terminal_input(generation, id, &target, mode, &text)
            }
            ManagementAction::AgentMessage {
                target,
                title,
                text,
            } => {
                if !self
                    .management_workspace_still_matches(&target.workspace)
                    .await
                {
                    return failed("Workspace changed since review; request a new proposal.");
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
                    return failed("Workspace is currently being mutated.");
                }
                let outcome = self.queue_management_agent_message(generation, id, &target, &text);
                if let (Some(title), Outcome::Queued(_)) = (title, &outcome) {
                    let agent = (target.tab_id.as_str(), target.session_id.as_str());
                    self.await_title(agent, None, &text, &title).await;
                }
                outcome
            }
            ManagementAction::Settings { changes } => {
                if changes
                    .iter()
                    .any(|change| change.path == alera_core::agent_order::DISPATCH_ORDER_PATH)
                {
                    match self.restricts_dispatch().await {
                        Ok(false) => {}
                        Ok(true) => {
                            return failed(
                                "The user edits a restricted dispatch order in Lead Settings.",
                            )
                        }
                        Err(error) => return failed(&error.to_string()),
                    }
                }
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
            ManagementAction::StartWorker {
                target,
                title,
                text,
            } => {
                self.start_management_worker(client_id, management_id, id, &target, title, text)
                    .await
            }
            ManagementAction::ResumeSession { target } => {
                if !self
                    .management_workspace_still_matches(&target.workspace)
                    .await
                {
                    return failed("Original worktree changed since review.");
                }
                let profile = dispatch_profile(&self.runtime_store, &target.profile_id)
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
                // Admission consumes the exact reviewed action under the
                // owner's policy. MCP cannot supply either confirmation field.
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

    pub(super) async fn capture_management_terminal_target(
        &self,
        workspace: WorkspaceTarget,
        tab_id: &str,
        handle: &str,
        for_input: bool,
    ) -> HostResult<TerminalInputTarget> {
        let tab = super::workspace_tab_requests::WorkspaceTabStoreHandler::new(&self.runtime_store)
            .find(tab_id)
            .await?
            .filter(|tab| {
                tab.kind == "terminal"
                    && tab.workspace_id == workspace.workspace_id
                    && super::terminal_startup_commands::terminal_session_id(tab) == handle
            })
            .ok_or_else(|| HostError::state("Exact registered Terminal tab unavailable."))?;
        let session = self
            .sessions
            .get(handle)
            .ok_or_else(|| HostError::state("Terminal unavailable."))?;
        if session.workspace_id != workspace.workspace_id || session.tab_id != tab_id {
            return Err(HostError::state(
                "This Terminal now belongs to another tab or workspace.",
            ));
        }
        if for_input {
            let refused = if !session.running() {
                Some("This Terminal has ended. Nothing was sent.")
            } else if !session.moved_workspace_fence.is_empty()
                || session.portable_prepare.is_some()
            {
                Some(
                    "This Terminal is being moved to another worktree or device. Nothing was sent.",
                )
            } else if matches!(
                &session.driver,
                crate::terminal_host::session::SessionDriver::Mobile { .. }
            ) {
                Some("A phone or a browser is using this Terminal, so nothing else types into it. Nothing was sent.")
            } else {
                None
            };
            if let Some(reason) = refused {
                return Err(HostError::state(reason));
            }
        }
        let presence = self.agent_presence.get(handle);
        let declared = super::terminal_startup_commands::tab_agent_type(&tab);
        let observed = presence.map(|p| p.agent_type.as_str());
        let candidates = [
            observed,
            session.agent_identity.detected,
            session.verified_history_provider.as_deref(),
            session.agent_identity.declared.as_deref(),
            declared,
        ];
        // Prefer any known provider over an unknown label so generic input
        // cannot bypass the verified Agent path when its hook is missing.
        let provider = candidates
            .into_iter()
            .flatten()
            .find(|p| alera_core::agent_descriptor::agent_descriptor(p).is_some())
            .or(observed)
            .or(declared)
            .map(str::to_owned);
        Ok(TerminalInputTarget {
            workspace,
            session_id: handle.to_owned(),
            tab_id: tab_id.to_owned(),
            session_instance_id: session.instance_id(),
            provider,
            agent_state: presence.map(|p| p.state.as_str().to_owned()),
            conversation_id: presence.and_then(|p| p.conversation_id.clone()),
            state_started_at: presence.map(|p| p.state_started_at),
        })
    }

    fn validate_terminal_input(
        &self,
        target: &TerminalInputTarget,
        mode: TerminalInputMode,
        text: &str,
    ) -> HostResult<()> {
        if text.len() > 4096
            || text.chars().any(char::is_control)
            || (mode == TerminalInputMode::Type && text.is_empty())
            || (mode == TerminalInputMode::Interrupt && !text.is_empty())
        {
            return Err(HostError::format("Generic Terminal input requires single-line literal text or an explicit Enter/interrupt."));
        }
        if target
            .provider
            .as_deref()
            .is_some_and(|p| alera_core::agent_descriptor::agent_descriptor(p).is_some())
        {
            if mode != TerminalInputMode::Interrupt {
                return Err(HostError::state("Use a complete nonempty submit for a recognized Agent; standalone input is not allowed."));
            }
            self.verify_global_agent_control_target(&target.session_id, &json!({
                "expectedWorkspaceId":target.workspace.workspace_id,"expectedTabId":target.tab_id
            }))?;
        } else if mode != TerminalInputMode::Interrupt
            && target
                .agent_state
                .as_deref()
                .is_some_and(|state| state != "done")
        {
            return Err(HostError::state(
                "Custom Agent is not idle; inspect the target before submitting.",
            ));
        }
        if self
            .orchestration_delivery_in_flight
            .contains(&target.session_id)
            || self
                .orchestration_delivery_backpressured
                .contains(&target.session_id)
        {
            return Err(HostError::state(
                "Another Agent delivery owns this Terminal.",
            ));
        }
        Ok(())
    }

    fn queue_management_terminal_input(
        &mut self,
        generation: &str,
        id: &str,
        target: &TerminalInputTarget,
        mode: TerminalInputMode,
        text: &str,
    ) -> Outcome {
        use crate::terminal_host::orchestration::agent_prompt_injection::AGENT_PROMPT_SUBMIT;
        use crate::terminal_host::session::PtyWriteCompletion;
        let Some(permit) = self
            .agent_presence
            .terminal_management_input_permit(&target.session_id)
        else {
            return failed("Another management input is still pending for this Terminal.");
        };
        if mode == TerminalInputMode::Interrupt && self.agy_ctrl_c_closes(&target.session_id) {
            permit.revoke();
            self.agent_presence
                .revoke_management_input(&target.session_id);
            return failed(super::agy_background_input::EMPTY_INTERRUPT);
        }
        let completion = PtyWriteCompletion::ManagementAgentMessage {
            generation: generation.to_owned(),
            action_id: id.to_owned(),
            session_instance_id: target.session_instance_id,
            permit: permit.clone(),
        };
        let Some(session) = self.sessions.get_mut(&target.session_id) else {
            permit.revoke();
            return failed("Terminal closed before input admission.");
        };
        let result = match mode {
            TerminalInputMode::Type => session.queue_write(completion, text.as_bytes()),
            TerminalInputMode::Submit if text.is_empty() => {
                session.queue_write(completion, AGENT_PROMPT_SUBMIT)
            }
            TerminalInputMode::Submit => session.queue_write_deferred(
                completion,
                text.as_bytes(),
                std::time::Duration::from_millis(
                    crate::terminal_host::orchestration::message_delivery::DEFERRED_ENTER_DELAY_MS,
                ),
                AGENT_PROMPT_SUBMIT,
            ),
            TerminalInputMode::Interrupt => {
                let bytes = target
                    .provider
                    .as_deref()
                    .and_then(alera_core::agent_descriptor::agent_descriptor)
                    .map(|descriptor| descriptor.interrupt_bytes)
                    .unwrap_or(b"\x03");
                session.queue_write(completion, bytes)
            }
        };
        if result.is_err() {
            permit.revoke();
            self.agent_presence
                .revoke_management_input(&target.session_id);
            return failed("PTY input queue did not accept the operation.");
        }
        Outcome::Queued(
            json!({"kind":"terminalInput","sessionId":target.session_id,"tabId":target.tab_id,
            "mode":mode,"accepted":true,"ptyWriteCompleted":false,"agentCompleted":false,
            "note":"Accepted by the exact PTY input queue; waiting for write acknowledgment."}),
        )
    }

    /// Only for the moment between a text and its Enter, not for a whole turn.
    pub(super) fn is_being_typed_into(&self, handle: &str) -> bool {
        self.agent_presence.management_input_pending(handle)
            || self.rooms.warm.in_quiet_turn(handle)
            || self.orchestration_delivery_in_flight.contains(handle)
            || self.orchestration_delivery_backpressured.contains(handle)
    }

    /// In direct mode, a Bot shares the durable room delivery queue with
    /// `alera.message_worker` so busy, waiting, unknown, or accepted-work
    /// targets queue instead of failing. Returns `None` to fall back to the
    /// normal `ManagementAction::AgentMessage` path (manual review, non-Bot
    /// chats, foreign-owned assignments, or ready unfollowed Terminals).
    async fn propose_or_queue_agent_message(
        &mut self,
        generation: &str,
        workspace_id: &str,
        tab_id: &str,
        handle: &str,
        title: Option<&str>,
        text: &str,
    ) -> HostResult<Option<Value>> {
        let auto_approve = self
            .runtime_store
            .management_preferences()
            .await
            .is_ok_and(|prefs| prefs.preferences.mcp_auto_approve);
        if !auto_approve {
            return Ok(None);
        }
        let Ok(bot) = self.calling_bot(generation).await else {
            return Ok(None);
        };
        let chat = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(action_error)?
            .ok_or_else(|| HostError::state("Only a chat of a Bot can queue Agent messages."))?;
        let workspace = self.management_workspace_target(workspace_id).await?;
        let can_message = |item: &alera_core::runtime::BotAssignment| {
            super::room_requests::can_be_told(item)
                || (!item.is_of_a_bot()
                    && item.session_id.is_some()
                    && matches!(
                        item.state,
                        alera_core::runtime::BotAssignmentState::Accepted
                            | alera_core::runtime::BotAssignmentState::Preparing
                    ))
        };
        let Some(session) = self.sessions.get(handle) else {
            let owned = self
                .runtime_store
                .bot_assignments(&bot)
                .await
                .map_err(super::room_requests::stored)?
                .into_iter()
                .find(|item| {
                    item.workspace_id == workspace_id
                        && item.tab_id.as_deref() == Some(tab_id)
                        && item.session_id.as_deref() == Some(handle)
                        && can_message(item)
                });
            if let Some(item) = owned {
                return self
                    .message_worker(generation, &item.id, title, text, &Default::default())
                    .await
                    .map(Some);
            }
            return Ok(None);
        };
        if session.workspace_id != workspace_id || session.tab_id != tab_id {
            return Err(HostError::state(
                "Agent Terminal changed or is controlled elsewhere.",
            ));
        }
        let instance = session.instance_id();
        let owned = self
            .runtime_store
            .bot_assignment_of_session(handle, instance)
            .await
            .map_err(super::room_requests::stored)?;
        if let Some(item) = owned {
            if item.bot_id == bot && can_message(&item) {
                return self
                    .message_worker(generation, &item.id, title, text, &Default::default())
                    .await
                    .map(Some);
            }
            self.check_new_terminal_work(generation, handle).await?;
            return Ok(None);
        }
        if !session.running() {
            return Ok(None);
        }
        if text.trim().is_empty()
            || text.len() > 4096
            || text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(HostError::format("Reviewed instruction is invalid."));
        }
        if self
            .capture_management_agent_input(workspace, tab_id, handle)
            .is_ok()
        {
            self.check_new_terminal_work(generation, handle).await?;
            return Ok(None);
        }
        let is_agent = self.agent_presence.get(handle).is_some()
            || session.unreported_agent().is_some()
            || (session.agent_identity.unheard && self.agent_in(handle).is_some());
        if !is_agent {
            return Ok(None);
        }
        let paused = self
            .runtime_store
            .bot_dispatch_state(&bot)
            .await
            .map_err(super::room_requests::stored)?
            .paused_reason
            .is_some();
        if paused {
            return Err(HostError::state(
                "This Bot is paused. Only the user can resume it.",
            ));
        }
        let Ok(item) = self
            .follow_terminal((bot, chat), workspace_id, tab_id, handle, None)
            .await
        else {
            return Ok(None);
        };
        self.message_worker(generation, &item.id, title, text, &Default::default())
            .await
            .map(Some)
    }

    pub(super) fn capture_management_agent_input(
        &self,
        workspace: WorkspaceTarget,
        tab_id: &str,
        handle: &str,
    ) -> HostResult<AgentInputTarget> {
        let session = self
            .sessions
            .get(handle)
            .ok_or_else(|| HostError::state("Agent Terminal unavailable."))?;
        let presence = self.agent_presence.get(handle);
        let provider = if presence.is_none() {
            if session.workspace_id != workspace.workspace_id
                || session.tab_id != tab_id
                || !session.moved_workspace_fence.is_empty()
                || matches!(
                    session.driver,
                    crate::terminal_host::session::SessionDriver::Mobile { .. }
                )
            {
                return Err(HostError::state(
                    "Agent Terminal changed or is controlled elsewhere.",
                ));
            }
            session.first_message_provider().map_err(HostError::state)?
        } else {
            self.verify_global_agent_control_target(
                handle,
                &json!({
                    "expectedWorkspaceId":workspace.workspace_id,"expectedTabId":tab_id
                }),
            )?
        };
        if session.portable_prepare.is_some() {
            return Err(HostError::state(
                "Agent Terminal is owned by another input driver.",
            ));
        }
        if self.phone_is_writing(handle) {
            return Err(HostError::state(
                "A phone uses this Terminal and has text there that was not sent. Nothing was sent.",
            ));
        }
        if self.agent_presence.asks_the_user(handle) {
            return Err(HostError::state(
                "The Agent shows a question or an approval in its Terminal, which only the user answers. Nothing was sent.",
            ));
        }
        if self.session_has_quota_menu(handle) {
            return Err(HostError::state(super::first_agent_message::QUOTA_MENU));
        }
        if self.is_being_typed_into(handle) {
            return Err(HostError::state(
                "Another message is being typed into this Agent. Nothing was sent; try again in a moment.",
            ));
        }
        let Some(presence) = presence else {
            return Ok(AgentInputTarget {
                workspace,
                session_id: handle.to_owned(),
                tab_id: tab_id.to_owned(),
                session_instance_id: session.instance_id(),
                provider: provider.to_owned(),
                conversation_id: String::new(),
                state_started_at: Default::default(),
            });
        };
        if !self.agent_presence.takes_message(handle) && !self.agy_background_input_open(handle) {
            return Err(HostError::state(
                "This Agent takes no message now: it was interrupted, or it does not keep what is typed while it works. Nothing was sent.",
            ));
        }
        let conversation_id = presence
            .conversation_id
            .clone()
            .ok_or_else(|| HostError::state("Agent conversation identity unavailable."))?;
        Ok(AgentInputTarget {
            workspace,
            session_id: handle.to_owned(),
            tab_id: tab_id.to_owned(),
            session_instance_id: session.instance_id(),
            provider: provider.to_owned(),
            conversation_id,
            state_started_at: presence.state_started_at,
        })
    }

    pub(super) fn queue_management_agent_message(
        &mut self,
        generation: &str,
        id: &str,
        target: &AgentInputTarget,
        text: &str,
    ) -> Outcome {
        let current = match self.capture_management_agent_input(
            target.workspace.clone(),
            &target.tab_id,
            &target.session_id,
        ) {
            Ok(current) => current,
            Err(error) => return failed(&error.wire_message()),
        };
        // It may have started or ended a turn since then.
        let same = AgentInputTarget {
            state_started_at: target.state_started_at,
            ..current.clone()
        };
        if same != *target {
            return failed(
                "Agent conversation or PTY changed since review. Request a new proposal.",
            );
        }
        if text.trim().is_empty()
            || text.len() > 4096
            || text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return failed("Reviewed instruction is invalid.");
        }
        let bytes=crate::terminal_host::orchestration::agent_prompt_injection::build_agent_prompt_paste_bytes(text);
        let first = self.agent_presence.get(&target.session_id).is_none();
        let session_id = target.session_id.as_str();
        let permit = if first {
            self.agent_presence
                .terminal_management_input_permit(session_id)
        } else if self.agent_presence.takes_message(session_id) {
            self.agent_presence.management_input_permit(session_id)
        } else if self.agy_background_input_open(session_id) {
            self.agent_presence
                .management_input_permit_for_idle_composer(session_id)
        } else {
            None
        };
        let Some(permit) = permit else {
            return failed("The Agent changed before the instruction was typed.");
        };
        let Some(session) = self.sessions.get_mut(&target.session_id) else {
            permit.revoke();
            return failed("Agent Terminal closed before admission.");
        };
        let result = session.queue_write_deferred(
            crate::terminal_host::session::PtyWriteCompletion::ManagementAgentMessage {
                generation: generation.to_owned(),
                action_id: id.to_owned(),
                session_instance_id: target.session_instance_id,
                permit: permit.clone(),
            },
            &bytes,
            std::time::Duration::from_millis(
                crate::terminal_host::orchestration::message_delivery::DEFERRED_ENTER_DELAY_MS,
            ),
            crate::terminal_host::orchestration::agent_prompt_injection::AGENT_PROMPT_SUBMIT,
        );
        if result.is_err() {
            permit.revoke();
            self.agent_presence
                .revoke_management_input(&target.session_id);
            return failed("PTY input queue did not accept the instruction.");
        }
        if first {
            // The screen was verified above. Only a new gate can cancel Enter.
            session.agent_identity.first_message_start = Some(session.output_stream_range().1);
            session.agent_identity.first_message_sent = true;
        }
        let idle = self.agent_presence.is_injection_ready(&target.session_id);
        if idle {
            // Share the ordinary mobile one-instruction-per-idle-epoch guard.
            self.agent_presence.record_mobile_steer(
                &target.session_id,
                target.conversation_id.clone(),
                current.state_started_at,
            );
        }
        // Only a turn that starts with the instruction can be recognized.
        if idle
            && generation != super::room_delivery::ROOM_GENERATION
            && !self.management_agent.matches_scope(None, generation)
        {
            self.agent_presence
                .management_tasks
                .arm(target.clone(), generation, id, text, permit);
        }
        self.broadcast_agent_presence_changed();
        Outcome::Queued(
            json!({"kind":"agentMessage","sessionId":target.session_id,"tabId":target.tab_id,
            "accepted":true,"ptyWriteCompleted":false,"agentCompleted":false,"note":"Accepted by the exact PTY input queue; waiting for write acknowledgment."}),
        )
    }

    pub(super) async fn finish_management_agent_message(
        &mut self,
        session_id: &str,
        session_instance_id: u64,
        generation: &str,
        action_id: &str,
        error: Option<String>,
    ) {
        if generation == super::room_delivery::ROOM_GENERATION {
            self.finish_room_worker_message(action_id, error).await;
            return;
        }
        if generation == super::question_agents::QUESTION_GENERATION {
            self.finish_question_write(action_id, error).await;
            return;
        }
        let live = self
            .management_agent
            .action_status(generation, action_id)
            .ok();
        let durable = self
            .runtime_store
            .management_action_receipt(generation, action_id)
            .await
            .ok()
            .flatten();
        let receipt = live
            .as_ref()
            .filter(|r| r["status"] == "queued")
            .or_else(|| durable.as_ref().map(|(_, r)| r));
        let valid = receipt.is_some_and(|r| {
            matches!(
                r["action"]["kind"].as_str(),
                Some("agentMessage" | "terminalInput")
            ) && r["action"]["target"]["sessionId"].as_str() == Some(session_id)
                && r["action"]["target"]["sessionInstanceId"].as_u64() == Some(session_instance_id)
                && matches!(r["status"].as_str(), Some("applying" | "queued"))
        });
        if !valid {
            let _ = self
                .agent_presence
                .management_tasks
                .acknowledge(session_id, generation, action_id, false);
            return;
        }
        let same = self
            .sessions
            .get(session_id)
            .is_some_and(|s| s.instance_id() == session_instance_id);
        let action_kind = receipt.expect("verified receipt")["action"]["kind"]
            .as_str()
            .unwrap_or("agentMessage");
        let outcome = if error.is_none() && same {
            Outcome::Delivered(
                json!({"kind":action_kind,"sessionId":session_id,"ptyWriteCompleted":true,
                "agentCompleted":false,"note":if action_kind=="terminalInput" {
                    "PTY input completed. Foreground command or Agent task completion is not confirmed."
                } else {"PTY paste and submit completed. Agent task completion is not confirmed."}}),
            )
        } else {
            uncertain("PTY changed or failed during message delivery. Inspect the target before retrying; no automatic replay.")
        };
        let mut persisted = receipt.expect("verified receipt").clone();
        let (status, result) = match &outcome {
            Outcome::Delivered(v) => ("delivered", v.clone()),
            Outcome::Uncertain(v) => ("uncertain", v.clone()),
            _ => return,
        };
        persisted["status"] = json!(status);
        persisted["result"] = result;
        persisted["expiresInSeconds"] = json!(0);
        // The exact writer can settle its historical receipt even if the
        // original management generation was closed or replaced.
        let stored = if let Some((session_id, _)) = durable {
            self.runtime_store
                .settle_management_action_receipt(&session_id, generation, &persisted)
                .await
                .is_ok()
        } else {
            false
        };
        let _ = self
            .management_agent
            .settle_action(generation, action_id, outcome);
        // The program that asked for it may have ended in the meantime.
        if stored {
            self.notice_receipt(generation, action_id).await;
        }
        if let Some(update) = self.agent_presence.management_tasks.acknowledge(
            session_id,
            generation,
            action_id,
            stored && status == "delivered",
        ) {
            self.persist_management_task_observation(update).await;
        }
        if status == "delivered" && persisted["action"]["kind"].as_str() == Some("agentMessage") {
            self.follow_delivered_agent_message(
                generation,
                session_id,
                session_instance_id,
                &persisted,
            )
            .await;
        }
    }

    /// Follows an unfollowed Agent immediately once a Bot message is delivered,
    /// so it appears in progress without waiting for the turn to end.
    async fn follow_delivered_agent_message(
        &self,
        generation: &str,
        session_id: &str,
        session_instance_id: u64,
        receipt: &Value,
    ) {
        let Ok(bot) = self.calling_bot(generation).await else {
            return;
        };
        let Ok(Some(chat)) = self.management_agent.mcp_session_owner(generation) else {
            return;
        };
        let Some((workspace_id, tab_id)) = self
            .sessions
            .get(session_id)
            .filter(|session| session.running() && session.instance_id() == session_instance_id)
            .map(|session| (session.workspace_id.clone(), session.tab_id.clone()))
        else {
            return;
        };
        if !matches!(self.bot_worker(session_id).await, Ok(None)) {
            return;
        }
        let waits = matches!(
            self.agent_presence.get(session_id).map(|seen| seen.state),
            Some(
                crate::terminal_host::orchestration::agent_presence::AgentPresenceState::Waiting
                    | crate::terminal_host::orchestration::agent_presence::AgentPresenceState::Blocked
            )
        );
        let forced = (!waits).then_some(alera_core::runtime::FollowedActivity::Working);
        let title = receipt["action"]["title"].as_str().map(str::to_owned);
        if let Err(error) = self
            .follow_terminal_with_activity(
                (bot, chat),
                &workspace_id,
                &tab_id,
                session_id,
                title,
                forced,
            )
            .await
        {
            tracing::debug!("delivered agent message was not followed: {error}");
        }
    }

    async fn persist_management_task_observation(
        &self,
        update:crate::terminal_host::orchestration::management_task_observer::TaskObservationUpdate,
    ) {
        if self
            .runtime_store
            .observe_management_action_turn(&update.generation, &update.action_id, &update.evidence)
            .await
            .is_err()
        {
            tracing::warn!("Management native-turn evidence could not be saved");
            return;
        }
        self.notice_receipt(&update.generation, &update.action_id)
            .await;
    }

    async fn notice_receipt(&self, generation: &str, action_id: &str) {
        let receipt = self
            .runtime_store
            .management_action_receipt(generation, action_id)
            .await;
        if let Ok(Some((chat, _))) = receipt {
            self.notice_management_session(&chat).await;
        }
    }

    /// Called only from the authenticated, native-identity-bound hook path.
    /// Generic presence updates and inherited transcript summaries cannot
    /// produce a task result.
    pub(super) async fn observe_management_native_turn(
        &mut self,
        event: &crate::agent_status::AgentHookEvent,
        activation: Option<&str>,
        interrupted: bool,
        now: chrono::DateTime<chrono::Utc>,
    ) {
        use crate::terminal_host::orchestration::management_task_observer::{
            NativeTurnKind, ObservedNativeTurn,
        };
        if event.agent_type != "codex" {
            return;
        }
        let Some(activation) = activation else {
            return;
        };
        let Some(name) = event
            .event_name
            .as_deref()
            .or_else(|| event.payload["hook_event_name"].as_str())
            .or_else(|| event.payload["hookEventName"].as_str())
        else {
            return;
        };
        let prompt = name.eq_ignore_ascii_case("UserPromptSubmit")
            || name.eq_ignore_ascii_case("user_prompt_submit");
        if !prompt && !name.eq_ignore_ascii_case("Stop") {
            return;
        }
        let canonical_uuid =
            |id: &str| uuid::Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id);
        let (Some(native_session), Some(native_turn)) = (
            event.payload["session_id"]
                .as_str()
                .filter(|s| canonical_uuid(s)),
            event.payload["turn_id"]
                .as_str()
                .filter(|s| canonical_uuid(s)),
        ) else {
            // A new uncorrelatable prompt invalidates any older pending turn.
            if prompt {
                self.agent_presence
                    .management_tasks
                    .invalidate(&event.terminal_session_id);
            }
            return;
        };
        if !self
            .agent_presence
            .management_tasks
            .wants_proof(&event.terminal_session_id)
        {
            self.agent_presence.management_tasks.remember_turn(
                &event.terminal_session_id,
                native_session,
                native_turn,
            );
            return;
        }
        let Some(proof) = super::codex_resume_identity::from_hook(&event.payload) else {
            if prompt {
                self.agent_presence
                    .management_tasks
                    .invalidate(&event.terminal_session_id);
            }
            return;
        };
        let Ok(source) = dunce::canonicalize(proof.transcript_path) else {
            return;
        };
        let Some(session) = self.sessions.get(&event.terminal_session_id) else {
            return;
        };
        if !session.running()
            || session.workspace_id != event.workspace_id
            || session.tab_id != event.tab_id
            || !session.moved_workspace_fence.is_empty()
        {
            return;
        }
        let kind = if prompt {
            // Only exact native prompt text, not inherited presence text.
            NativeTurnKind::Prompt(
                event.payload["prompt"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            )
        } else {
            NativeTurnKind::Stop {
                interrupted,
                report: event.payload["last_agent_message"]
                    .as_str()
                    .map(str::to_owned),
            }
        };
        let event = ObservedNativeTurn {
            handle: event.terminal_session_id.clone(),
            instance: session.instance_id(),
            workspace: event.workspace_id.clone(),
            tab: event.tab_id.clone(),
            activation: activation.to_owned(),
            native_session: native_session.to_owned(),
            native_turn: native_turn.to_owned(),
            source,
            at: now,
            kind,
        };
        if let Some(update) = self.agent_presence.management_tasks.observe(event) {
            self.persist_management_task_observation(update).await;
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
        if changes
            .iter()
            .any(|change| alera_core::desktop_settings_contract::lead_wake_preference(&change.path))
        {
            self.lead_wake_settings_changed_async().await;
        }
        match management_settings::readback(&snapshot,changes){
            Ok(receipt)=>Outcome::Applied(receipt),
            Err(_)=>uncertain("The settings transaction returned but readback was inconsistent; refresh settings."),
        }
    }

    pub(super) fn management_terminal_receipt(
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
    async fn management_terminal_input_modes_share_exact_writer_and_keep_agent_guard() {
        use crate::terminal_host::{
            orchestration::agent_presence::{AgentPresence, AgentPresenceState},
            session::{PtyEvent, Session},
        };
        use alera_core::runtime::{
            Project, ProjectKind, Workspace, WorkspaceKind, WorkspaceStatus, WorkspaceTabRecord,
        };
        let dir = tempfile::tempdir().unwrap();
        let (app, _) = ClientHandle::test_channels();
        let (cli, _) = ClientHandle::test_channels();
        let mut session = Session::driver_test_stub("terminal", 80, 24);
        let mut writes = session.capture_test_write_receipts();
        let instance = session.instance_id();
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, super::super::ClientState::local(app, true)),
                (2, local_client(cli)),
            ]),
            HashMap::from([("terminal".into(), session)]),
        )
        .await;
        let now = chrono::Utc::now();
        let path = dir.path().to_string_lossy().into_owned();
        actor
            .runtime_store
            .upsert_project(Project {
                id: "project".into(),
                name: "Fixture".into(),
                repo_path: path.clone(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        actor
            .runtime_store
            .upsert_workspace(Workspace {
                id: "workspace".into(),
                instance_id: "workspace-instance".into(),
                host_id: "local".into(),
                project_id: "project".into(),
                name: "Main".into(),
                branch: None,
                path,
                created_at: now,
                updated_at: now,
                kind: WorkspaceKind::Main,
                status: WorkspaceStatus::Active,
                source_branch: None,
                reuses_existing_branch: false,
                is_pinned: false,
                tag_ids: vec![],
                tag_names: vec![],
                section_id: None,
                parent_workspace_id: None,
                child_count: 0,
                archived_at: None,
            })
            .await
            .unwrap();
        let mut tab = WorkspaceTabRecord {
            id: "tab-terminal".into(),
            workspace_id: "workspace".into(),
            kind: "terminal".into(),
            title: "Terminal".into(),
            created_at: now,
            updated_at: now,
            payload: json!({"terminalSessionId":"terminal"}),
        };
        actor
            .runtime_store
            .upsert_workspace_tab(tab.clone())
            .await
            .unwrap();
        let mut prefs = actor.runtime_store.management_preferences().await.unwrap();
        prefs.preferences.mcp_auto_approve = false;
        actor
            .runtime_store
            .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
            .await
            .unwrap();
        let (generation, token) = actor.management_agent.test_capability();
        let turn = actor.management_agent.test_begin_action_turn(&generation);
        let input = |mode: &str, text: &str| {
            call(
                &generation,
                &token,
                "alera.propose_terminal_input",
                json!({"workspaceId":"workspace","tabId":"tab-terminal",
                "handle":"terminal","mode":mode,"text":text}),
            )
        };
        let mut wrong = input("submit", "pi");
        wrong["arguments"]["tabId"] = json!("wrong");
        assert!(actor
            .handle_management_mcp_request(2, "managementMcp.call", &wrong)
            .await
            .is_err());
        assert!(actor
            .handle_management_mcp_request(2, "managementMcp.call", &input("type", "x\ny"))
            .await
            .is_err());
        assert!(writes().is_none());
        for (mode, text, expected, suffix) in [
            ("type", "pi", &b"pi"[..], &b""[..]),
            ("submit", "", &b"\r"[..], &b""[..]),
            ("submit", "echo fixture", &b"echo fixture"[..], &b"\r"[..]),
            ("interrupt", "", &b"\x03"[..], &b""[..]),
        ] {
            let request = input(mode, text);
            let proposal = actor
                .handle_management_mcp_request(2, "managementMcp.call", &request)
                .await
                .unwrap();
            assert_eq!(proposal["action"]["kind"], "terminalInput");
            assert_eq!(proposal["status"], "pendingApproval");
            assert!(writes().is_none());
            let id = proposal["actionId"].as_str().unwrap();
            let decision =
                json!({"generation":generation,"turnId":turn,"actionId":id,"approved":true});
            let queued = actor
                .handle_management_action_decision(1, &decision)
                .await
                .unwrap();
            assert_eq!(queued["status"], "queued");
            let (completion, bytes, deferred) = writes().unwrap();
            assert_eq!(bytes, expected);
            assert_eq!(deferred, suffix);
            assert!(actor
                .handle_management_action_decision(1, &decision)
                .await
                .is_err());
            actor
                .handle_pty_instance_event(
                    "terminal".into(),
                    instance,
                    PtyEvent::InputWritten {
                        completion,
                        error: None,
                    },
                )
                .await;
            let delivered = actor
                .management_agent
                .action_status(&generation, id)
                .unwrap();
            assert_eq!(delivered["status"], "delivered");
            assert_eq!(delivered["result"]["ptyWriteCompleted"], true);
            assert_eq!(delivered["result"]["agentCompleted"], false);
            assert!(writes().is_none());
        }
        actor
            .handle_pty_instance_event(
                "terminal".into(),
                instance,
                PtyEvent::Output(b"fixture-output".to_vec()),
            )
            .await;
        let read = call(
            &generation,
            &token,
            "alera.read_terminal_output",
            json!({"workspaceId":"workspace","tabId":"tab-terminal","handle":"terminal","maxBytes":8}),
        );
        let output = actor
            .handle_management_mcp_request(2, "managementMcp.call", &read)
            .await
            .unwrap();
        assert_eq!(output["text"], "e-output");
        assert_eq!(output["untrustedOutput"], true);
        // A custom Agent has the same exact Terminal controls.
        tab.payload["agentType"] = json!("custom-agent");
        actor
            .runtime_store
            .upsert_workspace_tab(tab.clone())
            .await
            .unwrap();
        let proposal = actor
            .handle_management_mcp_request(2, "managementMcp.call", &input("type", "custom prompt"))
            .await
            .unwrap();
        assert_eq!(proposal["action"]["target"]["provider"], "custom-agent");
        assert_eq!(proposal["action"]["kind"], "terminalInput");
        // A known Agent with no observed Hook must never fall back to shell input.
        tab.payload["agentType"] = json!("pi");
        actor
            .runtime_store
            .upsert_workspace_tab(tab.clone())
            .await
            .unwrap();
        assert!(actor
            .handle_management_mcp_request(2, "managementMcp.call", &input("submit", "prompt"))
            .await
            .is_err());
        assert!(actor
            .handle_management_mcp_request(2, "managementMcp.call", &input("type", "prompt"))
            .await
            .is_err());
        let presence = |state| AgentPresence {
            agent_type: "pi".into(),
            state,
            state_started_at: now,
            updated_at: now,
            prompt: String::new(),
            tool_name: None,
            tool_input: None,
            last_assistant_message: None,
            interrupted: None,
            context: Default::default(),
            conversation_id: Some("pi-conversation".into()),
        };
        actor
            .agent_presence
            .update_full("terminal", presence(AgentPresenceState::Waiting));
        assert!(actor
            .handle_management_mcp_request(2, "managementMcp.call", &input("submit", "prompt"))
            .await
            .is_err());
        actor
            .agent_presence
            .update_full("terminal", presence(AgentPresenceState::Done));
        let proposal = actor
            .handle_management_mcp_request(2, "managementMcp.call", &input("submit", "prompt"))
            .await
            .unwrap();
        assert_eq!(proposal["action"]["kind"], "agentMessage");
        assert_eq!(proposal["action"]["target"]["provider"], "pi");
        let decision = json!({"generation":generation,"turnId":turn,"actionId":proposal["actionId"],"approved":true});
        let queued = actor
            .handle_management_action_decision(1, &decision)
            .await
            .unwrap();
        assert_eq!(queued["status"], "queued");
        let (completion, bytes, suffix) = writes().unwrap();
        assert_eq!(bytes, crate::terminal_host::orchestration::agent_prompt_injection::build_agent_prompt_paste_bytes("prompt"));
        assert_eq!(suffix, b"\r");
        actor
            .handle_pty_instance_event(
                "terminal".into(),
                instance,
                PtyEvent::InputWritten {
                    completion,
                    error: None,
                },
            )
            .await;
        // Every registered Agent descriptor uses the same verified admission
        // and writer. These are protocol tests, not installed CLI processes.
        for (index, provider) in [
            "claude",
            "codex",
            "agy",
            "devin",
            "grok",
            "copilot",
            "cursor",
            "opencode",
            "opencode2",
            "amp",
            "fx",
        ]
        .into_iter()
        .enumerate()
        {
            tab.payload["agentType"] = json!(provider);
            actor
                .runtime_store
                .upsert_workspace_tab(tab.clone())
                .await
                .unwrap();
            let at = now + chrono::Duration::seconds(index as i64 + 1);
            actor.agent_presence.update_full(
                "terminal",
                AgentPresence {
                    agent_type: provider.into(),
                    state: AgentPresenceState::Done,
                    state_started_at: at,
                    updated_at: at,
                    prompt: String::new(),
                    tool_name: None,
                    tool_input: None,
                    last_assistant_message: None,
                    interrupted: None,
                    context: Default::default(),
                    conversation_id: Some(format!("conversation-{provider}")),
                },
            );
            let proposal = actor
                .handle_management_mcp_request(2, "managementMcp.call", &input("submit", "prompt"))
                .await
                .unwrap();
            assert_eq!(proposal["action"]["kind"], "agentMessage");
            assert_eq!(proposal["action"]["target"]["provider"], provider);
            let decision = json!({"generation":generation,"turnId":turn,"actionId":proposal["actionId"],"approved":true});
            let queued = actor
                .handle_management_action_decision(1, &decision)
                .await
                .unwrap();
            assert_eq!(queued["status"], "queued");
            let (completion, bytes, suffix) = writes().unwrap();
            assert_eq!(bytes, crate::terminal_host::orchestration::agent_prompt_injection::build_agent_prompt_paste_bytes("prompt"));
            assert_eq!(suffix, b"\r");
            actor
                .handle_pty_instance_event(
                    "terminal".into(),
                    instance,
                    PtyEvent::InputWritten {
                        completion,
                        error: None,
                    },
                )
                .await;
            assert_eq!(
                actor
                    .management_agent
                    .action_status(&generation, proposal["actionId"].as_str().unwrap())
                    .unwrap()["status"],
                "delivered"
            );
        }
    }

    #[tokio::test]
    async fn management_agent_message_requires_exact_idle_epoch_and_tracks_pty_ack() {
        use crate::terminal_host::{
            orchestration::agent_presence::{AgentPresence, AgentPresenceState},
            session::{PtyEvent, Session},
        };
        use alera_core::runtime::{
            Project, ProjectKind, Workspace, WorkspaceKind, WorkspaceStatus,
        };
        let dir = tempfile::tempdir().unwrap();
        let (app, _) = ClientHandle::test_channels();
        let (cli, _) = ClientHandle::test_channels();
        let mut session = Session::driver_test_stub("agent", 80, 24);
        let mut writes = session.capture_test_write_receipts();
        let instance = session.instance_id();
        let mut actor = test_actor(
            &dir,
            HashMap::from([
                (1, super::super::ClientState::local(app, true)),
                (2, local_client(cli)),
            ]),
            HashMap::from([("agent".into(), session)]),
        )
        .await;
        let now = chrono::Utc::now();
        let repo = dir.path().to_string_lossy().into_owned();
        actor
            .runtime_store
            .upsert_project(Project {
                id: "project".into(),
                name: "Fixture".into(),
                repo_path: repo.clone(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        actor
            .runtime_store
            .upsert_workspace(Workspace {
                id: "workspace".into(),
                instance_id: "registered-instance".into(),
                host_id: "local".into(),
                project_id: "project".into(),
                name: "Main".into(),
                branch: None,
                path: repo,
                created_at: now,
                updated_at: now,
                kind: WorkspaceKind::Main,
                status: WorkspaceStatus::Active,
                source_branch: None,
                reuses_existing_branch: false,
                is_pinned: false,
                tag_ids: vec![],
                tag_names: vec![],
                section_id: None,
                parent_workspace_id: None,
                child_count: 0,
                archived_at: None,
            })
            .await
            .unwrap();
        let presence = |state, conversation: &str, at| AgentPresence {
            agent_type: "claude".into(),
            state,
            state_started_at: at,
            updated_at: at,
            prompt: String::new(),
            tool_name: None,
            tool_input: None,
            last_assistant_message: None,
            interrupted: None,
            context: Default::default(),
            conversation_id: Some(conversation.to_owned()),
        };
        let mut prefs = actor.runtime_store.management_preferences().await.unwrap();
        prefs.preferences.mcp_auto_approve = false;
        actor
            .runtime_store
            .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
            .await
            .unwrap();
        let (generation, token) = actor.management_agent.test_capability();
        let turn = actor.management_agent.test_begin_action_turn(&generation);
        let arguments = json!({"workspaceId":"workspace","tabId":"tab-agent","handle":"agent","text":"Review the build"});
        let request = call(
            &generation,
            &token,
            "alera.propose_agent_message",
            arguments.clone(),
        );
        assert!(actor
            .handle_management_mcp_request(2, "managementMcp.call", &request)
            .await
            .is_err());
        actor.agent_presence.update_full(
            "agent",
            presence(AgentPresenceState::Waiting, "conversation-one", now),
        );
        assert!(actor
            .handle_management_mcp_request(2, "managementMcp.call", &request)
            .await
            .is_err());
        actor.agent_presence.update_full(
            "agent",
            presence(AgentPresenceState::Done, "conversation-one", now),
        );
        let mut wrong = request.clone();
        wrong["arguments"]["tabId"] = json!("wrong-tab");
        assert!(actor
            .handle_management_mcp_request(2, "managementMcp.call", &wrong)
            .await
            .is_err());
        let proposal = actor
            .handle_management_mcp_request(2, "managementMcp.call", &request)
            .await
            .unwrap();
        assert_eq!(proposal["status"], "pendingApproval");
        assert!(writes().is_none());
        let id = proposal["actionId"].as_str().unwrap();
        let decision = json!({"generation":generation,"turnId":turn,"actionId":id,"approved":true});
        assert!(actor
            .handle_management_action_decision(2, &decision)
            .await
            .is_err());
        let queued = actor
            .handle_management_action_decision(1, &decision)
            .await
            .unwrap();
        assert_eq!(queued["status"], "queued");
        assert_eq!(queued["result"]["ptyWriteCompleted"], false);
        let (completion, paste, submit) = writes().unwrap();
        assert_eq!(paste,crate::terminal_host::orchestration::agent_prompt_injection::build_agent_prompt_paste_bytes("Review the build"));
        assert_eq!(
            submit,
            crate::terminal_host::orchestration::agent_prompt_injection::AGENT_PROMPT_SUBMIT
        );
        assert!(actor
            .handle_management_action_decision(1, &decision)
            .await
            .is_err());
        assert!(actor
            .handle_management_mcp_request(2, "managementMcp.call", &request)
            .await
            .is_err());
        assert!(writes().is_none());
        actor
            .handle_pty_instance_event(
                "agent".into(),
                instance,
                PtyEvent::InputWritten {
                    completion,
                    error: None,
                },
            )
            .await;
        let delivered = actor
            .management_agent
            .action_status(&generation, id)
            .unwrap();
        assert_eq!(delivered["status"], "delivered");
        assert_eq!(delivered["result"]["ptyWriteCompleted"], true);
        assert_eq!(delivered["result"]["agentCompleted"], false);

        let next = now + chrono::Duration::seconds(1);
        actor.agent_presence.update_full(
            "agent",
            presence(AgentPresenceState::Done, "conversation-two", next),
        );
        let proposal = actor
            .handle_management_mcp_request(2, "managementMcp.call", &request)
            .await
            .unwrap();
        actor.agent_presence.update_full(
            "agent",
            presence(AgentPresenceState::Waiting, "conversation-two", next),
        );
        let result=actor.handle_management_action_decision(1,&json!({"generation":generation,"turnId":turn,"actionId":proposal["actionId"],"approved":true})).await.unwrap();
        assert_eq!(result["status"], "failed");
        assert!(writes().is_none());
        actor.agent_presence.update_full(
            "agent",
            presence(AgentPresenceState::Done, "conversation-three", next),
        );
        let proposal = actor
            .handle_management_mcp_request(2, "managementMcp.call", &request)
            .await
            .unwrap();
        let id = proposal["actionId"].as_str().unwrap();
        let result = actor
            .handle_management_action_decision(
                1,
                &json!({"generation":generation,"turnId":turn,"actionId":id,"approved":true}),
            )
            .await
            .unwrap();
        assert_eq!(result["status"], "queued");
        let (completion, _, _) = writes().unwrap();
        let mut replacement = Session::driver_test_stub("agent", 80, 24);
        let mut replacement_writes = replacement.capture_test_write_receipts();
        actor.sessions.insert("agent".into(), replacement);
        actor
            .handle_pty_instance_event(
                "agent".into(),
                instance,
                PtyEvent::InputWritten {
                    completion,
                    error: None,
                },
            )
            .await;
        assert_eq!(
            actor
                .management_agent
                .action_status(&generation, id)
                .unwrap()["status"],
            "uncertain"
        );
        assert!(replacement_writes().is_none());
    }

    #[tokio::test]
    #[ignore = "opens a real Terminal, which refreshes the Agent hooks of the current user"]
    async fn an_approved_worker_starts_once_with_the_reviewed_task() {
        use alera_core::runtime::{
            AgentProfile, Project, ProjectKind, Workspace, WorkspaceKind, WorkspaceStatus,
        };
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
        let now = chrono::Utc::now();
        let path = dir.path().to_string_lossy().into_owned();
        actor
            .runtime_store
            .upsert_project(Project {
                id: "project".into(),
                name: "Fixture".into(),
                repo_path: path.clone(),
                created_at: now,
                updated_at: now,
                kind: ProjectKind::GitRepository,
            })
            .await
            .unwrap();
        actor
            .runtime_store
            .upsert_workspace(Workspace {
                id: "workspace".into(),
                instance_id: "workspace-instance".into(),
                host_id: "local".into(),
                project_id: "project".into(),
                name: "Main".into(),
                branch: None,
                path,
                created_at: now,
                updated_at: now,
                kind: WorkspaceKind::Main,
                status: WorkspaceStatus::Active,
                source_branch: None,
                reuses_existing_branch: false,
                is_pinned: false,
                tag_ids: vec![],
                tag_names: vec![],
                section_id: None,
                parent_workspace_id: None,
                child_count: 0,
                archived_at: None,
            })
            .await
            .unwrap();
        // Not a real Agent: the shell only prints what it would have received.
        let profile: AgentProfile = serde_json::from_value(json!({"id":"worker","name":"Worker",
            "agentType":"codex","command":"echo","createdAt":now,"updatedAt":now}))
        .unwrap();
        actor
            .runtime_store
            .upsert_agent_profile(profile, None)
            .await
            .unwrap();
        let mut prefs = actor.runtime_store.management_preferences().await.unwrap();
        prefs.preferences.mcp_auto_approve = false;
        actor
            .runtime_store
            .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
            .await
            .unwrap();
        let (generation, token) = actor.management_agent.test_capability();
        let turn = actor.management_agent.test_begin_action_turn(&generation);
        let propose = |text: &str| {
            call(
                &generation,
                &token,
                "alera.propose_worker",
                json!({"workspaceId":"workspace","profileId":"worker","text":text}),
            )
        };
        let decide = |proposal: &Value| {
            json!({"generation":generation,"turnId":turn,
            "actionId":proposal["actionId"],"approved":true})
        };

        let proposal = actor
            .handle_management_mcp_request(2, "managementMcp.call", &propose("Fix CI"))
            .await
            .unwrap();
        assert_eq!(proposal["status"], "pendingApproval");
        assert_eq!(proposal["action"]["kind"], "startWorker");
        assert_eq!(proposal["action"]["text"], "Fix CI");
        assert_eq!(proposal["action"]["target"]["profileName"], "Worker");
        let long_task = "Fix CI and verify the full Host behavior carefully. ".repeat(4);
        let long_proposal = actor
            .handle_management_mcp_request(2, "managementMcp.call", &propose(&long_task))
            .await
            .unwrap();
        assert!(long_proposal["action"]["text"].is_null());
        assert_eq!(long_proposal["action"]["textOmitted"], true);
        let full_status = actor
            .handle_management_mcp_request(
                2,
                "managementMcp.call",
                &call(
                    &generation,
                    &token,
                    "alera.get_action_status",
                    json!({"actionId":long_proposal["actionId"],"includeText":true}),
                ),
            )
            .await
            .unwrap();
        assert_eq!(full_status["action"]["text"], long_task);
        assert!(actor.sessions.is_empty());
        assert!(actor
            .handle_management_action_decision(2, &decide(&proposal))
            .await
            .is_err());
        let receipt = actor
            .handle_management_action_decision(1, &decide(&proposal))
            .await
            .unwrap();
        assert_eq!(receipt["status"], "applied", "{receipt}");
        assert_eq!(receipt["result"]["kind"], "workerStarted");
        let tab = actor
            .runtime_store
            .find_workspace_tab(receipt["result"]["tabId"].as_str().unwrap())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(tab.workspace_id, "workspace");
        assert!(
            tab.payload.to_string().contains("Fix CI"),
            "{}",
            tab.payload
        );
        let _ = actor
            .handle_management_action_decision(1, &decide(&proposal))
            .await;
        assert_eq!(actor.sessions.len(), 1);

        // A profile edited after the review never starts with the old approval.
        let proposal = actor
            .handle_management_mcp_request(2, "managementMcp.call", &propose("Another task"))
            .await
            .unwrap();
        let mut edited = actor
            .runtime_store
            .find_agent_profile("worker")
            .await
            .unwrap()
            .unwrap();
        edited.command = "echo changed".into();
        let revision = edited.revision;
        actor
            .runtime_store
            .upsert_agent_profile(edited, Some(revision))
            .await
            .unwrap();
        let receipt = actor
            .handle_management_action_decision(1, &decide(&proposal))
            .await
            .unwrap();
        assert_eq!(receipt["status"], "failed", "{receipt}");
        assert_eq!(actor.sessions.len(), 1);
        for (_, mut session) in actor.sessions.drain() {
            let _ = session.terminate(true, &actor.history, 1024);
        }
    }

    #[tokio::test]
    async fn management_default_direct_mode_uses_same_atomic_settings_receipt() {
        let dir = tempfile::tempdir().unwrap();
        let (cli, _) = ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([(2, local_client(cli))]),
            HashMap::new(),
        )
        .await;
        assert!(
            actor
                .runtime_store
                .management_preferences()
                .await
                .unwrap()
                .preferences
                .mcp_auto_approve
        );
        let (generation, token) = actor.management_agent.test_capability();
        actor.management_agent.test_begin_action_turn(&generation);
        let request = call(
            &generation,
            &token,
            "alera.propose_settings",
            json!({"changes":[{"path":"editor.tabSize","value":2}]}),
        );
        let receipt = actor
            .handle_management_mcp_request(2, "managementMcp.call", &request)
            .await
            .unwrap();
        assert_eq!(receipt["status"], "applied");
        assert_eq!(receipt["authorizationSource"], "automaticMcp");
        assert_eq!(receipt["requiresDesktopApproval"], false);
        assert_eq!(
            actor
                .runtime_store
                .desktop_shared_setting("editor.tabSize")
                .await
                .unwrap(),
            2
        );
        let next = actor
            .handle_management_mcp_request(2, "managementMcp.call", &request)
            .await
            .unwrap();
        assert_eq!(next["status"], "noChange");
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
        let mut prefs = actor.runtime_store.management_preferences().await.unwrap();
        prefs.preferences.mcp_auto_approve = false;
        actor
            .runtime_store
            .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
            .await
            .unwrap();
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
        let mut prefs = actor.runtime_store.management_preferences().await.unwrap();
        prefs.preferences.mcp_auto_approve = false;
        actor
            .runtime_store
            .compare_and_set_management_preferences(prefs.revision, prefs.preferences)
            .await
            .unwrap();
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
