use std::future::Future;

use serde_json::Value;

use crate::managed_workspace::ManagedWorkspaceCreateRequest;
use crate::terminal_host::host_error::HostResult;
use crate::terminal_host::protocol::{error_response, ok_response};

use super::automation_policy_requests::load_automation_policy_show;
use super::deferred_read_requests::{DeferredReadActorSnapshot, DeferredReadRequestHandler};
use super::deferred_request_scheduler::DeferredRequestScheduler;
use super::project_registration_requests::ProjectRegistrationRequestHandler;
use super::request_payloads::parse_payload;
use super::request_route_policy::{
    early_deferred_route, request_route_policy, AgentQuotaOperation, AgentSkillOperation,
    AiDictationOperation, AiTextOperation, CoalescedReadRoute, ConditionalDeferredRoute,
    DeferredJobRoute, DeferredReadRoute, DeferredWriteRoute, EarlyDeferredRoute,
    MobileDeferredRoute, RuntimeSettingsUpdateSurface, TerminalDeferredOperation,
    WorkspaceDeferredOperation,
};
use super::requests::{require_string_key, validate_mobile_runtime_settings_payload};
use super::ServerActor;

impl ServerActor {
    pub(super) fn start_deferred_request<F>(
        &self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        task: F,
    ) -> HostResult<()>
    where
        F: Future<Output = HostResult<Value>> + Send + 'static,
    {
        self.deferred_request_scheduler()
            .schedule(client_id, request_id, request_type, task)
    }

    pub(super) fn deferred_request_scheduler(&self) -> DeferredRequestScheduler {
        DeferredRequestScheduler::new(self.deferred_admission.clone(), self.inbox.clone())
    }

    pub(super) fn finish_deferred_request(
        &self,
        client_id: u64,
        request_id: i64,
        result: HostResult<Value>,
    ) {
        if self.require_auth(client_id).is_err() {
            return;
        }
        match result {
            Ok(value) => self.client_write(client_id, ok_response(request_id, value)),
            Err(error) => self.client_write(client_id, error_response(request_id, &error)),
        }
    }

    pub(super) fn deferred_read_actor_snapshot(
        &self,
        route: DeferredReadRoute,
        payload: &Value,
    ) -> DeferredReadActorSnapshot {
        match route {
            DeferredReadRoute::DesktopSettingsGet => DeferredReadActorSnapshot {
                builtin_mcp_diagnostics: Some(self.builtin_mcp_diagnostics()),
                active_title_jobs: None,
            },
            DeferredReadRoute::TabPinList
                if payload
                    .get("includeTitleGeneration")
                    .and_then(Value::as_bool)
                    == Some(true) =>
            {
                DeferredReadActorSnapshot {
                    builtin_mcp_diagnostics: None,
                    active_title_jobs: Some(self.agent_title_jobs.keys().cloned().collect()),
                }
            }
            _ => DeferredReadActorSnapshot::default(),
        }
    }

    pub(super) async fn try_start_deferred_request(
        &mut self,
        client_id: u64,
        request_id: i64,
        request_type: &str,
        payload: &Value,
    ) -> HostResult<bool> {
        match early_deferred_route(request_type) {
            Some(EarlyDeferredRoute::ConfigurationCloud) => {
                return Box::pin(self.try_start_configuration_cloud(
                    client_id,
                    request_id,
                    request_type,
                    payload,
                ))
                .await;
            }
            Some(EarlyDeferredRoute::AccountCloud) => {
                return self
                    .try_start_account_request(client_id, request_id, request_type, payload)
                    .await;
            }
            None => {}
        }
        if super::external_requests::is_external_request(request_type) {
            Box::pin(self.handle_external_request(client_id, request_id, request_type, payload))
                .await?;
            return Ok(true);
        }
        if super::connector_requests::is_connector_request(request_type) {
            self.handle_connector_request(client_id, request_id, request_type, payload)?;
            return Ok(true);
        }
        if super::peer_access_requests::is_peer_request(request_type) {
            Box::pin(self.handle_peer_request(client_id, request_id, request_type, payload))
                .await?;
            return Ok(true);
        }
        let route_policy = request_route_policy(request_type);
        if request_type == "managementMcp.call" {
            Box::pin(self.check_early_tool_use(payload)).await?;
        }
        if request_type == "managementMcp.call" && payload["tool"] == "alera.list_agent_quotas" {
            self.start_list_agent_quotas(client_id, request_id, payload)
                .await?;
            return Ok(true);
        }
        if request_type == "managementMcp.call" && payload["tool"] == "alera.search_agent_sessions"
        {
            self.start_management_history_search(client_id, request_id, payload)
                .await?;
            return Ok(true);
        }
        if request_type == "managementMcp.call"
            && payload["tool"]
                .as_str()
                .is_some_and(crate::management_work_mcp::is_lookup)
        {
            self.start_management_lookup(client_id, request_id, payload)
                .await?;
            return Ok(true);
        }
        if request_type == "managementMcp.call"
            && payload["tool"]
                .as_str()
                .is_some_and(crate::management_work_mcp::is_merge_work)
        {
            Box::pin(self.start_merge_tool(client_id, request_id, payload)).await?;
            return Ok(true);
        }
        if request_type == "managementMcp.call"
            && matches!(
                payload["tool"].as_str(),
                Some("alera.propose_agent_message" | "alera.propose_terminal_input")
            )
        {
            // In direct mode, a Bot queues `alera.propose_agent_message`
            // immediately through the shared room queue instead of blocking
            // for up to 45 seconds.
            let queue_now = payload["tool"] == "alera.propose_agent_message"
                && match (
                    payload["generation"].as_str(),
                    payload["capability"].as_str(),
                ) {
                    (Some(generation), Some(token)) => {
                        self.management_agent
                            .authorize_mcp(generation, token, false)
                            && self.calling_bot(generation).await.is_ok()
                            && self
                                .runtime_store
                                .management_preferences()
                                .await
                                .is_ok_and(|prefs| prefs.preferences.mcp_auto_approve)
                            && payload["arguments"]["handle"]
                                .as_str()
                                .is_some_and(|handle| {
                                    self.sessions.get(handle).is_some_and(
                                        crate::terminal_host::session::Session::running,
                                    )
                                })
                    }
                    _ => false,
                };
            if !queue_now {
                let until = tokio::time::Instant::now() + super::background_agent_opening::HOLD;
                self.send_or_hold_agent_message(client_id, request_id, payload.clone(), until)
                    .await;
                return Ok(true);
            }
        }
        if self
            .hold_for_peer_list(client_id, request_id, request_type, payload)
            .await?
        {
            return Ok(true);
        }
        if self
            .hold_lead_files(client_id, request_id, request_type, payload)
            .await?
        {
            return Ok(true);
        }
        if self
            .hold_worker_start(client_id, request_id, request_type, payload)
            .await?
        {
            return Ok(true);
        }
        if self
            .hold_model_switch(client_id, request_id, request_type, payload)
            .await?
        {
            return Ok(true);
        }
        if matches!(
            request_type,
            "managementAgent.roomAgentModels" | "mobile.management.roomAgentModels"
        ) {
            let models = self
                .room_agent_models(client_id, request_type, payload)
                .await?;
            self.start_deferred_request(client_id, request_id, request_type, models)?;
            return Ok(true);
        }
        if matches!(
            request_type,
            "managementAgent.remoteAgentModels" | "mobile.management.remoteAgentModels"
        ) {
            let models = self
                .remote_agent_models(client_id, request_type, payload)
                .await?;
            self.start_deferred_request(client_id, request_id, request_type, models)?;
            return Ok(true);
        }
        if super::remote_results::is_result_request(request_type) {
            let task = self
                .remote_result_request(client_id, request_type, payload)
                .await?;
            self.start_deferred_request(client_id, request_id, request_type, task)?;
            return Ok(true);
        }
        if matches!(
            request_type,
            "managementAgent.roomReview" | "mobile.management.roomReview"
        ) {
            let view = self.room_review(client_id, request_type, payload).await?;
            self.start_deferred_request(client_id, request_id, request_type, view)?;
            return Ok(true);
        }
        if matches!(
            request_type,
            "managementAgent.searchRoomMessages" | "mobile.management.searchRoomMessages"
        ) && payload["fuzzy"] == true
        {
            return self
                .start_fuzzy_room_search(client_id, request_id, request_type, payload)
                .await;
        }
        if matches!(
            request_type,
            "managementAgent.startRemoteRoomWorker" | "mobile.management.startRemoteRoomWorker"
        ) && payload["attachments"]
            .as_array()
            .is_some_and(|files| !files.is_empty())
        {
            self.start_remote_files(client_id, request_id, request_type, payload)
                .await?;
            return Ok(true);
        }
        if matches!(
            request_type,
            "managementAgent.postRoomMessage" | "mobile.management.postRoomMessage"
        ) && payload["attachments"]
            .as_array()
            .is_some_and(|files| !files.is_empty())
            && self
                .start_remote_message_files(client_id, request_id, request_type, payload)
                .await?
        {
            return Ok(true);
        }
        if request_type == "managementAgent.closeRoomWorker" && payload["confirmed"] != true {
            self.start_closing(client_id, request_id, payload).await?;
            return Ok(true);
        }
        if matches!(
            request_type,
            "managementAgent.attachmentContent" | "mobile.management.attachmentContent"
        ) {
            let part = self
                .attachment_part(client_id, request_type, payload)
                .await?;
            self.start_deferred_request(client_id, request_id, request_type, part)?;
            return Ok(true);
        }
        if matches!(
            request_type,
            "managementAgent.renderDiagram" | "mobile.management.renderDiagram"
        ) {
            self.start_chat_diagram(client_id, request_id, request_type, payload)
                .await?;
            return Ok(true);
        }
        if request_type == "terminal.attach"
            && self
                .try_start_portable_attach(client_id, request_id, payload)
                .await?
        {
            return Ok(true);
        }
        if matches!(
            request_type,
            "mobile.agentHistory.search"
                | "mobile.agentHistory.preview"
                | "mobile.agentHistory.locate"
        ) {
            self.require_auth(client_id)?;
            self.require_request_allowed(client_id, request_type)?;
            self.start_mobile_history_read(client_id, request_id, request_type, payload)?;
            return Ok(true);
        }
        if let Some(ConditionalDeferredRoute::RuntimeSettingsUpdate(surface)) =
            route_policy.conditional_deferred
        {
            if payload.get("automation").is_some() {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                if surface == RuntimeSettingsUpdateSurface::Mobile {
                    validate_mobile_runtime_settings_payload(payload)?;
                }
                self.start_autostart_reconcile_update(client_id, request_id, payload)
                    .await?;
                return Ok(true);
            }
        }
        if self.try_start_serialized_runtime_mutation(
            client_id,
            request_id,
            request_type,
            payload,
        )? {
            return Ok(true);
        }
        if let Some(route) = route_policy.deferred_read {
            self.require_auth(client_id)?;
            self.require_request_allowed(client_id, request_type)?;
            DeferredReadRequestHandler::new(
                self.runtime_store.clone(),
                self.deferred_request_scheduler(),
                self.runtime_dir.clone(),
                self.history_search_state.clone(),
                self.deferred_read_actor_snapshot(route, payload),
            )
            .start(route, client_id, request_id, request_type, payload)?;
            return Ok(true);
        }
        if let Some(route) = route_policy.deferred_write {
            self.require_auth(client_id)?;
            self.require_request_allowed(client_id, request_type)?;
            match route {
                DeferredWriteRoute::ProjectRegister => {
                    ProjectRegistrationRequestHandler::new(
                        self.runtime_store.clone(),
                        self.deferred_request_scheduler(),
                    )
                    .start(client_id, request_id, request_type, payload)?;
                }
            }
            return Ok(true);
        }
        if let Some(route) = route_policy.coalesced_read {
            self.require_auth(client_id)?;
            self.require_request_allowed(client_id, request_type)?;
            match route {
                CoalescedReadRoute::WorkspaceSidebarSnapshot => {
                    self.start_workspace_sidebar_snapshot(client_id, request_id, request_type);
                }
            }
            return Ok(true);
        }
        if let Some(route) = route_policy.deferred_job {
            self.require_auth(client_id)?;
            self.require_request_allowed(client_id, request_type)?;
            let started = match route {
                DeferredJobRoute::CliRegistration(operation) => {
                    self.start_cli_registration_request(client_id, request_id, operation)?;
                    true
                }
                DeferredJobRoute::AgentQuota(operation) => match operation {
                    AgentQuotaOperation::QuotaSnapshot => {
                        self.start_agent_quota_request(client_id, request_id, payload)?;
                        true
                    }
                    AgentQuotaOperation::UsageSnapshot => {
                        self.start_agent_usage_request(client_id, request_id, payload)?;
                        true
                    }
                    AgentQuotaOperation::NativeUsageProfiles => {
                        self.start_native_usage_profiles_request(client_id, request_id, payload)?;
                        true
                    }
                    AgentQuotaOperation::FetchClaudeTui => {
                        self.start_agent_quota_claude_tui_request(client_id, request_id, payload)?;
                        true
                    }
                    AgentQuotaOperation::ConsumeCodexResetCredit => {
                        self.start_agent_quota_codex_reset_request(client_id, request_id, payload)
                            .await?;
                        true
                    }
                },
                DeferredJobRoute::AiText(operation) => match operation {
                    AiTextOperation::AgentTitle => {
                        self.request_agent_title(client_id, request_id, payload)
                            .await?;
                        true
                    }
                    AiTextOperation::WorkspaceIdentity => {
                        self.start_ai_assist_workspace_identity(client_id, request_id, payload)?;
                        true
                    }
                    AiTextOperation::SpeechMessage => {
                        self.start_ai_assist_speech_message(client_id, request_id, payload)?;
                        true
                    }
                    AiTextOperation::NativeSpeechMessage => {
                        self.start_native_speech_message(client_id, request_id, payload)?;
                        true
                    }
                    AiTextOperation::DiscoverModels => {
                        self.start_ai_assist_model_diagnostic(
                            client_id, request_id, payload, false,
                        )?;
                        true
                    }
                    AiTextOperation::TestSummaryModel => {
                        self.start_ai_assist_model_diagnostic(
                            client_id, request_id, payload, true,
                        )?;
                        true
                    }
                },
                DeferredJobRoute::AiDictation(operation) => match operation {
                    AiDictationOperation::LocalTranscribe => {
                        self.start_ai_dictation(client_id, request_id, payload)
                            .await?;
                        true
                    }
                    AiDictationOperation::NativeRemoteTranscribe => {
                        self.start_native_remote_dictation(client_id, request_id, payload)
                            .await?;
                        true
                    }
                    AiDictationOperation::MobileTranscribe => {
                        self.try_start_mobile_ai_dictation(client_id, request_id, payload)
                            .await?
                    }
                },
                DeferredJobRoute::Workspace(operation) => match operation {
                    WorkspaceDeferredOperation::CreateManaged => {
                        let mut request: ManagedWorkspaceCreateRequest = parse_payload(payload)?;
                        request.setup_script_directory = self.setup_script_directory();
                        self.start_managed_workspace_create(client_id, request_id, request);
                        true
                    }
                    WorkspaceDeferredOperation::RunSetup => {
                        let workspace_id = require_string_key(payload, "id")?;
                        let copies_only = payload
                            .get("copiesOnly")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        self.start_workspace_setup(
                            client_id,
                            request_id,
                            workspace_id,
                            copies_only,
                        );
                        true
                    }
                    WorkspaceDeferredOperation::StorageImpact => {
                        let workspace_id = require_string_key(payload, "id")?;
                        let active_workspace_id = payload
                            .get("activeWorkspaceId")
                            .and_then(Value::as_str)
                            .filter(|value| !value.trim().is_empty())
                            .map(str::to_string);
                        self.start_workspace_storage_measurement(
                            client_id,
                            request_id,
                            workspace_id,
                            active_workspace_id,
                            payload
                                .get("closeSessions")
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                        );
                        true
                    }
                },
                DeferredJobRoute::Terminal(operation) => match operation {
                    TerminalDeferredOperation::Write => {
                        self.queue_terminal_input(client_id, request_id, payload)?
                    }
                    TerminalDeferredOperation::WriteVerified => {
                        self.queue_verified_agent_input(client_id, request_id, payload)?
                    }
                    TerminalDeferredOperation::InterruptVerified => {
                        self.queue_verified_agent_interrupt(client_id, request_id, payload)?
                    }
                    TerminalDeferredOperation::MobileInterruptVerified => {
                        self.queue_mobile_verified_agent_interrupt(client_id, request_id, payload)?
                    }
                    TerminalDeferredOperation::MobileSteerVerified => {
                        self.queue_mobile_verified_agent_prompt(client_id, request_id, payload)?
                    }
                    TerminalDeferredOperation::WriteObserved => {
                        self.queue_observed_terminal_input(client_id, request_id, payload)?
                    }
                    TerminalDeferredOperation::WriteExternalAttach => {
                        self.queue_external_attach_input(client_id, request_id, payload)?
                    }
                    TerminalDeferredOperation::PulseConfigure => {
                        self.start_terminal_pulse_configuration(client_id, request_id, payload)
                            .await?;
                        true
                    }
                },
                DeferredJobRoute::AgentSkill(AgentSkillOperation::Install) => {
                    self.start_skill_install_request(client_id, request_id, payload)?;
                    true
                }
            };
            return Ok(started);
        }
        if let Some(route) = route_policy.mobile_deferred {
            self.require_auth(client_id)?;
            self.require_request_allowed(client_id, request_type)?;
            match route {
                MobileDeferredRoute::PromptImage(operation) => {
                    self.start_mobile_prompt_image_request(
                        client_id,
                        request_id,
                        operation,
                        request_type,
                        payload,
                    )?;
                }
                MobileDeferredRoute::PromptFile(operation) => {
                    self.start_mobile_prompt_file_request(
                        client_id,
                        request_id,
                        operation,
                        request_type,
                        payload,
                    )?;
                }
                MobileDeferredRoute::WorkspaceFile(operation) => {
                    self.start_mobile_workspace_file_request(
                        client_id,
                        request_id,
                        operation,
                        request_type,
                        payload,
                    )?;
                }
            }
            return Ok(true);
        }
        match route_policy.conditional_deferred {
            Some(ConditionalDeferredRoute::AutomationPolicyShow)
                if payload
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("show")
                    == "show"
                    && payload.get("run").and_then(Value::as_str).is_none() =>
            {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                let runtime_store = self.runtime_store.clone();
                self.start_deferred_request(
                    client_id,
                    request_id,
                    request_type,
                    load_automation_policy_show(runtime_store, payload.clone()),
                )?;
                Ok(true)
            }
            Some(ConditionalDeferredRoute::MobileNetworkSnapshot)
                if payload.get("includeNetworkStatus").and_then(Value::as_bool) != Some(false) =>
            {
                self.require_auth(client_id)?;
                self.require_request_allowed(client_id, request_type)?;
                self.start_mobile_network_snapshot(client_id, request_id)
                    .await?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

#[cfg(test)]
#[path = "deferred_requests_tests.rs"]
mod deferred_requests_tests;
