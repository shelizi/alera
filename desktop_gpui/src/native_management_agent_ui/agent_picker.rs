//! The Agent and model menus of the chat composer, and the setup hint for an
//! Agent whose ACP adapter is not installed.
use super::*;
use alera_gpui_desktop::management_bot_chats::MissingAdapter;
use alera_gpui_desktop::visual_tokens::ACTIVE;
use gpui_kit::component::popover::Popover;

const MENU_WIDTH: f32 = 280.;
const MENU_HEIGHT: f32 = 320.;

/// A menu above the composer, so opening it never moves the conversation.
fn composer_popover(
    id: &'static str,
    trigger: gpui_kit::component::button::Button,
    open: bool,
    rows: gpui::Div,
) -> Popover {
    Popover::new(id)
        .anchor(gpui::Anchor::BottomLeft)
        .open(open)
        .trigger(trigger)
        .p_0()
        .when(open, |popover| {
            popover.child(
                div()
                    .id(gpui::SharedString::from(format!("{id}-rows")))
                    .w(px(MENU_WIDTH))
                    .max_h(px(MENU_HEIGHT))
                    .overflow_y_scroll()
                    .child(rows.p_1().flex().flex_col()),
            )
        })
}

pub(super) fn menu_trigger(
    id: &'static str,
    label: String,
    leading: Option<gpui::AnyElement>,
    enabled: bool,
) -> gpui_kit::component::button::Button {
    use gpui_kit::component::{
        button::{Button, ButtonVariants as _},
        Disableable as _, Sizable as _,
    };
    Button::new(id).small().ghost().disabled(!enabled).child(
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .children(leading)
            .child(div().max_w(px(220.)).truncate().child(label))
            .child(crate::native_ui_icons::icon(
                UiIcon::ChevronDown,
                12.,
                MUTED,
            )),
    )
}

fn menu_row(
    id: impl Into<gpui::ElementId>,
    leading: Option<gpui::AnyElement>,
    label: String,
    note: Option<String>,
    selected: bool,
    enabled: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w_full()
        .min_h(px(32.))
        .px_2()
        .py(px(6.))
        .rounded_md()
        .flex()
        .items_center()
        .gap_2()
        .text_sm()
        .text_color(rgb(if enabled { TEXT } else { MUTED }))
        .when(selected, |row| row.bg(rgb(ACTIVE)))
        .when(enabled, |row| {
            row.cursor_pointer().hover(|style| style.bg(rgb(ACTIVE)))
        })
        .children(leading)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(label))
                .children(note.map(|note| div().text_xs().text_color(rgb(MUTED)).child(note))),
        )
        .when(selected, |row| {
            row.child(crate::native_ui_icons::icon(UiIcon::Check, 14., TEXT))
        })
}

fn menu_heading(label: String) -> gpui::Div {
    div()
        .px_2()
        .pt_2()
        .pb_1()
        .text_xs()
        .text_color(rgb(MUTED))
        .child(label)
}

fn agent_icon(provider: &str, selected: bool) -> gpui::AnyElement {
    crate::native_agent_quota_ui::sidebar_agent_identity_icon(provider, selected)
}

impl NativeManagementPanel {
    pub(super) fn agent_menu(&self, in_place: bool, cx: &Context<Self>) -> gpui::AnyElement {
        let current = field(&self.view["record"], "provider");
        let enabled = self.fresh
            && !self.busy
            && self.creation.is_none()
            && !(in_place && chat_sending::turn_active(self.phase()));
        let trigger = menu_trigger(
            "management-agent-selector",
            provider_label(&current).to_owned(),
            Some(agent_icon(&current, true)),
            enabled,
        )
        .tooltip(self.tf("Agent: {agent}", &[("agent", provider_label(&current))]));
        let mut rows = div();
        for (index, provider) in self.quick_agent_choices.iter().flatten().enumerate() {
            let selected = in_place && *provider == current;
            let label = if in_place {
                provider_label(provider).to_owned()
            } else {
                self.tf(
                    "New session · {agent}",
                    &[("agent", provider_label(provider))],
                )
            };
            let (provider, source) = (provider.clone(), self.selected.clone());
            rows = rows.child(
                menu_row(
                    gpui::SharedString::from(format!("management-quick-agent-{index}")),
                    Some(agent_icon(&provider, true)),
                    label,
                    None,
                    selected,
                    enabled,
                )
                .on_click(cx.listener(move |panel, _, _, cx| {
                    let offered = panel
                        .quick_agent_choices
                        .as_ref()
                        .is_some_and(|choices| choices.contains(&provider));
                    if !offered || panel.selected != source {
                        return;
                    }
                    if in_place {
                        panel.change_chat_agent(&provider, cx);
                    } else {
                        panel.create_quick_for(Some(provider.clone()), cx);
                    }
                })),
            );
        }
        rows = rows.children(self.missing_agents(cx));
        composer_popover(
            "management-quick-agent-options",
            trigger,
            self.quick_agent_choices.is_some(),
            rows,
        )
        .on_open_change(cx.listener(|panel, open: &bool, _, cx| {
            if *open != panel.quick_agent_choices.is_some() {
                panel.open_quick_agent_menu(cx);
            }
        }))
        .into_any_element()
    }

    /// Agents that cannot start yet, each with the command that fixes it.
    /// Alera never installs an adapter by itself.
    pub(super) fn missing_agents(&self, cx: &Context<Self>) -> Option<gpui::Div> {
        if self.missing_adapters.is_empty() {
            return None;
        }
        let mut rows = div()
            .flex()
            .flex_col()
            .child(menu_heading(chat_text(self.locale, "Needs an ACP Adapter")));
        for adapter in &self.missing_adapters {
            let copied = self.copied_adapter.as_ref() == Some(&adapter.provider);
            let command = adapter.install_command();
            let provider = adapter.provider.clone();
            rows = rows.child(
                menu_row(
                    gpui::SharedString::from(format!("management-missing-agent-{provider}")),
                    Some(agent_icon(&provider, false)),
                    provider_label(&provider).to_owned(),
                    Some(chat_text(
                        self.locale,
                        if copied {
                            "Copied. Run it in a terminal, then open this list again."
                        } else {
                            "Click to copy the install command."
                        },
                    )),
                    false,
                    true,
                )
                .tooltip({
                    let command = command.clone();
                    move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(command.clone())
                            .build(window, cx)
                    }
                })
                .on_click(cx.listener(move |panel, _, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(command.clone()));
                    panel.copied_adapter = Some(provider.clone());
                    cx.notify();
                })),
            );
        }
        Some(rows)
    }

    pub(super) fn remember_missing(&mut self, missing: Vec<MissingAdapter>) {
        self.missing_adapters = missing;
        self.copied_adapter = None;
    }

    pub(super) fn model_menu(
        &self,
        label: String,
        tooltip: String,
        options: &[Value],
        target: Option<ManagementScope>,
        enabled: bool,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let trigger =
            menu_trigger("management-model-selector", label, None, enabled).tooltip(tooltip);
        let open = self.config_menu && enabled && target.is_some();
        let mut rows = div();
        if let Some(target) = target.filter(|_| open) {
            for (option_index, option) in options.iter().enumerate() {
                let config_id = field(option, "id");
                if config_id.is_empty() {
                    continue;
                }
                rows = rows.child(menu_heading(field(option, "name")));
                let choices = option["options"].as_array().into_iter().flatten();
                for (choice_index, choice) in choices.enumerate() {
                    let value = field(choice, "value");
                    let selected = choice["value"] == option["currentValue"];
                    let (target, config_id) = (target.clone(), config_id.clone());
                    let row = menu_row(
                        gpui::SharedString::from(format!(
                            "management-config-{option_index}-{choice_index}"
                        )),
                        None,
                        field(choice, "name"),
                        None,
                        selected,
                        !value.is_empty(),
                    );
                    rows = rows.child(if selected || value.is_empty() {
                        row
                    } else {
                        row.on_click(cx.listener(move |panel, _, _, cx| {
                            panel.change_config_option(
                                target.clone(),
                                config_id.clone(),
                                value.clone(),
                                cx,
                            )
                        }))
                    });
                }
            }
        }
        composer_popover("management-model-options", trigger, open, rows)
            .on_open_change(cx.listener(|panel, open: &bool, _, cx| {
                panel.quick_agent_choices = None;
                panel.session_options_open = false;
                panel.config_menu = *open;
                cx.notify();
            }))
            .into_any_element()
    }
}
