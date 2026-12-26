//! Agent, model and permission mode of a chat, behind two quiet buttons.
use super::{chat_sending::turn_active, model_menu_parts::*, *};
use gpui_kit::component::popover::Popover;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ConfigMenu {
    Model,
    Mode,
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
            let source = self.chat_choices();
            menu = menu.child(self.choice_list("management-mode", &source, mode, "", cx));
        }
        Some(menu.into_any_element())
    }

    /// Changes the chat that is shown now, never one selected later.
    fn chat_choices(&self) -> ConfigChoices<'_> {
        let scope = self.scope();
        ConfigChoices {
            prefix: "management",
            options: self.config_options(),
            enabled: self.config_enabled(),
            choose: Rc::new(move |panel, id, value, cx| {
                if let Some(scope) = scope.clone() {
                    panel.change_config_option(scope, id, value, cx);
                }
            }),
        }
    }

    pub(super) fn model_pill(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let provider = field(&self.view["record"], "provider");
        let options = self.config_options();
        let label =
            named_choice(options, "model").unwrap_or_else(|| provider_label(&provider).to_owned());
        let open = self.config_menu == Some(ConfigMenu::Model);
        let pill = ModelPill {
            prefix: "management",
            provider: &provider,
            label,
            effort: named_choice(options, "thought_level"),
            open,
            disabled: self.creation.is_some(),
        };
        let menu = open.then(|| self.model_menu(cx));
        let on_open = cx.listener(|panel, open: &bool, _, cx| {
            panel.set_config_menu(ConfigMenu::Model, *open, cx)
        });
        self.pill_with_menu(pill, menu, on_open).into_any_element()
    }

    fn model_menu(&self, cx: &mut Context<Self>) -> gpui::Div {
        let phase = self.view["live"]["phase"].as_str();
        let no_model = self.t(
            if self.fresh && matches!(phase, Some("stopped" | "failed")) {
                "Model: loads when you write"
            } else if self.fresh && phase == Some("ready") {
                "Model: no options reported"
            } else {
                "Model: waiting for Agent"
            },
        );
        let agents = self.agent_choices(cx);
        self.config_menu_view(
            &self.chat_choices(),
            agents,
            Some(menu_caption(no_model)),
            cx,
        )
    }

    fn agent_choices(&self, cx: &mut Context<Self>) -> gpui::Div {
        let current = field(&self.view["record"], "provider");
        let in_place = self.keeps_chat_with_agent();
        let source = self.selected.clone();
        let chosen = current.clone();
        self.agent_buttons(
            AgentButtons {
                prefix: "management",
                known: self.quick_agent_choices.as_deref(),
                current: &current,
                enabled: self.fresh
                    && !self.busy
                    && self.creation.is_none()
                    && !(in_place && turn_active(self.phase())),
                hint: (!in_place).then_some("New session · {agent}"),
                choose: Rc::new(move |panel, target, cx| {
                    if in_place && target == chosen {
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
                        panel.create_quick_for(Some(target), cx);
                    }
                }),
            },
            cx,
        )
    }
}
