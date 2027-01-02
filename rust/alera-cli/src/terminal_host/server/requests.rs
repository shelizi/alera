use alera_core::desktop_settings_contract::lead_wake_preference;
use alera_core::runtime::WorkspaceTabRecord;
use serde_json::{json, Map, Value};

use crate::mobile_access::{
    apply_mobile_settings_update_resolved, prepare_mobile_pairing_offer_settings_resolved,
    MobileDevicePairRequest, MobilePairingCreateRequest, MobileSettingsUpdateRequest,
};
use crate::ssh_bootstrap::SshTargetBootstrapRequest;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::{
    error_response, event, int_or, ok_response, TerminalHostConfig,
};
use crate::terminal_host::session::SessionDriver;

use super::deferred_read_requests::DeferredReadRequestHandler;
use super::host_service_requests::required_non_blank;
use super::mobile_device_pairing_requests::MobileDevicePairingRequestHandler;
use super::project_registration_requests::ProjectRegistrationRequestHandler;
use super::project_requests::{ProjectStoreChange, ProjectStoreRequestHandler};
pub(super) use super::request_payloads::{json_result, parse_payload, require_string_key};
use super::request_route_policy::{
    request_route_policy, CoalescedReadRoute, DeferredWriteRoute, MobileDeferredRoute,
    PostResponseAction, RequestHandlerFamily, RequestRoutePolicy,
};
use super::runtime_mutation_barrier::conflicts_with_runtime_mutation;
use super::slow_work::SlowWork;
use super::ssh_bootstrap_plan_requests::SshBootstrapPlanRequestHandler;
use super::workspace_artifact_requests::{
    WorkspaceArtifactChange, WorkspaceArtifactRequestHandler,
};
use super::workspace_relation_requests::WorkspaceRelationRequestHandler;
use super::workspace_requests::WorkspaceRequestHandler;
use super::workspace_tab_requests::{
    tab_title_summary, TabPinCasRequest, TabTitleCasRequest, WorkspaceTabStoreHandler,
};
use super::{ClientKind, ServerActor, ServerCommand};

use self::idempotency_receipts::{
    optional_client_mutation_id, payload_digest, prepare_receipt, remove_receipt, settle_receipt,
    ReceiptPrepareOutcome,
};

pub(super) mod idempotency_receipts;

fn shared_desktop_settings_error(error: anyhow::Error) -> HostError {
    if error
        .to_string()
        .contains("desktop_settings_revision_conflict")
    {
        HostError::conflict(
            "desktop_settings_revision_conflict",
            "Shared desktop settings changed elsewhere. Refresh and retry.",
            json!({}),
        )
    } else {
        HostError::state(error.to_string())
    }
}
pub(super) fn git_favorites_error(error: anyhow::Error) -> HostError {
    if error
        .to_string()
        .contains("git_favorites_revision_conflict")
    {
        HostError::conflict(
            "git_favorites_revision_conflict",
            "Git favorites changed in another Alera desktop. Refresh and retry.",
            json!({}),
        )
    } else {
        HostError::state(error.to_string())
    }
}

mod runtime_settings;
pub(super) use runtime_settings::load_runtime_settings_snapshot;
mod runtime_settings_store;
mod runtime_settings_validation;
pub(super) use runtime_settings_validation::validate_mobile_runtime_settings_payload;
#[cfg(test)]
pub(super) use runtime_settings_validation::validate_text_actions_settings;

impl ServerActor {
    /// Only allow new owners with verified, unrelated checkout paths. All
    /// store-wide/project mutations and ambiguous legacy requests stay fenced.
    async fn allow_unrelated_workspace_request(
        &self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
    ) -> bool {
        if self.require_auth(client_id).is_err()
            || self
                .require_request_allowed(client_id, request_type)
                .is_err()
        {
            return false;
        }
        let Some(workspace_id) = payload.get("workspaceId").and_then(Value::as_str) else {
            return false;
        };
        match request_type {
            "terminal.create" | "terminal.ensureInitial" | "terminal.createDesktopShell" => {
                self.mutation_queue
                    .permits_workspace_execution(&self.runtime_store, workspace_id, None)
                    .await
            }
            "createOrAttach" => {
                let (Some(tab_id), Some(session_id), Some(cwd)) = (
                    payload.get("tabId").and_then(Value::as_str),
                    payload.get("sessionId").and_then(Value::as_str),
                    payload.get("workingDirectory").and_then(Value::as_str),
                ) else {
                    return false;
                };
                self.permits_scoped_terminal_launch(workspace_id, tab_id, session_id, cwd)
                    .await
            }
            "tab.upsert" => {
                let Ok(tab) = parse_payload::<WorkspaceTabRecord>(payload) else {
                    return false;
                };
                if super::terminal_tab_transfer::has_transfer_recovery_evidence(&tab) {
                    return false;
                }
                let Ok(prior) = self.runtime_store.find_workspace_tab(&tab.id).await else {
                    return false;
                };
                if prior.as_ref().is_some_and(|stored| {
                    stored.workspace_id != workspace_id
                        || super::terminal_tab_transfer::has_transfer_recovery_evidence(stored)
                }) {
                    return false;
                }
                let session_id = super::terminal_startup_commands::terminal_session_id(&tab);
                if self.sessions.values().any(|session| {
                    (session.tab_id == tab.id || session.id == session_id)
                        && (session.workspace_id != workspace_id
                            || session.tab_id != tab.id
                            || session.id != session_id
                            || !session.moved_workspace_fence.is_empty())
                }) {
                    return false;
                }
                self.mutation_queue
                    .permits_workspace_execution(&self.runtime_store, workspace_id, None)
                    .await
            }
            "tab.pin.cas" | "mobile.tab.pin.cas" | "tab.title.cas" => {
                let Some(tab_id) = payload.get("id").and_then(Value::as_str) else {
                    return false;
                };
                let Ok(Some(tab)) = self.runtime_store.find_workspace_tab(tab_id).await else {
                    return false;
                };
                tab.workspace_id == workspace_id
                    && !super::terminal_tab_transfer::has_transfer_recovery_evidence(&tab)
                    && self
                        .mutation_queue
                        .permits_workspace_execution(&self.runtime_store, workspace_id, None)
                        .await
            }
            _ => false,
        }
    }

    /// A managed worktree removal fences its own PTYs, not the input or
    /// attachment of already-running PTYs in unrelated workspaces. Keep
    /// owner creation and ambiguous/store-wide mutations fail-closed.
    fn allow_unrelated_existing_terminal_request(
        &self,
        request_type: &str,
        payload: &Value,
    ) -> bool {
        let attachment = matches!(
            request_type,
            "createOrAttach" | "terminal.observeExisting" | "terminal.recoverExistingWorker"
        );
        if !attachment
            && !matches!(
                request_type,
                "write"
                    | "agent.writeVerified"
                    | "agent.interruptVerified"
                    | "mobile.agent.interruptVerified"
                    | "mobile.agent.steerVerified"
                    | "terminal.writeObserved"
                    | "terminal.resizeObserved"
                    | "terminal.externalAttach.inspect"
                    | "terminal.externalAttach.write"
                    | "terminal.externalAttach.resize"
            )
        {
            return false;
        }
        payload
            .get("sessionId")
            .and_then(Value::as_str)
            .and_then(|id| self.sessions.get(id))
            .is_some_and(|session| {
                (!attachment
                    || (payload.get("workspaceId").and_then(Value::as_str)
                        == Some(session.workspace_id.as_str())
                        && payload.get("tabId").and_then(Value::as_str)
                            == Some(session.tab_id.as_str())))
                    && self.mutation_queue.allows_existing_terminal_io(session)
            })
    }

    /// Parse and dispatch one client line, then write the response. Malformed
    /// messages without a request id drop the connection because there is no
    /// response target.
    pub(super) async fn handle_line(&mut self, client_id: u64, line: String) {
        let mut restart_after_response = false;
        let mut shutdown_after_response = false;
        let decoded: Value = match serde_json::from_str(&line) {
            Ok(value) => value,
            // jsonDecode threw: no request id is available, so drop the client.
            Err(_) => {
                self.dispose_client(client_id).await;
                return;
            }
        };
        let Some(obj) = decoded.as_object() else {
            self.dispose_client(client_id).await;
            return;
        };
        let request_id = obj.get("id").and_then(Value::as_i64);
        let outcome: HostResult<Value> = match extract_request(obj) {
            Ok((request_type, payload)) => {
                let _slow = SlowWork::watch(&request_type);
                let route_policy = request_route_policy(&request_type);
                restart_after_response = route_policy.post_response == PostResponseAction::Restart;
                shutdown_after_response =
                    route_policy.post_response == PostResponseAction::Shutdown;
                if let Some(id) = request_id {
                    if self.mutation_queue.has_runtime_mutations()
                        && conflicts_with_runtime_mutation(&request_type)
                        && !self.allow_unrelated_existing_terminal_request(&request_type, &payload)
                        && !self
                            .allow_unrelated_workspace_request(client_id, &request_type, &payload)
                            .await
                    {
                        self.client_write(
                            client_id,
                            error_response(
                                id,
                                &HostError::state(
                                    "A runtime mutation is in progress. Wait for it to finish and retry.",
                                ),
                            ),
                        );
                        return;
                    }
                    match self
                        .try_start_deferred_request(client_id, id, &request_type, &payload)
                        .await
                    {
                        Ok(true) => return,
                        Ok(false) => {}
                        Err(error) => {
                            if let Some(id) = request_id {
                                self.client_write(client_id, error_response(id, &error));
                            } else {
                                self.dispose_client(client_id).await;
                            }
                            return;
                        }
                    }
                    if route_policy.handler_family == RequestHandlerFamily::Orchestration {
                        match self
                            .handle_orchestration_request(client_id, id, &request_type, &payload)
                            .await
                        {
                            // A parked waiter answers later (wake or timeout).
                            Ok(None) => return,
                            Ok(Some(value)) => {
                                self.client_write(client_id, ok_response(id, value));
                            }
                            Err(error) => {
                                self.client_write(client_id, error_response(id, &error));
                            }
                        }
                        return;
                    }
                }
                self.handle_request(client_id, &request_type, &payload)
                    .await
            }
            Err(error) => Err(error),
        };
        match outcome {
            Ok(payload) => {
                if let Some(id) = request_id {
                    self.client_write(client_id, ok_response(id, payload));
                    if restart_after_response {
                        self.restart_runtime_after_client_write(client_id);
                    }
                    if shutdown_after_response {
                        self.shutdown_runtime_after_client_write(client_id);
                    }
                } else if shutdown_after_response {
                    // There is no response to order against for a malformed
                    // request without an id, so preserve the legacy shutdown
                    // behavior for that case.
                    let _ = self.inbox.send(ServerCommand::RequestedShutdown);
                }
            }
            Err(error) => {
                if let Some(id) = request_id {
                    self.client_write(client_id, error_response(id, &error));
                } else {
                    self.dispose_client(client_id).await;
                }
            }
        }
    }

    pub(super) async fn handle_request(
        &mut self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<Value> {
        let route_policy = request_route_policy(request_type);
        if let Some(route) = route_policy.deferred_read {
            self.require_auth(client_id)?;
            self.require_request_allowed(client_id, request_type)?;
            return DeferredReadRequestHandler::new(
                self.runtime_store.clone(),
                self.deferred_request_scheduler(),
                self.runtime_dir.clone(),
                self.history_search_state.clone(),
                self.deferred_read_actor_snapshot(route, payload),
            )
            .execute_inline(route, payload)
            .await;
        }
        if let Some(route) = route_policy.deferred_write {
            self.require_auth(client_id)?;
            self.require_request_allowed(client_id, request_type)?;
            return match route {
                DeferredWriteRoute::ProjectRegister => {
                    let result = ProjectRegistrationRequestHandler::new(
                        self.runtime_store.clone(),
                        self.deferred_request_scheduler(),
                    )
                    .execute_inline(payload)
                    .await;
                    if result.is_ok() {
                        self.broadcast_project_state_changed();
                    }
                    result
                }
            };
        }
        if let Some(route) = route_policy.coalesced_read {
            self.require_auth(client_id)?;
            self.require_request_allowed(client_id, request_type)?;
            return match route {
                CoalescedReadRoute::WorkspaceSidebarSnapshot => {
                    self.workspace_sidebar_snapshot(client_id).await
                }
            };
        }
        if let Some(route) = route_policy.mobile_deferred {
            self.require_auth(client_id)?;
            self.require_request_allowed(client_id, request_type)?;
            return match route {
                MobileDeferredRoute::PromptImage(operation) => {
                    self.execute_mobile_prompt_image_operation(operation, payload)
                }
                MobileDeferredRoute::PromptFile(operation) => {
                    self.execute_mobile_prompt_file_operation(operation, payload)
                }
                MobileDeferredRoute::WorkspaceFile(_) => Err(HostError::state(format!(
                    "Unknown terminal host request: {request_type}"
                ))),
            };
        }
        match request_type {
            "hello" => self.handle_hello(client_id, payload),
            "mobile.relayAuthorization.renew" => Err(HostError::state(
                "Relay authorization renewal requires an encrypted relay connection",
            )),
            "mobile.hello" => self.handle_mobile_hello(client_id, payload).await,
            "mobile.device.pair" if self.is_mobile_client(client_id) => {
                let request: MobileDevicePairRequest = parse_payload(payload)?;
                let value = MobileDevicePairingRequestHandler::new(&self.runtime_store)
                    .pair_device(request)
                    .await?;
                self.broadcast_authenticated(event("mobileDevicesChanged", json!({})));
                self.broadcast_authenticated(event("mobilePairingsChanged", json!({})));
                Ok(value)
            }
            _ => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.handle_authenticated_request(client_id, request_type, payload, route_policy)
                    .await
            }
        }
    }

    async fn handle_authenticated_request(
        &mut self,
        client_id: u64,
        request_type: &str,
        payload: &Value,
        route_policy: RequestRoutePolicy,
    ) -> HostResult<Value> {
        match route_policy.handler_family {
            RequestHandlerFamily::Configuration => {
                return self
                    .handle_configuration_request(client_id, request_type, payload)
                    .await;
            }
            RequestHandlerFamily::Automation => {
                return self
                    .handle_automation_request(client_id, request_type, payload)
                    .await;
            }
            RequestHandlerFamily::Core | RequestHandlerFamily::Orchestration => {}
        }
        if request_type.starts_with("mobile.management.") {
            return self
                .handle_mobile_management_request(client_id, request_type, payload)
                .await;
        }
        if request_type == "managementAgent.actionDecision" {
            return self
                .handle_management_action_decision(client_id, payload)
                .await;
        }
        if request_type.starts_with("managementAgent.") {
            return self
                .handle_management_agent_request(client_id, request_type, payload)
                .await;
        }
        if request_type == "external.dispatchNow" {
            return self.dispatch_external_now(client_id, payload).await;
        }
        if request_type.starts_with("managementMcp.") {
            return self
                .handle_management_mcp_request(client_id, request_type, payload)
                .await;
        }
        match request_type {
            "mobile.desktopNavigation.windows"
            | "mobile.desktopNavigation.request"
            | "mobile.desktopNavigation.status" => {
                self.handle_mobile_desktop_navigation(client_id, request_type, payload)
                    .await
            }
            "uiControl.register"
            | "uiControl.unregister"
            | "uiControl.request"
            | "uiControl.status"
            | "uiControl.complete"
            | "uiControl.windows" => {
                self.handle_mcp_ui_request(client_id, request_type, payload)
                    .await
            }
            "agentControl.scope"
            | "agentControl.send"
            | "agentControl.messageStatus"
            | "agentControl.searchTabTerminal"
            | "agentControl.searchTabAgentHistory" => {
                self.handle_mcp_agent_request(client_id, request_type, payload)
                    .await
            }
            "mobile.workspaceQuickOpen.stop" => self.stop_mobile_workspace_quick_open(payload),
            "mobile.workspaceContent.cancel" => {
                self.cancel_mobile_workspace_content(client_id, payload)
            }
            "mobile.workspaceFilename.cancel" => {
                self.cancel_mobile_workspace_filename(client_id, payload)
            }
            "mobile.workspaceWatch.stop" => self.stop_mobile_workspace_watch(client_id, payload),
            "mobile.workspaceLanguage.cancel" => {
                self.cancel_mobile_workspace_language(client_id, payload)
            }
            "mobile.workspaceGit.aiReviewProgress" => {
                self.progress_mobile_git_ai_review(client_id, payload)
            }
            "mobile.workspaceGit.aiReviewCancel" => {
                self.cancel_mobile_git_ai_review(client_id, payload)
            }
            "configure" => {
                self.require_auth(client_id)?;
                // Legacy configure flags cannot enable third-party reporting.
                let config = TerminalHostConfig::from_json(payload)?;
                self.apply_config(config).await;
                Ok(json!({}))
            }
            "host.promotePersistent" => self.promote_persistent(),
            "host.shutdown" => {
                if self.is_mobile_client(client_id) {
                    return Err(HostError::unauthorized(
                        "Mobile clients cannot stop the runtime host.",
                    ));
                }
                if let Some(expected) = payload.get("appQuitInstance") {
                    if expected.as_str() != Some(super::host_status::app_quit_instance())
                        || self.config.persistent
                    {
                        return Err(HostError::state(
                            "App quit no longer owns this non-persistent runtime.",
                        ));
                    }
                }
                let force = payload
                    .get("force")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let active_sessions = self
                    .sessions
                    .values()
                    .filter(|session| session.running())
                    .count();
                let active_jobs = self.ssh_bootstrap_jobs.len()
                    + usize::from(self.managed_workspace_jobs > 0)
                    + self.coordinators.len()
                    + self.mutation_queue.outstanding();
                let active_agents =
                    self.active_agent_count() + self.management_agent.working_count();
                if !force {
                    if let Some(message) = host_shutdown_busy_message(
                        active_agents,
                        active_sessions,
                        active_jobs,
                        self.account_push.active_subscriptions > 0,
                    ) {
                        return Err(HostError::state(message));
                    }
                }
                Ok(json!({
                    "stopped": true,
                    "forced": force,
                    "activeSessions": active_sessions,
                    "activeJobs": active_jobs,
                    "activeAgents": active_agents,
                    "activePushSubscriptions": self.account_push.active_subscriptions,
                }))
            }
            "host.restart" => {
                let force = payload
                    .get("force")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let active_sessions = self
                    .sessions
                    .values()
                    .filter(|session| session.running())
                    .count();
                let active_jobs = self.ssh_bootstrap_jobs.len()
                    + usize::from(self.managed_workspace_jobs > 0)
                    + self.coordinators.len()
                    + self.mutation_queue.outstanding();
                let active_agents =
                    self.active_agent_count() + self.management_agent.working_count();
                if !force {
                    if let Some(message) = host_shutdown_busy_message(
                        active_agents,
                        active_sessions,
                        active_jobs,
                        self.account_push.active_subscriptions > 0,
                    ) {
                        return Err(HostError::state(message));
                    }
                }
                Ok(json!({
                    "restarting": true,
                    "forced": force,
                    "activeSessions": active_sessions,
                    "activeJobs": active_jobs,
                    "activeAgents": active_agents,
                    "activePushSubscriptions": self.account_push.active_subscriptions,
                }))
            }
            "createOrAttach" => {
                self.require_auth(client_id)?;
                self.create_or_attach(client_id, payload).await
            }
            "terminal.observeExisting" => {
                self.require_auth(client_id)?;
                self.observe_existing_terminal(client_id, payload).await
            }
            "terminal.recoverExistingWorker" => {
                self.require_auth(client_id)?;
                self.recover_existing_worker(client_id, payload).await
            }
            "write" | "agent.writeVerified" | "agent.interruptVerified" => {
                self.require_auth(client_id)?;
                Ok(json!({}))
            }
            "mobile.agent.interruptVerified" => {
                Err(HostError::state("Mobile interrupt was not queued."))
            }
            "mobile.agent.steerVerified" => {
                Err(HostError::state("Mobile Agent instruction was not queued."))
            }
            "terminal.externalAttach.inspect" => self.inspect_external_attach(payload).await,
            "terminal.read" | "terminal.externalAttach.read" => {
                self.require_auth(client_id)?;
                let external = request_type == "terminal.externalAttach.read";
                let session_id = if external {
                    self.verify_external_attach_operation(payload, false)?
                } else {
                    self.require_session(payload)?
                };
                let cursor = payload.get("cursor").and_then(Value::as_u64);
                let max_bytes = payload
                    .get("maxBytes")
                    .and_then(Value::as_u64)
                    .unwrap_or(65_536)
                    .max(1) as usize;
                let max_bytes = if external {
                    max_bytes.min(65_536)
                } else {
                    max_bytes
                };
                let session = self
                    .sessions
                    .get(&session_id)
                    .ok_or_else(|| HostError::state(format!("terminal not found: {session_id}")))?;
                let (base_cursor, end_cursor) = session.output_stream_range();
                let (requested_cursor, start_cursor, next_cursor) =
                    terminal_read_window(base_cursor, end_cursor, cursor, max_bytes as u64);
                let (selected, start_cursor, next_cursor) = read_terminal_text_page(
                    &session.buffer,
                    base_cursor,
                    start_cursor,
                    next_cursor,
                );
                let mut result = json!({
                    "handle": session_id,
                    "running": session.running(),
                    "baseCursor": base_cursor,
                    "cursor": start_cursor,
                    "nextCursor": next_cursor,
                    "truncated": requested_cursor < base_cursor,
                });
                result["dataBase64"] =
                    Value::String(crate::terminal_host::protocol::encode_bytes(&selected));
                // The selected page is already owned; retain its allocation
                // for valid UTF-8 and preserve lossy decoding for binary data.
                let text = match String::from_utf8(selected) {
                    Ok(text) => text,
                    Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
                };
                result["text"] = Value::String(text);
                Ok(result)
            }
            "resize" | "terminal.externalAttach.resize" | "terminal.resizeObserved" => {
                self.require_auth(client_id)?;
                let external = request_type == "terminal.externalAttach.resize";
                let observed = request_type == "terminal.resizeObserved";
                let session_id = if observed {
                    self.require_observed_terminal_owner(client_id, payload)?
                } else if external {
                    self.verify_external_attach_operation(payload, true)?
                } else {
                    self.require_session(payload)?
                };
                if observed
                    && !(payload
                        .get("cols")
                        .and_then(Value::as_u64)
                        .is_some_and(|n| (20..=512).contains(&n))
                        && payload
                            .get("rows")
                            .and_then(Value::as_u64)
                            .is_some_and(|n| (5..=200).contains(&n)))
                {
                    return Err(HostError::state("Invalid observed terminal viewport."));
                }
                let cols = int_or(payload, "cols", 80) as u16;
                let rows = int_or(payload, "rows", 24) as u16;
                if external
                    && (!(1..=512).contains(&int_or(payload, "cols", 80))
                        || !(1..=200).contains(&int_or(payload, "rows", 24)))
                {
                    return Err(HostError::state("Invalid external terminal viewport."));
                }
                let mut applied = false;
                if self.is_mobile_client(client_id) {
                    // A mobile resize (keyboard open/close, rotation) claims
                    // the driver seat and applies the phone viewport in place.
                    self.claim_mobile_driver(client_id, &session_id, Some((cols, rows)));
                    applied = true;
                } else if let Some(session) = self.sessions.get_mut(&session_id) {
                    if matches!(session.driver, SessionDriver::Mobile { .. }) {
                        // The phone drives; remember the desktop's ask so
                        // reclaim restores it instead of fighting over dims.
                        session.desktop_dims = Some((cols, rows));
                    } else {
                        session.resize(cols, rows);
                        applied = true;
                    }
                }
                // Additive response fields: older clients can ignore them,
                // while GPUI must not resize its preview for a deferred PTY.
                let actual = self
                    .sessions
                    .get(&session_id)
                    .map(|session| session.current_dims);
                let mut result = json!({
                    "applied": applied,
                    "deferred": !applied,
                    "cols": actual.map_or(cols, |dims| dims.0),
                    "rows": actual.map_or(rows, |dims| dims.1),
                });
                if observed {
                    // A narrowly scoped receipt for this connection's lease.
                    // The legacy resize response keeps its existing shape.
                    for field in ["sessionId", "workspaceId", "tabId", "viewLeaseId"] {
                        result[field] = payload[field].clone();
                    }
                }
                Ok(result)
            }
            "terminal.reclaim" => {
                self.require_auth(client_id)?;
                if self.is_mobile_client(client_id) {
                    return Err(HostError::state(
                        "terminal.reclaim is only available to desktop clients.",
                    ));
                }
                let session_id = self.require_session_id(payload)?;
                let restored = self.reclaim_terminal_for_desktop(&session_id);
                Ok(json!({ "restored": restored }))
            }
            "terminal.driver.list" => {
                self.require_auth(client_id)?;
                Ok(self.terminal_driver_list_payload())
            }
            "terminal.runningProcesses" => {
                self.require_auth(client_id)?;
                let session_id = self.require_session_id(payload)?;
                // Legacy Classic callers retain the original payload. The
                // Native inspection requires both exact owner IDs; a missing
                // session or a timed-out sweep cannot be mistaken for idle.
                if payload.get("expectedWorkspaceId").is_some()
                    || payload.get("expectedTabId").is_some()
                {
                    let session = self
                        .sessions
                        .get(&session_id)
                        .ok_or_else(|| HostError::state("Terminal no longer exists"))?;
                    if payload.get("expectedWorkspaceId").and_then(Value::as_str)
                        != Some(session.workspace_id.as_str())
                        || payload.get("expectedTabId").and_then(Value::as_str)
                            != Some(session.tab_id.as_str())
                    {
                        return Err(HostError::state("Terminal inspection identity changed"));
                    }
                    let workspace = session.workspace_id.clone();
                    let tab = session.tab_id.clone();
                    let running = session.running();
                    let shell = session.shell();
                    let working = running
                        && self
                            .agent_presence
                            .get(&session_id)
                            .is_some_and(|presence| presence.state.as_str() == "working");
                    let processes = if !running || working {
                        Some(Vec::new())
                    } else if let Some(shell) = shell {
                        crate::terminal_host::resources::inspect_session_running_processes(shell)
                            .await
                    } else {
                        None
                    };
                    return Ok(
                        json!({"sessionId":session_id,"workspaceId":workspace,"tabId":tab,
                        "running":running,"agentWorking":working,"checked":processes.is_some(),"processes":processes.unwrap_or_default()}),
                    );
                }
                let shell = self.sessions.get(&session_id).and_then(|s| s.shell());
                let processes =
                    crate::terminal_host::resources::sweep_session_running_processes(shell).await;
                Ok(json!({ "processes": processes }))
            }
            "terminal.pulse.status" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, "terminal.pulse.status")?;
                self.terminal_pulse_status(payload).await
            }
            "setOutputPaused" => {
                self.require_auth(client_id)?;
                let session_id = self.require_session(payload)?;
                let paused = payload
                    .get("paused")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                self.flush_all_output(&session_id);
                Ok(self.set_output_paused_for_client(&session_id, client_id, paused))
            }
            "detach" => {
                self.require_auth(client_id)?;
                let session_id = self.require_session(payload)?;
                let view_lease_id = payload.get("viewLeaseId").and_then(Value::as_str);
                let moved = if let Some(session) = self.sessions.get(&session_id) {
                    self.runtime_store
                        .find_workspace_tab(&session.tab_id)
                        .await
                        .map_err(|error| HostError::state(error.to_string()))?
                        .is_some_and(|tab| {
                            super::terminal_tab_transfer::has_transfer_recovery_evidence(&tab)
                        })
                } else {
                    false
                };
                if moved
                    && !view_lease_id.is_some_and(|view| {
                        self.sessions
                            .get(&session_id)
                            .is_some_and(|session| session.has_view_lease(client_id, view))
                    })
                {
                    return Err(HostError::state(
                        "Transferred Terminal detach requires the attached viewLeaseId.",
                    ));
                }
                self.flush_all_output(&session_id);
                if let Some(session) = self.sessions.get_mut(&session_id) {
                    if let Some(view) = view_lease_id {
                        if !session.release_view_lease(client_id, view) {
                            return Err(HostError::state(
                                "Terminal viewLeaseId is not attached to this Host client.",
                            ));
                        }
                    } else {
                        session.detach(client_id);
                    }
                }
                if !self
                    .sessions
                    .get(&session_id)
                    .is_some_and(|session| session.clients.contains(&client_id))
                {
                    self.release_mobile_driver_for_session(client_id, &session_id);
                }
                self.immediate_checkpoint(&session_id).await;
                Ok(json!({}))
            }
            "terminate" | "agent.terminateVerified" => {
                self.require_auth(client_id)?;
                let session_id = self.require_session_id(payload)?;
                if request_type == "agent.terminateVerified" {
                    self.require_request_allowed(client_id, request_type)?;
                    self.verify_global_agent_control_target(&session_id, payload)?;
                    // A remote or separate Host client still watching this
                    // Agent is not permission to kill their PTY.
                    let other_client_attached =
                        self.sessions.get(&session_id).is_some_and(|session| {
                            session
                                .clients
                                .iter()
                                .any(|attached| *attached != client_id)
                        });
                    if other_client_attached {
                        return Err(HostError::state(
                            "Agent is attached in another window/device. Detach those views before terminating.",
                        ));
                    }
                }
                self.verify_terminal_termination_owner(client_id, &session_id, payload)
                    .await?;
                let client_mutation_id = optional_client_mutation_id(payload)?;
                let receipt_context = if let Some(client_mutation_id) = client_mutation_id {
                    let caller_scope = self.agent_profile_launch_caller_scope(client_id)?;
                    let digest = payload_digest(payload)
                        .map_err(|error| HostError::state(error.to_string()))?;
                    match prepare_receipt(
                        &self.runtime_store,
                        "terminal.terminate",
                        &caller_scope,
                        &client_mutation_id,
                        &digest,
                        None,
                    )
                    .await
                    .map_err(|error| HostError::state(error.to_string()))?
                    {
                        ReceiptPrepareOutcome::Created => {
                            Some((caller_scope, client_mutation_id, digest))
                        }
                        ReceiptPrepareOutcome::Replay(result) => return Ok(result),
                        ReceiptPrepareOutcome::Conflict => {
                            return Err(HostError::state(
                                "clientMutationId was already used with a different terminal.terminate payload.",
                            ));
                        }
                        ReceiptPrepareOutcome::InProgress => {
                            return Err(HostError::state(
                                "clientMutationId is already in progress.",
                            ));
                        }
                    }
                } else {
                    None
                };

                let termination = async {
                    self.require_session(payload)?;
                    self.queue_terminal_exit_push(&session_id, None).await;
                    self.cleanup_orchestration_for_closed_session(
                        &session_id,
                        "terminal was explicitly terminated",
                    )
                    .await;
                    if !self.remove_terminal_session_tab(&session_id).await? {
                        self.flush_all_output(&session_id);
                        if let Some(mut session) = self.sessions.remove(&session_id) {
                            session
                                .terminate(
                                    true,
                                    &self.history,
                                    self.config.scrollback_bytes as usize,
                                )
                                .await;
                        }
                    }
                    self.schedule_shutdown_if_idle();
                    Ok::<Value, HostError>(json!({}))
                }
                .await;
                match termination {
                    Ok(result) => {
                        if let Some((caller_scope, client_mutation_id, digest)) = receipt_context {
                            settle_receipt(
                                &self.runtime_store,
                                "terminal.terminate",
                                &caller_scope,
                                &client_mutation_id,
                                &digest,
                                &result,
                            )
                            .await
                            .map_err(|error| HostError::state(error.to_string()))?;
                        }
                        Ok(result)
                    }
                    Err(error) => {
                        if let Some((caller_scope, client_mutation_id, digest)) = receipt_context {
                            if let Err(cleanup_error) = remove_receipt(
                                &self.runtime_store,
                                "terminal.terminate",
                                &caller_scope,
                                &client_mutation_id,
                                &digest,
                            )
                            .await
                            {
                                tracing::error!(
                                    client_mutation_id = %client_mutation_id,
                                    "failed to roll back terminal termination receipt: {cleanup_error}"
                                );
                            }
                        }
                        Err(error)
                    }
                }
            }
            "terminal.create" => {
                self.require_auth(client_id)?;
                self.create_mobile_terminal(client_id, payload).await
            }
            "terminal.createDesktopShell" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.create_desktop_shell_terminal(client_id, payload).await
            }
            "terminal.ensureInitial" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.ensure_initial_workspace_terminal(client_id, payload)
                    .await
            }
            "terminal.attach" => {
                self.require_auth(client_id)?;
                self.attach_mobile_terminal(client_id, payload).await
            }
            "terminal.historyPage" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                let session_id = require_string_key(payload, "sessionId")?;
                let session = self.sessions.get(&session_id).ok_or_else(|| {
                    HostError::state("Terminal history attachment is unavailable")
                })?;
                if payload.get("encoding").and_then(Value::as_str) == Some("portableCellsV1") {
                    session.mobile_portable_history_page(
                        client_id,
                        self.config.restore_snapshot_bytes as usize,
                        payload,
                    )
                } else if payload.get("encoding").and_then(Value::as_str) == Some("isolatedLinesV1")
                {
                    session.mobile_line_history_page(
                        client_id,
                        self.config.restore_snapshot_bytes as usize,
                        payload,
                    )
                } else {
                    session.mobile_history_page(
                        client_id,
                        self.config.restore_snapshot_bytes as usize,
                        payload,
                    )
                }
            }
            "terminal.restart" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, "terminal.restart")?;
                if self.is_mobile_client(client_id) {
                    self.restart_mobile_terminal(client_id, payload).await
                } else {
                    self.restart_terminal(client_id, payload).await
                }
            }
            "status.get" => {
                self.require_auth(client_id)?;
                Ok(self.host_status_payload())
            }
            "account.status" => self.account_status().await,
            "privateCloud.status" | "privateCloud.setOrigin" | "privateCloud.setEnabled" => {
                self.handle_private_cloud_request(client_id, request_type, payload)
                    .await
            }
            "account.signIn.cancel" => {
                self.require_auth(client_id)?;
                Ok(self.cancel_account_sign_in())
            }
            "resources.nativeTerminalClaims" => {
                self.native_terminal_claims(client_id, payload).await
            }
            "resources.snapshot" => {
                self.require_auth(client_id)?;
                self.handle_resource_snapshot(payload)
            }
            "shellEnvironment.reload" => {
                self.require_auth(client_id)?;
                let (path_count, variable_count) =
                    crate::login_shell_environment::reload_login_shell_environment().await;
                Ok(json!({
                    "pathEntryCount": path_count,
                    "variableCount": variable_count,
                }))
            }
            "runtimeMetadata.get" => {
                self.require_auth(client_id)?;
                super::runtime_metadata_requests::RuntimeMetadataRequestHandler::new(
                    &self.runtime_store,
                )
                .get(payload)
                .await
            }
            "runtimeMetadata.set" => {
                self.require_auth(client_id)?;
                super::runtime_metadata_requests::RuntimeMetadataRequestHandler::new(
                    &self.runtime_store,
                )
                .set(payload)
                .await
            }
            "runtimeSettings.get" => {
                self.require_auth(client_id)?;
                self.runtime_settings_snapshot().await
            }
            "desktopSettings.nativeLocalBackup" => {
                self.native_local_configuration_backup(client_id, payload)
                    .await
            }
            "desktopSettings.get" => {
                self.require_auth(client_id)?;
                let mut snapshot = self
                    .runtime_store
                    .desktop_shared_settings_snapshot()
                    .await
                    .map_err(|error| HostError::state(error.to_string()))?;
                snapshot["builtinMcpDiagnostics"] = self.builtin_mcp_diagnostics();
                Ok(snapshot)
            }
            "desktopSettings.seedLocal" => {
                self.require_auth(client_id)?;
                let result = self
                    .runtime_store
                    .desktop_shared_seed_local(&payload["values"])
                    .await
                    .map_err(|error| HostError::state(error.to_string()))?;
                self.apply_shared_terminal_host_settings(&result).await;
                // Idempotent migration runs on each Classic settings reload.
                // Broadcasting here would cause an infinite reload/seed loop.
                Ok(result)
            }
            "desktopSettings.seedExplorer" => {
                self.require_auth(client_id)?;
                let hidden = payload
                    .get("showHidden")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| HostError::state("Missing Native showHidden bool"))?;
                let ignored = payload
                    .get("showIgnored")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| HostError::state("Missing Native showIgnored bool"))?;
                let result = self
                    .runtime_store
                    .desktop_shared_seed_local(&json!({
                        "explorer.showHiddenFiles": hidden,
                        "explorer.showIgnoredFiles": ignored,
                    }))
                    .await
                    .map_err(|error| HostError::state(error.to_string()))?;
                self.broadcast_authenticated(event("runtimeSettingsChanged", json!({})));
                Ok(result)
            }
            "desktopSettings.seedNativeProfile" => {
                self.require_auth(client_id)?;
                let profile = payload
                    .get("profileId")
                    .ok_or_else(|| HostError::state("Missing Native profile migration value"))?;
                if !profile.is_null() && !profile.is_string() {
                    return Err(HostError::state("Invalid Native profile migration value"));
                }
                let result = self
                    .runtime_store
                    .desktop_shared_seed_native_default_profile(profile.as_str())
                    .await
                    .map_err(|error| HostError::state(error.to_string()))?;
                self.broadcast_authenticated(event("runtimeSettingsChanged", json!({})));
                Ok(result)
            }
            "desktopSettings.compareAndSetBatch" => {
                self.require_auth(client_id)?;
                let changes: Vec<alera_core::runtime::DesktopSettingChange> =
                    serde_json::from_value(payload["changes"].clone())
                        .map_err(|_| HostError::state("Invalid shared settings batch"))?;
                let mut result = self
                    .runtime_store
                    .desktop_shared_compare_and_set_batch(&changes)
                    .await
                    .map_err(shared_desktop_settings_error)?;
                self.apply_shared_terminal_host_settings(&result).await;
                result["builtinMcpDiagnostics"] = self.builtin_mcp_diagnostics();
                self.broadcast_authenticated(event("runtimeSettingsChanged", json!({})));
                if changes
                    .iter()
                    .any(|change| lead_wake_preference(&change.path))
                {
                    self.lead_wake_settings_changed_async().await;
                }
                Ok(result)
            }
            "desktopSettings.compareAndSet" => {
                self.require_auth(client_id)?;
                let path = payload["path"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing desktop setting path"))?;
                let expected = payload
                    .get("expectedValue")
                    .ok_or_else(|| HostError::state("Missing desktop expectedValue"))?;
                let next = payload
                    .get("value")
                    .ok_or_else(|| HostError::state("Missing desktop setting value"))?;
                let mut result = self
                    .runtime_store
                    .desktop_shared_compare_and_set(path, expected, next)
                    .await
                    .map_err(shared_desktop_settings_error)?;
                self.apply_shared_terminal_host_settings(&result).await;
                result["builtinMcpDiagnostics"] = self.builtin_mcp_diagnostics();
                self.broadcast_authenticated(event("runtimeSettingsChanged", json!({})));
                if lead_wake_preference(path) {
                    self.lead_wake_settings_changed_async().await;
                }
                Ok(result)
            }
            "mobile.gitFavorites.get" | "mobile.gitFavorites.compareAndSet" => {
                self.require_auth(client_id)?;
                // Phones supply only a registered project ID, never a local path
                // or arbitrary scope. The shared store resolves the repository.
                let project_id = require_string_key(payload, "projectId")?;
                let project = self
                    .runtime_store
                    .find_project(&project_id)
                    .await
                    .map_err(git_favorites_error)?
                    .filter(|project| {
                        project.kind == alera_core::runtime::ProjectKind::GitRepository
                    })
                    .ok_or_else(|| HostError::state("Registered Git project not found."))?;
                let scope = serde_json::to_string(&(&project.id, Option::<String>::None))
                    .map_err(|error| HostError::state(error.to_string()))?;
                let current = self
                    .runtime_store
                    .git_favorites_for_workspace(&project.repo_path)
                    .await
                    .map_err(git_favorites_error)?;
                if current["scopeKey"].as_str() != Some(scope.as_str()) {
                    return Err(HostError::state("Registered Git project identity changed."));
                }
                if request_type == "mobile.gitFavorites.get" {
                    return Ok(current);
                }
                let reviewed_scope = require_string_key(payload, "expectedScopeKey")?;
                if reviewed_scope != scope {
                    return Err(HostError::conflict(
                        "git_favorites_revision_conflict",
                        "Git favorites repository changed. Refresh and retry.",
                        json!({}),
                    ));
                }
                let expected: Vec<String> = serde_json::from_value(payload["expected"].clone())
                    .map_err(|_| HostError::state("Invalid prior Git favorites"))?;
                let next: Vec<String> = serde_json::from_value(payload["value"].clone())
                    .map_err(|_| HostError::state("Invalid next Git favorites"))?;
                let result = self
                    .runtime_store
                    .git_favorites_compare_and_set(&scope, &expected, &next)
                    .await
                    .map_err(git_favorites_error)?;
                if result["changed"] == true {
                    self.broadcast_authenticated(event("gitFavoritesChanged", json!({})));
                }
                Ok(result)
            }
            "gitFavorites.get" => {
                self.require_auth(client_id)?;
                self.runtime_store
                    .git_favorites_snapshot()
                    .await
                    .map_err(git_favorites_error)
            }
            "gitFavorites.forWorkspace" => {
                self.require_auth(client_id)?;
                let root = payload["rootPath"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing registered workspace path"))?;
                self.runtime_store
                    .git_favorites_for_workspace(root)
                    .await
                    .map_err(git_favorites_error)
            }
            "gitFavorites.forDirectory" => {
                self.require_auth(client_id)?;
                let root = payload["rootPath"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing registered workspace path"))?;
                let directory = payload["directory"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing relative Git directory"))?;
                self.runtime_store
                    .git_favorites_for_directory(root, Some(directory))
                    .await
                    .map_err(git_favorites_error)
            }
            "gitFavorites.casForDirectory" => {
                self.require_auth(client_id)?;
                let root = payload["rootPath"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing registered workspace path"))?;
                let directory = payload["directory"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing relative Git directory"))?;
                let scope = payload["expectedScopeKey"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing reviewed Git favorites identity"))?;
                let expected: Vec<String> = serde_json::from_value(payload["expected"].clone())
                    .map_err(|_| HostError::state("Invalid prior Git favorites"))?;
                let value: Vec<String> = serde_json::from_value(payload["value"].clone())
                    .map_err(|_| HostError::state("Invalid next Git favorites"))?;
                let result = self
                    .runtime_store
                    .git_favorites_cas_for_directory(root, directory, scope, &expected, &value)
                    .await
                    .map_err(git_favorites_error)?;
                if result["changed"] == true {
                    self.broadcast_authenticated(event("gitFavoritesChanged", json!({})));
                }
                Ok(result)
            }
            "gitFavorites.seedClassic" => {
                self.require_auth(client_id)?;
                let result = self
                    .runtime_store
                    .git_favorites_seed_classic(&payload["scopes"])
                    .await
                    .map_err(git_favorites_error)?;
                if result["changed"] == true {
                    self.broadcast_authenticated(event("gitFavoritesChanged", json!({})));
                }
                Ok(result)
            }
            "gitFavorites.seedNative" => {
                self.require_auth(client_id)?;
                let root = payload["rootPath"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing registered workspace path"))?;
                let branches: Vec<String> = serde_json::from_value(payload["branches"].clone())
                    .map_err(|_| HostError::state("Invalid Native Git favorites branches"))?;
                let result = self
                    .runtime_store
                    .git_favorites_seed_native(root, &branches)
                    .await
                    .map_err(git_favorites_error)?;
                if result["changed"] == true {
                    self.broadcast_authenticated(event("gitFavoritesChanged", json!({})));
                }
                Ok(result)
            }
            "gitFavorites.compareAndSet" => {
                self.require_auth(client_id)?;
                let scope = payload["scopeKey"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing Git favorites repository identity"))?;
                let expected: Vec<String> = serde_json::from_value(payload["expected"].clone())
                    .map_err(|_| HostError::state("Invalid prior Git favorites"))?;
                let next: Vec<String> = serde_json::from_value(payload["value"].clone())
                    .map_err(|_| HostError::state("Invalid next Git favorites"))?;
                let result = self
                    .runtime_store
                    .git_favorites_compare_and_set(scope, &expected, &next)
                    .await
                    .map_err(git_favorites_error)?;
                if result["changed"] == true {
                    self.broadcast_authenticated(event("gitFavoritesChanged", json!({})));
                }
                Ok(result)
            }
            "gitFavorites.casForWorkspace" => {
                self.require_auth(client_id)?;
                let root = payload["rootPath"]
                    .as_str()
                    .ok_or_else(|| HostError::state("Missing registered workspace path"))?;
                let expected: Vec<String> = serde_json::from_value(payload["expected"].clone())
                    .map_err(|_| HostError::state("Invalid prior Git favorites"))?;
                let next: Vec<String> = serde_json::from_value(payload["value"].clone())
                    .map_err(|_| HostError::state("Invalid next Git favorites"))?;
                let result = self
                    .runtime_store
                    .git_favorites_cas_for_workspace(root, &expected, &next)
                    .await
                    .map_err(git_favorites_error)?;
                if result["changed"] == true {
                    self.broadcast_authenticated(event("gitFavoritesChanged", json!({})));
                }
                Ok(result)
            }
            "mobile.runtimeSettings.get" => {
                self.require_auth(client_id)?;
                self.runtime_settings_snapshot().await
            }
            "runtimeSettings.update" => {
                self.require_auth(client_id)?;
                self.apply_mobile_runtime_settings(payload).await
            }
            "mobile.runtimeSettings.update" => {
                self.require_auth(client_id)?;
                validate_mobile_runtime_settings_payload(payload)?;
                self.apply_mobile_runtime_settings(payload).await
            }
            "workspaceSection.list"
            | "workspaceSection.create"
            | "workspaceSection.setForWorkspace"
            | "workspaceSection.remove" => {
                self.workspace_section_request(client_id, request_type, payload)
                    .await
            }
            "workbenchViewPrefs.get" => self.workbench_view_prefs(client_id).await,
            "workbenchViewPrefs.update" => {
                self.update_workbench_view_prefs(client_id, payload).await
            }
            "agentQuota.restoreForecast" => {
                self.require_authenticated_local_request(client_id, request_type)?;
                self.restore_quota_forecast(payload).await
            }
            "agentQuota.history" => {
                self.require_auth(client_id)?;
                self.quota_history(payload)
            }
            "agentActivity.list"
            | "agentActivity.markRead"
            | "agentActivity.markUnread"
            | "agentActivity.clear" => {
                self.agent_activity_request(client_id, request_type, payload)
                    .await
            }
            "workspaceActivity.list" => self.workspace_activity(client_id).await,
            "workspaceActivity.upsertAll" => {
                self.upsert_workspace_activity(client_id, payload).await
            }
            "workspaceActivity.remove" => self.remove_workspace_activity(client_id, payload).await,
            "workspace.autoArchiveIdle" => {
                self.require_auth(client_id)?;
                if self.is_mobile_client(client_id) {
                    return Err(HostError::unauthorized("Automatic archival is local only."));
                }
                let days = payload["expectedDays"]
                    .as_i64()
                    .filter(|n| (1..=36_500).contains(n))
                    .ok_or_else(|| HostError::format("Invalid archive threshold."))?;
                let ids: Vec<String> = serde_json::from_value(payload["workspaceIds"].clone())
                    .map_err(|_| HostError::format("Invalid workspace ID list."))?;
                if ids.len() > 32
                    || ids.iter().any(|id| {
                        id.is_empty() || id.len() > 128 || id.chars().any(char::is_control)
                    })
                {
                    return Err(HostError::format("Invalid workspace ID list."));
                }
                let mut archived = Vec::new();
                // Automatic archival must not join destructive workspace
                // cleanup or terminate a running Agent/PTY.
                if self.managed_workspace_jobs == 0
                    && self.mutation_queue.outstanding() == 0
                    && self.coordinators.is_empty()
                {
                    let now = chrono::Utc::now();
                    let mut seen = std::collections::HashSet::new();
                    for id in ids {
                        if !seen.insert(id.clone())
                            || self
                                .sessions
                                .values()
                                .any(|session| session.workspace_id == id)
                        {
                            continue;
                        }
                        let changed = self
                            .runtime_store
                            .archive_idle_workspace_if_safe(&id, days, now)
                            .await
                            .map_err(|error| HostError::state(error.to_string()))?;
                        if changed {
                            archived.push(id);
                        }
                    }
                }
                if !archived.is_empty() {
                    self.broadcast_workspaces_changed(None);
                }
                Ok(json!({"archivedWorkspaceIds":archived}))
            }
            "agentPresence.list" => {
                self.require_auth(client_id)?;
                Ok(self.agent_presence_items())
            }
            "project.list"
            | "project.upsert"
            | "projectConfig.find"
            | "projectConfig.list"
            | "projectConfig.upsert"
            | "projectConfig.remove" => {
                self.require_auth(client_id)?;
                let outcome = ProjectStoreRequestHandler::new(&self.runtime_store)
                    .execute(request_type, payload)
                    .await?;
                match outcome.change {
                    Some(ProjectStoreChange::Projects) => {
                        self.broadcast_authenticated(event("projectsChanged", json!({})))
                    }
                    Some(ProjectStoreChange::ProjectConfigs) => {
                        self.broadcast_authenticated(event("projectConfigsChanged", json!({})))
                    }
                    None => {}
                }
                Ok(outcome.value)
            }
            "hostDirectory.roots" => {
                self.require_auth(client_id)?;
                self.host_directory_roots_request()
            }
            "project.rename" => {
                self.require_auth(client_id)?;
                self.project_rename_request(payload).await
            }
            "project.remove.preview" => {
                self.require_auth(client_id)?;
                self.project_remove_preview_request(payload).await
            }
            "project.clone.start" => {
                self.require_auth(client_id)?;
                self.project_clone_start_request(payload).await
            }
            "project.clone.list" => {
                self.require_auth(client_id)?;
                self.project_clone_list_request().await
            }
            "project.clone.cancel" => {
                self.require_auth(client_id)?;
                self.project_clone_cancel_request(payload).await
            }
            "workspace.list"
            | "workspace.listAll"
            | "workspace.find"
            | "workspace.upsert"
            | "workspace.rename"
            | "workspace.setPinned"
            | "workspace.setArchived"
            | "workspaceCascade.preview" => {
                self.require_auth(client_id)?;
                let outcome = WorkspaceRequestHandler::new(&self.runtime_store)
                    .execute(request_type, payload)
                    .await?;
                if let Some(project_id) = outcome.changed_project_id.as_deref() {
                    self.broadcast_workspaces_changed(Some(project_id));
                }
                Ok(outcome.value)
            }
            "tab.list" => {
                self.require_auth(client_id)?;
                let workspace_id = require_string_key(payload, "workspaceId")?;
                let tabs = WorkspaceTabStoreHandler::new(&self.runtime_store)
                    .list(&workspace_id)
                    .await?;
                if self.is_mobile_client(client_id) {
                    Ok(self.mobile_workspace_tabs_payload(
                        self.workspace_tabs_for_client(client_id, tabs),
                    ))
                } else {
                    Ok(json!(self.workspace_tabs_for_client(client_id, tabs)))
                }
            }
            "tab.find" => {
                self.require_auth(client_id)?;
                let id = require_string_key(payload, "id")?;
                let tab = WorkspaceTabStoreHandler::new(&self.runtime_store)
                    .find(&id)
                    .await?
                    .and_then(|tab| self.workspace_tab_for_client(client_id, tab));
                Ok(json!(tab))
            }
            "tab.scratch.ensure" => {
                self.require_auth(client_id)?;
                if self.is_mobile_client(client_id) {
                    return Err(HostError::state(
                        "Shared scratch is available to desktop clients only.",
                    ));
                }
                let workspace_id = require_string_key(payload, "workspaceId")?;
                let tab_id = require_string_key(payload, "tabId")?;
                let title = require_string_key(payload, "title")?;
                let tab = self
                    .runtime_store
                    .ensure_workspace_scratch_tab(&workspace_id, &tab_id, &title)
                    .await
                    .map_err(|error| HostError::state(error.to_string()))?;
                self.broadcast_workspace_tabs_changed(Some(&workspace_id));
                Ok(json!(tab))
            }
            "tab.scratch.read" => {
                self.require_auth(client_id)?;
                if self.is_mobile_client(client_id) {
                    return Err(HostError::state(
                        "Shared scratch is available to desktop clients only.",
                    ));
                }
                let workspace_id = require_string_key(payload, "workspaceId")?;
                let tab_id = require_string_key(payload, "tabId")?;
                let document = self
                    .runtime_store
                    .read_workspace_scratch(&workspace_id, &tab_id)
                    .await
                    .map_err(|error| HostError::state(error.to_string()))?;
                Ok(json!(document))
            }
            "tab.scratch.write" => {
                self.require_auth(client_id)?;
                if self.is_mobile_client(client_id) {
                    return Err(HostError::state(
                        "Shared scratch is available to desktop clients only.",
                    ));
                }
                let workspace_id = require_string_key(payload, "workspaceId")?;
                let tab_id = require_string_key(payload, "tabId")?;
                let expected_revision = payload
                    .get("expectedRevision")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| HostError::state("Missing scratch revision."))?;
                let content = payload
                    .get("content")
                    .and_then(Value::as_str)
                    .ok_or_else(|| HostError::state("Missing scratch text."))?;
                let document = self
                    .runtime_store
                    .compare_and_set_workspace_scratch(
                        &workspace_id,
                        &tab_id,
                        expected_revision,
                        content,
                    )
                    .await
                    .map_err(|error| {
                        if error.to_string().contains("workspace_scratch_revision_conflict") {
                            HostError::conflict(
                                "workspace_scratch_revision_conflict",
                                "This scratch document changed in another window. Refresh before saving.",
                                json!({"workspaceId": workspace_id, "tabId": tab_id}),
                            )
                        } else {
                            HostError::state(error.to_string())
                        }
                    })?;
                self.broadcast_workspace_tabs_changed(Some(&workspace_id));
                Ok(json!(document))
            }
            "tab.scratch.remove" => {
                self.require_auth(client_id)?;
                if self.is_mobile_client(client_id) {
                    return Err(HostError::state(
                        "Shared scratch is available to desktop clients only.",
                    ));
                }
                let workspace_id = require_string_key(payload, "workspaceId")?;
                let tab_id = require_string_key(payload, "tabId")?;
                let removed = self
                    .runtime_store
                    .remove_workspace_scratch_tab(&workspace_id, &tab_id)
                    .await
                    .map_err(|error| HostError::state(error.to_string()))?;
                if removed {
                    self.broadcast_workspace_tabs_changed(Some(&workspace_id));
                }
                Ok(json!(removed))
            }
            "tab.scratch.rename" => {
                self.require_auth(client_id)?;
                if self.is_mobile_client(client_id) {
                    return Err(HostError::state(
                        "Shared scratch is available to desktop clients only.",
                    ));
                }
                let workspace_id = require_string_key(payload, "workspaceId")?;
                let tab_id = require_string_key(payload, "tabId")?;
                let expected_title = require_string_key(payload, "expectedTitle")?;
                let title = require_string_key(payload, "title")?;
                let tab = self
                    .runtime_store
                    .rename_workspace_scratch_tab(&workspace_id, &tab_id, &expected_title, &title)
                    .await
                    .map_err(|error| HostError::state(error.to_string()))?;
                self.broadcast_workspace_tabs_changed(Some(&workspace_id));
                Ok(json!(tab))
            }
            "tab.pin.list" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                let workspace_id = require_string_key(payload, "workspaceId")?;
                let handler = WorkspaceTabStoreHandler::new(&self.runtime_store);
                if payload
                    .get("includeTitleGeneration")
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    handler
                        .list_title_generation_presentations(&workspace_id, |id| {
                            self.agent_title_jobs.contains_key(id)
                        })
                        .await
                } else if payload.get("includeTitles").and_then(Value::as_bool) == Some(true) {
                    handler.list_presentations(&workspace_id).await
                } else {
                    handler.list_pins(&workspace_id).await
                }
            }
            "tab.title.generate" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.queue_native_agent_title(payload).await
            }
            "tab.title.cas" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                let request: TabTitleCasRequest = parse_payload(payload)?;
                let tab = WorkspaceTabStoreHandler::new(&self.runtime_store)
                    .set_title(request)
                    .await?;
                self.cancel_agent_title_job(&tab.id);
                self.keep_name_of_user(&tab);
                self.broadcast_workspace_tabs_changed(Some(&tab.workspace_id));
                Ok(tab_title_summary(&tab))
            }
            "tab.pin.cas" | "mobile.tab.pin.cas" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                // Require an explicit session guard, including null for
                // non-Terminal tabs.
                if payload.get("expectedTerminalSessionId").is_none() {
                    return Err(HostError::state("Missing Tab session identity guard"));
                }
                let request: TabPinCasRequest = parse_payload(payload)?;
                let workspace_id = request.workspace_id.clone();
                if request_type == "mobile.tab.pin.cas" {
                    let observed = WorkspaceTabStoreHandler::new(&self.runtime_store)
                        .find(&request.id)
                        .await?;
                    if !observed.is_some_and(|tab| {
                        tab.kind == "terminal" && tab.workspace_id == workspace_id
                    }) || !request
                        .expected_terminal_session_id
                        .as_deref()
                        .is_some_and(|id| !id.is_empty())
                    {
                        return Err(HostError::state(
                            "Mobile pin requires the observed Terminal Tab and session.",
                        ));
                    }
                }
                let tab = WorkspaceTabStoreHandler::new(&self.runtime_store)
                    .set_pin(request)
                    .await?;
                self.broadcast_workspace_tabs_changed(Some(&workspace_id));
                Ok(json!(self.workspace_tab_for_client(client_id, tab)))
            }
            "tab.upsert" => {
                self.require_auth(client_id)?;
                let mut tab: WorkspaceTabRecord = parse_payload(payload)?;
                if tab.kind == alera_core::web_preview::WEB_PREVIEW_TAB_KIND
                    && alera_core::web_preview::WebPreviewTarget::from_payload(&tab.payload)
                        .is_none()
                {
                    return Err(HostError::format(
                        "A preview needs an HTML file of the workspace or an http or https address.",
                    ));
                }
                if tab
                    .payload
                    .get(alera_core::windows_terminal_shell::DESKTOP_WINDOWS_SHELL_KEY)
                    .is_some()
                {
                    return Err(HostError::state(
                        "Only the local desktop shell creation route may record a terminal shell",
                    ));
                }
                if let Some(stored) = WorkspaceTabStoreHandler::new(&self.runtime_store)
                    .find(&tab.id)
                    .await?
                {
                    if super::terminal_tab_transfer::has_transfer_recovery_evidence(&stored) {
                        if super::terminal_tab_transfer::invalid_transfer_receipt_marker(&stored)
                            || tab.kind != stored.kind
                            || tab.workspace_id != stored.workspace_id
                        {
                            return Err(HostError::state(
                                "Transferred Terminal original receipt/kind/Workspace owner is protected. Refresh the current Tab; use tab.transfer for an authorized move.",
                            ));
                        }
                    } else if tab.payload.get("lastTerminalTabTransfer").is_some()
                        || tab.payload.get("lastTerminalTabExit").is_some()
                    {
                        return Err(HostError::state(
                            "A client cannot forge a transferred Terminal receipt or original PTY exit evidence.",
                        ));
                    }
                    super::tab_compatibility::preserve_host_owned_tab_payload(&stored, &mut tab);
                    if tab.payload["agentTitleRevision"] != stored.payload["agentTitleRevision"] {
                        self.cancel_agent_title_job(&tab.id);
                    }
                } else if let Some(payload) = tab.payload.as_object_mut() {
                    if payload.contains_key("lastTerminalTabTransfer")
                        || payload.contains_key("lastTerminalTabExit")
                    {
                        return Err(HostError::state(
                            "Only the Host may create a Terminal transfer receipt or exit evidence.",
                        ));
                    }
                    for key in [
                        "agentTitleStateV1",
                        "agentTitleConversationId",
                        "agentTitleRevision",
                        "agentTitleSource",
                        "agentTitleStatus",
                    ] {
                        payload.remove(key);
                    }
                }
                let value = self.upsert_workspace_tab_and_spawn(tab).await?;
                Ok(json!(self.workspace_tab_for_client(client_id, value)))
            }
            "tab.transfer" => {
                self.require_auth(client_id)?;
                self.transfer_terminal_tab(client_id, payload).await
            }
            "tab.transfer.status" => {
                self.require_auth(client_id)?;
                self.terminal_tab_transfer_status(client_id, payload).await
            }
            "tab.transfer.capabilities" => {
                self.require_auth(client_id)?;
                // Negotiate the Host implementation, not the operating system.
                // This sidecar implements tab.transfer and its atomic Store
                // transaction on every Host platform; older/partial sidecars
                // fail the Flutter capability probe. Each actual move still
                // verifies the live original PTY, its View leases, receipt,
                // and both layouts before committing.
                Ok(json!({
                    "supported": true,
                    "livePtyTransfer": true,
                    "atomicLayouts": true,
                    "reason": ""
                }))
            }
            "tab.useAutomaticTitle" => {
                self.require_auth(client_id)?;
                let id = require_string_key(payload, "id")?;
                let tab = self.use_automatic_title(&id).await?;
                Ok(json!(self.workspace_tab_for_client(client_id, tab)))
            }
            "tab.rename" => {
                self.require_auth(client_id)?;
                let id = require_string_key(payload, "id")?;
                let title = require_string_key(payload, "title")?;
                self.cancel_agent_title_job(&id);
                let tab = WorkspaceTabStoreHandler::new(&self.runtime_store)
                    .rename(&id, &title)
                    .await?;
                self.keep_name_of_user(&tab);
                let workspace_id = tab.workspace_id.clone();
                let tab = self.workspace_tab_for_client(client_id, tab);
                self.broadcast_workspace_tabs_changed(Some(&workspace_id));
                Ok(json!(tab))
            }
            "linkedReview.find"
            | "linkedReview.upsert"
            | "linkedReview.remove"
            | "layout.find"
            | "layout.upsert"
            | "layout.remove" => {
                self.require_auth(client_id)?;
                let outcome = WorkspaceArtifactRequestHandler::new(&self.runtime_store)
                    .execute(request_type, payload)
                    .await?;
                match outcome.change {
                    Some(WorkspaceArtifactChange::LinkedReviews) => {
                        self.broadcast_authenticated(event("linkedReviewsChanged", json!({})))
                    }
                    Some(WorkspaceArtifactChange::WorkbenchLayouts) => {
                        self.broadcast_authenticated(event("workbenchLayoutsChanged", json!({})))
                    }
                    None => {}
                }
                Ok(outcome.value)
            }
            "workspaceTag.list"
            | "workspaceTag.create"
            | "workspaceTag.setForWorkspace"
            | "workspaceTag.upsert"
            | "workspaceTag.remove"
            | "workspaceTag.assign"
            | "workspaceTag.unassign" => {
                self.workspace_tag_request(client_id, request_type, payload)
                    .await
            }
            "workspaceRelation.list" | "workspaceRelation.link" | "workspaceRelation.unlink" => {
                self.require_auth(client_id)?;
                let outcome = WorkspaceRelationRequestHandler::new(&self.runtime_store)
                    .execute(request_type, payload)
                    .await?;
                if outcome.changed {
                    self.broadcast_authenticated(event("workspaceRelationsChanged", json!({})));
                    self.broadcast_workspaces_changed(None);
                }
                Ok(outcome.value)
            }
            "agentProfile.list" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.agent_profile_list().await
            }
            "agentProfile.launch" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.launch_agent_profile(Some(client_id), payload).await
            }
            "agentProfile.launchIdempotent" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                required_non_blank(payload, "clientMutationId")?;
                self.launch_agent_profile(Some(client_id), payload).await
            }
            "desktopAgentExecutables.publish" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                super::mobile_agent_terminal_requests::publish_desktop_overrides(
                    &self.runtime_store,
                    payload,
                )
                .await
            }
            "mobile.agentTerminal.receipt" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.read_mobile_agent_terminal_receipt(client_id, payload)
                    .await
            }
            "mobile.agentTerminal.open" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.open_mobile_agent_terminal(client_id, payload).await
            }
            "mobile.agentHistory.access" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.mobile_history_access(client_id, payload).await
            }
            "mobile.agentHistory.resume" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.resume_mobile_history(client_id, payload).await
            }
            "agentHistory.resumeExact" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.resume_exact_agent_history(client_id, payload).await
            }
            "mobile.agentContext.get" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.read_mobile_agent_context(payload).await
            }
            "mobile.agentContext.summarize" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.request_mobile_agent_context_summary(payload).await
            }
            "agentContext.get" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.read_agent_context_checkpoint(payload).await
            }
            "terminalModel.get" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.handle_terminal_model_get(payload, false).await
            }
            "terminalModel.switch" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.handle_terminal_model_switch(payload, false).await
            }
            "terminalModel.cancel" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.handle_terminal_model_cancel(payload, false).await
            }
            "mobile.terminalModel.get" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.handle_terminal_model_get(payload, true).await
            }
            "mobile.terminalModel.switch" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.handle_terminal_model_switch(payload, true).await
            }
            "mobile.terminalModel.cancel" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.handle_terminal_model_cancel(payload, true).await
            }
            "agentContext.summarize" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.request_agent_context_summary(payload).await
            }
            "agentHistory.messages" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.read_exact_agent_history_messages(payload).await
            }
            "agentHistory.locateExact" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.locate_exact_agent_history(payload).await
            }
            "aiText.cancel" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.cancel_ai_assist(payload)
            }
            "mobile.aiDictation.transcribe" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                super::ai_dictation_requests::transcribe_mobile(payload, &self.runtime_dir).await
            }
            "mobile.aiDictation.capabilities" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                super::ai_dictation_requests::capabilities(&self.runtime_dir)
            }
            "aiDictation.cancel" | "mobile.aiDictation.cancel" => {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                super::ai_dictation_requests::cancel(payload)
            }
            "aiText.nativeSpeech.plan" => {
                self.require_authenticated_local_request(client_id, request_type)?;
                self.native_speech_plan().await
            }
            "aiDictation.nativeSettings.get" => {
                self.require_authenticated_local_request(client_id, request_type)?;
                self.native_remote_dictation_settings(None).await
            }
            "languageNavigation.local.snapshot" => {
                self.local_language_snapshot(client_id, payload).await
            }
            "languageNavigation.local.review" => {
                self.local_language_review(client_id, payload).await
            }
            "languageNavigation.local.apply" => self.local_language_apply(client_id, payload).await,
            "aiDictation.nativeSettings.cas" => {
                self.require_authenticated_local_request(client_id, request_type)?;
                self.native_remote_dictation_settings(Some(payload)).await
            }
            "aiDictation.nativeCredentials.edit" => {
                self.require_authenticated_local_request(client_id, request_type)?;
                self.edit_native_remote_credential(payload).await
            }
            "aiDictation.credentials.status" => {
                self.require_authenticated_local_request(client_id, request_type)?;
                self.ai_dictation_credential_status(payload).await
            }
            "aiDictation.credentials.save" => {
                self.require_authenticated_local_request(client_id, request_type)?;
                self.save_ai_dictation_credential(payload).await
            }
            "aiDictation.credentials.clear" => {
                self.require_authenticated_local_request(client_id, request_type)?;
                self.clear_ai_dictation_credential().await
            }
            "agentProfile.upsert" => {
                self.require_auth(client_id)?;
                self.agent_profile_upsert(payload).await
            }
            "agentProfile.reorder" => {
                self.require_authenticated_local_request(client_id, request_type)?;
                self.agent_profile_reorder(payload).await
            }
            "agentProfile.removalImpact" => {
                self.require_auth(client_id)?;
                self.agent_profile_removal_impact(payload).await
            }
            "agentProfile.remove" => {
                self.require_auth(client_id)?;
                self.agent_profile_remove(payload).await
            }
            "sshTarget.list" => {
                self.require_auth(client_id)?;
                self.ssh_target_list().await
            }
            "sshTarget.upsert" => {
                self.require_auth(client_id)?;
                self.ssh_target_upsert(payload).await
            }
            "sshTarget.remove" => {
                self.require_auth(client_id)?;
                self.ssh_target_remove(payload).await
            }
            "sshTarget.bootstrap.plan" => {
                self.require_auth(client_id)?;
                let request: SshTargetBootstrapRequest = parse_payload(payload)?;
                SshBootstrapPlanRequestHandler::new(&self.runtime_store)
                    .build(&request)
                    .await
            }
            "sshTarget.bootstrap.start" => {
                self.require_auth(client_id)?;
                let request: SshTargetBootstrapRequest = parse_payload(payload)?;
                self.verify_ssh_target_revision(&request.target_id, payload, false)
                    .await?;
                self.start_ssh_bootstrap_job(client_id, request).await
            }
            "sshTarget.bootstrap.cancel" => {
                self.require_auth(client_id)?;
                let id = require_string_key(payload, "id")?;
                self.verify_ssh_target_revision(&id, payload, false).await?;
                self.cancel_ssh_bootstrap_job(&id).await
            }
            "sshTarget.bootstrap.jobs" => {
                self.require_auth(client_id)?;
                Ok(self.list_ssh_bootstrap_jobs())
            }
            "mobile.status.get" => {
                self.require_auth(client_id)?;
                self.mobile_access_snapshot(payload).await
            }
            "mobile.settings.update" => {
                self.require_auth(client_id)?;
                let request: MobileSettingsUpdateRequest = parse_payload(payload)?;
                let current = MobileDevicePairingRequestHandler::new(&self.runtime_store)
                    .load_access_settings()
                    .await?;
                let next = apply_mobile_settings_update_resolved(current.clone(), request)
                    .await
                    .map_err(|error| HostError::state(error.to_string()))?;
                let value =
                    serde_json::to_value(self.apply_mobile_gateway_settings(current, next).await?)
                        .map_err(|error| HostError::format(error.to_string()))?;
                self.broadcast_authenticated(event("mobileSettingsChanged", json!({})));
                Ok(value)
            }
            "mobile.pairing.create" | "pairing.create" => {
                self.require_auth(client_id)?;
                let request: MobilePairingCreateRequest = parse_payload(payload)?;
                let current = MobileDevicePairingRequestHandler::new(&self.runtime_store)
                    .load_access_settings()
                    .await?;
                let (next, endpoint) =
                    prepare_mobile_pairing_offer_settings_resolved(current.clone(), &request)
                        .await
                        .map_err(|error| HostError::state(error.to_string()))?;
                let settings = if next == current {
                    if self.mobile_gateway.is_none() {
                        self.restart_mobile_gateway().await?;
                    }
                    current
                } else {
                    self.apply_mobile_gateway_settings(current, next).await?
                };
                let value = MobileDevicePairingRequestHandler::new(&self.runtime_store)
                    .create_pairing_offer_for_settings(&settings, &request, endpoint)
                    .await?;
                self.broadcast_authenticated(event("mobilePairingsChanged", json!({})));
                Ok(value)
            }
            "mobile.pairing.cancel" => {
                self.require_auth(client_id)?;
                let id = require_string_key(payload, "id")?;
                MobileDevicePairingRequestHandler::new(&self.runtime_store)
                    .cancel_pairing(&id)
                    .await?;
                self.broadcast_authenticated(event("mobilePairingsChanged", json!({})));
                Ok(json!({}))
            }
            "mobile.device.list" => {
                self.require_auth(client_id)?;
                let include_revoked = payload
                    .get("includeRevoked")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                MobileDevicePairingRequestHandler::new(&self.runtime_store)
                    .list_devices(include_revoked)
                    .await
            }
            "mobile.device.pair" => {
                self.require_auth(client_id)?;
                let request: MobileDevicePairRequest = parse_payload(payload)?;
                let value = MobileDevicePairingRequestHandler::new(&self.runtime_store)
                    .pair_device(request)
                    .await?;
                self.broadcast_authenticated(event("mobileDevicesChanged", json!({})));
                self.broadcast_authenticated(event("mobilePairingsChanged", json!({})));
                Ok(value)
            }
            "mobile.device.revoke" => {
                self.require_auth(client_id)?;
                let id = require_string_key(payload, "id")?;
                MobileDevicePairingRequestHandler::new(&self.runtime_store)
                    .revoke_device(&id)
                    .await?;
                // Letting its clients go may take a while.
                self.access_desk.forget_device(&id);
                self.dispose_mobile_clients_for_device(&id).await;
                self.broadcast_authenticated(event("mobileDevicesChanged", json!({})));
                Ok(json!({}))
            }
            "mobile.device.delete" => {
                self.require_auth(client_id)?;
                let id = require_string_key(payload, "id")?;
                MobileDevicePairingRequestHandler::new(&self.runtime_store)
                    .delete_device(&id)
                    .await?;
                self.broadcast_authenticated(event("mobileDevicesChanged", json!({})));
                Ok(json!({}))
            }
            "mobile.device.rename" => {
                self.require_auth(client_id)?;
                let id = require_string_key(payload, "id")?;
                let display_name = require_string_key(payload, "displayName")?;
                let value = MobileDevicePairingRequestHandler::new(&self.runtime_store)
                    .rename_device(&id, &display_name)
                    .await?;
                self.broadcast_authenticated(event("mobileDevicesChanged", json!({})));
                Ok(value)
            }
            other => Err(HostError::state(format!(
                "Unknown terminal host request: {other}"
            ))),
        }
    }

    pub(super) fn is_mobile_client(&self, client_id: u64) -> bool {
        self.clients
            .get(&client_id)
            .is_some_and(|client| client.kind == ClientKind::Mobile)
    }
}

/// Validate the request envelope. The payload-object check precedes the id/type
/// validity check to preserve the existing wire error order.
fn extract_request(obj: &Map<String, Value>) -> HostResult<(String, Value)> {
    let payload = match obj.get("payload") {
        Some(value @ Value::Object(_)) => value.clone(),
        _ => return Err(HostError::format("request payload must be a JSON object.")),
    };
    let id_ok = obj.get("id").and_then(Value::as_i64).is_some();
    let request_type = obj.get("type").and_then(Value::as_str);
    match (id_ok, request_type) {
        (true, Some(request_type)) => Ok((request_type.to_string(), payload)),
        _ => Err(HostError::format("Terminal host request is malformed.")),
    }
}

pub(super) fn require_string(payload: &Value, key: &str) -> HostResult<String> {
    match payload.get(key) {
        Some(Value::String(value)) => Ok(value.clone()),
        _ => Err(HostError::format(
            "createOrAttach requires session metadata.",
        )),
    }
}

pub(super) fn optional_string_key(payload: &Value, key: &str) -> Option<String> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub(super) fn terminal_session_id_from_tab(tab: &WorkspaceTabRecord) -> Option<String> {
    tab.payload
        .get("terminalSessionId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub(super) fn terminal_read_window(
    base_cursor: u64,
    end_cursor: u64,
    cursor: Option<u64>,
    max_bytes: u64,
) -> (u64, u64, u64) {
    let requested = cursor.unwrap_or_else(|| end_cursor.saturating_sub(max_bytes).max(base_cursor));
    let start = requested.clamp(base_cursor, end_cursor);
    let next = start.saturating_add(max_bytes).min(end_cursor);
    (requested, start, next)
}

/// Read only the requested page, with a seven-byte stack lookaround for a
/// cursor that lands inside a UTF-8 scalar. The trailing suffix may need more
/// bytes (including malformed sequences); extend only as needed and never
/// revalidate an already settled prefix.
pub(super) fn read_terminal_text_page(
    buffer: &crate::terminal_host::buffer::ScrollbackBuffer,
    base_cursor: u64,
    start_cursor: u64,
    next_cursor: u64,
) -> (Vec<u8>, u64, u64) {
    let mut start = (start_cursor - base_cursor) as usize;
    let mut end = (next_cursor - base_cursor) as usize;
    if buffer.byte_at(start).is_some_and(is_utf8_continuation) {
        let context_start = start.saturating_sub(3);
        let context_end = start.saturating_add(4).min(buffer.len());
        let (first, second) = buffer.range_slices(context_start, context_end);
        let mut context = [0; 7];
        context[..first.len()].copy_from_slice(first);
        context[first.len()..first.len() + second.len()].copy_from_slice(second);
        if let Some(scalar_end) = containing_utf8_scalar_end(
            &context[..context_end - context_start],
            start - context_start,
        ) {
            start = context_start + scalar_end;
        }
    }
    end = end.max(start).min(buffer.len());
    let mut selected = buffer.slice_range(start, end);
    let mut check_from = 0;
    while let Some(incomplete_at) = trailing_incomplete_utf8_start(&selected[check_from..]) {
        check_from += incomplete_at;
        if let Some(byte) = buffer.byte_at(end) {
            selected.push(byte);
            end += 1;
        } else {
            // Preserve the old behavior for an incomplete last scalar.
            selected.truncate(check_from);
            end = start + check_from;
            break;
        }
    }
    (
        selected,
        base_cursor + start as u64,
        base_cursor + end as u64,
    )
}

#[cfg(test)]
fn align_terminal_text_window(
    bytes: &[u8],
    base_cursor: u64,
    start_cursor: u64,
    next_cursor: u64,
) -> (u64, u64) {
    let mut start = (start_cursor - base_cursor) as usize;
    let mut end = (next_cursor - base_cursor) as usize;
    if let Some(scalar_end) = containing_utf8_scalar_end(bytes, start) {
        start = scalar_end;
    }
    end = end.max(start).min(bytes.len());
    while let Some(incomplete_at) = trailing_incomplete_utf8_start(&bytes[start..end]) {
        if end < bytes.len() {
            end += 1;
        } else {
            end = start + incomplete_at;
            break;
        }
    }
    (base_cursor + start as u64, base_cursor + end as u64)
}

fn containing_utf8_scalar_end(bytes: &[u8], index: usize) -> Option<usize> {
    if index >= bytes.len() || !is_utf8_continuation(bytes[index]) {
        return None;
    }
    let search_start = index.saturating_sub(3);
    for lead in (search_start..index).rev() {
        if is_utf8_continuation(bytes[lead]) {
            continue;
        }
        for end in (index + 1)..=(lead + 4).min(bytes.len()) {
            if std::str::from_utf8(&bytes[lead..end]).is_ok() {
                return Some(end);
            }
        }
        return None;
    }
    None
}

fn trailing_incomplete_utf8_start(bytes: &[u8]) -> Option<usize> {
    let mut offset = 0;
    while offset < bytes.len() {
        match std::str::from_utf8(&bytes[offset..]) {
            Ok(_) => return None,
            Err(error) => {
                offset += error.valid_up_to();
                match error.error_len() {
                    Some(length) => offset += length,
                    None => return Some(offset),
                }
            }
        }
    }
    None
}

fn is_utf8_continuation(byte: u8) -> bool {
    byte & 0b1100_0000 == 0b1000_0000
}

fn host_shutdown_busy_message(
    active_agents: usize,
    active_sessions: usize,
    active_jobs: usize,
    has_push_subscriptions: bool,
) -> Option<String> {
    if active_agents == 0 && active_sessions == 0 && active_jobs == 0 && !has_push_subscriptions {
        return None;
    }
    Some(format!(
        "Runtime host has {active_agents} active agent(s), {active_sessions} active terminal session(s), {active_jobs} active background job(s), and {} active push subscription(s). Retry with --force to stop it.",
        usize::from(has_push_subscriptions)
    ))
}

#[cfg(test)]
#[path = "requests/access_cases.rs"]
mod access_cases;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod dedicated_host_error_tests {
    use crate::terminal_host::host_error::OutcomeClass;
    use crate::terminal_host::server::actor_test_harness::{mobile_client, test_actor};
    use crate::terminal_host::server::request_route_policy::request_route_policy;
    use serde_json::json;
    use std::collections::HashMap;

    #[tokio::test]
    async fn mobile_shutdown_is_unauthorized_with_legacy_message() {
        let dir = tempfile::tempdir().unwrap();
        let (handle, _receiver) = crate::terminal_host::client::ClientHandle::test_channels();
        let mut actor = test_actor(
            &dir,
            HashMap::from([(1, mobile_client(handle, "phone"))]),
            HashMap::new(),
        )
        .await;

        let error = actor
            .handle_authenticated_request(
                1,
                "host.shutdown",
                &json!({}),
                request_route_policy("host.shutdown"),
            )
            .await
            .unwrap_err();
        assert_eq!(error.outcome_class(), OutcomeClass::Unauthorized);
        assert_eq!(
            error.wire_message(),
            "Mobile clients cannot stop the runtime host."
        );
    }
}
