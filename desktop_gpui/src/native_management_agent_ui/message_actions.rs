//! What can be done with one message of a chat.
use super::*;
use alera_gpui_desktop::visual_tokens::FAINT;

impl NativeManagementPanel {
    /// Actions appear under the pointer. Their space is reserved, so nothing
    /// moves, and they stay visible on the newest answer for keyboard and touch.
    pub(super) fn message_actions(
        &self,
        key: &str,
        message: &ManagementMessage,
        always: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mine = message.kind == "You";
        let text = message.text.clone();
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
        let mut row = div().h(px(24.)).flex().gap_1();
        if !text.is_empty() {
            let copy = text.clone();
            row = row.child(button("copy", UiIcon::Copy, "Copy Message", true).on_click(
                cx.listener(move |_, _, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                }),
            ));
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
        row.when(!always, |slot| {
            slot.opacity(0.)
                .group_hover(gpui::SharedString::from(key.to_owned()), |style| {
                    style.opacity(1.)
                })
        })
    }
}
