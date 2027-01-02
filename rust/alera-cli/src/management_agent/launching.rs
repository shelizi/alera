//! Starting the program of a conversation and ending it.
use super::*;

pub(super) struct Run {
    pub(super) shared: Shared,
    pub(super) commands: mpsc::Sender<Command>,
    pub(super) task: JoinHandle<()>,
    pub(super) persistence: Option<SessionPersistence>,
}

pub(super) struct RunStartOptions {
    pub(super) provider: ManagementProvider,
    pub(super) executable: Option<PathBuf>,
    pub(super) cwd: PathBuf,
    pub(super) resume: Option<(String, ManagementConnection)>,
    pub(super) enable_mcp: bool,
    pub(super) persistence: Option<SessionPersistence>,
    pub(super) on_session_changed: Option<Arc<dyn Fn(String) + Send + Sync>>,
    pub(super) tool_caller: Caller,
    /// The request of an editor assistant, if it becomes one.
    pub(super) editor: editor_assistant::SharedDraft,
}

struct RunProcessOptions {
    provider: ManagementProvider,
    executable: Option<PathBuf>,
    cwd: PathBuf,
    resume: Option<(String, ManagementConnection)>,
    persistence: Option<SessionPersistence>,
    editor: editor_assistant::SharedDraft,
}

impl Run {
    pub(super) fn request_stop(&self) {
        let mut s = state(&self.shared);
        if !s.phase.active() || s.phase == Phase::Stopping {
            return;
        }
        let setup = s.phase == Phase::Starting;
        s.phase = Phase::Stopping;
        revoke_run_admission(&mut s);
        s.shutdown_outcome = Some("pending");
        // During uncertain session setup no live command consumer exists.
        // Abort that generation, preserving the durable creation fence.
        if setup || self.commands.try_send(Command::Stop).is_err() {
            s.shutdown_outcome = Some(if setup {
                "forcedDuringSetup"
            } else {
                "forcedQueueUnavailable"
            });
            self.task.abort();
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(super) struct FinishGuard {
    pub(super) shared: Shared,
    pub(super) notify: Option<Box<dyn FnOnce() + Send>>,
}

impl Drop for FinishGuard {
    fn drop(&mut self) {
        {
            let mut s = state(&self.shared);
            if s.phase.active() {
                s.phase = if s.phase == Phase::Stopping {
                    Phase::Stopped
                } else {
                    Phase::Failed
                };
                if s.phase == Phase::Failed && s.error.is_none() {
                    s.error = Some("Management agent stopped unexpectedly".into());
                }
                if s.shutdown_outcome == Some("pending") {
                    s.shutdown_outcome = Some("unconfirmed");
                }
            }
            revoke_run_admission(&mut s);
            s.announce();
        }
        if let Some(notify) = self.notify.take() {
            notify();
        }
    }
}

async fn run_process(
    shared: Shared,
    options: RunProcessOptions,
    receiver: mpsc::Receiver<Command>,
    _guard: FinishGuard,
) {
    let RunProcessOptions {
        provider,
        executable,
        cwd,
        resume,
        persistence,
        editor,
    } = options;
    state(&shared).announce();
    let result = async {
        // Do not block the server actor on directory ACLs / executable discovery.
        let path = cwd.clone();
        let (resume, kept) = resume.unzip();
        let (launch, problem): (Launch, _) = tokio::task::spawn_blocking(move || {
            alera_core::runtime::prepare_private_runtime_directory(&path)?;
            let found = find_launch(provider, executable, kept, Patience::Start);
            let why = found.problem.map_or(AcpError::InvalidLaunch, AcpError::NoProgram);
            // Also with an adapter: why this chat does not use the program.
            found.launch.map(|launch| (launch, found.problem)).ok_or(why)
        })
        .await
        .map_err(|_| AcpError::Failed)??;
        state(&shared).native_problem = problem;
        state(&shared).connection = Some(launch.connection);
        let mark = editor_assistant::editor_mark_of(persistence.as_ref()).await?;
        // A Devin editor assistant is not handed to a Worker: a Host that took
        // it over would not know what holds it.
        let devin = match &mark {
            Some(_) => {
                editor_assistant::devin_model(provider, launch.connection, persistence.as_ref())
                    .await?
            }
            None => None,
        };
        let mut process = match &devin {
            Some(model) => {
                let arguments = devin_editor::arguments(model);
                let options = devin_editor::settings_arguments(&cwd)?;
                AcpProcess::spawn_with_arguments(
                    provider,
                    &launch.executable,
                    &cwd,
                    env!("CARGO_PKG_VERSION"),
                    &options,
                    &arguments,
                )
                .await?
            }
            None => {
                AcpProcess::launch(provider, &launch, &cwd, env!("CARGO_PKG_VERSION"), false,
                    keeping::kept(&cwd, persistence.as_ref())).await?
            }
        };
        let held = devin.is_some();
        if held {
            state(&shared).devin_editor = Some(devin_editor::DevinEditor::new(editor));
        }
        state(&shared).steering = process.session.steering();
        let result = async {
            let generation = state(&shared).generation.clone();
            let mut servers = management_mcp_servers(&shared, &cwd, provider)?;
            if let Some(root) = mark {
                editor_assistant::limit_to_editor(&mut servers, provider, launch.connection, root)?;
            }
            // Every conversation shows what the user may write next. A Bot
            // says it in its answer, which takes no request of its own.
            let answers_with_it = crate::management_bot_instructions::ask_for_next(&cwd);
            state(&shared).reported.reply.on = answers_with_it;
            if persistence.is_some() && !answers_with_it && !held {
                process.session.want_suggestions().await?;
            }
            state(&shared).stage = if resume.is_some() {
                "sessionLoad"
            } else {
                "sessionNew"
            };
            if let Some(p) = &persistence {
                if resume.is_some() && !process.session.capabilities.load_session {
                    return Err(acp::ProtocolError::LoadUnsupported.into());
                }
                state(&shared).stage = "historyBind";
                p.store
                    .begin_management_open_through(
                        &p.id,
                        &generation,
                        resume.as_deref(),
                        launch.connection,
                    )
                    .await
                    .map_err(|_| AcpError::Storage)?;
            }
            state(&shared).stage = if resume.is_some() {
                "sessionLoad"
            } else {
                "sessionNew"
            };
            let mut replay = process
                .session
                .open(&cwd, &servers, resume.as_deref())
                .await?;
            if let Some(p) = &persistence {
                state(&shared).stage = "historyBind";
                bind_opened_management_session(p, &generation, &process.session, &replay).await?;
            }
            if !held && resume.is_none() && provider.preferred_management_mode().is_some() {
                if state(&shared).phase == Phase::Stopping {
                    return Err(AcpError::Failed);
                }
                state(&shared).stage = "sessionConfig";
                let (confirmed, updates) = process.session.apply_preferred_management_mode().await?;
                replay.extend(updates);
                if !confirmed {
                    state(&shared).config_change_error = Some(std::borrow::Cow::Borrowed(match provider {
                        ManagementProvider::Devin => "Devin Smart mode is unavailable or not confirmed by the Agent.",
                        ManagementProvider::Antigravity => "Antigravity Auto mode is unavailable or not confirmed by the Agent.",
                        ManagementProvider::Vibe => "Mistral Vibe Ask mode is unavailable or not confirmed by the Agent.",
                        _ => "Preferred mode is unavailable or not confirmed by the Agent.",
                    }));
                }
            }
            if held {
                // Saved choices are left alone: Ask is the only mode here.
                state(&shared).stage = "sessionConfig";
                replay.extend(devin_editor::hold_in_ask(&mut process.session).await?);
            } else if let Some(p) = &persistence {
                state(&shared).stage = "sessionConfig";
                replay.extend(lifecycle::restore_choices(&mut process.session, p).await?);
            }
            {
                let mut s = state(&shared);
                if s.phase == Phase::Stopping {
                    return Err(AcpError::Failed);
                }
                s.last_activity = tokio::time::Instant::now();
                s.native_session_id = process.session.session_id().map(str::to_owned);
                s.config_options = process.session.config_options().to_vec();
                s.signed_out = process.session.signed_out();
                if let Some(p) = persistence.as_ref().filter(|_| !s.signed_out && !held) {
                    known_options::remember(p, provider, s.config_options.clone(), true);
                }
                s.native_bound = persistence.is_some();
                s.load_session = process.session.capabilities.load_session;
                for update in replay {
                    // A Devin editor assistant would replay its JSON answers.
                    if held || acp::is_management_config_update(&update) {
                        continue;
                    }
                    if let Some(event) = s.digest(update, true) {
                        s.push(event);
                    }
                }
                s.end_reply(true, false);
                s.take_guess();
                s.images = process.session.capabilities.images;
                s.stage = "conversation";
                s.phase = Phase::Ready;
                s.notify_changed();
            }
            drive(
                &shared,
                &mut process.session,
                receiver,
                persistence.as_ref(),
            )
            .await
        }
        .await;
        finish_process(&shared, process, &result).await;
        result
    }
    .await;
    settle_run(&shared, &result, persistence.as_ref()).await;
}

pub(super) async fn finish_process(
    shared: &Shared,
    mut process: AcpProcess,
    result: &Result<(), AcpError>,
) {
    // Explicit Stop remains stopping until cleanup completes. An
    // unexpected failure closes admission immediately as before.
    if state(shared).phase != Phase::Stopping {
        close_run_admission(shared, result);
    }
    let _ = timeout(Duration::from_secs(2), process.session.prepare_shutdown()).await;
    let grace = if state(shared).discarded {
        ACP_DISCARD_GRACE
    } else {
        ACP_SHUTDOWN_GRACE
    };
    let outcome = process.shutdown_gracefully(grace).await;
    {
        let mut s = state(shared);
        s.shutdown_outcome = Some(outcome.map_or("unconfirmed", |outcome| outcome.wire()));
    }
}

pub(super) async fn settle_run(
    shared: &Shared,
    result: &Result<(), AcpError>,
    persistence: Option<&SessionPersistence>,
) {
    close_run_admission(shared, result);
    state(shared).kept_cursor = None;
    if let Some(p) = persistence {
        let _ = flush_history(shared, p).await;
        updates::save_details(shared, p).await;
        // The status says how the program ended and what was saved.
        state(shared).announce();
    }
}

pub(super) fn revoke_run_admission(s: &mut State) {
    if s.config_change_pending {
        s.config_change_error = Some("Configuration change outcome is unknown.".into());
    }
    s.config_change_pending = false;
    s.config_options.clear();
    s.signed_out = false;
    s.end_reply(false, true);
    s.abandon_turn();
    s.pending.clear();
    s.tool_reviews.clear();
    s.actions.invalidate_pending();
    s.mcp_token = None;
    s.mcp_discovered = false;
}

pub(super) fn close_run_admission(shared: &Shared, result: &Result<(), AcpError>) {
    let mut s = state(shared);
    let previous_phase = s.phase;
    revoke_run_admission(&mut s);
    if s.phase == Phase::Stopping {
        s.phase = Phase::Stopped;
    } else if s.phase.active() {
        if let Err(error) = result {
            if let AcpError::NoProgram(problem) = &error {
                s.native_problem = Some(*problem);
            }
            s.error = Some(error.to_string());
            s.remote_error_code = match error {
                AcpError::Remote(code) => Some(*code),
                _ => None,
            };
            s.phase = Phase::Failed;
        } else {
            s.phase = Phase::Stopped;
        }
    }
    if s.phase != previous_phase {
        s.notify_changed();
    }
}

pub(super) fn management_mcp_servers(
    shared: &Shared,
    cwd: &Path,
    provider: ManagementProvider,
) -> Result<Vec<acp::StdioMcpServer>, AcpError> {
    let s = state(shared);
    let Some(token) = s.mcp_token.as_ref() else {
        return Ok(Vec::new());
    };
    let runtime = crate::management_bot_instructions::runtime_of(cwd)
        .and_then(Path::to_str)
        .ok_or(AcpError::InvalidLaunch)?;
    let exe = std::env::current_exe()?;
    let command = exe.to_str().ok_or(AcpError::InvalidLaunch)?.to_owned();
    Ok(vec![acp::StdioMcpServer {
        name: "alera-management".into(),
        command,
        args: vec![
            "mcp".into(),
            "--runtime-dir".into(),
            runtime.into(),
            "serve-management".into(),
        ],
        env: vec![
            acp::McpEnvironment {
                name: "ALERA_MANAGEMENT_MCP_GENERATION".into(),
                value: s.generation.clone(),
            },
            acp::McpEnvironment {
                name: "ALERA_MANAGEMENT_MCP_TOKEN".into(),
                value: token.to_string(),
            },
            acp::McpEnvironment {
                name: crate::management_mcp::COMPAT_ENV.into(),
                value: if matches!(
                    provider,
                    ManagementProvider::Antigravity | ManagementProvider::Devin
                ) {
                    "1"
                } else {
                    "0"
                }
                .into(),
            },
            // Without a difference an Agent keeps the server it already runs.
            acp::McpEnvironment {
                name: crate::management_mcp::TOOLS_ENV.into(),
                value: newer_tools::current(s.tools.caller).into(),
            },
            acp::McpEnvironment {
                name: crate::management_mcp_guide::CALLER_ENV.into(),
                value: s.tools.caller.wire().into(),
            },
            acp::McpEnvironment {
                name: crate::management_mcp_guide::LOADS_FIRST_ENV.into(),
                value: if provider == ManagementProvider::Claude {
                    "1"
                } else {
                    "0"
                }
                .into(),
            },
        ],
    }])
}

impl ManagementAgent {
    pub(super) fn spawn_run(
        options: RunStartOptions,
        on_finished: impl FnOnce() + Send + 'static,
    ) -> Result<Run, ManagerError> {
        if options
            .executable
            .as_ref()
            .is_some_and(|p| !valid_preset_path(options.provider, p))
            || options.resume.as_ref().is_some_and(|(s, _)| {
                s.is_empty() || s.len() > 1024 || s.chars().any(char::is_control)
            })
            || !options.cwd.is_absolute()
        {
            return Err(ManagerError::Input);
        }
        let mut initial = State::new(options.provider);
        initial.management_session_id = options.persistence.as_ref().map(|p| p.id.clone());
        initial.on_change = options.on_session_changed;
        initial.tools.caller = options.tool_caller;
        if options.enable_mcp {
            initial.tools.has = Some(newer_tools::current(options.tool_caller).to_owned());
            initial.mcp_token = Some(zeroize::Zeroizing::new(format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            )));
        }
        let shared = Arc::new(Mutex::new(initial));
        let (commands, receiver) = mpsc::channel(COMMAND_CAPACITY);
        // Create guard before spawn, so abort before the first poll also
        // settles the generation and re-arms Host idle shutdown.
        let guard = FinishGuard {
            shared: shared.clone(),
            notify: Some(Box::new(on_finished)),
        };
        let process_options = RunProcessOptions {
            provider: options.provider,
            executable: options.executable,
            cwd: options.cwd,
            resume: options.resume,
            persistence: options.persistence.clone(),
            editor: options.editor,
        };
        let task = tokio::spawn(run_process(
            shared.clone(),
            process_options,
            receiver,
            guard,
        ));
        Ok(Run {
            shared,
            commands,
            task,
            persistence: options.persistence,
        })
    }
}

#[cfg(test)]
#[path = "launching_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "live_restart_tests.rs"]
mod live_restart_tests;
