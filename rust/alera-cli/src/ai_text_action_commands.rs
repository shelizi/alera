//! Native Text Actions reuse Classic's authoritative configuration and the
//! existing read-only Agent execution boundary. Only selected text crosses
//! stdin, never command arguments or diagnostics.
use super::*;
use alera_core::runtime::{
    validate_text_actions_settings, RuntimeAiAssistPromptSettings, RuntimeTextAction,
    RuntimeTextActionsSettings,
};
use std::path::Path;
#[path = "ai_text_action_settings.rs"]
pub(super) mod settings;

const MAX_SELECTION_BYTES: usize = 64 * 1024;
const MAX_INSTRUCTION_BYTES: usize = 16 * 1024;
const MAX_ACTION_ID_BYTES: usize = 256;
const MAX_ACTION_NAME_BYTES: usize = 512;
const MAX_ACTIONS: usize = 256;

async fn load_settings(
    runtime: &Path,
) -> Result<(RuntimeAiAssistSettings, RuntimeTextActionsSettings)> {
    let mut host = RuntimeHostRpcClient::connect(runtime)
        .await?
        .ok_or_else(|| {
            anyhow!("A running compatible Runtime Host is required; no Host was started")
        })?;
    let response = host
        .request_value("runtimeSettings.get", &json!({}))
        .await?;
    let settings: RuntimeAiAssistSettings = match response.get("aiTextGeneration") {
        Some(value) if !value.is_null() => serde_json::from_value(value.clone())
            .map_err(|_| anyhow!("Classic AI Assist settings are unavailable"))?,
        _ => RuntimeAiAssistSettings::default(),
    };
    let actions: RuntimeTextActionsSettings = match response.get("textActions") {
        Some(value) if !value.is_null() => serde_json::from_value(value.clone())
            .map_err(|_| anyhow!("Classic Text Actions settings are unavailable"))?,
        _ => RuntimeTextActionsSettings::default(),
    };
    let settings = settings.normalized();
    let actions = actions.normalized();
    validate_ai_assist_settings(&settings)?;
    validate_text_actions_settings(&actions)?;
    Ok((settings, actions))
}

fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= MAX_ACTION_ID_BYTES && !id.chars().any(char::is_control)
}

fn resolve_action_plan(
    settings: &RuntimeAiAssistSettings,
    action: &RuntimeTextAction,
) -> Result<AgentPlan> {
    if !action.enabled
        || !valid_id(&action.id)
        || action.prompt.len() > MAX_INSTRUCTION_BYTES
        || action.prompt.trim().is_empty()
        || action.prompt.contains('\0')
    {
        bail!("Text Action is disabled or outside supported bounds");
    }
    // Classic Text Actions inherit the global agent/model/reasoning unless the
    // action specifies its own override. They must never inherit AI Commit's
    // operation-specific model or instructions.
    let mut projected = settings.clone();
    let agent = action
        .agent_override
        .clone()
        .unwrap_or_else(|| settings.agent.clone());
    let model = action
        .model_override
        .clone()
        .or_else(|| settings.selected_model_by_agent.get(&agent).cloned());
    projected.prompt_settings_by_operation.clear();
    projected.selected_thinking_by_operation.clear();
    projected.prompt_settings_by_operation.insert(
        "commitMessage".into(),
        RuntimeAiAssistPromptSettings {
            agent: Some(agent),
            model: model.clone(),
        },
    );
    if let Some(model) = model {
        if let Some(reasoning) = action.reasoning_by_model.get(&model) {
            projected
                .selected_thinking_by_model
                .insert(model, reasoning.clone());
        }
    }
    configured_agent_plan(&projected)
}

fn catalog(
    settings: &RuntimeAiAssistSettings,
    actions: &RuntimeTextActionsSettings,
) -> Result<Value> {
    if actions.actions.len() > MAX_ACTIONS {
        bail!("Text Actions catalog exceeds supported bounds");
    }
    let items: Vec<_> = actions
        .actions
        .iter()
        .filter(|action| {
            action.enabled
                && valid_id(&action.id)
                && action.name.len() <= MAX_ACTION_NAME_BYTES
                && !action.name.chars().any(char::is_control)
        })
        .map(|action| {
            let plan = resolve_action_plan(settings, action).ok();
            json!({"id": action.id, "name": action.name, "available": plan.is_some(),
                "agentLabel": plan.map(|plan| plan.agent_label)})
        })
        .collect();
    Ok(json!({"enabled":settings.enabled,"actions":items}))
}

pub(super) async fn list(runtime: &Path) -> Result<Value> {
    let (settings, actions) = load_settings(runtime).await?;
    catalog(&settings, &actions)
}

pub(super) async fn read_selection<R: AsyncRead + Unpin>(reader: &mut R) -> Result<String> {
    // The framed data precedes the retained cancellation lease. There is no
    // EOF wait, because EOF after the frame cancels the process.
    let mut header = [0u8; 4];
    reader
        .read_exact(&mut header)
        .await
        .context("Missing Text Action selection frame")?;
    let length = u32::from_le_bytes(header) as usize;
    if length == 0 || length > MAX_SELECTION_BYTES {
        bail!("Text Action selection exceeds supported bounds");
    }
    let mut bytes = vec![0; length];
    reader
        .read_exact(&mut bytes)
        .await
        .context("Incomplete Text Action selection frame")?;
    let text =
        String::from_utf8(bytes).map_err(|_| anyhow!("Text Action selection must be UTF-8"))?;
    if text.contains('\0') {
        bail!("Invalid Text Action selection");
    }
    Ok(text)
}

fn build_prompt(instruction: &str, selection: &str) -> String {
    format!("{}\n\nReplace only the selected text using the source below.\n--- selected text ---\n{}\n--- end selected text ---\n\nReturn only the replacement text. Do not include explanations or code fences.",
        instruction.trim(), selection)
}

fn validate_replacement(raw: String) -> Result<String> {
    if raw.trim().is_empty() || raw.contains('\0') || raw.len() > MAX_SELECTION_BYTES {
        bail!("Text Action returned empty or invalid replacement");
    }
    // Preserve source-code indentation, punctuation and multiline text. The
    // commit-message cleaner must never be applied to a text action.
    Ok(raw)
}

pub(super) async fn run<R: AsyncRead + Unpin>(
    runtime: &Path,
    id: &str,
    mut controller: R,
) -> Result<Value> {
    if !valid_id(id) {
        bail!("Invalid Text Action ID");
    }
    let selected = tokio::time::timeout(Duration::from_secs(10), read_selection(&mut controller))
        .await
        .map_err(|_| anyhow!("Text Action selection frame timed out"))??;
    let (settings, actions) = load_settings(runtime).await?;
    let action = actions
        .actions
        .iter()
        .find(|action| action.id == id && action.enabled)
        .ok_or_else(|| anyhow!("Configured Text Action no longer exists or is disabled"))?;
    let plan = resolve_action_plan(&settings, action)?;
    let label = plan.agent_label;
    let text = validate_replacement(
        call_read_only_agent_raw(plan, build_prompt(&action.prompt, &selected), controller).await?,
    )?;
    Ok(json!({"actionId": id, "text": text, "agentLabel": label}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action() -> RuntimeTextAction {
        RuntimeTextAction {
            id: "test".into(),
            name: "Rewrite".into(),
            prompt: "PRIVATE_INSTRUCTION".into(),
            enabled: true,
            agent_override: None,
            model_override: None,
            reasoning_by_model: Default::default(),
        }
    }

    #[test]
    fn text_action_inherits_global_not_commit_and_honors_override() {
        let mut settings = RuntimeAiAssistSettings::default();
        settings
            .selected_model_by_agent
            .insert("codex".into(), "default-model".into());
        settings.prompt_settings_by_operation.insert(
            "commitMessage".into(),
            RuntimeAiAssistPromptSettings {
                agent: Some("claude".into()),
                model: Some("commit-only".into()),
            },
        );
        let mut action = action();
        let plan = resolve_action_plan(&settings, &action).unwrap();
        assert_eq!(plan.program, "codex");
        assert!(plan
            .args
            .windows(2)
            .any(|args| args == ["--model", "default-model"]));
        action.agent_override = Some("claude".into());
        action.model_override = Some("text-model".into());
        action
            .reasoning_by_model
            .insert("text-model".into(), "high".into());
        let plan = resolve_action_plan(&settings, &action).unwrap();
        assert_eq!(plan.program, "claude");
        assert!(plan
            .args
            .windows(2)
            .any(|args| args == ["--model", "text-model"]));
        assert!(plan
            .args
            .windows(2)
            .any(|args| args == ["--effort", "high"]));
        action.agent_override = Some("custom".into());
        assert!(resolve_action_plan(&settings, &action).is_err());
        settings.enabled = false;
        assert!(resolve_action_plan(&settings, &action).is_err());
    }

    #[test]
    fn text_action_catalog_exposes_no_prompt_or_custom_command() {
        let mut settings = RuntimeAiAssistSettings::default();
        settings.custom_command = "PRIVATE_COMMAND".into();
        let mut disabled = action();
        disabled.id = "disabled".into();
        disabled.enabled = false;
        let mut unsupported = action();
        unsupported.id = "unsupported".into();
        unsupported.agent_override = Some("custom".into());
        let mut grok_action = action();
        grok_action.id = "grok-action".into();
        grok_action.agent_override = Some("grok".into());
        let data = catalog(
            &settings,
            &RuntimeTextActionsSettings {
                actions: vec![action(), disabled, unsupported, grok_action],
            },
        )
        .unwrap();
        assert_eq!(data["actions"].as_array().unwrap().len(), 3);
        assert_eq!(data["actions"][0]["available"], true);
        assert_eq!(data["actions"][1]["available"], false);
        assert_eq!(data["actions"][2]["available"], true);
        assert_eq!(data["actions"][2]["agentLabel"], "Grok Build");
        let serialized = data.to_string();
        assert!(!serialized.contains("PRIVATE"));
        assert!(!serialized.contains("disabled"));
    }

    #[tokio::test]
    async fn text_action_frame_leaves_cancel_lease_and_preserves_unicode() {
        let selected = "  中文🦀\r\n";
        let mut frame = (selected.len() as u32).to_le_bytes().to_vec();
        frame.extend_from_slice(selected.as_bytes());
        frame.push(42);
        let mut reader = frame.as_slice();
        assert_eq!(read_selection(&mut reader).await.unwrap(), selected);
        assert_eq!(reader, &[42]);
        let oversized = (MAX_SELECTION_BYTES as u32 + 1).to_le_bytes();
        assert!(read_selection(&mut oversized.as_slice()).await.is_err());
        assert!(read_selection(&mut [2, 0, 0, 0, 0xff, 0xff].as_slice())
            .await
            .is_err());
        let prompt = build_prompt("  rewrite  ", selected);
        assert!(prompt.starts_with("rewrite\n\n"));
        assert!(prompt.contains(selected));
        assert!(prompt.ends_with("Do not include explanations or code fences."));
    }

    #[test]
    fn text_action_output_is_not_commit_message_formatted() {
        let raw = "    let x = 1;\n    // Co-authored-by: literal source\n";
        assert_eq!(validate_replacement(raw.into()).unwrap(), raw);
        assert!(validate_replacement(" ".into()).is_err());
        assert!(validate_replacement("\0".into()).is_err());
        assert!(validate_replacement("x".repeat(MAX_SELECTION_BYTES + 1)).is_err());
    }
}
