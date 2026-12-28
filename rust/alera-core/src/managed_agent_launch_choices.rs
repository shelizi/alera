//! The model and the thinking level of one launch. They are laid over the
//! settings of a profile, which itself stays as it is.
use super::{agent_descriptor, AgentDescriptor, AgentLaunchRuleKind, AgentModelOverride};
use serde_json::{json, Value};

/// Each CLI has its own name for how hard an Agent thinks.
const EFFORT_KEYS: [&str; 2] = ["effort", "thinking"];
const MAX_MODEL_BYTES: usize = 256;

fn known(agent_type: &str) -> Result<&'static AgentDescriptor, String> {
    agent_descriptor(agent_type).ok_or_else(|| format!("unsupported agent type: {agent_type}"))
}

fn effort_rule(agent: &AgentDescriptor) -> Option<(&'static str, &'static [&'static str])> {
    agent.launch_spec.rules.iter().find_map(|rule| {
        // Amp only has modes, and they are levels.
        let named = EFFORT_KEYS.contains(&rule.key) || agent.id == "amp" && rule.key == "mode";
        match rule.kind {
            AgentLaunchRuleKind::EnumOption { allowed, .. }
            | AgentLaunchRuleKind::ConfigKv { allowed, .. }
                if named =>
            {
                Some((rule.key, allowed))
            }
            _ => None,
        }
    })
}

/// Whether an Agent can be started with another model.
pub fn chooses_launch_model(agent_type: &str) -> bool {
    agent_descriptor(agent_type)
        .is_some_and(|agent| agent.model_override == AgentModelOverride::Supported)
}

/// The thinking levels an Agent can be started with, or none.
pub fn launch_efforts(agent_type: &str) -> &'static [&'static str] {
    agent_descriptor(agent_type)
        .and_then(effort_rule)
        .map_or(&[], |(_, allowed)| allowed)
}

/// The ID in a line of `agy models`, which is the ID, a tab and a name. Such a
/// line was also saved as the model in profiles and settings.
pub fn listed_model_id(line: &str) -> &str {
    line.split('\t').next().unwrap_or_default().trim()
}

/// A model reaches a command line, so it may only look like the name of one.
pub fn valid_launch_model(model: &str) -> bool {
    model.len() <= MAX_MODEL_BYTES
        && model.starts_with(|first: char| first.is_ascii_alphanumeric())
        && model
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_./:+@[]=,".contains(&byte))
}

pub fn with_launch_choices(
    agent_type: &str,
    config: &Value,
    model: Option<&str>,
    effort: Option<&str>,
) -> Result<Value, String> {
    let agent = known(agent_type)?;
    let name = agent.display_name;
    let mut config = config.clone();
    let values = config
        .as_object_mut()
        .ok_or_else(|| "managedConfig must be an object.".to_string())?;
    if let Some(model) = model {
        if !chooses_launch_model(agent_type) {
            return Err(format!("{name} cannot be started with a chosen model."));
        }
        if !valid_launch_model(model) {
            return Err(format!("This is not the name of a model of {name}."));
        }
        values.insert("model".into(), json!(model));
    }
    if let Some(effort) = effort {
        let (key, allowed) = effort_rule(agent)
            .ok_or_else(|| format!("{name} cannot be started with a chosen thinking level."))?;
        if !allowed.contains(&effort) {
            return Err(format!(
                "{name} does not know this thinking level. It takes: {}.",
                allowed.join(", ")
            ));
        }
        values.insert(key.into(), json!(effort));
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_descriptor::AGENT_DESCRIPTORS;
    use crate::managed_agent_launch::build_managed_agent_launch;

    fn arguments(agent: &str, config: Value, model: Option<&str>, effort: Option<&str>) -> String {
        let config = with_launch_choices(agent, &config, model, effort).unwrap();
        let launch = build_managed_agent_launch(agent, &config).unwrap();
        launch.arguments.join(" ")
    }

    #[test]
    fn choices_replace_only_the_values_of_the_profile_they_name() {
        let saved = json!({"model":"opus","effort":"low","permissionMode":"plan"});
        let plain = arguments("claude", saved.clone(), None, None);
        assert!(plain.contains("--model opus") && plain.contains("--effort low"));
        let chosen = arguments("claude", saved.clone(), Some("sonnet"), None);
        assert!(chosen.contains("--model sonnet") && chosen.contains("--effort low"));
        assert!(chosen.contains("--permission-mode plan"));
        let chosen = arguments("claude", saved, None, Some("max"));
        assert!(chosen.contains("--model opus") && chosen.contains("--effort max"));
        let codex = arguments("codex", json!({}), Some("gpt-5.5"), Some("xhigh"));
        assert!(codex.contains("--model gpt-5.5"));
        assert!(codex.contains("model_reasoning_effort=xhigh"), "{codex}");
        assert!(arguments("pi", json!({}), None, Some("off")).contains("--thinking off"));
        assert!(arguments("amp", json!({}), None, Some("ultra")).contains("--mode ultra"));
    }

    #[test]
    fn every_offered_choice_reaches_the_command_line() {
        for agent in AGENT_DESCRIPTORS {
            let plain = arguments(agent.id, json!({}), None, None);
            if chooses_launch_model(agent.id) {
                let chosen = arguments(agent.id, json!({}), Some("vendor/m-1"), None);
                assert!(chosen.contains("vendor/m-1"), "{}", agent.id);
            }
            for effort in launch_efforts(agent.id) {
                let chosen = arguments(agent.id, json!({}), None, Some(effort));
                assert!(chosen != plain && chosen.contains(effort), "{}", agent.id);
            }
        }
    }

    #[test]
    fn what_an_agent_does_not_take_is_refused_with_a_reason() {
        let refused = |agent: &str, model: Option<&str>, effort: Option<&str>| {
            with_launch_choices(agent, &json!({}), model, effort).unwrap_err()
        };
        assert!(refused("amp", Some("opus"), None).contains("chosen model"));
        assert!(refused("opencode2", Some("a/b"), None).contains("chosen model"));
        assert!(refused("cursor", None, Some("high")).contains("chosen thinking level"));
        assert!(refused("claude", None, Some("ultra")).contains("low, medium, high, xhigh, max"));
        for model in ["", "-p", "a b", "a\"b", "a%PATH%", "a;b", "a\nb", "模型"] {
            assert!(
                refused("claude", Some(model), None).contains("name of a model"),
                "{model}"
            );
        }
        for model in ["sonnet[1m]", "openai/gpt-5.5", "glm-4.6:cloud"] {
            assert!(valid_launch_model(model), "{model}");
        }
    }
}
