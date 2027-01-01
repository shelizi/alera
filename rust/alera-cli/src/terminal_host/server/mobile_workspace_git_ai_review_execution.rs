//! Reviewed AI generation in a disposable working directory. Reuse the
//! Host's command planner, but enforce the Classic diff-only policy before
//! launching; no caller-controlled command or repository cwd is admitted.
use super::*;
use crate::terminal_host::server::ai_assist_requests::{plan_command, AiAssistCommandPlan};
use alera_core::reading_diff::{
    committed_review::{CODE_REVIEW_SCHEMA, MAX_REVIEW_REPLY_BYTES},
    plan_schema,
};
use alera_core::runtime::RuntimeAiAssistPromptSettings;
use std::{
    collections::{BTreeMap, HashMap},
    io::{Read, Write},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    sync::watch,
};

const MAX_STDOUT: usize = 1024 * 1024;
const MAX_STDERR: usize = 512 * 1024;

fn execution_error() -> HostError {
    HostError::state("Configured AI review agent failed; verify its installation, login and restricted settings.")
}

fn canceled() -> HostError {
    HostError::conflict("ai_review_canceled", "AI review canceled.", json!({}))
}

fn restricted_settings(model: &ModelSelection) -> RuntimeAiAssistSettings {
    let mut settings = RuntimeAiAssistSettings {
        enabled: true,
        agent: model.agent.clone(),
        timeout_seconds: model.timeout_seconds,
        ..Default::default()
    };
    settings.prompt_settings_by_operation.insert(
        OPERATION.into(),
        RuntimeAiAssistPromptSettings {
            agent: Some(model.agent.clone()),
            model: Some(model.model.clone()).filter(|v| !v.is_empty()),
        },
    );
    if let Some(reasoning) = &model.reasoning {
        settings.selected_thinking_by_operation.insert(
            OPERATION.into(),
            HashMap::from([(model.model.clone(), reasoning.clone())]),
        );
    }
    settings
}

fn write_new(path: &Path, bytes: &[u8]) -> HostResult<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(path)
        .and_then(|mut file| file.write_all(bytes))
        .map_err(|_| execution_error())
}

fn bounded_file(path: &Path, limit: usize) -> HostResult<Vec<u8>> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| execution_error())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > limit as u64 {
        return Err(execution_error());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| execution_error())?;
    if bytes.len() > limit {
        return Err(execution_error());
    }
    Ok(bytes)
}

fn home_for(environment: &BTreeMap<String, String>, key: &str, default: &str) -> Option<PathBuf> {
    environment
        .get(key)
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            environment
                .get("HOME")
                .or_else(|| environment.get("USERPROFILE"))
                .map(|v| PathBuf::from(v).join(default))
        })
}

fn codex_auth_store(environment: &BTreeMap<String, String>) -> Option<String> {
    let home = home_for(environment, "CODEX_HOME", ".codex")?;
    let bytes = bounded_file(&home.join("config.toml"), 64 * 1024).ok()?;
    let document = std::str::from_utf8(&bytes)
        .ok()?
        .parse::<toml::Table>()
        .ok()?;
    document
        .get("cli_auth_credentials_store")
        .and_then(toml::Value::as_str)
        .filter(|v| matches!(*v, "auto" | "file" | "keyring"))
        .map(str::to_owned)
}

fn grok_plan(
    model: &ModelSelection,
    prompt: &str,
    schema: &str,
    dir: &Path,
    environment: &BTreeMap<String, String>,
) -> HostResult<AiAssistCommandPlan> {
    write_new(&dir.join("prompt.txt"), prompt.as_bytes())?;
    let home = dir.join("grok-home");
    std::fs::create_dir(&home).map_err(|_| execution_error())?;
    // Match Classic's diff-only Grok configuration policy: credentials
    // only, never copy hooks, MCP servers or user/project configuration.
    let source = crate::grok_home::resolve_grok_home_for_environment(None, environment);
    if let Some(source) = source {
        let source = source.join("auth.json");
        if source.exists() {
            write_new(
                &home.join("auth.json"),
                &bounded_file(&source, 1024 * 1024)?,
            )?;
        }
    }
    let mut arguments = vec![
        "--prompt-file".into(),
        "prompt.txt".into(),
        "--output-format".into(),
        "json".into(),
        "--model".into(),
        model.model.clone(),
        "--tools".into(),
        String::new(),
        "--no-subagents".into(),
        "--disable-web-search".into(),
        "--no-memory".into(),
        "--max-turns".into(),
        "1".into(),
        "--verbatim".into(),
        "--json-schema".into(),
        schema.into(),
    ];
    if let Some(reasoning) = model.reasoning.as_ref().filter(|v| v.as_str() != "default") {
        arguments.extend(["--effort".into(), reasoning.clone()]);
    }
    Ok(AiAssistCommandPlan {
        binary: "grok".into(),
        arguments,
        stdin_payload: None,
        label: "Grok Build".into(),
        environment: HashMap::from([("GROK_HOME".into(), home.to_string_lossy().into_owned())]),
        temporary_directory: None,
    })
}

fn restricted_plan(
    model: &ModelSelection,
    kind: ReviewKind,
    prompt: &str,
    dir: &Path,
    environment: &BTreeMap<String, String>,
) -> HostResult<AiAssistCommandPlan> {
    let schema = match kind {
        ReviewKind::ReadingDiff => plan_schema(),
        ReviewKind::CodeReview => CODE_REVIEW_SCHEMA.into(),
    };
    if prompt.len() > model.prompt_limit || model.model.starts_with('-') {
        return Err(HostError::format(
            "AI review prompt or model exceeds the reviewed policy.",
        ));
    }
    if model.agent == "grok" {
        return grok_plan(model, prompt, &schema, dir, environment);
    }
    let mut plan = plan_command(&restricted_settings(model), OPERATION, prompt)?;
    match model.agent.as_str() {
        "codex" => {
            let sandbox = plan
                .arguments
                .iter()
                .position(|arg| arg == "-s")
                .ok_or_else(execution_error)?;
            plan.arguments.drain(sandbox..sandbox + 2);
            write_new(&dir.join("schema.json"), schema.as_bytes())?;
            plan.arguments.extend([
                "--output-schema".into(),
                "schema.json".into(),
                "--output-last-message".into(),
                "result.json".into(),
                "--ignore-user-config".into(),
                "--ignore-rules".into(),
                "--strict-config".into(),
            ]);
            if let Some(store) = codex_auth_store(environment) {
                plan.arguments.extend([
                    "-c".into(),
                    format!("cli_auth_credentials_store=\"{store}\""),
                ]);
            }
            for value in [
                "default_permissions=\"alera_diff_only\"",
                "permissions.alera_diff_only={filesystem={\":minimal\"=\"read\",\":workspace_roots\"=\"read\"},network={enabled=false}}",
                "approval_policy=\"never\"","shell_environment_policy.inherit=\"none\"","web_search=\"disabled\"","mcp_servers={}",
            ] { plan.arguments.extend(["-c".into(),value.into()]); }
            #[cfg(windows)]
            plan.arguments
                .extend(["-c".into(), "windows.sandbox=\"elevated\"".into()]);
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
                plan.arguments.extend(["--disable".into(), feature.into()]);
            }
        }
        "claude" => {
            let index = plan
                .arguments
                .iter()
                .position(|arg| arg == "--output-format")
                .ok_or_else(execution_error)?;
            plan.arguments[index + 1] = "json".into();
            plan.arguments.extend([
                "--json-schema".into(),
                schema,
                "--no-session-persistence".into(),
                "--safe-mode".into(),
                "--disable-slash-commands".into(),
                "--strict-mcp-config".into(),
                "--mcp-config".into(),
                r#"{"mcpServers":{}}"#.into(),
                "--tools".into(),
                String::new(),
                "--no-chrome".into(),
            ]);
        }
        "copilot" => plan.arguments.extend([
            "--available-tools=".into(),
            "--excluded-tools=*".into(),
            "--disable-builtin-mcps".into(),
            "--no-ask-user".into(),
            "--no-auto-update".into(),
        ]),
        // The Host's plans already refuse every tool.
        "pi" | "vibe" => {}
        _ => {
            return Err(HostError::format(
                "AI review requires a supported diff-only agent.",
            ))
        }
    }
    Ok(plan)
}

fn codex_environment_key(key: &str) -> bool {
    // Preserve subscription authentication and proxy/CA configuration, not
    // arbitrary Host/terminal secrets or tool configuration injection.
    matches!(
        key.to_ascii_uppercase().as_str(),
        "APPDATA"
            | "ALL_PROXY"
            | "CODEX_HOME"
            | "CODEX_SQLITE_HOME"
            | "COMSPEC"
            | "DBUS_SESSION_BUS_ADDRESS"
            | "GNOME_KEYRING_CONTROL"
            | "HOME"
            | "HTTPS_PROXY"
            | "HTTP_PROXY"
            | "LANG"
            | "LC_ALL"
            | "LOCALAPPDATA"
            | "NO_COLOR"
            | "NO_PROXY"
            | "PATH"
            | "PATHEXT"
            | "SSL_CERT_DIR"
            | "SSL_CERT_FILE"
            | "SYSTEMROOT"
            | "TEMP"
            | "TERM"
            | "TMP"
            | "TMPDIR"
            | "USER"
            | "USERNAME"
            | "USERPROFILE"
            | "WINDIR"
            | "XDG_CONFIG_HOME"
            | "XDG_DATA_HOME"
            | "XDG_RUNTIME_DIR"
    )
}

fn executable(
    plan: &AiAssistCommandPlan,
    root: &Path,
    environment: &BTreeMap<String, String>,
    cwd: &Path,
) -> HostResult<PathBuf> {
    let path = environment
        .get("PATH")
        .or_else(|| environment.get("Path"))
        .map(String::as_str);
    #[cfg(windows)]
    let resolved = PathBuf::from(alera_core::process_shell::resolve_windows_executable(
        &plan.binary,
        path,
    ));
    #[cfg(not(windows))]
    let resolved = {
        use std::os::unix::fs::PermissionsExt;
        let _ = cwd;
        std::env::split_paths(path.unwrap_or_default())
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(&plan.binary))
            .find(|file| {
                std::fs::metadata(file)
                    .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
            })
            .ok_or_else(execution_error)?
    };
    if !resolved.is_absolute() {
        return Err(execution_error());
    }
    let resolved = dunce::canonicalize(resolved).map_err(|_| execution_error())?;
    if resolved.starts_with(root) || !resolved.is_file() {
        return Err(execution_error());
    }
    #[cfg(windows)]
    {
        let native = resolved
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"));
        // Copilot's argv prompt contains untrusted code. Never allow it to
        // pass through a Windows batch interpreter.
        if plan.binary == "copilot" && !native {
            return Err(HostError::state("Copilot review requires a native executable on Windows; select another diff-only agent."));
        }
    }
    Ok(resolved)
}

async fn read_limited(mut reader: impl AsyncRead + Unpin, limit: usize) -> HostResult<Vec<u8>> {
    let mut bytes = Vec::new();
    (&mut reader)
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| execution_error())?;
    if bytes.len() > limit {
        return Err(HostError::state(
            "AI review agent output exceeded the safe limit.",
        ));
    }
    Ok(bytes)
}

// Retain the containment guard until all pipes are drained. Closing it
// also kills descendants if a launcher exits before its children.
#[cfg(windows)]
struct ProcessGuard {
    _handle: std::os::windows::io::OwnedHandle,
}
#[cfg(windows)]
impl ProcessGuard {
    fn attach(child: &tokio::process::Child) -> HostResult<Self> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows::{
            core::PCWSTR,
            Win32::{
                Foundation::HANDLE,
                System::{
                    JobObjects::{
                        AssignProcessToJobObject, CreateJobObjectW,
                        JobObjectExtendedLimitInformation, SetInformationJobObject,
                        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                    },
                    Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE},
                },
            },
        };
        let pid = child.id().ok_or_else(execution_error)?;
        let raw =
            unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(|_| execution_error())?;
        let job = unsafe { OwnedHandle::from_raw_handle(raw.0) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        unsafe {
            SetInformationJobObject(
                HANDLE(job.as_raw_handle()),
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            )
        }
        .map_err(|_| execution_error())?;
        let raw = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, false, pid) }
            .map_err(|_| execution_error())?;
        let process = unsafe { OwnedHandle::from_raw_handle(raw.0) };
        unsafe {
            AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(process.as_raw_handle()))
        }
        .map_err(|_| execution_error())?;
        Ok(Self { _handle: job })
    }
}
#[cfg(unix)]
struct ProcessGuard(i32);
#[cfg(unix)]
impl ProcessGuard {
    fn attach(child: &tokio::process::Child) -> HostResult<Self> {
        Ok(Self(child.id().ok_or_else(execution_error)? as i32))
    }
}
#[cfg(unix)]
impl Drop for ProcessGuard {
    fn drop(&mut self) {
        unsafe {
            libc::kill(-self.0, libc::SIGKILL);
        }
    }
}

async fn run_process(
    mut command: tokio::process::Command,
    input: Option<String>,
    timeout: Duration,
    mut cancel: watch::Receiver<bool>,
) -> HostResult<String> {
    if *cancel.borrow() {
        return Err(canceled());
    }
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn().map_err(|_| execution_error())?;
    let guard = match ProcessGuard::attach(&child) {
        Ok(guard) => guard,
        Err(error) => {
            crate::ai_commit_commands::terminate_agent_process_tree(&mut child).await;
            return Err(error);
        }
    };
    let stdin = child.stdin.take();
    let stdout = child.stdout.take().ok_or_else(execution_error)?;
    let stderr = child.stderr.take().ok_or_else(execution_error)?;
    let write = async move {
        if let Some(input) = input {
            let mut stdin = stdin.ok_or_else(execution_error)?;
            stdin
                .write_all(input.as_bytes())
                .await
                .map_err(|_| execution_error())?;
            stdin.shutdown().await.map_err(|_| execution_error())?;
        }
        Ok::<(), HostError>(())
    };
    let result = tokio::select! {
        biased;
        _=cancel.wait_for(|flag|*flag)=>Err(canceled()),
        _=tokio::time::sleep(timeout)=>Err(HostError::timeout("AI review generation timed out.")),
        output=async{
            let wait=async{child.wait().await.map_err(|_|execution_error())};
            let (_,stdout,_stderr,status)=tokio::try_join!(write,read_limited(stdout,MAX_STDOUT),read_limited(stderr,MAX_STDERR),wait)?;
            if !status.success(){return Err(execution_error());}
            String::from_utf8(stdout).map_err(|_|execution_error())
        }=>output,
    };
    drop(guard);
    if result.is_err() {
        let _ = tokio::time::timeout(Duration::from_secs(5), child.kill()).await;
    }
    result
}

fn structured_output(raw: &str) -> HostResult<String> {
    if raw.len() > MAX_STDOUT {
        return Err(execution_error());
    }
    let mut current = raw.trim().to_owned();
    for _ in 0..3 {
        if let Some(body) = current
            .strip_prefix("```json\n")
            .or_else(|| current.strip_prefix("```\n"))
        {
            current = body
                .strip_suffix("```")
                .ok_or_else(execution_error)?
                .trim()
                .to_owned();
        }
        // Pass bounded malformed text to the deterministic compiler, not
        // to a display or command. Reading Diff may repair once; Code
        // Review fails closed. Never salvage arbitrary embedded JSON.
        let value: Value = match serde_json::from_str(&current) {
            Ok(value) => value,
            Err(_) if current.len() <= MAX_REVIEW_REPLY_BYTES => return Ok(current),
            Err(_) => return Err(execution_error()),
        };
        if let Some(structured) = value.get("structured_output").filter(|v| v.is_object()) {
            current = structured.to_string();
            continue;
        }
        if let Some(result) = value.get("result").and_then(Value::as_str) {
            current = result.to_owned();
            continue;
        }
        if !value.is_object() || current.len() > MAX_REVIEW_REPLY_BYTES {
            return Err(execution_error());
        }
        return Ok(current);
    }
    Err(execution_error())
}

pub(super) async fn generate(
    model: &ModelSelection,
    kind: ReviewKind,
    prompt: &str,
    root: &Path,
    cancel: watch::Receiver<bool>,
    timeout: Duration,
) -> HostResult<String> {
    let directory = tempfile::Builder::new()
        .prefix("alera-committed-ai-review-")
        .tempdir()
        .map_err(|_| execution_error())?;
    let mut environment =
        crate::login_shell_environment::login_shell_variables_with_process_overrides().await;
    if let Some(shell) = crate::login_shell_environment::login_shell_command_environment().await {
        environment.extend(shell);
    }
    if *cancel.borrow() {
        return Err(canceled());
    }
    let plan = restricted_plan(model, kind, prompt, directory.path(), &environment)?;
    let executable = executable(&plan, root, &environment, directory.path())?;
    if model.agent == "codex" {
        environment.retain(|key, _| codex_environment_key(key));
    }
    // No inherited Host token, relay identity or terminal hooks.
    environment.retain(|key, _| !key.to_ascii_uppercase().starts_with("ALERA_"));
    environment.extend(plan.environment);
    let mut command = alera_core::child_process::windowless_async_command(&executable);
    command
        .args(&plan.arguments)
        .current_dir(directory.path())
        .env_clear()
        .envs(environment);
    alera_core::executable_search::protect_command(command.as_std_mut());
    let raw = run_process(command, plan.stdin_payload, timeout, cancel).await?;
    let output = if model.agent == "codex" {
        String::from_utf8(bounded_file(
            &directory.path().join("result.json"),
            MAX_REVIEW_REPLY_BYTES,
        )?)
        .map_err(|_| execution_error())?
    } else if model.agent == "vibe" {
        alera_core::native_ai_assist_contract::restore_vibe_output(&raw)
    } else {
        raw
    };
    structured_output(&output)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn model(agent: &str) -> ModelSelection {
        ModelSelection {
            agent: agent.into(),
            model: if matches!(agent, "pi" | "vibe") {
                String::new()
            } else {
                "test-model".into()
            },
            reasoning: None,
            prompt_limit: 64 * 1024,
            timeout_seconds: 30,
        }
    }
    #[test]
    fn committed_ai_review_restricted_plans_use_only_reviewed_adapters() {
        for agent in ["codex", "claude", "pi", "copilot", "grok", "vibe"] {
            let dir = tempfile::tempdir().unwrap();
            let plan = restricted_plan(
                &model(agent),
                ReviewKind::CodeReview,
                "synthetic @/etc/passwd",
                dir.path(),
                &BTreeMap::new(),
            )
            .unwrap();
            match agent {
                "codex" => {
                    assert!(plan.arguments.contains(&"--ignore-user-config".into()));
                    assert!(plan.arguments.contains(&"approval_policy=\"never\"".into()));
                    assert!(plan.arguments.contains(&"--output-schema".into()));
                }
                "claude" => {
                    assert!(plan.arguments.contains(&"--strict-mcp-config".into()));
                    assert!(plan.arguments.contains(&"--safe-mode".into()));
                }
                "pi" => assert!(plan.arguments.contains(&"--no-tools".into())),
                "vibe" => {
                    assert!(plan.arguments.contains(&"re:.*".into()));
                    assert!(!plan.arguments.contains(&"--model".into()));
                    assert_eq!(
                        plan.stdin_payload.as_deref(),
                        Some("synthetic @\u{2060}/etc/passwd")
                    );
                }
                "copilot" => assert!(plan.arguments.contains(&"--excluded-tools=*".into())),
                "grok" => {
                    assert!(plan.arguments.contains(&"--no-subagents".into()));
                    assert!(dir.path().join("prompt.txt").is_file());
                }
                _ => unreachable!(),
            }
        }
        let dir = tempfile::tempdir().unwrap();
        assert!(restricted_plan(
            &model("custom"),
            ReviewKind::CodeReview,
            "fixture",
            dir.path(),
            &BTreeMap::new()
        )
        .is_err());
    }
    #[test]
    fn committed_ai_review_structured_response_is_bounded() {
        // The key order depends on the serde_json features of the whole build.
        let review =
            structured_output(r#"{"structured_output":{"summary":"ok","findings":[]}}"#).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&review).unwrap(),
            serde_json::json!({"summary": "ok", "findings": []})
        );
        let invalid = structured_output("prefix {\"summary\":\"x\"}").unwrap();
        assert!(serde_json::from_str::<Value>(&invalid).is_err());
        assert!(structured_output(&"x".repeat(MAX_STDOUT + 1)).is_err());
    }
    fn fixture_command(script: &str) -> tokio::process::Command {
        #[cfg(windows)]
        let mut command = alera_core::child_process::windowless_async_command("powershell.exe");
        #[cfg(windows)]
        command.args(["-NoProfile", "-NonInteractive", "-Command", script]);
        #[cfg(unix)]
        let mut command = alera_core::child_process::windowless_async_command("/bin/sh");
        #[cfg(unix)]
        command.args(["-c", script]);
        command
    }
    #[tokio::test]
    async fn committed_ai_review_process_cancels_and_bounds_real_subprocess() {
        let (tx, rx) = watch::channel(false);
        #[cfg(windows)]
        let script = "Start-Sleep -Seconds 30";
        #[cfg(unix)]
        let script = "sleep 30";
        let task = tokio::spawn(run_process(
            fixture_command(script),
            None,
            Duration::from_secs(40),
            rx,
        ));
        tokio::time::sleep(Duration::from_millis(300)).await;
        tx.send(true).unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(8), task)
            .await
            .unwrap()
            .unwrap()
            .is_err());
        let (_tx, rx) = watch::channel(false);
        #[cfg(windows)]
        let script = "[Console]::Write(('x' * 1100000))";
        #[cfg(unix)]
        let script = "head -c 1100000 /dev/zero";
        assert!(
            run_process(fixture_command(script), None, Duration::from_secs(10), rx)
                .await
                .is_err()
        );
        let (_tx, rx) = watch::channel(false);
        #[cfg(windows)]
        let script = "[Console]::Write([Console]::In.ReadToEnd())";
        #[cfg(unix)]
        let script = "cat";
        assert_eq!(
            run_process(
                fixture_command(script),
                Some("synthetic input".into()),
                Duration::from_secs(10),
                rx
            )
            .await
            .unwrap(),
            "synthetic input"
        );
    }
}
