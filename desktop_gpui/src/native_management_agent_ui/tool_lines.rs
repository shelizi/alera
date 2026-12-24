//! Tool calls as quiet lines that open to what the Agent reported.
use super::{
    tool_details::change_notes,
    transcript_rows::{failed_calls, tool_sentence, tool_unfinished},
    transcript_view::line,
    *,
};

const FAILED: u32 = 0xe38383;

impl NativeManagementPanel {
    pub(super) fn tool_run(
        &self,
        id: &str,
        calls: &[ManagementMessage],
        live: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if let [call] = calls {
            return self.tool_line(id, call, None, cx);
        }
        let Some(local) = self.local.get(id) else {
            return div().into_any_element();
        };
        let keys = calls
            .iter()
            .filter_map(|call| call.tool.as_ref().map(|tool| tool.key.clone()))
            .collect::<Vec<_>>();
        let anchor = keys[0].clone();
        let open = keys.iter().any(|key| {
            local.expanded_tool_groups.contains(key) || local.expanded_tools.contains(key)
        });
        let failed = failed_calls(calls);
        let files = calls
            .iter()
            .filter_map(|call| call.tool.as_ref())
            .flat_map(|tool| tool.files.iter().cloned())
            .collect::<Vec<_>>();
        let mut notes = change_notes(&files);
        notes.extend((failed > 0).then(|| {
            let text = chat_template(self.locale, "{count} failed", "count", &failed.to_string());
            (text, FAILED)
        }));
        let (target, group) = (id.to_owned(), anchor.clone());
        let row = line(
            format!("management-tool-group-{anchor}"),
            tool_sentence(self.locale, calls, live),
            notes,
            Some(open),
        )
        .on_click(cx.listener(move |panel, _, _, cx| {
            if panel.selected.as_deref() != Some(target.as_str()) {
                return;
            }
            if let Some(local) = panel.local.get_mut(&target) {
                let opened = keys.iter().any(|key| {
                    local.expanded_tool_groups.contains(key) || local.expanded_tools.contains(key)
                });
                if opened {
                    for key in &keys {
                        local.expanded_tool_groups.remove(key);
                        local.expanded_tools.remove(key);
                    }
                } else {
                    local.expand_group(&group);
                }
                local.dirty_tool(&group);
            }
            panel.load_tool_details(cx);
            cx.notify();
        }));
        let mut run = div().w_full().min_w_0().flex().flex_col().child(row);
        if open {
            run = run.child(
                div().pl_4().flex().flex_col().children(
                    calls
                        .iter()
                        .map(|call| self.tool_line(id, call, Some(&anchor), cx))
                        .collect::<Vec<_>>(),
                ),
            );
        }
        run.into_any_element()
    }

    fn tool_line(
        &self,
        id: &str,
        message: &ManagementMessage,
        group: Option<&String>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let (Some(tool), Some(local)) = (&message.tool, self.local.get(id)) else {
            return div().into_any_element();
        };
        let open = local.expanded_tools.contains(&tool.key);
        let status = tool.status();
        let mut notes = change_notes(&tool.files);
        notes.extend((!matches!(status, None | Some("completed"))).then(|| {
            let color = if status == Some("failed") {
                FAILED
            } else {
                MUTED
            };
            let text = if tool_unfinished(tool) && !self.turn_live() {
                // The turn is over, so nobody will finish this call.
                self.t("Status not reported")
            } else {
                self.t(tool_status(status))
            };
            (text, color)
        }));
        let (key, group, target) = (tool.key.clone(), group.cloned(), id.to_owned());
        let row = line(
            format!("management-tool-{}", tool.key),
            message.text.clone(),
            notes,
            Some(open),
        )
        .on_click(cx.listener(move |panel, _, _, cx| {
            if panel.selected.as_deref() != Some(target.as_str()) {
                return;
            }
            if let Some(local) = panel.local.get_mut(&target) {
                if let Some(group) = &group {
                    local.expand_group(group);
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
            panel.load_tool_details(cx);
            cx.notify();
        }));
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .child(row)
            .when(open, |line| {
                line.child(if self.chat_features() {
                    self.reported_details(local, tool, cx)
                } else {
                    self.tool_details(message, tool, cx)
                })
            })
            .into_any_element()
    }

    /// What is known of a call when the Host keeps no details.
    fn tool_details(
        &self,
        message: &ManagementMessage,
        tool: &management_center::ManagementToolCall,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let muted = |text: String| div().text_color(rgb(MUTED)).child(text);
        let mut details = div()
            .pl_4()
            .pb_2()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .text_xs()
            .child(message.text.clone())
            .child(muted(self.tf(
                if tool.updates == 1 {
                    "{status} · {count} event"
                } else {
                    "{status} · {count} events"
                },
                &[
                    ("status", &self.t(tool_status(tool.status()))),
                    ("count", &tool.updates.to_string()),
                ],
            )))
            .child(muted(self.t("Reported status history")));
        for state in &tool.statuses {
            details = details.child(format!("• {}", self.t(tool_status(Some(state)))));
        }
        if tool.statuses.is_empty() {
            details = details.child(self.t("No status reported by the Agent."));
        }
        if let Some(kind) = &tool.tool_kind {
            details = details.child(self.tf("Tool type: {kind}", &[("kind", &self.t(kind))]));
        }
        if let Some(summary) = &tool.result_summary {
            let counts = ["text", "diff", "terminal", "other"]
                .into_iter()
                .zip(summary)
                .filter(|(_, count)| **count > 0)
                .map(|(label, count)| format!("{}: {count}", self.t(label)))
                .collect::<Vec<_>>();
            details = details
                .child(muted(self.t("Latest reported result")))
                .child(if counts.is_empty() {
                    self.t("No result items reported in this update.")
                } else {
                    counts.join(" · ")
                });
        }
        if tool.raw_output_reported {
            details = details.child(self.t("Raw result reported; content not retained."));
        }
        if let Some(call_id) = &tool.id {
            let copy = call_id.clone();
            details = details.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().min_w_0().truncate().child(call_id.clone()))
                    .child(
                        localized_action(
                            self.locale,
                            gpui::SharedString::from(format!("management-copy-tool-{}", tool.key)),
                            "Copy ID",
                            true,
                        )
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                        })),
                    ),
            );
        }
        details.child(muted(
            self.t("Raw input and output are not retained in chat history."),
        ))
    }
}
