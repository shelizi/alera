use super::super::*;
use super::DispatchOrderRow;
use alera_gpui_desktop::management_rooms::AgentModels;

fn order_effort_name(level: &str) -> String {
    if level == "xhigh" {
        return "Extra High".into();
    }
    let mut letters = level.chars();
    let first = letters.next().map(|letter| letter.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

pub(super) fn render_dispatch_order_choices(
    panel: &NativeManagementPanel,
    row: &DispatchOrderRow,
    lead: bool,
    busy: bool,
    scope: &str,
    cx: &mut Context<NativeManagementPanel>,
) -> gpui::Div {
    let caption = |text: String| div().text_xs().text_color(rgb(MUTED)).child(text);
    let row_id = row.id;
    let model_value = row.model.read(cx).query().trim().to_owned();
    let effort_value = row.effort.read(cx).query().trim().to_owned();
    let known = row.models.as_ref();
    let model_known =
        known.is_some_and(|known| known.models.iter().any(|model| model.id == model_value));
    let model_name = known
        .and_then(|known| known.models.iter().find(|model| model.id == model_value))
        .map_or_else(
            || {
                if model_value.is_empty() {
                    panel.t("Default")
                } else {
                    model_value.clone()
                }
            },
            |model| model.name.clone(),
        );
    let models_available = known.is_some_and(|known| known.chooses_model);
    let model_custom =
        !row.loading_models && (row.models_failed || !models_available || row.model_custom);
    let model_button = action(
        format!("management-{scope}-order-model-{row_id}"),
        model_name,
        !busy && models_available && !model_custom,
    )
    .xsmall()
    .on_click(cx.listener(move |panel, _, _, cx| {
        panel.toggle_dispatch_order_choices(lead, row_id, true, cx);
    }));
    let model_choices = row.model_menu.then(|| {
        let mut entries = vec![(String::new(), panel.t("Default"))];
        if !model_value.is_empty() && !model_known {
            entries.push((model_value.clone(), model_value.clone()));
        }
        if let Some(known) = known {
            entries.extend(
                known
                    .models
                    .iter()
                    .map(|model| (model.id.clone(), model.name.clone())),
            );
        }
        let options = entries.into_iter().enumerate().map(|(at, (value, name))| {
            action(
                format!("management-{scope}-order-model-choice-{row_id}-{at}"),
                name,
                !busy,
            )
            .xsmall()
            .selected(value == model_value)
            .on_click(cx.listener(move |panel, _, _, cx| {
                panel.choose_dispatch_order_value(lead, row_id, true, value.clone(), cx);
            }))
        });
        let custom = known.is_some_and(|known| !known.complete).then(|| {
            action(
                format!("management-{scope}-order-model-custom-{row_id}"),
                panel.t("Custom Model…"),
                !busy,
            )
            .xsmall()
            .on_click(cx.listener(move |panel, _, _, cx| {
                panel.set_dispatch_order_custom(lead, row_id, true, true, cx);
            }))
        });
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(options)
            .children(custom)
    });
    let model_control = if model_custom {
        row.model.clone().into_any_element()
    } else {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(model_button)
            .children(model_choices)
            .into_any_element()
    };
    let model_info =
        known.and_then(|known| known.models.iter().find(|model| model.id == model_value));
    let efforts = model_info
        .and_then(|model| model.efforts.as_deref())
        .or_else(|| known.map(|known| known.efforts.as_slice()))
        .unwrap_or(&[]);
    let efforts_known = model_info.is_some_and(|model| model.efforts.is_some())
        || known.is_some_and(|known| !known.efforts.is_empty());
    let current_effort_known = efforts.iter().any(|effort| effort == &effort_value);
    let effort_custom = !row.loading_models
        && (row.models_failed || !models_available || row.effort_custom || !efforts_known);
    let effort_name = if effort_value.is_empty() {
        panel.t("Default")
    } else if current_effort_known {
        order_effort_name(&effort_value)
    } else {
        effort_value.clone()
    };
    let effort_button = action(
        format!("management-{scope}-order-effort-{row_id}"),
        effort_name,
        !busy && models_available && !effort_custom,
    )
    .xsmall()
    .on_click(cx.listener(move |panel, _, _, cx| {
        panel.toggle_dispatch_order_choices(lead, row_id, false, cx);
    }));
    let effort_choices = row.effort_menu.then(|| {
        let mut entries = vec![(String::new(), panel.t("Default"))];
        if !effort_value.is_empty() && !current_effort_known {
            entries.push((effort_value.clone(), effort_value.clone()));
        }
        entries.extend(
            efforts
                .iter()
                .map(|effort| (effort.clone(), order_effort_name(effort))),
        );
        let options = entries.into_iter().enumerate().map(|(at, (value, name))| {
            action(
                format!("management-{scope}-order-effort-choice-{row_id}-{at}"),
                name,
                !busy,
            )
            .xsmall()
            .selected(value == effort_value)
            .on_click(cx.listener(move |panel, _, _, cx| {
                panel.choose_dispatch_order_value(lead, row_id, false, value.clone(), cx);
            }))
        });
        let custom = (!efforts_known).then(|| {
            action(
                format!("management-{scope}-order-effort-custom-{row_id}"),
                panel.t("Custom Thinking Level…"),
                !busy,
            )
            .xsmall()
            .on_click(cx.listener(move |panel, _, _, cx| {
                panel.set_dispatch_order_custom(lead, row_id, false, true, cx);
            }))
        });
        div()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(options)
            .children(custom)
    });
    let effort_control = if effort_custom {
        row.effort.clone().into_any_element()
    } else {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(effort_button)
            .children(effort_choices)
            .into_any_element()
    };
    let model_restore = (row.model_custom && models_available).then(|| {
        action(
            format!("management-{scope}-order-model-detected-{row_id}"),
            panel.t("Choose From Detected Options"),
            !busy,
        )
        .xsmall()
        .on_click(cx.listener(move |panel, _, _, cx| {
            panel.set_dispatch_order_custom(lead, row_id, true, false, cx);
        }))
    });
    let status = if row.loading_models {
        Some(panel.t("Loading models…"))
    } else if row.models_failed {
        Some(panel.t("Could not load model choices. This Host may not support model detection; enter values manually."))
    } else if !models_available {
        Some(panel.t("This Agent does not support model selection. Existing values are preserved."))
    } else {
        known.and_then(|known| known.problem.as_ref()).map(|_| {
            panel.t("Some model choices could not be detected. You can enter a custom value.")
        })
    };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .children(status.map(caption))
        .child(
            div()
                .flex()
                .gap_2()
                .child(div().flex_1().min_w_0().child(model_control))
                .child(div().flex_1().min_w_0().child(effort_control)),
        )
        .children(model_restore)
}

impl NativeManagementPanel {
    pub(super) fn load_order_model_choices(
        &mut self,
        lead: bool,
        row_id: u64,
        agent: String,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self
            .rooms
            .lead_form
            .as_mut()
            .and_then(|form| {
                if lead {
                    form.lead_order.as_mut()
                } else {
                    form.dispatch_order.as_mut()
                }
            })
            .and_then(|rows| rows.iter_mut().find(|row| row.id == row_id))
        else {
            return;
        };
        row.model_turn = row.model_turn.wrapping_add(1);
        let turn = row.model_turn;
        row.loading_models = true;
        row.models_failed = false;
        row.models = None;
        let (relay, owner) = (self.relay.clone(), cx.entity().downgrade());
        cx.spawn(async move |_, cx| {
            let payload = json!({"profileId":format!("installed:{agent}")});
            let answer = cx
                .background_spawn(async move { relay.request("roomAgentModels", payload).ok() })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.take_dispatch_order_models(lead, row_id, &agent, turn, answer.as_ref());
                cx.notify();
            });
        })
        .detach();
    }

    fn take_dispatch_order_models(
        &mut self,
        lead: bool,
        row_id: u64,
        agent: &str,
        turn: u64,
        answer: Option<&Value>,
    ) {
        let Some(row) = self
            .rooms
            .lead_form
            .as_mut()
            .and_then(|form| {
                if lead {
                    form.lead_order.as_mut()
                } else {
                    form.dispatch_order.as_mut()
                }
            })
            .and_then(|rows| rows.iter_mut().find(|row| row.id == row_id))
            .filter(|row| row.agent == agent && row.model_turn == turn)
        else {
            return;
        };
        row.models = answer.and_then(AgentModels::read);
        row.models_failed = row.models.is_none();
        row.loading_models = false;
        row.model_custom = row
            .models
            .as_ref()
            .is_none_or(|models| !models.chooses_model);
        row.effort_custom = row.model_custom;
    }

    fn toggle_dispatch_order_choices(
        &mut self,
        lead: bool,
        row_id: u64,
        model: bool,
        cx: &mut Context<Self>,
    ) {
        if self.rooms.busy {
            return;
        }
        if let Some(row) = self
            .rooms
            .lead_form
            .as_mut()
            .and_then(|form| {
                if lead {
                    form.lead_order.as_mut()
                } else {
                    form.dispatch_order.as_mut()
                }
            })
            .and_then(|rows| rows.iter_mut().find(|row| row.id == row_id))
        {
            if model {
                row.model_menu = !row.model_menu;
                row.effort_menu = false;
            } else {
                row.effort_menu = !row.effort_menu;
                row.model_menu = false;
            }
        }
        cx.notify();
    }

    fn choose_dispatch_order_value(
        &mut self,
        lead: bool,
        row_id: u64,
        model: bool,
        value: String,
        cx: &mut Context<Self>,
    ) {
        if self.rooms.busy {
            return;
        }
        let changed = if let Some(row) = self
            .rooms
            .lead_form
            .as_mut()
            .and_then(|form| {
                if lead {
                    form.lead_order.as_mut()
                } else {
                    form.dispatch_order.as_mut()
                }
            })
            .and_then(|rows| rows.iter_mut().find(|row| row.id == row_id))
        {
            if model {
                row.model
                    .update(cx, |input, cx| input.set_query(&value, cx));
                row.model_custom = false;
                row.model_menu = false;
                row.effort_custom = false;
                if let Some(models) = &row.models {
                    let model_info = models.models.iter().find(|item| item.id == value);
                    let efforts = model_info
                        .and_then(|item| item.efforts.as_deref())
                        .unwrap_or(&models.efforts);
                    let efforts_known = model_info.is_some_and(|item| item.efforts.is_some())
                        || !models.efforts.is_empty();
                    let current = row.effort.read(cx).query().trim();
                    if efforts_known
                        && !current.is_empty()
                        && !efforts.iter().any(|item| item == current)
                    {
                        row.effort.update(cx, |input, cx| input.set_query("", cx));
                    }
                }
            } else {
                row.effort
                    .update(cx, |input, cx| input.set_query(&value, cx));
                row.effort_custom = false;
                row.effort_menu = false;
            }
            true
        } else {
            false
        };
        if changed {
            self.rooms.error = None;
        }
        cx.notify();
    }

    fn set_dispatch_order_custom(
        &mut self,
        lead: bool,
        row_id: u64,
        model: bool,
        custom: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(row) = self
            .rooms
            .lead_form
            .as_mut()
            .and_then(|form| {
                if lead {
                    form.lead_order.as_mut()
                } else {
                    form.dispatch_order.as_mut()
                }
            })
            .and_then(|rows| rows.iter_mut().find(|row| row.id == row_id))
        {
            if model {
                row.model_custom = custom;
                row.model_menu = false;
            } else {
                row.effort_custom = custom;
                row.effort_menu = false;
            }
        }
        cx.notify();
    }
}
