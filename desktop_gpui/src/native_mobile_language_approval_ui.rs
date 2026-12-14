//! Device-local mobile LSP permission management. No new GPUI persistence:
//! Classic and GPUI edit the same Host-owned approval.
use super::*;
use alera_core::language_navigation::approval::{DesktopApprovalEdit, DesktopApprovalSnapshot};

#[derive(Default)]
pub(super) struct MobileLanguageApprovalUi {
    open: bool,
    busy: bool,
    ticket: u64,
    snapshot: Option<DesktopApprovalSnapshot>,
    review: Option<DesktopApprovalEdit>,
    /// Keep the exact originally selected GPUI server; canonicalization may
    /// change paths in the returned review, but edits in another UI must not
    /// silently substitute a different provider after confirmation.
    selected: Option<LocalLanguageServer>,
    status: &'static str,
}

impl MobileLanguageApprovalUi {
    pub(super) fn reset(&mut self) {
        let ticket = self.ticket.wrapping_add(1);
        *self = Self {
            ticket,
            ..Self::default()
        };
    }

    fn begin(&mut self, status: &'static str) -> u64 {
        self.busy = true;
        self.ticket = self.ticket.wrapping_add(1);
        self.status = status;
        self.ticket
    }

    fn invalidate(&mut self) {
        self.snapshot = None;
        self.review = None;
        self.selected = None;
        self.status = "Mobile approval not confirmed. Refresh and review again.";
    }
}

impl Workbench {
    fn toggle_mobile_language_approval(&mut self, cx: &mut Context<Self>) {
        if self.semantic_navigation.mobile_approval.busy {
            return;
        }
        let state = &mut self.semantic_navigation.mobile_approval;
        if state.open {
            state.reset();
            cx.notify();
        } else {
            state.open = true;
            self.refresh_mobile_language_approval(cx);
        }
    }

    fn refresh_mobile_language_approval(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.semantic_navigation.mobile_approval;
        if !state.open || state.busy {
            return;
        }
        state.snapshot = None;
        state.review = None;
        state.selected = None;
        let ticket = state.begin("Loading mobile language approval...");
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        let bridge = self.runtime_bridge.clone();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge
                        .map(Ok)
                        .unwrap_or_else(RuntimeCliBridge::discover)?
                        .mobile_language_approval_snapshot(&root)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.semantic_navigation.mobile_approval;
                if view.workspace_generation != generation || state.ticket != ticket || !state.open
                {
                    return;
                }
                state.busy = false;
                match result {
                    Ok(snapshot) => {
                        state.snapshot = Some(snapshot);
                        state.status = "";
                    }
                    Err(_) => state.invalidate(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn review_mobile_language_approval(
        &mut self,
        language: &'static str,
        revoke: bool,
        cx: &mut Context<Self>,
    ) {
        if self.semantic_navigation.setting_busy {
            return;
        }
        let selected = if revoke {
            None
        } else {
            let Some(server) = self.native_settings.language_servers.get(language) else {
                return;
            };
            Some(server.clone())
        };
        let state = &mut self.semantic_navigation.mobile_approval;
        if !state.open || state.busy || state.review.is_some() {
            return;
        }
        let Some(snapshot) = state.snapshot.as_ref() else {
            return;
        };
        if Path::new(&snapshot.root) != self.model.root()
            || (revoke && !snapshot.servers.contains_key(language))
        {
            state.invalidate();
            cx.notify();
            return;
        }
        let Ok(request) = snapshot.edit(language, selected.clone()) else {
            state.invalidate();
            cx.notify();
            return;
        };
        state.selected = selected;
        let ticket = state.begin("Reviewing mobile language approval...");
        let generation = self.workspace_generation;
        let bridge = self.runtime_bridge.clone();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge
                        .map(Ok)
                        .unwrap_or_else(RuntimeCliBridge::discover)?
                        .review_mobile_language_approval(&request)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.semantic_navigation.mobile_approval;
                if view.workspace_generation != generation || state.ticket != ticket || !state.open
                {
                    return;
                }
                state.busy = false;
                match result {
                    Ok(review) => {
                        state.review = Some(review);
                        state.status = "";
                    }
                    Err(_) => state.invalidate(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn confirm_mobile_language_approval(&mut self, cx: &mut Context<Self>) {
        if self.semantic_navigation.setting_busy {
            return;
        }
        let state = &mut self.semantic_navigation.mobile_approval;
        if !state.open || state.busy {
            return;
        }
        let Some(mut request) = state.review.take() else {
            return;
        };
        let Some(snapshot) = state.snapshot.as_ref() else {
            state.invalidate();
            cx.notify();
            return;
        };
        if Path::new(&request.root) != self.model.root()
            || request.expected_revision != snapshot.revision
            || (request.server.is_some()
                && self.native_settings.language_servers.get(&request.language)
                    != state.selected.as_ref())
        {
            state.invalidate();
            cx.notify();
            return;
        }
        let session_only = snapshot.session_only;
        request.confirmed = true;
        let ticket = state.begin("Saving mobile language approval...");
        let generation = self.workspace_generation;
        let bridge = self.runtime_bridge.clone();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    let receipt = bridge
                        .map(Ok)
                        .unwrap_or_else(RuntimeCliBridge::discover)?
                        .apply_mobile_language_approval(&request)?;
                    if receipt.session_only != session_only {
                        return Err(std::io::Error::other("Host approval mode changed"));
                    }
                    Ok(receipt)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.semantic_navigation.mobile_approval;
                if view.workspace_generation != generation || state.ticket != ticket || !state.open
                {
                    return;
                }
                state.busy = false;
                state.selected = None;
                match result {
                    Ok(snapshot) => {
                        state.snapshot = Some(snapshot);
                        state.status = "Mobile approval saved.";
                    }
                    Err(_) => state.invalidate(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_mobile_language_approval(
        &self,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let state = &self.semantic_navigation.mobile_approval;
        let locale = self.settings_menu_locale;
        let label = |source: &str| tr(locale, source);
        let mut panel = div()
            .id("mobile-language-approval")
            .p_2()
            .border_1()
            .border_color(rgb(BORDER))
            .rounded_md()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .child(label("Mobile language navigation")),
                    )
                    .child(
                        native_components::compact_action(
                            "mobile-language-toggle",
                            label(if state.open {
                                "Close"
                            } else {
                                "Manage mobile language navigation"
                            }),
                            !state.busy,
                        )
                        .on_click(
                            cx.listener(|view, _, _, cx| view.toggle_mobile_language_approval(cx)),
                        ),
                    ),
            );
        if !state.open {
            return panel.into_any_element();
        }
        panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child(label("Manage mobile approval for the current registered workspace. Configure a desktop server first, then review its mobile access.")))
            .child(div().flex().items_center().gap_2()
                .child(div().flex_1().text_xs().text_color(rgb(MUTED)).child(label(state.status)))
                .child(native_components::compact_action("mobile-language-refresh",label("Refresh"),!state.busy)
                    .on_click(cx.listener(|view,_,_,cx|view.refresh_mobile_language_approval(cx)))));
        let Some(snapshot) = state.snapshot.as_ref() else {
            return panel.into_any_element();
        };
        if Path::new(&snapshot.root) != self.model.root() {
            return panel.into_any_element();
        }
        panel = panel.child(div().text_xs().child(snapshot.root.clone()));
        if !snapshot.can_edit() {
            return panel.child(div().text_xs().text_color(rgb(MUTED)).child(label("Local credential storage is unavailable. Navigation is disabled. Unlock the credential store and restart the Host."))).into_any_element();
        }
        panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child(label(
            if snapshot.session_only {
                "Interactive approval is for the current Host process only."
            } else {
                "Approval changes persist across Host restarts using the local OS credential store."
            },
        )));
        let ready = !state.busy && state.review.is_none() && !self.semantic_navigation.setting_busy;
        for language in LANGUAGES {
            let id = language.settings_id;
            let approved = snapshot.servers.get(id);
            let configured = self.native_settings.language_servers.get(id);
            let status = if snapshot.enabled_languages.iter().any(|value| value == id) {
                "Approved for mobile"
            } else if approved.is_some() {
                "Approved server is unavailable"
            } else {
                "Not approved for mobile"
            };
            let mut row = div()
                .id(format!("mobile-language-row-{id}"))
                .flex()
                .flex_col()
                .gap_1()
                .py_1()
                .border_b_1()
                .border_color(rgb(BORDER))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().text_sm().child(id))
                        .child(div().text_xs().text_color(rgb(MUTED)).child(label(status)))
                        .child(
                            native_components::compact_action(
                                format!("mobile-language-review-{id}"),
                                label("Review mobile approval"),
                                ready && configured.is_some(),
                            )
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.review_mobile_language_approval(id, false, cx)
                                },
                            )),
                        )
                        .when(approved.is_some(), |row| {
                            row.child(
                                native_components::compact_action(
                                    format!("mobile-language-revoke-{id}"),
                                    label("Revoke"),
                                    ready,
                                )
                                .on_click(cx.listener(
                                    move |view, _, _, cx| {
                                        view.review_mobile_language_approval(id, true, cx)
                                    },
                                )),
                            )
                        }),
                );
            if let Some(server) = approved {
                row = row.child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(server.executable.clone()),
                );
            }
            if let Some(review) = state.review.as_ref().filter(|review| review.language == id) {
                let mut review_panel = div()
                    .p_2()
                    .border_1()
                    .border_color(rgb(BORDER_ACTIVE))
                    .rounded_md()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_sm().child(label(if review.server.is_some() {
                        "Approve mobile language navigation?"
                    } else {
                        "Revoke mobile language navigation?"
                    })))
                    .child(div().text_xs().child(review.root.clone()));
                if let Some(server) = review.server.as_ref() {
                    review_panel=review_panel.child(div().text_xs().child(server.provider_id.clone()))
                        .child(div().text_xs().child(server.executable.clone()))
                        .when_some(server.node_entrypoint.clone(),|row,entry|row.child(div().text_xs().child(entry)))
                        .when_some(server.provider(id),|row,provider|row.child(div().text_xs().child(provider.default_args.join(" "))))
                        .child(div().text_xs().text_color(rgb(MUTED)).child(label("Language servers can run project tooling while indexing. Approve only trusted workspaces and installed servers.")));
                }
                row = row.child(
                    review_panel.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                native_components::compact_action(
                                    "mobile-language-confirm",
                                    label(if review.server.is_some() {
                                        "Approve"
                                    } else {
                                        "Revoke"
                                    }),
                                    !state.busy,
                                )
                                .on_click(cx.listener(
                                    |view, _, _, cx| view.confirm_mobile_language_approval(cx),
                                )),
                            )
                            .child(
                                native_components::compact_action(
                                    "mobile-language-cancel",
                                    label("Cancel"),
                                    !state.busy,
                                )
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        let state = &mut view.semantic_navigation.mobile_approval;
                                        if !state.busy {
                                            state.review = None;
                                            state.selected = None;
                                            cx.notify();
                                        }
                                    },
                                )),
                            ),
                    ),
                );
            }
            panel = panel.child(row);
        }
        panel.into_any_element()
    }
}
