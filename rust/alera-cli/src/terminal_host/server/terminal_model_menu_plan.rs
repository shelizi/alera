//! Pure capability table, switch-step planner and composer input guard for the
//! user's Agent Terminal model menu.
//!
//! Unlike the lead tool (`agent_model_switch_plan.rs`), user-initiated switches
//! may use CLI commands that also update persistent user defaults, provided the
//! UI explicitly warns the user before sending.
use super::agent_key_screen::{classify_screen, render_terminal_screen, ScreenDecision};
use super::first_agent_message::check_idle_prompt;
use super::quota_screen::raw_has_quota_menu;
use super::terminal_model_choices::level_of;
use super::terminal_model_picker::open_picker;
use super::terminal_model_picker_steps::PickerTarget;
use alera_core::agent_descriptor::{agent_descriptor, canonical_agent_id};
use alera_core::managed_agent_launch::{launch_efforts, valid_launch_model};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UserSwitchSupport {
    pub model: bool,
    pub effort: bool,
    pub method: &'static str,
    pub persists_defaults: bool,
    pub reads_back: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
}

const CLAUDE_EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];
const GROK_EFFORTS: &[&str] = &["low", "medium", "high", "xhigh"];
const AGY_EFFORTS: &[&str] = &["low", "medium", "high", "xhigh"];
const CODEX_EFFORTS: &[&str] = &["low", "medium", "high", "xhigh"];

/// Support table verified against installed CLI `--help` outputs and docs.
pub(super) fn user_terminal_model_support(agent_type: &str) -> UserSwitchSupport {
    let canonical = canonical_agent_id(agent_type).unwrap_or(agent_type);
    match canonical {
        "claude" => UserSwitchSupport {
            model: true,
            effort: true,
            method: "slashCommand",
            persists_defaults: true,
            reads_back: true,
            reason: None,
        },
        "grok" => UserSwitchSupport {
            model: true,
            effort: true,
            method: "slashCommand",
            persists_defaults: true,
            reads_back: false,
            reason: None,
        },
        "agy" => UserSwitchSupport {
            model: true,
            effort: true,
            method: "pickerMenu",
            persists_defaults: true,
            reads_back: false,
            reason: None,
        },
        "codex" => UserSwitchSupport {
            model: true,
            effort: true,
            method: "pickerMenu",
            persists_defaults: true,
            reads_back: true,
            reason: None,
        },
        "copilot" => UserSwitchSupport {
            model: true,
            effort: false,
            method: "slashCommand",
            persists_defaults: false,
            reads_back: true,
            reason: Some(
                "Copilot CLI does not expose a verified in-session thinking level command.",
            ),
        },
        "pi" => UserSwitchSupport {
            model: true,
            effort: true,
            method: "slashCommand",
            persists_defaults: false,
            reads_back: false,
            reason: None,
        },
        "devin" => UserSwitchSupport {
            model: true,
            effort: true,
            method: "pickerMenu",
            // Enter in its menu also saves the choice for new conversations.
            persists_defaults: true,
            reads_back: false,
            reason: None,
        },
        "cursor" => UserSwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            persists_defaults: false,
            reads_back: false,
            reason: Some("Cursor Agent in-session /model switching is not verified as reliable."),
        },
        "amp" => UserSwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            persists_defaults: false,
            reads_back: false,
            reason: Some("Amp only offers a Ctrl+S interactive model selector."),
        },
        "fx" => UserSwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            persists_defaults: false,
            reads_back: false,
            reason: Some("fx in-session /model picker layout is not verified."),
        },
        "opencode" | "opencode2" => UserSwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            persists_defaults: false,
            reads_back: false,
            reason: Some("OpenCode TUI picker layout is not verified for automated selection."),
        },
        "vibe" => UserSwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            persists_defaults: false,
            reads_back: false,
            reason: Some(
                "Mistral Vibe /model picker layout is not verified for automated selection.",
            ),
        },
        _ => UserSwitchSupport {
            model: false,
            effort: false,
            method: "unsupported",
            persists_defaults: false,
            reads_back: false,
            reason: Some("Live model switching is not supported for this Agent."),
        },
    }
}

pub(super) fn user_allowed_efforts(agent_type: &str) -> &'static [&'static str] {
    let canonical = canonical_agent_id(agent_type).unwrap_or(agent_type);
    match canonical {
        "claude" => CLAUDE_EFFORTS,
        "grok" => GROK_EFFORTS,
        "agy" => AGY_EFFORTS,
        "codex" => CODEX_EFFORTS,
        "pi" => launch_efforts("pi"),
        _ => &[],
    }
}

/// Their only way to switch is a menu that is drawn on the screen.
pub(super) fn uses_picker(agent_type: &str) -> bool {
    user_terminal_model_support(agent_type).method == "pickerMenu"
}

pub(super) fn agent_display_name(agent_type: &str) -> &str {
    agent_descriptor(agent_type).map_or(agent_type, |d| d.display_name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum UserSwitchStep {
    SlashCommand(String),
    Picker {
        open_command: String,
        target: PickerTarget,
    },
}

pub(super) fn validate_user_model_id(agent_type: &str, model: &str) -> Result<(), String> {
    if !valid_launch_model(model) {
        return Err(format!(
            "This is not a valid model identifier for {}.",
            agent_display_name(agent_type)
        ));
    }
    Ok(())
}

pub(super) fn validate_user_effort(agent_type: &str, effort: &str) -> Result<(), String> {
    // Which levels a model has is only known in the menu itself.
    if uses_picker(agent_type) && level_of(effort) == Some(effort) {
        return Ok(());
    }
    let allowed = user_allowed_efforts(agent_type);
    let name = agent_display_name(agent_type);
    if allowed.is_empty() {
        return Err(format!(
            "{name} does not support in-session thinking level switching."
        ));
    }
    if !allowed.contains(&effort) {
        return Err(format!(
            "{name} does not support thinking level {effort}. Available: {}.",
            allowed.join(", ")
        ));
    }
    Ok(())
}

pub(super) fn user_switch_steps(
    agent_type: &str,
    model: Option<(&str, Option<&str>)>,
    effort: Option<&str>,
) -> Vec<UserSwitchStep> {
    let canonical = canonical_agent_id(agent_type).unwrap_or(agent_type);
    if uses_picker(canonical) {
        // One pass through the menu sets both, and only then it is confirmed.
        return vec![UserSwitchStep::Picker {
            open_command: "/model".to_owned(),
            target: PickerTarget {
                model: model.map(|(id, name)| (id.to_owned(), name.unwrap_or(id).to_owned())),
                effort: effort.map(str::to_owned),
                ..PickerTarget::default()
            },
        }];
    }
    let mut steps = Vec::new();
    if let Some((model_id, _)) = model {
        match canonical {
            "claude" | "grok" | "pi" => {
                steps.push(UserSwitchStep::SlashCommand(format!("/model {model_id}")));
            }
            "copilot" => {
                steps.push(UserSwitchStep::SlashCommand(format!(
                    "/model --session {model_id}"
                )));
            }
            _ => {}
        }
    }
    if let Some(level) = effort {
        match canonical {
            "claude" | "grok" => {
                steps.push(UserSwitchStep::SlashCommand(format!("/effort {level}")));
            }
            "pi" => {
                steps.push(UserSwitchStep::SlashCommand(format!("/thinking {level}")));
            }
            _ => {}
        }
    }
    steps
}

const KNOWN_PLACEHOLDERS: &[&str] = &[
    "ask codex to do anything",
    "type a message",
    "write a message",
    "send a message",
    "type /help",
    "try \"",
    "ask anything",
    "enter a prompt",
    "ask devin to",
];

fn extract_prompt_text(line: &str) -> Option<&str> {
    // A box around the input, like the one of Grok, may begin in any column.
    let inner = line.trim();
    let inner = inner.strip_prefix('│').unwrap_or(inner);
    let inner = inner.strip_suffix('│').unwrap_or(inner).trim();
    // Devin has a mark of its own.
    for marker in ["❯", "›", ">", "❭"] {
        if let Some(rest) = inner.strip_prefix(marker) {
            // Require whitespace after marker (or end of line) so HTML/quotes
            // are not mistaken for a composer prompt.
            if rest.is_empty() {
                return Some("");
            }
            if rest.starts_with(char::is_whitespace) {
                return Some(rest.trim());
            }
        }
    }
    None
}

/// Whether the line with the cursor holds text of the user, which a model
/// switch must not overwrite. None when no input is seen there, which never
/// means that it is empty.
pub(super) fn composer_has_user_text(raw: &[u8], (cols, rows): (u16, u16)) -> Option<bool> {
    if cols == 0 || rows == 0 || usize::from(cols) * usize::from(rows) > 128 * 1024 {
        return None;
    }
    let mut parser = vt100::Parser::new(rows, cols, 0);
    parser.process(raw);
    let screen = parser.screen();
    let (cursor_row, _) = screen.cursor_position();
    let line = screen.rows(0, cols).nth(usize::from(cursor_row))?;
    let content = extract_prompt_text(&line)?;
    if content.is_empty() {
        return Some(false);
    }
    let lower = content.to_ascii_lowercase();
    Some(!KNOWN_PLACEHOLDERS.iter().any(|p| lower.starts_with(p)))
}

/// Why nothing may be typed because the Host cannot tell what the input holds.
pub(super) const INPUT_UNKNOWN: &str = "inputUnknown";

/// Why this screen does not let a switch command be typed now.
pub(super) fn input_wait_reason(agent: &str, raw: &[u8], dims: (u16, u16)) -> Option<&'static str> {
    // This looks only at the input, so earlier messages cannot hold it up.
    let text = String::from_utf8_lossy(raw);
    if check_idle_prompt(agent, &text, dims).is_ok() {
        return None;
    }
    if screen_block_reason(raw, dims).is_some() {
        return Some("blockedScreen");
    }
    match composer_has_user_text(raw, dims) {
        Some(true) => Some("inputNotEmpty"),
        // Devin also shows an empty input while it is not ready.
        Some(false) if agent != "devin" => None,
        _ => Some(INPUT_UNKNOWN),
    }
}

/// Returns a blocking reason when the screen must not receive commands or Enter.
pub(super) fn screen_block_reason(raw: &[u8], dims: (u16, u16)) -> Option<&'static str> {
    let rendered = render_terminal_screen(0, raw, dims).ok();
    if rendered
        .as_ref()
        .is_some_and(|screen| open_picker(&screen.raw_lines).is_some())
    {
        return None;
    }
    let text = String::from_utf8_lossy(raw);
    if raw_has_quota_menu(&text, dims) {
        return Some("quotaMenu");
    }
    let rendered = rendered?;
    match classify_screen(&rendered, &[]) {
        ScreenDecision::AllowedMenu => None,
        ScreenDecision::DismissOnly { .. } => Some("quotaMenu"),
        ScreenDecision::Blocked { classification, .. } => Some(classification),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_support_matches_installed_cli_contracts() {
        let claude = user_terminal_model_support("claude");
        assert!(claude.model && claude.effort && claude.persists_defaults && claude.reads_back);
        assert!(user_allowed_efforts("claude").contains(&"high"));

        let grok = user_terminal_model_support("grok");
        assert!(grok.model && grok.effort && grok.persists_defaults);

        let agy = user_terminal_model_support("agy");
        assert!(agy.model && agy.effort && agy.method == "pickerMenu" && agy.persists_defaults);

        let codex = user_terminal_model_support("codex");
        assert!(codex.model && codex.effort && codex.method == "pickerMenu" && codex.reads_back);

        let copilot = user_terminal_model_support("copilot");
        assert!(copilot.model && !copilot.effort && !copilot.persists_defaults);

        let devin = user_terminal_model_support("devin");
        assert!(devin.model && devin.effort && devin.persists_defaults);
        assert!(validate_user_effort("devin", "max").is_ok());
        assert!(validate_user_effort("agy", "huge").is_err());

        let cursor = user_terminal_model_support("cursor");
        assert!(!cursor.model && !cursor.effort && cursor.method == "unsupported");
    }

    #[test]
    fn composer_guard_allows_empty_or_placeholder_and_blocks_typed_text() {
        let empty = b"\x1b[2J\x1b[20;1H> \x1b[20;3H";
        assert_eq!(composer_has_user_text(empty, (80, 24)), Some(false));

        let placeholder = b"\x1b[2J\x1b[20;1H\xe2\x80\xba Ask Codex to do anything\x1b[20;3H";
        assert_eq!(composer_has_user_text(placeholder, (80, 24)), Some(false));

        let typed = b"\x1b[2J\x1b[20;1H> fix the failing test\x1b[20;23H";
        assert_eq!(composer_has_user_text(typed, (80, 24)), Some(true));
    }

    /// Recorded idle screens, with the Agent they are from.
    const IDLE: [(&str, &[u8]); 6] = [
        (
            "devin",
            include_bytes!("first_message_samples/devin-idle.ansi"),
        ),
        ("grok", include_bytes!("first_message_samples/grok-1.ansi")),
        (
            "claude",
            include_bytes!("first_message_samples/claude-idle.ansi"),
        ),
        (
            "codex",
            include_bytes!("first_message_samples/codex-3.ansi"),
        ),
        ("agy", include_bytes!("first_message_samples/agy-idle.ansi")),
        (
            "copilot",
            include_bytes!("first_message_samples/copilot-idle.ansi"),
        ),
    ];

    #[test]
    fn a_recorded_idle_screen_can_be_switched() {
        for (agent, idle) in IDLE {
            assert_eq!(input_wait_reason(agent, idle, (80, 24)), None, "{agent}");
        }
    }

    /// No screen with a draft was recorded, so text is typed into the recorded
    /// idle screens. That of Grok wraps at this size, so its text is placed
    /// inside the box.
    #[test]
    fn a_draft_on_a_recorded_screen_is_not_typed_over() {
        for (agent, idle) in IDLE {
            let typed: &[u8] = match agent {
                "grok" => b"\x1b[m\x1b[16;68Hhalf typed\x1b[20;17H",
                _ => b"\x1b[mhalf typed",
            };
            let draft = [idle, typed].concat();
            assert!(
                input_wait_reason(agent, &draft, (80, 24)).is_some(),
                "{agent}"
            );
            if agent != "grok" {
                let holds = composer_has_user_text(&draft, (80, 24));
                assert_eq!(holds, Some(true), "{agent}");
            }
        }
    }

    #[test]
    fn a_box_that_begins_further_right_is_read() {
        let screen =
            |typed: &str| format!("\x1b[2J\x1b[10;5H│ > {typed:<20}│\x1b[10;9H").into_bytes();
        assert_eq!(composer_has_user_text(&screen(""), (80, 24)), Some(false));
        assert_eq!(
            composer_has_user_text(&screen("half typed"), (80, 24)),
            Some(true)
        );
    }

    #[test]
    fn an_input_that_is_not_seen_is_not_taken_for_empty() {
        let idle = IDLE[2].1;
        for (raw, dims) in [(idle, (0, 24)), (&b"\x1b[2J\x1b[1;1HWorking"[..], (80, 24))] {
            assert_eq!(composer_has_user_text(raw, dims), None);
            assert_eq!(input_wait_reason("claude", raw, dims), Some(INPUT_UNKNOWN));
        }
        let loading = include_bytes!("first_message_samples/devin-loading.ansi");
        assert_eq!(
            input_wait_reason("devin", loading, (80, 24)),
            Some(INPUT_UNKNOWN)
        );
    }
}
