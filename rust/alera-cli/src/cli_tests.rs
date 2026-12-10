use clap::Parser;

use crate::cli::{
    AgentProfileAction, Cli, Command, IdArgs, TerminalHostArgs, WorkspaceAction, WorkspaceCommand,
};
use crate::cli_orchestration::{OrchestrationAction, OrchestrationCommand};

#[test]
fn project_config_effective_and_clear_are_explicit_subcommands() {
    for (verb, expected_clear) in [("config-effective", false), ("config-clear", true)] {
        let parsed =
            Cli::try_parse_from(["alera", "project", "--json", verb, "--id", "test-project"])
                .expect("project source command must parse");
        match parsed.command {
            Command::Project(crate::cli::ProjectCommand {
                action: crate::cli::ProjectAction::ConfigEffective(IdArgs { id }),
                ..
            }) if !expected_clear => assert_eq!(id, "test-project"),
            Command::Project(crate::cli::ProjectCommand {
                action: crate::cli::ProjectAction::ConfigClear(IdArgs { id }),
                ..
            }) if expected_clear => assert_eq!(id, "test-project"),
            other => panic!("incorrect config command: {other:?}"),
        }
    }
}

#[test]
fn project_config_set_accepts_stdin_sentinel_without_secret_commandline() {
    let parsed = Cli::try_parse_from([
        "alera",
        "project",
        "--json",
        "config-set",
        "--id",
        "proj-1",
        "--config-json",
        "-",
    ])
    .expect("bounded stdin marker is a valid ProjectConfig arg");
    assert!(matches!(
        parsed.command,
        Command::Project(crate::cli::ProjectCommand {
            action: crate::cli::ProjectAction::ConfigSet(
                crate::cli::ProjectConfigSetArgs { config_json, id }
            ),
            ..
        }) if config_json == "-" && id == "proj-1"
    ));
}

#[test]
fn terminal_stream_is_explicit_no_start_native_ipc_only() {
    let parsed = Cli::try_parse_from(["alera", "terminal", "--no-start", "--json", "stream"])
        .expect("stream command");
    assert!(matches!(
        parsed.command,
        Command::Terminal(crate::cli::TerminalCommand {
            no_start: true,
            action: crate::cli::TerminalAction::Stream,
            ..
        })
    ));
}

#[test]
fn global_agent_guarded_write_requires_both_host_owner_ids() {
    let parsed = Cli::try_parse_from([
        "alera",
        "terminal",
        "--no-start",
        "write",
        "--handle",
        "session-1",
        "--stdin",
        "--submit",
        "--expected-workspace-id",
        "workspace-1",
        "--expected-tab-id",
        "tab-1",
    ])
    .expect("guarded Agent write");
    match parsed.command {
        Command::Terminal(crate::cli::TerminalCommand {
            no_start: true,
            action: crate::cli::TerminalAction::Write(args),
            ..
        }) => {
            assert_eq!(args.expected_workspace_id.as_deref(), Some("workspace-1"));
            assert_eq!(args.expected_tab_id.as_deref(), Some("tab-1"));
            assert!(args.submit);
        }
        other => panic!("unexpected command: {other:?}"),
    }
    assert!(Cli::try_parse_from([
        "alera",
        "terminal",
        "--no-start",
        "write",
        "--handle",
        "session-1",
        "--stdin",
        "--expected-workspace-id",
        "workspace-1",
    ])
    .is_err());
    assert!(Cli::try_parse_from([
        "alera",
        "terminal",
        "--no-start",
        "write",
        "--handle",
        "session-1",
        "--stdin",
        "--expected-tab-id",
        "tab-1",
    ])
    .is_err());
}

#[test]
fn verified_terminal_close_parses_exact_identity_and_explicit_ack() {
    let args = [
        "alera",
        "terminal",
        "--no-start",
        "close-verified",
        "--handle=session-1",
        "--expected-workspace-id=workspace-2",
        "--expected-tab-id=tab-3",
        "--confirm-close",
    ];
    let parsed = Cli::try_parse_from(args).unwrap();
    match parsed.command {
        Command::Terminal(crate::cli::TerminalCommand {
            no_start: true,
            action: crate::cli::TerminalAction::CloseVerified(close),
            ..
        }) => {
            assert_eq!(close.handle, "session-1");
            assert_eq!(close.expected_workspace_id, "workspace-2");
            assert_eq!(close.expected_tab_id, "tab-3");
            assert!(close.confirm_close);
            assert!(!close.inspect_only);
        }
        _ => panic!("wrong explicit close command"),
    }
    assert!(Cli::try_parse_from([
        "alera", "terminal", "--no-start","close-verified",
        "--handle=session-1","--expected-workspace-id=workspace-2"
    ]).is_err());
    let inspect=["alera","terminal","--no-start","close-verified","--handle=session-1",
        "--expected-workspace-id=workspace-2","--expected-tab-id=tab-3","--inspect-only"];
    let parsed=Cli::try_parse_from(inspect).unwrap();
    assert!(matches!(parsed.command,Command::Terminal(crate::cli::TerminalCommand{
        action:crate::cli::TerminalAction::CloseVerified(ref close),..
    }) if close.inspect_only&&!close.confirm_close));
    let mut conflicting=inspect.to_vec();conflicting.push("--confirm-close");
    assert!(Cli::try_parse_from(conflicting).is_err());
}

#[test]
fn global_agent_control_parses_fixed_action_and_explicit_host_identity() {
    for action in ["interrupt", "terminate"] {
        let parsed = Cli::try_parse_from([
            "alera",
            "terminal",
            "--no-start",
            "control-agent-verified",
            "--handle",
            "term-1",
            "--expected-workspace-id",
            "ws-1",
            "--expected-tab-id",
            "tab-1",
            "--action",
            action,
            "--confirm-terminate",
        ])
        .expect("valid verified Agent action");
        assert!(matches!(
            parsed.command,
            Command::Terminal(crate::cli::TerminalCommand {
                no_start: true,
                action: crate::cli::TerminalAction::ControlAgentVerified(_),
                ..
            })
        ));
    }
    assert!(Cli::try_parse_from([
        "alera",
        "terminal",
        "--no-start",
        "control-agent-verified",
        "--handle",
        "term-1",
        "--expected-workspace-id",
        "ws-1",
        "--action",
        "terminate",
    ])
    .is_err());
    assert!(Cli::try_parse_from([
        "alera",
        "terminal",
        "--no-start",
        "control-agent-verified",
        "--handle",
        "term-1",
        "--expected-workspace-id",
        "ws-1",
        "--expected-tab-id",
        "tab-1",
        "--action",
        "wipe",
    ])
    .is_err());
}

#[test]
fn terminal_no_start_requires_explicit_opt_in_and_parses_for_read_and_list() {
    let explicit = Cli::try_parse_from([
        "alera",
        "terminal",
        "--no-start",
        "--json",
        "read",
        "--handle",
        "term-1",
        "--max-bytes",
        "8192",
    ])
    .unwrap();
    assert!(matches!(
        explicit.command,
        Command::Terminal(crate::cli::TerminalCommand {
            no_start: true,
            action: crate::cli::TerminalAction::Read(_),
            ..
        })
    ));
    let legacy = Cli::try_parse_from(["alera", "terminal", "list"]).unwrap();
    assert!(matches!(
        legacy.command,
        Command::Terminal(crate::cli::TerminalCommand {
            no_start: false,
            action: crate::cli::TerminalAction::List(_),
            ..
        })
    ));
    let read_only_list = Cli::try_parse_from(["alera", "terminal", "--no-start", "list"]).unwrap();
    assert!(matches!(
        read_only_list.command,
        Command::Terminal(crate::cli::TerminalCommand {
            no_start: true,
            action: crate::cli::TerminalAction::List(_),
            ..
        })
    ));
}

#[test]
fn verified_external_attach_requires_all_identity_flags() {
    let base = ["alera", "terminal", "--no-start", "attach-verified",
        "--handle=pty-1", "--expected-workspace-id=ws-1", "--expected-tab-id=tab-1"];
    assert!(Cli::try_parse_from(base).is_err());
    let parsed = Cli::try_parse_from(base.into_iter().chain([
        "--expected-pty-instance=2d40ec38-4a1c-4b74-ade0-8db70e4e3227:1"])).unwrap();
    assert!(matches!(parsed.command, Command::Terminal(crate::cli::TerminalCommand {
        no_start: true, action: crate::cli::TerminalAction::AttachVerified(_), ..
    })));
    assert!(Cli::try_parse_from(["alera", "terminal", "--no-start", "external-attach-target", "--handle=pty-1"]).is_err());
    let parsed = Cli::try_parse_from(["alera", "terminal", "--no-start", "--json",
        "external-attach-target", "--handle=pty-1", "--expected-workspace-id=ws-1", "--expected-tab-id=tab-1"]).unwrap();
    assert!(matches!(parsed.command, Command::Terminal(crate::cli::TerminalCommand {
        no_start: true, action: crate::cli::TerminalAction::ExternalAttachTarget(_), ..
    })));
}

#[test]
fn terminal_workspaces_and_create_parse_only_explicit_host_id() {
    let workspaces =
        Cli::try_parse_from(["alera", "terminal", "--no-start", "--json", "workspaces"]).unwrap();
    assert!(matches!(
        workspaces.command,
        Command::Terminal(crate::cli::TerminalCommand {
            no_start: true,
            action: crate::cli::TerminalAction::Workspaces,
            ..
        })
    ));
    let create = Cli::try_parse_from([
        "alera",
        "terminal",
        "--no-start",
        "--json",
        "create",
        "--workspace-id",
        "workspace-1",
    ])
    .unwrap();
    match create.command {
        Command::Terminal(crate::cli::TerminalCommand {
            no_start: true,
            action: crate::cli::TerminalAction::Create(args),
            ..
        }) => assert_eq!(args.workspace_id, "workspace-1"),
        other => panic!("unexpected CLI parse: {other:?}"),
    }
    assert!(Cli::try_parse_from(["alera", "terminal", "--no-start", "create"]).is_err());
}

#[test]
fn terminal_create_agent_requires_explicit_bounded_host_and_installed_agent_identity() {
    let parsed = Cli::try_parse_from([
        "alera",
        "terminal",
        "--no-start",
        "--json",
        "create-agent",
        "--workspace-id",
        "workspace-1",
        "--agent-id",
        "codex",
        "--executable-path",
        "C:/Agents/codex.exe",
    ])
    .unwrap();
    match parsed.command {
        Command::Terminal(crate::cli::TerminalCommand {
            no_start: true,
            action: crate::cli::TerminalAction::CreateAgent(args),
            ..
        }) => {
            assert_eq!(args.workspace_id, "workspace-1");
            assert_eq!(args.agent_id, "codex");
            assert_eq!(args.executable_path, "C:/Agents/codex.exe");
        }
        other => panic!("unexpected Native create-agent CLI: {other:?}"),
    }
    assert!(Cli::try_parse_from([
        "alera",
        "terminal",
        "--no-start",
        "create-agent",
        "--workspace-id",
        "workspace-1",
        "--agent-id",
        "codex",
    ])
    .is_err());
}

#[test]
fn terminal_resize_is_explicit_and_requires_full_viewport() {
    let parsed = Cli::try_parse_from([
        "alera",
        "terminal",
        "--no-start",
        "--json",
        "resize",
        "--handle",
        "term-123",
        "--cols",
        "120",
        "--rows",
        "36",
    ])
    .unwrap();
    match parsed.command {
        Command::Terminal(crate::cli::TerminalCommand {
            no_start: true,
            action: crate::cli::TerminalAction::Resize(args),
            ..
        }) => {
            assert_eq!(args.handle, "term-123");
            assert_eq!(args.cols, 120);
            assert_eq!(args.rows, 36);
        }
        other => panic!("unexpected Resize CLI parse: {other:?}"),
    }
    assert!(Cli::try_parse_from([
        "alera",
        "terminal",
        "--no-start",
        "resize",
        "--handle",
        "term-123",
    ])
    .is_err());
}

#[test]
fn runtime_clear_parses_force_as_an_explicit_live_host_override() {
    let cli = Cli::try_parse_from([
        "alera",
        "runtime",
        "--runtime-dir",
        "/tmp/alera-runtime",
        "clear",
        "--force",
    ])
    .unwrap();

    assert!(matches!(
        cli.command,
        Command::Runtime(crate::cli::RuntimeCommand {
            action: crate::cli::RuntimeAction::Clear(crate::cli::RuntimeClearArgs { force: true }),
            ..
        })
    ));
}

#[test]
fn agent_profile_commands_parse_administrative_contract() {
    use crate::cli::{AgentProfileAction, AgentProfileLaunchModeArg};

    let create = Cli::try_parse_from([
        "alera",
        "agent-profile",
        "--runtime-dir",
        "/tmp/alera-runtime",
        "--json",
        "create",
        "--name",
        "Codex Sol",
        "--agent-type",
        "codex",
        "--launch-mode",
        "managed",
        "--managed-config",
        r#"{"model":"gpt-5.6-sol"}"#,
    ])
    .unwrap();

    assert!(matches!(
        create.command,
        Command::AgentProfile(crate::cli::AgentProfileCommand {
            action: AgentProfileAction::Create(args),
            ..
        }) if matches!(args.launch_mode, AgentProfileLaunchModeArg::Managed)
            && args.managed.managed_config.as_deref() == Some(r#"{"model":"gpt-5.6-sol"}"#)
    ));

    let update = Cli::try_parse_from([
        "alera",
        "agent-profile",
        "update",
        "--profile-name",
        "Codex Sol",
        "--expected-revision",
        "4",
        "--clear-quota-group",
    ])
    .unwrap();
    assert!(matches!(
        update.command,
        Command::AgentProfile(crate::cli::AgentProfileCommand {
            action: AgentProfileAction::Update(args),
            ..
        }) if args.target.selector.profile_name.as_deref() == Some("Codex Sol")
            && args.target.expected_revision == Some(4)
            && args.clear_quota_group
    ));
}

#[test]
fn agent_profile_cli_rejects_ambiguous_or_unconfirmed_input() {
    for args in [
        vec![
            "alera",
            "agent-profile",
            "show",
            "--profile-id",
            "prof_1",
            "--profile-name",
            "Codex",
        ],
        vec![
            "alera",
            "agent-profile",
            "create",
            "--name",
            "Codex",
            "--agent-type",
            "codex",
            "--launch-mode",
            "managed",
            "--managed-config",
            "{}",
            "--managed-config-file",
            "profile.json",
        ],
        vec!["alera", "agent-profile", "remove", "--profile-id", "prof_1"],
    ] {
        assert!(Cli::try_parse_from(args).is_err());
    }
}

#[test]
fn convenience_launch_verbs_parse_profile_and_prompt_sources() {
    let launch = Cli::try_parse_from([
        "alera",
        "agent-profile",
        "launch",
        "--profile",
        "Codex Sol",
        "--prompt",
        "Fix the flaky test",
    ])
    .unwrap();
    match launch.command {
        Command::AgentProfile(command) => match command.action {
            AgentProfileAction::Launch(args) => {
                assert_eq!(args.selector.profile.as_deref(), Some("Codex Sol"));
                assert_eq!(args.prompt.prompt.as_deref(), Some("Fix the flaky test"));
            }
            other => panic!("expected launch, got {other:?}"),
        },
        other => panic!("expected agent-profile, got {other:?}"),
    }

    let start = Cli::try_parse_from([
        "alera",
        "workspace",
        "start",
        "--profile-name",
        "Codex Sol",
        "--prompt",
        "Add dark mode",
        "--no-parent",
    ])
    .unwrap();
    match start.command {
        Command::Workspace(WorkspaceCommand {
            action: WorkspaceAction::Start(args),
            ..
        }) => {
            assert_eq!(args.selector.profile_name.as_deref(), Some("Codex Sol"));
            assert!(args.no_parent);
        }
        other => panic!("expected workspace start, got {other:?}"),
    }

    let delegate = Cli::try_parse_from([
        "alera",
        "orchestration",
        "delegate",
        "--profile",
        "Codex Sol",
        "--spec",
        "Review test coverage",
    ])
    .unwrap();
    match delegate.command {
        Command::Orchestration(OrchestrationCommand {
            action: OrchestrationAction::Delegate(args),
            ..
        }) => {
            assert_eq!(args.selector.profile.as_deref(), Some("Codex Sol"));
            assert_eq!(args.spec.spec.as_deref(), Some("Review test coverage"));
            assert!(!args.new_workspace);
        }
        other => panic!("expected orchestration delegate, got {other:?}"),
    }

    let isolated = Cli::try_parse_from([
        "alera",
        "orchestration",
        "delegate",
        "--profile-id",
        "prof_1",
        "--spec",
        "Implement the API",
        "--new-workspace",
    ])
    .unwrap();
    match isolated.command {
        Command::Orchestration(OrchestrationCommand {
            action: OrchestrationAction::Delegate(args),
            ..
        }) => {
            assert_eq!(args.selector.profile_id.as_deref(), Some("prof_1"));
            assert!(args.new_workspace);
        }
        other => panic!("expected isolated delegate, got {other:?}"),
    }
}

#[test]
fn convenience_launch_verbs_reject_conflicting_sources() {
    assert!(Cli::try_parse_from([
        "alera",
        "agent-profile",
        "launch",
        "--profile",
        "Codex Sol",
        "--prompt",
        "one",
        "--prompt-file",
        "prompt.txt",
    ])
    .is_err());
    assert!(Cli::try_parse_from([
        "alera",
        "orchestration",
        "delegate",
        "--profile",
        "Codex Sol",
        "--spec",
        "Review",
        "--workspace",
        "ws-1",
        "--new-workspace",
    ])
    .is_err());
    assert!(Cli::try_parse_from([
        "alera",
        "workspace",
        "add",
        "--project-id",
        "proj",
        "--branch",
        "feat/x",
        "--source-branch",
        "main",
    ])
    .is_ok());
}

#[test]
fn workspace_pin_commands_parse_workspace_ids() {
    let pin = Cli::try_parse_from(["alera", "workspace", "pin", "--id", "workspace-1"]).unwrap();
    let unpin =
        Cli::try_parse_from(["alera", "workspace", "unpin", "--id", "workspace-2"]).unwrap();

    assert!(matches!(
        pin.command,
        Command::Workspace(WorkspaceCommand {
            action: WorkspaceAction::Pin(IdArgs { id }),
            ..
        }) if id == "workspace-1"
    ));
    assert!(matches!(
        unpin.command,
        Command::Workspace(WorkspaceCommand {
            action: WorkspaceAction::Unpin(IdArgs { id }),
            ..
        }) if id == "workspace-2"
    ));
}

#[test]
fn replacement_runtime_host_arguments_preserve_effective_configuration() {
    let cli = Cli::try_parse_from([
        "alera",
        "runtime-host",
        "--runtime-dir",
        "/tmp/alera",
        "--control-file",
        "/tmp/alera/runtime-host.json",
        "--token",
        "replacement-token",
        "--empty-shutdown-delay-seconds",
        "41",
        "--detached-session-shutdown-delay-seconds",
        "73",
        "--scrollback-bytes",
        "4096",
        "--restore-snapshot-bytes",
        "2048",
        "--login-shell",
        "false",
        "--persistent",
        "--crash-reporting",
        "--handoff-owner-pid",
        "1234",
        "--handoff-owner-start-marker",
        "5678",
    ])
    .unwrap();

    assert!(matches!(
        cli.command,
        Command::RuntimeHost(TerminalHostArgs {
            empty_shutdown_delay_seconds: 41,
            detached_session_shutdown_delay_seconds: 73,
            scrollback_bytes: 4096,
            restore_snapshot_bytes: Some(2048),
            login_shell: Some(false),
            persistent: true,
            crash_reporting: true,
            handoff_owner_pid: Some(1234),
            handoff_owner_start_marker: Some(5678),
            ..
        })
    ));
}

#[test]
fn replacement_runtime_host_arguments_require_a_complete_owner_identity() {
    for incomplete in [
        ["--handoff-owner-pid", "1234"],
        ["--handoff-owner-start-marker", "5678"],
    ] {
        let error = Cli::try_parse_from(
            [
                "alera",
                "runtime-host",
                "--runtime-dir",
                "/tmp/alera",
                "--control-file",
                "/tmp/alera/runtime-host.json",
                "--token",
                "replacement-token",
            ]
            .into_iter()
            .chain(incomplete),
        )
        .expect_err("a partial owner identity must be rejected");

        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
    }
}

#[test]
fn task_wait_defaults_include_every_terminal_task_state() {
    let default =
        Cli::try_parse_from(["alera", "orchestration", "task-wait", "--task", "task-1"]).unwrap();
    let explicit = Cli::try_parse_from([
        "alera",
        "orchestration",
        "task-wait",
        "--task",
        "task-1",
        "--for",
        "completed",
    ])
    .unwrap();

    assert!(matches!(
        default.command,
        Command::Orchestration(OrchestrationCommand {
            action: OrchestrationAction::TaskWait(args),
            ..
        }) if args.targets == "completed,failed,stalled,cancelled"
    ));
    assert!(matches!(
        explicit.command,
        Command::Orchestration(OrchestrationCommand {
            action: OrchestrationAction::TaskWait(args),
            ..
        }) if args.targets == "completed"
    ));
}
