use super::*;

#[cfg(windows)]
#[path = "integration_config_native_windows_tests.rs"]
mod native_windows;

#[test]
fn grok_verified_home_keeps_user_hook_definitions_and_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let home = dunce::canonicalize(dir.path()).unwrap().join("portable home");
    let target = home.join("hooks").join("alera-status.json");
    let custom = json!({"hooks":[{"type":"command","command":"custom-observer"}]});
    write_json_object(&target, &Map::from_iter([
        ("hooks".to_owned(), json!({"SessionStart":[custom.clone()]})),
        ("userFlag".to_owned(), json!(true)),
    ])).unwrap();
    let script = home.join(format!("{MANAGED_MARKER}.cmd"));
    install_grok(&script, Some(&home)).unwrap();
    install_grok(&script, Some(&home)).unwrap();

    let result = read_json_object(&target).unwrap().unwrap();
    assert_eq!(result["userFlag"], json!(true));
    let start = result["hooks"]["SessionStart"].as_array().unwrap();
    assert_eq!(start.len(), 2);
    assert_eq!(start[0], custom);
    assert!(start[1].to_string().contains(MANAGED_MARKER));
    for event in ["SubagentStart", "SubagentStop"] {
        assert!(
            result["hooks"][event].as_array().is_some_and(|items| {
                items.iter().any(|item| item.to_string().contains(MANAGED_MARKER))
            }),
            "{event} must be installed"
        );
    }
    std::fs::write(&target, b"[]\n").unwrap();
    assert!(install_grok(&script, Some(&home)).is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"[]\n");
}

#[test]
fn removes_current_and_legacy_alera_definitions_only() {
    let definitions = vec![
        json!({"command": "/home/user/custom-hook.sh"}),
        json!({"command": "/home/user/.alera/agent-hooks/alera-claude-hook.sh"}),
        json!({"command": "/home/user/.alera/agent-hooks/alera-runtime-agent-hook.sh"}),
        json!({"command": "/home/user/.alera/agent-hooks/alera-devin-hook.cmd"}),
        json!({"command": "/home/user/.orca/agent-hooks/claude-hook.sh"}),
    ];

    let cleaned = clean_managed_definitions(Some(Value::Array(definitions)));

    assert_eq!(cleaned.len(), 2);
    assert!(cleaned[0].to_string().contains("custom-hook.sh"));
    assert!(cleaned[1].to_string().contains(".orca/agent-hooks"));
}

#[test]
fn omits_the_matcher_key_for_events_without_a_matcher() {
    let definition = managed_hook_definition(None, "/home/user/hook.sh");

    assert_eq!(
        definition,
        json!({ "hooks": [{ "type": "command", "command": "/home/user/hook.sh" }] })
    );
    assert!(definition.get("matcher").is_none());
}

#[test]
fn keeps_the_matcher_key_for_tool_scoped_events() {
    let definition = managed_hook_definition(Some("*"), "/home/user/hook.sh");

    assert_eq!(definition["matcher"], json!("*"));
}

#[test]
fn claude_registers_failure_completion_event() {
    assert!(CLAUDE_HOOK_EVENTS
        .iter()
        .any(|(event, matcher)| *event == "StopFailure" && matcher.is_none()));
}

#[cfg(windows)]
#[test]
fn windows_hook_execution_strategy_is_explicit_per_agent() {
    assert_eq!(
        windows_hook_execution_strategy("claude"),
        WindowsHookExecutionStrategy::GitBashToCmd
    );
    assert_eq!(
        windows_hook_execution_strategy("devin"),
        WindowsHookExecutionStrategy::DirectCmdScript
    );
    for agent in ["codex", "grok", "agy"] {
        assert_eq!(
            windows_hook_execution_strategy(agent),
            WindowsHookExecutionStrategy::NativeCmd,
            "{agent} must stay on the native Windows command runner"
        );
    }
}

#[cfg(windows)]
#[test]
fn claude_windows_hooks_bridge_git_bash_into_cmd() {
    let mut config = Map::new();
    install_claude_hooks_into(
        &mut config,
        Path::new(r"C:\Users\u\Alera Hooks\alera-runtime-agent-hook.cmd"),
    );

    let command = config["hooks"]["UserPromptSubmit"][0]["hooks"][0]["command"]
        .as_str()
        .expect("managed Claude command");

    assert_eq!(
        command,
        "MSYS2_ARG_CONV_EXCL='*' ALERA_AGENT_TYPE='claude' ALERA_AGENT_HOOK_EVENT='UserPromptSubmit' cmd.exe /d /s /c call 'C:\\Users\\u\\Alera Hooks\\alera-runtime-agent-hook.cmd'"
    );
}

#[test]
fn devin_hooks_preserve_user_definitions_and_omit_matchers() {
    let mut config = Map::from_iter([
        ("theme".to_string(), json!("dark")),
        (
            "hooks".to_string(),
            json!({
                "SessionStart": [
                    {"hooks": [{"type": "command", "command": "echo user-start"}]}
                ],
                "PreToolUse": [
                    {
                        "matcher": "Bash",
                        "hooks": [{"type": "command", "command": "echo user-tool"}]
                    },
                    {
                        "hooks": [{
                            "type": "command",
                            "command": "/old/.alera/agent-hooks/alera-runtime-agent-hook.sh"
                        }]
                    }
                ]
            }),
        ),
    ]);

    apply_devin_hooks(
        &mut config,
        Path::new("/home/user/.alera/agent-hooks/alera-runtime-agent-hook.sh"),
    );

    assert_eq!(config["theme"], json!("dark"));
    let hooks = config["hooks"].as_object().expect("hooks object");
    for event in [
        "SessionStart",
        "UserPromptSubmit",
        "PreToolUse",
        "PostToolUse",
        "PermissionRequest",
        "Stop",
        "SessionEnd",
    ] {
        let definitions = hooks[event].as_array().expect("hook definitions");
        let managed = definitions.last().expect("managed definition");
        assert!(
            managed.get("matcher").is_none(),
            "{event} must omit matcher"
        );
        let command = managed["hooks"][0]["command"].as_str().expect("command");
        assert!(command.contains("devin"), "{event} must target Devin");
        assert!(command.contains("alera-runtime-agent-hook"));
    }
    assert!(hooks["SessionStart"].to_string().contains("user-start"));
    assert!(hooks["PreToolUse"].to_string().contains("user-tool"));
    assert!(!hooks["PreToolUse"].to_string().contains("/old/.alera/"));
}

#[cfg(windows)]
#[test]
fn devin_windows_hooks_execute_in_both_git_bash_and_cmd() {
    let mut config = Map::new();
    apply_devin_hooks(
        &mut config,
        Path::new(r"C:\Users\u\Alera Hooks\alera-runtime-agent-hook.cmd"),
    );

    let command = config["hooks"]["SessionStart"][0]["hooks"][0]["command"]
        .as_str()
        .expect("managed Devin command");

    // Devin may invoke hooks through Git Bash or native cmd.exe. POSIX env
    // assignments are invalid in the native runner, so use a direct .cmd path
    // and pass agent/event via positional arguments instead.
    assert_eq!(
        command,
        "\"C:/Users/u/Alera Hooks/alera-runtime-agent-hook.cmd\" devin SessionStart"
    );
    assert!(!command.contains("MSYS2_ARG_CONV_EXCL"));
    assert!(!command.contains("alera-runtime-agent-hook.sh"));
}

fn agy_bundle(config: &Map<String, Value>) -> &Map<String, Value> {
    config["alera-status"].as_object().expect("bundle object")
}

#[test]
fn agy_bundle_uses_the_documented_lifecycle_and_tool_schemas() {
    let mut config = Map::new();

    apply_agy_bundle(
        &mut config,
        Path::new("/home/user/.alera/agent-hooks/hook.sh"),
    );

    let bundle = agy_bundle(&config);
    for event in ["PreInvocation", "PostInvocation", "Stop"] {
        let definition = bundle[event].as_array().expect("array")[0].clone();
        assert_eq!(definition["type"], json!("command"));
        assert_eq!(definition["timeout"], json!(10));
        assert!(definition.get("hooks").is_none(), "{event} must stay flat");
    }
    let tool = bundle["PostToolUse"].as_array().expect("array")[0].clone();
    assert_eq!(tool["matcher"], json!("*"));
    let handler = tool["hooks"].as_array().expect("array")[0].clone();
    assert_eq!(handler["type"], json!("command"));
    // Without this the handler inherits Antigravity's documented 30s default.
    assert_eq!(handler["timeout"], json!(10));
    // Antigravity requires a permission decision from PreToolUse, so Alera's
    // observational hook must not register it.
    assert!(bundle.get("PreToolUse").is_none());
}

#[test]
fn agy_bundle_keeps_user_entries_and_drops_alera_ones() {
    let mut config = Map::from_iter([(
        "alera-status".to_string(),
        json!({
            "enabled": false,
            "Stop": [
                { "type": "command", "command": "echo user" },
                { "type": "command", "command": "/home/user/.alera/agent-hooks/alera-agy-hook.sh" },
                { "type": "command", "command": "/home/user/.alera/agent-hooks/alera-runtime-agent-hook.sh" }
            ]
        }),
    )]);

    apply_agy_bundle(
        &mut config,
        Path::new("/home/user/.alera/agent-hooks/hook.sh"),
    );

    let bundle = agy_bundle(&config);
    // Installing is an explicit enable, so the documented opt-out cannot stay.
    assert!(bundle.get("enabled").is_none());
    let stop = bundle["Stop"].as_array().expect("array");
    assert_eq!(stop.len(), 2, "one user handler plus one Alera handler");
    assert_eq!(stop[0]["command"], json!("echo user"));
    assert_eq!(
        stop[1]["command"],
        json!(managed_command(
            Path::new("/home/user/.alera/agent-hooks/hook.sh"),
            "agy",
            "Stop"
        ))
    );
}

#[test]
fn portable_agy_wrapper_redirects_gemini_dir_next_to_the_launcher() {
    let root = tempfile::tempdir().unwrap();
    let launcher = root.path().join("agy-portable.cmd");
    std::fs::write(
        &launcher,
        "\
@echo off
setlocal
set \"AGY_PORTABLE_DATA_DIR=%~dp0data\\gemini\"
\"%~dp0agy.exe\" --gemini_dir=\"%AGY_PORTABLE_DATA_DIR%\" %*
endlocal
",
    )
    .unwrap();

    let contents = std::fs::read_to_string(&launcher).unwrap();
    assert_eq!(
        gemini_dirs_declared_by_launcher(&launcher, &contents),
        vec![root.path().join("data").join("gemini")]
    );
}

#[test]
fn agy_discovery_follows_a_scoop_shim_to_the_portable_wrapper() {
    let root = tempfile::tempdir().unwrap();
    let gemini = root.path().join("persist").join("gemini");
    let wrapper = root.path().join("agy-portable.cmd");
    let shim = root.path().join("agy.cmd");
    std::fs::write(
        &wrapper,
        format!("agy.exe --gemini_dir=\"{}\" %*\n", gemini.display()),
    )
    .unwrap();
    std::fs::write(
        &shim,
        format!(
            "@rem {}\n@\"{}\" %*\n",
            wrapper.display(),
            wrapper.display()
        ),
    )
    .unwrap();

    assert_eq!(
        discover_agy_gemini_dirs_from(std::slice::from_ref(&shim)),
        vec![gemini]
    );
}

#[test]
fn agy_discovery_ignores_an_unexpanded_gemini_dir() {
    let root = tempfile::tempdir().unwrap();
    let launcher = root.path().join("agy.cmd");
    std::fs::write(&launcher, "agy.exe --gemini_dir=\"%MISSING%\"\n").unwrap();

    assert!(discover_agy_gemini_dirs_from(std::slice::from_ref(&launcher)).is_empty());
}

#[cfg(windows)]
#[test]
fn agy_bundle_drops_desktop_windows_wrapper_handlers() {
    let mut config = Map::from_iter([(
        "alera-status".to_string(),
        json!({
            "Stop": [
                { "type": "command", "command": "C:\\Users\\u\\.alera\\agent-hooks\\alera-agy-stop.cmd" }
            ]
        }),
    )]);

    apply_agy_bundle(
        &mut config,
        Path::new("C:\\Users\\u\\.alera\\agent-hooks\\hook.cmd"),
    );

    assert_eq!(
        agy_bundle(&config)["Stop"].as_array().expect("array").len(),
        1
    );
}
#[cfg(windows)]
#[test]
fn windows_shared_state_links_are_live() {
    let root = tempfile::tempdir().unwrap();
    let source_dir = root.path().join("source-dir");
    let target_dir = root.path().join("target-dir");
    std::fs::create_dir_all(&source_dir).unwrap();
    std::fs::write(source_dir.join("existing.txt"), "source").unwrap();

    link_if_present(&source_dir, &target_dir);

    assert_eq!(
        std::fs::read_to_string(target_dir.join("existing.txt")).unwrap(),
        "source"
    );
    std::fs::write(target_dir.join("through-link.txt"), "shared").unwrap();
    assert_eq!(
        std::fs::read_to_string(source_dir.join("through-link.txt")).unwrap(),
        "shared"
    );

    let source_file = root.path().join("source.jsonl");
    let target_file = root.path().join("target.jsonl");
    std::fs::write(&source_file, "before\n").unwrap();

    link_if_present(&source_file, &target_file);
    std::fs::write(&target_file, "after\n").unwrap();

    assert_eq!(std::fs::read_to_string(&source_file).unwrap(), "after\n");
}
