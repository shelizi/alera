use super::RuntimeTextActionsSettings;

pub use crate::native_ai_assist_contract::AI_ASSIST_AGENTS;

pub fn validate_text_actions_settings(settings: &RuntimeTextActionsSettings) -> anyhow::Result<()> {
    let mut ids = std::collections::HashSet::new();
    let mut names = std::collections::HashSet::new();
    for action in &settings.actions {
        if action.id.trim().is_empty()
            || action.name.trim().is_empty()
            || action.prompt.trim().is_empty()
        {
            return Err(anyhow::anyhow!(
                "textActions actions require an id, name, and prompt.",
            ));
        }
        if !ids.insert(action.id.trim()) {
            return Err(anyhow::anyhow!("textActions action ids must be unique."));
        }
        if !names.insert(action.name.trim().to_ascii_lowercase()) {
            return Err(anyhow::anyhow!("textActions action names must be unique.",));
        }
        if action
            .agent_override
            .as_deref()
            .is_some_and(|agent| !AI_ASSIST_AGENTS.contains(&agent.trim()))
        {
            return Err(anyhow::anyhow!(
                "textActions contains an unsupported agent.",
            ));
        }
    }
    Ok(())
}
