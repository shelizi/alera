//! The Host actor, its state and the command dispatch.
//! Everything imported here is what the sibling modules see through `use super::*;`.

use super::*;

pub(super) use std::collections::{HashMap, HashSet};
pub(super) use std::net::Ipv4Addr;
pub(super) use std::path::PathBuf;
pub(super) use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};
pub(super) use std::time::{Duration, Instant};

pub(super) use alera_core::runtime::{
    prepare_private_runtime_directory, RuntimeStore, SshBootstrapStatus,
};
pub(super) use anyhow::Result;
pub(super) use serde_json::{json, Value};
pub(super) use tokio::net::TcpListener;
pub(super) use tokio::sync::mpsc::error::TrySendError;
pub(super) use tokio::sync::mpsc::{self, UnboundedSender};
pub(super) use tokio::sync::Notify;
pub(super) use tokio::task::JoinHandle;

pub(super) use crate::agent_status::{
    start_agent_integrations, start_fx_herdr_receiver, start_hook_receiver,
};
pub(super) use crate::terminal_host::client::{
    connection_loop, ClientFrame, ClientHandle, CLIENT_TERMINAL_OUT_QUEUE_CAPACITY,
};
pub(super) use crate::terminal_host::control_file;
pub(super) use crate::terminal_host::history_repository::TerminalHostHistoryRepository;
pub(super) use crate::terminal_host::host_error::{HostError, HostResult};
pub(super) use crate::terminal_host::orchestration::agent_presence::AgentPresenceRegistry;
pub(super) use crate::terminal_host::orchestration::coordinator_loop::CoordinatorHandle;
pub(super) use crate::terminal_host::orchestration::message_delivery::skips_auto_enter;
pub(super) use crate::terminal_host::orchestration::message_waiters::MessageWaiterRegistry;
use crate::terminal_host::protocol::{error_response, ok_response};
pub(super) use crate::terminal_host::protocol::{event, TerminalHostConfig};
pub(super) use crate::terminal_host::runtime_owner;
pub(super) use crate::terminal_host::session::{PtyWriteCompletion, Session};
pub(super) use crate::terminal_host::sleep_detector::SleepDetector;

pub(super) use super::client_accept_loop::spawn_accept_loop;

pub(super) use super::resource_requests::ResourceMonitorState;

/// Delay before a debounced checkpoint write fires.
pub(super) const CHECKPOINT_DELAY: Duration = Duration::from_secs(5);

pub(super) const OUTPUT_BATCH_DELAY: Duration = Duration::from_millis(8);
pub(super) const OUTPUT_RESYNC_RETRY_DELAY: Duration = Duration::from_millis(16);
pub(super) const DURABLE_OUTPUT_BATCH_DELAY: Duration = Duration::from_millis(100);
pub(crate) const TERMINAL_INPUT_BACKPRESSURE_CODE: &str = "terminal_input_backpressure";
/// Cap coalesced PTY→client batches so a verbose agent/build cannot grow an
/// unbounded `output_batch` between timer flushes (early flush when exceeded).
pub(super) const OUTPUT_BATCH_MAX_BYTES: usize = 64 * 1024;
pub(super) const ORCHESTRATION_ACTIVITY_WRITE_INTERVAL: Duration = Duration::from_secs(30);

pub(super) struct ClientState {
    pub(super) handle: ClientHandle,
    pub(super) authenticated: bool,
    pub(super) binary_frames: bool,
    pub(super) kind: ClientKind,
    pub(super) local_role: client_delivery::LocalClientRole,
    pub(super) mobile_device_id: Option<String>,
    pub(super) mobile_device_name: Option<String>,
    pub(super) cloud_device_id: Option<String>,
    pub(super) relay_client_id: Option<String>,
    /// Verified peer IP of a direct mobile gateway socket. Never logged.
    pub(super) peer_ip: Option<String>,
    /// What a desktop app calls itself, when it says so.
    pub(super) app_version: Option<String>,
    /// Set for a phone that wants to hear about notices of the group chat.
    pub(super) follows_notices: Option<room_notice_feed::NoticeFollower>,
}

pub(super) struct SshBootstrapJobState {
    pub(super) job_id: String,
    pub(super) target_id: String,
    pub(super) status: SshBootstrapStatus,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) cancel_notify: Arc<Notify>,
}

pub(super) async fn wait_for_ssh_bootstrap_cancellation(
    cancel: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
) {
    loop {
        if cancel.load(Ordering::Acquire) {
            return;
        }
        cancel_notify.notified().await;
    }
}

pub(super) struct ServerActor {
    pub(super) runtime_dir: PathBuf,
    pub(super) control_file_path: PathBuf,
    pub(super) token: String,
    pub(super) config: TerminalHostConfig,
    pub(super) history: TerminalHostHistoryRepository,
    pub(super) runtime_store: RuntimeStore,
    pub(super) automation_wake: Arc<Notify>,
    pub(super) automations_active: bool,
    pub(super) sessions: HashMap<String, Session>,
    pub(super) ssh_bootstrap_jobs: HashMap<String, SshBootstrapJobState>,
    pub(super) project_clone_jobs: HashMap<String, tokio::sync::oneshot::Sender<()>>,
    pub(super) session_names: crate::agent_status::SessionNames,
    pub(super) agent_title_jobs: HashMap<String, agent_title_generation::AgentTitleJob>,
    pub(super) agent_report_jobs: HashMap<String, agent_report_summary::AgentReportJob>,
    pub(super) agent_report_queue: std::collections::VecDeque<agent_report_summary::ReportRequest>,
    pub(super) agent_report_results:
        std::collections::VecDeque<agent_report_summary::AgentReportResult>,
    pub(super) managed_workspace_jobs: usize,
    pub(super) mutation_queue: runtime_mutation_queue::RuntimeMutationQueue,
    pub(super) agent_quota_cache: Option<(Instant, u64, Value)>,
    pub(super) quota_retries: super::quota_retries::QuotaRetries,
    pub(super) agent_quota_fetch_coalescer: host_service_agent_quota::AgentQuotaFetchCoalescer,
    /// The stored readings per quota period, as far as estimates use them.
    /// They never leave the Host.
    pub(super) agent_quota_pace: crate::agent_quota::QuotaPaceHistory,
    pub(super) configuration_transfers: configuration_transfers::ConfigurationTransfers,
    pub(super) account_push: account_push_state::AccountPushState,
    pub(super) clients: HashMap<u64, ClientState>,
    pub(super) mobile_prompt_file_uploads: HashMap<u64, HashSet<String>>,
    pub(super) mobile_prompt_image_uploads: HashMap<u64, HashSet<String>>,
    pub(super) agent_presence: AgentPresenceRegistry,
    pub(super) mcp_ui: mcp_ui_requests::McpUiControlState,
    pub(super) management_agent: crate::management_agent::ManagementAgent,
    pub(super) access_desk: Arc<AccessDesk>,
    pub(super) bot_schedules: management_bot_requests::BotScheduler,
    pub(super) bot_wakes: bot_wake_queue::BotWakeQueue,
    pub(super) rooms: room_delivery::RoomCourier,
    pub(super) orchestration_waiters: MessageWaiterRegistry,
    pub(super) orchestration_delivery_in_flight: HashSet<String>,
    pub(super) orchestration_delivery_backpressured: HashSet<String>,
    pub(super) orchestration_output_activity: orchestration_output_activity::OutputActivity,
    pub(super) pending_dispatch_installs:
        HashMap<String, dispatch_context_install::PendingDispatchContext>,
    /// Runs with a drift probe parked off the actor; the probe completion
    /// resumes the dispatch round. One in-flight probe per run.
    pub(super) pending_drift_probes: HashSet<String>,
    pub(super) coordinators: HashMap<String, CoordinatorHandle>,
    pub(super) resources: ResourceMonitorState,
    pub(super) agent_identity_probe: agent_identity_probe::AgentIdentityProbe,
    pub(super) claude_interrupts: claude_interrupt::ClaudeInterrupts,
    pub(super) terminal_pulses: terminal_pulse::TerminalPulseManager,
    pub(super) codex: Option<codex_app_server::CodexAppServer>,
    pub(super) codex_starting: Option<codex_server_startup::CodexServerStartup>,
    pub(super) inbox: UnboundedSender<ServerCommand>,
    pub(super) deferred_admission: Arc<deferred_admission::DeferredAdmission>,
    pub(super) language_approvals: mobile_workspace_file_requests::LocalLanguageApprovals,
    pub(super) workspace_sidebar_snapshots:
        workspace_sidebar_requests::WorkspaceSidebarSnapshotState,
    pub(super) history_search_state: crate::agent_session_history_service::HistorySearchState,
    pub(super) next_client_id: Arc<AtomicU64>,
    pub(super) mobile_gateway: Option<JoinHandle<()>>,
    pub(super) shutdown_gen: u64,
    pub(super) shutdown_timer: lifecycle::ShutdownTimer,
    pub(super) disposed: bool,
}

impl ServerActor {
    pub(super) async fn handle(&mut self, command: ServerCommand) {
        match command {
            command @ (ServerCommand::RelayActivity { .. }
            | ServerCommand::RelayStatus { .. }
            | ServerCommand::RelayClientConnected { .. }
            | ServerCommand::RelayClientLine { .. }) => self.handle_relay_command(command).await,
            ServerCommand::DesktopClient { id } => {
                self.rooms.typed.desktops.insert(id);
            }
            ServerCommand::ExternalAccessChanged => self.external_changed().await,
            ServerCommand::ConnectorsChanged => {
                self.broadcast_authenticated_local(event("connectorsChanged", json!({})))
            }
            ServerCommand::ExternalWakeChanged { bot_id } => self.notice_bot_work(&bot_id),
            ServerCommand::ExternalWakeUnclaimed {
                assignment_id,
                attempt,
            } => self.announce_unclaimed_wake(&assignment_id, attempt).await,
            ServerCommand::ExternalReply {
                client_id,
                request_id,
                result,
            } => self.client_write(
                client_id,
                match result {
                    Ok(value) => ok_response(request_id, value),
                    Err(error) => error_response(request_id, &error),
                },
            ),
            ServerCommand::PeerWork {
                peer,
                kind,
                payload,
                reply,
            } => {
                if !reply.is_closed() {
                    Box::pin(self.take_peer_request(peer, &kind, payload, reply)).await;
                }
            }
            ServerCommand::PeerResultRead {
                peer,
                command,
                outcome,
                reply,
            } => {
                Box::pin(self.end_peer_result(peer, &command, outcome, reply)).await;
            }
            ServerCommand::PeerFileWritten { written, reply } => {
                // Also stored when the other computer left in the meantime.
                let _ = reply.send(Box::pin(self.end_peer_file(*written)).await);
            }
            ServerCommand::RemoteFilesPrepared {
                client_id,
                request_id,
                request,
                phone,
                prepared,
            } => {
                let finished = self.finish_remote_files(client_id, phone, *request, prepared);
                let result = Box::pin(finished).await;
                self.finish_deferred_request(client_id, request_id, result);
            }
            ServerCommand::RemoteMessagePrepared {
                client_id,
                request_id,
                payload,
                prepared,
            } => {
                let result =
                    Box::pin(self.finish_remote_message_files(client_id, &payload, prepared)).await;
                self.finish_deferred_request(client_id, request_id, result);
            }
            ServerCommand::PeerPoll => {
                self.cleanup_peer_files_if_due().await;
                self.look_at_peer_work().await;
                self.expire_remote_messages().await;
                self.settle_lost_orders().await;
                self.tell_remote_leads().await;
                self.carry_remote_messages();
                self.poll_peer_work();
            }
            ServerCommand::RemoteWorkChanged => {
                self.tell_remote_leads().await;
                self.notice_room(None);
            }
            ServerCommand::RemoteHostSeen {
                account,
                runtime_id,
                state,
            } => self.remote_host_seen(account, runtime_id, state),
            ServerCommand::HeldPeerListRequest {
                client_id,
                request_id,
                payload,
            } => Box::pin(self.answer_held_peer_list(client_id, request_id, payload)).await,
            ServerCommand::PeerAccessChanged => self.peer_access_changed(),
            ServerCommand::PeerHostAsked {
                client_id,
                request_id,
                result,
            } => self.peer_host_asked(client_id, request_id, result),
            ServerCommand::ClientConnected {
                id,
                handle,
                kind,
                peer_ip,
            } => {
                self.clients.insert(
                    id,
                    ClientState {
                        handle,
                        authenticated: false,
                        binary_frames: false,
                        kind,
                        local_role: client_delivery::LocalClientRole::Cli,
                        mobile_device_id: None,
                        mobile_device_name: None,
                        cloud_device_id: None,
                        relay_client_id: None,
                        peer_ip,
                        app_version: None,
                        follows_notices: None,
                    },
                );
            }
            ServerCommand::ClientLine { id, line } => self.handle_line(id, line).await,
            ServerCommand::BotScheduleTick => {
                let _slow = slow_work::SlowWork::watch("botScheduleTick");
                self.handle_bot_schedule_tick().await
            }
            ServerCommand::BotWakeTick => {
                let _slow = slow_work::SlowWork::watch("botWakeTick");
                self.handle_bot_wake_tick(chrono::Utc::now()).await
            }
            ServerCommand::RoomTick => {
                let _slow = slow_work::SlowWork::watch("roomTick");
                self.handle_room_tick(chrono::Utc::now()).await;
                self.keep_lead_online().await;
            }
            ServerCommand::LeadTick => self.keep_lead_online().await,
            ServerCommand::QuestionsChanged => self.look_at_question_tabs().await,
            ServerCommand::RoomWorkerInterrupted(id) => {
                self.handle_room_worker_interrupted(&id).await
            }
            ServerCommand::TerminalModelMenuChanged {
                workspace_id,
                tab_id,
                session_id,
            } => self.notify_terminal_model_changed(&workspace_id, &tab_id, &session_id),
            ServerCommand::RoomNoticesLook => self.tell_notice_followers().await,
            ServerCommand::RoomNotice(notice) => self.handle_room_notice(*notice).await,
            ServerCommand::RoomFilesFound => self.show_found_files(),
            ServerCommand::RoomChangesFound(project) => self.notice_room(Some(&project)),
            ServerCommand::CachesRead(read) => {
                self.handle_caches_read(read, chrono::Utc::now()).await
            }
            ServerCommand::RoomWorkerStep {
                assignment,
                text,
                said_at,
            } => {
                self.handle_room_worker_step(&assignment, &text, said_at)
                    .await
            }
            ServerCommand::ConversationLinkRead { old, new, linked } => {
                self.handle_conversation_link(old, new, linked).await
            }
            ServerCommand::BotWorkerStillWaiting(id) => {
                self.handle_bot_worker_still_waiting(&id, chrono::Utc::now())
                    .await
            }
            ServerCommand::WorkerFolderTrust(watch) => self.handle_worker_folder_trust(watch).await,
            ServerCommand::ManagementAgentFinished => {
                self.schedule_shutdown_if_idle();
                self.keep_lead_online().await;
            }
            ServerCommand::ManagementSessionChanged(session_id) => {
                self.notice_management_session(&session_id).await;
                self.notice_room_of(&session_id).await;
                self.tell_about_tools(&session_id).await;
            }
            ServerCommand::AdmittedClientLine {
                id,
                line,
                permit,
                byte_permit,
            } => {
                self.handle_line(id, line).await;
                drop(byte_permit);
                drop(permit);
            }
            ServerCommand::ClientDisconnected { id, reason } => {
                self.account_push.relay_presence.remove(&id);
                self.dispose_client_with_reason(id, reason).await;
            }
            ServerCommand::MobileStatusFinished {
                client_id,
                request_id,
                payload,
            } => {
                self.finish_mobile_network_snapshot(client_id, request_id, payload);
            }
            ServerCommand::WorkspaceSidebarSnapshotFinished { result } => {
                self.finish_workspace_sidebar_snapshot(result);
            }
            ServerCommand::ProjectRegistrationPrepared {
                client_id,
                request_id,
                result,
            } => {
                self.finish_project_registration(client_id, request_id, result)
                    .await;
            }
            ServerCommand::DeferredRequestFinished {
                client_id,
                request_id,
                result,
            } => {
                self.finish_deferred_request(client_id, request_id, result);
            }
            ServerCommand::RoomMessagesFound {
                client_id,
                request_id,
                for_phone,
                found,
            } => {
                self.handle_room_messages_found(client_id, request_id, for_phone, *found)
                    .await
            }
            ServerCommand::ManagementHistorySearchFinished {
                client_id,
                request_id,
                lease,
                revision,
                result,
            } => {
                self.finish_management_history_search(
                    client_id, request_id, lease, revision, result,
                )
                .await;
            }
            ServerCommand::ManagementLookupFinished {
                client_id,
                request_id,
                lease,
                result,
            } => {
                self.finish_management_lookup(client_id, request_id, lease, result);
            }
            ServerCommand::HeldAgentMessage {
                client_id,
                request_id,
                payload,
                until,
            } => {
                self.send_or_hold_agent_message(client_id, request_id, payload, until)
                    .await;
            }
            ServerCommand::ReconnectedAgents(found) => self.restore_reconnected_agents(found).await,
            ServerCommand::HeldWorkerStart(held) => self.finish_held_worker_start(held).await,
            ServerCommand::HeldLeadFiles(held) => Box::pin(self.finish_held_lead_files(held)).await,
            ServerCommand::AgentChangesCounted {
                client_id,
                request_id,
                closing,
                changes,
            } => {
                self.finish_closing(client_id, request_id, closing, changes)
                    .await;
            }
            ServerCommand::PortableAttachPrepared { job, window } => {
                self.finish_portable_attach(job, window).await;
            }
            ServerCommand::DispatchContextInstalled {
                dispatch_id,
                generation,
                result,
            } => {
                self.finish_dispatch_context_install(dispatch_id, generation, result)
                    .await;
            }
            ServerCommand::Pty {
                session_id,
                instance_id,
                event,
                handled,
            } => {
                self.handle_pty_instance_event(session_id, instance_id, event)
                    .await;
                let _ = handled.send(());
            }
            ServerCommand::OutputBatchTick {
                session_id,
                generation,
            } => self.handle_output_batch_tick(session_id, generation),
            ServerCommand::OutputResyncTick {
                session_id,
                client_id,
            } => self.handle_output_resync_tick(session_id, client_id),
            ServerCommand::DurableOutputBatchTick {
                session_id,
                generation,
            } => self.handle_durable_output_batch_tick(session_id, generation),
            ServerCommand::ClaudeInterruptTick(session) => {
                self.handle_claude_interrupt_tick(session)
            }
            ServerCommand::ClaudeInterruptRead {
                event,
                instance,
                since,
                interrupted,
            } => {
                self.handle_claude_interrupt_read(event, instance, since, interrupted)
                    .await
            }
            ServerCommand::VibeInterruptTick {
                session_id,
                instance_id,
            } => {
                self.handle_vibe_interrupt_tick(session_id, instance_id)
                    .await
            }
            ServerCommand::CheckpointTick {
                session_id,
                generation,
            } => self.handle_checkpoint_tick(session_id, generation).await,
            ServerCommand::ShutdownTick { generation } => {
                self.handle_shutdown_tick(generation).await
            }
            ServerCommand::RequestedShutdown => self.dispose().await,
            ServerCommand::RequestedRestart => self.dispose().await,
            ServerCommand::AgentHookEvent { event } => self.handle_agent_hook_event(event).await,
            ServerCommand::SshBootstrapProgress { progress } => {
                self.handle_ssh_bootstrap_progress(progress)
            }
            ServerCommand::SshBootstrapFinished {
                target_id,
                job_id,
                status,
            } => self.handle_ssh_bootstrap_finished(target_id, job_id, status),
            ServerCommand::ManagedWorkspaceCreated {
                client_id,
                request_id,
                result,
            } => {
                self.handle_managed_workspace_created(client_id, request_id, result)
                    .await
            }
            ServerCommand::WorkspaceStorageMeasured {
                client_id,
                request_id,
                result,
            } => self.handle_workspace_storage_measured(client_id, request_id, result),
            ServerCommand::WorkspaceSetupFinished {
                client_id,
                request_id,
                result,
            } => {
                self.handle_workspace_setup_finished(client_id, request_id, result)
                    .await
            }
            ServerCommand::AgentTitleReady { tab_id, id } => {
                self.start_agent_title(tab_id, id).await
            }
            ServerCommand::AgentTitleFinished { tab_id, id, result } => {
                self.finish_agent_title(tab_id, id, result).await
            }
            ServerCommand::AgentReportFinished { handle, id, result } => {
                self.finish_agent_report(handle, id, result).await
            }
            ServerCommand::AiAssistFinished {
                client_id,
                request_id,
                result,
            } => self.handle_ai_assist_finished(client_id, request_id, result),
            ServerCommand::AiDictationFinished {
                client_id,
                request_id,
                result,
            } => self.handle_ai_dictation_finished(client_id, request_id, result),
            ServerCommand::MobileWorkspaceWatchChanged {
                root,
                generation,
                filenames_changed,
            } => {
                self.handle_mobile_workspace_watch_changed(&root, generation, filenames_changed);
            }
            ServerCommand::MobileWorkspaceFileFinished {
                client_id,
                request_id,
                operation,
                changed_workspace,
                result,
            } => {
                self.handle_mobile_workspace_file_finished(
                    client_id, request_id, operation, result,
                );
                if let Some(workspace_id) = changed_workspace {
                    self.broadcast_workspace_files_fallback(&workspace_id, true);
                }
            }
            ServerCommand::MobilePromptFileFinished {
                client_id,
                request_id,
                operation,
                upload_id,
                result,
            } => self.handle_mobile_prompt_file_finished(
                client_id,
                request_id,
                operation,
                upload_id.as_deref(),
                result,
            ),
            ServerCommand::MobilePromptImageFinished {
                client_id,
                request_id,
                operation,
                upload_id,
                result,
            } => self.handle_mobile_prompt_image_finished(
                client_id,
                request_id,
                operation,
                upload_id.as_deref(),
                result,
            ),
            ServerCommand::QuotaCalibrated { generation, rows } => {
                self.finish_quota_calibration(generation, rows).await
            }
            ServerCommand::QuotaRetryDue { row, attempt } => self.start_quota_retry(row, attempt),
            ServerCommand::QuotaRetried {
                row,
                signature,
                result,
            } => self.finish_quota_retry(row, signature, result),
            ServerCommand::AgentQuotaFinished {
                client_id,
                request_id,
                environment_signature,
                partial,
                result,
            } => self.handle_agent_quota_finished(
                client_id,
                request_id,
                environment_signature,
                partial,
                result,
            ),
            ServerCommand::ManagementQuotasFinished {
                client_id,
                request_id,
                environment_signature,
                enabled_providers,
                details,
                dispatch_order_mode,
                dispatch_order,
                generation,
                token,
                result,
            } => self.handle_management_quotas_finished(
                management_quota_requests::ManagementQuotasFinished {
                    client_id,
                    request_id,
                    environment_signature,
                    enabled_providers,
                    details,
                    dispatch_order_mode,
                    dispatch_order,
                    generation: &generation,
                    token: &token,
                    result,
                },
            ),
            ServerCommand::WorkUseRead(read) => {
                self.finish_work_usage(*read, chrono::Utc::now()).await
            }
            ServerCommand::RunningWorkSampled {
                assignment_id,
                turn_id,
                turn_started_at,
                agent,
                native_id,
                result,
                sampled_at,
            } => {
                self.finish_running_work_sample(
                    assignment_id,
                    turn_id,
                    turn_started_at,
                    agent,
                    native_id,
                    result,
                    sampled_at,
                )
                .await
            }
            ServerCommand::LeadTurnUsageRead {
                chat_id,
                agent,
                native_id,
                started_at,
                ended_at,
                result,
            } => {
                self.finish_lead_turn_usage(
                    chat_id,
                    agent,
                    native_id,
                    started_at,
                    ended_at,
                    result,
                    chrono::Utc::now(),
                )
                .await
            }
            ServerCommand::AgentQuotaClaudeTuiFinished {
                client_id,
                request_id,
                environment_signature,
                result,
            } => self.handle_agent_quota_claude_tui_finished(
                client_id,
                request_id,
                environment_signature,
                result,
            ),
            ServerCommand::AgentQuotaCodexResetFinished {
                client_id,
                request_id,
                environment_signature,
                result,
            } => self.handle_agent_quota_codex_reset_finished(
                client_id,
                request_id,
                environment_signature,
                result,
            ),
            ServerCommand::HostToolFinished {
                client_id,
                request_id,
                result,
                operation_id,
                skill,
            } => self.handle_host_tool_finished(client_id, request_id, result, operation_id, skill),
            ServerCommand::AutostartReconcileFinished {
                client_id,
                request_id,
                value,
                result,
            } => self.handle_autostart_reconcile_finished(client_id, request_id, value, result),
            ServerCommand::RuntimeMutationFinished(finished) => {
                self.handle_runtime_mutation_finished(finished).await
            }
            ServerCommand::WorkspaceRemovalProgress {
                client_id,
                workspace_id,
                step,
            } => self.client_write(
                client_id,
                crate::terminal_host::protocol::event(
                    "workspaceRemovalProgress",
                    serde_json::json!({ "workspaceId": workspace_id, "step": step }),
                ),
            ),
            ServerCommand::PrepareRuntimeMutation {
                client_id,
                request,
                completion,
            } => {
                let result = self.prepare_runtime_mutation(client_id, &request).await;
                let _ = completion.send(result);
            }
            ServerCommand::OrchestrationWaitTimeout {
                waiter_id,
                effective_timeout_ms,
            } => {
                self.handle_orchestration_wait_timeout(waiter_id, effective_timeout_ms)
                    .await
            }
            ServerCommand::OrchestrationStateWaitPoll(waiter_id) => {
                self.handle_orchestration_state_wait_poll(waiter_id).await
            }
            ServerCommand::OrchestrationDeferredEnter {
                session_id,
                session_instance_id,
                message_ids,
                force_submit,
            } => {
                self.handle_orchestration_deferred_enter(
                    session_id,
                    session_instance_id,
                    message_ids,
                    force_submit,
                )
                .await
            }
            ServerCommand::VerifyPeerSubmit {
                session_id,
                instance,
                agent,
                reply,
            } => {
                let allowed = self.peer_submit_allowed(session_id, instance, agent);
                let allowed = Box::pin(allowed).await;
                let _ = reply.send(allowed);
            }
            ServerCommand::PeerStartupCheck {
                session_id,
                instance,
            } => {
                self.check_peer_startup(session_id, instance).await;
            }
            ServerCommand::TerminalStartupInput {
                session_id,
                session_instance_id,
                interactive_shell,
                command,
                peer_prompt,
            } => self.handle_terminal_startup_input(
                session_id,
                session_instance_id,
                interactive_shell,
                command,
                peer_prompt,
            ),
            ServerCommand::TerminalStartupSubmit {
                session_id,
                session_instance_id,
            } => self.handle_terminal_startup_submit(session_id, session_instance_id),
            ServerCommand::TerminalPulseFileChanged {
                workspace_id,
                watcher_generation,
                event_sequence,
            } => self.handle_terminal_pulse_file_changed(
                &workspace_id,
                watcher_generation,
                event_sequence,
            ),
            ServerCommand::TerminalPulseWatcherStarted {
                workspace_id,
                generation,
                result,
            } => {
                self.handle_terminal_pulse_watcher_started(workspace_id, generation, result)
                    .await
            }
            ServerCommand::TerminalPulseWatcherFailed {
                workspace_id,
                watcher_generation,
                error,
            } => {
                self.handle_terminal_pulse_watcher_failed(&workspace_id, watcher_generation, &error)
            }
            ServerCommand::TerminalPulseDue {
                session_id,
                session_instance_id,
                generation,
            } => self.handle_terminal_pulse_due(session_id, session_instance_id, generation),
            ServerCommand::ProjectCloneChanged { job_id } => {
                self.handle_project_clone_changed(job_id)
            }
            ServerCommand::ProjectCloneFinished { job_id } => {
                self.handle_project_clone_finished(job_id).await
            }
            ServerCommand::CoordinatorTick { run_id } => self.handle_coordinator_tick(run_id).await,
            ServerCommand::CoordinatorDriftProbed { run_id, drift } => {
                self.handle_coordinator_drift_probed(run_id, drift).await
            }
            ServerCommand::ResourceSampleTick => self.handle_resource_sample_tick(),
            ServerCommand::ResourceSampleReady { snapshot } => {
                self.handle_resource_sample_ready(snapshot)
            }
            ServerCommand::AgentIdentityProbeTick => self.handle_agent_identity_probe_tick(),
            ServerCommand::AgentIdentityProbeReady { observed } => {
                self.handle_agent_identity_probe_ready(observed);
                self.report_resumed_agents().await;
                self.look_at_reconnected_agents().await;
            }
            ServerCommand::AutomationTick { completed } => {
                self.handle_automation_tick().await;
                // Acknowledge even when dispatch returned early (for example
                // while a workspace mutation owns the runtime).
                let _ = completed.send(());
            }
            ServerCommand::CodexMessage { .. } => {}
            ServerCommand::CodexMalformed { reason } => {
                tracing::warn!(reason, "Codex app-server returned malformed JSON");
            }
            ServerCommand::CodexProcessExited { reason } => {
                tracing::warn!(reason, "Codex app-server exited");
                self.codex = None;
                self.codex_starting = None;
            }
            ServerCommand::Account(command) => self.handle_account_command(command).await,
            ServerCommand::Push(command) => self.handle_push_command(command),
        }
    }
}
