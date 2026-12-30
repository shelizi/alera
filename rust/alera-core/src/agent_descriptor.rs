//! Declarative per-agent metadata shared by the terminal host and (via FRB)
//! the Dart UI layer.
//!
//! This table is the single source of truth for what each agent adapter is and
//! which strategies it uses. It deliberately stays free of runtime state and
//! feature gates so both `alera-cli` and `alera_native` can read it. Consumers
//! dispatch on the strategy fields instead of matching on the agent id.

/// How a freshly launched agent CLI receives its opening prompt.
///
/// Most spawnable agents get their prompt at launch. `fx` is the exception: it
/// has no interactive initial-prompt argument and its built-in Herdr integration
/// emits an idle event after the TUI is ready, so the host can paste safely then.
/// Print/execute flags (`-p`, `--print`, `-x`) are deliberately unused, since
/// they answer once and exit instead of leaving an agent in the tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStartupPrompt {
    /// Positional, preceded by the standard option terminator so a prompt
    /// starting with a dash is not read as another option.
    PositionalAfterTerminator,
    /// Positional, with no terminator available. `pi` rejects `--` outright
    /// (`Error: Unknown option: --`), so the terminator cannot be used, and a
    /// dash-prefixed prompt has to be defused another way.
    Positional,
    /// A long option carrying the prompt as a single `--flag=<prompt>` token,
    /// which keeps a dash-prefixed prompt out of the parser's way without a
    /// terminator.
    LongOption(&'static str),
    /// The CLI has no interactive initial-prompt argument at all. `amp` only
    /// accepts an opening message on stdin, so the prompt is fed from a file
    /// through a generated launcher script.
    StdinScript,
    /// The CLI starts only without a prompt. A semantic ready event tells the
    /// host when it is safe to paste and submit the opening prompt in the PTY.
    TerminalAfterReady,
}

/// How the app installs status-reporting hooks for an agent CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentHookStrategy {
    /// No hook installation at all; the agent has no status integration files.
    None,
    /// Hooks are merged into the agent's own JSON config file, e.g.
    /// `~/.gemini/config/hooks.json` or Devin's `config.json`.
    ConfigJson,
    /// A managed plugin/extension file carries the hooks (opencode, opencode2,
    /// pi, amp).
    PluginScript,
    /// An isolated `agent-runtime-homes/<agent>/home` with merged config
    /// (codex, claude).
    RuntimeHome,
    /// A per-session overlay directory passed via launch flags. Retained for
    /// compatibility with older descriptor snapshots.
    SessionOverlay,
    /// Hooks are merged into the agent's own config file by the runtime host
    /// alone. The desktop app never writes them, so one owner serves every
    /// client (vibe's `hooks.toml`).
    HostConfig,
    /// Status flows over `fx-herdr.sock`; no files are installed (fx).
    HerdrSocket,
}

/// How the host learns an agent's working/waiting state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatusStrategy {
    /// Loopback HTTP hook events normalized into canonical states.
    HookEvents,
    /// Hook events plus a session-transcript watcher that catches exits that
    /// never fire a `Stop` hook (codex).
    HookEventsWithTranscriptWatch,
    /// Status arrives over the fx Herdr unix socket (Unix only).
    HerdrSocket,
}

/// Canonical status states shared by agent adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatusState {
    Working,
    Waiting,
    Blocked,
    Done,
}

/// One event-to-status mapping. When present, `human_input_state` wins when
/// the event's tool requests input from the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentStatusNormalizationRule {
    pub event: &'static str,
    pub state: AgentStatusState,
    pub human_input_state: Option<AgentStatusState>,
}

impl AgentStatusNormalizationRule {
    pub const fn new(event: &'static str, state: AgentStatusState) -> Self {
        Self {
            event,
            state,
            human_input_state: None,
        }
    }

    pub const fn with_human_input(
        event: &'static str,
        state: AgentStatusState,
        human_input_state: AgentStatusState,
    ) -> Self {
        Self {
            event,
            state,
            human_input_state: Some(human_input_state),
        }
    }
}

/// Compact status normalization policy for one descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentStatusNormalizationSpec {
    pub rules: &'static [AgentStatusNormalizationRule],
}

impl AgentStatusNormalizationSpec {
    pub const fn new(rules: &'static [AgentStatusNormalizationRule]) -> Self {
        Self { rules }
    }

    pub fn state_for(&self, event: &str, human_input: bool) -> Option<AgentStatusState> {
        self.rules
            .iter()
            .find(|rule| rule.event == event)
            .map(|rule| {
                if human_input {
                    rule.human_input_state.unwrap_or(rule.state)
                } else {
                    rule.state
                }
            })
    }
}

/// Whether a managed profile's `model` field reaches the launch command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentModelOverride {
    /// `--model <id>` is appended to the launch arguments.
    Supported,
    /// The CLI has no model flag; the profile model field is rejected.
    Unsupported,
    /// The profile schema accepts `model` but interactive launch suppresses it
    /// (opencode2 accepts the key for schema symmetry).
    ProfileOnly,
}

/// One declarative rule that maps managed profile configuration to launch
/// arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentLaunchRuleKind {
    /// `--flag <trimmed string>`; an empty string is skipped.
    StringOption { flag: &'static str },
    /// `--flag <value>`; the value must be in `allowed`.
    EnumOption {
        flag: &'static str,
        allowed: &'static [&'static str],
    },
    /// A true configuration value pushes the flag.
    BoolFlag { flag: &'static str },
    /// A numeric configuration value pushes the flag and value.
    NumberOption {
        flag: &'static str,
        positive_only: bool,
    },
    /// An allowed string pushes `--config` and `<rust_key>=<value>`.
    ConfigKv {
        rust_key: &'static str,
        allowed: &'static [&'static str],
    },
    /// An allowed string pushes the bare flag mapped in `flags`.
    EnumToFlag {
        allowed: &'static [&'static str],
        flags: &'static [(&'static str, &'static str)],
    },
    /// A true configuration value is exclusive with any present conflict key.
    ExclusiveToggle {
        flag: &'static str,
        conflicts: &'static [&'static str],
    },
}

/// One ordered managed-agent launch rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentLaunchRule {
    pub key: &'static str,
    /// The rule is skipped when this configuration key is true.
    pub suppressed_by: Option<&'static str>,
    pub kind: AgentLaunchRuleKind,
}

impl AgentLaunchRule {
    pub const fn string(key: &'static str, flag: &'static str) -> Self {
        Self {
            key,
            suppressed_by: None,
            kind: AgentLaunchRuleKind::StringOption { flag },
        }
    }

    pub const fn enumeration(
        key: &'static str,
        flag: &'static str,
        allowed: &'static [&'static str],
    ) -> Self {
        Self {
            key,
            suppressed_by: None,
            kind: AgentLaunchRuleKind::EnumOption { flag, allowed },
        }
    }

    pub const fn boolean(key: &'static str, flag: &'static str) -> Self {
        Self {
            key,
            suppressed_by: None,
            kind: AgentLaunchRuleKind::BoolFlag { flag },
        }
    }

    pub const fn number(key: &'static str, flag: &'static str, positive_only: bool) -> Self {
        Self {
            key,
            suppressed_by: None,
            kind: AgentLaunchRuleKind::NumberOption {
                flag,
                positive_only,
            },
        }
    }

    pub const fn config_kv(
        key: &'static str,
        rust_key: &'static str,
        allowed: &'static [&'static str],
    ) -> Self {
        Self {
            key,
            suppressed_by: None,
            kind: AgentLaunchRuleKind::ConfigKv { rust_key, allowed },
        }
    }

    pub const fn enum_to_flag(
        key: &'static str,
        allowed: &'static [&'static str],
        flags: &'static [(&'static str, &'static str)],
    ) -> Self {
        Self {
            key,
            suppressed_by: None,
            kind: AgentLaunchRuleKind::EnumToFlag { allowed, flags },
        }
    }

    pub const fn exclusive(
        key: &'static str,
        flag: &'static str,
        conflicts: &'static [&'static str],
    ) -> Self {
        Self {
            key,
            suppressed_by: None,
            kind: AgentLaunchRuleKind::ExclusiveToggle { flag, conflicts },
        }
    }

    pub const fn suppressed_by(mut self, key: &'static str) -> Self {
        self.suppressed_by = Some(key);
        self
    }
}

/// A profile launcher that swaps the executable and prepends one positional
/// argument when its configuration value is present.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentProfileLauncher {
    pub key: &'static str,
    pub executable: &'static str,
}

impl AgentProfileLauncher {
    pub const fn new(key: &'static str, executable: &'static str) -> Self {
        Self { key, executable }
    }
}

/// Declarative managed-agent launch behavior carried by a descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentLaunchSpec {
    pub allowed_keys: &'static [&'static str],
    pub profile_launcher: Option<AgentProfileLauncher>,
    pub rules: &'static [AgentLaunchRule],
}

impl AgentLaunchSpec {
    pub const fn new(
        allowed_keys: &'static [&'static str],
        profile_launcher: Option<AgentProfileLauncher>,
        rules: &'static [AgentLaunchRule],
    ) -> Self {
        Self {
            allowed_keys,
            profile_launcher,
            rules,
        }
    }
}

/// One declarative risk rule evaluated against a managed profile's config map.
/// Exactly one of `expected_bool` / `expected_str` is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentRiskRule {
    /// Profile config key evaluated, e.g. `permissionMode`.
    pub key: &'static str,
    /// The rule hits when the config value equals this boolean.
    pub expected_bool: Option<bool>,
    /// The rule hits when the config value equals this string.
    pub expected_str: Option<&'static str>,
    /// Marker reported when the rule hits; drives UI badges.
    pub marker: &'static str,
    /// Score contribution when the rule hits.
    pub score: u32,
}

/// Static capability and strategy metadata for one spawnable agent adapter.
///
/// Quota-only providers (kimi, minimax, zai) are not listed here; they live in
/// the quota registry. `quota_provider_id` links a spawnable agent to that
/// registry when usage polling exists for it.
#[derive(Debug)]
pub struct AgentDescriptor {
    /// Canonical identifier used on the wire and in settings keys.
    pub id: &'static str,
    /// Legacy/alternate identifiers that resolve to `id` (e.g. `antigravity`).
    pub aliases: &'static [&'static str],
    /// Display name shown in menus, status dots, and settings labels.
    pub display_name: &'static str,
    /// CLI binary name used when a profile does not override the command.
    pub default_command: &'static str,
    /// Whether the host force-submits the initial prompt after pasting.
    pub force_submit: bool,
    /// Bytes sent to interrupt a running agent (Ctrl-C for all current agents).
    pub interrupt_bytes: &'static [u8],
    pub startup_prompt: AgentStartupPrompt,
    pub hook_strategy: AgentHookStrategy,
    pub status_strategy: AgentStatusStrategy,
    /// Declarative event-to-canonical-status mappings used by the terminal host.
    pub status_normalization: AgentStatusNormalizationSpec,
    /// Canonical quota registry id when usage polling exists for this agent.
    pub quota_provider_id: Option<&'static str>,
    /// Whether JSONL transcript usage/cost aggregation exists (claude, codex,
    /// grok).
    pub transcript_usage: bool,
    pub model_override: AgentModelOverride,
    pub launch_spec: AgentLaunchSpec,
    /// Whether managed profiles support the persona field for this agent.
    pub supports_persona: bool,
    /// Whether the profile may launch through a `ccs`-style profile switcher
    /// (claude only).
    pub supports_ccs_profile: bool,
    /// Copy shown when any risk rule hits. Empty when the agent has no risky
    /// profile options.
    pub risk_warning: &'static str,
    /// Copy shown instead of `risk_warning` once the total score reaches 100
    /// (codex full-bypass tier).
    pub risk_warning_severe: Option<&'static str>,
    pub risk_rules: &'static [AgentRiskRule],
}

mod launch_specs;
mod table;

pub mod snapshot_dart;

pub use table::AGENT_DESCRIPTORS;

/// Resolves an agent id or alias to its descriptor.
pub fn agent_descriptor(agent_type: &str) -> Option<&'static AgentDescriptor> {
    AGENT_DESCRIPTORS
        .iter()
        .find(|descriptor| descriptor.matches(agent_type))
}

/// Maps an id or alias to the canonical descriptor id, e.g. `antigravity`
/// resolves to `agy` so quota-side naming converges on one identifier.
pub fn canonical_agent_id(agent_type: &str) -> Option<&'static str> {
    agent_descriptor(agent_type).map(|descriptor| descriptor.id)
}

/// Whether the program keeps a prompt that is submitted while it works, and
/// reads it within the turn or right after it. The others would lose the text
/// or answer with an error, so a message to them waits. `agy` stays out: a
/// blocked executor is reported, and a live TUI probe produced no screen, so
/// a running turn still waits. Nothing is known about `fx`.
pub fn reads_while_working(agent_type: &str) -> bool {
    canonical_agent_id(agent_type).is_some_and(|id| {
        matches!(
            id,
            "claude"
                | "codex"
                | "copilot"
                | "cursor"
                | "grok"
                | "opencode"
                | "opencode2"
                | "vibe"
                | "devin"
                | "amp"
                | "pi"
        )
    })
}

impl AgentDescriptor {
    fn matches(&self, agent_type: &str) -> bool {
        self.id == agent_type || self.aliases.contains(&agent_type)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_ids_are_canonical_and_unique() {
        let ids: Vec<_> = AGENT_DESCRIPTORS
            .iter()
            .map(|descriptor| descriptor.id)
            .collect();
        assert_eq!(
            ids,
            [
                "codex",
                "claude",
                "copilot",
                "cursor",
                "agy",
                "opencode",
                "opencode2",
                "pi",
                "amp",
                "grok",
                "devin",
                "fx",
                "vibe",
            ]
        );
        assert!(AGENT_DESCRIPTORS
            .iter()
            .all(|d| !d.default_command.is_empty() && !d.display_name.is_empty()));
    }

    #[test]
    fn aliases_resolve_to_canonical_ids() {
        assert_eq!(canonical_agent_id("antigravity"), Some("agy"));
        assert_eq!(canonical_agent_id("agy"), Some("agy"));
        assert_eq!(canonical_agent_id("mistral-vibe"), Some("vibe"));
        assert_eq!(canonical_agent_id("unknown-agent"), None);
    }

    #[test]
    fn status_normalization_table_covers_each_descriptor() {
        for descriptor in AGENT_DESCRIPTORS {
            assert!(
                !descriptor.status_normalization.rules.is_empty(),
                "{} has no status normalization rules",
                descriptor.id
            );
        }
    }

    #[test]
    fn status_normalization_rules_include_alias_resolution_and_conditions() {
        let antigravity = agent_descriptor("antigravity").expect("antigravity descriptor");
        assert_eq!(antigravity.id, "agy");
        assert_eq!(
            antigravity
                .status_normalization
                .state_for("PostInvocation", false),
            Some(AgentStatusState::Working)
        );

        let codex = agent_descriptor("codex").expect("codex descriptor");
        assert_eq!(
            codex.status_normalization.state_for("PreToolUse", false),
            Some(AgentStatusState::Working)
        );
        assert_eq!(
            codex.status_normalization.state_for("PreToolUse", true),
            Some(AgentStatusState::Waiting)
        );
    }

    #[test]
    fn severe_risk_warning_only_where_a_rule_scores_100() {
        for descriptor in AGENT_DESCRIPTORS {
            let has_full_score = descriptor.risk_rules.iter().any(|r| r.score >= 100);
            assert_eq!(
                descriptor.risk_warning_severe.is_some(),
                descriptor.id == "codex" && has_full_score
            );
        }
    }
}
