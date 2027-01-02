mod agent_account_environment;
mod agent_descriptor_export;
mod agent_history_snapshots;
mod agent_history_sync;
mod agent_profile_commands;
mod agent_profile_input;
mod agent_profile_launch;
mod agent_prompt_stdin_script;
mod agent_quota;
mod agent_quota_commands;
mod agent_session_history_fts;
mod agent_session_history_scan;
mod agent_session_history_service;
mod agent_status;
mod agy_ssh_route;
mod ai_commit_commands;
mod grok_auth_lock;
mod grok_home;
mod whisper_model_commands;
mod local_dictation_commands;
mod native_remote_dictation_commands;
mod automation_autostart;
mod automation_commands;
mod automation_ssh_precheck;
mod bot_worker;
mod cli;
mod user_home;
mod cli_async_runtime;
mod cli_orchestration;
mod cli_orchestration_runs;
mod cli_orchestration_terminal;
mod cli_orchestration_timeouts;
#[cfg(test)]
mod build_git_watch_tests;
#[cfg(test)]
mod cli_tests;
mod desktop_settings_commands;
mod host_tools;
mod hosted_review_retention;
mod lead_settings_commands;
mod lead_settings_sync;
mod login_shell_environment;
mod managed_workspace;
#[cfg(test)]
#[path = "management_acp_acceptance.rs"]
mod acp_live_acceptance;
mod management_acp_transport;
mod management_agent;
mod management_native;
mod management_bot_instructions;
mod management_card_format;
mod management_lead_rules;
mod management_permission_review;
mod management_actions;
mod management_settings;
mod management_mcp;
mod management_branch_favorites_mcp;
mod management_handoff_mcp;
mod management_mcp_errors;
mod management_mcp_guide;
mod management_tool_access;
mod management_room_mcp;
mod management_work_mcp;
mod management_lead_tools_mcp;
#[cfg(test)]
mod managed_workspace_removal_tests;
#[cfg(test)]
mod managed_workspace_setup_tests;
#[cfg(test)]
mod managed_workspace_tests;
mod computer_name;
mod mcp;
mod mobile_access;
mod native_credential_entry;
mod native_ui_bridge;
mod native_management_bridge;
mod native_rpc_bridge;
mod netbird;
mod orchestration_command_summaries;
mod orchestration_commands;
mod orchestration_delegate;
mod orchestration_terminal_commands;
mod project_config_input;
mod project_config_toml;
mod project_management;
#[cfg(windows)]
mod pty_job_bootstrap;
mod runtime_agy_accounts_cli;
mod runtime_archive;
mod runtime_clear;
mod runtime_commands;
mod runtime_history_sync_cli;
mod runtime_host_client;
mod runtime_host_command;
mod runtime_host_supervisor;
mod runtime_os_identity;
mod sidebar_order_commands;
mod ssh_bootstrap;
mod tab_record_factory;
mod tailscale;
mod terminal_alias_commands;
mod terminal_attach;
mod terminal_host;
mod terminal_output_cleaning;
mod terminal_stream;
mod workspace_context;
mod workspace_pinning;
mod workspace_registration;
mod workspace_setup_command;
mod workspace_start;
mod worktree_copy;
mod worktree_include;
mod worktree_setup;
#[cfg(all(test, feature = "isolated-host-conformance"))]
mod test_environment;
mod worktree_setup_script;
use std::future::Future;
use std::io::Read;
use std::path::{Path, PathBuf};

use alera_core::runtime::{
    CascadePreview, MobileAccessSettings, MobileEndpointMode, Project, ProjectKind, RuntimeStore,
    SshAuthKind, SshTarget, WorkspaceTag,
};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use chrono::Utc;
use clap::Parser;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::cli::{
    CascadePreviewArgs, Cli, Command, IdArgs, ProjectAction, ProjectAddArgs, ProjectCommand,
    ProjectKindArg, RuntimeDirArgs, SshAuthKindArg, SshTargetAction, SshTargetAddArgs,
    SshTargetBootstrapArgs, SshTargetBootstrapPlanArgs, SshTargetCommand, SshTargetStatusArgs,
    TabAction, TabCommand, WorkspaceAction, WorkspaceAddArgs, WorkspaceCommand,
};
use crate::cli::{MobileAction, MobileCommand, MobileDevicesAction, MobilePairingAction};
use crate::cli::{TerminalAction, TerminalCommand};
use crate::mobile_access::{
    cancel_mobile_pairing_offer, delete_mobile_device, list_mobile_devices, mobile_status,
    pair_mobile_device, rename_mobile_device, revoke_mobile_device, update_mobile_settings,
    MobileDevicePairRequest, MobileDeviceSummary, MobilePairingCreateRequest,
    MobilePairingOfferPayload, MobileSettingsUpdateRequest,
};
use crate::runtime_host_client::RuntimeHostRpcClient;
use crate::ssh_bootstrap::{
    build_ssh_bootstrap_plan, new_bootstrap_job_id, run_ssh_bootstrap, SshTargetBootstrapRequest,
};
use crate::tab_record_factory::tab_from_args;

use alera_core::chat_diagram::WORKER_ARGUMENT;

/// Usage-error exit code, matching the Dart CLI (`_usageExitCode`).
const USAGE_EXIT_CODE: i32 = 64;

fn main() {
    // Before any child, and while there is only this thread.
    alera_core::executable_search::forget_inherited_protection();
    if let Some(arguments) = agent_status::codex_terminal_wrapper_arguments() {
        std::process::exit(agent_status::run_codex_terminal_launcher(&arguments));
    }
    #[cfg(windows)]
    if pty_job_bootstrap::is_invocation() {
        std::process::exit(pty_job_bootstrap::run());
    }
    #[cfg(any(windows, unix))]
    if terminal_host::session::pty_worker::is_invocation() {
        std::process::exit(terminal_host::session::pty_worker::run());
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|argument| argument == WORKER_ARGUMENT)
    {
        std::process::exit(alera_core::chat_diagram::run_worker());
    }
    if bot_worker::is_invocation() {
        std::process::exit(bot_worker::run());
    }
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let _ = error.print();
            std::process::exit(if error.use_stderr() {
                USAGE_EXIT_CODE
            } else {
                0
            });
        }
    };
    if matches!(&cli.command, Command::ExportAgentDescriptors) {
        agent_descriptor_export::run();
    }
    if matches!(&cli.command, Command::AgentHookRelay) {
        agent_status::run_hook_relay();
        return;
    }
    if let Command::AgentCodexLaunch { arguments } = &cli.command {
        std::process::exit(agent_status::run_codex_terminal_launcher(arguments));
    }
    match &cli.command {
        Command::RuntimeHostLaunch(args) => {
            std::process::exit(runtime_host_supervisor::launch(args))
        }
        Command::RuntimeHostSupervise(args) => {
            std::process::exit(runtime_host_supervisor::supervise(args))
        }
        _ => {}
    }
    let runtime = match cli_async_runtime::build(&cli.command) {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("Failed to initialize the Alera async runtime: {error}");
            std::process::exit(1);
        }
    };
    std::process::exit(runtime.block_on(run(cli)));
}

async fn run(cli: Cli) -> i32 {
    match cli.command {
        Command::RuntimeHost(args) => runtime_host_command::run(args).await,
        Command::RuntimeHostLaunch(_) | Command::RuntimeHostSupervise(_) => {
            unreachable!("handled before runtime init")
        }
        Command::AutomationHost(args) => runtime_host_command::run_automation_host(args).await,
        Command::ExportAgentDescriptors => unreachable!("handled before runtime init"),
        Command::AgentHookRelay => unreachable!("handled before runtime init"),
        Command::AgentCodexLaunch { .. } => unreachable!("handled before runtime init"),
        Command::RuntimeProxy => agent_quota::run_runtime_proxy().await,
        Command::Version(command) => run_version_command(command).await,
        Command::TerminalHost(args) => runtime_host_command::run(args).await,
        Command::Runtime(command) => runtime_commands::run_runtime_command(command).await,
        Command::Settings(command) => desktop_settings_commands::run(command).await,
        Command::Quota(command) => agent_quota_commands::run(command).await,
        Command::Project(command) => run_project_command(command).await,
        Command::Workspace(command) => run_workspace_command(command).await,
        Command::Tag(command) => run_tag_command(command).await,
        Command::Tab(command) => run_tab_command(command).await,
        Command::Terminal(command) => run_terminal_command(command).await,
        Command::SshTarget(command) => run_ssh_target_command(command).await,
        Command::Mobile(command) => run_mobile_command(command).await,

        Command::Automation(command) => automation_commands::run(command).await,
        Command::AgentProfile(command) => agent_profile_commands::run(command).await,
        Command::AiAssist(command) => ai_commit_commands::run(command).await,
        Command::WhisperModelDownload{model,confirm_download,stdin_lease} =>
            whisper_model_commands::run(&model,confirm_download,stdin_lease).await,
        Command::NativeRemoteDictationSettings{runtime,save} =>
            native_remote_dictation_commands::settings(&runtime_dir(&runtime),save).await,
        Command::NativeRemoteDictationCredential{runtime,confirm_credential} =>
            native_remote_dictation_commands::credential(&runtime_dir(&runtime),confirm_credential).await,
        Command::NativeSpeechProcessing{runtime,confirm_processing} =>
            native_remote_dictation_commands::speech(&runtime_dir(&runtime),confirm_processing).await,
        Command::NativeRemoteDictation{runtime,confirm_remote} =>
            native_remote_dictation_commands::transcribe(&runtime_dir(&runtime),confirm_remote).await,
        Command::NativeLocalDictation{probe,model,language,confirm_transcription} =>
            local_dictation_commands::run(probe,&model,language.as_deref(),confirm_transcription).await,
        #[cfg(all(debug_assertions,feature="isolated-host-conformance"))]
        Command::NativeLocalDictationFixture{probe,model} =>
            local_dictation_commands::run_fixture(&model,probe),
        #[cfg(all(debug_assertions,feature="isolated-host-conformance"))]
        Command::WhisperModelFixtureDownload{model,fixture_root,port} =>
            whisper_model_commands::run_fixture(&fixture_root,&model,port).await,
        Command::Orchestration(command) => {
            orchestration_commands::run_orchestration_command(command).await
        }
        Command::Mcp(command) => mcp::run(command).await,
        Command::NativeUiBridge(command) => native_ui_bridge::run(command).await,
        Command::NativeManagementBridge(command) => native_management_bridge::run(command).await,
        Command::NativeRpcBridge(command) => native_rpc_bridge::run(command).await,
    }
}

async fn run_terminal_command(command: TerminalCommand) -> i32 {
    if matches!(
        &command.action,
        TerminalAction::Workspaces
            | TerminalAction::Create(_)
            | TerminalAction::CreateAgent(_)
            | TerminalAction::Resize(_)
            | TerminalAction::ControlAgentVerified(_)
            | TerminalAction::CloseVerified(_)
            | TerminalAction::HistorySearch(_)
            | TerminalAction::HistoryResume(_)
            | TerminalAction::HistoryLocate(_)
            | TerminalAction::HistoryMessages(_)
            | TerminalAction::ContextSummarize(_)
            | TerminalAction::HistoryClear
            | TerminalAction::ExternalAttachTarget(_)
            | TerminalAction::AttachVerified(_)
            | TerminalAction::Stream
    ) && !command.no_start
    {
        eprintln!("terminal workspaces/create/resize/stream requires --no-start (existing authenticated Host)");
        return USAGE_EXIT_CODE;
    }
    let required_capability = terminal_alias_commands::required_capability(&command.action);
    let runtime_path = runtime_dir(&command.runtime);
    let client = if command.no_start {
        let existing = match required_capability {
            // The persistent stream represents a real desktop App view;
            // human ownership is important for automation-owned Terminal
            // takeover, unlike one-off CLI inspection commands.
            None if matches!(&command.action, TerminalAction::Stream) => {
                RuntimeHostRpcClient::connect_native_ui_app(&runtime_path).await
            }
            Some(capability) => {
                RuntimeHostRpcClient::connect_with_required_capability(&runtime_path, capability)
                    .await
            }
            None => RuntimeHostRpcClient::connect(&runtime_path).await,
        };
        match existing {
            Ok(Some(client)) => Ok(client),
            Ok(None) => Err(anyhow::anyhow!(
                "no running compatible Alera runtime host; --no-start prevents auto-start"
            )),
            Err(error) => Err(error),
        }
    } else {
        match required_capability {
            Some(capability) => {
                RuntimeHostRpcClient::connect_or_start_with_required_capability(
                    &runtime_path,
                    capability,
                )
                .await
            }
            None => runtime_host_required(&command.runtime).await,
        }
    };
    let mut client = match client {
        Ok(client) => client,
        Err(error) => return print_error(error),
    };
    match command.action {
        TerminalAction::Stream => terminal_stream::run(client).await,
        TerminalAction::Workspaces => match client
            .request_value("workspace.listAll", &json!({}))
            .await
        {
            Ok(rows) => match workspace_registration::listed_workspaces(rows) {
                Ok(listed) => {
                    print_value(&listed, command.output.json, "Host workspaces listed");
                    0
                }
                Err(error) => print_error(error),
            },
            Err(error) => print_error(error),
        },
        TerminalAction::CreateAgent(args) => {
            let tab = match tab_record_factory::agent_tab_from_args(args) {
                Ok(tab) => tab,
                Err(message) => {
                    eprintln!("{message}");
                    return USAGE_EXIT_CODE;
                }
            };
            // No Store fallback and no auto-Host-start: an authenticated
            // existing Host must own the resulting PTY, just as Classic does.
            match client.request_value("tab.upsert", &json!(tab)).await {
                Ok(value) => {
                    if value["id"].as_str() != Some(tab.id.as_str())
                        || value["workspaceId"].as_str() != Some(tab.workspace_id.as_str())
                        || value["kind"].as_str() != Some("terminal")
                    {
                        return print_error(anyhow::anyhow!(
                            "Host created an Agent tab with a mismatched identity; inspect Host before retrying"
                        ));
                    }
                    print_value(&json!({
                        "tab": value,
                        "attachment": {
                            "sessionId": tab.id,
                            "workspaceId": tab.workspace_id,
                            "tabId": tab.id,
                        },
                    }), command.output.json, "Host-owned Agent terminal created");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        TerminalAction::Create(args) => {
            let id = args.workspace_id;
            if id.is_empty()
                || id.len() > 256
                || !id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
            {
                eprintln!("Invalid registered Host Workspace ID");
                return USAGE_EXIT_CODE;
            }
            let (route, payload) = if let Some(shell) = args.desktop_shell {
                if !cfg!(windows) || (shell != "auto" && !alera_core::windows_terminal_shell::valid_pwsh_shape(&shell)) {
                    eprintln!("Invalid desktop shell: use auto or an absolute local pwsh.exe");
                    return USAGE_EXIT_CODE;
                }
                ("terminal.createDesktopShell", json!({"workspaceId": id, "desktopShell": shell, "ifEmpty": args.if_empty}))
            } else {
                (if args.if_empty { "terminal.ensureInitial" } else { "terminal.create" }, json!({"workspaceId": id}))
            };
            match client
                .request_value(route, &payload)
                .await
            {
                Ok(value) => {
                    print_value(&value, command.output.json, "Runtime Host terminal created");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        TerminalAction::Resize(args) => {
            let valid_handle = !args.handle.is_empty()
                && args.handle.len() <= 128
                && args.handle.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
                });
            if !valid_handle || !(20..=512).contains(&args.cols) || !(5..=200).contains(&args.rows) {
                eprintln!("Invalid existing terminal handle or viewport; cols 20–512, rows 5–200");
                return USAGE_EXIT_CODE;
            }
            match client
                .request_value("resize", &json!({
                    "sessionId": args.handle,
                    "cols": args.cols,
                    "rows": args.rows,
                }))
                .await
            {
                Ok(value) => {
                    print_value(&value, command.output.json, "Host resize requested");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        action @ (TerminalAction::List(_)
        | TerminalAction::Show(_)
        | TerminalAction::Wait(_)
        | TerminalAction::Prune(_)) => {
            terminal_alias_commands::run(&mut client, action, command.output.json).await
        }
        TerminalAction::Read(args) => match client
            .request_value(
                "terminal.read",
                &json!({ "sessionId": args.handle, "cursor": args.cursor, "maxBytes": args.max_bytes }),
            )
            .await
        {
            Ok(value) => {
                if command.output.json {
                    print_value(&value, true, "terminal output read");
                } else if let Some(text) = value.get("text").and_then(Value::as_str) {
                    print!("{text}");
                }
                0
            }
            Err(error) => print_error(error),
        },
        TerminalAction::Write(args) => {
            let bytes = if let Some(text) = args.text {
                text.into_bytes()
            } else if let Some(path) = args.file {
                match std::fs::read(path) {
                    Ok(bytes) => bytes,
                    Err(error) => return print_error(error),
                }
            } else if args.stdin {
                let mut bytes = Vec::new();
                if let Err(error) = std::io::stdin().read_to_end(&mut bytes) {
                    return print_error(error);
                }
                bytes
            } else {
                return required_option_error("", "text, --file, or --stdin").unwrap_or(USAGE_EXIT_CODE);
            };
            match client
                .request_value(
                    if args.expected_workspace_id.is_some() {
                        "agent.writeVerified"
                    } else {
                        "write"
                    },
                    &json!({
                        "sessionId": args.handle,
                        "expectedWorkspaceId": args.expected_workspace_id,
                        "expectedTabId": args.expected_tab_id,
                        "dataBase64": STANDARD.encode(bytes),
                        "deferredEnter": args.enter || args.submit,
                        "bracketedPaste": args.submit,
                    }),
                )
                .await
            {
                Ok(value) => {
                    print_value(&value, command.output.json, "terminal input written");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        TerminalAction::ControlAgentVerified(args) => {
            let valid_id = |s: &str, max: usize| {
                !s.is_empty()
                    && s.len() <= max
                    && s.bytes().all(|byte| byte.is_ascii_alphanumeric()
                        || matches!(byte, b'-' | b'_' | b'.' | b':'))
            };
            if !valid_id(&args.handle, 128)
                || !valid_id(&args.expected_workspace_id, 256)
                || !valid_id(&args.expected_tab_id, 256)
                || (matches!(args.action, crate::cli::VerifiedAgentControlAction::Terminate)
                    && !args.confirm_terminate)
            {
                eprintln!("Verified Agent control requires complete IDs; termination also requires --confirm-terminate");
                return USAGE_EXIT_CODE;
            }
            let verb = match args.action {
                crate::cli::VerifiedAgentControlAction::Interrupt => "agent.interruptVerified",
                crate::cli::VerifiedAgentControlAction::Terminate => "agent.terminateVerified",
            };
            match client.request_value(verb, &json!({
                "sessionId": args.handle,
                "expectedWorkspaceId": args.expected_workspace_id,
                "expectedTabId": args.expected_tab_id,
            })).await {
                Ok(value) => {
                    print_value(&value, command.output.json, "Agent lifecycle control accepted by Host");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        TerminalAction::CloseVerified(args) => {
            let valid = |s: &str| {
                !s.is_empty() && s.len() <= 128 && s.bytes().all(|b|
                    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
            };
            if (!args.confirm_close && !args.inspect_only) || !valid(&args.handle)
                || !valid(&args.expected_workspace_id) || !valid(&args.expected_tab_id)
            {
                eprintln!("Verified close requires exact Session, Workspace and Tab IDs and --confirm-close");
                return USAGE_EXIT_CODE;
            }
            if args.inspect_only {
                // Older Hosts return only processes; the Native caller must
                // reject that as an unverified inspection, not an idle result.
                return match client.request_value("terminal.runningProcesses", &json!({
                    "sessionId": args.handle,
                    "expectedWorkspaceId": args.expected_workspace_id,
                    "expectedTabId": args.expected_tab_id,
                })).await {
                    Ok(value) => { print_value(&value,command.output.json,"Verified terminal close inspection"); 0 }
                    Err(error) => print_error(error),
                };
            }
            // The existing Host terminate contract verifies ownership and
            // rejects transferred tabs without their original receipt/lease.
            match client.request_value("terminate", &json!({
                "sessionId": args.handle,
                "expectedWorkspaceId": args.expected_workspace_id,
                "expectedTabId": args.expected_tab_id,
            })).await {
                Ok(_) => {
                    print_value(&json!({"closed": true}), command.output.json, "Host tab closed");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        TerminalAction::HistorySearch(args) => {
            if !args.stdin || !args.consent {
                eprintln!("History search requires --stdin and --consent-index-user-text");
                return USAGE_EXIT_CODE;
            }
            // Explicitly bound the pipe before UTF-8 validation; no query
            // string is passed in argv or echoed to standard error.
            let mut input = Vec::new();
            if let Err(error) = std::io::stdin().take(1025).read_to_end(&mut input) {
                return print_error(error);
            }
            let query = match String::from_utf8(input) {
                Ok(text) if !text.trim().is_empty() && text.chars().count() <= 256
                    && text.len() <= 1024 && !text.contains('\0') => text,
                _ => {
                    eprintln!("Search text must be UTF-8 and at most 256 characters");
                    return USAGE_EXIT_CODE;
                }
            };
            match client.request_value_with_deadline("agentHistory.search", &json!({
                "text": query,
                "consentToIndexUserText": true,
                "projectId": args.project_id,
                "workspaceId": args.workspace_id,
                "provider": args.provider,
                "accountId": args.account_id,
                "maxResults": args.max_results,
            }), 42_000).await {
                Ok(value) => {
                    print_value(&value, command.output.json, "Historical Agent matches");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        TerminalAction::HistoryResume(args) => {
            let ids = [
                args.project_id.as_str(),
                args.workspace_id.as_str(),
                args.profile_id.as_str(),
            ];
            if !args.confirm_account
                || !args.confirm_resume
                || !matches!(args.provider.as_str(), "codex" | "claude")
                || args.account_id.is_empty()
                || args.account_id.len() > 256
                || args.account_id.chars().any(char::is_control)
                || ids.iter().any(|id| id.is_empty() || id.len() > 256 || id.chars().any(char::is_control))
                || uuid::Uuid::parse_str(&args.session_id).is_err()
                || uuid::Uuid::parse_str(&args.client_mutation_id).is_err()
            {
                eprintln!("Exact resume requires canonical native/session mutation UUIDs, a configured provider account and explicit confirmations.");
                return USAGE_EXIT_CODE;
            }
            match client.request_value_with_deadline("agentHistory.resumeExact", &json!({
                "provider": args.provider,
                "accountId": args.account_id,
                "projectId": args.project_id,
                "workspaceId": args.workspace_id,
                "providerSessionId": args.session_id,
                "profileId": args.profile_id,
                "clientMutationId": args.client_mutation_id,
                "confirmProviderAccount": true,
                "confirmResume": true,
            }), 42_000).await {
                Ok(value) => {
                    print_value(&value, command.output.json, "Exact Agent history Resume Tab");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        TerminalAction::HistoryLocate(args) => {
            let valid = matches!(args.provider.as_str(), "codex" | "claude")
                && [
                    args.account_id.as_str(),
                    args.project_id.as_str(),
                    args.workspace_id.as_str(),
                ]
                .iter()
                .all(|value| {
                    !value.is_empty()
                        && value.len() <= 256
                        && !value.chars().any(char::is_control)
                })
                && uuid::Uuid::parse_str(&args.session_id)
                    .is_ok_and(|uuid| uuid.to_string() == args.session_id);
            if !valid {
                eprintln!("History lookup requires a canonical provider-native UUID and registered source identity");
                return USAGE_EXIT_CODE;
            }
            match client.request_value_with_deadline("agentHistory.locateExact", &json!({
                "provider": args.provider,
                "accountId": args.account_id,
                "projectId": args.project_id,
                "workspaceId": args.workspace_id,
                "providerSessionId": args.session_id,
            }), 42_000).await {
                Ok(value) => {
                    print_value(&value, command.output.json, "Existing historical Agent Tab");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        TerminalAction::HistoryMessages(args) => {
            let valid = args.confirm_read
                && [args.workspace_id.as_str(), args.tab_id.as_str()]
                    .iter().all(|id| !id.is_empty() && id.len() <= 256 &&
                        !id.chars().any(char::is_control))
                && (1..=60).contains(&args.max_messages)
                && args.before.is_none_or(|before| before > 0);
            if !valid {
                eprintln!("Historical messages require an existing Workspace/Tab, bounded page and --confirm-read");
                return USAGE_EXIT_CODE;
            }
            match client.request_value_with_deadline("agentHistory.messages", &json!({
                "workspaceId": args.workspace_id,
                "tabId": args.tab_id,
                "before": args.before,
                "maxMessages": args.max_messages,
                "consentToReadMessages": true,
            }), 42_000).await {
                Ok(value) => {
                    print_value(&value, command.output.json, "Original resumed Agent conversation");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        TerminalAction::ContextSummarize(args) => {
            let valid = args.confirm_summary
                && [args.workspace_id.as_str(), args.tab_id.as_str(), args.session_id.as_str(), args.conversation_id.as_str()]
                    .iter().all(|id| !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control))
                && (args.overall != args.report_at.is_some())
                && args.report_at.as_ref().is_none_or(|at| at.len() <= 64 && chrono::DateTime::parse_from_rfc3339(at).is_ok());
            if !valid {
                eprintln!("Agent Context summary requires an exact registered tab/conversation, report timestamp or --overall, and --confirm-summary");
                return USAGE_EXIT_CODE;
            }
            match client.request_value("agentContext.summarize", &json!({
                "workspaceId": args.workspace_id, "tabId": args.tab_id,
                "sessionId": args.session_id, "conversationId": args.conversation_id,
                "reportAt": args.report_at, "overall": args.overall,
            })).await {
                Ok(value) => { print_value(&value, command.output.json, "Agent Context summary queued"); 0 }
                Err(error) => print_error(error),
            }
        }
        TerminalAction::HistoryClear => {
            match client.request_value("agentHistory.clear", &json!({})).await {
                Ok(value) => {
                    print_value(&value, command.output.json, "History search cache cleared");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        TerminalAction::ExternalAttachTarget(args) => {
            match terminal_attach::inspect_target(&mut client, &args).await {
                Ok(value) => {
                    print_value(&value, command.output.json, "Existing external terminal target verified");
                    0
                }
                Err(error) => print_error(error),
            }
        }
        TerminalAction::AttachVerified(args) => terminal_attach::run_verified(&mut client, args).await,
        TerminalAction::Attach(args) => terminal_attach::run(&mut client, args).await,
    }
}

async fn run_version_command(command: crate::cli::VersionCommand) -> i32 {
    let commit = option_env!("ALERA_BUILD_COMMIT").unwrap_or("unknown");
    let version = option_env!("ALERA_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
    let host_status = match RuntimeHostRpcClient::connect(&runtime_dir(&command.runtime)).await {
        Ok(Some(mut client)) => client.request_value("status.get", &json!({})).await.ok(),
        Ok(None) | Err(_) => None,
    };
    let payload = json!({
        "cliVersion": version,
        "cliCommit": commit,
        "runtimeHostAvailable": host_status.is_some(),
        "runtimeHostVersion": host_status.as_ref().and_then(|value| value.get("runtimeHostVersion")),
        "runtimeHostCommit": host_status.as_ref().and_then(|value| value.get("runtimeHostCommit")),
        "terminalHostProtocolVersion": terminal_host::protocol::PROTOCOL_VERSION,
        "runtimeHostProtocolVersion": host_status.as_ref().and_then(|value| value.get("protocolVersion")),
        "orchestrationProtocolVersion": terminal_host::protocol::ORCHESTRATION_PROTOCOL_VERSION,
        "runtimeHostOrchestrationProtocolVersion": host_status.as_ref().and_then(|value| value.get("orchestrationProtocolVersion")),
        "dispatchPreambleVersion": terminal_host::protocol::DISPATCH_PREAMBLE_VERSION,
        "runtimeHostDispatchPreambleVersion": host_status.as_ref().and_then(|value| value.get("dispatchPreambleVersion")),
        "skillVersion": terminal_host::protocol::ORCHESTRATION_SKILL_VERSION,
        "runtimeHostSkillVersion": host_status.as_ref().and_then(|value| value.get("skillVersion")),
    });
    print_value(&payload, command.output.json, "Alera version information");
    0
}

fn required_option_error(value: &str, name: &str) -> Option<i32> {
    if value.is_empty() {
        eprintln!("Missing required option --{name}.");
        Some(USAGE_EXIT_CODE)
    } else {
        None
    }
}

async fn run_project_command(command: ProjectCommand) -> i32 {
    let runtime = command.runtime;
    let json_output = command.output.json;
    match command.action {
        ProjectAction::List => match open_store(&runtime).await {
            Ok(store) => match store.list_projects().await {
                Ok(projects) => print_value(
                    &json!({ "kind": "projects", "items": projects, "filters": {} }),
                    json_output,
                    "projects listed",
                ),
                Err(error) => return print_error(error),
            },
            Err(error) => return print_error(error),
        },
        ProjectAction::Add(args) => {
            let project = project_from_args(args);
            let fallback_project = project.clone();
            match runtime_host_or_store(&runtime, "project.upsert", &project, |store| async move {
                store.upsert_project(fallback_project).await
            })
            .await
            {
                Ok(project) => print_value(&project, json_output, "project saved"),
                Err(error) => return print_error(error),
            }
        }
        ProjectAction::Rename(args) => {
            let payload = json!({ "id": args.id, "name": args.name });
            let id = args.id;
            let name = args.name;
            match runtime_host_or_store(&runtime, "project.rename", &payload, |store| async move {
                project_management::rename_project(&store, &id, &name).await
            })
            .await
            {
                Ok(project) => print_value(&project, json_output, "project renamed"),
                Err(error) => return print_error(error),
            }
        }
        ProjectAction::ConfigShow(IdArgs { id }) => {
            let store = match open_store(&runtime).await {
                Ok(store) => store,
                Err(error) => return print_error(error),
            };
            match store.find_project(&id).await {
                Ok(Some(_)) => {}
                Ok(None) => return print_error(format!("Project not found: {id}")),
                Err(error) => return print_error(error),
            }
            match store.find_project_config(&id).await {
                Ok(config) => print_value(
                    &json!({"kind": "projectConfig", "projectId": id,
                        "config": config.unwrap_or_default()}),
                    json_output,
                    "project settings listed",
                ),
                Err(error) => return print_error(error),
            }
        }
        ProjectAction::ConfigEffective(IdArgs { id }) => {
            let store = match open_store(&runtime).await {
                Ok(store) => store,
                Err(error) => return print_error(error),
            };
            match project_management::effective_project_config(&store, &id).await {
                Ok(effective) => print_value(
                    &json!({
                        "kind": "projectConfig",
                        "projectId": id,
                        "origin": effective.origin,
                        "config": effective.config,
                        "error": effective.error,
                    }),
                    json_output,
                    "effective project settings listed",
                ),
                Err(error) => return print_error(error),
            }
        }
        ProjectAction::ConfigClear(IdArgs { id }) => {
            let store = match open_store(&runtime).await {
                Ok(store) => store,
                Err(error) => return print_error(error),
            };
            match store.find_project(&id).await {
                Ok(Some(_)) => {}
                Ok(None) => return print_error(format!("Project not found: {id}")),
                Err(error) => return print_error(error),
            }
            let payload = json!({"projectId": id});
            let fallback_id = id.clone();
            match runtime_host_or_store_unit(
                &runtime,
                "projectConfig.remove",
                &payload,
                |store| async move { store.remove_project_config(&fallback_id).await },
            )
            .await
            {
                Ok(()) => print_value(
                    &json!({"kind": "projectConfigCleared", "projectId": id}),
                    json_output,
                    "project settings override cleared",
                ),
                Err(error) => return print_error(error),
            }
        }
        ProjectAction::ConfigSet(args) => {
            // Native uses --config-json - and pipes the full JSON through
            // stdin: setup commands and prompts never appear in process argv.
            // The legacy inline JSON spelling stays compatible with Classic.
            let config_json = match project_config_input::decode_project_config_json(
                &args.config_json,
                std::io::stdin().lock(),
            ) {
                Ok(config) => config,
                Err(error) => return print_error(format!("Invalid project config input: {error}")),
            };
            let config: alera_core::runtime::ProjectConfig =
                match serde_json::from_str(&config_json) {
                    Ok(config) => config,
                    Err(error) => return print_error(format!("Invalid project config: {error}")),
                };
            let id = args.id;
            let store = match open_store(&runtime).await {
                Ok(store) => store,
                Err(error) => return print_error(error),
            };
            match store.find_project(&id).await {
                Ok(Some(_)) => {}
                Ok(None) => return print_error(format!("Project not found: {id}")),
                Err(error) => return print_error(error),
            }
            let updated_at = Utc::now();
            let payload = json!({"projectId": id, "config": config,
                "updatedAt": updated_at});
            match runtime_host_or_store(
                &runtime,
                "projectConfig.upsert",
                &payload,
                |store| async move { store.upsert_project_config(&id, config, updated_at).await },
            )
            .await
            {
                Ok(config) => print_value(&config, json_output, "project settings updated"),
                Err(error) => return print_error(error),
            }
        }
        ProjectAction::RemovePreview(IdArgs { id }) => {
            let payload = json!({"id": id});
            let value: Value = match runtime_host_required(&runtime).await {
                Ok(mut client) => match client
                    .request_value("project.remove.preview", &payload)
                    .await
                {
                    Ok(value) => value,
                    Err(error) => return print_error(error),
                },
                Err(error) => return print_error(error),
            };
            print_value(&value, json_output, "project remove preview ready");
        }
        ProjectAction::Remove(IdArgs { id }) => {
            let payload = json!({ "id": id });
            let removed_id = id.clone();
            match runtime_host_or_store_unit(
                &runtime,
                "project.remove",
                &payload,
                |store| async move { hosted_review_retention::remove_project(store, &id).await },
            )
            .await
            {
                Ok(()) => print_value(&json!({ "id": removed_id }), json_output, "project removed"),
                Err(error) => return print_error(error),
            }
        }
    }
    0
}

async fn run_workspace_command(command: WorkspaceCommand) -> i32 {
    let runtime = command.runtime;
    let json_output = command.output.json;
    match command.action {
        WorkspaceAction::List(args) => {
            let store = match open_store(&runtime).await {
                Ok(store) => store,
                Err(error) => return print_error(error),
            };
            let result = if args.all {
                store.list_all_workspaces().await
            } else if let Some(project_id) = args.project_id {
                store.list_workspaces(&project_id).await
            } else {
                eprintln!("Missing --project-id or --all.");
                return USAGE_EXIT_CODE;
            };
            match result {
                Ok(workspaces) => print_value(
                    &json!({ "kind": "workspaces", "items": workspaces, "filters": {} }),
                    json_output,
                    "workspaces listed",
                ),
                Err(error) => return print_error(error),
            }
        }
        WorkspaceAction::Rename(args) => {
            let payload = json!({ "workspaceId": args.id, "name": args.name });
            let id = args.id;
            let name = args.name;
            match runtime_host_or_store(
                &runtime,
                "workspace.rename",
                &payload,
                |store| async move { Ok(store.rename_workspace(&id, &name).await?) },
            )
            .await
            {
                Ok(workspace) => print_value(&workspace, json_output, "workspace renamed"),
                Err(error) => return print_error(error),
            }
        }
        WorkspaceAction::Start(args) => {
            return workspace_start::run(runtime, args, json_output).await;
        }
        WorkspaceAction::Add(args) => {
            let payload = match workspace_add_payload(args) {
                Ok(payload) => payload,
                Err(error) => return print_error(error),
            };
            let value: Value = match runtime_host_required(&runtime).await {
                Ok(mut client) => match client
                    .request_value("workspace.createManaged", &payload)
                    .await
                {
                    Ok(value) => value,
                    Err(error) => return print_error(error),
                },
                Err(error) => return print_error(error),
            };
            print_value(&value, json_output, "workspace created");
        }
        WorkspaceAction::Setup(args) => {
            let client = match runtime_host_required(&runtime).await {
                Ok(client) => client,
                Err(error) => return print_error(error),
            };
            match workspace_setup_command::run(client, args, json_output).await {
                Ok(()) => {}
                Err(exit_code) => return exit_code,
            }
        }
        WorkspaceAction::Remove(args) => {
            let request_type = if args.expected_clean_path.is_some() {
                "workspace.removeManagedClean"
            } else {
                "workspace.removeManaged"
            };
            let delete_branch = if args.delete_branch {
                Some(true)
            } else if args.keep_branch || args.delete_merged_branch {
                Some(false)
            } else {
                None
            };
            let payload = json!({
                "id": args.id,
                "deleteBranch": delete_branch,
                "forceDeleteBranch": args.delete_branch,
                "removeBranch": args.delete_merged_branch,
                "confirmedUnmergedTip": args.confirm_unmerged,
                "expectedCleanPath": args.expected_clean_path,
                "closeSessions": args.close_sessions,
            });
            let value: Value = match runtime_host_required(&runtime).await {
                Ok(mut client) => {
                    // An environment variable and not a flag: the desktop may
                    // run an older CLI, which would refuse an unknown flag.
                    let for_app = std::env::var_os("ALERA_WORKSPACE_PROGRESS").is_some();
                    if for_app {
                        client.on_removal_progress(|step| {
                            println!("{}", json!({ "progress": step }))
                        });
                    }
                    match client.request_value(request_type, &payload).await {
                        Ok(value) => value,
                        Err(error) => {
                            return print_removal_refusal(error, for_app);
                        }
                    }
                }
                Err(error) => return print_error(error),
            };
            print_value(&value, json_output, "workspace removed");
        }
        WorkspaceAction::Register(args) => {
            let workspace = workspace_registration::from_args(args);
            let fallback_workspace = workspace.clone();
            match runtime_host_or_store(
                &runtime,
                "workspace.upsert",
                &workspace,
                |store| async move { store.upsert_workspace(fallback_workspace).await },
            )
            .await
            {
                Ok(workspace) => print_value(&workspace, json_output, "workspace registered"),
                Err(error) => return print_error(error),
            }
        }
        WorkspaceAction::Unregister(IdArgs { id }) => {
            let payload = json!({ "id": id, "cascadeTabs": true });
            let removed_id = id.clone();
            match runtime_host_or_store_unit(
                &runtime,
                "workspace.remove",
                &payload,
                |store| async move { hosted_review_retention::remove_workspace(store, &id).await },
            )
            .await
            {
                Ok(()) => print_value(
                    &json!({ "id": removed_id }),
                    json_output,
                    "workspace unregistered",
                ),
                Err(error) => return print_error(error),
            }
        }
        WorkspaceAction::Pin(IdArgs { id }) => {
            return workspace_pinning::run(runtime_dir(&runtime), json_output, id, true).await
        }
        WorkspaceAction::Unpin(IdArgs { id }) => {
            return workspace_pinning::run(runtime_dir(&runtime), json_output, id, false).await
        }
        WorkspaceAction::Sleep(IdArgs { id }) => {
            let payload = json!({"workspaceId": id});
            let value: Value = match runtime_host_required(&runtime).await {
                Ok(mut client) => match client.request_value("workspace.sleep", &payload).await {
                    Ok(value) => value,
                    Err(error) => return print_error(error),
                },
                Err(error) => return print_error(error),
            };
            print_value(&value, json_output, "workspace slept");
        }
        WorkspaceAction::Archive(IdArgs { id }) => {
            return set_workspace_archive_command(&runtime, json_output, id, true).await;
        }
        WorkspaceAction::Restore(IdArgs { id }) => {
            return set_workspace_archive_command(&runtime, json_output, id, false).await;
        }
        WorkspaceAction::SectionList => {
            let store = match open_store(&runtime).await {
                Ok(store) => store,
                Err(error) => return print_error(error),
            };
            match store.list_workspace_sections().await {
                Ok(items) => print_value(
                    &json!({"kind": "workspaceSections", "items": items, "filters": {}}),
                    json_output,
                    "workspace sections listed",
                ),
                Err(error) => return print_error(error),
            }
        }
        WorkspaceAction::SectionCreate(args) => {
            let payload = json!({"name": args.name, "workspaceId": args.workspace_id});
            match runtime_host_or_store(
                &runtime,
                "workspaceSection.create",
                &payload,
                |store| async move {
                    store
                        .create_workspace_section(&args.name, &args.workspace_id)
                        .await
                },
            )
            .await
            {
                Ok(section) => print_value(&section, json_output, "workspace section created"),
                Err(error) => return print_error(error),
            }
        }
        WorkspaceAction::SectionSet(args) => {
            if args.section_id.is_none() == !args.clear {
                eprintln!("Specify exactly one of --section-id or --clear.");
                return USAGE_EXIT_CODE;
            }
            let payload = json!({"workspaceId": args.workspace_id, "sectionId": args.section_id});
            match runtime_host_or_store_unit(
                &runtime,
                "workspaceSection.setForWorkspace",
                &payload,
                |store| async move {
                    store
                        .set_workspace_section(&args.workspace_id, args.section_id.as_deref())
                        .await
                },
            )
            .await
            {
                Ok(()) => print_value(&payload, json_output, "workspace section changed"),
                Err(error) => return print_error(error),
            }
        }
        WorkspaceAction::SectionRemove(IdArgs { id }) => {
            let payload = json!({"id": id});
            match runtime_host_or_store_unit(
                &runtime,
                "workspaceSection.remove",
                &payload,
                |store| async move { store.remove_workspace_section(&id).await },
            )
            .await
            {
                Ok(()) => print_value(&payload, json_output, "workspace section removed"),
                Err(error) => return print_error(error),
            }
        }
        WorkspaceAction::Link(args) => {
            let payload = json!({
                "parentWorkspaceId": args.parent_workspace_id,
                "childWorkspaceId": args.child_workspace_id,
            });
            match runtime_host_or_store(
                &runtime,
                "workspaceRelation.link",
                &payload,
                |store| async move {
                    store
                        .link_workspaces(&args.parent_workspace_id, &args.child_workspace_id)
                        .await
                },
            )
            .await
            {
                Ok(relation) => print_value(&relation, json_output, "workspace linked"),
                Err(error) => return print_error(error),
            }
        }
        WorkspaceAction::Unlink(args) => {
            let payload = json!({
                "parentWorkspaceId": args.parent_workspace_id,
                "childWorkspaceId": args.child_workspace_id,
            });
            match runtime_host_or_store_unit(
                &runtime,
                "workspaceRelation.unlink",
                &payload,
                |store| async move {
                    store
                        .unlink_workspaces(&args.parent_workspace_id, &args.child_workspace_id)
                        .await
                },
            )
            .await
            {
                Ok(()) => print_value(&payload, json_output, "workspace unlinked"),
                Err(error) => return print_error(error),
            }
        }
        WorkspaceAction::Tag(args) => {
            let payload = json!({ "workspaceId": args.workspace_id, "tagId": args.tag_id });
            match runtime_host_or_store_unit(
                &runtime,
                "workspaceTag.assign",
                &payload,
                |store| async move { store.assign_tag(&args.workspace_id, &args.tag_id).await },
            )
            .await
            {
                Ok(()) => print_value(&payload, json_output, "tag assigned"),
                Err(error) => return print_error(error),
            }
        }
        WorkspaceAction::Untag(args) => {
            let payload = json!({ "workspaceId": args.workspace_id, "tagId": args.tag_id });
            match runtime_host_or_store_unit(
                &runtime,
                "workspaceTag.unassign",
                &payload,
                |store| async move { store.unassign_tag(&args.workspace_id, &args.tag_id).await },
            )
            .await
            {
                Ok(()) => print_value(&payload, json_output, "tag removed"),
                Err(error) => return print_error(error),
            }
        }
        WorkspaceAction::CascadePreview(args) => {
            let store = match open_store(&runtime).await {
                Ok(store) => store,
                Err(error) => return print_error(error),
            };
            match cascade_preview(&store, args).await {
                Ok(preview) => print_value(&preview, json_output, "cascade preview ready"),
                Err(error) => return print_error(error),
            }
        }
    }
    0
}

async fn set_workspace_archive_command(
    runtime: &RuntimeDirArgs,
    json_output: bool,
    id: String,
    archived: bool,
) -> i32 {
    let payload = json!({"id": id, "archived": archived});
    match runtime_host_or_store(
        runtime,
        "workspace.setArchived",
        &payload,
        |store| async move { store.set_workspace_archived(&id, archived).await },
    )
    .await
    {
        Ok(workspace) => print_value(
            &workspace,
            json_output,
            if archived {
                "workspace archived"
            } else {
                "workspace restored"
            },
        ),
        Err(error) => return print_error(error),
    }
    0
}

async fn run_tag_command(command: crate::cli::TagCommand) -> i32 {
    let runtime = command.runtime;
    let json_output = command.output.json;
    match command.action {
        crate::cli::TagAction::List => match open_store(&runtime).await {
            Ok(store) => match store.list_tags().await {
                Ok(tags) => print_value(
                    &json!({ "kind": "tags", "items": tags, "filters": {} }),
                    json_output,
                    "tags listed",
                ),
                Err(error) => return print_error(error),
            },
            Err(error) => return print_error(error),
        },
        crate::cli::TagAction::Create(args) => {
            let name = args.name.trim();
            if name.is_empty() || name.len() > 64 {
                return print_error("Tag name must have 1 to 64 characters.");
            }
            let payload = json!({"name": name});
            let value: Value = match runtime_host_required(&runtime).await {
                Ok(mut client) => match client.request_value("workspaceTag.create", &payload).await
                {
                    Ok(value) => value,
                    Err(error) => return print_error(error),
                },
                Err(error) => return print_error(error),
            };
            print_value(&value, json_output, "workspace tag created");
        }
        crate::cli::TagAction::Upsert(args) => {
            let now = Utc::now();
            let tag = WorkspaceTag {
                id: args.id.unwrap_or_else(|| Uuid::new_v4().to_string()),
                name: args.name,
                color: args.color,
                created_at: now,
                updated_at: now,
            };
            let fallback_tag = tag.clone();
            match runtime_host_or_store(&runtime, "workspaceTag.upsert", &tag, |store| async move {
                store.upsert_tag(fallback_tag).await
            })
            .await
            {
                Ok(tag) => print_value(&tag, json_output, "tag saved"),
                Err(error) => return print_error(error),
            }
        }
        crate::cli::TagAction::Remove(IdArgs { id }) => {
            let payload = json!({ "id": id });
            let removed_id = id.clone();
            match runtime_host_or_store_unit(
                &runtime,
                "workspaceTag.remove",
                &payload,
                |store| async move { store.remove_tag(&id).await },
            )
            .await
            {
                Ok(()) => print_value(&json!({ "id": removed_id }), json_output, "tag removed"),
                Err(error) => return print_error(error),
            }
        }
    }
    0
}

async fn run_tab_command(command: TabCommand) -> i32 {
    let runtime = command.runtime;
    let json_output = command.output.json;
    match command.action {
        TabAction::List(args) => match open_store(&runtime).await {
            Ok(store) => match store.list_workspace_tabs(&args.workspace_id).await {
                Ok(tabs) => print_value(
                    &json!({ "kind": "tabs", "items": tabs, "filters": { "workspaceId": args.workspace_id } }),
                    json_output,
                    "tabs listed",
                ),
                Err(error) => return print_error(error),
            },
            Err(error) => return print_error(error),
        },
        TabAction::Create(args) => {
            let tab = match tab_from_args(args) {
                Ok(tab) => tab,
                Err(error) => {
                    eprintln!("{error}");
                    return USAGE_EXIT_CODE;
                }
            };
            let fallback_tab = tab.clone();
            match runtime_host_or_store(&runtime, "tab.upsert", &tab, |store| async move {
                store.upsert_workspace_tab(fallback_tab).await
            })
            .await
            {
                Ok(tab) => print_value(&tab, json_output, "tab saved"),
                Err(error) => return print_error(error),
            }
        }
        TabAction::Remove(IdArgs { id }) => {
            let payload = json!({ "id": id });
            let removed_id = id.clone();
            match runtime_host_or_store_unit(&runtime, "tab.remove", &payload, |store| async move {
                let retentions = hosted_review_retention::for_tab(&store, &id).await;
                store.remove_workspace_tab(&id).await?;
                hosted_review_retention::release(retentions);
                Ok(())
            })
            .await
            {
                Ok(()) => print_value(&json!({ "id": removed_id }), json_output, "tab removed"),
                Err(error) => return print_error(error),
            }
        }
    }
    0
}

async fn run_ssh_target_command(command: SshTargetCommand) -> i32 {
    let runtime = command.runtime;
    let json_output = command.output.json;
    match command.action {
        SshTargetAction::List => match open_store(&runtime).await {
            Ok(store) => match store.list_ssh_targets().await {
                Ok(targets) => print_value(
                    &json!({ "kind": "sshTargets", "items": targets, "filters": {} }),
                    json_output,
                    "ssh targets listed",
                ),
                Err(error) => return print_error(error),
            },
            Err(error) => return print_error(error),
        },
        SshTargetAction::Add(args) => {
            let target = ssh_target_from_args(args);
            match upsert_ssh_target_from_cli(&runtime, target).await {
                Ok(target) => print_value(&target, json_output, "ssh target saved"),
                Err(error) => return print_error(error),
            }
        }
        SshTargetAction::Remove(IdArgs { id }) => {
            let payload = json!({ "id": id });
            let removed_id = id.clone();
            match runtime_host_or_store_unit(
                &runtime,
                "sshTarget.remove",
                &payload,
                |store| async move { store.remove_ssh_target(&id).await },
            )
            .await
            {
                Ok(()) => print_value(
                    &json!({ "id": removed_id }),
                    json_output,
                    "ssh target removed",
                ),
                Err(error) => return print_error(error),
            }
        }
        SshTargetAction::Status(SshTargetStatusArgs { id }) => {
            let store = match open_store(&runtime).await {
                Ok(store) => store,
                Err(error) => return print_error(error),
            };
            let value = if let Some(id) = id {
                match store.find_ssh_target(&id).await {
                    Ok(Some(target)) => json!(target),
                    Ok(None) => {
                        eprintln!("ssh target not found: {id}");
                        return 1;
                    }
                    Err(error) => return print_error(error),
                }
            } else {
                match store.list_ssh_targets().await {
                    Ok(targets) => json!(targets),
                    Err(error) => return print_error(error),
                }
            };
            print_value(&value, json_output, "ssh target status ready");
        }
        SshTargetAction::BootstrapPlan(args) => {
            let request = match ssh_bootstrap_request_from_plan_args(args) {
                Ok(request) => request,
                Err(error) => return print_error(error),
            };
            let fallback_request = request.clone();
            let value = match runtime_host_or_store(
                &runtime,
                "sshTarget.bootstrap.plan",
                &request,
                |store| async move { build_ssh_bootstrap_plan(&store, &fallback_request).await },
            )
            .await
            {
                Ok(plan) => plan,
                Err(error) => return print_error(error),
            };
            print_value(&value, json_output, "ssh bootstrap plan ready");
        }
        SshTargetAction::Bootstrap(args) => {
            let request = match ssh_bootstrap_request_from_args(args) {
                Ok(request) => request,
                Err(error) => return print_error(error),
            };
            let payload = request.clone();
            let value: Value = if let Some(mut client) =
                match RuntimeHostRpcClient::connect(&runtime_dir(&runtime)).await {
                    Ok(client) => client,
                    Err(error) => return print_error(error),
                } {
                match client
                    .request_value("sshTarget.bootstrap.start", &payload)
                    .await
                {
                    Ok(value) => value,
                    Err(error) => return print_error(error),
                }
            } else {
                let store = match open_store(&runtime).await {
                    Ok(store) => store,
                    Err(error) => return print_error(error),
                };
                let cache_dir = runtime_dir(&runtime).join("runtime-artifacts");
                let job_id = new_bootstrap_job_id();
                match run_ssh_bootstrap(store, cache_dir, request, job_id, |progress| {
                    if json_output {
                        eprintln!(
                            "{}",
                            serde_json::to_string(&progress).unwrap_or_else(|_| "{}".to_string())
                        );
                    } else {
                        eprintln!("{}", progress.message);
                    }
                })
                .await
                {
                    Ok(target) => json!(target),
                    Err(error) => return print_error(error),
                }
            };
            print_value(&value, json_output, "ssh bootstrap started");
        }
        SshTargetAction::BootstrapCancel(IdArgs { id }) => {
            let payload = json!({ "id": id });
            let value: Value = if let Some(mut client) =
                match RuntimeHostRpcClient::connect(&runtime_dir(&runtime)).await {
                    Ok(client) => client,
                    Err(error) => return print_error(error),
                } {
                match client
                    .request_value("sshTarget.bootstrap.cancel", &payload)
                    .await
                {
                    Ok(value) => value,
                    Err(error) => return print_error(error),
                }
            } else {
                return print_error("no active runtime host bootstrap job is available to cancel");
            };
            print_value(&value, json_output, "ssh bootstrap cancelled");
        }
    }
    0
}

async fn run_mobile_command(command: MobileCommand) -> i32 {
    let runtime = command.runtime;
    let json_output = command.output.json;
    match command.action {
        MobileAction::Status => {
            let runtime_host_active =
                match RuntimeHostRpcClient::connect_mobile(&runtime_dir(&runtime)).await {
                    Ok(client) => client.is_some(),
                    Err(_) => false,
                };
            let store = match open_store(&runtime).await {
                Ok(store) => store,
                Err(error) => return print_error(error),
            };
            match mobile_status(&store, Some(runtime_host_active)).await {
                Ok(status) => print_value(&status, json_output, "mobile status ready"),
                Err(error) => return print_error(error),
            }
        }
        MobileAction::Enable(args) => {
            let request = MobileSettingsUpdateRequest {
                enabled: Some(true),
                remote_access_enabled: None,
                bind_host: args.bind_host,
                port: args.port,
                endpoint_mode: if args.lan {
                    Some(MobileEndpointMode::Lan)
                } else if args.netbird {
                    Some(MobileEndpointMode::Netbird)
                } else {
                    args.tailscale.then_some(MobileEndpointMode::Tailscale)
                },
                netbird_endpoint: args.netbird.then_some(args.netbird_endpoint.into()),
            };
            match mobile_runtime_host_request::<MobileAccessSettings, _>(
                &runtime,
                "mobile.settings.update",
                &request,
            )
            .await
            {
                Ok(settings) => print_value(&settings, json_output, "mobile access enabled"),
                Err(error) => return print_error(error),
            }
        }
        MobileAction::Disable => {
            let request = MobileSettingsUpdateRequest {
                enabled: Some(false),
                remote_access_enabled: None,
                bind_host: None,
                port: None,
                endpoint_mode: None,
                netbird_endpoint: None,
            };
            let fallback_request = request.clone();
            match mobile_runtime_host_or_store(
                &runtime,
                "mobile.settings.update",
                &request,
                |store| async move { update_mobile_settings(&store, fallback_request).await },
            )
            .await
            {
                Ok(settings) => print_value(&settings, json_output, "mobile access disabled"),
                Err(error) => return print_error(error),
            }
        }
        MobileAction::Pairing(command) => match command.action {
            MobilePairingAction::Create(args) => {
                let request = MobilePairingCreateRequest {
                    endpoint: args.endpoint,
                    device_name: args.device_name,
                    expires_minutes: args.expires_minutes,
                };
                match mobile_runtime_host_request::<MobilePairingOfferPayload, _>(
                    &runtime,
                    "mobile.pairing.create",
                    &request,
                )
                .await
                {
                    Ok(offer) => print_value(&offer, json_output, "mobile pairing offer created"),
                    Err(error) => return print_error(error),
                }
            }
            MobilePairingAction::Claim(args) => {
                let request = MobileDevicePairRequest {
                    pairing_id: args.pairing_id,
                    pairing_secret: args.pairing_secret,
                    device_name: args.device_name,
                    public_key_b64: args.public_key_b64,
                };
                let fallback_request = request.clone();
                match mobile_runtime_host_or_store(
                    &runtime,
                    "mobile.device.pair",
                    &request,
                    |store| async move { pair_mobile_device(&store, fallback_request).await },
                )
                .await
                {
                    Ok(device) => print_value(&device, json_output, "mobile device paired"),
                    Err(error) => return print_error(error),
                }
            }
            MobilePairingAction::Cancel(IdArgs { id }) => {
                let payload = json!({ "id": id });
                let cancelled_id = id.clone();
                match mobile_runtime_host_or_store_unit(
                    &runtime,
                    "mobile.pairing.cancel",
                    &payload,
                    |store| async move { cancel_mobile_pairing_offer(&store, &id).await },
                )
                .await
                {
                    Ok(()) => print_value(
                        &json!({ "id": cancelled_id }),
                        json_output,
                        "mobile pairing offer cancelled",
                    ),
                    Err(error) => return print_error(error),
                }
            }
        },
        MobileAction::Devices(command) => {
            match command.action {
                MobileDevicesAction::List(args) => {
                    let payload = json!({ "includeRevoked": args.include_revoked });
                    match mobile_runtime_host_or_store(
                    &runtime,
                    "mobile.device.list",
                    &payload,
                    |store| async move { list_mobile_devices(&store, args.include_revoked).await },
                )
                .await
                {
                    Ok(devices) => print_value(&json!({ "kind": "mobileDevices", "items": devices, "filters": { "includeRevoked": args.include_revoked } }), json_output, "mobile devices listed"),
                    Err(error) => return print_error(error),
                }
                }
                MobileDevicesAction::Rename(args) => {
                    let payload = json!({ "id": args.id, "displayName": args.name });
                    match mobile_runtime_host_or_store::<MobileDeviceSummary, _, _>(
                        &runtime,
                        "mobile.device.rename",
                        &payload,
                        |store| async move {
                            rename_mobile_device(&store, &args.id, &args.name).await
                        },
                    )
                    .await
                    {
                        Ok(device) => print_value(&device, json_output, "mobile device renamed"),
                        Err(error) => return print_error(error),
                    }
                }
                MobileDevicesAction::Revoke(IdArgs { id }) => {
                    let payload = json!({ "id": id });
                    let revoked_id = id.clone();
                    match mobile_runtime_host_or_store_unit(
                        &runtime,
                        "mobile.device.revoke",
                        &payload,
                        |store| async move { revoke_mobile_device(&store, &id).await },
                    )
                    .await
                    {
                        Ok(()) => print_value(
                            &json!({ "id": revoked_id }),
                            json_output,
                            "mobile device revoked",
                        ),
                        Err(error) => return print_error(error),
                    }
                }
                MobileDevicesAction::Delete(IdArgs { id }) => {
                    let payload = json!({ "id": id });
                    let deleted_id = id.clone();
                    match mobile_runtime_host_or_store_unit(
                        &runtime,
                        "mobile.device.delete",
                        &payload,
                        |store| async move { delete_mobile_device(&store, &id).await },
                    )
                    .await
                    {
                        Ok(()) => print_value(
                            &json!({ "id": deleted_id }),
                            json_output,
                            "mobile device deleted",
                        ),
                        Err(error) => return print_error(error),
                    }
                }
            }
        }
    }
    0
}

async fn runtime_host_or_store<T, P, Fut>(
    args: &RuntimeDirArgs,
    request_type: &str,
    payload: &P,
    store_operation: impl FnOnce(RuntimeStore) -> Fut,
) -> anyhow::Result<T>
where
    T: DeserializeOwned,
    P: Serialize + ?Sized,
    Fut: Future<Output = anyhow::Result<T>>,
{
    if let Some(mut client) = RuntimeHostRpcClient::connect(&runtime_dir(args)).await? {
        return client.request(request_type, payload).await;
    }
    store_operation(open_store(args).await?).await
}

async fn runtime_host_required(args: &RuntimeDirArgs) -> anyhow::Result<RuntimeHostRpcClient> {
    RuntimeHostRpcClient::connect_or_start(&runtime_dir(args)).await
}

async fn mobile_runtime_host_required(
    args: &RuntimeDirArgs,
) -> anyhow::Result<RuntimeHostRpcClient> {
    RuntimeHostRpcClient::connect_or_start_mobile(&runtime_dir(args)).await
}

async fn mobile_runtime_host_request<T, P>(
    args: &RuntimeDirArgs,
    request_type: &str,
    payload: &P,
) -> anyhow::Result<T>
where
    T: DeserializeOwned,
    P: Serialize + ?Sized,
{
    let mut client = mobile_runtime_host_required(args).await?;
    client.request(request_type, payload).await
}

async fn mobile_runtime_host_or_store<T, P, Fut>(
    args: &RuntimeDirArgs,
    request_type: &str,
    payload: &P,
    store_operation: impl FnOnce(RuntimeStore) -> Fut,
) -> anyhow::Result<T>
where
    T: DeserializeOwned,
    P: Serialize + ?Sized,
    Fut: Future<Output = anyhow::Result<T>>,
{
    if let Some(mut client) = RuntimeHostRpcClient::connect_mobile(&runtime_dir(args)).await? {
        return client.request(request_type, payload).await;
    }
    store_operation(open_store(args).await?).await
}

async fn mobile_runtime_host_or_store_unit<P, Fut>(
    args: &RuntimeDirArgs,
    request_type: &str,
    payload: &P,
    store_operation: impl FnOnce(RuntimeStore) -> Fut,
) -> anyhow::Result<()>
where
    P: Serialize + ?Sized,
    Fut: Future<Output = anyhow::Result<()>>,
{
    if let Some(mut client) = RuntimeHostRpcClient::connect_mobile(&runtime_dir(args)).await? {
        client.request_value(request_type, payload).await?;
        return Ok(());
    }
    store_operation(open_store(args).await?).await
}

async fn upsert_ssh_target_from_cli(
    args: &RuntimeDirArgs,
    mut target: SshTarget,
) -> anyhow::Result<SshTarget> {
    if let Some(mut client) = RuntimeHostRpcClient::connect(&runtime_dir(args)).await? {
        preserve_ssh_target_install_dir_from_runtime(&mut client, &mut target).await?;
        return client.request("sshTarget.upsert", &target).await;
    }
    let store = open_store(args).await?;
    preserve_ssh_target_install_dir_from_store(&store, &mut target).await?;
    store.upsert_ssh_target(target).await
}

async fn preserve_ssh_target_install_dir_from_runtime(
    client: &mut RuntimeHostRpcClient,
    target: &mut SshTarget,
) -> anyhow::Result<()> {
    if target.install_dir.is_some() {
        return Ok(());
    }
    let targets: Vec<SshTarget> = client.request("sshTarget.list", &json!({})).await?;
    if let Some(existing) = targets
        .into_iter()
        .find(|existing| existing.id == target.id)
    {
        target.install_dir = existing.install_dir;
    }
    Ok(())
}

async fn preserve_ssh_target_install_dir_from_store(
    store: &RuntimeStore,
    target: &mut SshTarget,
) -> anyhow::Result<()> {
    if target.install_dir.is_some() {
        return Ok(());
    }
    if let Some(existing) = store.find_ssh_target(&target.id).await? {
        target.install_dir = existing.install_dir;
    }
    Ok(())
}

async fn runtime_host_or_store_unit<P, Fut>(
    args: &RuntimeDirArgs,
    request_type: &str,
    payload: &P,
    store_operation: impl FnOnce(RuntimeStore) -> Fut,
) -> anyhow::Result<()>
where
    P: Serialize + ?Sized,
    Fut: Future<Output = anyhow::Result<()>>,
{
    if let Some(mut client) = RuntimeHostRpcClient::connect(&runtime_dir(args)).await? {
        client.request_value(request_type, payload).await?;
        return Ok(());
    }
    store_operation(open_store(args).await?).await
}

async fn open_store(args: &RuntimeDirArgs) -> anyhow::Result<RuntimeStore> {
    RuntimeStore::open(&runtime_dir(args)).await
}

pub(crate) fn runtime_dir(args: &RuntimeDirArgs) -> PathBuf {
    if let Some(dir) = args
        .runtime_dir
        .as_ref()
        .filter(|value| !value.trim().is_empty())
    {
        return PathBuf::from(dir);
    }
    if let Ok(dir) = std::env::var("ALERA_RUNTIME_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    Path::new(&home).join(".alera").join("runtime")
}

fn project_from_args(args: ProjectAddArgs) -> Project {
    let now = Utc::now();
    Project {
        id: args.id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        name: args.name,
        repo_path: args.repo_path,
        created_at: now,
        updated_at: now,
        kind: match args.kind {
            ProjectKindArg::GitRepository => ProjectKind::GitRepository,
            ProjectKindArg::Folder => ProjectKind::Folder,
        },
    }
}

fn ssh_target_from_args(args: SshTargetAddArgs) -> SshTarget {
    let now = Utc::now();
    SshTarget {
        id: args.id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        alias: args.alias,
        host: args.host,
        port: args.port,
        username: args.username,
        platform: args.platform,
        arch: args.arch,
        auth_kind: match args.auth_kind {
            SshAuthKindArg::Password => SshAuthKind::Password,
            SshAuthKindArg::Key => SshAuthKind::Key,
            SshAuthKindArg::Agent => SshAuthKind::Agent,
        },
        created_at: now,
        updated_at: now,
        last_status: None,
        install_dir: None,
        runtime_version: None,
        runtime_platform: None,
        runtime_arch: None,
        bootstrap_status: Default::default(),
        last_bootstrap_at: None,
        last_checked_at: None,
        last_error: None,
    }
}

fn ssh_bootstrap_request_from_plan_args(
    args: SshTargetBootstrapPlanArgs,
) -> anyhow::Result<SshTargetBootstrapRequest> {
    Ok(SshTargetBootstrapRequest {
        target_id: args.id,
        channel: args.channel,
        version: args.version,
        install_dir: args.install_dir,
        platform: args.platform,
        arch: args.arch,
        archive_url: args.archive_url,
        archive_path: host_accessible_optional_path(args.archive_path)?,
        artifact_path: host_accessible_optional_path(args.artifact_path)?,
        manifest_public_key: args.manifest_public_key,
    })
}

fn ssh_bootstrap_request_from_args(
    args: SshTargetBootstrapArgs,
) -> anyhow::Result<SshTargetBootstrapRequest> {
    Ok(SshTargetBootstrapRequest {
        target_id: args.id,
        channel: args.channel,
        version: args.version,
        install_dir: args.install_dir,
        platform: args.platform,
        arch: args.arch,
        archive_url: args.archive_url,
        archive_path: host_accessible_optional_path(args.archive_path)?,
        artifact_path: host_accessible_optional_path(args.artifact_path)?,
        manifest_public_key: args.manifest_public_key,
    })
}

fn host_accessible_optional_path(value: Option<String>) -> anyhow::Result<Option<PathBuf>> {
    value
        .map(|path| {
            std::env::current_dir().map(|current_dir| host_accessible_path(path, &current_dir))
        })
        .transpose()
        .map_err(Into::into)
}

fn host_accessible_path(value: String, current_dir: &Path) -> PathBuf {
    let path = PathBuf::from(value);
    if path.is_absolute() {
        path
    } else {
        current_dir.join(path)
    }
}

fn workspace_add_payload(args: WorkspaceAddArgs) -> anyhow::Result<Value> {
    Ok(json!({
        "id": args.id,
        "projectId": args.project_id,
        "name": args.name,
        "branch": args.branch,
        "sourceBranch": args.source_branch,
        "reuseExistingBranch": args.reuse_existing_branch,
        "workspaceRoot": host_accessible_optional_string_path(args.workspace_root)?,
        "path": host_accessible_optional_string_path(args.path)?,
        "parentWorkspaceId": args.parent_workspace_id,
    }))
}

pub(crate) fn host_accessible_optional_string_path(
    value: Option<String>,
) -> anyhow::Result<Option<String>> {
    let Some(value) = value else {
        return Ok(None);
    };
    let Some(path) = normalized_workspace_path_value(&value) else {
        return Ok(None);
    };
    let current_dir = std::env::current_dir()?;
    Ok(Some(
        host_accessible_path(path, &current_dir)
            .to_string_lossy()
            .into_owned(),
    ))
}

fn normalized_workspace_path_value(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

async fn cascade_preview(
    store: &RuntimeStore,
    args: CascadePreviewArgs,
) -> anyhow::Result<CascadePreview> {
    store
        .cascade_preview(
            &args.workspace_ids,
            &args.tag_ids,
            args.include_descendants,
            args.include_tags,
        )
        .await
}

pub(crate) fn print_value<T: Serialize>(value: &T, json_output: bool, message: &str) {
    if json_output {
        println!(
            "{}",
            serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_string())
        );
    } else {
        println!("{message}");
    }
}

/// The desktop asks once more before a branch with unmerged commits goes, and
/// needs the facts of the refusal for it.
fn print_removal_refusal(error: anyhow::Error, for_app: bool) -> i32 {
    if let Some(conflict) = error
        .downcast_ref::<runtime_host_client::HostRefusal>()
        .and_then(|refusal| refusal.conflict.as_ref())
    {
        if for_app {
            println!("{conflict}");
        } else if let Some(tip) = conflict["details"]["tip"].as_str() {
            eprintln!("To delete it anyway, add --confirm-unmerged {tip}");
        }
    }
    print_error(error)
}

pub(crate) fn print_error(error: impl std::fmt::Display) -> i32 {
    eprintln!("{error}");
    1
}

#[cfg(test)]
mod main_tests;
