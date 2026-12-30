//! Pure multi-select Agent type filtering helpers shared by the Agents list,
//! Agents board, and group chat board.
use alera_core::agent_descriptor::canonical_agent_id;
use std::collections::{BTreeMap, BTreeSet};

/// Normalizes a raw wire Agent id using the shared descriptor table. Blank ids
/// map to `"unknown"` so they remain visible and filterable.
pub fn normalize_agent_filter_key(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return "unknown".to_owned();
    }
    canonical_agent_id(&trimmed)
        .unwrap_or(trimmed.as_str())
        .to_owned()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentTypeFilterOption {
    pub key: String,
    pub label: String,
    pub count: usize,
    pub selected: bool,
}

/// Counts items by canonical Agent type before the type filter itself is
/// applied, while keeping selected types visible at count 0 so filtered-out
/// states stay obvious and easy to clear.
pub fn build_agent_type_filter_options<'a>(
    raw_types: impl IntoIterator<Item = &'a str>,
    selected: &BTreeSet<String>,
    label_for_key: impl Fn(&str) -> String,
) -> Vec<AgentTypeFilterOption> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for raw in raw_types {
        *counts.entry(normalize_agent_filter_key(raw)).or_insert(0) += 1;
    }
    for key in selected {
        counts.entry(normalize_agent_filter_key(key)).or_insert(0);
    }
    let mut options: Vec<AgentTypeFilterOption> = counts
        .into_iter()
        .map(|(key, count)| {
            let is_selected = selected.contains(&key);
            let label = label_for_key(&key);
            AgentTypeFilterOption {
                key,
                label,
                count,
                selected: is_selected,
            }
        })
        .collect();
    options.sort_by(|a, b| {
        let a_unknown = a.key == "unknown";
        let b_unknown = b.key == "unknown";
        a_unknown
            .cmp(&b_unknown)
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
            .then_with(|| a.key.cmp(&b.key))
    });
    options
}

pub fn matches_agent_type_filter(raw: &str, selected: &BTreeSet<String>) -> bool {
    selected.is_empty() || selected.contains(&normalize_agent_filter_key(raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalizes_aliases_and_keeps_unknown_types_filterable() {
        assert_eq!(normalize_agent_filter_key(" Antigravity "), "agy");
        assert_eq!(normalize_agent_filter_key("Claude"), "claude");
        assert_eq!(normalize_agent_filter_key("custom-bot"), "custom-bot");
        assert_eq!(normalize_agent_filter_key("   "), "unknown");
    }

    #[test]
    fn keeps_selected_absent_types_at_zero_and_sorts_unknown_last() {
        let selected = BTreeSet::from(["devin".to_owned(), "claude".to_owned()]);
        let options = build_agent_type_filter_options(
            ["claude", "antigravity", "agy", "", "custom"],
            &selected,
            |key| match key {
                "claude" => "Claude Code".to_owned(),
                "agy" => "Antigravity".to_owned(),
                "devin" => "Devin".to_owned(),
                "unknown" => "Unknown".to_owned(),
                other => other.to_owned(),
            },
        );
        let summary: Vec<_> = options
            .iter()
            .map(|o| (o.key.as_str(), o.count, o.selected))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("agy", 2, false),
                ("claude", 1, true),
                ("custom", 1, false),
                ("devin", 0, true),
                ("unknown", 1, false),
            ]
        );
        assert!(matches_agent_type_filter("Claude", &selected));
        assert!(!matches_agent_type_filter("codex", &selected));
        assert!(matches_agent_type_filter("codex", &BTreeSet::new()));
    }
}
