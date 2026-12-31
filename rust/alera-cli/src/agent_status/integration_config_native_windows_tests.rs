use super::*;

/// Only the folders of the system. `cmd.exe` finds nothing in a PATH over 8191
/// characters, which the one Cargo gives a test of the whole workspace can pass.
fn hook_test_path() -> std::ffi::OsString {
    let system = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    let system_paths = [
        system
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0"),
        system.join("System32"),
    ];
    std::env::join_paths(system_paths).unwrap()
}

#[test]
fn agy_hooks_execute_through_go_style_cmd_arguments() {
    use std::os::windows::process::CommandExt;

    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("user space (dev)'s & 中文");
    std::fs::create_dir(&directory).unwrap();
    let script = directory.join("alera-runtime-agent-hook.cmd");
    std::fs::write(
        &script,
        "@echo off\r\necho %ALERA_AGENT_TYPE%:%ALERA_AGENT_HOOK_EVENT%\r\n",
    )
    .unwrap();
    let path = hook_test_path();
    for event in ["PreInvocation", "PostInvocation", "PostToolUse", "Stop"] {
        let command = managed_command(&script, "agy", event);
        assert!(is_alera_managed_definition(&json!({"command": command})));
        // Go's exec.Command quotes the /c argument using Windows argv rules,
        // unlike Rust's cmd-specific escaping and the batch-file probe below.
        let result = alera_core::child_process::windowless_command("cmd.exe")
            .raw_arg(format!("/c \"{}\"", command.replace('"', "\\\"")))
            .env("PATH", &path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{event}: PATH={path:?}; {:?}",
            result
        );
        assert!(result.stderr.is_empty(), "{event}: {:?}", result);
        assert_eq!(
            String::from_utf8(result.stdout).unwrap().trim(),
            format!("agy:{event}")
        );
        let mut config = Map::new();
        apply_agy_bundle(&mut config, &script);
        apply_agy_bundle(&mut config, &script);
        assert_eq!(agy_bundle(&config)[event].as_array().unwrap().len(), 1);
    }
}

#[test]
fn native_hooks_execute_batch_paths_with_spaces_and_parentheses() {
    let root = tempfile::tempdir().expect("hook test directory");
    let script_dir = root.path().join("user space (dev)'s");
    std::fs::create_dir(&script_dir).expect("spaced script directory");
    let script = script_dir.join("alera-runtime-agent-hook.cmd");
    std::fs::write(
        &script,
        "@echo off\r\necho %ALERA_AGENT_TYPE%:%ALERA_AGENT_HOOK_EVENT%\r\nexit /b 0\r\n",
    )
    .expect("test hook script");
    let probe = root.path().join("probe.cmd");
    let path = hook_test_path();
    for agent in ["codex", "grok", "agy"] {
        for event in ["UserPromptSubmit", "PreToolUse", "Stop"] {
            let command = managed_command(&script, agent, event);
            std::fs::write(&probe, format!("@echo off\r\n{command}\r\n"))
                .expect("hook command probe");
            let result = alera_core::child_process::windowless_command("cmd.exe")
                .args(["/d", "/c"])
                .arg(&probe)
                .env("PATH", &path)
                .output()
                .expect("execute hook probe");
            assert!(
                result.status.success(),
                "{agent}/{event}: PATH={path:?}; {}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&result.stdout).trim(),
                format!("{agent}:{event}")
            );
        }
    }
}

#[test]
fn devin_hooks_execute_in_cmd_and_git_bash_with_spaced_paths() {
    let root = tempfile::tempdir().expect("hook test directory");
    let script_dir = root.path().join("user space (dev)'s & hooks");
    std::fs::create_dir(&script_dir).expect("spaced script directory");
    let script = script_dir.join("alera-runtime-agent-hook.cmd");
    std::fs::write(&script, "@echo off\r\necho %~1:%~2\r\nexit /b 0\r\n")
        .expect("test hook script");
    let probe = root.path().join("probe.cmd");
    let git_bash = std::env::var_os("ProgramFiles")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Program Files"))
        .join("Git/bin/bash.exe");
    let path = hook_test_path();

    for event in ["PreToolUse", "PostToolUse", "Stop"] {
        let command = managed_command(&script, "devin", event);
        assert!(is_alera_managed_definition(&json!({"command": command})));

        // Exercise the shell parser, not just command string construction.
        // The path includes spaces, apostrophes, parentheses and ampersands.
        std::fs::write(&probe, format!("@echo off\r\n{command}\r\n")).expect("hook command probe");
        let cmd_result = alera_core::child_process::windowless_command("cmd.exe")
            .args(["/d", "/c"])
            .arg(&probe)
            .env("PATH", &path)
            .output()
            .expect("execute cmd hook probe");
        assert!(
            cmd_result.status.success(),
            "cmd {event}: PATH={path:?}; {}",
            String::from_utf8_lossy(&cmd_result.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&cmd_result.stdout).trim(),
            format!("devin:{event}")
        );

        // Git Bash is optional on Windows CI, but present on Devin machines.
        if git_bash.is_file() {
            let bash_result = alera_core::child_process::windowless_command(&git_bash)
                .args(["-lc", &command])
                .env("PATH", &path)
                .output()
                .expect("execute Git Bash hook probe");
            assert!(
                bash_result.status.success(),
                "Git Bash {event}: PATH={path:?}; {}",
                String::from_utf8_lossy(&bash_result.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&bash_result.stdout).trim(),
                format!("devin:{event}")
            );
        }
    }
}
