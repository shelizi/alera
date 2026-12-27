//! The composer: one rounded box and one round button.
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
                .bottom(px(12.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .occlude()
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
                            .size(px(30.))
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
            "Queue Message ({shortcut} to interrupt and send)"
        } else {
            "Send Message"
        };
        let button = gpui_kit::component::button::Button::new(if stop {
            "management-cancel"
        } else {
            "management-send"
        })
        .tooltip(chat_template(
            self.locale,
            label,
            "shortcut",
            if cfg!(target_os = "macos") {
                "⌘ Enter"
            } else {
                "Ctrl+Enter"
            },
        ))
        .compact()
        .w(px(32.))
        .h(px(32.))
        .p_0()
        .rounded(px(16.))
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
        let permission = self.permission_card(local, cx);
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
        content = content
            .children(self.config_note())
            .children(self.pending_actions(cx));
        let tray = self.composer_tray(local, cx);
        if archived {
            let pill = div().flex().justify_end().child(self.model_pill(cx));
            return column(content.children(tray).child(pill)).into_any_element();
        }
        if let Some(permission) = permission {
            let asked = div().flex().flex_col().children(tray).child(permission);
            return column(content.child(asked)).into_any_element();
        }
        if local.chat.queue.is_full() && !local.draft_is_empty(cx) {
            content = content.child(div().text_xs().text_color(rgb(MUTED)).child(chat_text(
                self.locale,
                "The queue is full. Wait for a turn to end or delete a queued message.",
            )));
        }
        let input_id = id.to_owned();
        let focused = local.draft.clone();
        content = content.children(self.completion_list(cx));
        let shell = div()
            .on_key_down(
                cx.listener(move |panel, event: &gpui::KeyDownEvent, window, cx| {
                    let Some(local) = panel.local.get(&input_id) else {
                        return;
                    };
                    let input = local.draft.read(cx);
                    let key = &event.keystroke;
                    let held = &key.modifiers;
                    if panel.selected.as_deref() != Some(input_id.as_str())
                        || !input.focus_handle(cx).is_focused(window)
                        || input.composing()
                        || held.shift
                        || held.function
                        || (key.key != "enter" && key.key != "return")
                    {
                        return;
                    }
                    match (held.alt, held.control || held.platform) {
                        (true, false) => {
                            local.draft.clone().update(cx, |input, cx| {
                                input.insert_at_caret(|_, _| Some("\n".to_owned()), window, cx);
                            });
                        }
                        (false, true) => panel.interrupt_and_send(window, cx),
                        (false, false) => {
                            if !panel.accept_completion(None, window, cx) {
                                panel.submit_draft(window, cx);
                            }
                        }
                        _ => return,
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
                if panel.dismiss_completion(cx) || panel.escape_turn(cx) {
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
            .p(px(6.))
            .rounded(px(14.))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .bg(rgb(ELEVATED))
            .drag_over::<crate::native_project_sidebar_ui::SidebarPathDrag>(|style, _, _, _| {
                style.bg(rgb(BORDER_ACTIVE))
            })
            .on_drop(cx.listener(
                |panel, drag: &crate::native_project_sidebar_ui::SidebarPathDrag, window, cx| {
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
                    .items_center()
                    .gap_1()
                    .when(self.chat_features(), |row| {
                        row.child(
                            icon_button(
                                "management-attach",
                                UiIcon::Add,
                                chat_text(self.locale, "Attach Files"),
                                false,
                            )
                            .on_click(cx.listener(|panel, _, _, cx| panel.choose_files(cx))),
                        )
                    })
                    .children(self.mode_button(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .justify_end()
                            .child(self.model_pill(cx)),
                    )
                    .children(self.context_ring())
                    .child(self.primary_button(local, cx)),
            );
        let shell = div().flex().flex_col().children(tray).child(shell);
        column(content.child(shell)).into_any_element()
    }
}
