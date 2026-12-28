//! Explicit, read-only discovery of Managed Model IDs and Agent Personas.
//! Mirrors the supported Classic CLI discovery commands; never launches a
//! Provider simply because a Settings page was opened. No credential data,
//! user args or arbitrary executable flags are accepted from the UI.
use crate::local_agent_detection::{executable_is_runnable, InstalledAgentCli};
use alera_core::managed_agent_launch::listed_model_id;
use alera_core::process_shell::windowless_shell_command;
use serde_json::Value;
use std::io::{self, Read};
use std::process::Stdio;
use std::{sync::mpsc, thread};
use std::time::{Duration, Instant};

const MAX_STDOUT_BYTES: u64 = 1024 * 1024;
const MAX_CHOICES: usize = 128;
const MAX_CHOICE_BYTES: usize = 256;
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagedChoiceKind {
    Models,
    Personas,
}

/// Fixed, Classic-derived discovery commands. No arbitrary flags, shell
/// commands, profile scripts or login commands can be supplied through UI.
pub fn discovery_arguments(
    agent_id: &str,
    kind: ManagedChoiceKind,
) -> Option<&'static [&'static str]> {
    match (agent_id, kind) {
        ("codex", ManagedChoiceKind::Models) => Some(&["debug", "models"]),
        ("cursor", ManagedChoiceKind::Models) => Some(&["--list-models"]),
        ("agy", ManagedChoiceKind::Models) => Some(&["models"]),
        ("grok", ManagedChoiceKind::Models) => Some(&["models"]),
        ("opencode" | "opencode2", ManagedChoiceKind::Models) => Some(&["models"]),
        ("pi", ManagedChoiceKind::Models) => Some(&["--list-models"]),
        ("devin", ManagedChoiceKind::Models) => Some(&["models", "list"]),
        ("fx", ManagedChoiceKind::Models) => Some(&["models", "--json"]),
        ("agy", ManagedChoiceKind::Personas) => Some(&["agents"]),
        ("opencode" | "opencode2", ManagedChoiceKind::Personas) => Some(&["agent", "list"]),
        _ => None,
    }
}

fn allowed_id(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && value.len() <= MAX_CHOICE_BYTES
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'/' | b':' | b'+' | b'@')
        })
}

fn pi_id_part(value: &str) -> bool {
    value.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'.'|b'_'|b':'|b'/'|b'-'))
}

fn pi_token_count(value: &str) -> bool {
    let value = if value.as_bytes().last().is_some_and(|b|matches!(b,b'K'|b'k'|b'M'|b'm')) { &value[..value.len()-1] } else { value };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b|b.is_ascii_digit());
    match value.split_once('.') {
        Some((whole,fraction)) => digits(whole) && digits(fraction),
        None => digits(value),
    }
}

pub fn parse_discovered_choices(
    agent_id: &str,
    kind: ManagedChoiceKind,
    output: &str,
) -> Vec<String> {
    let candidates: Vec<String> = match (agent_id, kind) {
        ("codex", ManagedChoiceKind::Models) => {
            let json = serde_json::from_str::<Value>(output).ok();
            json.as_ref()
                .and_then(|json| json.get("models"))
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .filter_map(|row| {
                            row.get("slug").and_then(Value::as_str).map(str::to_owned)
                        })
                        .collect()
                })
                .unwrap_or_default()
        }
        ("cursor", ManagedChoiceKind::Models) => output
            .lines()
            .filter_map(|line| {
                line.trim()
                    .split_once(" - ")
                    .map(|(id, _)| id.trim().to_owned())
            })
            .collect(),
        ("grok", ManagedChoiceKind::Models) => output
            .lines()
            .filter_map(|line| {
                let line = line.trim_start();
                let id = line
                    .strip_prefix("* ")
                    .or_else(|| line.strip_prefix("- "))?;
                Some(id.trim_end_matches(" (default)").trim().to_owned())
            })
            .collect(),
        ("agy", ManagedChoiceKind::Models) => output
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                if line.to_ascii_lowercase().starts_with("available model") {
                    return None;
                }
                let id = line
                    .strip_prefix("* ")
                    .or_else(|| line.strip_prefix("- "))
                    .unwrap_or(line);
                Some(listed_model_id(id).to_owned())
            })
            .collect(),
        ("opencode" | "opencode2", ManagedChoiceKind::Models) => {
            output.lines().map(|line| line.trim().to_owned()).collect()
        }
        ("pi", ManagedChoiceKind::Models) => output.lines().filter_map(|line| {
            let mut parts = line.split_whitespace();
            let provider = parts.next()?;
            let model = parts.next()?;
            let context = parts.next()?;
            let tokens = parts.next()?;
            let thinking = parts.next()?;
            let images = parts.next()?;
            (pi_id_part(provider) && pi_id_part(model)
                && pi_token_count(context) && pi_token_count(tokens)
                && [thinking,images].iter().all(|v|v.eq_ignore_ascii_case("yes") || v.eq_ignore_ascii_case("no")))
                .then(||format!("{provider}/{model}"))
        }).collect(),
        ("devin", ManagedChoiceKind::Models) => output
            .lines()
            .filter_map(|line| {
                let rest = line.strip_prefix("  ")?;
                let id_end = rest.find("  ")?;
                let id = rest[..id_end].trim();
                let after = rest[id_end..].trim_start();
                if id.is_empty()
                    || !id.as_bytes()[0].is_ascii_alphanumeric()
                    || !after.contains("  [")
                {
                    return None;
                }
                Some(id.to_owned())
            })
            .collect(),
        ("fx", ManagedChoiceKind::Models) => serde_json::from_str::<Value>(output).ok()
            .and_then(|json|json.get("models").and_then(Value::as_array).map(|rows|
                rows.iter().filter_map(|row|row.get("id").and_then(Value::as_str).map(|v|v.trim().to_owned())).collect()))
            .unwrap_or_default(),
        ("agy", ManagedChoiceKind::Personas) => output
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                if line.eq_ignore_ascii_case("available agents:") {
                    return None;
                }
                let id = line
                    .strip_prefix("* ")
                    .or_else(|| line.strip_prefix("- "))
                    .unwrap_or(line);
                Some(id.trim().to_owned())
            })
            .collect(),
        ("opencode" | "opencode2", ManagedChoiceKind::Personas) => output
            .lines()
            .filter_map(|line| {
                if !(line.contains("(primary)")
                    || line.contains("(subagent)")
                    || line.contains("(all)"))
                {
                    return None;
                }
                line.split_whitespace().next().map(str::to_owned)
            })
            .collect(),
        _ => Vec::new(),
    };
    let mut unique = Vec::new();
    for id in candidates {
        if allowed_id(&id) && !unique.iter().any(|existing| existing == &id) {
            unique.push(id);
            if unique.len() >= MAX_CHOICES {
                break;
            }
        }
    }
    unique
}

/// Probe only a previously discovered, locally verified installed CLI, with
/// fixed read-only arguments. Call from GPUI's background_spawn on an explicit
/// Refresh button click, never while rendering or automatically on startup.
pub fn discover_choices(
    agent: &InstalledAgentCli,
    kind: ManagedChoiceKind,
) -> io::Result<Vec<String>> {
    let args = discovery_arguments(&agent.id, kind).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "This adapter has no registered discovery command",
        )
    })?;
    if !executable_is_runnable(&agent.executable_path) {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Agent CLI not installed; rescan installed Agents",
        ));
    }
    let executable = agent.executable_path.to_string_lossy();
    let arguments: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    let mut child = windowless_shell_command(
        &executable,
        &arguments,
        None,
        std::env::var("PATH").ok().as_deref(),
    )
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .map_err(|_| io::Error::other("Agent discovery could not start"))?;
    let output = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Discovery stdout unavailable"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other("Discovery stderr unavailable"))?;
    let (output_tx,output_rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut buffer = Vec::new();
        let result = output.take(MAX_STDOUT_BYTES + 1).read_to_end(&mut buffer).map(|_|buffer);
        let _ = output_tx.send(result);
    });
    let (stderr_tx, stderr_rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut buffer = Vec::new();
        let result = stderr.take(MAX_STDOUT_BYTES + 1).read_to_end(&mut buffer).map(|_| buffer);
        let _ = stderr_tx.send(result);
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(exit)) => break Ok(exit),
            Ok(None) if started.elapsed() < DISCOVERY_TIMEOUT => {
                thread::sleep(Duration::from_millis(20))
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Agent discovery timed out",
                ));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(io::Error::other("Agent discovery process failed"));
            }
        }
    };
    // A timed-out Windows shell shim may have a child holding stdout open:
    // never block the UI waiting for the reader after a failed process wait.
    let status = status?;
    if !status.success() {
        return Err(io::Error::other("Agent discovery command failed"));
    }
    // A CLI can exit successfully while a child still holds the pipe open.
    // Bound the receive by the same deadline rather than joining indefinitely.
    let output = output_rx.recv_timeout(DISCOVERY_TIMEOUT.saturating_sub(started.elapsed()))
        .map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => io::Error::new(io::ErrorKind::TimedOut,"Agent discovery output timed out"),
            mpsc::RecvTimeoutError::Disconnected => io::Error::other("Discovery output reader failed"),
        })??;
    if output.len() as u64 > MAX_STDOUT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Agent discovery output too large",
        ));
    }
    let stdout_text = String::from_utf8_lossy(&output);
    let mut result = parse_discovered_choices(&agent.id, kind, &stdout_text);
    if result.is_empty() {
        if let Ok(Ok(stderr_bytes)) =
            stderr_rx.recv_timeout(DISCOVERY_TIMEOUT.saturating_sub(started.elapsed()).min(Duration::from_millis(250)))
        {
            if stderr_bytes.len() as u64 <= MAX_STDOUT_BYTES {
                result = parse_discovered_choices(&agent.id, kind, &String::from_utf8_lossy(&stderr_bytes));
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_discovery_commands_match_classic_and_never_enable_login_or_launch() {
        assert_eq!(
            discovery_arguments("devin", ManagedChoiceKind::Models),
            Some(&["models", "list"][..])
        );
        assert_eq!(
            parse_discovered_choices(
                "devin",
                ManagedChoiceKind::Models,
                "Available models:\n  claude-sonnet-4-5  Claude Sonnet 4.5  [default]\n  gpt-5.4  GPT-5.4  [reasoning]\n",
            ),
            vec!["claude-sonnet-4-5".to_string(), "gpt-5.4".to_string()]
        );
        assert_eq!(
            discovery_arguments("agy", ManagedChoiceKind::Models),
            Some(&["models"][..])
        );
        assert_eq!(
            discovery_arguments("agy", ManagedChoiceKind::Personas),
            Some(&["agents"][..])
        );
        assert_eq!(
            discovery_arguments("opencode", ManagedChoiceKind::Personas),
            Some(&["agent", "list"][..])
        );
        assert_eq!(
            discovery_arguments("codex", ManagedChoiceKind::Models),
            Some(&["debug", "models"][..])
        );
        assert!(discovery_arguments("claude", ManagedChoiceKind::Personas).is_none());
        assert!(discovery_arguments("arbitrary", ManagedChoiceKind::Models).is_none());
    }

    #[test]
    fn parse_managed_model_and_persona_lists_without_headers_duplicates_or_secrets() {
        assert_eq!(parse_discovered_choices("agy", ManagedChoiceKind::Models,
            "Available Models:\n- gemini-3-pro\n* claude-4.5-sonnet\n- gemini-3-pro\nbad thing\n"),
            ["gemini-3-pro", "claude-4.5-sonnet"]);
        assert_eq!(parse_discovered_choices("agy", ManagedChoiceKind::Models,
            "Fetching available models...\r\ngemini-4-neon-high\tGemini Neon (High)\r\nclaude-opus-5-5-low\tClaude Opus 5.5 (Low)\r\n"),
            ["gemini-4-neon-high", "claude-opus-5-5-low"]);
        assert_eq!(
            parse_discovered_choices(
                "agy",
                ManagedChoiceKind::Personas,
                "Available agents:\n- plan\n- reviewer\n- plan\n"
            ),
            ["plan", "reviewer"]
        );
        assert_eq!(
            parse_discovered_choices(
                "opencode",
                ManagedChoiceKind::Personas,
                "build (primary)\nreview (subagent)\nnot-a-persona\n"
            ),
            ["build", "review"]
        );
        assert_eq!(
            parse_discovered_choices(
                "opencode",
                ManagedChoiceKind::Models,
                "openai/gpt-5\nopenai/gpt-5\nanthropic/claude-sonnet\n"
            ),
            ["openai/gpt-5", "anthropic/claude-sonnet"]
        );
        assert_eq!(
            parse_discovered_choices(
                "cursor",
                ManagedChoiceKind::Models,
                "sonnet-4 - Sonnet 4 (default)\ngpt-5 - GPT 5\n"
            ),
            ["sonnet-4", "gpt-5"]
        );
        assert_eq!(
            parse_discovered_choices(
                "codex",
                ManagedChoiceKind::Models,
                r#"{"models":[{"slug":"gpt-5.6-sol","display_name":"Sol"},{"slug":"secret token","display_name":"Invalid"}]}"#
            ),
            ["gpt-5.6-sol"]
        );
    }

    #[test]
    fn pi_and_fx_model_discovery_matches_classic_and_rejects_malformed_rows() {
        assert_eq!(discovery_arguments("pi",ManagedChoiceKind::Models),Some(&["--list-models"][..]));
        assert_eq!(discovery_arguments("fx",ManagedChoiceKind::Models),Some(&["models","--json"][..]));
        assert_eq!(parse_discovered_choices("pi",ManagedChoiceKind::Models,
            "provider model context max-output thinking images\nopenai gpt-test 200K 32k yes no\nopenai gpt-test 200K 32k yes no\nother id 1.5M 10 yes yes\nnope bad nonsense 2 yes no\n-flag model 10 5 no no\n"),
            ["openai/gpt-test","other/id"]);
        assert_eq!(parse_discovered_choices("fx",ManagedChoiceKind::Models,
            r#"{"models":[{"id":"vendor/model@latest"},{"id":"vendor/model@latest"},{"id":"--unsafe"},{"id":"bad model"},{"id":null}]}"#),
            ["vendor/model@latest"]);
        assert!(parse_discovered_choices("fx",ManagedChoiceKind::Models,"not-json").is_empty());
    }

    /// Uses an entirely fake local Windows CLI. This tests the actual shim,
    /// hard-coded args, process pipes and parser without touching Provider auth.
    #[cfg(windows)]
    #[test]
    fn windows_mock_cli_models_and_personas_are_discovered_end_to_end() {
        let fixture = tempfile::tempdir().expect("disposable CLI fixture");
        let script = fixture.path().join("Mock Agent CLI.cmd");
        std::fs::write(
            &script,
            concat!(
                "@echo off\r\n",
                "if \"%~1\"==\"models\" (\r\n",
                "  echo openai/gpt-5\r\n",
                "  echo anthropic/claude-sonnet\r\n",
                "  exit /b 0\r\n",
                ")\r\n",
                "if \"%~1\"==\"agent\" if \"%~2\"==\"list\" (\r\n",
                "  echo build ^(primary^)\r\n",
                "  echo review ^(subagent^)\r\n",
                "  exit /b 0\r\n",
                ")\r\n",
                "exit /b 5\r\n",
            ),
        )
        .expect("write isolated fake read-only CLI");

        let fake = InstalledAgentCli {
            id: "opencode".into(),
            display_name: "Fake OpenCode".into(),
            executable_path: script,
        };
        assert_eq!(
            discover_choices(&fake, ManagedChoiceKind::Models).unwrap(),
            ["openai/gpt-5", "anthropic/claude-sonnet"]
        );
        assert_eq!(
            discover_choices(&fake, ManagedChoiceKind::Personas).unwrap(),
            ["build", "review"]
        );
    }

    #[test]
    fn unsupported_agent_or_missing_executable_never_starts_discovery() {
        let agent = InstalledAgentCli {
            id: "not-supported".into(),
            display_name: "Other".into(),
            executable_path: "missing-provider-cli.exe".into(),
        };
        assert_eq!(
            discover_choices(&agent, ManagedChoiceKind::Models)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Unsupported
        );
        let missing = InstalledAgentCli {
            id: "agy".into(),
            ..agent
        };
        assert_eq!(
            discover_choices(&missing, ManagedChoiceKind::Models)
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
    }
}
