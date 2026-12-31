use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

use alera_core::runtime::{prepare_private_runtime_directory, RuntimeStore, SshBootstrapStatus};
use anyhow::Result;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::agent_status::{start_agent_integrations, start_fx_herdr_receiver, start_hook_receiver};
use crate::terminal_host::client::{
    connection_loop, ClientFrame, ClientHandle, CLIENT_TERMINAL_OUT_QUEUE_CAPACITY,
};
use crate::terminal_host::control_file;
use crate::terminal_host::history_repository::TerminalHostHistoryRepository;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::orchestration::agent_presence::AgentPresenceRegistry;
use crate::terminal_host::orchestration::coordinator_loop::CoordinatorHandle;
use crate::terminal_host::orchestration::message_delivery::skips_auto_enter;
use crate::terminal_host::orchestration::message_waiters::MessageWaiterRegistry;
use crate::terminal_host::protocol::{event, TerminalHostConfig};
use crate::terminal_host::runtime_owner;
use crate::terminal_host::session::{PtyWriteCompletion, Session};
use crate::terminal_host::sleep_detector::SleepDetector;

use client_accept_loop::spawn_accept_loop;

use resource_requests::ResourceMonitorState;

mod acceptance_check_lookup;
mod account_device_requests;
mod account_push_state;
mod account_requests;
#[cfg(test)]
mod account_requests_tests;
#[cfg(test)]
mod actor_test_harness;
mod agent_activity_requests;
#[cfg(test)]
mod agent_activity_requests_tests;
mod agent_cache_reading;
#[cfg(test)]
mod agent_cache_reading_tests;
mod agent_changes_note;
mod agent_context_agy;
mod agent_context_checkpoint;
mod agent_context_copilot;
mod agent_context_transcript;
mod agent_history_resume;
mod agent_history_transcript;
mod agent_hook_events;
mod agent_hook_settings;
mod agent_hook_watch;
mod agent_identity_probe;
mod agent_key_screen;
mod agent_keys;
#[cfg(test)]
mod agent_keys_tests;
mod agent_model_switch;
mod agent_model_switch_plan;
#[cfg(test)]
mod agent_model_switch_tests;
mod agent_models;
mod agent_profile_catalog_requests;
mod agent_profile_launch_requests;
mod agent_prompt_composition;
mod agent_report_summary;
mod agent_resume_settings;
mod agent_session_history_requests;
#[cfg(test)]
mod agent_settings_contract_tests;
#[cfg(test)]
mod agent_settings_contract_tests_runtime_settings;
mod agent_spawn_install;
mod agent_title_context;
mod agent_title_events;
mod agent_title_generation;
#[cfg(all(test, unix))]
mod agent_title_provider_tests;
mod agent_title_state;
#[cfg(test)]
mod agent_title_tests;
mod agent_waiting_prompts;
mod agent_work_screen;
mod agy_background_input;
mod ai_assist_command_execution;
mod ai_assist_failure_detail;
mod ai_assist_fx_plan;
mod ai_assist_grok_plan;
mod ai_assist_model_defaults;
mod ai_assist_open_code;
mod ai_assist_requests;
mod ai_assist_speech_message;
mod ai_assist_workspace_identity;
mod ai_dictation_credentials;
mod ai_dictation_openai;
mod ai_dictation_remote_requests;
pub(crate) mod ai_dictation_requests;
mod attachment_content;
#[cfg(test)]
mod attachment_content_tests;
mod automation_actor;
mod automation_catalog_requests;
mod automation_definition_requests;
mod automation_dispatch;
mod automation_policy_requests;
mod automation_request_authorization;
mod automation_request_routes;
mod automation_requests;
mod automation_run_target_requests;
mod automation_scheduler;
mod background_agent_opening;
mod bot_chat_delivery;
mod bot_dispatch_order;
#[cfg(test)]
mod bot_dispatch_order_tests;
mod bot_followed_agents;
#[cfg(test)]
mod bot_followed_agents_tests;
mod bot_lead_work;
mod bot_merge_batches;
#[cfg(test)]
mod bot_merge_batches_tests;
mod bot_quota_history;
mod bot_quota_recovered;
#[cfg(test)]
mod bot_quota_recovered_tests;
mod bot_quota_recovery;
#[cfg(test)]
mod bot_quota_recovery_tests;
mod bot_quota_thresholds;
#[cfg(test)]
mod bot_quota_thresholds_tests;
mod bot_quota_use_up;
#[cfg(test)]
mod bot_quota_use_up_tests;
mod bot_reminder_message;
mod bot_report_format;
#[cfg(test)]
mod bot_report_format_tests;
mod bot_status_overview;
#[cfg(test)]
mod bot_status_overview_tests;
mod bot_takeover;
#[cfg(test)]
mod bot_takeover_tests;
mod bot_unaccepted_work;
mod bot_wake_limit;
#[cfg(test)]
mod bot_wake_limit_tests;
mod bot_wake_message;
mod bot_wake_queue;
#[cfg(test)]
mod bot_wake_queue_tests;
mod bot_work_requests;
#[cfg(test)]
mod bot_work_requests_tests;
mod bot_work_tools;
#[cfg(test)]
mod bot_work_tools_tests;
mod bot_work_usage;
mod bot_worker_background;
#[cfg(test)]
mod bot_worker_background_tests;
mod bot_worker_dispatch;
#[cfg(test)]
mod bot_worker_dispatch_tests;
mod bot_worker_limit;
#[cfg(test)]
mod bot_worker_limit_tests;
mod bot_worker_tracking;
#[cfg(test)]
mod bot_worker_tracking_tests;
mod bot_worker_watch;
#[cfg(test)]
mod bot_worker_watch_tests;
mod branch_favorites_tool;
mod checkpoint_timer;
mod claude_interrupt;
mod client_accept_loop;
mod client_delivery;
mod client_dispose;
mod codex_app_server;
mod codex_app_server_session_state;
mod codex_dictation;
mod codex_resume_identity;
mod codex_server_startup;
mod configuration_requests;
mod configuration_transfers;
#[cfg(test)]
mod continued_bot_work_tests;
mod coordinator_dispatch;
#[cfg(test)]
mod coordinator_drift_probe_tests;
mod coordinator_requests;
mod coordinator_stall_policy;
mod declared_catalog_requests;
mod deferred_admission;
#[cfg(test)]
mod deferred_admission_load_bench;
mod deferred_admission_metrics;
#[cfg(test)]
mod deferred_admission_tests;
#[cfg(test)]
mod deferred_admission_tests_delayed_timers;
#[cfg(test)]
mod deferred_project_requests_tests;
mod deferred_read_requests;
mod deferred_request_scheduler;
mod deferred_requests;
#[cfg(test)]
mod deferred_requests_tests;
mod disconnect_reason;
mod dispatch_context_continuations;
mod dispatch_context_install;
#[cfg(test)]
mod dispatch_context_install_tests;
#[cfg(test)]
mod dispatch_context_install_tests_startup_recovery;
mod dispatch_profiles;
mod external_attach_requests;
mod first_agent_message;
mod folder_trust_prompt;
mod handed_over_chat;
mod host_problems;
mod host_service_agent_integrations;
mod host_service_agent_quota;
mod host_service_agent_quota_codex_reset;
mod host_service_agent_quota_partial;
#[cfg(test)]
mod host_service_autostart_tests;
mod host_service_requests;
mod host_status;
#[cfg(test)]
mod host_status_tests;
mod idle_dispatch_reminder;
#[cfg(test)]
mod idle_dispatch_reminder_tests;
mod keep_warm;
mod keep_warm_asking;
mod keep_warm_plan;
#[cfg(test)]
mod keep_warm_tests;
mod lead_check;
#[cfg(test)]
mod lead_check_tests;
mod lead_quota_reading;
mod lead_rotation;
mod lead_schedule_tools;
mod lead_settings_requests;
#[cfg(test)]
mod lead_settings_requests_tests;
#[cfg(test)]
mod lead_todo_and_timer_tests;
mod lead_todo_requests;
mod legacy_bot_work;
mod lifecycle;
mod local_native_terminal_checkpoint;
#[cfg(test)]
mod managed_workspace_cleanup_tests;
mod managed_workspace_requests;
mod management_access_desk;
mod management_action_requests;
mod management_agent_requests;
mod management_bot_requests;
mod management_branch_requests;
mod management_change_notices;
mod management_history_requests;
mod management_lookups;
mod management_mcp_requests;
mod management_mobile_requests;
mod management_quota_requests;
mod management_session_names;
mod management_session_requests;
mod management_tool_callers;
#[cfg(test)]
mod mcp_agent_focus_tests;
mod mcp_agent_requests;
#[cfg(test)]
mod mcp_cross_project_navigation_tests;
mod mcp_history_search;
#[cfg(test)]
mod mcp_settings_ack_tests;
mod mcp_terminal_search;
mod mcp_ui_requests;
mod merge_lane;
mod mobile_agent_terminal_requests;
mod mobile_device_pairing_requests;
mod mobile_gateway_replacement;
mod mobile_gateway_surface;
mod mobile_hello_requests;
#[cfg(test)]
mod mobile_relay_presence_tests;
mod mobile_terminal_requests;
#[cfg(test)]
mod mobile_terminal_viewport_tests;
mod mobile_workspace_file_paths;
mod mobile_workspace_file_requests;
mod named_file_looks;
mod orchestration_agent_spawn_requests;
mod orchestration_completion_requests;
#[cfg(test)]
mod orchestration_contract_tests;
#[cfg(test)]
mod orchestration_contract_tests_mutation_ids;
mod orchestration_delivery;
mod orchestration_dispatch_requests;
mod orchestration_gate_requests;
mod orchestration_message_requests;
mod orchestration_mutation_requests;
mod orchestration_output_activity;
mod orchestration_owned_spawn;
mod orchestration_policy_requests;
mod orchestration_profile_spawn;
mod orchestration_requests;
mod orchestration_run_requests;
mod orchestration_task_requests;
mod orchestration_terminal_requests;
mod orchestration_validation;
mod orchestration_wait_requests;
mod output_delivery;
#[cfg(test)]
mod output_resume_tests;
#[cfg(test)]
mod peer_access_interop_tests;
mod peer_access_requests;
mod peer_dispatch_shell;
mod peer_file_writing;
mod peer_files;
mod peer_lead_work;
mod peer_model_choice;
mod peer_startup;
mod peer_work;
mod pi_resume_checkpoint;
mod portable_attach;
#[cfg(test)]
mod private_cloud_interop_tests;
mod private_cloud_requests;
mod project_clone_requests;
#[cfg(test)]
mod project_contract_tests;
mod project_registration_requests;
mod project_requests;
mod prompt_file_requests;
mod prompt_file_store;
mod prompt_image_requests;
mod prompt_image_store;
mod pty_event_forwarder;
mod pty_events;
mod pty_events_session_lifecycle;
mod push_delivery;
mod queue_wait_histogram;
mod quota_screen;
mod reconnected_agents;
#[cfg(test)]
mod relay_catch_up_tests;
mod remote_files;
mod remote_agent_models;
mod remote_lead_courier;
mod remote_lead_files;
mod remote_lead_orders;
mod remote_lead_tools;
mod remote_lead_work;
#[cfg(test)]
mod remote_model_choice_tests;
mod remote_relay;
mod remote_room_work;
#[cfg(test)]
mod remote_room_work_tests;
#[cfg(test)]
mod remote_room_phone_tests;
mod remote_work;
mod report_pictures;
#[cfg(test)]
mod report_pictures_tests;
mod request_payloads;
#[cfg(test)]
mod request_policy_snapshot_tests;
mod request_route_policy;
mod request_table;
mod requests;
mod resource_requests;
mod resumed_agent_ready;
mod resumed_bot_work;
#[cfg(test)]
mod resumed_bot_work_tests;
mod room_agents;
#[cfg(test)]
mod room_agents_tests;
#[cfg(test)]
mod room_approval_tests;
mod room_attachments;
#[cfg(test)]
mod room_attachments_tests;
mod room_changes;
#[cfg(test)]
mod room_changes_tests;
mod room_citations;
#[cfg(test)]
mod room_citations_tests;
mod room_closing;
#[cfg(test)]
mod room_closing_tests;
mod room_commands;
#[cfg(test)]
mod room_commands_tests;
mod room_delivery;
#[cfg(test)]
mod room_delivery_accepted_tests;
#[cfg(test)]
mod room_delivery_tests;
mod room_file_links;
mod room_fuzzy_search;
mod room_handoff;
mod room_lead;
mod room_lead_changes;
mod room_lead_options;
mod room_lead_presence;
#[cfg(test)]
mod room_lead_tests;
mod room_live_replies;
#[cfg(test)]
mod room_live_replies_tests;
mod room_mentioned_files;
mod room_notice_feed;
#[cfg(test)]
mod room_notice_feed_tests;
mod room_notices;
#[cfg(test)]
mod room_notices_tests;
mod room_outline;
mod room_page;
#[cfg(test)]
mod room_page_tests;
mod room_prompt;
mod room_questions;
#[cfg(test)]
mod room_questions_tests;
mod room_requests;
mod room_review;
#[cfg(test)]
mod room_review_tests;
mod room_search;
mod room_search_excerpts;
#[cfg(test)]
mod room_search_tests;
mod room_terminals;
#[cfg(test)]
mod room_terminals_tests;
mod room_undo;
#[cfg(test)]
mod room_undo_tests;
mod room_updates;
mod room_waiting;
mod room_worker_start;
mod runtime_change_broadcasts;
mod runtime_metadata_requests;
mod runtime_mutation_barrier;
mod runtime_mutation_queue;
mod runtime_mutation_requests;
mod runtime_mutations;
mod server_command;
#[cfg(test)]
mod server_lifecycle_tests;
#[cfg(test)]
mod server_mobile_gateway_tests;
#[cfg(test)]
mod server_orchestration_tests;
#[path = "server_runner.rs"]
mod server_runner;
mod server_shutdown;
#[cfg(test)]
mod server_shutdown_tests;
#[cfg(test)]
mod server_ssh_bootstrap_tests;
#[cfg(test)]
mod server_test_support;
mod session_termination;
#[cfg(test)]
mod session_termination_tests;
mod slow_work;
mod ssh_bootstrap_jobs;
mod ssh_bootstrap_plan_requests;
mod ssh_target_requests;
mod tab_compatibility;
#[cfg(test)]
mod tab_compatibility_tests;
#[cfg(test)]
mod tab_layout_contract_tests;
#[cfg(test)]
mod tab_profile_launch_compatibility_tests;
#[cfg(test)]
mod terminal_contract_tests;
mod terminal_driver;
mod terminal_input_requests;
mod terminal_launch_defaults;
mod terminal_model_choices;
#[cfg(test)]
mod terminal_model_choices_tests;
mod terminal_model_menu;
mod terminal_model_menu_plan;
#[cfg(test)]
mod terminal_model_menu_tests;
mod terminal_model_picker;
mod terminal_model_picker_run;
mod terminal_model_picker_steps;
#[cfg(test)]
mod terminal_model_picker_tests;
mod terminal_prompt_rearm;
mod terminal_pulse;
mod terminal_session_requests;
mod terminal_spawn;
mod terminal_spawn_startup_delivery;
mod terminal_startup_commands;
mod terminal_startup_reconciliation;
mod terminal_tab_transfer;
mod turn_inputs;
mod vibe_title_interrupt;
#[cfg(test)]
mod wire_fixture_tests;
#[cfg(test)]
mod wire_fixture_tests_lifecycle;
#[cfg(test)]
mod wire_fixture_tests_lifecycle_hello;
#[cfg(test)]
mod wire_fixture_tests_requests;
#[cfg(test)]
mod wire_fixture_tests_requests_workspace;
#[cfg(test)]
mod wire_fixture_tests_stream;
mod work_places;
mod work_titles;
mod workbench_view_prefs_requests;
mod worker_choices;
mod worker_folder_trust;
mod workspace_activity_requests;
mod workspace_artifact_requests;
#[cfg(test)]
mod workspace_contract_tests;
mod workspace_relation_requests;
mod workspace_requests;
mod workspace_section_requests;
#[cfg(test)]
mod workspace_section_requests_tests;
mod workspace_sidebar_requests;
#[cfg(test)]
mod workspace_sidebar_requests_tests;
mod workspace_tab_requests;
mod worktree_file_names;

pub(crate) use disconnect_reason::DisconnectReason;
pub(crate) use local_native_terminal_checkpoint::portable_grok_home_for_launcher;
#[cfg(not(test))]
pub(crate) use local_native_terminal_checkpoint::portable_grok_installation_root_for_launcher;
pub use management_access_desk::AccessDesk;
#[cfg(test)]
pub(crate) use management_mobile_requests::mobile_fields as mobile_management_fields;
pub(crate) use request_route_policy::MobilePromptFileOperation;
pub(crate) use request_route_policy::MobilePromptImageOperation;
pub(crate) use request_route_policy::MobileWorkspaceFileOperation;
pub(crate) use request_table::{desktop_request, DesktopRequest};
pub use server_command::ServerCommand;

/// Delay before a debounced checkpoint write fires.
const CHECKPOINT_DELAY: Duration = Duration::from_secs(5);

const OUTPUT_BATCH_DELAY: Duration = Duration::from_millis(8);
const OUTPUT_RESYNC_RETRY_DELAY: Duration = Duration::from_millis(16);
const DURABLE_OUTPUT_BATCH_DELAY: Duration = Duration::from_millis(100);
pub(crate) const TERMINAL_INPUT_BACKPRESSURE_CODE: &str = "terminal_input_backpressure";
/// Cap coalesced PTY→client batches so a verbose agent/build cannot grow an
/// unbounded `output_batch` between timer flushes (early flush when exceeded).
const OUTPUT_BATCH_MAX_BYTES: usize = 64 * 1024;
const ORCHESTRATION_ACTIVITY_WRITE_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClientKind {
    Local,
    Mobile,
}

struct ClientState {
    handle: ClientHandle,
    authenticated: bool,
    binary_frames: bool,
    kind: ClientKind,
    local_role: client_delivery::LocalClientRole,
    mobile_device_id: Option<String>,
    mobile_device_name: Option<String>,
    cloud_device_id: Option<String>,
    relay_client_id: Option<String>,
    /// Verified peer IP of a direct mobile gateway socket. Never logged.
    peer_ip: Option<String>,
    /// What a desktop app calls itself, when it says so.
    app_version: Option<String>,
    /// Set for a phone that wants to hear about notices of the group chat.
    follows_notices: Option<room_notice_feed::NoticeFollower>,
}

struct SshBootstrapJobState {
    job_id: String,
    target_id: String,
    status: SshBootstrapStatus,
    cancel: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
}

async fn wait_for_ssh_bootstrap_cancellation(cancel: Arc<AtomicBool>, cancel_notify: Arc<Notify>) {
    loop {
        if cancel.load(Ordering::Acquire) {
            return;
        }
        cancel_notify.notified().await;
    }
}

pub use server_runner::{run_terminal_host_server, TerminalHostExit};

struct ServerActor {
    runtime_dir: PathBuf,
    control_file_path: PathBuf,
    token: String,
    config: TerminalHostConfig,
    history: TerminalHostHistoryRepository,
    runtime_store: RuntimeStore,
    automation_wake: Arc<Notify>,
    automations_active: bool,
    sessions: HashMap<String, Session>,
    ssh_bootstrap_jobs: HashMap<String, SshBootstrapJobState>,
    project_clone_jobs: HashMap<String, tokio::sync::oneshot::Sender<()>>,
    session_names: crate::agent_status::SessionNames,
    agent_title_jobs: HashMap<String, agent_title_generation::AgentTitleJob>,
    agent_report_jobs: HashMap<String, agent_report_summary::AgentReportJob>,
    agent_report_queue: std::collections::VecDeque<agent_report_summary::ReportRequest>,
    agent_report_results: std::collections::VecDeque<agent_report_summary::AgentReportResult>,
    managed_workspace_jobs: usize,
    mutation_queue: runtime_mutation_queue::RuntimeMutationQueue,
    agent_quota_cache: Option<(Instant, u64, Value)>,
    agent_quota_fetch_coalescer: host_service_agent_quota::AgentQuotaFetchCoalescer,
    /// The stored readings per quota period, as far as estimates use them.
    /// They never leave the Host.
    agent_quota_pace: crate::agent_quota::QuotaPaceHistory,
    configuration_transfers: configuration_transfers::ConfigurationTransfers,
    account_push: account_push_state::AccountPushState,
    clients: HashMap<u64, ClientState>,
    mobile_prompt_file_uploads: HashMap<u64, HashSet<String>>,
    mobile_prompt_image_uploads: HashMap<u64, HashSet<String>>,
    agent_presence: AgentPresenceRegistry,
    mcp_ui: mcp_ui_requests::McpUiControlState,
    management_agent: crate::management_agent::ManagementAgent,
    access_desk: Arc<AccessDesk>,
    bot_schedules: management_bot_requests::BotScheduler,
    bot_wakes: bot_wake_queue::BotWakeQueue,
    rooms: room_delivery::RoomCourier,
    orchestration_waiters: MessageWaiterRegistry,
    orchestration_delivery_in_flight: HashSet<String>,
    orchestration_delivery_backpressured: HashSet<String>,
    orchestration_output_activity: orchestration_output_activity::OutputActivity,
    pending_dispatch_installs: HashMap<String, dispatch_context_install::PendingDispatchContext>,
    /// Runs with a drift probe parked off the actor; the probe completion
    /// resumes the dispatch round. One in-flight probe per run.
    pending_drift_probes: HashSet<String>,
    coordinators: HashMap<String, CoordinatorHandle>,
    resources: ResourceMonitorState,
    agent_identity_probe: agent_identity_probe::AgentIdentityProbe,
    claude_interrupts: claude_interrupt::ClaudeInterrupts,
    terminal_pulses: terminal_pulse::TerminalPulseManager,
    codex: Option<codex_app_server::CodexAppServer>,
    codex_starting: Option<codex_server_startup::CodexServerStartup>,
    inbox: UnboundedSender<ServerCommand>,
    deferred_admission: Arc<deferred_admission::DeferredAdmission>,
    language_approvals: mobile_workspace_file_requests::LocalLanguageApprovals,
    workspace_sidebar_snapshots: workspace_sidebar_requests::WorkspaceSidebarSnapshotState,
    history_search_state: crate::agent_session_history_service::HistorySearchState,
    next_client_id: Arc<AtomicU64>,
    mobile_gateway: Option<JoinHandle<()>>,
    shutdown_gen: u64,
    shutdown_timer: lifecycle::ShutdownTimer,
    disposed: bool,
}

impl ServerActor {
    async fn handle(&mut self, command: ServerCommand) {
        match command {
            command @ (ServerCommand::RelayActivity { .. }
            | ServerCommand::RelayStatus { .. }
            | ServerCommand::RelayClientConnected { .. }
            | ServerCommand::RelayClientLine { .. }) => self.handle_relay_command(command).await,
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
                let result = Box::pin(self.finish_remote_message_files(client_id, &payload, prepared))
                    .await;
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
                generation,
                token,
                result,
            } => self.handle_management_quotas_finished(
                management_quota_requests::ManagementQuotasFinished {
                    client_id,
                    request_id,
                    environment_signature,
                    enabled_providers,
                    generation: &generation,
                    token: &token,
                    result,
                },
            ),
            ServerCommand::WorkUseRead(read) => {
                self.finish_work_usage(*read, chrono::Utc::now()).await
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
