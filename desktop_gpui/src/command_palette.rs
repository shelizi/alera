//! Classic command-palette matching and selection, independent of GPUI.
use crate::shared_keyboard::{ClassicShortcut, SharedKeyboardSettings, CLASSIC_SHORTCUTS};
use crate::workbench_panes::PaneSlot;
use crate::workbench_tabs::WorkbenchTabIdentity;

pub const MAX_PALETTE_RESULTS: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteOrigin {
    pub workspace_generation: u64,
    pub pane: PaneSlot,
    pub active: Option<WorkbenchTabIdentity>,
    pub tabs: Vec<WorkbenchTabIdentity>,
    pub dashboard: bool,
    pub obscured_primary: bool,
    pub primary_preview_ticket: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PaletteSplitOrigin<'a> {
    Preview(u64),
    Mixed(&'a WorkbenchTabIdentity),
}

impl PaletteOrigin {
    pub fn matches(&self, current: &Self) -> bool {
        self == current
    }

    pub fn split_origin(&self) -> Option<PaletteSplitOrigin<'_>> {
        if self.dashboard {
            return None;
        }
        if self.pane == PaneSlot::Primary {
            if let Some(ticket) = self.primary_preview_ticket {
                return Some(PaletteSplitOrigin::Preview(ticket));
            }
            if self.obscured_primary {
                return None;
            }
        }
        self.active.as_ref().map(PaletteSplitOrigin::Mixed)
    }
}

#[derive(Debug, Clone)]
pub struct PaletteMatch {
    pub definition: &'static ClassicShortcut,
    pub score: i64,
    pub label: String,
    pub description: String,
    pub binding: String,
}

/// Preserve Classic ranking. Also accept exact currently effective chords and
/// stable IDs, so searching by a personalized shortcut remains discoverable.
pub fn palette_matches(
    query: &str,
    keyboard: &SharedKeyboardSettings,
    mac: bool,
    localize: impl Fn(&str) -> String,
) -> Vec<PaletteMatch> {
    let query = query.trim().to_lowercase();
    let mut matches: Vec<_> = CLASSIC_SHORTCUTS
        .iter()
        .filter(|def| def.connected && def.id != "openCommandPalette")
        .filter_map(|definition| {
            let label = localize(definition.label);
            let description = localize(definition.description);
            let binding = keyboard
                .effective(definition, mac)
                .iter()
                .map(|chord| chord.display(mac))
                .collect::<Vec<_>>()
                .join(" / ");
            let score = score(
                definition,
                &query,
                &label,
                &description,
                &localize(definition.group),
                &binding,
            )?;
            Some(PaletteMatch {
                definition,
                score,
                label,
                description,
                binding,
            })
        })
        .collect();
    matches.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| {
                left.definition
                    .label
                    .to_ascii_lowercase()
                    .cmp(&right.definition.label.to_ascii_lowercase())
            })
            .then_with(|| left.definition.id.cmp(right.definition.id))
    });
    matches.truncate(MAX_PALETTE_RESULTS);
    matches
}

fn score(
    def: &ClassicShortcut,
    query: &str,
    label: &str,
    description: &str,
    group: &str,
    binding: &str,
) -> Option<i64> {
    if query.is_empty() {
        return Some(0);
    }
    let english_label = def.label.to_lowercase();
    let localized_label = label.to_lowercase();
    if english_label == query || localized_label == query {
        return Some(100_000);
    }
    if english_label.starts_with(query) || localized_label.starts_with(query) {
        return Some(90_000);
    }
    let binding = binding.to_lowercase();
    if !binding.is_empty() && binding.split(" / ").any(|chord| chord == query) {
        return Some(88_000);
    }
    let keyword_score = def
        .keywords
        .iter()
        .map(|keyword| {
            let keyword = keyword.to_lowercase();
            if keyword == query {
                85_000
            } else if keyword.starts_with(query) {
                80_000
            } else if keyword.contains(query) {
                70_000
            } else {
                0
            }
        })
        .max()
        .unwrap_or(0);
    if keyword_score > 0 {
        return Some(keyword_score);
    }
    // Acronyms such as NTT should select New Terminal Tab before an
    // accidental subsequence in a long description or a numbered tab ID.
    let initials: String = english_label
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .collect();
    if initials == query {
        return Some(65_000);
    }
    let haystack = format!(
        "{} {} {} {} {} {} {} {}",
        english_label,
        def.description.to_lowercase(),
        def.group.to_lowercase(),
        localized_label,
        description.to_lowercase(),
        group.to_lowercase(),
        def.id.to_lowercase(),
        binding
    );
    if let Some(index) = haystack.find(query) {
        return Some(60_000 - haystack[..index].chars().count().min(999) as i64);
    }
    fuzzy_score(&haystack, query).map(|value| 1_000 + value)
}

fn fuzzy_score(candidate: &str, query: &str) -> Option<i64> {
    let mut chars = candidate.chars().enumerate();
    let mut previous = None;
    let mut next = 0;
    let mut score = 0;
    for wanted in query.chars() {
        let (index, _) = chars.find(|(_, ch)| *ch == wanted)?;
        if index == next {
            score += 20;
        }
        if let Some(previous) = previous {
            score -= (index - previous - 1) as i64 * 5;
        }
        previous = Some(index);
        next = index + 1;
    }
    Some(score)
}

/// IDs, not row offsets, survive a redraw. A stale query, disappearing
/// command or changed workspace never silently executes a different row.
#[derive(Debug, Default, Clone)]
pub struct PaletteSelection {
    query: String,
    selected: Option<&'static str>,
}

impl PaletteSelection {
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn reset(&mut self, query: &str, enabled: &[&'static str]) {
        self.query = query.to_owned();
        self.selected = enabled.first().copied();
    }

    pub fn selected(&self) -> Option<&'static str> {
        self.selected
    }

    pub fn move_by(&mut self, delta: i32, enabled: &[&'static str]) -> Option<&'static str> {
        if enabled.is_empty() {
            self.selected = None;
            return None;
        }
        let index = self
            .selected
            .and_then(|selected| enabled.iter().position(|id| *id == selected));
        let next = match index {
            Some(index) => {
                (index as i64 + i64::from(delta)).rem_euclid(enabled.len() as i64) as usize
            }
            None if delta < 0 => enabled.len() - 1,
            None => 0,
        };
        self.selected = Some(enabled[next]);
        self.selected
    }

    pub fn can_execute(&self, query: &str, id: &str, enabled: &[&str]) -> bool {
        self.query == query && enabled.contains(&id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared_keyboard::{OVERRIDES, TERMINAL_POLICY};
    use serde_json::json;

    fn settings() -> SharedKeyboardSettings {
        SharedKeyboardSettings::from_values(
            json!({
                (OVERRIDES): {"closeTab": [], "newTerminalTab": ["Mod+F8"]},
                (TERMINAL_POLICY): "terminalFirst"
            })
            .as_object()
            .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn palette_uses_supported_registry_excluding_self_and_preserves_disabled_chords() {
        let matches = palette_matches("", &settings(), false, str::to_owned);
        assert_eq!(
            matches.len(),
            CLASSIC_SHORTCUTS
                .iter()
                .filter(|def| def.connected && def.id != "openCommandPalette")
                .count()
        );
        assert!(matches.iter().all(|entry| entry.definition.connected));
        assert!(!matches
            .iter()
            .any(|entry| entry.definition.id == "openCommandPalette"));
        assert!(matches
            .windows(2)
            .all(|pair| pair[0].definition.label.to_ascii_lowercase()
                <= pair[1].definition.label.to_ascii_lowercase()));
        assert_eq!(
            matches
                .iter()
                .find(|entry| entry.definition.id == "closeTab")
                .unwrap()
                .binding,
            ""
        );
        assert_eq!(
            matches
                .iter()
                .find(|entry| entry.definition.id == "newTerminalTab")
                .unwrap()
                .binding,
            "Ctrl+F8"
        );
    }

    #[test]
    fn ranking_supports_classic_keywords_fuzzy_localized_and_custom_keys() {
        let settings = settings();
        let best = |query: &str| {
            palette_matches(query, &settings, false, |source| {
                if source == "Open Settings" {
                    "開啟設定".into()
                } else {
                    source.to_owned()
                }
            })
            .first()
            .map(|entry| entry.definition.id)
        };
        assert_eq!(best("open settings"), Some("openSettings"));
        assert_eq!(best("preferences"), Some("openSettings"));
        assert_eq!(best("開啟設定"), Some("openSettings"));
        assert_eq!(best("ctrl+f8"), Some("newTerminalTab"));
        assert_eq!(best("ntt"), Some("newTerminalTab"));
        assert_eq!(best("zzzzzzzzzz"), None);
    }

    #[test]
    fn selection_wraps_and_never_executes_stale_queries_or_removed_rows() {
        let mut selection = PaletteSelection::default();
        let enabled = ["openSettings", "closeTab", "newTerminalTab"];
        selection.reset("", &enabled);
        assert_eq!(selection.move_by(-1, &enabled), Some("newTerminalTab"));
        assert_eq!(selection.move_by(1, &enabled), Some("openSettings"));
        assert!(!selection.can_execute("new", "openSettings", &enabled));
        assert!(!selection.can_execute("", "openSettings", &enabled[1..]));
        assert!(selection.can_execute("", "closeTab", &enabled));
        selection.reset("new", &enabled[2..]);
        assert_eq!(selection.selected(), Some("newTerminalTab"));
        assert_eq!(selection.move_by(1, &[]), None);
        assert!(!selection.can_execute("new", "newTerminalTab", &[]));
    }

    #[test]
    fn origin_rejects_workspace_pane_tab_order_and_visibility_changes() {
        let tab = WorkbenchTabIdentity::Editor {
            editor_epoch: 4,
            instance: 2,
        };
        let origin = PaletteOrigin {
            workspace_generation: 5,
            pane: PaneSlot::Primary,
            active: Some(tab.clone()),
            tabs: vec![tab],
            dashboard: false,
            obscured_primary: false,
            primary_preview_ticket: None,
        };
        assert!(origin.matches(&origin.clone()));
        let mut changed = origin.clone();
        changed.workspace_generation += 1;
        assert!(!origin.matches(&changed));
        changed = origin.clone();
        changed.pane = PaneSlot::Secondary;
        assert!(!origin.matches(&changed));
        changed = origin.clone();
        changed.active = Some(WorkbenchTabIdentity::Editor {
            editor_epoch: 5,
            instance: 2,
        });
        assert!(!origin.matches(&changed));
        changed = origin.clone();
        changed.tabs.push(WorkbenchTabIdentity::GitHistory);
        assert!(!origin.matches(&changed));
        changed = origin.clone();
        changed.obscured_primary = true;
        assert!(!origin.matches(&changed));
    }

    #[test]
    fn split_origin_preserves_exact_preview_instead_of_the_obscured_editor() {
        let tab = WorkbenchTabIdentity::Editor {
            editor_epoch: 4,
            instance: 2,
        };
        let mut origin = PaletteOrigin {
            workspace_generation: 5,
            pane: PaneSlot::Primary,
            active: Some(tab.clone()),
            tabs: vec![tab.clone()],
            dashboard: false,
            obscured_primary: true,
            primary_preview_ticket: Some(10),
        };
        assert_eq!(origin.split_origin(), Some(PaletteSplitOrigin::Preview(10)));
        let mut changed = origin.clone();
        changed.primary_preview_ticket = Some(11);
        assert!(!origin.matches(&changed));
        changed.primary_preview_ticket = None;
        assert_eq!(changed.split_origin(), None);
        origin.active = None;
        origin.tabs.clear();
        assert_eq!(origin.split_origin(), Some(PaletteSplitOrigin::Preview(10)));
        origin.pane = PaneSlot::Secondary;
        origin.active = Some(tab.clone());
        assert_eq!(origin.split_origin(), Some(PaletteSplitOrigin::Mixed(&tab)));
        origin.dashboard = true;
        assert_eq!(origin.split_origin(), None);
    }
}
