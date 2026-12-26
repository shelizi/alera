//! The model pill and its menu, for a chat as well as for the lead.
use super::*;
use crate::native_agent_quota_ui::sidebar_agent_identity_icon;
use gpui_kit::component::{button::Button, popover::Popover};
pub(super) use std::rc::Rc;

/// A shorter list needs no search field.
const SEARCHABLE: usize = 8;

type Panel = NativeManagementPanel;
/// Takes the ID of the option and the chosen value.
pub(super) type Choose = Rc<dyn Fn(&mut Panel, String, String, &mut Context<Panel>)>;
type ChooseAgent = Rc<dyn Fn(&mut Panel, String, &mut Context<Panel>)>;

/// The options an Agent reported and who changes them.
pub(super) struct ConfigChoices<'a> {
    pub prefix: &'static str,
    pub options: &'a [Value],
    pub enabled: bool,
    pub choose: Choose,
}

pub(super) struct ModelPill<'a> {
    pub prefix: &'static str,
    pub provider: &'a str,
    pub label: String,
    pub effort: Option<String>,
    pub open: bool,
    pub disabled: bool,
}

pub(super) struct AgentButtons<'a> {
    pub prefix: &'static str,
    /// None until the Host has answered.
    pub known: Option<&'a [String]>,
    pub current: &'a str,
    pub enabled: bool,
    /// The tooltip, when it says more than the name.
    pub hint: Option<&'static str>,
    pub choose: ChooseAgent,
}

pub(super) fn is_kind(option: &Value, kind: &str) -> bool {
    option["category"] == kind || option["id"] == kind
}

pub(super) fn choices(option: &Value) -> &[Value] {
    option["options"].as_array().map_or(&[], Vec::as_slice)
}

pub(super) fn is_searchable(option: &Value) -> bool {
    choices(option).len() > SEARCHABLE
}

pub(super) fn current_name(option: &Value) -> String {
    choices(option)
        .iter()
        .find(|choice| choice["value"] == option["currentValue"])
        .map_or_else(
            || field(option, "currentValue"),
            |choice| field(choice, "name"),
        )
}

/// What is chosen for the first option of this kind.
pub(super) fn named_choice(options: &[Value], kind: &str) -> Option<String> {
    let option = options.iter().find(|option| is_kind(option, kind))?;
    Some(current_name(option)).filter(|name| !name.is_empty())
}

fn matches_query(choice: &Value, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    ["name", "value"]
        .iter()
        .any(|key| field(choice, key).to_lowercase().contains(&query))
}

pub(super) fn menu_caption(text: String) -> gpui::Div {
    div().px_1().text_xs().text_color(rgb(MUTED)).child(text)
}

impl NativeManagementPanel {
    pub(super) fn pill_with_menu(
        &self,
        pill: ModelPill,
        menu: Option<gpui::Div>,
        on_open: impl Fn(&bool, &mut Window, &mut gpui::App) + 'static,
    ) -> Popover {
        let content = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_xs()
            .child(sidebar_agent_identity_icon(pill.provider, true))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(TEXT))
                    .child(pill.label),
            )
            .children(
                pill.effort
                    .map(|effort| div().flex_shrink_0().text_color(rgb(MUTED)).child(effort)),
            )
            .child(icon(UiIcon::ChevronDown, 12., MUTED).flex_shrink_0());
        let id = |part: &str| gpui::SharedString::from(format!("{}-model-{part}", pill.prefix));
        let trigger = Button::new(id("selector"))
            .ghost()
            .compact()
            .h(px(24.))
            .max_w(px(288.))
            .min_w_0()
            .flex_shrink_1()
            .px_2()
            .rounded_full()
            .selected(pill.open)
            .disabled(pill.disabled)
            .tooltip(self.tf(
                "Agent: {agent}",
                &[("agent", provider_label(pill.provider))],
            ))
            .child(content);
        Popover::new(id("popover"))
            .anchor(gpui::Anchor::BottomRight)
            .open(pill.open)
            .trigger(trigger)
            // A long name gives way to what is beside it.
            .trigger_style(gpui::StyleRefinement::default().min_w_0().flex())
            .w(px(320.))
            .p_2()
            .on_open_change(on_open)
            .children(menu)
    }

    /// `no_model` stands where the models would be.
    pub(super) fn config_menu_view(
        &self,
        source: &ConfigChoices,
        agents: gpui::Div,
        no_model: Option<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut options = source.options.iter();
        let model = options.find(|option| is_kind(option, "model"));
        let mut menu = div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .when(model.is_some_and(is_searchable), |menu| {
                menu.child(self.model_search.clone())
            })
            .child(menu_caption(self.t("Agent")))
            .child(agents)
            .children(self.missing_agents(cx));
        menu = match model {
            Some(model) => menu
                .child(menu_caption(field(model, "name")))
                .child(self.model_list(source, model, cx)),
            None => menu.children(no_model),
        };
        for (index, option) in source.options.iter().enumerate() {
            if is_kind(option, "model") || is_kind(option, "mode") || field(option, "id").is_empty()
            {
                continue;
            }
            if is_kind(option, "thought_level") {
                if choices(option).len() > 1 {
                    menu = menu.child(self.effort_slider(source, option, cx));
                }
                continue;
            }
            menu = menu
                .child(menu_caption(field(option, "name")))
                .child(self.choice_segments(index, source, option, cx));
        }
        menu
    }

    /// Follows the search field, if the list is long enough to have one.
    pub(super) fn model_list(
        &self,
        source: &ConfigChoices,
        model: &Value,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let query = if is_searchable(model) {
            self.model_search.read(cx).query().to_owned()
        } else {
            String::new()
        };
        let id = format!("{}-model", source.prefix);
        self.choice_list(id, source, model, &query, cx)
    }

    pub(super) fn agent_buttons(&self, agents: AgentButtons, cx: &mut Context<Self>) -> gpui::Div {
        let current = [agents.current.to_owned()];
        let mut row = div().flex().flex_wrap().gap_1();
        for provider in agents.known.unwrap_or(&current) {
            let selected = provider == agents.current;
            let (target, choose) = (provider.clone(), agents.choose.clone());
            let name = provider_label(provider).to_owned();
            let hint = agents
                .hint
                .map_or_else(|| name.clone(), |hint| self.tf(hint, &[("agent", &name)]));
            row = row.child(
                Button::new(gpui::SharedString::from(format!(
                    "{}-quick-agent-{provider}",
                    agents.prefix
                )))
                .ghost()
                .compact()
                .h(px(26.))
                .px_2()
                .selected(selected)
                .disabled(!selected && (!agents.enabled || agents.known.is_none()))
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
                .on_click(cx.listener(move |panel, _, _, cx| choose(panel, target.clone(), cx))),
            );
        }
        if agents.known.is_some_and(<[String]>::is_empty) && self.missing_adapters.is_empty() {
            row = row.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(self.t("No available management Agent.")),
            );
        }
        row
    }

    pub(super) fn choice_list(
        &self,
        id: impl Into<gpui::SharedString>,
        source: &ConfigChoices,
        option: &Value,
        query: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let (id, enabled) = (id.into(), source.enabled);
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
                .when(usable, |row| {
                    row.on_click(on_choice(source, option, choice, cx))
                })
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

    /// Few and short choices side by side.
    fn choice_segments(
        &self,
        index: usize,
        source: &ConfigChoices,
        option: &Value,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let enabled = source.enabled;
        let segments = choices(option).iter().enumerate().map(|(at, choice)| {
            let selected = choice["value"] == option["currentValue"];
            Button::new(gpui::SharedString::from(format!(
                "{}-config-{index}-{at}",
                source.prefix
            )))
            .ghost()
            .compact()
            .h(px(24.))
            .px_2()
            .selected(selected)
            .disabled(!selected && (!enabled || field(choice, "value").is_empty()))
            .child(div().text_xs().child(field(choice, "name")))
            .when(!selected, |button| {
                button.on_click(on_choice(source, option, choice, cx))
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

fn on_choice(
    source: &ConfigChoices,
    option: &Value,
    choice: &Value,
    cx: &Context<Panel>,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static + use<> {
    let (id, value) = (field(option, "id"), field(choice, "value"));
    let choose = source.choose.clone();
    let owner = cx.entity().downgrade();
    move |_, _, cx| {
        let _ = owner.update(cx, |panel, cx| choose(panel, id.clone(), value.clone(), cx));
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
