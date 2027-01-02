use super::ai_assist_failure_detail::ai_assist_failure_detail;
use super::ai_assist_requests::AiAssistCommandPlan;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::process_shell::{unsafe_shell_argument, windowless_async_shell_command};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::sync::oneshot;
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;

pub(super) struct AiAssistCommandOutput {
    pub(super) stdout: String,
    pub(super) stderr: String,
}

fn ai_assist_timeout_error(timeout_seconds: u64) -> HostError {
    HostError::timeout(format!("AI Assist timed out after {timeout_seconds}s."))
}

pub(super) async fn run_command(
    plan: AiAssistCommandPlan,
    working_directory: &str,
    timeout_seconds: u64,
    cancel_rx: oneshot::Receiver<()>,
) -> HostResult<String> {
    Ok(
        run_command_capture(plan, working_directory, timeout_seconds, cancel_rx)
            .await?
            .stdout,
    )
}

pub(super) async fn run_command_capture(
    mut plan: AiAssistCommandPlan,
    working_directory: &str,
    timeout_seconds: u64,
    cancel_rx: oneshot::Receiver<()>,
) -> HostResult<AiAssistCommandOutput> {
    let of_the_user = plan
        .environment
        .remove(alera_core::executable_search::USER_COMMAND)
        .is_some();
    super::ai_assist_open_code::adapt_detected_generation(&mut plan).await;
    keep_prompt_away_from_batch_files(&mut plan)?;
    let path = plan.environment.get("PATH").map(String::as_str);
    let mut command = windowless_async_shell_command(
        &plan.binary,
        &plan.arguments,
        Some(working_directory),
        path,
    );
    command
        .current_dir(working_directory)
        .kill_on_drop(true)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if plan.stdin_payload.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    crate::login_shell_environment::apply_login_shell_environment(
        &mut command,
        &plan
            .environment
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
    .await;
    // Internal generation must never identify as a user terminal or emit its hooks.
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
    if of_the_user {
        alera_core::executable_search::for_user_command(command.as_std_mut());
    }
    let mut child = command.spawn().map_err(|_| {
        HostError::state(format!(
            "{} could not be started. Check that {} is installed and on PATH.",
            plan.label, plan.binary
        ))
    })?;
    if let Some(payload) = plan.stdin_payload {
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| HostError::state("AI Assist process stdin is unavailable."))?;
        stdin
            .write_all(payload.as_bytes())
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
    }
    let output_future = child.wait_with_output();
    tokio::pin!(output_future);
    let result = tokio::select! {
        _ = cancel_rx => Err(HostError::state("AI Assist was canceled.")),
        _ = tokio::time::sleep(Duration::from_secs(timeout_seconds)) => {
            Err(ai_assist_timeout_error(timeout_seconds))
        }
        output = &mut output_future => {
            let output = output.map_err(|error| HostError::state(error.to_string()))?;
            let mut stdout = String::from_utf8_lossy(&output.stdout).to_string();
            if plan.binary == "vibe" {
                stdout = alera_core::native_ai_assist_contract::restore_vibe_output(&stdout);
            }
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let detail = ai_assist_failure_detail(&stdout, &stderr);
                Err(HostError::state(match detail {
                    Some(detail) => format!("{} failed: {detail}", plan.label),
                    None => format!(
                        "{} failed. Check the agent CLI configuration and try again.",
                        plan.label
                    ),
                }))
            } else if output.stdout.len() > MAX_OUTPUT_BYTES || output.stderr.len() > MAX_OUTPUT_BYTES {
                Err(HostError::state(format!("{} returned too much output.", plan.label)))
            } else {
                Ok(AiAssistCommandOutput {
                    stdout,
                    stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                })
            }
        }
    };
    if let Some(directory) = plan.temporary_directory {
        let _ = std::fs::remove_dir_all(directory);
    }
    result
}

/// The prompt holds text of other people. Where the shell cannot pass it on
/// unchanged, Copilot reads it from standard input and others are not started.
fn keep_prompt_away_from_batch_files(plan: &mut AiAssistCommandPlan) -> HostResult<()> {
    let path = plan.environment.get("PATH").cloned();
    let problem =
        |arguments: &[String]| unsafe_shell_argument(&plan.binary, arguments, path.as_deref());
    if problem(&plan.arguments).is_none() {
        return Ok(());
    }
    if plan.binary == "copilot" && plan.stdin_payload.is_none() {
        if let Some(at) = plan.arguments.iter().position(|value| value == "--prompt") {
            let mut arguments = plan.arguments.clone();
            let prompt = arguments.drain(at..(at + 2).min(arguments.len())).nth(1);
            if problem(&arguments).is_none() {
                plan.arguments = arguments;
                plan.stdin_payload = prompt;
                return Ok(());
            }
        }
    }
    let reason = problem(&plan.arguments).unwrap_or_default();
    Err(HostError::state(format!(
        "{} cannot receive this prompt safely. {reason} Install its native program or choose an Agent that reads the prompt from standard input.",
        plan.label
    )))
}

#[cfg(test)]
mod tests {
    use super::ai_assist_timeout_error;
    use crate::terminal_host::host_error::OutcomeClass;

    #[test]
    fn timeout_error_is_classified_without_changing_its_wire_message() {
        let error = ai_assist_timeout_error(30);

        assert_eq!(error.outcome_class(), OutcomeClass::Timeout);
        assert_eq!(error.wire_message(), "AI Assist timed out after 30s.");
    }
}
