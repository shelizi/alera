//! Shared ordered fallback list format for choosing an Agent.
//! Free of runtime/sqlite features so Core, Host, CLI, and GPUI share one contract.
use crate::agent_descriptor::canonical_agent_id;
use crate::managed_agent_launch::{chooses_launch_model, launch_efforts, valid_launch_model};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

pub const DISPATCH_ORDER_PATH: &str = "agents.dispatchOrder";
pub const MAX_AGENT_ORDER_ENTRIES: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentOrderEntry {
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_work_types: Vec<String>,
}

pub fn validate_agent_order(entries: &[AgentOrderEntry]) -> Result<(), String> {
    if entries.len() > MAX_AGENT_ORDER_ENTRIES {
        return Err(format!(
            "At most {MAX_AGENT_ORDER_ENTRIES} agents are allowed in the order."
        ));
    }
    let mut seen = HashSet::new();
    for entry in entries {
        if entry.agent != entry.agent.trim() {
            return Err("Agent id must not have leading or trailing whitespace.".into());
        }
        let canonical = canonical_agent_id(&entry.agent)
            .ok_or_else(|| format!("Unknown agent id: {}.", entry.agent))?;
        if let Some(model) = entry.model.as_deref() {
            if model.is_empty() || model != model.trim() {
                return Err("Model id must be a non-empty string without outer whitespace.".into());
            }
            if !chooses_launch_model(canonical) {
                return Err(format!(
                    "{canonical} does not support choosing a launch model."
                ));
            }
            if !valid_launch_model(model) {
                return Err(format!("Invalid launch model id for {canonical}: {model}."));
            }
        }
        if let Some(effort) = entry.effort.as_deref() {
            if effort.is_empty() || effort != effort.trim() {
                return Err("Effort must be a non-empty string without outer whitespace.".into());
            }
            let allowed = launch_efforts(canonical);
            if !allowed.contains(&effort) {
                return Err(if allowed.is_empty() {
                    format!("{canonical} does not support choosing a thinking level.")
                } else {
                    format!(
                        "{canonical} does not support thinking level {effort}. Allowed: {}.",
                        allowed.join(", ")
                    )
                });
            }
        }
        let key = (canonical, entry.model.as_deref(), entry.effort.as_deref());
        if entry.excluded_work_types.len() > 20
            || !entry
                .excluded_work_types
                .iter()
                .all(|kind| valid_work_type(kind))
        {
            return Err("Work types must be ASCII identifiers of at most 40 characters.".into());
        }
        if !seen.insert(key) {
            return Err(format!("Duplicate entry for {canonical} in agent order."));
        }
    }
    Ok(())
}

pub fn valid_work_type(kind: &str) -> bool {
    !kind.is_empty()
        && kind.len() <= 40
        && kind
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub fn parse_agent_order(value: &Value) -> Result<Vec<AgentOrderEntry>, String> {
    let entries: Vec<AgentOrderEntry> = serde_json::from_value(value.clone())
        .map_err(|_| "Expected an array of {agent, model?, effort?} entries.".to_string())?;
    validate_agent_order(&entries)?;
    Ok(entries)
}

pub fn validate_agent_order_json(value: &Value) -> bool {
    parse_agent_order(value).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_valid_ordered_entries_and_empty_list() {
        assert!(validate_agent_order_json(&json!([])));
        let valid = json!([
            {"agent": "claude", "model": "sonnet", "effort": "high"},
            {"agent": "claude", "model": "opus"},
            {"agent": "codex", "effort": "medium"},
            {"agent": "antigravity"}
        ]);
        let parsed = parse_agent_order(&valid).unwrap();
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].model.as_deref(), Some("sonnet"));
        assert_eq!(parsed[3].model, None);
        assert_eq!(parsed[3].effort, None);
    }

    #[test]
    fn rejects_invalid_agents_duplicates_options_and_oversized_lists() {
        for bad in [
            json!({}),
            json!("claude"),
            json!([{"agent": "unknown"}]),
            json!([{"agent": " claude"}]),
            json!([{"agent": "claude", "extra": true}]),
            json!([{"agent": "claude", "model": ""}]),
            json!([{"agent": "claude", "effort": "turbo"}]),
            json!([{"agent": "claude"}, {"agent": "claude"}]),
            json!([{"agent": "agy"}, {"agent": "antigravity"}]),
        ] {
            assert!(!validate_agent_order_json(&bad), "{bad}");
        }
        let max_entries: Vec<_> = (0..MAX_AGENT_ORDER_ENTRIES)
            .map(|i| json!({"agent": "claude", "model": format!("model-{i}")}))
            .collect();
        assert!(validate_agent_order_json(&Value::Array(
            max_entries.clone()
        )));
        let mut too_many = max_entries;
        too_many.push(json!({"agent": "codex"}));
        assert!(!validate_agent_order_json(&Value::Array(too_many)));
    }
}
