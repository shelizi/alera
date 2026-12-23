//! Management dock shell and chat layout; Host dispatch stays in the controller.

use super::*;

impl NativeManagementPanel {
    fn chat(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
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
        let scope = self.scope();
        // Keep live status visible even when the localized session title is long.
        let mut header = div().flex().items_center().gap_1().child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(self.display_title(&record)),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(format!(
                            "{} · {}",
                            provider_label(&field(&record, "provider")),
                            self.t(if self.fresh {
                                phase_label(phase)
                            } else {
                                "Reconnecting"
                            })
                        )),
                ),
        );
        if !self.messages.is_empty() {
            let target = id.clone();
            header = header.child(
                localized_action(self.locale, "management-latest", "Latest", true).on_click(
                    cx.listener(move |panel, _, _, cx| {
                        if panel.selected.as_deref() == Some(target.as_str()) {
                            panel.follow = true;
                            cx.notify();
                        }
                    }),
                ),
            );
        }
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
        let mut composer = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .border_t_1()
            .border_color(rgb(BORDER));
        if local.unknown_prompt {
            let target = id.clone();
            composer = composer
                .child(self.t("Previous prompt outcome unknown. Inspect before retrying."))
                .child(
                    localized_action(
                        self.locale,
                        "management-dismiss-unknown",
                        "Dismiss warning",
                        enabled,
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        if let Some(local) = panel.local.get_mut(&target) {
                            local.unknown_prompt = false;
                        }
                        cx.notify();
                    })),
                );
        }
        if !archived {
            let input_id = id.clone();
            composer = composer
                .child(
                    div()
                        .on_key_down(cx.listener(
                            move |panel, event: &gpui::KeyDownEvent, window, cx| {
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
                                panel.submit_draft(window, cx);
                                cx.stop_propagation();
                            },
                        ))
                        .rounded_md()
                        .drag_over::<crate::native_project_sidebar_ui::SidebarPathDrag>(
                            |style, _, _, _| style.bg(rgb(BORDER_ACTIVE)),
                        )
                        .on_drop(cx.listener(
                            |panel, drag: &crate::native_project_sidebar_ui::SidebarPathDrag, window, cx| {
                                panel.drop_path(drag, window, cx);
                            },
                        ))
                        .child(local.draft.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(self.t("Enter to send · Shift+Enter for newline")),
                );
            if self.pending_send.is_some() {
                composer = composer.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().flex_1().child(self.t("Starting Agent…")))
                        .child(
                            localized_action(
                                self.locale,
                                "management-cancel-pending-send",
                                "Cancel send",
                                true,
                            )
                            .on_click(cx.listener(
                                |panel, _, _, cx| {
                                    panel.pending_send = None;
                                    cx.notify();
                                },
                            )),
                        ),
                );
            } else if matches!(phase, "running" | "queued") {
                if let Some(scope) = scope {
                    let turn = field(live, "turnId");
                    composer = composer.child(
                        localized_action(
                            self.locale,
                            "management-cancel",
                            "Cancel turn",
                            enabled && !turn.is_empty(),
                        )
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.scoped(scope.clone(), "cancel", json!({"turnId":turn}), cx)
                        })),
                    );
                }
            } else {
                composer = composer.child(
                    localized_action(self.locale, "management-send", "Send", self.can_submit(cx))
                        .on_click(
                            cx.listener(|panel, _, window, cx| panel.submit_draft(window, cx)),
                        ),
                );
            }
        }
        let mut chat = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .child(header)
            .child(toolbar);
        if self.center && record["mcpEnabled"] == false {
            chat = chat.child(div().text_xs().text_color(rgb(MUTED)).child(self.t(
                "This chat was created without Alera tools. Start a new chat of this Bot to use them.",
            )));
        }
        if self.view["recoveryRequired"] == true {
            chat =
                chat.child(div().text_xs().child(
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
                    .text_xs()
                    .child(self.t("Adapter cannot resume the original conversation.")),
            );
        }
        if !phase_active(phase)
            && live["shutdownOutcome"].is_string()
            && live["shutdownOutcome"] != "graceful"
        {
            chat = chat.child(div().text_xs().child(self.tf(
                "Adapter exit was not confirmed graceful: {outcome}. Native history may be incomplete; Your next message uses the original session only.",
                &[("outcome", &self.t(adapter_exit_label(&live["shutdownOutcome"])))]
            )));
        }
        if phase == "failed"
            && record["nativeSessionId"].is_string()
            && self.view["canResume"] == true
        {
            chat = chat.child(div().text_xs().child(self.t(
                if live["failureStage"] == "sessionLoad" {
                    "Original session could not be loaded. Saved history is retained; Try Again retries only that conversation."
                } else {
                    "The original session is retained. Try Again retries only that conversation."
                }
            )));
        }
        if let Some(error) = live["error"].as_str() {
            chat = chat.child(div().text_xs().child(error.to_owned()));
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
        chat.child(messages)
            .child(composer)
            .child(self.config_selector(self.scope(), archived, cx))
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
        if self.busy {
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
                    .child(self.t(error)),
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
            self.sync_history_rows();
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
                    .child(self.chat(cx)),
            );
        } else {
            let label = if self.mode == Mode::Sessions {
                self.t("Back to conversation")
            } else {
                self.sessions
                    .iter()
                    .find(|row| row["record"]["id"].as_str() == self.selected.as_deref())
                    .map(|row| format!("{} v", self.display_title(&row["record"])))
                    .unwrap_or_else(|| self.t("Choose session"))
            };
            panel = panel
                .when(!self.center, |panel| panel.child(
                    action("management-picker", label, true).on_click(cx.listener(
                        |panel, _, _, cx| {
                            panel.mode = if panel.mode == Mode::Sessions {
                                Mode::Chat
                            } else {
                                Mode::Sessions
                            };
                            cx.notify();
                        },
                    )),
                ))
                .child(if self.mode == Mode::Sessions {
                    self.session_list(cx)
                } else {
                    self.chat(cx)
                });
        }
        panel.into_any_element()
    }
}
