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

#[derive(Clone, Copy)]
enum SessionOption {
    New,
    Rename,
    Pin,
    Archive,
    Find,
    Receipts,
    ShowArchived,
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

    pub(super) fn new_session_button(
        &self,
        cx: &mut Context<Self>,
    ) -> gpui_kit::component::button::Button {
        icon_button(
            "management-new",
            UiIcon::Add,
            self.t("New session (default Agent)"),
            false,
        )
        .disabled(self.busy)
        .on_click(cx.listener(|panel, _, _, cx| panel.create_quick(cx)))
    }

    /// The same choices in the same order as in the Classic app.
    pub(super) fn session_menu(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let record = match &self.selected {
            Some(selected) if !self.in_room() => self.chat_record(selected),
            _ => Value::Null,
        };
        let known = self.fresh && !record.is_null();
        let stopped = !phase_active(self.phase());
        let archives = self.view["receiptArchiveVersion"] == 1;
        let (listed, all) = (!self.center, self.include_archived);
        let (locale, owner) = (self.locale, cx.entity().downgrade());
        icon_button(id, UiIcon::More, self.t("Session options"), false)
            .disabled(self.busy)
            .dropdown_menu(move |mut menu, _, _| {
                let item = |label: &str, run: SessionOption| {
                    let (owner, record) = (owner.clone(), record.clone());
                    PopupMenuItem::new(management_tr(locale, label)).on_click(
                        move |_, window, cx| {
                            let _ = owner.update(cx, |panel, cx| {
                                panel.run_session_option(run, &record, window, cx)
                            });
                        },
                    )
                };
                if listed {
                    menu = menu.item(item("New session with options", SessionOption::New));
                }
                if known {
                    menu = menu.item(item("Rename", SessionOption::Rename));
                }
                if known && listed {
                    let pin = if record["pinned"] == true {
                        "Unpin"
                    } else {
                        "Pin"
                    };
                    let archive = if record["archived"] == true {
                        "Restore archived session"
                    } else {
                        "Archive"
                    };
                    menu = menu
                        .item(item(pin, SessionOption::Pin))
                        .item(item(archive, SessionOption::Archive).disabled(!stopped));
                }
                if known && archives {
                    menu = menu
                        .item(item("Find in Chat", SessionOption::Find))
                        .item(item("Operation history", SessionOption::Receipts));
                }
                if listed {
                    menu =
                        menu.item(item("Show archived", SessionOption::ShowArchived).checked(all));
                }
                menu
            })
            .into_any_element()
    }

    fn run_session_option(
        &mut self,
        option: SessionOption,
        record: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        // The menu may have stayed open while another chat was chosen.
        let current = self.selected.as_deref() == record["id"].as_str();
        let (pinned, archived) = (record["pinned"] == true, record["archived"] == true);
        match option {
            SessionOption::New => self.open_form(Mode::Create, cx),
            SessionOption::ShowArchived => {
                self.include_archived = !self.include_archived;
                self.list_due = true;
                self.epoch = self.epoch.wrapping_add(1);
                self.refresh(cx);
            }
            _ if !current || !self.fresh => return,
            SessionOption::Rename => {
                self.rename = Some(record.clone());
                let placeholder = self.t("Session title");
                self.title.update(cx, |input, cx| {
                    input.set_placeholder(placeholder, cx);
                    input.set_query(record["title"].as_str().unwrap_or_default(), cx);
                });
                self.mode = Mode::Rename;
            }
            SessionOption::Pin => self.update_record(
                record.clone(),
                field(record, "title"),
                !pinned,
                archived,
                cx,
            ),
            SessionOption::Archive => self.update_record(
                record.clone(),
                field(record, "title"),
                pinned,
                !archived,
                cx,
            ),
            SessionOption::Find => self.show_find(window, cx),
            SessionOption::Receipts => self.open_receipts(cx),
        }
        cx.notify();
    }

    /// The line above a conversation that has no list beside it. It leads to
    /// the list, and from the list `back` to the conversation.
    pub(super) fn dock_selector(
        &self,
        title: String,
        back: bool,
        status: Option<gpui::AnyElement>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (kind, title) = if back {
            (UiIcon::ChevronLeft, self.t("Back to conversation"))
        } else {
            (UiIcon::History, title)
        };
        let room = self.in_room();
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .px_1()
            .min_h(px(32.))
            .child(
                div()
                    .id("management-picker")
                    .flex_1()
                    .min_w_0()
                    .h(px(28.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(ELEVATED)))
                    .child(icon(kind, 16., MUTED).flex_shrink_0())
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(title),
                    )
                    .on_click(cx.listener(|panel, _, _, cx| {
                        panel.mode = if panel.mode == Mode::Sessions {
                            Mode::Chat
                        } else {
                            Mode::Sessions
                        };
                        cx.notify();
                    })),
            )
            .children(status)
            .children(room.then(|| self.room_as_page(cx)).flatten())
            .child(self.new_session_button(cx))
            .when(!room, |row| {
                row.child(self.session_menu("management-session-options", cx))
            })
    }

    /// `picker` leads to the session list, which is not beside the chat then.
    pub(super) fn dock_header(
        &self,
        id: &str,
        record: &Value,
        picker: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let title = self.display_title(record);
        // A request of our own is not a lost connection.
        let phase = self.t(if self.fresh || self.busy {
            phase_label(self.phase())
        } else {
            "Reconnecting"
        });
        let status = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .px_1()
            .child(div().text_xs().text_color(rgb(MUTED)).child(phase))
            .children(self.try_again(id, cx));
        if picker {
            return self.dock_selector(title, false, Some(status.into_any_element()), cx);
        }
        div()
            .px_3()
            .min_h(px(32.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(title),
            )
            .child(status)
    }

    /// Floats over the transcript of a Bot page, whose tab already names it.
    pub(super) fn page_header(&self, id: &str, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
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
        parts.push(
            div()
                .absolute()
                .top_2()
                .right_2()
                .child(self.session_menu("management-session-options", cx))
                .into_any_element(),
        );
        parts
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
