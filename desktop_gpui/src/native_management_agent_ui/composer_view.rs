//! The composer: queued messages, one rounded box, and one round button.
use super::{chat_sending::SubmitRoute, transcript_view::column, *};
use gpui_kit::component::input::{Escape, IndentInline, MoveDown, MoveUp, Paste};

impl NativeManagementPanel {
    /// Shown only to someone who scrolled up to read.
    pub(super) fn jump_button(&self, id: &str, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let list = &self.local.get(id)?.history_list;
        // The end is unknown while rows above or below were never measured.
        if list.is_following_tail() || list.is_scrolled_to_end() == Some(true) {
            return None;
        }
        let target = id.to_owned();
        Some(
            div()
                .absolute()
                .bottom(px(8.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .rounded_full()
                        .bg(rgb(ELEVATED))
                        .border_1()
                        .border_color(rgb(BORDER_ACTIVE))
                        .shadow_md()
                        .child(
                            icon_button(
                                "management-latest",
                                UiIcon::ArrowDown,
                                chat_text(self.locale, "Jump to Latest Message"),
                                false,
                            )
                            .rounded(px(15.))
                            .on_click(cx.listener(
                                move |panel, _, _, cx| {
                                    if panel.selected.as_deref() == Some(target.as_str()) {
                                        panel.follow = true;
                                        cx.notify();
                                    }
                                },
                            )),
                        ),
                ),
        )
    }

    fn queue_cards(&self, local: &LocalSession, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let queue = &local.chat.queue;
        if queue.is_empty() {
            return None;
        }
        let note = if queue.paused {
            chat_text(
                self.locale,
                "Queued messages are paused because the last turn did not finish normally.",
            )
        } else {
            chat_template(
                self.locale,
                "{count} queued, sent when this turn ends",
                "count",
                &queue.items().len().to_string(),
            )
        };
        let editable = local.draft_is_empty(cx);
        let steerable = local.chat.outgoing.is_none() && !local.unknown_prompt;
        let cards = queue
            .items()
            .enumerate()
            .map(|(index, prompt)| {
                let preview = prompt.preview().to_owned();
                let files = prompt.files.len();
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(BORDER_ACTIVE))
                    .bg(rgb(TOOLBAR))
                    .child(div().flex_1().min_w_0().truncate().child(preview))
                    .when(files > 0, |card| {
                        card.child(icon(UiIcon::Attach, 13., MUTED).flex_shrink_0())
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(files.to_string()),
                            )
                    })
                    .child(
                        icon_button(
                            gpui::SharedString::from(format!("management-queue-now-{index}")),
                            UiIcon::ArrowUp,
                            chat_text(self.locale, "Send Now"),
                            false,
                        )
                        .disabled(!steerable)
                        .on_click(cx.listener(move |panel, _, _, cx| panel.send_now(index, cx))),
                    )
                    .child(
                        icon_button(
                            gpui::SharedString::from(format!("management-queue-edit-{index}")),
                            UiIcon::Edit,
                            chat_text(self.locale, "Edit Queued Message"),
                            false,
                        )
                        .disabled(!editable)
                        .on_click(
                            cx.listener(move |panel, _, _, cx| panel.take_queued(index, true, cx)),
                        ),
                    )
                    .child(
                        icon_button(
                            gpui::SharedString::from(format!("management-queue-delete-{index}")),
                            UiIcon::Close,
                            chat_text(self.locale, "Delete Queued Message"),
                            false,
                        )
                        .on_click(
                            cx.listener(move |panel, _, _, cx| panel.take_queued(index, false, cx)),
                        ),
                    )
            })
            .collect::<Vec<_>>();
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(div().flex_1().min_w_0().child(note))
                        .when(queue.paused, |row| {
                            row.child(
                                action(
                                    "management-queue-resume",
                                    chat_text(self.locale, "Resume"),
                                    !local.unknown_prompt,
                                )
                                .on_click(cx.listener(|panel, _, _, cx| panel.resume_queue(cx))),
                            )
                        }),
                )
                .child(
                    div()
                        .id("management-queue")
                        .max_h(px(140.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(cards),
                ),
        )
    }

    fn primary_button(
        &self,
        local: &LocalSession,
        cx: &mut Context<Self>,
    ) -> gpui_kit::component::button::Button {
        let route = self.submit_route(cx);
        let empty = local.draft.read(cx).query().trim().is_empty() && local.chat.files.is_empty();
        let stop = empty && self.stoppable();
        let enabled = stop || route.is_some();
        let label = if stop {
            "Stop Agent"
        } else if route == Some(SubmitRoute::Queue) {
            "Queue Message"
        } else {
            "Send Message"
        };
        let button = gpui_kit::component::button::Button::new(if stop {
            "management-cancel"
        } else {
            "management-send"
        })
        .tooltip(chat_text(self.locale, label))
        .compact()
        .w(px(30.))
        .h(px(30.))
        .p_0()
        .rounded(px(15.))
        .flex_shrink_0()
        .disabled(!enabled)
        .child(if stop {
            div()
                .size(px(10.))
                .rounded(px(2.))
                .bg(rgb(BG))
                .into_any_element()
        } else {
            icon(UiIcon::ArrowUp, 16., if enabled { BG } else { MUTED }).into_any_element()
        })
        .on_click(cx.listener(move |panel, _, window, cx| {
            if stop {
                panel.stop_turn(cx);
            } else {
                panel.submit_draft(window, cx);
            }
        }));
        if enabled {
            button.primary().bg(rgb(TEXT))
        } else {
            button.secondary()
        }
    }

    pub(super) fn composer(
        &self,
        id: &str,
        archived: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let Some(local) = self.local.get(id) else {
            return div().into_any_element();
        };
        let mut content = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .pt_1()
            .pb_3();
        if local.unknown_prompt {
            let target = id.to_owned();
            content = content.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .text_xs()
                    .child(self.t("Previous prompt outcome unknown. Inspect before retrying."))
                    .child(
                        localized_action(
                            self.locale,
                            "management-dismiss-unknown",
                            "Dismiss warning",
                            self.fresh && !self.busy,
                        )
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            if let Some(local) = panel.local.get_mut(&target) {
                                local.unknown_prompt = false;
                            }
                            cx.notify();
                        })),
                    ),
            );
        }
        let (menus, controls) = self.config_selector(self.scope(), archived, cx);
        content = content
            .children(self.tasks_tray(local, cx))
            .children(self.queue_cards(local, cx))
            .child(menus);
        if archived {
            return column(content.child(controls)).into_any_element();
        }
        if local.chat.queue.is_full() && !local.draft_is_empty(cx) {
            content = content.child(div().text_xs().text_color(rgb(MUTED)).child(chat_text(
                self.locale,
                "The queue is full. Wait for a turn to end or delete a queued message.",
            )));
        }
        let input_id = id.to_owned();
        let focused = local.draft.clone();
        content = content.children(self.completion_list(cx)).child(
            div()
                .on_key_down(
                    cx.listener(move |panel, event: &gpui::KeyDownEvent, window, cx| {
                        let Some(local) = panel.local.get(&input_id) else {
                            return;
                        };
                        let input = local.draft.read(cx);
                        let key = &event.keystroke;
                        if panel.selected.as_deref() != Some(input_id.as_str())
                            || !input.focus_handle(cx).is_focused(window)
                            || input.composing()
                            || key.modifiers.shift
                            || key.modifiers.control
                            || key.modifiers.alt
                            || key.modifiers.platform
                            || key.modifiers.function
                            || (key.key != "enter" && key.key != "return")
                        {
                            return;
                        }
                        if !panel.accept_completion(None, window, cx) {
                            panel.submit_draft(window, cx);
                        }
                        cx.stop_propagation();
                    }),
                )
                // Captured, because the field itself would consume the arrows.
                .capture_action(cx.listener(|panel, _: &MoveUp, _, cx| {
                    if panel.move_completion(false, cx) || panel.recall_prompt(true, cx) {
                        cx.stop_propagation();
                    }
                }))
                .capture_action(cx.listener(|panel, _: &MoveDown, _, cx| {
                    if panel.move_completion(true, cx) || panel.recall_prompt(false, cx) {
                        cx.stop_propagation();
                    }
                }))
                .capture_action(cx.listener(|panel, _: &IndentInline, window, cx| {
                    if panel.accept_completion(None, window, cx) {
                        cx.stop_propagation();
                    }
                }))
                .capture_action(cx.listener(|panel, _: &Escape, _, cx| {
                    if panel.dismiss_completion(cx) {
                        cx.stop_propagation();
                    }
                }))
                .capture_action(cx.listener(|panel, _: &Paste, _, cx| {
                    if panel.paste_files(cx) {
                        cx.stop_propagation();
                    }
                }))
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded_xl()
                .border_1()
                .border_color(rgb(BORDER_ACTIVE))
                .bg(rgb(ELEVATED))
                .drag_over::<crate::native_project_sidebar_ui::SidebarPathDrag>(|style, _, _, _| {
                    style.bg(rgb(BORDER_ACTIVE))
                })
                .on_drop(cx.listener(
                    |panel,
                     drag: &crate::native_project_sidebar_ui::SidebarPathDrag,
                     window,
                     cx| {
                        panel.drop_path(drag, window, cx);
                    },
                ))
                .drag_over::<gpui::ExternalPaths>(|style, _, _, _| style.bg(rgb(BORDER_ACTIVE)))
                .on_drop(
                    cx.listener(|panel, paths: &gpui::ExternalPaths, window, cx| {
                        panel.drop_paths(paths.paths(), window, cx);
                    }),
                )
                .children(self.draft_files(local, cx))
                .child(focused)
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap_1()
                        .when(self.chat_features(), |row| {
                            row.child(
                                icon_button(
                                    "management-attach",
                                    UiIcon::Attach,
                                    chat_text(self.locale, "Attach Files"),
                                    false,
                                )
                                .on_click(cx.listener(|panel, _, _, cx| panel.choose_files(cx))),
                            )
                        })
                        .child(div().flex_1().min_w_0().child(controls))
                        .children(self.context_ring())
                        .child(self.primary_button(local, cx)),
                ),
        );
        column(content).into_any_element()
    }
}
