//! What can be done with one message of a chat.
use super::*;
use alera_gpui_desktop::visual_tokens::FAINT;

impl NativeManagementPanel {
    /// Actions appear under the pointer. Their space is reserved, so nothing
    /// moves, and they stay visible on the newest answer for keyboard and touch.
    /// `answer` is the list row of an answer.
    pub(super) fn message_actions(
        &self,
        key: &str,
        message: &ManagementMessage,
        answer: Option<usize>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mine = message.kind == "You";
        let always = answer.is_some_and(|index| {
            let rows = self.selected_chat().map(|chat| chat.rows.as_slice());
            let newest = rows.and_then(|rows| rows.iter().rposition(|row| row.ends_answer));
            newest.map(|at| at + 1) == Some(index) && !self.turn_live()
        });
        let copied = self.copied.as_deref() == Some(message.key.as_str());
        let text = alera_core::chat_card::words(&message.text).into_owned();
        let button = |name: &str, kind, label: &str, enabled: bool| {
            let label = chat_text(
                self.locale,
                if enabled {
                    label
                } else {
                    "Available when the Agent is done"
                },
            );
            gpui_kit::component::button::Button::new(gpui::SharedString::from(format!(
                "{key}-{name}"
            )))
            .tooltip(label)
            .ghost()
            .compact()
            .w(px(24.))
            .h(px(24.))
            .p_0()
            .child(icon(kind, 13., if enabled { MUTED } else { FAINT }))
        };
        let mut row = div().h(px(24.)).mt_1().flex().gap_1();
        if !text.is_empty() {
            let copy = text.clone();
            let target = message.key.clone();
            let kind = if copied { UiIcon::Check } else { UiIcon::Copy };
            row = row.child(
                button("copy", kind, "Copy Message", true).on_click(cx.listener(
                    move |panel, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                        panel.show_copied(target.clone(), cx);
                    },
                )),
            );
        }
        if !mine && self.view["record"]["archived"] != true {
            row = row.child(
                button("quote", UiIcon::Quote, "Quote", true)
                    .on_click(cx.listener(move |panel, _, _, cx| panel.quote(&text, cx))),
            );
        }
        if let Some(enabled) = self.branching().filter(|_| message.place().is_some()) {
            if mine {
                let target = message.key.clone();
                row = row.child(
                    button("edit", UiIcon::Edit, "Edit Message", enabled).on_click(cx.listener(
                        move |panel, _, _, cx| {
                            if panel.branching() == Some(true) {
                                panel.confirm_edit = Some(target.clone());
                                cx.notify();
                            }
                        },
                    )),
                );
            }
            let target = message.key.clone();
            let label = if mine { "Fork From Here" } else { "Fork Chat" };
            row = row.child(
                button("fork", UiIcon::Fork, label, enabled).on_click(cx.listener(
                    move |panel, _, _, cx| {
                        if panel.branching() == Some(true) {
                            panel.fork(&target, cx);
                        }
                    },
                )),
            );
        }
        if let Some(index) = answer {
            row = row.child(
                button("top", UiIcon::ScrollTop, "Scroll to Top of Message", true).on_click(
                    cx.listener(move |panel, _, _, cx| {
                        panel.follow = false;
                        let id = panel.selected.clone();
                        if let Some(local) = id.and_then(|id| panel.local.get(&id)) {
                            local.history_list.pause_following_tail();
                            local.history_list.scroll_to(gpui::ListOffset {
                                item_ix: index,
                                offset_in_item: px(0.),
                            });
                        }
                        cx.notify();
                    }),
                ),
            );
        }
        row.when(!always, |slot| {
            slot.opacity(0.)
                .group_hover(gpui::SharedString::from(key.to_owned()), |style| {
                    style.opacity(1.)
                })
        })
    }
    fn show_copied(&mut self, key: String, cx: &mut Context<Self>) {
        self.copied = Some(key.clone());
        cx.notify();
        cx.spawn(async move |owner, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = owner.update(cx, |panel, cx| {
                if panel.copied.as_ref() == Some(&key) {
                    panel.copied = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
