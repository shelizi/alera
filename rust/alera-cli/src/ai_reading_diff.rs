use super::*;
use alera_core::native_ai_assist_contract::{
    NativeAiAssistOperation::ReadingDiff, NativeAiAssistSnapshot,
};

pub(super) fn allowed_env(key: &str) -> bool {
    [
        "APPDATA",
        "ALL_PROXY",
        "CODEX_HOME",
        "CODEX_SQLITE_HOME",
        "COMSPEC",
        "DBUS_SESSION_BUS_ADDRESS",
        "GNOME_KEYRING_CONTROL",
        "HOME",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "LANG",
        "LC_ALL",
        "LOCALAPPDATA",
        "NO_COLOR",
        "NO_PROXY",
        "PATH",
        "PATHEXT",
        "Path",
        "SSL_CERT_DIR",
        "SSL_CERT_FILE",
        "SystemRoot",
        "TEMP",
        "TERM",
        "TMP",
        "TMPDIR",
        "TZ",
        "USERPROFILE",
        "WINDIR",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_RUNTIME_DIR",
        "XDG_STATE_HOME",
        "all_proxy",
        "https_proxy",
        "http_proxy",
        "no_proxy",
    ]
    .contains(&key)
}

fn plan(s: &NativeAiAssistSnapshot, revision: i64) -> Result<AgentPlan> {
    if !s.enabled
        || !s.initialized
        || s.revision != revision
        || !s.operation_agent_available(ReadingDiff)
    {
        bail!("Review AI Assist settings again");
    }
    let op = s
        .operations
        .get(&ReadingDiff)
        .context("Missing reading settings")?;
    let agent = s.effective_operation_agent(ReadingDiff);
    let model = s
        .effective_operation_model(ReadingDiff)
        .filter(|m| !m.is_empty());
    let thinking = model.and_then(|m| {
        op.thinking_by_model
            .get(m)
            .or_else(|| s.selected_thinking_by_model.get(m))
    });
    let headless: Vec<String>;
    let (program, label, args, prompt_delivery) = match agent {
        "codex" => (
            "codex",
            "Codex",
            vec![
                "exec",
                "--ephemeral",
                "--skip-git-repo-check",
                "--ignore-user-config",
                "--ignore-rules",
                "--strict-config",
                "-c",
                "default_permissions=\"alera_diff_only\"",
                "-c",
                "permissions.alera_diff_only={filesystem={\":minimal\"=\"read\",\":workspace_roots\"=\"read\"},network={enabled=false}}",
                "-c",
                "approval_policy=\"never\"",
                "-c",
                "shell_environment_policy.inherit=\"none\"",
                "-c",
                "web_search=\"disabled\"",
            ],
            PromptDelivery::Stdin,
        ),
        "claude" => (
            "claude",
            "Claude",
            vec![
                "-p",
                "--output-format",
                "text",
                "--permission-mode",
                "plan",
                "--safe-mode",
                "--restricted",
                "--strict-mcp-config",
                "--mcp-config",
                r#"{"mcpServers":{}}"#,
                "--tools",
                "",
                "--no-chrome",
                "--no-session-persistence",
            ],
            PromptDelivery::Stdin,
        ),
        "copilot" => (
            "copilot",
            "GitHub Copilot",
            vec![
                "--prompt",
                PROMPT_PLACEHOLDER,
                "--silent",
                "--stream",
                "off",
                "--no-custom-instructions",
                "--available-tools=",
                "--excluded-tools=*",
                "--disable-builtin-mcps",
                "--no-ask-user",
                "--no-auto-update",
            ],
            PromptDelivery::ArgvPlaceholder,
        ),
        "pi" => (
            "pi",
            "Pi",
            vec![
                "--print",
                "--no-session",
                "--no-tools",
                "--no-extensions",
                "--no-skills",
                "--no-context-files",
                "--mode",
                "text",
            ],
            PromptDelivery::Stdin,
        ),
        // The model and effort flags are appended below, as for every agent.
        "vibe" => {
            headless = alera_core::native_ai_assist_contract::vibe_headless_arguments(None, None);
            (
                "vibe",
                "Mistral Vibe",
                headless.iter().map(String::as_str).collect(),
                PromptDelivery::Stdin,
            )
        }
        "grok" => (
            "grok",
            "Grok Build",
            vec![
                "--prompt-file",
                "prompt.txt",
                "--output-format",
                "plain",
                "--tools",
                "",
                "--no-subagents",
                "--disable-web-search",
                "--no-memory",
                "--max-turns",
                "1",
                "--verbatim",
            ],
            PromptDelivery::GrokPromptFile { auth_only: true },
        ),
        _ => bail!("Unsupported reading agent"),
    };
    let mut args: Vec<String> = args.into_iter().map(String::from).collect();
    if agent == "codex" {
        #[cfg(windows)]
        args.extend(["-c".into(), r#"windows.sandbox="elevated""#.into()]);
        for feature in [
            "apps",
            "browser_use",
            "browser_use_external",
            "browser_use_full_cdp_access",
            "computer_use",
            "hooks",
            "image_generation",
            "in_app_browser",
            "memories",
            "multi_agent",
            "plugins",
            "remote_plugin",
            "skill_search",
            "tool_suggest",
            "view_image",
        ] {
            args.extend(["--disable".into(), feature.into()]);
        }
    }
    let resolved_model = match model {
        Some(m) => {
            if m.len() > 160
                || m.starts_with('-')
                || !m
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-.:/+@".contains(&c))
            {
                bail!("Invalid model");
            }
            Some(m)
        }
        None => {
            let default = ai_assist_default_model(agent);
            (!default.is_empty() && matches!(agent, "copilot" | "grok")).then_some(default)
        }
    };
    if let Some(m) = resolved_model {
        args.extend(["--model".into(), m.into()]);
    }
    if let Some(t) = thinking {
        if !matches!(
            t.as_str(),
            "off" | "on" | "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "default"
        ) {
            bail!("Invalid reasoning effort");
        }
        match agent {
            "codex" => args.extend(["-c".into(), format!("model_reasoning_effort={t}")]),
            "claude" | "copilot" => args.extend(["--effort".into(), t.clone()]),
            "grok" if t != "default" => args.extend(["--effort".into(), t.clone()]),
            "pi" | "vibe" => args.extend(["--thinking".into(), t.clone()]),
            _ => {}
        }
    }
    Ok(AgentPlan {
        program: program.into(),
        args,
        agent_label: label,
        timeout_seconds: s.timeout_seconds.clamp(10, 600),
        prompt_delivery,
        extra_env: Vec::new(),
    })
}
pub(super) async fn run(runtime: &std::path::Path, revision: i64, confirm: bool) -> Result<Value> {
    if !confirm {
        bail!("Reading diff requires confirmation");
    }
    let mut input = tokio::io::stdin();
    let prompt = tokio::time::timeout(
        Duration::from_secs(10),
        text_actions::read_selection(&mut input),
    )
    .await??;
    let s = serde_json::from_value(native_settings::get(runtime).await?)?;
    let answer = call_read_only_agent_raw(plan(&s, revision)?, prompt, input).await?;
    Ok(json!({"plan":answer}))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn settings(agent: &str) -> NativeAiAssistSnapshot {
        let mut s =
            NativeAiAssistSnapshot::from_settings(9, true, &RuntimeAiAssistSettings::default());
        s.enabled = true;
        s.operations.entry(ReadingDiff).or_default().agent = Some(agent.into());
        s
    }
    #[test]
    fn requires_current_consent() {
        let mut s = settings("codex");
        assert!(plan(&s, 8).is_err());
        s.enabled = false;
        assert!(plan(&s, 9).is_err());
        assert!(plan(&settings("copilot"), 9).is_ok());
        assert!(plan(&settings("grok"), 9).is_ok());
    }
    #[test]
    fn bounds_launch_arguments() {
        let mut s = settings("pi");
        s.operations.get_mut(&ReadingDiff).unwrap().model = Some("--tools".into());
        assert!(plan(&s, 9).is_err());
        for (agent, flag) in [
            ("pi", "--no-tools"),
            ("claude", "--strict-mcp-config"),
            ("codex", "--strict-config"),
            ("copilot", "--disable-builtin-mcps"),
            ("grok", "--prompt-file"),
            ("vibe", "--disabled-tools"),
        ] {
            let p = plan(&settings(agent), 9).unwrap();
            assert_eq!(p.program, agent);
            assert!(p.args.iter().any(|v| v == flag));
        }
        assert!(!allowed_env("OPENAI_API_KEY"));
        assert!(!allowed_env("ALERA_AGENT_HOOK_TOKEN"));
    }
}
