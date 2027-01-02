use super::step_times::StepTimes;
use super::*;

#[path = "server_runner/priority_command_queue.rs"]
mod priority_command_queue;
use priority_command_queue::PriorityCommandQueue;

#[derive(Debug, Clone, Copy)]
pub enum TerminalHostExit {
    Shutdown,
    Restart(TerminalHostConfig),
}

/// Run the persistent terminal host until it shuts down (idle timeout or the
/// last session terminating). Binds a loopback socket, publishes the control
/// file, and serves clients.
pub async fn run_terminal_host_server(
    runtime_dir: PathBuf,
    control_file_path: PathBuf,
    token: String,
    config: TerminalHostConfig,
    handoff_owner: Option<runtime_owner::RuntimeOwnerIdentity>,
    log_level: &str,
) -> Result<TerminalHostExit> {
    let startup = |stage: &str, message: &str| {
        crate::terminal_host::diagnostics::startup_event(&runtime_dir, "INFO", stage, message);
    };
    let mut times = StepTimes::new("startup");
    startup("prepare-directory", "preparing private runtime directory");
    prepare_private_runtime_directory(&runtime_dir)?;
    // Ownership must be established before opening stores or constructing any
    // account service. A rejected duplicate host must not touch profile state.
    let _runtime_owner = if let Some(expected_owner) = handoff_owner {
        runtime_owner::RuntimeOwnerGuard::acquire_handoff(&runtime_dir, expected_owner)?
    } else {
        runtime_owner::RuntimeOwnerGuard::acquire(&runtime_dir)?
    };
    startup("owner-acquired", "exclusive runtime ownership acquired");
    crate::terminal_host::diagnostics::init(
        crate::terminal_host::diagnostics::DiagnosticsConfig::new(&runtime_dir)
            .with_level(log_level),
    );
    tracing::info!(target: "alera.host", pid = std::process::id(), "runtime ownership acquired; initializing stores");
    times.lap("prepare");
    startup("open-history", "opening terminal history database");
    let history = TerminalHostHistoryRepository::open(&runtime_dir).await?;
    times.lap("history");
    startup("open-runtime-store", "opening runtime database");
    let runtime_store = RuntimeStore::open(&runtime_dir).await?;
    times.lap("runtimeStore");
    // Resolve local limits before creating the actor or restoring sessions.
    let mut config = config;
    use alera_core::desktop_settings_contract::{
        HOST_DETACHED_SHUTDOWN_PATH, HOST_EMPTY_SHUTDOWN_PATH, HOST_SCROLLBACK_PATH,
    };
    for (path, field) in [
        (HOST_SCROLLBACK_PATH, &mut config.scrollback_bytes),
        (
            HOST_EMPTY_SHUTDOWN_PATH,
            &mut config.empty_shutdown_delay_seconds,
        ),
        (
            HOST_DETACHED_SHUTDOWN_PATH,
            &mut config.detached_session_shutdown_delay_seconds,
        ),
    ] {
        match runtime_store
            .resolve_desktop_terminal_host_value(path, *field)
            .await
        {
            Ok(value) => *field = value,
            Err(error) => {
                tracing::warn!(%error, path, "Could not load saved terminal Host limit; keeping startup value")
            }
        }
    }
    config.restore_snapshot_bytes = config.restore_snapshot_bytes.min(config.scrollback_bytes);
    runtime_store.retire_removed_features().await?;
    let history_sync_ticker = crate::agent_history_sync::spawn(
        runtime_store.clone(),
        runtime_dir.join("agent-history-snapshots"),
    );
    let wrappers_of = runtime_dir.clone();
    tokio::task::spawn_blocking(move || crate::agent_status::clean_codex_wrappers(&wrappers_of));
    // Best effort: an unnormalized root still works for most callers, while a
    // host that refuses to start takes every terminal down with it.
    if let Err(error) = runtime_store.normalize_verbatim_root_paths().await {
        tracing::warn!(%error, "could not normalize verbatim workspace root paths");
    }
    if let Err(error) = runtime_store.forget_unfinished_sends().await {
        tracing::warn!(%error, "words that were on their way to an Agent were not marked");
    }
    crate::hosted_review_retention::reconcile(&runtime_store).await;

    crate::automation_autostart::reconcile_runtime_autostart(&runtime_store, &runtime_dir).await;
    crate::computer_name::load(&runtime_store).await;
    let account_push =
        account_push_state::AccountPushState::new(runtime_dir.clone(), runtime_store.clone())
            .await?;
    times.lap("settings");
    startup("bind-listener", "binding loopback runtime socket");
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = listener.local_addr()?.port();
    control_file::write_control_file(&control_file_path, port, &token, config.persistent)?;
    control_file::delete_dead_control_files(&runtime_dir, &control_file_path);
    startup(
        "control-published",
        &format!("runtime control published on loopback port {port}"),
    );

    let (inbox, mut rx) = mpsc::unbounded_channel::<ServerCommand>();
    let _ = inbox.send(ServerCommand::PeerPoll);
    let shutdown_signal = spawn_termination_listener(inbox.clone());
    let automation_wake = Arc::new(Notify::new());
    let automation_ticker = automation_scheduler::spawn(
        runtime_store.clone(),
        inbox.clone(),
        automation_wake.clone(),
    );
    crate::terminal_host::connectors::spawn(
        runtime_store.clone(),
        Arc::new(crate::terminal_host::connectors::SystemSecrets::new(
            &runtime_dir,
            account_push.service.runtime_id(),
        )),
        inbox.clone(),
    );
    let session_names = crate::agent_status::SessionNames::default();
    if let Err(error) =
        start_hook_receiver(&runtime_dir, inbox.clone(), session_names.clone()).await
    {
        tracing::warn!("alera agent hook receiver unavailable: {error}");
    }
    if let Err(error) = start_fx_herdr_receiver(&runtime_dir, inbox.clone()).await {
        tracing::warn!("alera fx lifecycle receiver unavailable: {error}");
    }
    let next_client_id = Arc::new(AtomicU64::new(1));
    // Reserve a bounded number of localhost request commands globally across
    // clients; completions, PTY callbacks, shutdown, and relay commands never
    // acquire these permits, so backpressure cannot self-deadlock the actor.
    let ingress_admission = Arc::new(
        crate::terminal_host::client::LocalClientIngressAdmission::new(
            crate::terminal_host::client::LOCAL_CLIENT_PENDING_COMMAND_LIMIT,
            crate::terminal_host::client::MAX_LOCAL_PENDING_REQUEST_BYTES,
        ),
    );
    spawn_accept_loop(
        listener,
        inbox.clone(),
        next_client_id.clone(),
        ingress_admission,
    );

    tokio::spawn(async {
        // Variables first: the PATH cache is filled from the same probe.
        let _ = crate::login_shell_environment::login_shell_variables().await;
        let _ = crate::login_shell_environment::login_shell_path_segments().await;
    });

    tokio::spawn(super::dispatch_profiles::look_for_installed_agents(
        runtime_store.clone(),
    ));

    let language_approvals =
        mobile_workspace_file_requests::LocalLanguageApprovals::load(&runtime_dir).await;
    host_status::host_started_at();
    let mut actor = ServerActor {
        runtime_dir,
        control_file_path,
        token,
        config,
        history,
        runtime_store,
        automation_wake,
        automations_active: false,
        sessions: HashMap::new(),
        ssh_bootstrap_jobs: HashMap::new(),
        project_clone_jobs: HashMap::new(),
        session_names,
        agent_title_jobs: HashMap::new(),
        agent_report_jobs: HashMap::new(),
        agent_report_queue: std::collections::VecDeque::new(),
        agent_report_results: std::collections::VecDeque::new(),
        managed_workspace_jobs: 0,
        mutation_queue: Default::default(),
        agent_quota_cache: None,
        quota_retries: Default::default(),
        agent_quota_fetch_coalescer: Default::default(),
        agent_quota_pace: Default::default(),
        configuration_transfers: Default::default(),
        account_push,
        clients: HashMap::new(),
        mobile_prompt_file_uploads: HashMap::new(),
        mobile_prompt_image_uploads: HashMap::new(),
        agent_presence: AgentPresenceRegistry::default(),
        mcp_ui: Default::default(),
        management_agent: Default::default(),
        access_desk: Default::default(),
        bot_schedules: Default::default(),
        bot_wakes: Default::default(),
        rooms: Default::default(),
        orchestration_waiters: MessageWaiterRegistry::default(),
        orchestration_delivery_in_flight: HashSet::new(),
        orchestration_delivery_backpressured: HashSet::new(),
        orchestration_output_activity: Default::default(),
        pending_dispatch_installs: HashMap::new(),
        pending_drift_probes: HashSet::new(),
        coordinators: HashMap::new(),
        resources: ResourceMonitorState::default(),
        agent_identity_probe: Default::default(),
        claude_interrupts: Default::default(),
        terminal_pulses: Default::default(),
        codex: None,
        codex_starting: None,
        language_approvals,
        deferred_admission: Arc::new(super::deferred_admission::DeferredAdmission::default()),
        workspace_sidebar_snapshots: Default::default(),
        history_search_state: Default::default(),
        inbox,
        next_client_id,
        mobile_gateway: None,
        shutdown_gen: 0,
        shutdown_timer: Default::default(),
        disposed: false,
    };
    times.lap("listener");
    let hook_settings = actor.runtime_store.agent_status_hook_settings().await?;
    let hook_runtime_dir = actor.runtime_dir.clone();
    let hook_warnings = tokio::task::spawn_blocking(move || {
        start_agent_integrations(&hook_runtime_dir, &hook_settings)
    })
    .await
    .unwrap_or_else(|error| vec![error.to_string()]);
    for warning in hook_warnings {
        tracing::warn!("alera agent integration warning: {warning}");
    }
    times.lap("agentIntegrations");
    if let Err(error) = actor.restart_mobile_gateway().await {
        tracing::warn!("alera mobile gateway unavailable: {}", error.wire_message());
    }
    times.lap("mobileGateway");
    actor.restart_remote_relay().await;
    times.lap("remoteRelay");
    actor.reconcile_interrupted_project_clones().await;
    times.lap("projectClones");
    let restored = actor.restore_terminals_at_startup().await;
    times.lap("restoreTerminals");
    actor.recover_orphaned_dispatch_startups().await;
    times.lap("dispatchRecovery");
    if actor.account_push.push_enabled
        && actor.account_push.service.local_account().await?.is_some()
    {
        actor.start_push_subscription_sync(None);
    }
    // A deferred setup script deletes itself when it finishes, so anything
    // still here outlived the host that wrote it and its terminal is gone. An
    // agent prompt script never deletes itself, so the same sweep is the only
    // thing that clears one.
    if let Some(directory) = actor.setup_script_directory() {
        crate::worktree_setup_script::remove_stale_setup_scripts(&directory);
        crate::agent_prompt_stdin_script::remove_stale_agent_prompt_scripts(&directory);
    }
    actor.automations_active = actor.runtime_store.has_active_automations().await?
        || !actor
            .runtime_store
            .list_active_automation_runs()
            .await?
            .is_empty();
    // Before messages and wakes, which would start a Bot that already runs.
    actor.wire_management_session_listener();
    times.lap("automations");
    let heard = actor.take_over_bots().await;
    times.lap("takeOverBots");
    actor.recover_bot_work().await;
    // The commands of external Agents ended with the Host that ran them.
    if let Err(error) = actor
        .runtime_store
        .lose_external_commands(chrono::Utc::now())
        .await
    {
        tracing::warn!("the commands of external agents were not closed: {error}");
    }
    times.lap("botWork");
    actor.start_rooms().await;
    times.lap("rooms");
    actor.start_bot_schedules(&heard).await;
    times.lap("schedules");
    actor.schedule_shutdown_if_idle();
    crate::terminal_host::diagnostics::startup_event(
        &actor.runtime_dir,
        "INFO",
        "ready",
        "runtime actor ready to accept requests",
    );
    let timed = times.finish();
    tracing::info!(
        target: "alera.host",
        pid = std::process::id(),
        port,
        version = crate::terminal_host::runtime_build_info::version(),
        took_ms = timed.took_ms,
        steps = %timed.steps,
        terminals_reconnected = restored.reconnected,
        terminals_started = restored.started,
        terminals_failed = restored.failed,
        terminals_unreached = restored.unreached,
        // count/total ms/slowest ms of each kind of step.
        terminal_times = %restored.times,
        "runtime host ready"
    );

    // Lives with the loop rather than the actor: it describes the machine the
    // host is running on, not any of the state the actor owns.
    let mut sleep_detector = SleepDetector::default();
    let mut exit = TerminalHostExit::Shutdown;
    let mut control_lookahead = PriorityCommandQueue::default();
    while let Some(command) = next_actor_command(&mut rx, &mut control_lookahead).await {
        if let Some(slept) = sleep_detector.observe() {
            // The first thing to happen after a wake says so, which is what
            // keeps a lid closed overnight from being read later as a freeze.
            tracing::info!(
                "alera terminal host resumed after {}s of system sleep",
                slept.as_secs()
            );
        }
        if matches!(&command, ServerCommand::RequestedRestart) {
            exit = TerminalHostExit::Restart(actor.config);
        }
        actor.handle(command).await;
        if actor.disposed {
            break;
        }
    }
    automation_ticker.abort();
    let _ = automation_ticker.await;
    history_sync_ticker.abort();
    let _ = history_sync_ticker.await;
    if let Some(shutdown_signal) = shutdown_signal {
        shutdown_signal.abort();
    }
    Ok(exit)
}

/// Look ahead at no more than 64 pending messages. An urgent shutdown/restart
/// can bypass an already enqueued burst without changing the single actor's
/// ownership or disrupting ordinary ClientConnected/ClientLine ordering.
/// The upstream inbox is still unbounded: this is control-plane prioritization,
/// not an ingress memory cap.
async fn next_actor_command(
    rx: &mut mpsc::UnboundedReceiver<ServerCommand>,
    buffer: &mut PriorityCommandQueue<ServerCommand>,
) -> Option<ServerCommand> {
    if buffer.is_empty() {
        buffer.push(rx.recv().await?);
    }
    while buffer.len() < PriorityCommandQueue::<ServerCommand>::MAX_LOOKAHEAD {
        match rx.try_recv() {
            Ok(command) => buffer.push(command),
            Err(mpsc::error::TryRecvError::Empty | mpsc::error::TryRecvError::Disconnected) => {
                break;
            }
        }
    }
    buffer.next(|command| {
        matches!(
            command,
            ServerCommand::RequestedShutdown | ServerCommand::RequestedRestart
        )
    })
}

// These queue-specific tests stay adjacent to their algorithm; the Unix
// signal listener implementations follow because they are platform-specific.
#[allow(clippy::items_after_test_module)]
#[cfg(test)]
mod priority_receiver_tests {
    use super::*;

    #[tokio::test]
    async fn shutdown_bypasses_a_burst_of_client_lines_without_reordering_them() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        for id in 0..32 {
            tx.send(ServerCommand::ClientLine {
                id,
                line: r#"{"type":"test.fill","payload":{}}"#.into(),
            })
            .unwrap();
        }
        tx.send(ServerCommand::RequestedShutdown).unwrap();
        let mut buffer = PriorityCommandQueue::default();
        assert!(matches!(
            next_actor_command(&mut rx, &mut buffer).await,
            Some(ServerCommand::RequestedShutdown)
        ));
        for id in 0..32 {
            let Some(ServerCommand::ClientLine { id: actual, .. }) =
                next_actor_command(&mut rx, &mut buffer).await
            else {
                panic!("expected FIFO client line");
            };
            assert_eq!(actual, id);
        }
    }

    #[tokio::test]
    async fn restart_keeps_precedence_and_bounded_buffer_does_not_lose_commands() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        for id in 0..128 {
            tx.send(ServerCommand::ClientLine {
                id,
                line: "noop".into(),
            })
            .unwrap();
        }
        tx.send(ServerCommand::RequestedRestart).unwrap();
        drop(tx);
        let mut buffer = PriorityCommandQueue::default();
        let mut observed = Vec::new();
        while let Some(command) = next_actor_command(&mut rx, &mut buffer).await {
            assert!(buffer.len() <= PriorityCommandQueue::<ServerCommand>::MAX_LOOKAHEAD);
            match command {
                ServerCommand::ClientLine { id, .. } => observed.push(id),
                ServerCommand::RequestedRestart => observed.push(999),
                _ => panic!("unexpected command"),
            }
        }
        assert_eq!(observed.iter().filter(|id| **id == 999).count(), 1);
        assert!(observed.iter().position(|id| *id == 999).unwrap() < 128);
        assert_eq!(
            observed
                .into_iter()
                .filter(|id| *id != 999)
                .collect::<Vec<_>>(),
            (0..128).collect::<Vec<_>>()
        );
    }
}

#[cfg(unix)]
fn spawn_termination_listener(
    inbox: mpsc::UnboundedSender<ServerCommand>,
) -> Option<tokio::task::JoinHandle<()>> {
    use tokio::signal::unix::{signal, SignalKind};

    let mut terminate = match signal(SignalKind::terminate()) {
        Ok(signal) => signal,
        Err(error) => {
            tracing::warn!("alera runtime host could not listen for SIGTERM: {error}");
            return None;
        }
    };
    Some(tokio::spawn(async move {
        terminate.recv().await;
        let _ = inbox.send(ServerCommand::RequestedShutdown);
    }))
}

#[cfg(not(unix))]
fn spawn_termination_listener(
    _inbox: mpsc::UnboundedSender<ServerCommand>,
) -> Option<tokio::task::JoinHandle<()>> {
    None
}
