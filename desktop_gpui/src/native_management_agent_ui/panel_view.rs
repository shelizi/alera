//! Management dock shell and chat layout; Host dispatch stays in the controller.

use super::{
    chat_find::{HideChatFind, NextChatMatch, PreviousChatMatch, ShowChatFind, ShowRoomSearch},
    *,
};
use gpui_kit::base::Scrollbar;

impl NativeManagementPanel {
    /// `picker` puts the session picker where the title is.
    fn chat(&self, picker: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(id) = self.selected.as_ref() else {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .gap_2()
                .items_center()
                .justify_center()
                .p_4()
                .text_center()
                .child(self.t(if !self.center && !self.fresh && self.sessions.is_empty() {
                    "Loading management sessions…"
                } else if !self.center {
                    "Create a management session to get started."
                } else if self.fresh {
                    "This chat was archived or removed, so it cannot be shown here. Archived chats are listed in Management Agent."
                } else {
                    "Loading"
                }))
                .children((!self.center).then(|| {
                    localized_action(self.locale, "management-first", "New session", !self.busy)
                        .on_click(cx.listener(|panel, _, _, cx| panel.create_quick(cx)))
                }))
                .into_any_element();
        };
        let record = self.chat_record(id);
        let live = &self.view["live"];
        let phase = self.phase();
        let enabled = self.fresh && !self.busy;
        let archived = record["archived"] == true;
        let Some(local) = self.local.get(id) else {
            return div().into_any_element();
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
            .when(!self.center, |chat| {
                chat.child(self.dock_header(id, &record, picker, cx))
            });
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
        let mut lines =
            self.native_problem_lines(&field(&record, "provider"), &live["nativeProblem"]);
        if !lines.is_empty() && live["connection"] == "acp" {
            lines.insert(
                0,
                self.t("This chat uses the ACP adapter, which may offer fewer models and options.")
                    .into(),
            );
            lines.push(
                self.t(
                    "This chat keeps its adapter. A new chat connects directly once this is fixed.",
                )
                .into(),
            );
        }
        if !lines.is_empty() {
            for line in lines {
                chat = chat.child(div().px_3().text_xs().child(line));
            }
        } else if let Some(error) = live["error"].as_str() {
            chat = chat.child(div().px_3().text_xs().child(self.t(error)));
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
        chat.children(self.find_bar(cx))
            .child(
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
                    .on_scroll_wheel(cx.listener(|panel, _, _, cx| {
                        panel
                            .motion
                            .chat_stamp
                            .update(cx, |stamp, cx| stamp.wake(cx));
                    }))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(Scrollbar::vertical(&local.history_list)),
                    )
                    .children(self.empty_chat(id, &record))
                    .children(self.message_rail(id, cx))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(self.motion.chat_stamp.clone()),
                    )
                    .children(self.jump_button(id, cx))
                    .when(self.center, |transcript| {
                        transcript.children(self.page_header(id, cx))
                    }),
            )
            .child(self.composer(id, archived, cx))
            .children(self.edit_question(cx))
            .into_any_element()
    }
}
impl Render for NativeManagementPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().hidden().into_any_element();
        }
        self.show_peer_question(window, cx);
        self.watch_room();
        self.watch_chat(cx);
        self.find_room_place(cx);
        self.keep_external_counting(cx);
        if self.rooms.reader.tend(&self.rooms.rows) {
            window.request_animation_frame();
        }
        let viewport = window.viewport_size();
        let w = if self.floating {
            f32::from(viewport.width)
        } else {
            (if self.expanded { 900.0_f32 } else { 400.0 })
                .min((f32::from(viewport.width) - 16.).max(1.))
        };
        let h = (if self.expanded { 760.0_f32 } else { 520.0 })
            .min((f32::from(viewport.height) - STATUS_BAR_HEIGHT - 20.).max(1.));
        let page = self.center || self.hub || self.floating;
        self.half_height = if page {
            viewport.height * 0.4
        } else {
            px(h * 0.5)
        };
        let bots_mode = self.mode == Mode::Bots;
        let mut panel = div()
            .id("native-management-panel")
            .key_context("AleraManagementAgent")
            .on_action(
                cx.listener(|panel, _: &ShowChatFind, window, cx| panel.show_find(window, cx)),
            )
            .on_action(cx.listener(|panel, _: &ShowRoomSearch, window, cx| {
                panel.open_room_search(window, cx)
            }))
            .on_action(cx.listener(|panel, _: &NextChatMatch, _, cx| panel.step_find(true, cx)))
            .on_action(
                cx.listener(|panel, _: &PreviousChatMatch, _, cx| panel.step_find(false, cx)),
            )
            .on_action(
                cx.listener(|panel, _: &HideChatFind, window, cx| panel.hide_find(window, cx)),
            )
            .map(|panel| {
                if page {
                    return panel.size_full();
                }
                panel
                    // Files and Terminals lie behind it.
                    .occlude()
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
            .when(!self.center, |panel| {
                panel.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .pl(px(10.))
                        .pr(px(2.))
                        .pt_1()
                        .border_b_1()
                        .border_color(rgb(BORDER))
                        .child(icon(UiIcon::Bot, 18., TEXT).flex_shrink_0())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .max_w_full()
                                        .truncate()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .child(if bots_mode {
                                            bot_text(self.locale, "Bots")
                                        } else {
                                            self.t("Management Agent")
                                        }),
                                )
                                .children(self.open_place_label()),
                        )
                        // Bots have their own list, opened from the sidebar.
                        .when(bots_mode, |header| {
                            header.child(
                                native_components::compact_action(
                                    "management-bots-mode",
                                    bot_text(self.locale, "Sessions"),
                                    !self.busy && self.pending_send.is_none(),
                                )
                                .on_click(cx.listener(|panel, _, _, cx| panel.leave_bots_mode(cx))),
                            )
                        })
                        .when(!bots_mode, |header| {
                            header.child(
                                icon_button(
                                    "management-refresh",
                                    UiIcon::Refresh,
                                    self.t("Refresh"),
                                    false,
                                )
                                .disabled(self.busy)
                                .on_click(cx.listener(
                                    |panel, _, _, cx| {
                                        panel.list_due = true;
                                        panel.history_due = true;
                                        panel.last_sync_failure = None;
                                        panel.refresh(cx);
                                    },
                                )),
                            )
                        })
                        .when(!bots_mode, |header| {
                            header.child(
                                icon_button(
                                    "management-settings",
                                    UiIcon::Settings,
                                    self.t("Settings"),
                                    self.mode == Mode::Settings,
                                )
                                .disabled(self.busy)
                                .on_click(cx.listener(
                                    |panel, _, _, cx| panel.open_form(Mode::Settings, cx),
                                )),
                            )
                        })
                        .children(self.floating_buttons(cx))
                        .when(!self.hub, |header| {
                            header
                                .when(!self.floating, |header| {
                                    header.child(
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
                                        .on_click(
                                            cx.listener(|panel, _, _, cx| {
                                                panel.expanded = !panel.expanded;
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                })
                                .child(
                                    icon_button(
                                        "management-close",
                                        UiIcon::Close,
                                        self.t("Collapse"),
                                        false,
                                    )
                                    .on_click(cx.listener(|panel, _, _, cx| panel.toggle(cx))),
                                )
                        }),
                )
            });
        if bots_mode {
            return panel
                .child(self.render_bots_mode(w >= 680.0, cx))
                .into_any_element();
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
        self.focus_room(window, cx);
        // A window of its own is as wide as the user wants.
        self.wide = w >= 680.;
        let roomy = self.spreads();
        if self.mode == Mode::Chat || roomy {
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
                                    local.draft.clone().update(cx, |input, cx| {
                                        input.focus_native_form(window, cx);
                                    });
                                }
                            }
                        });
                    }
                });
            }
            if let Some(local) = self.selected.as_ref().and_then(|id| self.local.get(id)) {
                let idle = if self.phase() == "cancelling" {
                    "Queue a message to run after the stop"
                } else if self.center {
                    "Ask anything, @ or /"
                } else {
                    "Ask anything, @ to mention files, / for commands"
                };
                let hint = self.chat_suggestion(cx);
                let hint = hint.unwrap_or_else(|| chat_text(self.locale, idle));
                local
                    .draft
                    .update(cx, |input, cx| input.set_placeholder(hint, cx));
            }
            self.prepare_find(cx);
            self.sync_history_rows();
            self.reveal_find();
            self.reveal_wanted_edit();
            if self.follow {
                self.follow = false;
                if let Some(local) = self.selected.as_deref().and_then(|id| self.local.get(id)) {
                    local.chat.seen.reader.follow(&local.history_list);
                    window.request_animation_frame();
                }
            }
            if self.tend_chat() {
                window.request_animation_frame();
            }
        }
        // Beside a page there are the project list and more.
        let wide = if self.hub {
            f32::from(viewport.width) >= 1000.
        } else {
            roomy
        };
        if wide {
            panel = panel.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .w(px(222.))
                            .min_h_0()
                            .flex_shrink_0()
                            .border_r_1()
                            .border_color(rgb(BORDER))
                            .flex()
                            .flex_col()
                            .child(self.session_list(true, cx)),
                    )
                    .child(if let Some((_, page)) = &self.beside {
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(page.clone())
                            .into_any_element()
                    } else if self.in_room() {
                        self.room_view(false, cx)
                    } else {
                        self.chat(false, cx)
                    }),
            );
        } else {
            let sessions = self.mode == Mode::Sessions;
            if !self.center && (sessions || self.selected.is_none() && !self.in_room()) {
                let label = self.t("Choose session");
                panel = panel.child(self.dock_selector(label, sessions, None, cx));
            }
            panel = panel.child(if sessions {
                self.session_list(false, cx)
            } else if let Some((chat, page)) = &self.beside {
                let title = self
                    .session_title(chat)
                    .unwrap_or_else(|| self.t("Sessions"));
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(self.dock_selector(title, false, None, cx))
                    .child(div().flex_1().min_h_0().child(page.clone()))
                    .into_any_element()
            } else if self.in_room() {
                self.room_view(!self.center, cx)
            } else {
                self.chat(!self.center, cx)
            });
        }
        panel.children(self.file_menu(false)).into_any_element()
    }
}
