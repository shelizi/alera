//! Searchable Settings selector, including preservation of older Host values.
use super::*;
use gpui_kit::component::{
    searchable_list::{SearchableListItem, SearchableVec},
    select::{Select, SelectEvent, SelectState},
    IndexPath,
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct SettingsSelectChoice {
    value: String,
    label: gpui::SharedString,
    legacy: bool,
}

impl SearchableListItem for SettingsSelectChoice {
    type Value = String;

    fn title(&self) -> gpui::SharedString {
        self.label.clone()
    }

    fn value(&self) -> &String {
        &self.value
    }

    fn disabled(&self) -> bool {
        self.legacy
    }

    fn matches(&self, query: &str) -> bool {
        let label = self.label.to_lowercase();
        let value = self.value.to_lowercase();
        query.to_lowercase().split_whitespace().all(|term| {
            label.contains(term) || value.contains(term)
        })
    }
}

fn settings_select_choices(
    selected: &str,
    choices: impl IntoIterator<Item = (String, gpui::SharedString)>,
) -> Vec<SettingsSelectChoice> {
    let mut choices = choices.into_iter().map(|(value, label)| {
        SettingsSelectChoice { value, label, legacy: false }
    }).collect::<Vec<_>>();
    if !choices.iter().any(|choice| choice.value == selected) {
        choices.insert(0, SettingsSelectChoice {
            value: selected.to_owned(), label: selected.to_owned().into(), legacy: true,
        });
    }
    choices
}

#[cfg(test)]
mod native_select_binding_tests {
    use super::*;

    #[test]
    fn gpui_refactor_selector_preserves_catalog_order_and_searches_value_and_label() {
        let choices = settings_select_choices(
            "retired",
            [
                ("midnight-nightly".to_owned(), "Midnight blue".into()),
                ("dawn-stable".to_owned(), "Morning orange".into()),
            ],
        );
        assert_eq!(
            choices.iter().map(|choice| choice.value.as_str()).collect::<Vec<_>>(),
            ["retired", "midnight-nightly", "dawn-stable"],
        );
        assert!(choices[0].disabled());
        assert!(choices[1].matches("BLUE nightly"));
        assert!(!choices[2].matches("BLUE nightly"));
    }

    #[test]
    fn theme_search_matches_case_insensitive_multiple_terms() {
        let choice = SettingsSelectChoice {
            value: "GitHub Dark Dimmed".into(),
            label: "GitHub Dark Dimmed".into(),
            legacy: false,
        };
        assert!(choice.matches("DIMMED github"));
        assert!(choice.matches("  "));
        assert!(!choice.matches("github light"));
    }

    #[test]
    fn unknown_host_selection_is_preserved_but_not_writable() {
        let choices = settings_select_choices("legacy-theme", [("dark".to_owned(), "Dark".into())]);
        assert_eq!(choices[0].value, "legacy-theme");
        assert!(choices[0].disabled());
        assert!(!choices[1].disabled());
        let known = settings_select_choices("dark", [("dark".to_owned(), "Dark".into())]);
        assert_eq!(known.len(), 1);
        assert!(!known[0].disabled());
    }
}

type SettingsSelectDelegate = SearchableVec<SettingsSelectChoice>;

#[derive(IntoElement)]
pub(super) struct NativeSettingsSelect {
    owner: gpui::WeakEntity<Workbench>,
    path: &'static str,
    label: gpui::SharedString,
    search_placeholder: gpui::SharedString,
    choices: Vec<SettingsSelectChoice>,
    selected: String,
    searchable: bool,
}

struct NativeSettingsSelectBinding {
    select: Entity<SelectState<SettingsSelectDelegate>>,
    choices: Vec<SettingsSelectChoice>,
    expected: String,
    _subscription: gpui::Subscription,
}

impl NativeSettingsSelect {
    pub(super) fn new(
        owner: gpui::WeakEntity<Workbench>,
        path: &'static str,
        label: impl Into<gpui::SharedString>,
        search_placeholder: impl Into<gpui::SharedString>,
        selected: &str,
        choices: impl IntoIterator<Item = (String, gpui::SharedString)>,
        searchable: bool,
    ) -> Self {
        // Preserve older Host values that are absent from today's catalog.
        let choices = settings_select_choices(selected, choices);
        Self {
            owner, path, label: label.into(), search_placeholder: search_placeholder.into(),
            choices, selected: selected.to_owned(), searchable,
        }
    }
}

impl gpui::RenderOnce for NativeSettingsSelect {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let owner = self.owner.clone();
        let path = self.path;
        let choices = self.choices.clone();
        let expected = self.selected.clone();
        let searchable = self.searchable;
        let binding = window.use_keyed_state(format!("native-settings-select-{path}"), cx, |window, cx| {
            let selected_index = choices.iter().position(|choice| choice.value == expected)
                .map(|row| IndexPath::default().row(row));
            let select = cx.new(|cx| SelectState::new(
                SearchableVec::new(choices.clone()), selected_index, window, cx,
            ).searchable(searchable));
            let subscription = cx.subscribe_in(&select, window,
                move |this: &mut NativeSettingsSelectBinding, _, event: &SelectEvent<SettingsSelectDelegate>, _, cx| {
                    let SelectEvent::Confirm(Some(value)) = event else { return; };
                    if value != &this.expected && this.choices.iter().any(|choice| {
                        !choice.legacy && &choice.value == value
                    }) {
                        let _ = owner.update(cx, |view, cx| {
                            let current = view.native_settings.get(path)
                                .or_else(|| view.settings_extra_values.get(path).cloned());
                            if view.settings_section.is_some()
                                && view.shared_catalog_state() == CatalogHostState::Ready
                                && current.as_ref().and_then(|value| value.as_str()) == Some(this.expected.as_str())
                            {
                                view.change_shared_desktop_setting(path, serde_json::json!(value), cx);
                            }
                        });
                    }
                    // A rejected or stale change cannot replace the Host value.
                    cx.notify();
                });
            NativeSettingsSelectBinding { select, choices, expected, _subscription: subscription }
        });
        let replace_items = binding.read(cx).choices != self.choices;
        let selection_changed = binding.read(cx).expected != self.selected
            || binding.read(cx).select.read(cx).selected_value() != Some(&self.selected);
        if replace_items || selection_changed {
            binding.update(cx, |binding, cx| {
                binding.expected = self.selected.clone();
                if replace_items {
                    binding.choices = self.choices;
                    binding.select.update(cx, |state, cx| {
                        state.set_items(SearchableVec::new(binding.choices.clone()), window, cx);
                    });
                }
                binding.select.update(cx, |state, cx| {
                    state.set_selected_value(&binding.expected, window, cx);
                });
            });
        }
        Select::new(&binding.read(cx).select)
            .id(format!("native-settings-select-trigger-{path}"))
            .accessibility_label(self.label)
            .search_placeholder(self.search_placeholder)
            .menu_max_h(px(320.0))
            .w_full()
    }
}
