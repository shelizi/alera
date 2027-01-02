//! Lightweight wire contract shared by Native GPUI and the Runtime CLI.
//! No SQLite, runtime executor, credentials, or arbitrary command settings.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const AI_ASSIST_AGENTS: [&str; 14] = [
    "codex", "claude", "copilot", "cursor", "agy", "opencode", "opencode2",
    "pi", "amp", "grok", "devin", "fx", "vibe", "custom",
];

pub fn is_supported_built_in_ai_assist_agent(agent: &str) -> bool {
    agent != "custom" && AI_ASSIST_AGENTS.contains(&agent)
}

pub fn ai_assist_agent_label(agent: &str) -> &'static str {
    match agent {
        "codex" => "Codex",
        "claude" => "Claude",
        "copilot" => "GitHub Copilot",
        "cursor" => "Cursor",
        "agy" => "Antigravity",
        "opencode" => "OpenCode",
        "opencode2" => "OpenCode 2",
        "pi" => "Pi",
        "amp" => "Amp",
        "grok" => "Grok Build",
        "devin" => "Devin",
        "fx" => "fx",
        "vibe" => "Mistral Vibe",
        _ => "Custom Command",
    }
}

pub fn is_supported_ai_assist_agent_label(label: &str) -> bool {
    matches!(
        label,
        "Codex"
            | "Claude"
            | "Claude Code"
            | "GitHub Copilot"
            | "Cursor"
            | "Antigravity"
            | "OpenCode"
            | "OpenCode 2"
            | "Pi"
            | "Amp"
            | "Grok Build"
            | "Devin"
            | "fx"
            | "Mistral Vibe"
    )
}

/// One headless Vibe generation with the prompt on stdin. The filter refuses
/// every built-in tool call, hides MCP tools, and the `ask` policy is a second
/// barrier, since a headless run has nobody to approve one. The prompt itself
/// MUST go through `guard_vibe_prompt`.
pub fn vibe_headless_arguments(model: Option<&str>, thinking: Option<&str>) -> Vec<String> {
    let mut arguments: Vec<String> = [
        "--prompt",
        "--output",
        "text",
        "--approval-policy",
        "ask",
        "--disabled-tools",
        "re:.*",
    ]
    .map(str::to_owned)
    .into();
    if let Some(model) = model {
        arguments.extend(["--model".into(), model.into()]);
    }
    if let Some(thinking) = thinking {
        arguments.extend(["--thinking".into(), thinking.into()]);
    }
    arguments
}

/// Vibe replaces `@path` in a prompt with that file's content before the model
/// runs, so no tool filter covers it and a hostile diff could name any local
/// file. A word joiner after each `@` ends the path before it starts.
pub fn guard_vibe_prompt(prompt: &str) -> String {
    prompt.replace('@', VIBE_GUARDED_MENTION)
}

/// Undo `guard_vibe_prompt` where the model quoted the prompt back.
pub fn restore_vibe_output(output: &str) -> String {
    output.replace(VIBE_GUARDED_MENTION, "@")
}

const VIBE_GUARDED_MENTION: &str = "@\u{2060}";

/// Classic operations exposed by the Native settings editor. Unknown future
/// operations and their prompts remain outside this projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NativeAiAssistOperation {
    MergeConflicts,
    PullRequestDetails,
    ReadingDiff,
    WorkspaceIdentity,
    AgentTitle,
    AgentWorkReport,
    SpeechMessage,
    EditorAssist,
}

impl NativeAiAssistOperation {
    pub const ALL: [Self; 8] = [
        Self::MergeConflicts, Self::PullRequestDetails, Self::ReadingDiff,
        Self::WorkspaceIdentity, Self::AgentTitle, Self::AgentWorkReport, Self::SpeechMessage, Self::EditorAssist,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::MergeConflicts => "mergeConflicts",
            Self::PullRequestDetails => "pullRequestDetails",
            Self::ReadingDiff => "readingDiff",
            Self::WorkspaceIdentity => "workspaceIdentity",
            Self::AgentTitle => "agentTitle",
            Self::AgentWorkReport => "agentWorkReport",
            Self::SpeechMessage => "speechMessage",
            Self::EditorAssist => "editorAssist",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::MergeConflicts => "Merge Conflicts",
            Self::PullRequestDetails => "Pull Request Details",
            Self::ReadingDiff => "Reading Diffs",
            Self::WorkspaceIdentity => "Workspace Identity",
            Self::AgentTitle => "Agent Titles",
            Self::AgentWorkReport => "Agent Work Reports",
            Self::SpeechMessage => "Speech Messages",
            Self::EditorAssist => "Editor Assistant",
        }
    }

    pub fn diff_only(self) -> bool {
        matches!(self, Self::MergeConflicts | Self::ReadingDiff)
    }

    /// Same restricted capabilities as Classic's diff-only registry:
    /// Codex restricted filesystem; Claude, Copilot, Pi, Grok and Vibe tool-free.
    pub fn allows_agent(self, agent: &str) -> bool {
        if self.diff_only() {
            matches!(agent, "codex" | "claude" | "copilot" | "pi" | "grok" | "vibe")
        } else if self == Self::AgentWorkReport {
            // Exactly the Host's read-only/no-tools summary adapters.
            matches!(agent, "codex" | "claude" | "pi" | "vibe")
        } else if self == Self::EditorAssist {
            // Those that can hold a management conversation.
            matches!(agent, "codex" | "claude" | "agy" | "devin" | "grok" | "pi" | "vibe")
        } else {
            agent != "custom" && AI_ASSIST_AGENTS.contains(&agent)
        }
    }

    /// Do not silently route background reports or speech to a different
    /// provider when the saved global Agent is not supported.
    pub fn allows_inheritance(self, global: &str) -> bool {
        if self.diff_only() || matches!(self, Self::AgentWorkReport | Self::SpeechMessage) {
            self.allows_agent(global)
        } else {
            AI_ASSIST_AGENTS.contains(&global)
        }
    }

    pub fn allows_selection(self, override_agent: Option<&str>, global: &str) -> bool {
        match override_agent {
            Some(agent) => self.allows_agent(agent),
            None => self.allows_inheritance(global),
        }
    }

    /// Mirror the Host summary command's supported reasoning tokens.
    pub fn allows_reasoning(self, thinking: &str) -> bool {
        self != Self::AgentWorkReport || matches!(thinking,
            "" | "off" | "on" | "none" | "minimal" | "low" | "medium" |
            "high" | "xhigh" | "max" | "default")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeAiAssistOperationSettings {
    pub agent: Option<String>,
    pub model: Option<String>,
    pub thinking_by_model: HashMap<String, String>,
    pub instructions: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeAiAssistSnapshot {
    pub revision: i64,
    pub initialized: bool,
    pub enabled: bool,
    pub auto_generate_agent_titles: bool,
    pub auto_summarize_agent_reports: bool,
    pub agent: String,
    pub selected_model_by_agent: HashMap<String, String>,
    pub selected_thinking_by_model: HashMap<String, String>,
    pub timeout_seconds: u64,
    pub commit_agent: Option<String>,
    pub commit_model: Option<String>,
    pub commit_thinking_by_model: HashMap<String, String>,
    pub commit_instructions: String,
    /// Missing on the first-generation Native settings CLI. Do not invent
    /// editable defaults for a Host that cannot read back these operations.
    #[serde(default)]
    pub operations: HashMap<NativeAiAssistOperation, NativeAiAssistOperationSettings>,
}

impl NativeAiAssistSnapshot {
    pub fn effective_commit_agent(&self) -> &str {
        self.commit_agent.as_deref().unwrap_or(&self.agent)
    }

    pub fn effective_commit_model(&self) -> Option<&str> {
        self.commit_model.as_deref().or_else(|| self.selected_model_by_agent.get(self.effective_commit_agent()).map(String::as_str))
    }

    fn configured_operation_agent(&self, operation: NativeAiAssistOperation) -> &str {
        self.operations.get(&operation).and_then(|p| p.agent.as_deref())
            // Classic's prompt.agentType is null for a legacy custom
            // override; its diff-only resolver then uses the global type.
            .filter(|agent| !operation.diff_only() || *agent != "custom")
            .unwrap_or(&self.agent)
    }

    pub fn effective_operation_agent(&self, operation: NativeAiAssistOperation) -> &str {
        let configured = self.configured_operation_agent(operation);
        if operation.diff_only() && !operation.allows_agent(configured) { "codex" } else { configured }
    }

    pub fn operation_uses_fallback(&self, operation: NativeAiAssistOperation) -> bool {
        operation.diff_only() && !operation.allows_agent(self.configured_operation_agent(operation))
    }

    /// Whether the currently saved operation may use its effective Agent.
    /// Legacy unsupported report/speech settings remain visible and editable
    /// but are not represented as a runnable fallback.
    pub fn operation_agent_available(&self, operation: NativeAiAssistOperation) -> bool {
        self.operations.contains_key(&operation)
            && (operation.allows_agent(self.effective_operation_agent(operation))
                || (!operation.diff_only() && !matches!(operation, NativeAiAssistOperation::AgentWorkReport | NativeAiAssistOperation::SpeechMessage | NativeAiAssistOperation::EditorAssist)
                    && self.effective_operation_agent(operation) == "custom"))
    }

    pub fn effective_operation_model(&self, operation: NativeAiAssistOperation) -> Option<&str> {
        let own = self.operations.get(&operation).filter(|_| !self.operation_uses_fallback(operation))
            .and_then(|p| p.model.as_deref());
        // The model Devin uses elsewhere is not taken over by the editor
        // assistant, which should answer fast and for free.
        if operation == NativeAiAssistOperation::EditorAssist && self.effective_operation_agent(operation) == "devin" {
            return Some(own.filter(|model| !model.is_empty()).unwrap_or(DEVIN_EDITOR_MODEL));
        }
        own
            .or_else(|| self.selected_model_by_agent.get(self.effective_operation_agent(operation)).map(String::as_str))
    }
}



/// What the editor assistant asks Devin for unless its row names a model.
pub const DEVIN_EDITOR_MODEL: &str = "swe-2-flash-medium";

/// The Host generation defaults are shared here so the Native diagnostic
/// identifies the exact saved model, including Pi's empty (CLI default) ID.
pub fn ai_assist_default_model(agent: &str) -> &'static str {
    match agent {
        "claude" => "sonnet",
        "codex" => "gpt-5.5",
        "copilot" => "gpt-5.4",
        "cursor" => "auto",
        "agy" => "", // empty means AGY uses its own default model
        "opencode" | "opencode2" => "opencode/deepseek-v4-flash-free",
        "pi" => "", // inherit Pi's configured model
        "amp" => "smart",
        "grok" => "grok-4.6",
        "devin" => "",
        "fx" => "",
        "vibe" => "", // inherit Vibe's active_model
        _ => "custom",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeSummaryModelTestRequest {
    pub revision: i64,
    pub agent: String,
    pub model: String,
    pub thinking: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NativeSummaryModelTestStatus {
    Passed,
    SettingsChanged,
    Unavailable,
    Authentication,
    Quota,
    AgentMissing,
    Timeout,
    ModelFailed,
    UnexpectedResponse,
    Failed,
}

impl NativeSummaryModelTestStatus {
    pub fn message(self) -> &'static str {
        match self {
            Self::Passed => "Passed",
            Self::SettingsChanged => "Settings changed; refresh and retry",
            Self::Unavailable => "Enable AI Assist and choose Codex, Claude, Pi or Vibe",
            Self::Authentication => "Check Agent login, account and model permissions",
            Self::Quota => "Agent quota or rate limit reached",
            Self::AgentMissing => "Check Agent installation and Runtime Host PATH",
            Self::Timeout => "Model test timed out",
            Self::ModelFailed => "Model request failed; check the selected model",
            Self::UnexpectedResponse => "Model did not pass the synthetic generation test",
            Self::Failed => "Model test failed; check compatible Host, CLI and Agent configuration",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeSummaryModelTestResult {
    pub request: NativeSummaryModelTestRequest,
    pub status: NativeSummaryModelTestStatus,
    pub elapsed_ms: u64,
}

impl NativeAiAssistSnapshot {
    /// Only saved, enabled, compatible summary settings are eligible. Automatic
    /// summaries need not be enabled: a manual test never sends work reports.
    pub fn summary_model_test_request(&self) -> Option<NativeSummaryModelTestRequest> {
        let target = NativeAiAssistOperation::AgentWorkReport;
        if self.revision < 0 || !self.initialized || !self.enabled || !self.operation_agent_available(target) {
            return None;
        }
        let agent = self.effective_operation_agent(target);
        let model = self.effective_operation_model(target)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| ai_assist_default_model(agent));
        let thinking = self.operations.get(&target)?.thinking_by_model.get(model)
            .or_else(|| self.selected_thinking_by_model.get(model))
            .map(String::as_str).filter(|value| !value.trim().is_empty());
        if model.len() > 256 || model.starts_with('-')
            || !model.bytes().all(|b| b.is_ascii_alphanumeric() || b"._:/@+-".contains(&b))
            || thinking.is_some_and(|value| !target.allows_reasoning(value)) {
            return None;
        }
        Some(NativeSummaryModelTestRequest {
            revision: self.revision, agent: agent.to_owned(),
            model: model.to_owned(), thinking: thinking.map(str::to_owned),
        })
    }
}

/// Exact, secret-free, per-record speech processing destination. The Host
/// derives this from saved Speech Messages settings, never caller commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeSpeechPlan {
    pub mode: String,
    pub agent: String,
    pub model: String,
    pub thinking: Option<String>,
    pub timeout_seconds: u64,
    pub instructions_digest: String,
}
impl NativeSpeechPlan {
    pub fn valid(&self) -> bool {
        matches!(self.mode.as_str(),"cleanUp"|"summarize")
            && is_supported_built_in_ai_assist_agent(&self.agent)
            && self.model.len()<=256 && !self.model.starts_with('-')
            && self.model.bytes().all(|b|b.is_ascii_alphanumeric()||b"._:/@+-".contains(&b))
            && (ai_assist_default_model(&self.agent).is_empty()||!self.model.is_empty())
            && self.thinking.as_ref().is_none_or(|v|matches!(v.as_str(),
                "off"|"on"|"none"|"minimal"|"low"|"medium"|"high"|"xhigh"|"max"|"default"))
            && (10..=600).contains(&self.timeout_seconds)
            && self.instructions_digest.len()==64
            && self.instructions_digest.bytes().all(|b|b.is_ascii_hexdigit())
    }
    pub fn mode_label(&self)->&'static str {
        if self.mode=="summarize" {"Summarize"} else {"Clean up"}
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct NativeSpeechRequest {
    pub plan:NativeSpeechPlan,
    pub text:String,
}

pub fn valid_native_speech_text(text:&str)->bool {
    !text.trim().is_empty() && text.len()<=64*1024
        && !text.chars().any(|ch|ch.is_control()&&!matches!(ch,'\n'|'\r'|'\t'))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum NativeAiAssistEdit {
    SetEnabled { enabled: bool },
    SetAutoTitles { enabled: bool },
    SetAutoReports { enabled: bool },
    Generation { agent: String, model: String, thinking: String, timeout_seconds: u64 },
    Commit { agent: Option<String>, model: String, thinking: String, instructions: String },
    Operation { target: NativeAiAssistOperation, agent: Option<String>, model: String, thinking: String, instructions: String },
}

#[cfg(test)]
mod editor_model_tests {
    use super::*;

    #[test]
    fn devin_defaults_to_its_free_model_for_the_editor_assistant_only() {
        let mut snapshot: NativeAiAssistSnapshot = serde_json::from_value(serde_json::json!({
            "revision": 1, "initialized": true, "enabled": true, "autoGenerateAgentTitles": true,
            "autoSummarizeAgentReports": false, "agent": "devin",
            "selectedModelByAgent": {"devin": "swe-2-max"}, "selectedThinkingByModel": {},
            "timeoutSeconds": 120, "commitAgent": null, "commitModel": null,
            "commitThinkingByModel": {}, "commitInstructions": ""
        }))
        .unwrap();
        let editor = NativeAiAssistOperation::EditorAssist;
        assert_eq!(snapshot.effective_operation_model(editor), Some(DEVIN_EDITOR_MODEL));
        assert_eq!(snapshot.effective_operation_model(NativeAiAssistOperation::AgentTitle), Some("swe-2-max"));
        snapshot.operations.entry(editor).or_default().model = Some("swe-2-low".into());
        assert_eq!(snapshot.effective_operation_model(editor), Some("swe-2-low"));
    }
}
