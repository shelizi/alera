//! Narrow AI Commit executor for Native GPUI, using the same authoritative
//! Runtime Host AI Assist settings that Flutter Classic edits.
//! No Host startup, custom shell commands, arbitrary agent launches, or
//! repository writes. A live controller stdin pipe is required for cancellation.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

#[cfg(windows)]
use alera_core::child_process::windowless_async_command;
use alera_core::git::{prepare_staged_commit_prompt, verify_staged_commit_prompt};
use alera_core::native_ai_assist_contract::{
    ai_assist_agent_label, ai_assist_default_model, is_supported_built_in_ai_assist_agent,
};
use alera_core::process_shell::{unsafe_shell_argument, windowless_async_shell_command};
use alera_core::runtime::{validate_ai_assist_settings, RuntimeAiAssistSettings};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

use crate::cli::{AiAssistAction, AiAssistCommand, AiCommitMessageArgs};
use crate::runtime_host_client::RuntimeHostRpcClient;
#[path = "ai_text_action_commands.rs"]
mod text_actions;
#[path = "ai_native_settings.rs"]
mod native_settings;
#[path = "ai_reading_diff.rs"]
mod reading;

const MAX_OUTPUT_BYTES: u64 = 64 * 1024;
const MAX_ERROR_BYTES: u64 = 4096;
const MAX_ARGV_PROMPT_BYTES: usize = 24_000;
const PROMPT_PLACEHOLDER: &str = "__ALERA_PROMPT__";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PromptDelivery {
    Stdin,
    ArgvPlaceholder,
    GrokPromptFile { auth_only: bool },
}

#[derive(Debug, PartialEq, Eq)]
struct AgentPlan {
    program: String,
    args: Vec<String>,
    agent_label: &'static str,
    timeout_seconds: u64,
    prompt_delivery: PromptDelivery,
    extra_env: Vec<(String, String)>,
}

fn env_value<'a>(environment: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    environment.get(key).map(String::as_str).or_else(|| {
        if cfg!(windows) {
            environment
                .iter()
                .find_map(|(name, value)| name.eq_ignore_ascii_case(key).then_some(value.as_str()))
        } else {
            None
        }
    })
}

fn home_dir_for(environment: &BTreeMap<String, String>, env_var: &str, dot_dir: &str) -> Option<PathBuf> {
    if let Some(value) = env_value(environment, env_var).map(str::trim).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(value));
    }
    let home = env_value(environment, "HOME")
        .or_else(|| env_value(environment, "USERPROFILE"))
        .map(PathBuf::from)
        .or_else(crate::user_home::home_dir)?;
    Some(home.join(dot_dir))
}

fn codex_auth_credentials_store(environment: &BTreeMap<String, String>) -> Option<String> {
    let config_path = home_dir_for(environment, "CODEX_HOME", ".codex")?.join("config.toml");
    let raw = std::fs::read_to_string(config_path).ok()?;
    let parsed: toml::Value = toml::from_str(&raw).ok()?;
    parsed
        .get("cli_auth_credentials_store")
        .and_then(toml::Value::as_str)
        .filter(|value| matches!(*value, "auto" | "file" | "keyring"))
        .map(str::to_owned)
}

fn prepare_grok_prompt_env(
    dir: &Path,
    environment: &BTreeMap<String, String>,
    prompt: &str,
    auth_only: bool,
) -> Result<PathBuf> {
    let prompt_path = dir.join("prompt.txt");
    std::fs::write(&prompt_path, prompt).context("Could not prepare Grok prompt file")?;
    let grok_home = dir.join("grok-home");
    std::fs::create_dir_all(&grok_home).context("Could not prepare Grok home directory")?;
    let source = crate::grok_home::resolve_grok_home_for_environment(None, environment)
        .ok_or_else(|| anyhow!("Could not resolve the user home directory"))?;
    {
        let files: &[&str] = if auth_only {
            &["auth.json"]
        } else {
            &["auth.json", "config.toml", "managed_config.toml", "requirements.toml"]
        };
        for name in files {
            let source_file = source.join(name);
            if source_file.is_file() {
                let _ = std::fs::copy(source_file, grok_home.join(name));
            }
        }
    }
    Ok(grok_home)
}

fn bound_argv_prompt(prompt: &str, max_bytes: usize) -> String {
    if prompt.len() <= max_bytes {
        return prompt.to_owned();
    }
    let suffix = "\n...(truncated to fit CLI argument limit)";
    let budget = max_bytes.saturating_sub(suffix.len());
    let mut end = budget.min(prompt.len());
    while end > 0 && !prompt.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{suffix}", &prompt[..end])
}

fn open_code_commit_arguments(model: &str, thinking: Option<&str>, is_v2: bool) -> Vec<String> {
    let model = match (is_v2, thinking) {
        (true, Some(level)) => format!(
            "{}#{level}",
            model.split_once('#').map_or(model, |(base, _)| base)
        ),
        _ => model.to_owned(),
    };
    let mut args = vec![
        "run".into(),
        "--model".into(),
        model,
        "--agent".into(),
        "build".into(),
        "--format".into(),
        "default".into(),
    ];
    if !is_v2 {
        if let Some(level) = thinking {
            args.extend(["--variant".into(), level.into()]);
        }
    }
    args
}

fn classify_agent_failure(stderr: &[u8], stdout: &[u8], label: &str) -> String {
    let raw_err = String::from_utf8_lossy(stderr);
    let raw_out = String::from_utf8_lossy(stdout);
    let combined = format!("{raw_err}\n{raw_out}").to_lowercase();
    if combined.contains("timed out") || combined.contains("timeout") {
        return format!("{label} timed out; check the model or increase the AI Assist timeout");
    }
    if combined.contains("not recognized")
        || combined.contains("command not found")
        || combined.contains("no such file or directory")
        || combined.contains("cannot find the path")
        || combined.contains("無法辨識")
        || combined.contains("找不到")
    {
        return format!("{label} CLI could not start; verify it is installed and on PATH");
    }
    if [
        "unauthorized",
        "authentication",
        "api key",
        "401",
        "403",
        "not logged",
        "login",
        "auth expired",
        "credentials",
    ]
    .iter()
    .any(|word| combined.contains(word))
    {
        return format!("{label} authentication failed; verify your login and account permissions");
    }
    if ["429", "rate limit", "quota", "insufficient_quota"]
        .iter()
        .any(|word| combined.contains(word))
    {
        return format!("{label} quota or rate limit reached");
    }
    if combined.contains("unknown option")
        || combined.contains("unknown flag")
        || combined.contains("unrecognized")
        || combined.contains("unexpected argument")
    {
        return format!("{label} rejected CLI flags; update the {label} CLI or check its version");
    }
    if combined.contains("model") {
        return format!("{label} model request failed; verify the selected model is supported");
    }
    format!("{label} failed; verify its login, model, and CLI installation")
}

fn configured_agent_plan(settings: &RuntimeAiAssistSettings) -> Result<AgentPlan> {
    if !settings.enabled {
        bail!("AI Assist is disabled in Classic settings");
    }
    validate_ai_assist_settings(settings)?;
    let operation = settings.prompt_settings_by_operation.get("commitMessage");
    let agent = operation
        .and_then(|settings| settings.agent.as_deref())
        .unwrap_or(settings.agent.as_str());
    let model = operation
        .and_then(|settings| settings.model.as_deref())
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            settings
                .selected_model_by_agent
                .get(agent)
                .map(String::as_str)
                .filter(|value| !value.trim().is_empty())
        });
    // Do not attempt to interpret or run custom commands from the profile.
    if !is_supported_built_in_ai_assist_agent(agent) {
        bail!("Native AI Assist supports built-in agents only; custom commands are managed in Classic");
    }
    if model.is_some_and(|model| {
        model.trim().is_empty()
            || model.len() > 160
            || model.starts_with('-')
            || model.chars().any(|c| c.is_control())
    }) {
        bail!("AI Assist model selection is invalid");
    }
    let effective_model_for_thinking = model.or_else(|| {
        let default = ai_assist_default_model(agent);
        (!default.is_empty()).then_some(default)
    });
    let thinking = settings
        .selected_thinking_by_operation
        .get("commitMessage")
        .and_then(|values| {
            effective_model_for_thinking.and_then(|model| values.get(model))
        })
        .or_else(|| {
            effective_model_for_thinking
                .and_then(|model| settings.selected_thinking_by_model.get(model))
        })
        .map(String::as_str)
        .filter(|value| !value.trim().is_empty());
    if thinking.is_some_and(|value| {
        !matches!(
            value,
            "off"
                | "on"
                | "none"
                | "minimal"
                | "low"
                | "medium"
                | "high"
                | "xhigh"
                | "max"
                | "default"
        )
    }) {
        bail!("AI Assist thinking level is unsupported for Native");
    }
    let default_model = ai_assist_default_model(agent);
    let resolved_model = model.unwrap_or(default_model);
    let timeout_seconds = settings.timeout_seconds;
    let mut extra_env = Vec::new();
    let (program, args, prompt_delivery) = match agent {
        "codex" => {
            let mut args = vec![
                "exec".into(),
                "--ephemeral".into(),
                "--skip-git-repo-check".into(),
                "--ignore-user-config".into(),
                "--ignore-rules".into(),
                "-s".into(),
                "read-only".into(),
            ];
            // When Classic has no explicit model selection, use the installed
            // Codex CLI's supported account default. A hard-coded model can be
            // unavailable for ChatGPT-based Codex logins.
            if let Some(model) = model {
                args.extend(["--model".into(), model.into()]);
            }
            if let Some(thinking) = thinking {
                args.extend(["-c".into(), format!("model_reasoning_effort={thinking}")]);
            }
            ("codex", args, PromptDelivery::Stdin)
        }
        "claude" => {
            let mut args = vec![
                "-p".into(),
                "--output-format".into(),
                "text".into(),
                "--permission-mode".into(),
                "plan".into(),
                "--safe-mode".into(),
                "--restricted".into(),
                "--strict-mcp-config".into(),
                "--mcp-config".into(),
                "{\"mcpServers\":{}}".into(),
                "--tools".into(),
                "".into(),
                "--no-chrome".into(),
            ];
            if let Some(model) = model {
                args.extend(["--model".into(), model.into()]);
            }
            if let Some(thinking) = thinking {
                args.extend(["--effort".into(), thinking.into()]);
            }
            ("claude", args, PromptDelivery::Stdin)
        }
        "copilot" => {
            let mut args = vec![
                "--prompt".into(),
                PROMPT_PLACEHOLDER.into(),
                "--silent".into(),
                "--stream".into(),
                "off".into(),
                "--no-custom-instructions".into(),
                "--available-tools=".into(),
                "--excluded-tools=*".into(),
                "--disable-builtin-mcps".into(),
                "--no-ask-user".into(),
                "--no-auto-update".into(),
                "--model".into(),
                resolved_model.into(),
            ];
            if let Some(thinking) = thinking {
                args.extend(["--effort".into(), thinking.into()]);
            }
            ("copilot", args, PromptDelivery::ArgvPlaceholder)
        }
        "cursor" => {
            let args = vec![
                "--print".into(),
                "--mode".into(),
                "ask".into(),
                "--trust".into(),
                "--output-format".into(),
                "text".into(),
                "--model".into(),
                resolved_model.into(),
                PROMPT_PLACEHOLDER.into(),
            ];
            ("cursor-agent", args, PromptDelivery::ArgvPlaceholder)
        }
        "agy" => {
            let mut args = vec![
                "--sandbox".into(),
                "--print-timeout".into(),
                format!("{timeout_seconds}s"),
            ];
            if let Some(model) = model {
                args.extend(["--model".into(), model.into()]);
            }
            ("agy", args, PromptDelivery::Stdin)
        }
        "opencode" => (
            "opencode",
            open_code_commit_arguments(resolved_model, thinking, false),
            PromptDelivery::Stdin,
        ),
        "opencode2" => (
            "opencode2",
            open_code_commit_arguments(resolved_model, thinking, true),
            PromptDelivery::Stdin,
        ),
        "pi" => {
            let mut args = vec![
                "--print".into(),
                "--no-session".into(),
                "--no-tools".into(),
                "--no-extensions".into(),
                "--no-skills".into(),
                "--no-context-files".into(),
                "--mode".into(),
                "text".into(),
            ];
            if let Some(model) = model {
                args.extend(["--model".into(), model.into()]);
            }
            if let Some(thinking) = thinking {
                args.extend(["--thinking".into(), thinking.into()]);
            }
            ("pi", args, PromptDelivery::Stdin)
        }
        "amp" => {
            let mut args = vec![
                "--execute".into(),
                "--no-notifications".into(),
                "--no-ide".into(),
                "--no-jetbrains".into(),
                "--mode".into(),
                resolved_model.into(),
            ];
            if let Some(thinking) = thinking {
                args.extend(["--effort".into(), thinking.into()]);
            }
            ("amp", args, PromptDelivery::Stdin)
        }
        "grok" => {
            let mut args = vec![
                "--prompt-file".into(),
                "prompt.txt".into(),
                "--output-format".into(),
                "plain".into(),
                "--model".into(),
                resolved_model.into(),
                "--tools".into(),
                "".into(),
                "--no-subagents".into(),
                "--disable-web-search".into(),
                "--no-memory".into(),
                "--max-turns".into(),
                "1".into(),
                "--verbatim".into(),
            ];
            if let Some(thinking) = thinking.filter(|value| *value != "default") {
                args.extend(["--effort".into(), thinking.into()]);
            }
            ("grok", args, PromptDelivery::GrokPromptFile { auth_only: false })
        }
        "vibe" => (
            "vibe",
            alera_core::native_ai_assist_contract::vibe_headless_arguments(model, thinking),
            PromptDelivery::Stdin,
        ),
        "devin" => {
            let mut args = vec![
                "--print".into(),
                "--permission-mode".into(),
                "auto".into(),
                "--respect-workspace-trust".into(),
                "false".into(),
            ];
            if let Some(model) = model {
                args.extend(["--model".into(), model.into()]);
            }
            args.push(PROMPT_PLACEHOLDER.into());
            ("devin", args, PromptDelivery::ArgvPlaceholder)
        }
        "fx" => {
            extra_env.push(("FX_PERMISSION_MODE".into(), "ask".into()));
            extra_env.push(("FX_AUTO_UPGRADE".into(), "0".into()));
            extra_env.push(("FX_HERDR".into(), "0".into()));
            if let Some(model) = model {
                extra_env.push(("FX_MODEL".into(), model.into()));
            }
            ("fx", vec!["ask".into(), "--no-save".into()], PromptDelivery::Stdin)
        }
        _ => unreachable!("allowlist enforced"),
    };
    Ok(AgentPlan {
        program: program.into(),
        args,
        agent_label: ai_assist_agent_label(agent),
        timeout_seconds,
        prompt_delivery,
        extra_env,
    })
}

fn clean_message(raw: &str) -> Result<String> {
    let raw = raw.replace("\r\n", "\n");
    let mut text = raw.trim();
    if text.starts_with("```") {
        if let Some((_, rest)) = text.split_once('\n') {
            if let Some(inner) = rest.strip_suffix("```") {
                text = inner.trim();
            }
        }
    }
    let mut lines = text.lines();
    let subject = lines
        .next()
        .unwrap_or("")
        .trim()
        .trim_end_matches('.')
        .trim();
    if subject.is_empty() {
        bail!("AI Agent returned an empty commit message");
    }
    let subject: String = subject.chars().take(72).collect();
    let body: String = lines
        .filter(|line| {
            !line
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("co-authored-by:")
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .chars()
        .take(3800)
        .collect();
    Ok(if body.is_empty() {
        subject
    } else {
        format!("{subject}\n\n{body}")
    })
}

// Windows Agent binaries are commonly .cmd launchers. Killing only cmd.exe
// can orphan the real Node/Agent process. Mirror Alera's process-session
// descendant termination before reaping the CLI-controlled child.
pub(crate) async fn terminate_agent_process_tree(child: &mut tokio::process::Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        let mut command = windowless_async_command("taskkill.exe");
        command
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = tokio::time::timeout(Duration::from_secs(4), command.status()).await;
    }
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // Safe: a new process group is created for this invocation only.
        unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
    }
    let _ = child.kill().await;
}

// Injecting the control pipe lets cancellation and timeout tests exercise a
// real child process without a live Host, account login or workspace mutation.
async fn call_read_only_agent_with_controller<R: AsyncRead + Unpin>(
    plan: AgentPlan,
    prompt: String,
    controller: R,
) -> Result<String> {
    clean_message(&call_read_only_agent_raw(plan, prompt, controller).await?)
}

async fn call_read_only_agent_raw<R: AsyncRead + Unpin>(
    mut plan: AgentPlan,
    prompt: String,
    mut controller: R,
) -> Result<String> {
    // The prompt already contains the entire bounded staged diff. Running in a
    // fresh empty directory avoids automatically reading untracked files,
    // repository instructions and hooks from the actual checkout.
    let isolated_dir = tempfile::Builder::new()
        .prefix("alera-ai-commit-")
        .tempdir()
        .context("Could not create an isolated AI Commit directory")?;
    let mut environment =
        crate::login_shell_environment::login_shell_variables_with_process_overrides().await;
    if let Some(shell_environment) =
        crate::login_shell_environment::login_shell_command_environment().await
    {
        environment.extend(shell_environment);
    }
    // Preserve Codex's configured auth credentials store when ignoring user config.
    if plan.program == "codex"
        && plan.args.iter().any(|arg| arg == "--ignore-user-config")
        && !plan
            .args
            .iter()
            .any(|arg| arg.starts_with("cli_auth_credentials_store="))
    {
        if let Some(store) = codex_auth_credentials_store(&environment) {
            plan.args.extend([
                "-c".into(),
                format!("cli_auth_credentials_store=\"{store}\""),
            ]);
        }
    }
    let mut stdin_prompt = match plan.prompt_delivery {
        PromptDelivery::Stdin if plan.program == "vibe" => {
            Some(alera_core::native_ai_assist_contract::guard_vibe_prompt(&prompt))
        }
        PromptDelivery::Stdin => Some(prompt),
        PromptDelivery::ArgvPlaceholder => {
            let bounded = bound_argv_prompt(&prompt, MAX_ARGV_PROMPT_BYTES);
            for arg in &mut plan.args {
                if arg == PROMPT_PLACEHOLDER {
                    *arg = bounded.clone();
                }
            }
            None
        }
        PromptDelivery::GrokPromptFile { auth_only } => {
            let grok_home =
                prepare_grok_prompt_env(isolated_dir.path(), &environment, &prompt, auth_only)?;
            plan.extra_env.push((
                "GROK_HOME".into(),
                grok_home.to_string_lossy().into_owned(),
            ));
            None
        }
    };
    // Match Classic's resolution of Windows .cmd/.bat Agent launchers.
    let cwd = isolated_dir.path().to_string_lossy();
    let path_env = env_value(&environment, "PATH").map(str::to_owned);
    // The prompt holds text of other people, which a batch file may not pass on.
    let unsafe_argument =
        |args: &[String]| unsafe_shell_argument(&plan.program, args, path_env.as_deref());
    if unsafe_argument(&plan.args).is_some() && plan.program == "copilot" {
        if let Some(at) = plan.args.iter().position(|arg| arg == "--prompt") {
            if at + 1 < plan.args.len() {
                stdin_prompt = plan.args.drain(at..at + 2).nth(1);
            }
        }
    }
    if let Some(reason) = unsafe_shell_argument(&plan.program, &plan.args, path_env.as_deref()) {
        bail!(
            "{} cannot receive this prompt safely. {reason}",
            plan.program
        );
    }
    let mut command = windowless_async_shell_command(
        &plan.program,
        &plan.args,
        Some(&cwd),
        path_env.as_deref(),
    );
    command.current_dir(isolated_dir.path());
    if plan.program == "codex" && plan.args.iter().any(|a| a == "--strict-config") {
        command.env_clear();
        environment.retain(|key, _| reading::allowed_env(key));
    }
    for (key, value) in &plan.extra_env {
        environment.insert(key.clone(), value.clone());
    }
    alera_core::executable_search::protect_command(command.as_std_mut());
    command
        .envs(environment)
        .stdin(if stdin_prompt.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    // Never inherit Alera Host/PTY identity or hook credentials in the Agent.
    for key in [
        "ALERA_TERMINAL_SESSION_ID",
        "ALERA_WORKSPACE_ID",
        "ALERA_TAB_ID",
        "ALERA_AGENT_HOOK_ENDPOINT",
        "ALERA_AGENT_HOOK_PORT",
        "ALERA_AGENT_HOOK_TOKEN",
        "ALERA_RUNTIME_DIR",
    ] {
        command.env_remove(key);
    }
    let mut child = command
        .spawn()
        .context("Configured AI Agent could not be started")?;
    let started = tokio::time::Instant::now();
    let deadline = started + Duration::from_secs(plan.timeout_seconds);
    // Spawn stdout/stderr readers BEFORE writing stdin so a child that emits
    // diagnostics or exits early never deadlocks on Windows' small pipe buffers.
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow!("AI Agent stdout unavailable"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| anyhow!("AI Agent stderr unavailable"))?;
    let mut output_reader = tokio::spawn(async move {
        let mut bytes = Vec::new();
        stdout
            .take(MAX_OUTPUT_BYTES + 1)
            .read_to_end(&mut bytes)
            .await?;
        Ok::<Vec<u8>, std::io::Error>(bytes)
    });
    let mut error_reader = tokio::spawn(async move {
        let mut bytes = Vec::new();
        stderr
            .take(MAX_ERROR_BYTES + 1)
            .read_to_end(&mut bytes)
            .await?;
        Ok::<Vec<u8>, std::io::Error>(bytes)
    });
    let stdin_writer = if let Some(payload) = stdin_prompt {
        let mut input = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("AI Agent stdin unavailable"))?;
        Some(tokio::spawn(async move {
            let _ = input.write_all(payload.as_bytes()).await;
            let _ = input.shutdown().await;
        }))
    } else {
        None
    };
    // Native holds the CLI stdin write end for the entire operation. Closing
    // it must interrupt even a child blocked while accepting the prompt.
    let mut one = [0u8; 1];
    let disconnected = async {
        let _ = controller.read(&mut one).await;
    };
    tokio::pin!(disconnected);
    enum Completion {
        Cancelled,
        TimedOut,
        Exited(std::io::Result<std::process::ExitStatus>),
    }
    let completion = tokio::select! {
        _ = &mut disconnected => Completion::Cancelled,
        _ = tokio::time::sleep_until(deadline) => Completion::TimedOut,
        status = child.wait() => Completion::Exited(status),
    };
    if let Some(writer) = stdin_writer {
        writer.abort();
    }
    let result = match completion {
        Completion::Cancelled => {
            terminate_agent_process_tree(&mut child).await;
            output_reader.abort();
            error_reader.abort();
            bail!("AI Commit generation cancelled (controller disconnected)");
        }
        Completion::TimedOut => {
            terminate_agent_process_tree(&mut child).await;
            output_reader.abort();
            error_reader.abort();
            bail!("AI Commit generation timed out");
        }
        Completion::Exited(result) => result.context("AI Agent wait failed")?,
    };
    // A detached Agent descendant might inherit stdout even after a launcher
    // exits. Do not let draining that inherited pipe bypass cancel/timeout.
    let bytes = tokio::select! {
        output = &mut output_reader => output.context("AI stdout reader failed")??,
        _ = &mut disconnected => {
            output_reader.abort();
            error_reader.abort();
            bail!("AI Commit generation cancelled (controller disconnected)");
        }
        _ = tokio::time::sleep_until(deadline) => {
            output_reader.abort();
            error_reader.abort();
            bail!("AI Commit generation timed out while collecting output");
        }
    };
    let error_bytes = tokio::time::timeout(Duration::from_millis(500), &mut error_reader)
        .await
        .ok()
        .and_then(|joined| joined.ok())
        .and_then(|res| res.ok())
        .unwrap_or_default();
    error_reader.abort();
    if bytes.len() as u64 > MAX_OUTPUT_BYTES {
        bail!("AI Agent output exceeded the 64 KiB limit");
    }
    if !result.success() {
        bail!("{}", classify_agent_failure(&error_bytes, &bytes, plan.agent_label));
    }
    let text = String::from_utf8(bytes).context("AI Agent returned invalid text encoding")?;
    Ok(if plan.program == "vibe" {
        alera_core::native_ai_assist_contract::restore_vibe_output(&text)
    } else {
        text
    })
}

async fn run_command(command: AiAssistCommand) -> Result<Value> {
    if !command.no_start || !command.output.json {
        bail!("AI Commit requires --no-start and --json");
    }
    let runtime = crate::runtime_dir(&command.runtime);
    let args = match command.action {
        AiAssistAction::ReadingDiff { expected_revision, confirm } => return reading::run(&runtime, expected_revision, confirm).await,
        AiAssistAction::CommitMessage(args) => args,
        AiAssistAction::Settings => return native_settings::get(&runtime).await,
        AiAssistAction::SettingsEdit { expected_revision } => return native_settings::edit(&runtime, expected_revision, tokio::io::stdin()).await,
        AiAssistAction::SummaryModelTest { confirm_test } => return native_settings::test_summary_model(&runtime, confirm_test, tokio::io::stdin()).await,
        AiAssistAction::TextActions => return text_actions::list(&runtime).await,
        AiAssistAction::TextActionsSettings => return text_actions::settings::get(&runtime).await,
        AiAssistAction::TextActionsEdit { expected_revision } => return text_actions::settings::edit(&runtime, expected_revision, tokio::io::stdin()).await,
        AiAssistAction::TextAction { action_id } => return text_actions::run(&runtime, &action_id, tokio::io::stdin()).await,
    };
    let AiCommitMessageArgs {
        workspace,
        expected_branch,
        expected_head,
        expected_index,
    } = args;
    if expected_branch.trim().is_empty()
        || expected_branch.len() > 255
        || expected_head.len() != 40
        || expected_index.len() != 40
        || !expected_head.bytes().all(|c| c.is_ascii_hexdigit())
        || !expected_index.bytes().all(|c| c.is_ascii_hexdigit())
    {
        bail!("AI Commit requires an exact reviewed HEAD and index SHA");
    }
    let mut host = RuntimeHostRpcClient::connect(&runtime)
        .await?
        .ok_or_else(|| {
            anyhow!("A running compatible Runtime Host is required; no Host was started")
        })?;
    let response = host
        .request_value("runtimeSettings.get", &json!({}))
        .await?;
    let settings: RuntimeAiAssistSettings = match response.get("aiTextGeneration") {
        Some(value) if !value.is_null() => serde_json::from_value(value.clone())
            .context("Invalid authoritative AI Assist settings")?,
        _ => RuntimeAiAssistSettings::default(),
    };
    let workspace = dunce::canonicalize(&workspace).context("Workspace is unavailable")?;
    generate_reviewed_commit_message(settings, &workspace, &expected_branch, &expected_head, &expected_index, tokio::io::stdin()).await
}

/// Shared GPUI/Host staged-only AI executor. The caller retains the control
/// stream until completion, and the runner always has its own timeout.
pub(crate) async fn generate_reviewed_commit_message<R: AsyncRead + Unpin>(
    settings: RuntimeAiAssistSettings,
    workspace: &std::path::Path,
    expected_branch: &str,
    expected_head: &str,
    expected_index: &str,
    controller: R,
) -> Result<Value> {
    let settings = settings.normalized();
    let plan = configured_agent_plan(&settings)?;
    let instructions = settings
        .instructions_by_operation
        .get("commitMessage")
        .map(String::as_str)
        .unwrap_or("");
    let prepared = prepare_staged_commit_prompt(workspace, instructions)
        .map_err(|e| anyhow!(e.to_string()))?;
    if prepared.branch != expected_branch
        || prepared.head_oid != expected_head
        || prepared.index_tree_oid != expected_index
    {
        bail!("Staged changes changed after Native preview; regenerate before running AI");
    }
    let agent_label = plan.agent_label;
    let generated = call_read_only_agent_with_controller(plan, prepared.prompt.clone(), controller).await?;
    verify_staged_commit_prompt(workspace, &prepared).map_err(|e| anyhow!(e.to_string()))?;
    Ok(json!({
        "text": generated, "agentLabel": agent_label, "branch": prepared.branch,
        "headOid": prepared.head_oid, "indexTreeOid": prepared.index_tree_oid
    }))
}

pub(crate) async fn run(command: AiAssistCommand) -> i32 {
    match run_command(command).await {
        Ok(payload) => {
            println!("{}", payload);
            0
        }
        Err(error) => {
            // No staged patch, prompt, process stderr or secret in error logs.
            eprintln!("Native AI Assist refused: {error}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Cli, Command};
    use clap::Parser;

    #[test]
    fn cli_requires_no_start_and_snapshot_before_generation() {
        let valid = Cli::try_parse_from([
            "alera",
            "ai-assist",
            "--no-start",
            "--json",
            "commit-message",
            "--workspace",
            "/tmp/repo",
            "--expected-branch",
            "feature",
            "--expected-head",
            "0123456789012345678901234567890123456789",
            "--expected-index",
            "abcdefabcdefabcdefabcdefabcdefabcdefabcd",
        ])
        .unwrap();
        assert!(matches!(
            valid.command,
            Command::AiAssist(AiAssistCommand { no_start: true, .. })
        ));
        assert!(Cli::try_parse_from([
            "alera",
            "ai-assist",
            "--json",
            "commit-message",
            "--workspace",
            "/tmp/repo",
            "--expected-branch",
            "feature",
            "--expected-head",
            "a",
            "--expected-index",
            "b",
        ])
        .is_err());
    }

    #[test]
    fn settings_select_only_read_only_allowlisted_agents_and_operation_override() {
        let mut settings = RuntimeAiAssistSettings::default();
        let plan = configured_agent_plan(&settings).unwrap();
        assert_eq!(plan.program, "codex");
        assert!(plan.args.windows(2).any(|args| args == ["-s", "read-only"]));
        assert!(plan.args.iter().any(|arg| arg == "--ignore-user-config"));
        assert!(plan.args.iter().any(|arg| arg == "--ignore-rules"));
        assert!(!plan.args.iter().any(|arg| arg == "--model"));
        assert!(!plan
            .args
            .iter()
            .any(|value| value.contains("model_reasoning_effort=")));
        settings
            .selected_model_by_agent
            .insert("codex".into(), "codex-approved-model".into());
        let plan = configured_agent_plan(&settings).unwrap();
        assert!(plan
            .args
            .windows(2)
            .any(|args| args == ["--model", "codex-approved-model"]));
        settings.prompt_settings_by_operation.insert(
            "commitMessage".into(),
            alera_core::runtime::RuntimeAiAssistPromptSettings {
                agent: Some("claude".into()),
                model: Some("opus".into()),
            },
        );
        let plan = configured_agent_plan(&settings).unwrap();
        assert_eq!(plan.program, "claude");
        assert!(plan.args.windows(2).any(|args| args == ["--tools", ""]));
        assert!(plan.args.iter().any(|arg| arg == "--safe-mode"));
        assert!(plan.args.iter().any(|arg| arg == "--restricted"));
        assert!(plan.args.windows(2).any(|args| args == ["--model", "opus"]));
        assert!(plan.args.iter().any(|s| s == "--strict-mcp-config"));
        settings.prompt_settings_by_operation.clear();
        settings.agent = "custom".into();
        settings.custom_command = "echo {prompt}".into();
        assert!(configured_agent_plan(&settings).is_err());
        settings.agent = "codex".into();
        settings.enabled = false;
        assert!(configured_agent_plan(&settings).is_err());
    }

    #[test]
    fn settings_support_every_built_in_agent() {
        for (agent, expected_program, expected_label) in [
            ("codex", "codex", "Codex"),
            ("claude", "claude", "Claude"),
            ("copilot", "copilot", "GitHub Copilot"),
            ("cursor", "cursor-agent", "Cursor"),
            ("agy", "agy", "Antigravity"),
            ("opencode", "opencode", "OpenCode"),
            ("opencode2", "opencode2", "OpenCode 2"),
            ("pi", "pi", "Pi"),
            ("amp", "amp", "Amp"),
            ("grok", "grok", "Grok Build"),
            ("devin", "devin", "Devin"),
            ("fx", "fx", "fx"),
            ("vibe", "vibe", "Mistral Vibe"),
        ] {
            let mut settings = RuntimeAiAssistSettings::default();
            settings.enabled = true;
            settings.agent = agent.into();
            let plan = configured_agent_plan(&settings)
                .unwrap_or_else(|err| panic!("expected agent {agent} to be supported: {err}"));
            assert_eq!(plan.program, expected_program);
            assert_eq!(plan.agent_label, expected_label);
        }
    }

    #[test]
    fn output_is_trimmed_and_strips_trailers() {
        let text = clean_message(
            "```\nUpdate API.\n\nWhy this matters\nCo-authored-by: Hidden <h@example.invalid>\n```",
        )
        .unwrap();
        assert_eq!(text, "Update API\n\nWhy this matters");
        assert!(clean_message(" ").is_err());
    }

    // This ignored test doubles as an isolated child process: no real Agent,
    // Host token, checkout, or remote request is needed for lifecycle tests.
    #[test]
    #[ignore]
    fn fixture_agent_waits_for_cancellation() {
        std::thread::sleep(Duration::from_secs(20));
    }

    fn fixture_agent_plan(timeout_seconds: u64) -> AgentPlan {
        AgentPlan {
            program: std::env::current_exe()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            args: vec![
                "--exact".into(),
                "ai_commit_commands::tests::fixture_agent_waits_for_cancellation".into(),
                "--ignored".into(),
                "--nocapture".into(),
            ],
            agent_label: "Fixture",
            timeout_seconds,
            prompt_delivery: PromptDelivery::Stdin,
            extra_env: Vec::new(),
        }
    }

    #[tokio::test]
    async fn cancellation_closes_real_agent_process_promptly() {
        let (controller, writer) = tokio::io::duplex(8);
        let started = tokio::time::Instant::now();
        let finish_controller = async move {
            tokio::time::sleep(Duration::from_millis(250)).await;
            drop(writer);
        };
        let operation = call_read_only_agent_with_controller(
            fixture_agent_plan(15),
            "only staged diff".into(),
            controller,
        );
        // Windows may spend four seconds terminating descendants before
        // reaping the test child. This is bounded, not an indefinite wait.
        let (result, ()) = tokio::time::timeout(Duration::from_secs(12), async {
            tokio::join!(operation, finish_controller)
        })
        .await
        .expect("cancellation must not leave a child running");
        assert!(result.unwrap_err().to_string().contains("cancelled"));
        assert!(
            started.elapsed() < Duration::from_secs(9),
            "cancellation cleanup took {:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn timeout_kills_and_reaps_real_agent_process() {
        let (controller, _writer) = tokio::io::duplex(8);
        let started = tokio::time::Instant::now();
        let result = tokio::time::timeout(
            Duration::from_secs(12),
            call_read_only_agent_with_controller(
                fixture_agent_plan(1),
                "only staged diff".into(),
                controller,
            ),
        )
        .await
        .expect("timeout must not leave a child running");
        assert!(result.unwrap_err().to_string().contains("timed out"));
        assert!(
            started.elapsed() < Duration::from_secs(9),
            "timeout cleanup took {:?}",
            started.elapsed()
        );
    }
}
