use super::*;
use std::path::Path;

const ID: &str = "550e8400-e29b-41d4-a716-446655440077";

fn context(model: &str, effort: &str) -> String {
    json!({"type": "turn_context", "payload": {
        "model": model, "effort": effort,
        "approval_policy": "never", "sandbox_policy": {"type": "danger-full-access"}
    }})
    .to_string()
}

fn rollout(root: &Path, records: &str) -> String {
    let sessions = root.join("sessions/2026/11/29");
    std::fs::create_dir_all(&sessions).unwrap();
    let path = sessions.join(format!("rollout-2026-11-29T00-00-00-{ID}.jsonl"));
    std::fs::write(
        &path,
        format!(
            "{}\n{records}",
            json!({
                "type": "session_meta", "payload": {"id": ID, "cwd": root}
            })
        ),
    )
    .unwrap();
    path.to_str().unwrap().to_owned()
}

fn launch(args: &[&str]) -> ManagedAgentLaunch {
    ManagedAgentLaunch {
        executable: "codex".into(),
        arguments: args.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn latest_complete_turn_context_wins_and_incomplete_tail_is_ignored() {
    let text = format!(
        "{}\n{}\n{}\n{{\"type\":\"turn_context\"",
        context("gpt-old", "low"),
        context("gpt-new", "high"),
        json!({"type": "tool_output", "text": "turn_context"})
    );
    let result = CodexResumeSettings::from_tail(text.as_bytes(), false);
    assert_eq!(result.model.as_deref(), Some("gpt-new"));
    assert_eq!(result.effort.as_deref(), Some("high"));
}

#[test]
fn verified_source_cannot_supply_settings_for_another_session_or_workspace() {
    let root = tempfile::tempdir().unwrap();
    let path = rollout(root.path(), &format!("{}\n", context("gpt-new", "xhigh")));
    let cwd = root.path().to_str().unwrap();
    let result = CodexResumeSettings::read(ID, &path, cwd);
    assert_eq!(result.model.as_deref(), Some("gpt-new"));
    assert_eq!(result.effort.as_deref(), Some("xhigh"));
    assert_eq!(
        CodexResumeSettings::read(ID, &path, "other-workspace"),
        CodexResumeSettings::default()
    );
    assert_eq!(
        CodexResumeSettings::read("550e8400-e29b-41d4-a716-446655440078", &path, cwd),
        CodexResumeSettings::default()
    );
}

#[test]
fn bounded_tail_skips_partial_first_record_and_does_not_scan_old_history() {
    let root = tempfile::tempdir().unwrap();
    let text = format!(
        "{}\n{}\n{}\n",
        context("old", "low"),
        "x".repeat(MAX_TAIL_BYTES as usize),
        context("current", "medium")
    );
    let path = rollout(root.path(), &text);
    assert_eq!(
        CodexResumeSettings::read(ID, &path, root.path().to_str().unwrap())
            .model
            .as_deref(),
        Some("current")
    );
    let path = rollout(
        root.path(),
        &format!(
            "{}\n{}\n",
            context("old", "low"),
            "x".repeat(MAX_TAIL_BYTES as usize)
        ),
    );
    assert_eq!(
        CodexResumeSettings::read(ID, &path, root.path().to_str().unwrap()),
        CodexResumeSettings::default()
    );
}

#[test]
fn rejected_or_missing_metadata_keeps_profile_values() {
    for model in [
        "--config",
        "gpt\nwhoami",
        "model%PATH%",
        "model!PATH!",
        "a;echo",
        "",
    ] {
        let value = CodexResumeSettings::from_tail(
            format!("{}\n", context(model, "unknown-effort")).as_bytes(),
            false,
        );
        let mut command = launch(&[
            "resume",
            ID,
            "--model",
            "profile-model",
            "--config",
            "model_reasoning_effort=low",
        ]);
        let original = command.clone();
        apply_resume_settings(&mut command, "codex", &value);
        assert_eq!(command, original, "{model}");
    }
}

#[test]
fn codex_updates_only_model_and_effort_preserving_permissions_and_mcp() {
    let settings = CodexResumeSettings::from_tail(
        format!("{}\n", context("gpt-current", "high")).as_bytes(),
        false,
    );
    let mut command = launch(&[
        "--no-daemon",
        "resume",
        ID,
        "-m",
        "old",
        "--model=older",
        "--config",
        "model_reasoning_effort=low",
        "-c=model_reasoning_effort=medium",
        "--sandbox",
        "read-only",
        "--ask-for-approval",
        "on-request",
        "--config",
        "mcp_servers.alera.command=alera",
        "--",
        "--model",
        "literal",
    ]);
    apply_resume_settings(&mut command, "codex", &settings);
    assert_eq!(
        command.arguments,
        [
            "--no-daemon",
            "resume",
            ID,
            "--sandbox",
            "read-only",
            "--ask-for-approval",
            "on-request",
            "--config",
            "mcp_servers.alera.command=alera",
            "--model",
            "gpt-current",
            "--config",
            "model_reasoning_effort=high",
            "--",
            "--model",
            "literal"
        ]
    );
}

#[test]
fn claude_resume_leaves_native_model_and_preserves_permission_and_effort() {
    let mut command = ManagedAgentLaunch {
        executable: "claude".into(),
        arguments: [
            "--model",
            "sonnet",
            "--model=opus",
            "--effort",
            "high",
            "--permission-mode",
            "manual",
            "--resume",
            ID,
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
    };
    apply_resume_settings(&mut command, "claude", &CodexResumeSettings::default());
    assert_eq!(
        command.arguments,
        [
            "--effort",
            "high",
            "--permission-mode",
            "manual",
            "--resume",
            ID
        ]
    );
}

#[test]
fn bare_resume_uses_same_settings_and_rejects_wrappers() {
    let settings = CodexResumeSettings::from_tail(
        format!("{}\n", context("gpt-current", "high")).as_bytes(),
        false,
    );
    let line = super::super::terminal_startup_commands::resume_bare_agent_command_with_settings(
        "codex",
        "codex",
        ID,
        "pwsh.exe",
        Some(&settings),
    )
    .unwrap();
    assert!(line.contains("'--model' 'gpt-current'"));
    assert!(line.contains("'--config' 'model_reasoning_effort=high'"));
    assert!(
        super::super::terminal_startup_commands::resume_bare_agent_command_with_settings(
            "codex && whoami",
            "codex",
            ID,
            "pwsh.exe",
            Some(&settings)
        )
        .is_none()
    );
}
