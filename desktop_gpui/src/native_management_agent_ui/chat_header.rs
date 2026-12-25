//! What names a chat: the header of the dock, the floating name of a Bot page,
//! and the welcome of an empty chat.
use super::{bots::bot_avatar, *};

/// What a page knows about the Bot it belongs to.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct PageBot {
    pub name: String,
    pub avatar: Option<String>,
    pub purpose: String,
    /// Whether the page shows its main chat.
    pub home: bool,
}

fn first_paragraph(text: &str) -> &str {
    let text = text.trim();
    let end = text.find("\n\n").or_else(|| text.find("\r\n\r\n"));
    text[..end.unwrap_or(text.len())].trim_end()
}

impl NativeManagementPanel {
    pub(super) fn chat_record(&self, id: &str) -> Value {
        self.view
            .get("record")
            .cloned()
            .or_else(|| {
                self.sessions
                    .iter()
                    .find(|row| row["record"]["id"].as_str() == Some(id))
                    .map(|row| row["record"].clone())
            })
            .unwrap_or(Value::Null)
    }

    fn try_again(&self, id: &str, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if self.phase() != "failed" {
            return None;
        }
        let target = id.to_owned();
        Some(
            localized_action(
                self.locale,
                "management-try-again",
                "Try Again",
                self.can_start(),
            )
            .on_click(cx.listener(move |panel, _, _, cx| {
                if panel.selected.as_deref() == Some(target.as_str()) && panel.can_start() {
                    panel.request(
                        "startSession",
                        json!({"managementSessionId":target}),
                        |_, _, _| {},
                        cx,
                    );
                }
            }))
            .into_any_element(),
        )
    }

    fn options_button(&self, cx: &mut Context<Self>) -> gpui_kit::component::button::Button {
        icon_button(
            "management-session-options",
            UiIcon::More,
            self.t("Session options"),
            self.session_options_open,
        )
        .disabled(!self.fresh || self.busy)
        .on_click(cx.listener(|panel, _, _, cx| {
            panel.session_options_open = !panel.session_options_open;
            panel.quick_agent_choices = None;
            panel.config_menu = None;
            cx.notify();
        }))
    }

    /// `picker` puts the session picker where the title is.
    pub(super) fn dock_header(
        &self,
        id: &str,
        record: &Value,
        picker: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let title = self.display_title(record);
        let phase = self.phase();
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .min_h(px(30.))
            .child(if picker {
                self.session_picker(title, cx)
            } else {
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title)
                    .into_any_element()
            })
            .child(
                div()
                    .flex_1()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    // A request of our own is not a lost connection.
                    .child(self.t(if self.fresh || self.busy {
                        phase_label(phase)
                    } else {
                        "Reconnecting"
                    })),
            )
            .children(self.try_again(id, cx))
            .child(self.options_button(cx));
        div()
            .px_2()
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(header)
            .children(self.chat_options(record, cx))
    }

    /// Floats over the transcript of a Bot page, whose tab already names it.
    pub(super) fn page_header(
        &self,
        id: &str,
        record: &Value,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let note = if self.phase() == "failed" {
            Some("Failed")
        } else if !self.fresh && !self.busy && self.last_sync_failure.is_some() {
            Some("Reconnecting")
        } else {
            None
        };
        let bot = self.page_bot.as_ref().filter(|bot| bot.home);
        let mut parts = Vec::new();
        if bot.is_some() || note.is_some() {
            let pill = div()
                .h(px(32.))
                .max_w(px(420.))
                .px_3()
                .flex()
                .items_center()
                .gap_2()
                .rounded_full()
                .border_1()
                .border_color(rgb(BORDER_ACTIVE))
                .bg(rgb(ELEVATED))
                .shadow_md()
                .text_xs()
                .children(bot.map(|bot| bot_avatar(bot.avatar.as_deref(), 18.)))
                .children(bot.map(|bot| {
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(bot.name.clone())
                }))
                .children(note.map(|note| {
                    div()
                        .flex_shrink_0()
                        .text_color(rgb(MUTED))
                        .child(self.t(note))
                }))
                .children(self.try_again(id, cx));
            parts.push(
                div()
                    .absolute()
                    .top_2()
                    .left(px(48.))
                    .right(px(48.))
                    .flex()
                    .justify_center()
                    .child(pill)
                    .into_any_element(),
            );
        }
        let menu = self.chat_options(record, cx);
        parts.push(
            div()
                .absolute()
                .top_2()
                .right_2()
                .flex()
                .flex_col()
                .items_end()
                .gap_1()
                .child(self.options_button(cx))
                .children(menu.map(|menu| {
                    menu.occlude()
                        .p_1()
                        .rounded_md()
                        .border_1()
                        .border_color(rgb(BORDER_ACTIVE))
                        .bg(rgb(ELEVATED))
                        .shadow_md()
                }))
                .into_any_element(),
        );
        parts
    }

    fn chat_options(&self, record: &Value, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !self.session_options_open {
            return None;
        }
        let enabled = self.fresh && !self.busy;
        let known = enabled && !record.is_null();
        let (rename, pin, archive) = (record.clone(), record.clone(), record.clone());
        let option = |id: &'static str, label: &str, enabled: bool| {
            localized_action(self.locale, id, label.to_owned(), enabled)
        };
        let mut options = div().flex().flex_wrap().gap_1().child(
            option("management-rename", "Rename", known).on_click(cx.listener(
                move |panel, _, _, cx| {
                    panel.session_options_open = false;
                    panel.rename = Some(rename.clone());
                    let placeholder = panel.t("Session title");
                    panel.title.update(cx, |input, cx| {
                        input.set_placeholder(placeholder, cx);
                        input.set_query(rename["title"].as_str().unwrap_or_default(), cx);
                    });
                    panel.mode = Mode::Rename;
                    cx.notify();
                },
            )),
        );
        if !self.center {
            let pin_label = if record["pinned"] == true {
                "Unpin"
            } else {
                "Pin"
            };
            let archive_label = if record["archived"] == true {
                "Restore"
            } else {
                "Archive"
            };
            options = options
                .child(
                    option("management-pin", pin_label, known).on_click(cx.listener(
                        move |panel, _, _, cx| {
                            panel.update_record(
                                pin.clone(),
                                field(&pin, "title"),
                                pin["pinned"] != true,
                                pin["archived"] == true,
                                cx,
                            )
                        },
                    )),
                )
                .child(
                    option(
                        "management-archive",
                        archive_label,
                        known && !phase_active(self.phase()),
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.update_record(
                            archive.clone(),
                            field(&archive, "title"),
                            archive["pinned"] == true,
                            archive["archived"] != true,
                            cx,
                        )
                    })),
                );
        }
        if self.view["receiptArchiveVersion"] == 1 {
            options = options.child(
                option("management-receipt-history", "Operation history", enabled)
                    .on_click(cx.listener(|panel, _, _, cx| panel.open_receipts(cx))),
            );
        }
        Some(options)
    }

    fn session_picker(&self, title: String, cx: &mut Context<Self>) -> gpui::AnyElement {
        div()
            .id("management-picker")
            .min_w_0()
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(div().min_w_0().truncate().child(title))
            .child(icon(UiIcon::ChevronDown, 14., MUTED).flex_shrink_0())
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.mode = Mode::Sessions;
                cx.notify();
            }))
            .into_any_element()
    }

    /// Only once it is certain that nothing was said yet.
    pub(super) fn empty_chat(&self, id: &str, record: &Value) -> Option<gpui::Div> {
        let loaded = !self.history_due || self.caches.get(id).is_some();
        let nothing = |rows: &Value| rows.as_array().is_none_or(Vec::is_empty);
        let quiet = self.messages.is_empty()
            && self
                .selected_chat()
                .is_some_and(|chat| chat.outgoing.is_none())
            && self
                .caches
                .get(id)
                .is_none_or(|cache| !cache.has_older && !cache.gap && !cache.pruned)
            && nothing(&self.view["live"]["actions"])
            && nothing(&self.view["recentActionReceipts"])
            && self.activity().is_none();
        if !loaded || !quiet || record.is_null() {
            return None;
        }
        let bot = if self.center {
            self.page_bot.clone()
        } else {
            self.page_bot_of(id)
        };
        let (name, subtitle) = match &bot {
            Some(bot) if !bot.purpose.trim().is_empty() => {
                (bot.name.clone(), first_paragraph(&bot.purpose).to_owned())
            }
            None if !self.center => (
                self.t("Management Agent"),
                chat_text(
                    self.locale,
                    "Ask about projects, Agents, settings, or opening a Terminal.",
                ),
            ),
            _ => {
                let name = bot
                    .as_ref()
                    .map_or_else(|| self.display_title(record), |bot| bot.name.clone());
                let subtitle = chat_template(
                    self.locale,
                    "Ask {name} anything. It remembers what matters across chats.",
                    "name",
                    &name,
                );
                (name, subtitle)
            }
        };
        let avatar = bot.as_ref().and_then(|bot| bot.avatar.as_deref());
        Some(
            div()
                .absolute()
                .inset_0()
                .px_4()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(bot_avatar(avatar, 56.))
                .child(
                    div()
                        .text_size(px(transcript_view::TEXT_SIZE))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(chat_template(
                            self.locale,
                            "Start a chat with {name}",
                            "name",
                            &name,
                        )),
                )
                .child(
                    div()
                        .max_w(px(384.))
                        .text_xs()
                        .text_center()
                        .text_color(rgb(MUTED))
                        .child(subtitle),
                ),
        )
    }
}

#[cfg(test)]
#[test]
fn management_bot_chat_welcome_uses_the_first_paragraph() {
    assert_eq!(first_paragraph(" One\ntwo\n\nThree"), "One\ntwo");
    assert_eq!(first_paragraph("一\r\n\r\n二"), "一");
    assert_eq!(first_paragraph("  "), "");
}
