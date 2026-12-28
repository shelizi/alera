//! Agent Profiles page: the list on the left, one editor on the right.
use super::*;
use crate::native_settings_resource_layout::{
    detail_group, empty_state, field, master_detail, master_header, master_item, stacked_field,
};
use crate::native_settings_row::{
    setting_dropdown, setting_note, setting_row, setting_switch_row, CONTROL_WIDTH,
};
use alera_gpui_desktop::managed_agent_profile::{
    choice_label, command_preview, prompt_delivery_preview, prompt_delivery_text, prompt_option,
    supports_model, ManagedOption,
};
use gpui::SharedString;

const DISCOVERY_WIDTH: f32 = 220.0;

fn row_subtitle(locale: UiLocale, row: &AgentProfileRow, agent: &str) -> String {
    let mode = tr(locale, if row.managed { "Managed" } else { "Command" });
    format!("{mode}  ·  {agent}")
}

impl Workbench {
    pub(crate) fn render_agent_profiles_page(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let ui = &self.agent_profiles_ui;
        let error = ui.error.clone().map(|error| {
            div()
                .px_4()
                .pb_4()
                .text_xs()
                .text_color(rgb(AGENT_WAITING))
                .child(tr_message(locale, &error))
        });
        let detail = match &ui.editor {
            Some(editor) => self.render_agent_profile_editor(editor, cx),
            None if ui.loading.is_some() || self.agent_profiles_loading => {
                setting_note(tr(locale, "Loading...")).into_any_element()
            }
            None => div().into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .child(master_detail(self.render_agent_profile_list(cx), detail))
            .children(error)
            .into_any_element()
    }

    fn render_agent_profile_list(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let ui = &self.agent_profiles_ui;
        let ready = self.agent_profiles_ready();
        let selected = ui
            .loading
            .as_deref()
            .or_else(|| ui.editor.as_ref().and_then(ProfileEditor::selected_id));
        let default = self.native_settings.default_agent_profile_id.as_deref();
        let default_missing = ready
            && !self.agent_profiles.is_empty()
            && default.is_some_and(|id| self.agent_profiles.iter().all(|row| row.id != id));
        let rows = self
            .agent_profiles
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let agent = agent_descriptor(&row.agent_type);
                let name = agent.map_or(row.agent_type.as_str(), |agent| agent.display_name);
                let is_default = default == Some(row.id.as_str());
                let (open_id, default_id, clone_id) =
                    (row.id.clone(), row.id.clone(), row.id.clone());
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(native_agent_quota_ui::quota_provider_icon(
                        agent.map_or("", |agent| agent.id),
                        16.0,
                    ))
                    .child(
                        div().flex_1().min_w_0().child(
                            master_item(
                                ("agent-profile-row", index),
                                row.name.clone(),
                                row_subtitle(locale, row, name),
                                selected == Some(row.id.as_str()),
                                ready,
                            )
                            .on_click(cx.listener(move |view, _, window, cx| {
                                let id = open_id.clone();
                                view.leave_agent_profile_editor(
                                    move |view, cx| view.open_agent_profile(id.clone(), cx),
                                    window,
                                    cx,
                                );
                            })),
                        ),
                    )
                    .child(
                        icon_button(
                            ("agent-profile-default", index),
                            UiIcon::Check,
                            tr(
                                locale,
                                if is_default { "Default Agent Profile" } else { "Set As Default" },
                            ),
                            is_default,
                        )
                        .disabled(!ready || is_default)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.change_native_default_agent_profile(Some(default_id.clone()), cx);
                        })),
                    )
                    .child(
                        icon_button(
                            ("agent-profile-clone", index),
                            UiIcon::Copy,
                            tr(locale, "Clone Profile"),
                            false,
                        )
                        .disabled(!ready)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            let id = clone_id.clone();
                            view.leave_agent_profile_editor(
                                move |view, cx| view.clone_agent_profile(&id, cx),
                                window,
                                cx,
                            );
                        })),
                    )
            })
            .collect::<Vec<_>>();
        let empty = rows.is_empty() && !self.agent_profiles_loading;
        let add = native_components::compact_action(
            "agent-profile-new",
            tr(locale, "New Profile"),
            ready && self.runtime_bridge.is_some(),
        )
        .on_click(cx.listener(|view, _, window, cx| {
            view.leave_agent_profile_editor(|view, cx| view.new_agent_profile(cx), window, cx);
        }));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(master_header(tr(locale, "Agent Profiles"), add))
            .children(rows)
            .when(empty, |list| {
                list.child(empty_state(
                    tr(locale, "No agent profiles"),
                    tr(locale, "Declare a profile to let a run dispatch work to it."),
                ))
            })
            .when(default_missing, |list| {
                list.child(setting_note(tr(locale, "The default agent profile no longer exists.")))
                    .child(
                        native_components::compact_action(
                            "agent-profile-clear-default",
                            tr(locale, "Clear Default"),
                            true,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.change_native_default_agent_profile(None, cx);
                        })),
                    )
            })
            .into_any_element()
    }

    fn render_agent_profile_editor(
        &self,
        editor: &ProfileEditor,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let ready = self.agent_profiles_ready() && !editor.read_only;
        let mut groups = vec![self.render_agent_profile_launch_group(editor, ready, cx)];
        if editor.managed {
            groups.push(self.render_agent_profile_managed_group(editor, ready, cx));
            let config = editor.draft(cx).map(|draft| draft.managed_config).unwrap_or_default();
            if let Some(warning) = risk_warning(editor.agent, &config) {
                groups.push(
                    div()
                        .flex()
                        .gap_2()
                        .child(icon(UiIcon::Warning, 16.0, AGENT_WAITING))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(rgb(AGENT_WAITING))
                                .child(tr(locale, &warning)),
                        )
                        .into_any_element(),
                );
            }
        }
        groups.push(detail_group(
            tr(locale, "Routing"),
            tr(locale, "Signals the orchestrator reads when planning a run."),
            vec![
                stacked_field(tr(locale, "Description"), "", editor.description.clone())
                    .into_any_element(),
                stacked_field(tr(locale, "Quota Group"), "", editor.quota_group.clone())
                    .child(setting_note(tr(locale, "Profiles sharing a quota group drain the same usage bucket. Alera never measures this; it only avoids falling back inside the same group. Leave empty if unsure.")))
                    .into_any_element(),
            ],
        ));
        if editor.read_only {
            groups.push(
                setting_note(tr(locale, "This profile has text that is too long for this editor. Use the Alera CLI to change it."))
                    .into_any_element(),
            );
        }
        groups.push(self.render_agent_profile_actions(editor, ready, cx));
        if let Some(id) = editor.selected_id() {
            groups.push(self.render_automation_policy_settings("agent", id, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap_4()
            .children(groups)
            .into_any_element()
    }

    fn render_agent_profile_actions(
        &self,
        editor: &ProfileEditor,
        ready: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let position = editor
            .selected_id()
            .and_then(|id| self.agent_profiles.iter().position(|row| row.id == id));
        let last = self.agent_profiles.len().saturating_sub(1);
        let idle = self.agent_profiles_ready();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                native_components::action_button(
                    "agent-profile-save",
                    tr(locale, if self.agent_profiles_ui.busy { "Saving" } else { "Save" }),
                    true,
                    false,
                )
                .disabled(!ready)
                .on_click(cx.listener(|view, _, window, cx| {
                    view.request_agent_profile_save(window, cx);
                })),
            )
            .child(
                native_components::action_button(
                    "agent-profile-remove",
                    tr(locale, "Remove"),
                    false,
                    false,
                )
                .disabled(!idle || position.is_none())
                .on_click(cx.listener(|view, _, window, cx| {
                    view.request_agent_profile_removal(window, cx);
                })),
            )
            .children(position.map(|position| {
                div()
                    .flex()
                    .gap_1()
                    .child(
                        icon_button(
                            "agent-profile-up",
                            UiIcon::ArrowUp,
                            tr(locale, "Move Up"),
                            false,
                        )
                        .disabled(!idle || position == 0)
                        .on_click(cx.listener(|view, _, _, cx| view.move_agent_profile(true, cx))),
                    )
                    .child(
                        icon_button(
                            "agent-profile-down",
                            UiIcon::ArrowDown,
                            tr(locale, "Move Down"),
                            false,
                        )
                        .disabled(!idle || position == last)
                        .on_click(cx.listener(|view, _, _, cx| view.move_agent_profile(false, cx))),
                    )
            }))
            .into_any_element()
    }

    fn render_agent_profile_launch_group(
        &self,
        editor: &ProfileEditor,
        ready: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let adapters = AGENT_DESCRIPTORS
            .iter()
            .map(|agent| (agent.id.to_owned(), SharedString::from(agent.display_name)));
        let modes = [("managed", "Managed"), ("command", "Command")]
            .map(|(id, label)| (id.to_owned(), SharedString::from(tr(locale, label))));
        let mut rows = vec![
            setting_row(tr(locale, "Name"), "", CONTROL_WIDTH, field(&editor.name))
                .into_any_element(),
            setting_row(
                tr(locale, "Adapter Type"),
                "",
                CONTROL_WIDTH,
                setting_dropdown(
                    "agent-profile-adapter",
                    editor.agent.id,
                    adapters,
                    ready,
                    cx.listener(|view, id: &str, _, cx| view.set_agent_profile_adapter(id, cx)),
                ),
            )
            .into_any_element(),
            setting_row(
                tr(locale, "Launch Mode"),
                "",
                CONTROL_WIDTH,
                setting_dropdown(
                    "agent-profile-mode",
                    if editor.managed { "managed" } else { "command" },
                    modes,
                    ready,
                    cx.listener(|view, mode: &str, _, cx| {
                        if let Some(editor) = view.agent_profiles_ui.editor.as_mut() {
                            editor.managed = mode == "managed";
                            cx.notify();
                        }
                    }),
                ),
            )
            .into_any_element(),
        ];
        let command = if editor.managed {
            editor
                .draft(cx)
                .map(|draft| command_preview(editor.agent, &draft.managed_config))
                .unwrap_or_default()
        } else {
            editor.command.read(cx).query().trim().to_owned()
        };
        let test = {
            let command = command.clone();
            native_components::action_button(
                "agent-profile-test",
                tr(locale, "Test Command"),
                false,
                false,
            )
            .disabled(!ready || command.is_empty())
            .on_click(cx.listener(move |view, _, window, cx| {
                view.test_agent_profile_command(command.clone(), window, cx);
            }))
        };
        let test = div().flex().justify_end().child(test);
        if editor.managed {
            rows.push(
                div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(crate::native_settings_row::setting_text(
                        tr(locale, "Command Preview"),
                        tr(locale, "The host quotes these arguments for the actual platform shell."),
                    ))
                    .child(code_text(command))
                    .child(test)
                    .into_any_element(),
            );
        } else {
            let delivery = tr(locale, prompt_delivery_text(editor.agent))
                .replace("{option}", prompt_option(editor.agent).unwrap_or_default());
            rows.push(
                stacked_field(tr(locale, "Command"), "", editor.command.clone())
                    .child(test)
                    .child(setting_note(tr(locale, "Command mode is for advanced or unsupported CLI options. Use an interactive command that can accept a dispatch and report completion.")))
                    .into_any_element(),
            );
            rows.push(
                div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(crate::native_settings_row::setting_text(
                        tr(locale, "Prompt Delivery"),
                        delivery,
                    ))
                    .children(prompt_delivery_preview(editor.agent, &command).map(code_text))
                    .into_any_element(),
            );
        }
        rows.push(
            stacked_field(tr(locale, "Custom Prompt"), "", editor.prompt.clone())
                .into_any_element(),
        );
        detail_group(
            tr(locale, "Profile"),
            tr(locale, "How this agent is launched for a dispatched task."),
            rows,
        )
    }

    fn render_agent_profile_managed_group(
        &self,
        editor: &ProfileEditor,
        ready: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let mut rows = Vec::new();
        if editor.agent.supports_ccs_profile {
            rows.extend(editor.text.get(CCS_PROFILE).map(|input| {
                setting_row(
                    tr(locale, "CCS Profile"),
                    tr(locale, "Leave empty to run Claude directly. A profile launches ccs with the profile first and the same flags after it. CCS points CLAUDE_CONFIG_DIR at its instance directory. Alera writes Claude status hooks into that instance settings.local.json."),
                    CONTROL_WIDTH,
                    field(input),
                )
                .into_any_element()
            }));
        }
        if supports_model(editor.agent) {
            self.push_agent_profile_choices(&mut rows, editor, ManagedChoiceKind::Models, ready, cx);
        }
        if editor.agent.supports_persona {
            self.push_agent_profile_choices(&mut rows, editor, ManagedChoiceKind::Personas, ready, cx);
        }
        let config = editor.draft(cx).map(|draft| draft.managed_config);
        let config = config.as_ref().unwrap_or(&editor.config);
        for option in managed_options(editor.agent, config) {
            if option.key != CCS_PROFILE {
                rows.push(self.render_agent_profile_option(editor, option, ready, cx));
            }
        }
        if !editor.discovery_note.is_empty() {
            rows.push(
                div()
                    .p_4()
                    .child(setting_note(editor.discovery_note.clone()))
                    .into_any_element(),
            );
        }
        detail_group(
            tr(locale, "Managed Options"),
            tr(locale, "Alera builds the interactive command from these agent-specific settings."),
            rows,
        )
    }

    /// A list of known names, a refresh button and a field for an exact name.
    fn push_agent_profile_choices(
        &self,
        rows: &mut Vec<gpui::AnyElement>,
        editor: &ProfileEditor,
        kind: ManagedChoiceKind,
        ready: bool,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        let (key, id, known, title, detail, refresh, exact, exact_detail) = match kind {
            ManagedChoiceKind::Models => (
                MODEL,
                "agent-profile-model",
                &editor.models,
                "Model",
                "Leave as default to use the agent configuration.",
                "Refresh Models",
                "Exact Model ID",
                "Use a model ID that is not in the discovered list.",
            ),
            ManagedChoiceKind::Personas => (
                PERSONA,
                "agent-profile-persona",
                &editor.personas,
                "Persona",
                "Select a known agent persona or enter an exact name.",
                "Refresh Personas",
                "Exact Persona",
                "Use a persona name that is not in the discovered list.",
            ),
        };
        let current = editor.option_text(key, cx);
        let mut choices = vec![(String::new(), SharedString::from(tr(locale, "Agent Default")))];
        choices.extend(known.iter().map(|name| (name.clone(), name.clone().into())));
        if !current.is_empty() && !known.contains(&current) {
            let label = format!("{}: {current}", tr(locale, "Custom"));
            choices.push((current.clone(), label.into()));
        }
        let discoverable = discovery_arguments(editor.agent.id, kind).is_some();
        let controls = div()
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().min_w_0().child(setting_dropdown(
                id,
                &current,
                choices,
                ready,
                cx.listener(move |view, name: &str, _, cx| {
                    view.set_agent_profile_text(key, name, cx)
                }),
            )))
            .children(discoverable.then(|| {
                icon_button(
                    SharedString::from(format!("{id}-refresh")),
                    UiIcon::Refresh,
                    tr(locale, refresh),
                    false,
                )
                .disabled(!ready || editor.discovering.is_some())
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.discover_agent_profile_choices(kind, cx)
                }))
            }));
        rows.push(
            setting_row(tr(locale, title), tr(locale, detail), DISCOVERY_WIDTH, controls)
                .into_any_element(),
        );
        rows.extend(editor.text.get(key).map(|input| {
            setting_row(tr(locale, exact), tr(locale, exact_detail), CONTROL_WIDTH, field(input))
                .into_any_element()
        }));
    }

    fn render_agent_profile_option(
        &self,
        editor: &ProfileEditor,
        option: ManagedOption,
        ready: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let key = option.key;
        let id = SharedString::from(format!("agent-profile-option-{key}"));
        let title = tr(locale, &option.title);
        let detail = if option.description.is_empty() {
            String::new()
        } else {
            tr(locale, option.description)
        };
        match option.control {
            ManagedControl::Text | ManagedControl::Number { .. } => {
                let input = editor.text.get(key).map(field).unwrap_or_else(div);
                setting_row(title, detail, CONTROL_WIDTH, input).into_any_element()
            }
            ManagedControl::Toggle => {
                let checked = editor.config.get(key) == Some(&serde_json::Value::Bool(true));
                setting_switch_row(
                    id,
                    title,
                    detail,
                    checked,
                    ready,
                    cx.listener(move |view, next: &bool, _, cx| {
                        let value = next.then(|| serde_json::json!(true));
                        view.set_agent_profile_option(key, value, cx);
                    }),
                )
                .into_any_element()
            }
            ManagedControl::Choice(allowed) => {
                let mut choices =
                    vec![(String::new(), SharedString::from(tr(locale, "Agent Default")))];
                choices.extend(allowed.iter().map(|value| {
                    let label = tr(locale, &choice_label(key, value));
                    ((*value).to_owned(), SharedString::from(label))
                }));
                let current = option_as_text(editor.config.get(key));
                setting_row(
                    title,
                    detail,
                    CONTROL_WIDTH,
                    setting_dropdown(
                        id,
                        &current,
                        choices,
                        ready,
                        // The empty choice removes the option.
                        cx.listener(move |view, value: &str, _, cx| {
                            let value = (!value.is_empty()).then(|| serde_json::json!(value));
                            view.set_agent_profile_option(key, value, cx);
                        }),
                    ),
                )
                .into_any_element()
            }
        }
    }
}

fn code_text(text: String) -> gpui::Div {
    div()
        .w_full()
        .p_2()
        .rounded_md()
        .bg(rgb(TOOLBAR))
        .font_family("JetBrains Mono")
        .text_xs()
        .text_color(rgb(MUTED))
        .child(text)
}
