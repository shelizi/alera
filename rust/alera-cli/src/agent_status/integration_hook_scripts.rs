use std::path::PathBuf;

use super::integration_config::home_dir;

// One script backs every managed hook command the runtime installs, for every
// agent, parameterized by `ALERA_AGENT_TYPE` and `ALERA_AGENT_HOOK_EVENT`.
pub(super) fn write_managed_script() -> anyhow::Result<PathBuf> {
    let directory = home_dir()?.join(".alera/agent-hooks");
    std::fs::create_dir_all(&directory)?;
    #[cfg(windows)]
    let (path, contents) = (
        directory.join("alera-runtime-agent-hook.cmd"),
        WINDOWS_HOOK_SCRIPT,
    );
    #[cfg(not(windows))]
    let (path, contents) = (
        directory.join("alera-runtime-agent-hook.sh"),
        POSIX_HOOK_SCRIPT,
    );
    std::fs::write(&path, contents)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(path)
}

#[cfg(any(not(windows), test))]
pub(super) const POSIX_HOOK_SCRIPT: &str = r#"#!/bin/sh
# Antigravity and Copilot read a JSON response on stdout for every hook, and
# Antigravity additionally requires a `decision` on Stop. An empty object is how
# an observational hook opts out. This has to be written before the guards
# below, because a hook that cannot reach Alera still owes the agent an answer.
if [ "$ALERA_AGENT_TYPE" = "agy" ] && [ "$ALERA_AGENT_HOOK_EVENT" = "Stop" ]; then
  printf '{"decision":""}\n'
elif [ "$ALERA_AGENT_TYPE" = "agy" ] || [ "$ALERA_AGENT_TYPE" = "copilot" ]; then
  printf '{}\n'
fi
# The Claude commands live in the user's own settings.json, which Grok scans for
# Claude Code compatibility and would otherwise run during a Grok turn, reporting
# it as `/hook/claude`. Claude Code exports CLAUDECODE for every hook; Grok never
# does, and exports GROK_HOOK_EVENT instead. CLAUDE_PROJECT_DIR is not a
# discriminator: Grok exports that one too.
if [ "$ALERA_AGENT_TYPE" = "claude" ] && { [ -z "$CLAUDECODE" ] || [ -n "$GROK_HOOK_EVENT" ]; }; then
  exit 0
fi
if [ -z "$ALERA_AGENT_HOOK_ENDPOINT" ] && [ -n "$ALERA_RUNTIME_DIR" ]; then
  ALERA_AGENT_HOOK_ENDPOINT="$ALERA_RUNTIME_DIR/agent-hooks/endpoint.env"
fi
if [ -n "$ALERA_AGENT_HOOK_ENDPOINT" ] && [ -r "$ALERA_AGENT_HOOK_ENDPOINT" ]; then
  . "$ALERA_AGENT_HOOK_ENDPOINT" 2>/dev/null || :
fi
if [ -z "$ALERA_AGENT_HOOK_PORT" ] || [ -z "$ALERA_AGENT_HOOK_TOKEN" ] || [ -z "$ALERA_TERMINAL_SESSION_ID" ] || [ -z "$ALERA_WORKSPACE_ID" ] || [ -z "$ALERA_TAB_ID" ] || [ -z "$ALERA_AGENT_TYPE" ]; then
  exit 0
fi
payload=$(cat)
if [ -z "$payload" ]; then payload='{}'; fi
# Most hook traffic is advisory and must never slow the agent down. Completion
# events are different: losing the final state leaves Alera permanently showing
# the preceding working/waiting state. Give only those terminal transitions a
# small bounded retry window.
alera_completion_event=0
case "$ALERA_AGENT_HOOK_EVENT" in
  Stop|StopFailure|StopCancelled|SubagentStop|SubagentEnd|SessionEnd|Interrupt|stop|sessionEnd|SessionIdle|agent_settled|session_shutdown|agent.end|ErrorOccurred|post_agent|session_end)
    alera_completion_event=1
    ;;
esac
alera_attempts=1
if [ "$alera_completion_event" -eq 1 ]; then alera_attempts=3; fi
alera_attempt=1
# Pipe the payload through curl's stdin so tens-of-KB tool JSON stays off the
# command line. Same wire body as an inline `payload=` argument.
while [ "$alera_attempt" -le "$alera_attempts" ]; do
  # Endpoint metadata can rotate when the runtime host restarts between a turn
  # and its completion hook. Refresh it for each retry before posting.
  if [ -n "$ALERA_AGENT_HOOK_ENDPOINT" ] && [ -r "$ALERA_AGENT_HOOK_ENDPOINT" ]; then
    . "$ALERA_AGENT_HOOK_ENDPOINT" 2>/dev/null || :
  fi
  if alera_answer=$(printf '%s' "$payload" | curl -fsS -X POST "http://127.0.0.1:${ALERA_AGENT_HOOK_PORT}/hook/${ALERA_AGENT_TYPE}" \
    --connect-timeout 0.25 --max-time 1.0 \
    -H "Content-Type: application/x-www-form-urlencoded" \
    -H "X-Alera-Agent-Hook-Token: ${ALERA_AGENT_HOOK_TOKEN}" \
    --data-urlencode "terminalSessionId=${ALERA_TERMINAL_SESSION_ID}" \
    --data-urlencode "workspaceId=${ALERA_WORKSPACE_ID}" \
    --data-urlencode "tabId=${ALERA_TAB_ID}" \
    --data-urlencode "hookEventName=${ALERA_AGENT_HOOK_EVENT}" \
    --data-urlencode "version=${ALERA_AGENT_HOOK_VERSION}" \
    --data-urlencode "payload@-" 2>/dev/null); then
    # Only Claude Code reads an answer: the name of its conversation. The first
    # character keeps anything but JSON out of the prompt.
    if [ "$ALERA_AGENT_TYPE" = "claude" ]; then
      case "$alera_answer" in "{"*) printf '%s\n' "$alera_answer" ;; esac
    fi
    break
  fi
  if [ "$alera_attempt" -lt "$alera_attempts" ]; then
    case "$alera_attempt" in 1) sleep 0.05 ;; *) sleep 0.10 ;; esac
  fi
  alera_attempt=$((alera_attempt + 1))
done
exit 0
"#;

#[cfg(windows)]
pub(super) const WINDOWS_HOOK_SCRIPT: &str = r#"@echo off
setlocal
rem Shell-neutral Devin hooks pass agent and event as positional arguments.
rem Other agents still use ALERA_AGENT_TYPE / ALERA_AGENT_HOOK_EVENT env vars.
if not "%~1"=="" set "ALERA_AGENT_TYPE=%~1"
if not "%~2"=="" set "ALERA_AGENT_HOOK_EVENT=%~2"
if /I "%ALERA_AGENT_TYPE%"=="agy" (
  if /I "%ALERA_AGENT_HOOK_EVENT%"=="Stop" (
    echo {"decision":""}
  ) else (
    echo {}
  )
) else if /I "%ALERA_AGENT_TYPE%"=="copilot" (
  echo {}
)
rem See the POSIX script: the Claude commands live in the user's settings.json,
rem which Grok also scans. CLAUDECODE separates the two; CLAUDE_PROJECT_DIR does not.
if /I "%ALERA_AGENT_TYPE%"=="claude" (
  if "%CLAUDECODE%"=="" exit /b 0
  if not "%GROK_HOOK_EVENT%"=="" exit /b 0
)
if not defined ALERA_AGENT_HOOK_ENDPOINT if defined ALERA_RUNTIME_DIR set "ALERA_AGENT_HOOK_ENDPOINT=%ALERA_RUNTIME_DIR%\agent-hooks\endpoint.cmd"
if defined ALERA_AGENT_HOOK_ENDPOINT if exist "%ALERA_AGENT_HOOK_ENDPOINT%" call "%ALERA_AGENT_HOOK_ENDPOINT%" 2>nul
if "%ALERA_AGENT_HOOK_PORT%"=="" exit /b 0
if "%ALERA_AGENT_HOOK_TOKEN%"=="" exit /b 0
if "%ALERA_TERMINAL_SESSION_ID%"=="" exit /b 0
if "%ALERA_WORKSPACE_ID%"=="" exit /b 0
if "%ALERA_TAB_ID%"=="" exit /b 0
if defined ALERA_AGENT_HOOK_RELAY if exist "%ALERA_AGENT_HOOK_RELAY%" (
  "%ALERA_AGENT_HOOK_RELAY%" agent-hook-relay 2>nul
  exit /b 0
)
powershell -NoProfile -ExecutionPolicy Bypass -Command "$utf8=[System.Text.UTF8Encoding]::new($false); [Console]::InputEncoding=$utf8; $inputData=[Console]::In.ReadToEnd(); if ([string]::IsNullOrWhiteSpace($inputData)) { $inputData='{}' }; try { $body=@{ terminalSessionId=$env:ALERA_TERMINAL_SESSION_ID; workspaceId=$env:ALERA_WORKSPACE_ID; tabId=$env:ALERA_TAB_ID; hookEventName=$env:ALERA_AGENT_HOOK_EVENT; version=$env:ALERA_AGENT_HOOK_VERSION; payload=($inputData | ConvertFrom-Json) } | ConvertTo-Json -Depth 100 -Compress; $bodyBytes=$utf8.GetBytes($body) } catch { exit 0 }; $completionEvents=@('Stop','StopFailure','StopCancelled','SubagentStop','SubagentEnd','SessionEnd','Interrupt','stop','sessionEnd','SessionIdle','agent_settled','session_shutdown','agent.end','ErrorOccurred','post_agent','session_end'); $attempts=1; if ($completionEvents -contains $env:ALERA_AGENT_HOOK_EVENT) { $attempts=3 }; for ($attempt=1; $attempt -le $attempts; $attempt++) { try { $answer = Invoke-WebRequest -UseBasicParsing -TimeoutSec 1 -Method Post -Uri ('http://127.0.0.1:' + $env:ALERA_AGENT_HOOK_PORT + '/hook/' + $env:ALERA_AGENT_TYPE) -ContentType 'application/json; charset=utf-8' -Headers @{ 'X-Alera-Agent-Hook-Token'=$env:ALERA_AGENT_HOOK_TOKEN } -Body $bodyBytes; if ($env:ALERA_AGENT_TYPE -eq 'claude' -and $answer.StatusCode -eq 200) { $text = $answer.Content; if ($text -is [byte[]]) { $text = $utf8.GetString($text) }; if ($text.StartsWith('{')) { [Console]::OutputEncoding=$utf8; [Console]::Out.Write($text) } }; break } catch {} if ($attempt -lt $attempts) { Start-Sleep -Milliseconds (50 * $attempt) } }"
exit /b 0
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_scripts_can_derive_the_current_runtime_endpoint() {
        assert!(POSIX_HOOK_SCRIPT.contains("$ALERA_RUNTIME_DIR/agent-hooks/endpoint.env"));
    }

    #[test]
    fn managed_script_answers_stdout_agents_before_the_environment_guards() {
        let response = POSIX_HOOK_SCRIPT
            .find(r#"printf '{"decision":""}\n'"#)
            .expect("agy Stop response");
        let guard = POSIX_HOOK_SCRIPT
            .find("$ALERA_AGENT_HOOK_PORT")
            .expect("environment guard");

        assert!(POSIX_HOOK_SCRIPT.contains(r#"[ "$ALERA_AGENT_HOOK_EVENT" = "Stop" ]"#));
        assert!(POSIX_HOOK_SCRIPT.contains(r#"[ "$ALERA_AGENT_TYPE" = "copilot" ]"#));
        assert!(POSIX_HOOK_SCRIPT.contains(r#"printf '{}\n'"#));
        // A hook that cannot reach Alera still owes the agent an answer.
        assert!(response < guard);
    }

    /// The Claude commands live in the user's own settings.json, which Grok
    /// scans for Claude Code compatibility. Only Claude Code sets CLAUDECODE;
    /// CLAUDE_PROJECT_DIR is no discriminator because Grok exports that too.
    #[test]
    fn managed_script_reports_claude_only_for_a_real_claude_code_session() {
        assert!(POSIX_HOOK_SCRIPT.contains(r#"[ "$ALERA_AGENT_TYPE" = "claude" ]"#));
        assert!(POSIX_HOOK_SCRIPT.contains(r#"[ -z "$CLAUDECODE" ]"#));
        assert!(POSIX_HOOK_SCRIPT.contains(r#"[ -n "$GROK_HOOK_EVENT" ]"#));
        assert!(!POSIX_HOOK_SCRIPT.contains("$CLAUDE_PROJECT_DIR"));

        let guard = POSIX_HOOK_SCRIPT
            .find(r#"[ -z "$CLAUDECODE" ]"#)
            .expect("claude guard");
        let post = POSIX_HOOK_SCRIPT.find("curl").expect("post");
        assert!(guard < post);
    }

    #[test]
    fn managed_script_keeps_hook_payloads_off_the_command_line() {
        assert!(POSIX_HOOK_SCRIPT.contains(r#"--data-urlencode "payload@-""#));
        assert!(!POSIX_HOOK_SCRIPT.contains(r#"payload=${payload}"#));
    }

    #[test]
    fn managed_script_retries_completion_delivery_only() {
        assert!(POSIX_HOOK_SCRIPT.contains("alera_completion_event"));
        assert!(POSIX_HOOK_SCRIPT.contains("StopFailure"));
        assert!(POSIX_HOOK_SCRIPT.contains("Interrupt"));
        assert!(POSIX_HOOK_SCRIPT.contains("agent_settled"));
        assert!(POSIX_HOOK_SCRIPT.contains("alera_attempts=3"));
        assert!(POSIX_HOOK_SCRIPT.contains("sleep 0.05"));
        assert!(POSIX_HOOK_SCRIPT.contains("sleep 0.10"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_managed_script_answers_stdout_agents() {
        assert!(WINDOWS_HOOK_SCRIPT.contains(r#"if /I "%ALERA_AGENT_TYPE%"=="agy" ("#));
        assert!(WINDOWS_HOOK_SCRIPT.contains(r#"else if /I "%ALERA_AGENT_TYPE%"=="copilot" ("#));
        assert!(WINDOWS_HOOK_SCRIPT.contains(r#"echo {"decision":""}"#));
    }

    #[cfg(windows)]
    #[test]
    fn windows_managed_script_accepts_shell_neutral_devin_arguments() {
        let agent = WINDOWS_HOOK_SCRIPT
            .find("set \"ALERA_AGENT_TYPE=%~1\"")
            .expect("positional agent");
        let event = WINDOWS_HOOK_SCRIPT
            .find("set \"ALERA_AGENT_HOOK_EVENT=%~2\"")
            .expect("positional event");
        let guard = WINDOWS_HOOK_SCRIPT
            .find("if /I \"%ALERA_AGENT_TYPE%\"==\"agy\"")
            .expect("agent-specific guard");
        assert!(agent < event && event < guard);
    }

    #[cfg(windows)]
    #[test]
    fn windows_managed_script_uses_terminal_owned_relay_with_legacy_fallback() {
        let relay = WINDOWS_HOOK_SCRIPT.find("agent-hook-relay").unwrap();
        let fallback = WINDOWS_HOOK_SCRIPT.find("powershell -NoProfile").unwrap();
        let guard = WINDOWS_HOOK_SCRIPT
            .find(r#"if "%ALERA_TAB_ID%"=="""#)
            .unwrap();
        assert!(guard < relay && relay < fallback);
        assert!(WINDOWS_HOOK_SCRIPT
            .contains(r#"if defined ALERA_AGENT_HOOK_RELAY if exist "%ALERA_AGENT_HOOK_RELAY%""#));
    }

    #[cfg(windows)]
    #[test]
    fn windows_managed_script_can_derive_the_current_runtime_endpoint() {
        assert!(WINDOWS_HOOK_SCRIPT.contains("%ALERA_RUNTIME_DIR%\\agent-hooks\\endpoint.cmd"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_managed_script_retries_completion_delivery_only() {
        assert!(WINDOWS_HOOK_SCRIPT.contains("$completionEvents"));
        assert!(WINDOWS_HOOK_SCRIPT.contains("$attempts=3"));
        assert!(WINDOWS_HOOK_SCRIPT.contains("StopFailure"));
        assert!(WINDOWS_HOOK_SCRIPT.contains("Interrupt"));
        assert!(WINDOWS_HOOK_SCRIPT.contains("agent_settled"));
        assert!(WINDOWS_HOOK_SCRIPT.contains("Start-Sleep -Milliseconds (50 * $attempt)"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_managed_script_reads_and_posts_utf8() {
        // The console code page (e.g. 950) would mangle CJK payloads, fail the
        // JSON parse, and silently drop the Stop event.
        let encoding = WINDOWS_HOOK_SCRIPT
            .find("[Console]::InputEncoding=$utf8")
            .unwrap();
        let read = WINDOWS_HOOK_SCRIPT
            .find("[Console]::In.ReadToEnd()")
            .unwrap();
        assert!(encoding < read);
        assert!(WINDOWS_HOOK_SCRIPT.contains("-Body $bodyBytes"));
        assert!(WINDOWS_HOOK_SCRIPT.contains("charset=utf-8"));
    }
}
