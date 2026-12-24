//! Management dock shell and chat layout; Host dispatch stays in the controller.

use super::{
    chat_find::{HideChatFind, NextChatMatch, PreviousChatMatch, ShowChatFind},
    *,
};

impl NativeManagementPanel {
    /// `picker` puts the session picker where the title is.
    fn chat(&self, picker: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(id) = self.selected.as_ref() else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .child(self.t(if !self.center {
                    "Create a management session to get started."
                } else if self.fresh {
                    "This chat was archived or removed, so it cannot be shown here. Archived chats are listed in Management Agent."
                } else {
                    "Loading"
                }))
                .into_any_element();
        };
        let record = self
            .view
            .get("record")
            .cloned()
            .or_else(|| {
                self.sessions
                    .iter()
                    .find(|r| r["record"]["id"].as_str() == Some(id.as_str()))
                    .map(|r| r["record"].clone())
            })
            .unwrap_or(Value::Null);
        let live = &self.view["live"];
        let phase = live["phase"].as_str().unwrap_or("loading");
        let enabled = self.fresh && !self.busy;
        let archived = record["archived"] == true;
        let title = self.display_title(&record);
        let mut header = div()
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
            );
        if phase == "failed" {
            let target = id.clone();
            header = header.child(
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
                })),
            );
        }
        header = header.child(
            icon_button(
                "management-session-options",
                UiIcon::More,
                self.t("Session options"),
                self.session_options_open,
            )
            .disabled(!enabled)
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.session_options_open = !panel.session_options_open;
                panel.quick_agent_choices = None;
                panel.config_menu = false;
                cx.notify();
            })),
        );
        let rename = record.clone();
        let pin = record.clone();
        let archive = record.clone();
        let mut toolbar = div().flex().flex_wrap().gap_1();
        if self.session_options_open {
            toolbar = toolbar
                .child(
                    localized_action(
                        self.locale,
                        "management-rename",
                        "Rename",
                        enabled && !record.is_null(),
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.session_options_open = false;
                        panel.rename = Some(rename.clone());
                        let placeholder = panel.t("Session title");
                        panel.title.update(cx, |input, cx| {
                            input.set_placeholder(placeholder, cx);
                            input.set_query(rename["title"].as_str().unwrap_or_default(), cx);
                        });
                        panel.mode = Mode::Rename;
                        cx.notify();
                    })),
                )
                .when(!self.center, |toolbar| toolbar.child(
                    localized_action(
                        self.locale,
                        "management-pin",
                        if record["pinned"] == true {
                            "Unpin"
                        } else {
                            "Pin"
                        },
                        enabled && !record.is_null(),
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.update_record(
                            pin.clone(),
                            field(&pin, "title"),
                            pin["pinned"] != true,
                            pin["archived"] == true,
                            cx,
                        )
                    })),
                )
                .child(
                    localized_action(
                        self.locale,
                        "management-archive",
                        if archived { "Restore" } else { "Archive" },
                        enabled && !phase_active(phase) && !record.is_null(),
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
                ));
            if self.view["receiptArchiveVersion"] == 1 {
                toolbar = toolbar.child(
                    localized_action(
                        self.locale,
                        "management-receipt-history",
                        "Operation history",
                        enabled,
                    )
                    .on_click(cx.listener(|panel, _, _, cx| panel.open_receipts(cx))),
                );
            }
        }
        let Some(local) = self.local.get(id) else {
            return div().child(header).child(toolbar).into_any_element();
        };
        let target = id.clone();
        let messages = gpui::list(
            local.history_list.clone(),
            cx.processor(move |panel, index: usize, _, cx| panel.history_row(&target, index, cx)),
        )
        .flex_1()
        .min_h_0()
        .w_full();
        let mut chat = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .px_2()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(header)
                    .child(toolbar),
            );
        if self.center && record["mcpEnabled"] == false {
            chat = chat.child(div().px_3().text_xs().text_color(rgb(MUTED)).child(self.t(
                "This chat was created without Alera tools. Start a new chat of this Bot to use them.",
            )));
        }
        if self.view["recoveryRequired"] == true {
            chat =
                chat.child(div().px_3().text_xs().child(
                    self.t("Original creation outcome is unknown. Create a separate session."),
                ));
        }
        if record["nativeSessionId"].is_string()
            && !phase_active(phase)
            && !archived
            && self.view["canResume"] == false
        {
            chat = chat.child(
                div()
                    .px_3()
                    .text_xs()
                    .child(self.t("Adapter cannot resume the original conversation.")),
            );
        }
        if !phase_active(phase)
            && live["shutdownOutcome"].is_string()
            && live["shutdownOutcome"] != "graceful"
        {
            chat = chat.child(div().px_3().text_xs().child(self.tf(
                "Adapter exit was not confirmed graceful: {outcome}. Native history may be incomplete; Your next message uses the original session only.",
                &[("outcome", &self.t(adapter_exit_label(&live["shutdownOutcome"])))]
            )));
        }
        if phase == "failed"
            && record["nativeSessionId"].is_string()
            && self.view["canResume"] == true
        {
            chat = chat.child(div().px_3().text_xs().child(self.t(
                if live["failureStage"] == "sessionLoad" {
                    "Original session could not be loaded. Saved history is retained; Try Again retries only that conversation."
                } else {
                    "The original session is retained. Try Again retries only that conversation."
                }
            )));
        }
        if let Some(error) = live["error"].as_str() {
            chat = chat.child(div().px_3().text_xs().child(error.to_owned()));
        }
        if live["historyError"] == true {
            let target = id.clone();
            chat = chat.child(
                localized_action(
                    self.locale,
                    "management-flush",
                    "Unsaved history - retry save",
                    enabled && !phase_active(phase),
                )
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.request(
                        "flushHistory",
                        json!({"managementSessionId":target}),
                        |_, _, _| {},
                        cx,
                    )
                })),
            );
        }
        chat.children(self.find_bar(cx)).child(
            div()
                .id("management-transcript")
                // Clicking the transcript lets Find open from the keyboard.
                .track_focus(&self.chat_focus)
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(messages)
                .children(self.message_rail(id, cx))
                .children(self.jump_button(id, cx)),
        )
        .child(self.composer(id, archived, cx))
        .children(self.edit_question(cx))
        .into_any_element()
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
}
impl Render for NativeManagementPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().hidden().into_any_element();
        }
        let viewport = window.viewport_size();
        let w = (if self.expanded { 900.0_f32 } else { 400.0 })
            .min((f32::from(viewport.width) - 16.).max(1.));
        let h = (if self.expanded { 760.0_f32 } else { 520.0 })
            .min((f32::from(viewport.height) - STATUS_BAR_HEIGHT - 20.).max(1.));
        let bots_mode = self.mode == Mode::Bots;
        let mut panel = div()
            .id("native-management-panel")
            .key_context("AleraManagementAgent")
            .on_action(cx.listener(|panel, _: &ShowChatFind, window, cx| {
                panel.show_find(window, cx)
            }))
            .on_action(cx.listener(|panel, _: &NextChatMatch, _, cx| panel.step_find(true, cx)))
            .on_action(cx.listener(|panel, _: &PreviousChatMatch, _, cx| {
                panel.step_find(false, cx)
            }))
            .on_action(cx.listener(|panel, _: &HideChatFind, _, cx| panel.hide_find(cx)))
            .map(|panel| {
                if self.center {
                    return panel.size_full();
                }
                panel
                    .absolute()
                    .right(px(8.))
                    .bottom(px(STATUS_BAR_HEIGHT + 8.))
                    .w(px(w))
                    .h(px(h))
                    .border_1()
                    .border_color(rgb(BORDER_ACTIVE))
                    .rounded_md()
            })
            .bg(rgb(PANEL))
            .overflow_hidden()
            .flex()
            .flex_col()
            .text_sm()
            .text_color(rgb(TEXT))
            .when(!self.center, |panel| panel.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .p_2()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(if bots_mode { bot_text(self.locale, "Bots") } else { self.t("Management Agent") }),
                    )
                    .when(self.bots.bridge.is_some(), |header| header.child(
                        native_components::compact_action(
                            "management-bots-mode",
                            bot_text(self.locale, if bots_mode { "Sessions" } else { "Bots" }),
                            !self.busy && self.pending_send.is_none(),
                        ).on_click(cx.listener(|panel, _, _, cx| {
                            if panel.mode == Mode::Bots { panel.leave_bots_mode(cx); }
                            else { panel.enter_bots_mode(cx); }
                        }))
                    ))
                    .when(!bots_mode, |header| header.child(
                        icon_button(
                            "management-refresh",
                            UiIcon::Refresh,
                            self.t("Refresh"),
                            false,
                        )
                        .disabled(self.busy)
                        .on_click(cx.listener(|panel, _, _, cx| {
                            panel.list_due = true;
                            panel.history_due = true;
                            panel.last_sync_failure = None;
                            panel.refresh(cx);
                        })),
                    ))
                    .when(!bots_mode, |header| header.child(
                        icon_button(
                            "management-new",
                            UiIcon::Add,
                            self.t("New session (default Agent)"),
                            false,
                        )
                        .disabled(self.busy)
                        .on_click(cx.listener(|panel, _, _, cx| panel.create_quick(cx))),
                    ))
                    .when(!bots_mode, |header| header.child(
                        icon_button(
                            "management-settings",
                            UiIcon::Settings,
                            self.t("Settings"),
                            self.mode == Mode::Settings,
                        )
                        .disabled(self.busy)
                        .on_click(
                            cx.listener(|panel, _, _, cx| panel.open_form(Mode::Settings, cx)),
                        ),
                    ))
                    .child(
                        icon_button(
                            "management-expand",
                            if self.expanded {
                                UiIcon::PanelRight
                            } else {
                                UiIcon::Maximize
                            },
                            self.t(if self.expanded {
                                "Compact panel"
                            } else {
                                "Expand panel"
                            }),
                            self.expanded,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| {
                            panel.expanded = !panel.expanded;
                            cx.notify();
                        })),
                    )
                    .child(
                        icon_button("management-close", UiIcon::Close, self.t("Close"), false)
                            .on_click(cx.listener(|panel, _, _, cx| panel.toggle(cx))),
                    ),
            ));
        if bots_mode {
            return panel.child(self.render_bots_mode(w >= 680.0, cx)).into_any_element();
        }
        // A chat shows its own progress; a line that comes and goes would move it.
        if self.busy && self.mode != Mode::Chat {
            panel = panel.child(
                div()
                    .text_xs()
                    .px_2()
                    .child(self.t("Request in progress...")),
            );
        }
        if let Some(warning) = self.sync_warning {
            panel = panel.child(div().text_xs().px_2().child(self.t(warning)));
        }
        if let Some(error) = &self.error {
            panel = panel.child(
                div()
                    .text_xs()
                    .px_2()
                    .text_color(rgb(0xe38383))
                    .child(chat_text(self.locale, error)),
            );
        }
        if self.mode == Mode::Receipts {
            return panel
                .child(
                    localized_action(
                        self.locale,
                        "management-receipt-back",
                        "Back to conversation",
                        true,
                    )
                    .on_click(cx.listener(|p, _, _, cx| {
                        p.mode = Mode::Chat;
                        p.receipt_page = Value::Null;
                        p.receipt_back.clear();
                        cx.notify();
                    })),
                )
                .child(self.receipt_archive(cx))
                .into_any_element();
        }
        if matches!(self.mode, Mode::Create | Mode::Rename | Mode::Settings) {
            return panel
                .child(
                    localized_action(
                        self.locale,
                        "management-form-back",
                        "Back to conversation",
                        true,
                    )
                    .on_click(cx.listener(|panel, _, _, cx| {
                        panel.mode = Mode::Chat;
                        cx.notify();
                    })),
                )
                .child(self.form(cx))
                .into_any_element();
        }
        if self.mode == Mode::Chat || self.expanded && w >= 680. {
            if let Some(target) = self.focus_new_draft.take() {
                let owner = cx.entity().downgrade();
                window.defer(cx, move |window, cx| {
                    if let Some(panel) = owner.upgrade() {
                        panel.update(cx, |panel, cx| {
                            if panel.open
                                && panel.mode == Mode::Chat
                                && panel.selected.as_deref() == Some(target.as_str())
                            {
                                if let Some(local) = panel.local.get(&target) {
                                    window.focus(&local.draft.read(cx).focus_handle(cx), cx);
                                }
                            }
                        });
                    }
                });
            }
            if let Some(local) = self.selected.as_ref().and_then(|id| self.local.get(id)) {
                let provider = field(&self.view["record"], "provider");
                if !provider.is_empty() {
                    let hint = chat_template(
                        self.locale,
                        "Message {agent}…",
                        "agent",
                        provider_label(&provider),
                    );
                    local
                        .draft
                        .update(cx, |input, cx| input.set_placeholder(hint, cx));
                }
            }
            self.prepare_find(cx);
            self.sync_history_rows();
            self.reveal_find();
            if self.follow {
                self.follow = false;
                if let Some(local) = self.selected.as_deref().and_then(|id| self.local.get(id)) {
                    local.history_list.set_follow_mode(gpui::FollowMode::Tail);
                }
            }
        }
        if self.expanded && w >= 680. {
            panel = panel.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .w(px(225.))
                            .min_h_0()
                            .flex_shrink_0()
                            .border_r_1()
                            .border_color(rgb(BORDER))
                            .flex()
                            .flex_col()
                            .child(self.session_list(cx)),
                    )
                    .child(self.chat(false, cx)),
            );
        } else {
            let sessions = self.mode == Mode::Sessions;
            if !self.center && (sessions || self.selected.is_none()) {
                let label = self.t(if sessions {
                    "Back to conversation"
                } else {
                    "Choose session"
                });
                panel = panel.child(action("management-picker", label, true).on_click(
                    cx.listener(|panel, _, _, cx| {
                        panel.mode = if panel.mode == Mode::Sessions {
                            Mode::Chat
                        } else {
                            Mode::Sessions
                        };
                        cx.notify();
                    }),
                ));
            }
            panel = panel.child(if sessions {
                self.session_list(cx)
            } else {
                self.chat(!self.center, cx)
            });
        }
        panel.into_any_element()
    }
}
