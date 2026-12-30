//! Pure capability table, switch-step planner, composer input guard, and
//! interactive picker-menu matcher for the user's Agent Terminal model menu.
//!
//! Unlike the lead tool (`agent_model_switch_plan.rs`), user-initiated switches
//! may use CLI commands that also update persistent user defaults, provided the
//! UI explicitly warns the user before sending.
use super::agent_key_screen::{classify_screen, render_terminal_screen, ScreenDecision};
use super::quota_screen::raw_has_quota_menu;
use alera_core::agent_descriptor::{agent_descriptor, canonical_agent_id};
use alera_core::managed_agent_launch::{launch_efforts, valid_launch_model};
use serde::Serialize;

const MAX_PICKER_MOVES: usize = 30;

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
const AGY_EFFORTS: &[&str] = &["none", "low", "medium", "high", "xhigh", "max"];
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
            method: "hybrid",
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
            reason: Some("Copilot CLI does not expose a verified in-session thinking level command."),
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
            model: false,
            effort: false,
            method: "unsupported",
            persists_defaults: false,
            reads_back: false,
            reason: Some("Devin CLI cannot be verified for reliable in-session switching without altering config.json."),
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
            reason: Some("Mistral Vibe /model picker layout is not verified for automated selection."),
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

pub(super) fn agent_display_name(agent_type: &str) -> &str {
    agent_descriptor(agent_type).map_or(agent_type, |d| d.display_name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum UserSwitchStep {
    SlashCommand(String),
    Picker {
        open_command: String,
        target_id: String,
        target_name: Option<String>,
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
    let mut steps = Vec::new();
    if let Some((model_id, model_name)) = model {
        match canonical {
            "claude" | "grok" | "pi" => {
                steps.push(UserSwitchStep::SlashCommand(format!("/model {model_id}")));
            }
            "copilot" => {
                steps.push(UserSwitchStep::SlashCommand(format!(
                    "/model --session {model_id}"
                )));
            }
            "codex" | "agy" => {
                steps.push(UserSwitchStep::Picker {
                    open_command: "/model".to_owned(),
                    target_id: model_id.to_owned(),
                    target_name: model_name.map(str::to_owned),
                });
            }
            _ => {}
        }
    }
    if let Some(level) = effort {
        match canonical {
            "claude" | "grok" | "agy" => {
                steps.push(UserSwitchStep::SlashCommand(format!("/effort {level}")));
            }
            "pi" => {
                steps.push(UserSwitchStep::SlashCommand(format!("/thinking {level}")));
            }
            "codex" => {
                steps.push(UserSwitchStep::Picker {
                    open_command: "/model".to_owned(),
                    target_id: level.to_owned(),
                    target_name: None,
                });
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
];

fn extract_prompt_text(line: &str) -> Option<&str> {
    let trimmed = line.trim_end();
    // Strip outer box border if present.
    let inner = trimmed
        .strip_prefix('│')
        .unwrap_or(trimmed)
        .strip_suffix('│')
        .unwrap_or_else(|| trimmed.strip_prefix('│').unwrap_or(trimmed))
        .trim_start();
    for marker in ["❯", "›", ">"] {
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

/// Returns `true` when the visible prompt line holds user-typed text that must
/// not be overwritten by a model switch command.
pub(super) fn composer_has_user_text(raw: &[u8], (cols, rows): (u16, u16)) -> bool {
    if cols == 0 || rows == 0 || usize::from(cols) * usize::from(rows) > 128 * 1024 {
        return false;
    }
    let mut parser = vt100::Parser::new(rows, cols, 0);
    parser.process(raw);
    let screen = parser.screen();
    let (cursor_row, _) = screen.cursor_position();
    let row_idx = usize::from(cursor_row);
    let Some(line) = screen.rows(0, cols).nth(row_idx) else {
        return false;
    };
    let Some(content) = extract_prompt_text(&line) else {
        return false;
    };
    if content.is_empty() {
        return false;
    }
    let lower = content.to_ascii_lowercase();
    !KNOWN_PLACEHOLDERS.iter().any(|p| lower.starts_with(p))
}

/// Returns a blocking reason when the screen must not receive commands or Enter.
pub(super) fn screen_block_reason(raw: &[u8], dims: (u16, u16)) -> Option<&'static str> {
    let text = String::from_utf8_lossy(raw);
    if raw_has_quota_menu(&text, dims) {
        return Some("quotaMenu");
    }
    let rendered = render_terminal_screen(0, raw, dims).ok()?;
    match classify_screen(&rendered, &[]) {
        ScreenDecision::AllowedMenu => None,
        ScreenDecision::DismissOnly { .. } => Some("quotaMenu"),
        ScreenDecision::Blocked { classification, .. } => Some(classification),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PickerState {
    NotOpen,
    Move { down: bool },
    ConfirmReady,
    Mismatch { reason: String },
    Blocked { reason: &'static str },
}

const SELECTION_MARKERS: &[&str] = &["›", "❯", ">", "▸", "→", "●"];

fn parse_picker_row(line: &str) -> Option<(bool, String)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    for marker in SELECTION_MARKERS {
        if let Some(rest) = trimmed.strip_prefix(marker) {
            if rest.starts_with(char::is_whitespace) {
                let body = rest.trim();
                if !body.is_empty() {
                    return Some((true, strip_row_decoration(body)));
                }
            }
        }
    }
    // Indented or numbered unselected menu rows.
    let leading_ws = line.starts_with("  ") || line.starts_with('\t');
    let numbered = trimmed
        .split_once('.')
        .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    if leading_ws || numbered {
        return Some((false, strip_row_decoration(trimmed)));
    }
    None
}

fn strip_row_decoration(text: &str) -> String {
    let mut cleaned = text.trim();
    if let Some((num, rest)) = cleaned.split_once('.') {
        if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
            cleaned = rest.trim();
        }
    }
    for suffix in ["(current)", "(default)", "(selected)", "✓", "*"] {
        if let Some(stem) = cleaned.strip_suffix(suffix) {
            cleaned = stem.trim();
        }
    }
    cleaned.to_ascii_lowercase()
}

fn row_matches_target(row_norm: &str, target_id: &str, target_name: Option<&str>) -> bool {
    let id_norm = target_id.trim().to_ascii_lowercase();
    let name_norm = target_name.map(|s| s.trim().to_ascii_lowercase());
    let first_token = row_norm.split_whitespace().next().unwrap_or("");
    let before_dash = row_norm
        .split_once(" - ")
        .or_else(|| row_norm.split_once(" \u{2014} "))
        .or_else(|| row_norm.split_once(" · "))
        .map(|(left, _)| left.trim())
        .unwrap_or(row_norm);
    row_norm == id_norm
        || first_token == id_norm
        || before_dash == id_norm
        || name_norm
            .as_deref()
            .is_some_and(|name| row_norm == name || before_dash == name)
}

/// Inspects a rendered picker screen and authorizes `Enter` only when exactly
/// one selectable row matches the target and carries the active cursor marker.
pub(super) fn inspect_picker_screen(
    raw: &[u8],
    dims: (u16, u16),
    target_id: &str,
    target_name: Option<&str>,
    moves_taken: usize,
) -> PickerState {
    if let Some(reason) = screen_block_reason(raw, dims) {
        return PickerState::Blocked { reason };
    }
    let Ok(rendered) = render_terminal_screen(0, raw, dims) else {
        return PickerState::Mismatch {
            reason: "Terminal dimensions are unavailable.".to_owned(),
        };
    };
    let mut rows: Vec<(bool, String)> = Vec::new();
    for line in &rendered.raw_lines {
        if let Some(row) = parse_picker_row(line) {
            rows.push(row);
        }
    }
    if rows.len() < 2 {
        return PickerState::NotOpen;
    }
    let selected: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, (sel, _))| (*sel).then_some(i))
        .collect();
    if selected.len() != 1 {
        return PickerState::Mismatch {
            reason: "Could not verify which picker item is highlighted.".to_owned(),
        };
    }
    let matches: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, (_, body))| row_matches_target(body, target_id, target_name).then_some(i))
        .collect();
    let target_idx = match matches.as_slice() {
        [idx] => *idx,
        [] => {
            return PickerState::Mismatch {
                reason: format!("Target '{target_id}' was not found in the picker menu."),
            };
        }
        _ => {
            return PickerState::Mismatch {
                reason: format!("Multiple picker rows matched '{target_id}'; refusing to choose."),
            };
        }
    };
    let selected_idx = selected[0];
    if selected_idx == target_idx {
        return PickerState::ConfirmReady;
    }
    if moves_taken >= MAX_PICKER_MOVES {
        return PickerState::Mismatch {
            reason: "Picker navigation limit reached before matching target.".to_owned(),
        };
    }
    PickerState::Move {
        down: target_idx > selected_idx,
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
        assert!(agy.model && agy.effort && agy.method == "hybrid" && agy.persists_defaults);

        let codex = user_terminal_model_support("codex");
        assert!(codex.model && codex.effort && codex.method == "pickerMenu" && codex.reads_back);

        let copilot = user_terminal_model_support("copilot");
        assert!(copilot.model && !copilot.effort && !copilot.persists_defaults);

        let devin = user_terminal_model_support("devin");
        assert!(!devin.model && !devin.effort && devin.method == "unsupported");
        assert!(devin.reason.unwrap().contains("config.json"));
    }

    #[test]
    fn composer_guard_allows_empty_or_placeholder_and_blocks_typed_text() {
        let empty = b"\x1b[2J\x1b[20;1H> \x1b[20;3H";
        assert!(!composer_has_user_text(empty, (80, 24)));

        let placeholder = b"\x1b[2J\x1b[20;1H\xe2\x80\xba Ask Codex to do anything\x1b[20;3H";
        assert!(!composer_has_user_text(placeholder, (80, 24)));

        let typed = b"\x1b[2J\x1b[20;1H> fix the failing test\x1b[20;23H";
        assert!(composer_has_user_text(typed, (80, 24)));
    }

    #[test]
    fn picker_matcher_moves_confirms_only_exact_highlight_and_blocks_unsafe_menus() {
        let screen =
            b"\x1b[2J\x1b[1;1HSelect model\r\n> gpt-5.1\r\n  gpt-5.2 (default)\r\n  o3-mini\r\n";
        assert_eq!(
            inspect_picker_screen(screen, (80, 24), "gpt-5.2", None, 0),
            PickerState::Move { down: true }
        );
        let on_target =
            b"\x1b[2J\x1b[1;1HSelect model\r\n  gpt-5.1\r\n> gpt-5.2 (default)\r\n  o3-mini\r\n";
        assert_eq!(
            inspect_picker_screen(on_target, (80, 24), "gpt-5.2", None, 1),
            PickerState::ConfirmReady
        );
        assert!(matches!(
            inspect_picker_screen(on_target, (80, 24), "missing-model", None, 1),
            PickerState::Mismatch { .. }
        ));
        let quota = b"\x1b[2J\x1b[1;1HYou've reached your quota limit.\r\n> Upgrade to AI Ultra\r\n  Exit\r\n";
        assert!(matches!(
            inspect_picker_screen(quota, (80, 24), "Upgrade to AI Ultra", None, 0),
            PickerState::Blocked {
                reason: "quotaMenu"
            }
        ));
        let by_name =
            b"\x1b[2J\x1b[1;1HSelect model\r\n  Gemini Carbon (Low)\r\n> Gemini Neon (High)\r\n";
        assert_eq!(
            inspect_picker_screen(
                by_name,
                (80, 24),
                "gemini-4-neon-high",
                Some("Gemini Neon (High)"),
                0
            ),
            PickerState::ConfirmReady
        );
    }
}
