//! Tool calls as quiet lines that open to what the Agent reported.
use super::{
    tool_details::change_notes,
    tool_sentences::{failed_calls, tool_icon, tool_sentence, tool_unfinished},
    transcript_line::{opened, TranscriptLine},
    *,
};

/// 70% of the error color on the panel, so one failure stays quiet.
const FAILED: u32 = 0xa96868;

impl NativeManagementPanel {
    /// Calls and the thoughts between them, behind one sentence.
    pub(super) fn tool_run(
        &self,
        id: &str,
        items: &[ManagementMessage],
        live: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if let [call] = items {
            return self.tool_line(id, call, None, cx);
        }
        let Some(local) = self.local.get(id) else {
            return div().into_any_element();
        };
        let calls = || items.iter().filter_map(|item| item.tool.as_ref());
        let keys = calls().map(|tool| tool.key.clone()).collect::<Vec<_>>();
        let anchor = keys[0].clone();
        let open = keys.iter().any(|key| {
            local.expanded_tool_groups.contains(key) || local.expanded_tools.contains(key)
        });
        let failed = failed_calls(items);
        let files = calls()
            .flat_map(|tool| tool.files.iter().cloned())
            .collect::<Vec<_>>();
        let (target, group) = (id.to_owned(), anchor.clone());
        let row = TranscriptLine {
            id: format!("management-tool-group-{anchor}"),
            icon: Some((tool_icon(items), MUTED)),
            label: tool_sentence(self.locale, items, live),
            note: (failed > 0).then(|| {
                let text =
                    chat_template(self.locale, "{count} failed", "count", &failed.to_string());
                format!("· {text}")
            }),
            detail: items.last().filter(|_| live).map(|last| last.text.clone()),
            counts: change_notes(&files),
            open: Some(open),
            strong: false,
        }
        .render()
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
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .child(row)
            .when(open, |run| {
                run.child(opened(self.run_members(id, items, &anchor, local, cx)).w_full())
            })
            .into_any_element()
    }

    fn run_members(
        &self,
        id: &str,
        items: &[ManagementMessage],
        anchor: &String,
        local: &LocalSession,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        items
            .chunk_by(|a, b| a.tool.is_none() && b.tool.is_none())
            .map(|chunk| match chunk {
                [call] if call.tool.is_some() => self.tool_line(id, call, Some(anchor), cx),
                thoughts => self.thought(thoughts, local, cx).into_any_element(),
            })
            .collect()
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
        let color = if status == Some("failed") {
            FAILED
        } else {
            MUTED
        };
        let note = (!matches!(status, None | Some("completed"))).then(|| {
            let text = if tool_unfinished(tool) && !self.turn_live() {
                // The turn is over, so nobody will finish this call.
                self.t("Status not reported")
            } else {
                self.t(tool_status(status))
            };
            format!("· {text}")
        });
        let (key, group, target) = (tool.key.clone(), group.cloned(), id.to_owned());
        let row = TranscriptLine {
            id: format!("management-tool-{}", tool.key),
            icon: Some((tool_icon(std::slice::from_ref(message)), color)),
            label: message.text.clone(),
            note,
            counts: change_notes(&tool.files),
            open: Some(open),
            ..Default::default()
        }
        .render()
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
            .items_start()
            .child(row)
            .when(open, |line| {
                let details = if self.chat_features() {
                    self.reported_details(local, tool, cx)
                } else {
                    self.tool_details(message, tool, cx)
                };
                line.child(opened([details.into_any_element()]).w_full())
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
            .py_1()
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
            details = details.child(chat_text(self.locale, "Raw result reported; content not retained."));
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
            chat_text(self.locale, "Raw input and output are not retained in chat history."),
        ))
    }
}
