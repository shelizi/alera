//! Agent, model and permission mode of a chat, behind two quiet buttons.
use super::{chat_sending::turn_active, *};
use crate::native_agent_quota_ui::sidebar_agent_identity_icon;
use gpui_kit::component::{button::Button, popover::Popover};

/// A shorter list needs no search field.
const SEARCHABLE: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ConfigMenu {
    Model,
    Mode,
}

fn is_kind(option: &Value, kind: &str) -> bool {
    option["category"] == kind || option["id"] == kind
}

fn choices(option: &Value) -> &[Value] {
    option["options"].as_array().map_or(&[], Vec::as_slice)
}

fn current_name(option: &Value) -> String {
    choices(option)
        .iter()
        .find(|choice| choice["value"] == option["currentValue"])
        .map_or_else(
            || field(option, "currentValue"),
            |choice| field(choice, "name"),
        )
}

fn matches_query(choice: &Value, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    ["name", "value"]
        .iter()
        .any(|key| field(choice, key).to_lowercase().contains(&query))
}

impl NativeManagementPanel {
    fn config_options(&self) -> &[Value] {
        self.view["live"]["configOptions"]
            .as_array()
            .map_or(&[], Vec::as_slice)
    }

    fn config_enabled(&self) -> bool {
        let live = &self.view["live"];
        self.fresh
            && !self.busy
            && live["configChangePending"] != true
            && self.view["record"]["archived"] != true
            && live["phase"] == "ready"
            && self.scope().is_some()
    }

    fn set_config_menu(&mut self, menu: ConfigMenu, open: bool, cx: &mut Context<Self>) {
        if open {
            self.config_menu = Some(menu);
            self.session_options_open = false;
            if menu == ConfigMenu::Model {
                self.model_search
                    .update(cx, |input, cx| input.set_query("", cx));
                self.load_agent_choices(cx);
            }
        } else if self.config_menu == Some(menu) {
            self.config_menu = None;
            self.focus_new_draft = self.selected.clone();
        }
        cx.notify();
    }

    fn load_agent_choices(&mut self, cx: &mut Context<Self>) {
        self.quick_agent_choices = None;
        self.remember_missing(Vec::new());
        let source = self.selected.clone();
        let relay = self.relay.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    let prefs = relay.request("preferences", json!({}))?;
                    let snapshot = relay.request("providers", json!({}))?;
                    if !snapshot["preferencesRevision"].is_null()
                        && snapshot["preferencesRevision"] != prefs["revision"]
                    {
                        return Err(std::io::Error::other("Management preferences changed"));
                    }
                    let mut choices = snapshot["items"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|row| row["available"] == true)
                        .filter_map(|row| row["provider"].as_str().map(str::to_owned))
                        .collect::<Vec<_>>();
                    choices.sort();
                    choices.dedup();
                    let missing =
                        alera_gpui_desktop::management_bot_chats::missing_adapters(&snapshot);
                    Ok((choices, missing))
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                if panel.selected == source && panel.config_menu == Some(ConfigMenu::Model) {
                    let (choices, missing) = result.unwrap_or_default();
                    panel.quick_agent_choices = Some(choices);
                    panel.remember_missing(missing);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A settings change that is under way or was refused.
    pub(super) fn config_note(&self) -> Option<gpui::Div> {
        let live = &self.view["live"];
        let text = if live["configChangePending"] == true {
            self.t("Changing model settings…")
        } else {
            self.t(live["configChangeError"].as_str()?)
        };
        Some(div().text_xs().text_color(rgb(MUTED)).child(text))
    }

    /// What the Agent may do without asking.
    pub(super) fn mode_button(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let mode = self
            .config_options()
            .iter()
            .find(|option| is_kind(option, "mode"))?;
        let open = self.config_menu == Some(ConfigMenu::Mode);
        let label = chat_template(
            self.locale,
            "Permissions: {name}",
            "name",
            &current_name(mode),
        );
        let trigger = icon_button("management-mode-selector", UiIcon::Shield, label, open);
        let mut menu = Popover::new("management-mode-popover")
            .anchor(gpui::Anchor::BottomLeft)
            .open(open)
            .trigger(trigger)
            .w(px(260.))
            .p_1()
            .on_open_change(cx.listener(|panel, open: &bool, _, cx| {
                panel.set_config_menu(ConfigMenu::Mode, *open, cx)
            }));
        if open {
            menu = menu.child(self.choice_list("management-mode", mode, "", cx));
        }
        Some(menu.into_any_element())
    }

    pub(super) fn model_pill(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let provider = field(&self.view["record"], "provider");
        let options = self.config_options();
        let model = options.iter().find(|option| is_kind(option, "model"));
        let effort = options
            .iter()
            .find(|option| is_kind(option, "thought_level"))
            .map(current_name)
            .filter(|name| !name.is_empty());
        let label = model
            .map(current_name)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| provider_label(&provider).to_owned());
        let open = self.config_menu == Some(ConfigMenu::Model);
        let content = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_xs()
            .child(sidebar_agent_identity_icon(&provider, true))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(TEXT))
                    .child(label),
            )
            .children(
                effort.map(|effort| div().flex_shrink_0().text_color(rgb(MUTED)).child(effort)),
            )
            .child(icon(UiIcon::ChevronDown, 12., MUTED).flex_shrink_0());
        let trigger = Button::new("management-model-selector")
            .ghost()
            .compact()
            .h(px(24.))
            .max_w(px(288.))
            .px_2()
            .rounded_full()
            .selected(open)
            .disabled(self.creation.is_some())
            .tooltip(self.tf("Agent: {agent}", &[("agent", provider_label(&provider))]))
            .child(content);
        let mut menu = Popover::new("management-model-popover")
            .anchor(gpui::Anchor::BottomRight)
            .open(open)
            .trigger(trigger)
            .w(px(320.))
            .p_2()
            .on_open_change(cx.listener(|panel, open: &bool, _, cx| {
                panel.set_config_menu(ConfigMenu::Model, *open, cx)
            }));
        if open {
            menu = menu.child(self.model_menu(model, cx));
        }
        menu.into_any_element()
    }

    fn model_menu(&self, model: Option<&Value>, cx: &mut Context<Self>) -> gpui::Div {
        let caption = |text: String| div().px_1().text_xs().text_color(rgb(MUTED)).child(text);
        let searchable = model.is_some_and(|model| choices(model).len() > SEARCHABLE);
        let mut menu = div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .when(searchable, |menu| menu.child(self.model_search.clone()))
            .child(caption(self.t("Agent")))
            .child(self.agent_choices(cx))
            .children(self.missing_agents(cx));
        if let Some(model) = model {
            let query = self.model_search.read(cx).query().to_owned();
            let query = if searchable { query.as_str() } else { "" };
            menu = menu
                .child(caption(field(model, "name")))
                .child(self.choice_list("management-model", model, query, cx));
        } else {
            let phase = self.view["live"]["phase"].as_str();
            menu = menu.child(caption(self.t(
                if self.fresh && matches!(phase, Some("stopped" | "failed")) {
                    "Model: loads when you write"
                } else if self.fresh && phase == Some("ready") {
                    "Model: no options reported"
                } else {
                    "Model: waiting for Agent"
                },
            )));
        }
        for (index, option) in self.config_options().iter().enumerate() {
            if is_kind(option, "model") || is_kind(option, "mode") || field(option, "id").is_empty()
            {
                continue;
            }
            menu = menu
                .child(caption(field(option, "name")))
                .child(self.choice_segments(index, option, cx));
        }
        menu
    }

    fn agent_choices(&self, cx: &mut Context<Self>) -> gpui::Div {
        let current = field(&self.view["record"], "provider");
        let in_place = self.keeps_chat_with_agent();
        let enabled = self.fresh
            && !self.busy
            && self.creation.is_none()
            && !(in_place && turn_active(self.phase()));
        let known = self.quick_agent_choices.as_deref();
        let shown = known.unwrap_or(std::slice::from_ref(&current));
        let mut row = div().flex().flex_wrap().gap_1();
        for provider in shown {
            let selected = *provider == current;
            let (target, source) = (provider.clone(), self.selected.clone());
            let name = provider_label(provider).to_owned();
            let hint = if in_place {
                name.clone()
            } else {
                self.tf("New session · {agent}", &[("agent", &name)])
            };
            row = row.child(
                Button::new(gpui::SharedString::from(format!(
                    "management-quick-agent-{provider}"
                )))
                .ghost()
                .compact()
                .h(px(26.))
                .px_2()
                .selected(selected)
                .disabled(!selected && (!enabled || known.is_none()))
                .tooltip(hint)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_xs()
                        .child(sidebar_agent_identity_icon(provider, true))
                        .child(name),
                )
                .on_click(cx.listener(move |panel, _, _, cx| {
                    if in_place && selected {
                        return;
                    }
                    let known = panel.quick_agent_choices.as_ref();
                    if panel.selected != source || !known.is_some_and(|c| c.contains(&target)) {
                        return;
                    }
                    panel.config_menu = None;
                    if in_place {
                        panel.change_chat_agent(&target, cx);
                    } else {
                        panel.create_quick_for(Some(target.clone()), cx);
                    }
                })),
            );
        }
        if known.is_some_and(<[String]>::is_empty) && self.missing_adapters.is_empty() {
            row = row.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(self.t("No available management Agent.")),
            );
        }
        row
    }

    fn choose(
        &self,
        option: &Value,
        choice: &Value,
        cx: &Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static + use<> {
        let (scope, id) = (self.scope(), field(option, "id"));
        let value = field(choice, "value");
        let owner = cx.entity().downgrade();
        move |_, _, cx| {
            let _ = owner.update(cx, |panel, cx| {
                if let Some(scope) = scope.clone() {
                    panel.change_config_option(scope, id.clone(), value.clone(), cx);
                }
            });
        }
    }

    fn choice_list(
        &self,
        id: &'static str,
        option: &Value,
        query: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let enabled = self.config_enabled();
        let rows = choices(option)
            .iter()
            .filter(|choice| matches_query(choice, query))
            .enumerate()
            .map(|(index, choice)| {
                let selected = choice["value"] == option["currentValue"];
                let usable = enabled && !selected && !field(choice, "value").is_empty();
                native_components::menu_item(
                    gpui::SharedString::from(format!("{id}-{index}")),
                    field(choice, "name"),
                    selected,
                    false,
                )
                .h(px(28.))
                .text_xs()
                .when(!enabled, |row| row.opacity(0.5))
                .when(usable, |row| row.on_click(self.choose(option, choice, cx)))
                .into_any_element()
            })
            .collect::<Vec<_>>();
        let empty = rows.is_empty();
        div()
            .id(id)
            .max_h(px(224.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(rows)
            .when(empty, |list| {
                list.child(
                    div()
                        .p_1()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(chat_text(self.locale, "No models match your search.")),
                )
            })
    }

    /// Few and short choices, such as how long to think, side by side.
    fn choice_segments(&self, index: usize, option: &Value, cx: &mut Context<Self>) -> gpui::Div {
        let enabled = self.config_enabled();
        let segments = choices(option).iter().enumerate().map(|(at, choice)| {
            let selected = choice["value"] == option["currentValue"];
            Button::new(gpui::SharedString::from(format!(
                "management-config-{index}-{at}"
            )))
            .ghost()
            .compact()
            .h(px(24.))
            .px_2()
            .selected(selected)
            .disabled(!selected && (!enabled || field(choice, "value").is_empty()))
            .child(div().text_xs().child(field(choice, "name")))
            .when(!selected, |button| {
                button.on_click(self.choose(option, choice, cx))
            })
            .into_any_element()
        });
        let segments = segments.collect::<Vec<_>>();
        div()
            .flex()
            .flex_wrap()
            .p(px(2.))
            .gap(px(2.))
            .rounded_md()
            .bg(rgb(TOOLBAR))
            .children(segments)
    }
}

#[cfg(test)]
#[test]
fn management_bot_chat_reads_config_options() {
    let option = json!({"id":"model","name":"Model","currentValue":"b",
        "options":[{"value":"a","name":"Alpha"},{"value":"b","name":"Beta 5"}]});
    assert!(is_kind(&option, "model") && !is_kind(&option, "mode"));
    assert!(is_kind(
        &json!({"id":"x","category":"thought_level"}),
        "thought_level"
    ));
    assert_eq!(current_name(&option), "Beta 5");
    assert_eq!(current_name(&json!({"currentValue":"z"})), "z");
    let found = |query| {
        choices(&option)
            .iter()
            .filter(|choice| matches_query(choice, query))
            .count()
    };
    assert_eq!((found(""), found(" beta "), found("none")), (2, 1, 0));
    assert!(choices(&Value::Null).is_empty());
}
