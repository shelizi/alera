//! Pure capability table, command formatting, ACP option helpers, and
//! transcript model parsing for live model/effort reading and switching.
use alera_core::agent_descriptor::{agent_descriptor, canonical_agent_id};
use alera_core::managed_agent_launch::{launch_efforts, valid_launch_model};
use alera_core::management_acp::ManagementConfigOption;
use serde::Serialize;
use serde_json::{json, Value};

const MAX_LISTED_OPTIONS: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SwitchSupport {
    pub model: bool,
    pub effort: bool,
    pub method: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    pub reads_back: bool,
}

/// Verified per-agent support for switching an already running Terminal session
/// without arrow-key menus or changing persistent user defaults/profiles.
pub(super) fn terminal_switch_support(agent_type: &str) -> SwitchSupport {
    let canonical = canonical_agent_id(agent_type).unwrap_or(agent_type);
    match canonical {
        "copilot" => SwitchSupport {
            model: true,
            effort: false,
            method: "terminalSlashCommand",
            reason: Some(
                "Copilot CLI /model --session <id> changes only the current session without touching saved settings (docs: cli-command-reference.md). Effort has no verified session-only slash command; restart to change effort.",
            ),
            reads_back: true,
        },
        "devin" => SwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            reason: Some(
                "Devin CLI docs (models.md, commands.md, config-file.md) do not confirm that /model <name> leaves config.json unchanged. Restart to switch.",
            ),
            reads_back: false,
        },
        "pi" => SwitchSupport {
            model: true,
            effort: true,
            method: "terminalSlashCommand",
            reason: Some(
                "Pi /model <provider/id> and /thinking <level> pass persist: false (interactive-mode.ts, docs/models.md) and do not change settings.json defaults.",
            ),
            reads_back: false,
        },
        "claude" => SwitchSupport {
            model: false,
            effort: true,
            method: "terminalSlashCommand",
            reason: Some(
                "Claude Code /model and /effort low|medium|high|xhigh save to user defaults (code.claude.com/docs/en/model-config.md). Only /effort max is session-only (unless CLAUDE_CODE_EFFORT_LEVEL is set); restart to switch model or other effort levels.",
            ),
            reads_back: false,
        },
        "codex" => SwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            reason: Some(
                "Codex CLI /model is picker-only without inline arguments in 0.17.x. Restart to switch model or effort.",
            ),
            reads_back: false,
        },
        "grok" => SwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            reason: Some(
                "Grok Build /model and /effort persist to ~/.grok/config.toml instead of staying session-only. Restart to switch.",
            ),
            reads_back: false,
        },
        "agy" => SwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            reason: Some(
                "Antigravity /effort persists to user defaults and /model opens an interactive selector. Restart to switch.",
            ),
            reads_back: false,
        },
        "cursor" => SwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            reason: Some(
                "Cursor Agent /model filter behavior is not verified as menu-free and session-only. Restart to switch.",
            ),
            reads_back: false,
        },
        "amp" => SwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            reason: Some(
                "Amp only offers an interactive Ctrl+S model selector. Restart to switch.",
            ),
            reads_back: false,
        },
        "fx" => SwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            reason: Some(
                "fx only offers an interactive /model picker and saves selection per provider. Restart to switch.",
            ),
            reads_back: false,
        },
        "opencode" | "opencode2" => SwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            reason: Some(
                "OpenCode TUI only offers an interactive /models picker (the HTTP API requires opencode serve). Restart to switch.",
            ),
            reads_back: false,
        },
        "vibe" => SwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            reason: Some(
                "Mistral Vibe only offers an interactive /model picker. Restart to switch.",
            ),
            reads_back: false,
        },
        _ => SwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            reason: Some(
                "Live model switching is not supported for this Agent in a Terminal. Restart to switch.",
            ),
            reads_back: false,
        },
    }
}

pub(super) fn display_name(agent_type: &str) -> &str {
    agent_descriptor(agent_type).map_or(agent_type, |d| d.display_name)
}

const CLAUDE_SESSION_ONLY_EFFORTS: &[&str] = &["max"];

/// Only thinking levels verified not to overwrite persistent user defaults.
pub(super) fn allowed_terminal_efforts(agent_type: &str) -> &'static [&'static str] {
    let canonical = canonical_agent_id(agent_type).unwrap_or(agent_type);
    match canonical {
        "claude" => CLAUDE_SESSION_ONLY_EFFORTS,
        "pi" => launch_efforts("pi"),
        _ => &[],
    }
}

pub(super) fn terminal_switch_commands(
    agent_type: &str,
    model: Option<&str>,
    effort: Option<&str>,
) -> Vec<String> {
    let canonical = canonical_agent_id(agent_type).unwrap_or(agent_type);
    let mut commands = Vec::new();
    if let Some(model) = model {
        match canonical {
            "copilot" => commands.push(format!("/model --session {model}")),
            "pi" => commands.push(format!("/model {model}")),
            _ => {}
        }
    }
    if let Some(effort) = effort {
        match canonical {
            "pi" => commands.push(format!("/thinking {effort}")),
            "claude" if CLAUDE_SESSION_ONLY_EFFORTS.contains(&effort) => {
                commands.push(format!("/effort {effort}"));
            }
            _ => {}
        }
    }
    commands
}

pub(super) fn acp_model_option(
    options: &[ManagementConfigOption],
) -> Option<&ManagementConfigOption> {
    options
        .iter()
        .find(|option| option.category == "model" || option.id == "model")
}

pub(super) fn acp_effort_option(
    options: &[ManagementConfigOption],
) -> Option<&ManagementConfigOption> {
    options
        .iter()
        .find(|option| option.category == "thought_level" || option.id == "effort")
}

pub(super) fn format_option_values(option: &ManagementConfigOption) -> String {
    let values: Vec<&str> = option.options.iter().map(|c| c.value.as_str()).collect();
    if values.len() > MAX_LISTED_OPTIONS {
        format!(
            "{} and {} more",
            values[..MAX_LISTED_OPTIONS].join(", "),
            values.len() - MAX_LISTED_OPTIONS
        )
    } else {
        values.join(", ")
    }
}

pub(super) fn validate_terminal_effort(agent_type: &str, effort: &str) -> Result<(), String> {
    let canonical = canonical_agent_id(agent_type).unwrap_or(agent_type);
    let allowed = allowed_terminal_efforts(canonical);
    let name = display_name(agent_type);
    if allowed.is_empty() {
        return Err(format!("{name} does not support live session-only thinking level switching; restart to switch."));
    }
    if !allowed.contains(&effort) {
        if canonical == "claude" {
            return Err(format!(
                "{name} /effort {effort} saves to user defaults in an interactive session (only max is session-only). Restart to switch to {effort}, or use max."
            ));
        }
        return Err(format!(
            "{name} does not support thinking level {effort}. It offers: {}.",
            allowed.join(", ")
        ));
    }
    Ok(())
}

pub(super) fn validate_terminal_model_id(agent_type: &str, model: &str) -> Result<(), String> {
    let name = display_name(agent_type);
    if !valid_launch_model(model) {
        return Err(format!("This is not a valid model identifier for {name}."));
    }
    Ok(())
}

pub(super) fn acp_options_view(options: &[ManagementConfigOption]) -> Value {
    let model_opt = acp_model_option(options);
    let effort_opt = acp_effort_option(options);
    let choices = |opt: Option<&ManagementConfigOption>| {
        opt.map(|o| {
            o.options
                .iter()
                .map(|c| json!({"id": c.value, "name": c.name}))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
    };
    json!({
        "models": choices(model_opt),
        "complete": model_opt.is_some(),
        "efforts": effort_opt.map(|o| o.options.iter().map(|c| c.value.as_str()).collect::<Vec<_>>()).unwrap_or_default(),
        "configOptions": options,
    })
}

/// Scans a bounded tail of a verified Claude or Codex JSONL transcript for the
/// latest recorded model and thinking effort.
pub(super) fn parse_transcript_model(
    agent_type: &str,
    native: &str,
    bytes: &[u8],
    truncated_head: bool,
) -> (Option<String>, Option<String>) {
    let mut lines = bytes.split(|byte| *byte == b'\n');
    if truncated_head {
        lines.next();
    }
    match agent_type {
        "claude" => {
            for line in lines.rev() {
                let Ok(entry) = serde_json::from_slice::<Value>(line) else {
                    continue;
                };
                if entry["type"] == "assistant"
                    && entry["sessionId"] == native
                    && entry["isSidechain"] != true
                {
                    let model = entry["message"]["model"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && *s != "<synthetic>");
                    if let Some(model) = model {
                        return (Some(model.to_owned()), None);
                    }
                }
            }
            (None, None)
        }
        "codex" => {
            for line in lines.rev() {
                let Ok(entry) = serde_json::from_slice::<Value>(line) else {
                    continue;
                };
                if entry["type"] == "turn_context" {
                    let model = entry["payload"]["model"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                    let effort = entry["payload"]["effort"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                    if model.is_some() || effort.is_some() {
                        return (model, effort);
                    }
                }
            }
            (None, None)
        }
        _ => (None, None),
    }
}

pub(super) fn format_switch_notice(
    title: &str,
    model: Option<&str>,
    effort: Option<&str>,
    outcome: &str,
) -> String {
    let mut parts = Vec::new();
    if let Some(model) = model {
        parts.push(format!("model {model}"));
    }
    if let Some(effort) = effort {
        parts.push(format!("effort {effort}"));
    }
    format!(
        "Model change for {title}: {} ({outcome}).",
        parts.join(", ")
    )
}
