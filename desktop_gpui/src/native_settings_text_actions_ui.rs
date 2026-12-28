//! Text Actions page: the list on the left, one editor on the right.
use super::*;
use crate::native_settings_resource_layout::{
    confirm_settings_action, detail_group, empty_state, field, master_detail, master_header,
    master_item, stacked_field,
};
use crate::native_settings_row::{setting_note, setting_row, setting_switch_row, CONTROL_WIDTH};

/// The one saved reasoning choice that applies to the action's own model.
fn saved_reasoning(action: &TextActionConfig) -> Option<&str> {
    let model = action.model_override.as_deref().unwrap_or_default();
    action.reasoning_by_model.get(model).map(String::as_str)
}

impl Workbench {
    pub(super) fn text_action_draft_changed(&self, cx: &App) -> bool {
        let state = &self.text_action_settings;
        state.draft.as_ref().is_some_and(|draft| {
            let (name, prompt, enabled) = &draft.original;
            state.name.read(cx).query() != name
                || state.prompt.read(cx).query() != prompt
                || draft.enabled != *enabled
        })
    }

    /// Open the action that was selected before a reload, or the first one.
    pub(super) fn sync_text_action_draft(&mut self, prefer: Option<String>, cx: &mut Context<Self>) {
        let Some(snapshot) = self.text_action_settings.snapshot.as_ref() else { return };
        let id = prefer
            .filter(|id| snapshot.actions.iter().any(|action| &action.id == id))
            .or_else(|| snapshot.actions.first().map(|action| action.id.clone()));
        match id {
            Some(id) => self.begin_text_action_draft(Some(id), cx),
            None => self.text_action_settings.draft = None,
        }
    }

    fn select_text_action(
        &mut self,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.text_action_settings.busy {
            return;
        }
        if !self.text_action_draft_changed(cx) {
            self.begin_text_action_draft(id, cx);
            return;
        }
        let locale = self.settings_menu_locale;
        confirm_settings_action(
            tr(locale, "Discard Unsaved Changes?"),
            tr(locale, "The changes to this text action have not been saved."),
            tr(locale, "Discard"),
            tr(locale, "Cancel"),
            true,
            move |view, _, cx| view.begin_text_action_draft(id.clone(), cx),
            window,
            cx,
        );
    }

    fn confirm_text_action_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.settings_menu_locale;
        let state = &self.text_action_settings;
        let Some(id) = state.draft.as_ref().and_then(|draft| draft.id.clone()) else { return };
        let revision = state.snapshot.as_ref().map(|snapshot| snapshot.revision);
        confirm_settings_action(
            tr(locale, "Delete Text Action"),
            tr(locale, "This action and its settings will be removed."),
            tr(locale, "Delete"),
            tr(locale, "Cancel"),
            true,
            move |view, _, cx| {
                let current = view.text_action_settings.snapshot.as_ref();
                if current.map(|snapshot| snapshot.revision) == revision {
                    view.apply_text_action_edit(TextActionEdit::Delete { id: id.clone() }, cx);
                }
            },
            window,
            cx,
        );
    }

    fn move_text_action(&mut self, direction: i8, cx: &mut Context<Self>) {
        let draft = self.text_action_settings.draft.as_ref();
        if self.text_action_draft_changed(cx) {
            return;
        }
        if let Some(id) = draft.and_then(|draft| draft.id.clone()) {
            self.apply_text_action_edit(TextActionEdit::Move { id, direction }, cx);
        }
    }

    pub(crate) fn render_text_actions_page(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let state = &self.text_action_settings;
        let status = (!state.status.is_empty()).then(|| {
            div()
                .px_4()
                .pb_4()
                .child(setting_note(tr_message(self.settings_menu_locale, &state.status)))
        });
        let detail = match &state.draft {
            Some(draft) => self.render_text_action_editor(draft, cx),
            None => div().into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .child(master_detail(self.render_text_action_list(cx), detail))
            .children(status)
            .into_any_element()
    }

    fn render_text_action_list(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.text_action_settings;
        let ready = !state.busy && state.snapshot.is_some();
        let actions = state
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.actions.as_slice())
            .unwrap_or_default();
        let selected = state.draft.as_ref().and_then(|draft| draft.id.as_deref());
        let rows = actions
            .iter()
            .enumerate()
            .map(|(index, action)| {
                let id = action.id.clone();
                master_item(
                    ("text-action-row", index),
                    action.name.clone(),
                    tr(locale, if action.enabled { "Enabled" } else { "Disabled" }),
                    selected == Some(action.id.as_str()),
                    ready,
                )
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.select_text_action(Some(id.clone()), window, cx)
                }))
            })
            .collect::<Vec<_>>();
        let empty = rows.is_empty() && ready;
        let add = native_components::compact_action(
            "text-action-new",
            tr(locale, "New Action"),
            ready && actions.len() < 256,
        )
        .on_click(cx.listener(|view, _, window, cx| view.select_text_action(None, window, cx)));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(master_header(tr(locale, "Text Actions"), add))
            .children(rows)
            .when(empty, |list| {
                list.child(empty_state(
                    tr(locale, "No text actions"),
                    tr(locale, "Create an action to replace selected text with AI."),
                ))
            })
            .when(state.snapshot.is_none() && !state.busy, |list| {
                list.child(
                    native_components::compact_action(
                        "text-actions-refresh",
                        tr(locale, "Refresh"),
                        true,
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.text_action_settings.draft = None;
                        view.refresh_text_action_settings(cx);
                    })),
                )
            })
            .into_any_element()
    }

    fn render_text_action_editor(&self, draft: &Draft, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.text_action_settings;
        let ready = !state.busy && state.snapshot.is_some();
        let action = draft.id.as_deref().and_then(|id| {
            state
                .snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.actions.iter().find(|action| action.id == id))
        });
        let details = detail_group(
            tr(locale, "Action"),
            tr(locale, "Define the reusable instruction and its availability."),
            vec![
                setting_row(tr(locale, "Name"), "", CONTROL_WIDTH, field(&state.name))
                    .into_any_element(),
                stacked_field(tr(locale, "Prompt"), "", state.prompt.clone()).into_any_element(),
                setting_switch_row(
                    "text-action-enabled",
                    tr(locale, "Enabled"),
                    tr(locale, "Show this action in the Text Actions menu."),
                    draft.enabled,
                    // The Host always creates an action enabled.
                    ready && draft.id.is_some(),
                    cx.listener(|view, next: &bool, _, cx| {
                        if let Some(draft) = view.text_action_settings.draft.as_mut() {
                            draft.enabled = *next;
                            cx.notify();
                        }
                    }),
                )
                .into_any_element(),
            ],
        );
        let agent = action
            .and_then(|action| action.agent_override.as_deref())
            .map(|id| {
                alera_core::agent_descriptor::agent_descriptor(id)
                    .map_or(id, |agent| agent.display_name)
                    .to_owned()
            })
            .unwrap_or_else(|| tr(locale, "Inherit Global"));
        let model = action
            .and_then(|action| action.model_override.clone())
            .unwrap_or_else(|| tr(locale, "Inherit Global"));
        let reasoning = action
            .and_then(saved_reasoning)
            .map(|level| tr(locale, &alera_gpui_desktop::managed_agent_profile::choice_label("effort", level)))
            .unwrap_or_else(|| tr(locale, "Inherit Global"));
        let agent_rows = [
            ("Agent", "Inherit the global AI Assist agent by default.", agent),
            ("Model", "Inherit the selected model unless overridden.", model),
            ("Reasoning", "Reasoning effort for the effective model.", reasoning),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (title, detail, value))| {
            setting_row(
                tr(locale, title),
                tr(locale, detail),
                CONTROL_WIDTH,
                native_components::select_trigger(("text-action-override", index), value, false)
                    .w_full()
                    .disabled(true),
            )
            .into_any_element()
        })
        .chain(std::iter::once(
            div()
                .p_4()
                .child(setting_note(tr(locale, "These three choices can only be changed in Alera Classic. Saving here keeps them.")))
                .into_any_element(),
        ))
        .collect();
        let agent = detail_group(
            tr(locale, "Agent"),
            tr(locale, "Choose which CLI and model run this action."),
            agent_rows,
        );
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(details)
            .child(agent)
            .child(self.render_text_action_buttons(draft, ready, cx))
            .into_any_element()
    }

    fn render_text_action_buttons(
        &self,
        draft: &Draft,
        ready: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let state = &self.text_action_settings;
        let actions = state
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.actions.as_slice())
            .unwrap_or_default();
        let position = draft
            .id
            .as_deref()
            .and_then(|id| actions.iter().position(|action| action.id == id));
        let clean = !self.text_action_draft_changed(cx);
        let last = actions.len().saturating_sub(1);
        let row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                native_components::action_button(
                    "text-action-save",
                    tr(locale, if state.busy { "Saving" } else { "Save" }),
                    true,
                    false,
                )
                .disabled(!ready)
                .on_click(cx.listener(|view, _, window, cx| {
                    view.save_text_action_draft(window, cx)
                })),
            );
        let Some(position) = position else { return row };
        row.child(
            native_components::action_button(
                "text-action-delete",
                tr(locale, "Delete"),
                false,
                false,
            )
            .disabled(!ready)
            .on_click(cx.listener(|view, _, window, cx| {
                view.confirm_text_action_delete(window, cx)
            })),
        )
        .child(
            icon_button("text-action-up", UiIcon::ArrowUp, tr(locale, "Move Up"), false)
                .disabled(!ready || !clean || position == 0)
                .on_click(cx.listener(|view, _, _, cx| view.move_text_action(-1, cx))),
        )
        .child(
            icon_button("text-action-down", UiIcon::ArrowDown, tr(locale, "Move Down"), false)
                .disabled(!ready || !clean || position == last)
                .on_click(cx.listener(|view, _, _, cx| view.move_text_action(1, cx))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasoning_belongs_to_the_overridden_model() {
        let mut action = TextActionConfig {
            id: "a".into(),
            name: "n".into(),
            prompt: "p".into(),
            enabled: true,
            agent_override: None,
            model_override: Some("m1".into()),
            reasoning_by_model: [("m1".to_owned(), "high".to_owned())].into(),
        };
        assert_eq!(saved_reasoning(&action), Some("high"));
        action.model_override = Some("m2".into());
        assert_eq!(saved_reasoning(&action), None);
    }
}
