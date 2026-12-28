//! Managed Agent Profile options: the launch preview, risk rules, option
//! names and saved values Classic shows, read from the shared descriptors.
use alera_core::agent_descriptor::{
    AgentDescriptor, AgentLaunchRule, AgentLaunchRuleKind, AgentModelOverride, AgentRiskRule,
    AgentStartupPrompt,
};
use alera_core::managed_agent_launch::listed_model_id;
use serde_json::{Map, Value};

pub type ManagedConfig = Map<String, Value>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagedControl {
    Text,
    Choice(&'static [&'static str]),
    Toggle,
    Number { decimal: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedOption {
    pub key: &'static str,
    pub title: String,
    pub description: &'static str,
    pub control: ManagedControl,
}

fn option_text(agent: &str, key: &str) -> (Option<&'static str>, &'static str) {
    match (agent, key) {
        ("cursor", "permissionMode") => (Some("Review Mode"), ""),
        ("agy", "sandbox") => (Some("Sandbox"), "Enable the Antigravity sandbox."),
        ("devin", "sandbox") => (Some("Sandbox"), "Sandbox Devin exec-tool processes where supported."),
        ("amp", "mode") => (Some("Mode"), "Amp permission rules continue to come from the global Amp configuration."),
        (_, "effort") => (Some("Reasoning Effort"), ""),
        (_, "planModeEffort") => (Some("Plan Mode Reasoning Effort"), "Applies only while Codex is in plan mode, which is entered with Shift+Tab or /plan. Codex has no way to start there."),
        (_, "sandbox") => (Some("Sandbox"), ""),
        (_, "approvalPolicy") => (Some("Approval Policy"), ""),
        (_, "webSearch") => (Some("Web Search"), "Allow Codex to search the web."),
        (_, "bypassApprovalsAndSandbox") => (Some("Bypass All Protections"), "Bypass both approval prompts and sandbox isolation."),
        (_, "allowSkipPermissions") => (Some("Allow Skip Permissions"), "Make bypass available during the session without starting in it. Use the Bypass Permissions mode above to start in it."),
        (_, "mode") => (Some("Mode"), ""),
        (_, "context") => (Some("Context"), ""),
        (_, "allowAll") => (Some("Allow All"), "Allow tools and paths without individual prompts."),
        (_, "maxAiCredits") => (Some("Maximum AI Credits"), ""),
        (_, "maxAutopilotContinues") => (Some("Maximum Autopilot Continues"), ""),
        (_, "noAskUser") => (Some("Do Not Ask User"), "Continue without asking the user for input."),
        (_, "permissionMode") => (Some("Permission Mode"), ""),
        (_, "trustWorkspace") => (Some("Trust Workspace"), "Trust the workspace without an interactive prompt."),
        (_, "skipPermissions") => (Some("Skip Permissions"), "Run without Antigravity permission checks."),
        (_, "autoApprove") => (Some("Auto Approve"), "Approve OpenCode actions automatically."),
        (_, "thinking") => (Some("Thinking"), ""),
        (_, "projectTrust") => (Some("Project Trust"), ""),
        (_, "fast") => (Some("Fast Mode"), "Prefer lower latency responses."),
        (_, "disableWebSearch") => (Some("Disable Web Search"), "Disable Grok Build web search and web fetch tools."),
        (_, "resumeLast") => (Some("Resume Latest Session"), ""),
        (_, "noAdditionalDirs") => (Some("Ignore Additional Directories"), "Do not load additional directories configured by fx."),
        (_, "record") => (Some("Record Session"), ""),
        _ => (None, ""),
    }
}

/// `danger-full-access` reads "Danger Full Access", `noAskUser` "No Ask User".
pub fn title_for_key(key: &str) -> String {
    let mut spaced = String::with_capacity(key.len() + 4);
    let mut previous_lower = false;
    for ch in key.chars() {
        if previous_lower && ch.is_ascii_uppercase() {
            spaced.push(' ');
        }
        previous_lower = ch.is_ascii_lowercase();
        spaced.push(if matches!(ch, '-' | '_') { ' ' } else { ch });
    }
    spaced
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn choice_label(key: &str, value: &str) -> String {
    match (key, value) {
        ("effort" | "planModeEffort", "xhigh") => "Extra High".into(),
        ("sandbox", "danger-full-access") => "Full Access".into(),
        ("approvalPolicy", "never") => "Never Ask".into(),
        ("context", "default") => "Default Context".into(),
        ("permissionMode", "dontAsk") => "Do Not Ask".into(),
        _ => title_for_key(value),
    }
}

fn control_for(rule: &AgentLaunchRule) -> ManagedControl {
    match rule.kind {
        AgentLaunchRuleKind::StringOption { .. } => ManagedControl::Text,
        AgentLaunchRuleKind::EnumOption { allowed, .. }
        | AgentLaunchRuleKind::ConfigKv { allowed, .. }
        | AgentLaunchRuleKind::EnumToFlag { allowed, .. } => ManagedControl::Choice(allowed),
        AgentLaunchRuleKind::BoolFlag { .. } | AgentLaunchRuleKind::ExclusiveToggle { .. } => {
            ManagedControl::Toggle
        }
        AgentLaunchRuleKind::NumberOption { .. } => ManagedControl::Number {
            decimal: rule.key == "maxAiCredits",
        },
    }
}

fn suppressed(rule: &AgentLaunchRule, config: &ManagedConfig) -> bool {
    rule.suppressed_by
        .is_some_and(|key| config.get(key) == Some(&Value::Bool(true)))
}

/// Adapter-specific rows, in descriptor order. Model and persona have their
/// own rows; options another choice makes irrelevant are left out.
pub fn managed_options(agent: &AgentDescriptor, config: &ManagedConfig) -> Vec<ManagedOption> {
    agent
        .launch_spec
        .rules
        .iter()
        .filter(|rule| !matches!(rule.key, "agent" | "model") && !suppressed(rule, config))
        .map(|rule| {
            let (title, description) = option_text(agent.id, rule.key);
            let control = control_for(rule);
            ManagedOption {
                key: rule.key,
                title: title.map_or_else(|| title_for_key(rule.key), str::to_owned),
                description: if matches!(control, ManagedControl::Number { .. }) {
                    "Leave empty to use the agent default."
                } else {
                    description
                },
                control,
            }
        })
        .collect()
}

pub fn supports_model(agent: &AgentDescriptor) -> bool {
    agent.model_override != AgentModelOverride::Unsupported
}

/// Set or clear one option. An exclusive option and the options it replaces
/// are never saved together: the Host rejects that combination.
pub fn set_option(
    agent: &AgentDescriptor,
    config: &mut ManagedConfig,
    key: &str,
    value: Option<Value>,
) {
    let Some(value) = value else {
        config.remove(key);
        return;
    };
    for rule in agent.launch_spec.rules {
        if let AgentLaunchRuleKind::ExclusiveToggle { conflicts, .. } = rule.kind {
            if rule.key == key && value == Value::Bool(true) {
                for conflict in conflicts {
                    config.remove(*conflict);
                }
            } else if conflicts.contains(&key) {
                config.remove(rule.key);
            }
        }
    }
    config.insert(key.to_owned(), value);
}

/// Text typed into a number row. `Ok(None)` clears the option.
pub fn parse_number(text: &str, decimal: bool) -> Result<Option<Value>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    if !decimal {
        return text.parse::<u64>().map(|n| Some(n.into())).map_err(|_| ());
    }
    if !text.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return Err(());
    }
    let number = text.parse::<f64>().map_err(|_| ())?;
    serde_json::Number::from_f64(number)
        .map(|n| Some(Value::Number(n)))
        .ok_or(())
}

fn quoted(value: &str) -> String {
    let plain = !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_./:=+-".contains(&b));
    if plain {
        value.to_owned()
    } else {
        format!("'{}'", value.replace('\'', "'\"'\"'"))
    }
}

/// Readable form of the command the Host builds. The Host quotes for the real
/// shell and never parses this text.
pub fn command_preview(agent: &AgentDescriptor, config: &ManagedConfig) -> String {
    let text = |key: &str| {
        config
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let mut executable = agent.default_command.to_owned();
    let mut arguments = Vec::new();
    if let Some(launcher) = agent.launch_spec.profile_launcher {
        if let Some(value) = text(launcher.key) {
            executable = launcher.executable.to_owned();
            arguments.push(value.to_owned());
        }
    }
    if agent.model_override == AgentModelOverride::Supported {
        if let Some(model) = text("model").map(listed_model_id) {
            arguments.extend(["--model".to_owned(), model.to_owned()]);
        }
    }
    for rule in agent.launch_spec.rules {
        if suppressed(rule, config) {
            continue;
        }
        match rule.kind {
            AgentLaunchRuleKind::StringOption { flag }
            | AgentLaunchRuleKind::EnumOption { flag, .. } => {
                if let Some(value) = text(rule.key) {
                    arguments.extend([flag.to_owned(), value.to_owned()]);
                }
            }
            AgentLaunchRuleKind::NumberOption { flag, .. } => {
                if let Some(value) = config.get(rule.key).filter(|value| value.is_number()) {
                    arguments.extend([flag.to_owned(), value.to_string()]);
                }
            }
            AgentLaunchRuleKind::ConfigKv { rust_key, .. } => {
                if let Some(value) = text(rule.key) {
                    arguments.extend(["--config".to_owned(), format!("{rust_key}={value}")]);
                }
            }
            AgentLaunchRuleKind::BoolFlag { flag }
            | AgentLaunchRuleKind::ExclusiveToggle { flag, .. } => {
                if config.get(rule.key) == Some(&Value::Bool(true)) {
                    arguments.push(flag.to_owned());
                }
            }
            AgentLaunchRuleKind::EnumToFlag { flags, .. } => {
                if let Some((_, flag)) =
                    text(rule.key).and_then(|value| flags.iter().find(|(name, _)| *name == value))
                {
                    arguments.push((*flag).to_owned());
                }
            }
        }
    }
    std::iter::once(executable)
        .chain(arguments.iter().map(|argument| quoted(argument)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn triggered(rule: &AgentRiskRule, config: &ManagedConfig) -> bool {
    let value = config.get(rule.key);
    rule.expected_bool
        .is_some_and(|expected| value == Some(&Value::Bool(expected)))
        || rule
            .expected_str
            .is_some_and(|expected| value.and_then(Value::as_str) == Some(expected))
}

pub fn risk_markers(agent: &AgentDescriptor, config: &ManagedConfig) -> Vec<&'static str> {
    agent
        .risk_rules
        .iter()
        .filter(|rule| triggered(rule, config))
        .map(|rule| rule.marker)
        .collect()
}

/// The warning to show, or `None` when every protection is on.
pub fn risk_warning(agent: &AgentDescriptor, config: &ManagedConfig) -> Option<String> {
    let hit = agent
        .risk_rules
        .iter()
        .filter(|rule| triggered(rule, config) && rule.score > 0)
        .collect::<Vec<_>>();
    if hit.is_empty() {
        return None;
    }
    let severe: Option<String> = agent.risk_warning_severe.map(Into::into);
    if hit.iter().any(|rule| rule.score == 100) && severe.is_some() {
        return severe;
    }
    Some(agent.risk_warning.into())
}

pub fn prompt_delivery_text(agent: &AgentDescriptor) -> &'static str {
    match agent.startup_prompt {
        AgentStartupPrompt::PositionalAfterTerminator => "Alera appends the dispatched prompt to this command as one quoted argument after --, so a prompt starting with a dash is not read as an option. Write only the flags here.",
        AgentStartupPrompt::Positional => "Alera appends the dispatched prompt to this command as one quoted argument. This agent does not accept an option terminator, so a prompt starting with a dash gets a leading space to keep it out of the parser. Write only the flags here.",
        AgentStartupPrompt::LongOption(_) => "Alera appends the dispatched prompt to this command as a single quoted {option} argument. Write only the other flags here.",
        AgentStartupPrompt::StdinScript => "This agent has no option for an initial prompt, so Alera runs the command through a generated script that feeds the dispatched prompt on standard input. Write only the flags here.",
        AgentStartupPrompt::TerminalAfterReady => "Alera launches this command, waits for the agent to report that its interactive interface is ready, then pastes and submits the dispatched prompt. Write only the flags here.",
    }
}

/// The long option named by `{option}` in [`prompt_delivery_text`].
pub fn prompt_option(agent: &AgentDescriptor) -> Option<&'static str> {
    match agent.startup_prompt {
        AgentStartupPrompt::LongOption(option) => Some(option),
        _ => None,
    }
}

/// The launch line with the prompt in place, when it reaches the command line.
pub fn prompt_delivery_preview(agent: &AgentDescriptor, command: &str) -> Option<String> {
    let command = command.trim();
    if command.is_empty() {
        return None;
    }
    match agent.startup_prompt {
        AgentStartupPrompt::PositionalAfterTerminator => {
            Some(format!("{command} -- 'Dispatched Prompt'"))
        }
        AgentStartupPrompt::Positional => Some(format!("{command} 'Dispatched Prompt'")),
        AgentStartupPrompt::LongOption(option) => {
            Some(format!("{command} '{option}=Dispatched Prompt'"))
        }
        AgentStartupPrompt::StdinScript | AgentStartupPrompt::TerminalAfterReady => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::agent_descriptor::agent_descriptor;
    use serde_json::json;

    fn config(value: Value) -> ManagedConfig {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn keys_and_values_read_like_classic() {
        assert_eq!(title_for_key("noAskUser"), "No Ask User");
        assert_eq!(title_for_key("workspace-write"), "Workspace Write");
        assert_eq!(title_for_key("long_context"), "Long Context");
        assert_eq!(choice_label("effort", "xhigh"), "Extra High");
        assert_eq!(choice_label("sandbox", "danger-full-access"), "Full Access");
        assert_eq!(choice_label("mode", "plan"), "Plan");
    }

    #[test]
    fn preview_quotes_only_what_needs_it() {
        let codex = agent_descriptor("codex").unwrap();
        assert_eq!(command_preview(codex, &ManagedConfig::new()), codex.default_command);
        let preview = command_preview(codex, &config(json!({"model":"it's new"})));
        assert!(preview.ends_with("--model 'it'\"'\"'s new'"), "{preview}");
        // agy once saved the name of the model with its ID.
        let agy = agent_descriptor("agy").unwrap();
        let saved = config(json!({"model":"gemini-4-neon-high\tGemini Neon (High)"}));
        assert_eq!(command_preview(agy, &saved), "agy --model gemini-4-neon-high");
    }

    #[test]
    fn claude_runs_through_ccs_only_with_a_profile() {
        let claude = agent_descriptor("claude").unwrap();
        let preview = command_preview(claude, &config(json!({"ccsProfile":"work"})));
        assert!(preview.starts_with("ccs work"), "{preview}");
        assert_eq!(command_preview(claude, &config(json!({"ccsProfile":" "}))), claude.default_command);
    }

    #[test]
    fn bypass_replaces_the_options_it_overrides_and_the_reverse() {
        let codex = agent_descriptor("codex").unwrap();
        let mut value = config(json!({"sandbox":"read-only","approvalPolicy":"never","effort":"high"}));
        set_option(codex, &mut value, "bypassApprovalsAndSandbox", Some(json!(true)));
        assert_eq!(value, config(json!({"bypassApprovalsAndSandbox":true,"effort":"high"})));
        assert!(!risk_markers(codex, &value).is_empty());
        assert!(risk_warning(codex, &value).is_some());
        set_option(codex, &mut value, "sandbox", Some(json!("read-only")));
        assert_eq!(value, config(json!({"sandbox":"read-only","effort":"high"})));
        assert!(risk_warning(codex, &value).is_none());
    }

    #[test]
    fn numbers_reject_text_and_clear_when_empty() {
        assert_eq!(parse_number(" ", false), Ok(None));
        assert_eq!(parse_number("12", false), Ok(Some(json!(12))));
        assert_eq!(parse_number("1.5", false), Err(()));
        assert_eq!(parse_number("1.5", true), Ok(Some(json!(1.5))));
        assert_eq!(parse_number("nan", true), Err(()));
    }

    #[test]
    fn prompt_preview_follows_the_adapter() {
        let codex = agent_descriptor("codex").unwrap();
        assert_eq!(
            prompt_delivery_preview(codex, " codex ").as_deref(),
            Some("codex -- 'Dispatched Prompt'")
        );
        assert_eq!(prompt_delivery_preview(codex, "  "), None);
        assert_eq!(prompt_delivery_preview(agent_descriptor("amp").unwrap(), "amp"), None);
        assert!(prompt_option(agent_descriptor("copilot").unwrap()).is_some());
    }
}
