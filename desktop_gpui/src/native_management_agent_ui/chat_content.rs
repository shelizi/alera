//! Management transcript rows and model-settings presentation.

use super::{markdown_view::markdown_blocks, *};

impl NativeManagementPanel {
    pub(super) fn history_row(&self, target: &str, index: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(id) = self.selected.as_ref().filter(|id| id.as_str() == target) else {
            return div().into_any_element();
        };
        let Some(local) = self.local.get(id) else {
            return div().into_any_element();
        };
        let Some(item) = local.history_rows.get(index) else {
            return div().into_any_element();
        };
        #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
        if let Some(rendered) = &self.smoke_rendered {
            rendered.borrow_mut().push(index);
        }
        let enabled = self.fresh && !self.busy;
        let mut messages = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .px_2()
            .py_1();
        if item.key == "header" {
            let cache = self.caches.get(id);
            if cache.is_some_and(|c| c.has_older && !c.local_limit) {
                messages = messages.child(
                    localized_action(
                        self.locale,
                        "management-older",
                        "Load earlier messages",
                        enabled,
                    )
                    .on_click(cx.listener(|panel, _, _, cx| panel.older(cx))),
                );
            }
            if cache.is_some_and(|c| c.gap || c.pruned || c.local_limit) {
                messages = messages.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(self.t("Earlier history is unavailable or limited by retention.")),
                );
            }
            return messages.into_any_element();
        }
        if item.key == "footer" {
            let scope = self.scope();
            let live = &self.view["live"];
            if let Some(scope) = scope.as_ref() {
                messages = messages.children(self.reviews(scope, cx));
            }
            if let Some(saved) = self.view["recentActionReceipts"].as_array() {
                let recent = saved
                    .iter()
                    .filter(|receipt| {
                        receipt["taskStatus"].is_string()
                            || !live["actions"].as_array().is_some_and(|rows| {
                                rows.iter().any(|row| {
                                    row["actionId"] == receipt["actionId"]
                                        && row["status"] == receipt["status"]
                                })
                            })
                    })
                    .take(16)
                    .collect::<Vec<_>>();
                if !recent.is_empty() {
                    messages = messages.child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(self.t("Saved action receipts")),
                    );
                    for receipt in recent {
                        let task_note = match receipt["taskStatus"].as_str() {
                            Some("startObserved") => {
                                "Matching native turn started; end not confirmed."
                            }
                            Some("turnEnded") => {
                                "Matching native turn ended; work success is not verified."
                            }
                            Some("interrupted") => "Matching native turn was interrupted.",
                            Some("notObserved") => "Agent turn not verified.",
                            _ => "",
                        };
                        messages = messages.child(
                            div()
                                .rounded_md()
                                .bg(rgb(ELEVATED))
                                .p_2()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(format!(
                                    "{} - {}",
                                    self.t(&field(receipt, "actionKind")),
                                    self.t(&field(receipt, "status"))
                                ))
                                .child(div().text_xs().child(format!(
                                    "{}\n{}\n{}\n{}",
                                    field(receipt, "updatedAt"),
                                    field(receipt, "actionId"),
                                    field(receipt, "note"),
                                    self.t(task_note)
                                ))),
                        );
                    }
                }
            }
            return messages.into_any_element();
        }
        let range = item.range.clone();
        if range.is_empty() || range.end > self.messages.len() {
            return messages.into_any_element();
        }
        let group_anchor =
            if range.len() > 1 {
                let keys = self.messages[range.clone()]
                    .iter()
                    .filter_map(|message| message.tool.as_ref().map(|tool| tool.key.clone()))
                    .collect::<Vec<_>>();
                let anchor = keys[0].clone();
                let expanded = keys.iter().any(|key| {
                    local.expanded_tool_groups.contains(key) || local.expanded_tools.contains(key)
                });
                let target = id.clone();
                let group_key = anchor.clone();
                let count = keys.len().to_string();
                messages =
                    messages.child(
                        div()
                            .id(gpui::SharedString::from(format!(
                                "management-tool-group-{anchor}"
                            )))
                            .cursor_pointer()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(BORDER))
                            .bg(rgb(ELEVATED))
                            .p_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_color(rgb(MUTED)).child(if expanded {
                                "▾"
                            } else {
                                "▸"
                            }))
                            .child(div().flex_1().min_w_0().text_sm().child(
                                self.tf("{count} completed tool calls", &[("count", &count)]),
                            ))
                            .on_click(cx.listener(move |panel, _, _, cx| {
                                if panel.selected.as_deref() != Some(target.as_str()) {
                                    return;
                                }
                                if let Some(local) = panel.local.get_mut(&target) {
                                    let opened = keys.iter().any(|key| {
                                        local.expanded_tool_groups.contains(key)
                                            || local.expanded_tools.contains(key)
                                    });
                                    if opened {
                                        for key in &keys {
                                            local.expanded_tool_groups.remove(key);
                                            local.expanded_tools.remove(key);
                                        }
                                    } else {
                                        if local.expanded_tool_groups.len() >= 256 {
                                            local.dirty_all_tools();
                                            local.expanded_tool_groups.clear();
                                        }
                                        local.expanded_tool_groups.insert(group_key.clone());
                                    }
                                    local.dirty_tool(&group_key);
                                }
                                cx.notify();
                            })),
                    );
                if !expanded {
                    return messages.into_any_element();
                }
                Some(anchor)
            } else {
                None
            };
        for message_index in range {
            let message = &self.messages[message_index];
            if let Some(tool) = &message.tool {
                let expanded = local.expanded_tools.contains(&tool.key);
                let key = tool.key.clone();
                let group = group_anchor.clone();
                let target = id.clone();
                let status = tool.status();
                let color = match status {
                    Some("completed") => 0x73bb89,
                    Some("failed") => 0xe38383,
                    Some("in_progress") => 0x8bb5ed,
                    _ => MUTED,
                };
                let mut row = div()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .bg(rgb(ELEVATED))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!(
                                "management-tool-{}",
                                tool.key
                            )))
                            .cursor_pointer()
                            .p_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_xs().text_color(rgb(color)).child(if expanded {
                                "▾"
                            } else {
                                "▸"
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().truncate().child(message.text.clone()))
                                    .child(div().text_xs().text_color(rgb(color)).child(self.tf(
                                        if tool.updates == 1 {
                                            "{status} · {count} event"
                                        } else {
                                            "{status} · {count} events"
                                        },
                                        &[
                                            ("status", &self.t(tool_status(status))),
                                            ("count", &tool.updates.to_string()),
                                        ],
                                    ))),
                            )
                            .on_click(cx.listener(move |panel, _, _, cx| {
                                if panel.selected.as_deref() != Some(target.as_str()) {
                                    return;
                                }
                                if let Some(local) = panel.local.get_mut(&target) {
                                    if let Some(group) = &group {
                                        if !local.expanded_tool_groups.contains(group) {
                                            if local.expanded_tool_groups.len() >= 256 {
                                                local.dirty_all_tools();
                                                local.expanded_tool_groups.clear();
                                            }
                                            local.expanded_tool_groups.insert(group.clone());
                                        }
                                    }
                                    if !local.expanded_tools.remove(&key) {
                                        if local.expanded_tools.len() >= 256 {
                                            local.dirty_all_tools();
                                            local.expanded_tools.clear();
                                        }
                                        local.expanded_tools.insert(key.clone());
                                    }
                                    local.dirty_tool(&key);
                                }
                                cx.notify();
                            })),
                    );
                if expanded {
                    let mut details = div()
                        .p_2()
                        .border_t_1()
                        .border_color(rgb(BORDER))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .text_xs()
                        .child(message.text.clone())
                        .child(
                            div()
                                .text_color(rgb(MUTED))
                                .child(self.t("Reported status history")),
                        );
                    for state in &tool.statuses {
                        details = details.child(format!("• {}", self.t(tool_status(Some(state)))));
                    }
                    if tool.statuses.is_empty() {
                        details = details.child(self.t("No status reported by the Agent."));
                    }
                    if let Some(kind) = &tool.tool_kind {
                        details =
                            details.child(self.tf("Tool type: {kind}", &[("kind", &self.t(kind))]));
                    }
                    if let Some(summary) = &tool.result_summary {
                        let counts = ["text", "diff", "terminal", "other"]
                            .into_iter()
                            .zip(summary)
                            .filter(|(_, count)| **count > 0)
                            .map(|(label, count)| format!("{}: {count}", self.t(label)))
                            .collect::<Vec<_>>();
                        details = details
                            .child(
                                div()
                                    .text_color(rgb(MUTED))
                                    .child(self.t("Latest reported result")),
                            )
                            .child(if counts.is_empty() {
                                self.t("No result items reported in this update.")
                            } else {
                                counts.join(" · ")
                            });
                    }
                    if tool.raw_output_reported {
                        details =
                            details.child(self.t("Raw result reported; content not retained."));
                    }
                    if let Some(call_id) = &tool.id {
                        let copy = call_id.clone();
                        details = details.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(div().flex_1().min_w_0().truncate().child(call_id.clone()))
                                .child(
                                    localized_action(
                                        self.locale,
                                        gpui::SharedString::from(format!(
                                            "management-copy-tool-{}",
                                            tool.key
                                        )),
                                        "Copy ID",
                                        true,
                                    )
                                    .on_click(cx.listener(
                                        move |_, _, _, cx| {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                copy.clone(),
                                            ));
                                        },
                                    )),
                                ),
                        );
                    }
                    row =
                        row.child(details.child(div().text_color(rgb(MUTED)).child(
                            self.t("Raw input and output are not retained in chat history."),
                        )));
                }
                messages = messages.child(row);
                continue;
            }
            let copy = message.text.clone();
            let message_key = format!("management-message-{id}-{}", message.key);
            let body = self
                .markdown
                .get(&message.text)
                .filter(|_| message.kind == "Agent")
                .map(|(blocks, _)| markdown_blocks(self.locale, blocks, &message_key, cx))
                .unwrap_or_else(|| {
                    div()
                        .text_sm()
                        .child(if message.kind == "Status" {
                            self.status_text(&message.text)
                        } else {
                            message.text.clone()
                        })
                        .into_any_element()
                });
            messages = messages.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .bg(rgb(if message.kind == "You" {
                        ELEVATED
                    } else {
                        PANEL
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .flex_1()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(self.t(message.kind)),
                            )
                            .child(
                                localized_action(
                                    self.locale,
                                    gpui::SharedString::from(format!("{message_key}-copy")),
                                    "Copy",
                                    true,
                                )
                                .on_click(cx.listener(
                                    move |_, _, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            copy.clone(),
                                        ));
                                    },
                                )),
                            ),
                    )
                    .child(body),
            );
        }
        messages.into_any_element()
    }

    pub(super) fn config_selector(
        &self,
        scope: Option<ManagementScope>,
        archived: bool,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let live = &self.view["live"];
        let pending = live["configChangePending"] == true;
        let enabled = self.fresh
            && !self.busy
            && !pending
            && !archived
            && live["phase"] == "ready"
            && scope.is_some();
        let mut rows = div().flex().flex_col().gap_1();
        let agent_enabled = self.fresh && !self.busy && self.creation.is_none();
        let label = self.tf(
            "Agent: {agent}",
            &[(
                "agent",
                provider_label(&field(&self.view["record"], "provider")),
            )],
        );
        let mut controls = div().flex().flex_wrap().items_center().gap_1().child(
            action(
                "management-agent-selector",
                format!("{label}  ▴"),
                agent_enabled,
            )
            .on_click(cx.listener(|panel, _, _, cx| panel.open_quick_agent_menu(cx))),
        );
        if let Some(choices) = &self.quick_agent_choices {
            let mut menu = div()
                .id("management-quick-agent-options")
                .flex()
                .flex_col()
                .gap_1()
                .max_h(px(140.))
                .overflow_y_scroll();
            for (index, provider) in choices.iter().enumerate() {
                let provider = provider.clone();
                let source = self.selected.clone();
                menu = menu.child(
                    action(
                        gpui::SharedString::from(format!("management-quick-agent-{index}")),
                        self.tf(
                            "New session · {agent}",
                            &[("agent", provider_label(&provider))],
                        ),
                        agent_enabled,
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        if panel.selected == source
                            && panel
                                .quick_agent_choices
                                .as_ref()
                                .is_some_and(|c| c.contains(&provider))
                        {
                            panel.create_quick_for(Some(provider.clone()), cx);
                        }
                    })),
                );
            }
            rows = rows.child(menu);
        }
        let options = live["configOptions"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        if !options
            .iter()
            .any(|o| o["category"] == "model" || o["id"] == "model")
        {
            let label =
                if self.fresh && matches!(live["phase"].as_str(), Some("stopped" | "failed")) {
                    "Model: loads when you write"
                } else if self.fresh && live["phase"] == "ready" {
                    "Model: no options reported"
                } else {
                    "Model: waiting for Agent"
                };
            controls = controls.child(localized_action(
                self.locale,
                "management-model-unavailable",
                label,
                false,
            ));
        }
        if let Some(primary) = options
            .iter()
            .find(|o| o["category"] == "model" || o["id"] == "model")
            .or_else(|| options.first())
        {
            let current = primary["options"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|choice| choice["value"] == primary["currentValue"])
                .map(|choice| field(choice, "name"))
                .unwrap_or_else(|| field(primary, "currentValue"));
            let label = format!("{}: {}  ▾", field(primary, "name"), current);
            controls = controls.child(
                action("management-model-selector", label, enabled).on_click(cx.listener(
                    |panel, _, _, cx| {
                        panel.quick_agent_choices = None;
                        panel.session_options_open = false;
                        panel.config_menu = !panel.config_menu;
                        cx.notify();
                    },
                )),
            );
            if self.config_menu && enabled {
                let mut menu = div()
                    .id("management-model-options")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .max_h(px(180.))
                    .overflow_y_scroll();
                for (option_index, option) in options.iter().enumerate() {
                    let config_id = field(option, "id");
                    if config_id.is_empty() {
                        continue;
                    }
                    menu = menu.child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(field(option, "name")),
                    );
                    for (choice_index, choice) in option["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .enumerate()
                    {
                        let value = field(choice, "value");
                        let selected = choice["value"] == option["currentValue"];
                        let label = format!(
                            "{}{}",
                            if selected { "✓ " } else { "" },
                            field(choice, "name")
                        );
                        let target = scope.clone().unwrap();
                        let config_id = config_id.clone();
                        menu = menu.child(
                            action(
                                gpui::SharedString::from(format!(
                                    "management-config-{option_index}-{choice_index}"
                                )),
                                label,
                                !selected && !value.is_empty(),
                            )
                            .on_click(cx.listener(
                                move |panel, _, _, cx| {
                                    panel.change_config_option(
                                        target.clone(),
                                        config_id.clone(),
                                        value.clone(),
                                        cx,
                                    )
                                },
                            )),
                        );
                    }
                }
                rows = rows.child(menu);
            }
        }
        if pending {
            rows = rows.child(div().text_xs().child(self.t("Changing model settings…")));
        }
        if let Some(error) = live["configChangeError"].as_str() {
            rows = rows.child(div().text_xs().child(self.t(error)));
        }
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(rows)
            .child(controls)
            .into_any_element()
    }
}
