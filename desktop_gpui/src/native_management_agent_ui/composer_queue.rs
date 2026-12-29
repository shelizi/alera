//! What waits above the composer: the tasks of the Agent and queued messages,
//! in one frame that is tucked against the box.
use super::{chat_project::ChatProject, rooms_view::first_line, *};

const CORNER: f32 = 14.;

impl NativeManagementPanel {
    pub(super) fn composer_tray(
        &self,
        local: &LocalSession,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let tasks = self.tasks_tray(local, cx);
        let queue = self.queue_tray(local, cx);
        let unread = self.unread_tray();
        let divided = tasks.is_some() && (queue.is_some() || unread.is_some());
        if tasks.is_none() && queue.is_none() && unread.is_none() {
            return None;
        }
        Some(
            div()
                .mx_2()
                .min_w_0()
                .rounded_t(px(CORNER))
                .border_t_1()
                .border_l_1()
                .border_r_1()
                .border_color(rgb(BORDER_ACTIVE))
                .bg(rgb(TOOLBAR))
                .overflow_hidden()
                .text_xs()
                .children(tasks)
                .when(divided, |tray| {
                    tray.child(div().h(px(1.)).bg(rgb(BORDER_ACTIVE)))
                })
                .children(unread)
                .children(queue),
        )
    }

    /// What the Agent has and did not read yet. It cannot be taken back.
    fn unread_tray(&self) -> Option<gpui::Div> {
        let unread = self.view["live"]["unread"].as_array()?;
        if unread.is_empty() {
            return None;
        }
        let texts = unread.iter().map(|item| {
            let text = field(item, "text");
            let about = ChatProject::read(&item["project"]).map(|project| project.tag());
            let text = div().min_w_0().truncate().child(first_line(&text));
            let row = div().min_w_0().flex().items_center().gap_2().child(text);
            row.children(about.map(|tag| tag.flex_shrink_0()))
        });
        Some(
            div()
                .px_3()
                .py(px(6.))
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_color(rgb(MUTED))
                        .child(self.t("Given to the Agent, Not Read Yet")),
                )
                .children(texts),
        )
    }

    fn queue_tray(&self, local: &LocalSession, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let queue = &local.chat.queue;
        if queue.is_empty() {
            return None;
        }
        let folded = local.chat.queue_folded;
        let label = if folded {
            let count = queue.items().len().to_string();
            chat_template(self.locale, "{count} queued", "count", &count)
        } else {
            chat_text(self.locale, "Queued")
        };
        let chevron = if folded {
            UiIcon::ChevronRight
        } else {
            UiIcon::ChevronDown
        };
        let header = div()
            .h(px(32.))
            .px_3()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .id("management-queue-fold")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .text_color(rgb(MUTED))
                    .hover(|style| style.text_color(rgb(TEXT)))
                    .child(label)
                    .child(icon(chevron, 14., MUTED).flex_shrink_0())
                    .on_click(cx.listener(|panel, _, _, cx| {
                        let id = panel.selected.clone();
                        if let Some(local) = id.and_then(|id| panel.local.get_mut(&id)) {
                            local.chat.queue_folded = !local.chat.queue_folded;
                        }
                        cx.notify();
                    })),
            )
            .when(queue.paused, |header| {
                header
                    .child(
                        tray_action(
                            "management-queue-clear",
                            chat_text(self.locale, "Clear All"),
                            true,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| panel.clear_queue(cx))),
                    )
                    .child(
                        tray_action(
                            "management-queue-resume",
                            chat_text(self.locale, "Resume"),
                            !local.unknown_prompt,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| panel.resume_queue(cx))),
                    )
            });
        Some(
            div()
                .flex()
                .flex_col()
                .child(header)
                .when(queue.paused, |tray| {
                    tray.child(div().px_3().pb_2().text_color(rgb(MUTED)).child(chat_text(
                        self.locale,
                        "Queued messages are paused because the last turn did not finish normally.",
                    )))
                })
                .when(!folded, |tray| tray.child(self.queue_rows(local, cx))),
        )
    }

    fn queue_rows(
        &self,
        local: &LocalSession,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let editable = local.draft_is_empty(cx);
        let sendable = local.chat.outgoing.is_none() && !local.unknown_prompt;
        let small = |id: String, kind, label: &str| {
            icon_button(
                gpui::SharedString::from(id),
                kind,
                chat_text(self.locale, label),
                false,
            )
            .w(px(24.))
            .h(px(24.))
        };
        let rows = local
            .chat
            .queue
            .items()
            .enumerate()
            .map(|(index, prompt)| {
                let group = gpui::SharedString::from(format!("management-queue-{index}"));
                let files = prompt.files.len();
                div()
                    .group(group.clone())
                    .h(px(30.))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(icon(UiIcon::List, 14., MUTED).flex_shrink_0())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(prompt.preview().to_owned()),
                    )
                    .children(prompt.project.as_ref().map(|about| about.tag().flex_shrink_0()))
                    .when(files > 0, |row| {
                        row.child(icon(UiIcon::Attach, 13., MUTED).flex_shrink_0())
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(rgb(MUTED))
                                    .child(files.to_string()),
                            )
                    })
                    .child(
                        div()
                            .flex()
                            .opacity(0.)
                            .group_hover(group, |style| style.opacity(1.))
                            .child(
                                small(
                                    format!("management-queue-edit-{index}"),
                                    UiIcon::Edit,
                                    "Edit Queued Message",
                                )
                                .disabled(!editable)
                                .on_click(cx.listener(
                                    move |panel, _, _, cx| panel.take_queued(index, true, cx),
                                )),
                            )
                            .child(
                                small(
                                    format!("management-queue-delete-{index}"),
                                    UiIcon::Delete,
                                    "Delete Queued Message",
                                )
                                .on_click(cx.listener(
                                    move |panel, _, _, cx| panel.take_queued(index, false, cx),
                                )),
                            ),
                    )
                    .child(
                        tray_action(
                            gpui::SharedString::from(format!("management-queue-now-{index}")),
                            chat_text(self.locale, "Send Now"),
                            sendable,
                        )
                        .on_click(cx.listener(move |panel, _, _, cx| panel.send_now(index, cx))),
                    )
            })
            .collect::<Vec<_>>();
        div()
            .id("management-queue")
            .max_h(px(150.))
            .overflow_y_scroll()
            .pb_1()
            .flex()
            .flex_col()
            .children(rows)
    }
}

/// Text buttons as small as the lines they sit in.
fn tray_action(
    id: impl Into<gpui::ElementId>,
    label: String,
    enabled: bool,
) -> gpui_kit::component::button::Button {
    gpui_kit::component::button::Button::new(id)
        .ghost()
        .xsmall()
        .label(label)
        .disabled(!enabled)
}
