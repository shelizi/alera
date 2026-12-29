//! Management session picker, receipt archive and configuration forms.

use super::*;

impl NativeManagementPanel {
    /// `beside` is a list next to a conversation instead of in its place.
    pub(super) fn session_list(&self, beside: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let query = self.search.read(cx).query().trim().to_lowercase();
        let mut matches = 0;
        let mut rows = div()
            .id("management-sessions")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .px(px(6.))
            .pb(px(6.));
        for item in &self.sessions {
            let r = &item["record"];
            let l = &item["live"];
            let id = field(r, "id");
            let title = self.display_title(r);
            let provider = field(r, "provider");
            if !format!(
                "{title} {} {provider} {id} {}",
                field(r, "title"),
                provider_label(&provider)
            )
            .to_lowercase()
            .contains(&query)
            {
                continue;
            }
            matches += 1;
            let pending = l["pendingApprovals"].as_u64().unwrap_or(0);
            let menu_id = id.clone();
            let owner = cx.entity().downgrade();
            let revision = r["revision"].clone();
            let archived = r["archived"] == true;
            let enabled = self.fresh
                && !self.busy
                && (archived
                    || matches!(l["phase"].as_str(), Some("stopped" | "failed" | "ready")));
            let editable = self.fresh && !self.busy;
            let pin_label = self.t(if r["pinned"] == true { "Unpin" } else { "Pin" });
            let rename_label = self.t("Rename");
            let archive_label = self.t(if archived {
                "Restore archived session"
            } else {
                "Archive"
            });
            rows = rows.child(
                div()
                    .id(gpui::SharedString::from(format!("management-row-{id}")))
                    .rounded_md()
                    .p_2()
                    .cursor_pointer()
                    .bg(rgb(
                        if self.is_current(Some(&id)) {
                            ELEVATED
                        } else {
                            PANEL
                        },
                    ))
                    .hover(|s| s.bg(rgb(ELEVATED)))
                    .flex()
                    .flex_col()
                    .child(div().min_w_0().flex().items_center().gap_1()
                        .children((r["pinned"] == true).then(|| {
                            icon(UiIcon::Pin, 12., MUTED).flex_shrink_0()
                        }))
                        .child(div().min_w_0().truncate().child(format!(
                        "{}{}",
                        title,
                        if pending > 0 {
                            format!(
                                " · {}",
                                self.tf("{count} pending", &[("count", &pending.to_string())])
                            )
                        } else {
                            String::new()
                        }
                    ))))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(format!(
                        "{}{} · {}{}",
                        if item["bot"]["home"] == true {
                            format!("{} · ", self.t("Home Chat"))
                        } else {
                            String::new()
                        },
                        provider_label(&provider),
                        self.t(phase_label(l["phase"].as_str().unwrap_or_default())),
                        if r["archived"] == true {
                            format!(" · {}", self.t("archived"))
                        } else {
                            String::new()
                        }
                    )))
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        // The page keeps the group chat behind a conversation.
                        if !panel.hub {
                            panel.open_room(None, cx);
                        }
                        panel.select(Some(id.clone()), cx)
                    }))
                    .context_menu(move |menu, _, _| {
                        let owner = owner.clone();
                        let menu_id = menu_id.clone();
                        let revision = revision.clone();
                        let change = |label: &String, rename: bool| {
                            let (owner, id) = (owner.clone(), menu_id.clone());
                            PopupMenuItem::new(label.clone()).disabled(!editable).on_click(
                                move |_, _, cx| {
                                    let _ = owner.update(cx, |panel, cx| {
                                        panel.change_listed(&id, rename, cx)
                                    });
                                },
                            )
                        };
                        let menu = menu
                            .item(change(&pin_label, false))
                            .item(change(&rename_label, true));
                        menu.item(
                            PopupMenuItem::new(archive_label.clone())
                                .disabled(!enabled)
                                .on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |panel, cx| {
                                        if !panel.fresh || panel.busy {
                                            return;
                                        }
                                        let Some(row) = panel
                                            .sessions
                                            .iter()
                                            .find(|row| row["record"]["id"] == menu_id)
                                        else {
                                            return;
                                        };
                                        let record = &row["record"];
                                        if record["revision"] != revision
                                            || (record["archived"] == true) != archived
                                        {
                                            return;
                                        }
                                        if !archived
                                            && !matches!(
                                                row["live"]["phase"].as_str(),
                                                Some("stopped" | "failed" | "ready")
                                            )
                                        {
                                            return;
                                        }
                                        let record = record.clone();
                                        panel.update_record(
                                            record.clone(),
                                            field(&record, "title"),
                                            record["pinned"] == true,
                                            !archived,
                                            cx,
                                        );
                                    });
                                }),
                        )
                    }),
            );
        }
        if matches == 0 {
            rows = rows.child(div().p_2().text_color(rgb(MUTED)).child(self.t(
                if query.is_empty() {
                    "No sessions yet"
                } else {
                    "No matching sessions"
                },
            )));
        }
        let count = if query.is_empty() {
            self.tf("{count} sessions", &[("count", &matches.to_string())])
        } else {
            self.tf(
                "{count} of {total} sessions",
                &[
                    ("count", &matches.to_string()),
                    ("total", &self.sessions.len().to_string()),
                ],
            )
        };
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .flex_1()
            .pt_1()
            .children(beside.then(|| {
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .pl(px(10.))
                    .pr_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(self.t("Sessions")),
                    )
                    .child(self.new_session_button(cx))
                    .child(self.session_menu("management-list-options", cx))
            }))
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .child(icon(UiIcon::Search, 14., MUTED).flex_shrink_0())
                    .child(div().flex_1().min_w_0().child(self.search.clone()))
                    .when(!query.is_empty(), |row| {
                        row.child(
                            icon_button(
                                "management-clear-search",
                                UiIcon::Close,
                                self.t("Clear search"),
                                false,
                            )
                            .on_click(cx.listener(
                                |panel, _, _, cx| {
                                    panel.search.update(cx, |input, cx| input.set_query("", cx));
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
            .children(self.room_entrance(&query, cx).map(|entrance| {
                div()
                    .flex_shrink_0()
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(entrance)
            }))
            .child(
                div()
                    .flex_shrink_0()
                    .px_3()
                    .pt(px(6.))
                    .pb(px(2.))
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(count),
            )
            .child(rows)
            .into_any_element()
    }

    /// Pins or renames a conversation of the list, which need not be open.
    fn change_listed(&mut self, id: &str, rename: bool, cx: &mut Context<Self>) {
        if !self.fresh || self.busy {
            return;
        }
        let row = self.sessions.iter().find(|row| row["record"]["id"] == id);
        let Some(record) = row.map(|row| row["record"].clone()) else {
            return;
        };
        if rename {
            return self.start_rename(&record, cx);
        }
        let (title, pinned) = (field(&record, "title"), record["pinned"] == true);
        let archived = record["archived"] == true;
        self.update_record(record, title, !pinned, archived, cx);
    }

    pub(super) fn start_rename(&mut self, record: &Value, cx: &mut Context<Self>) {
        self.rename = Some(record.clone());
        let placeholder = self.t("Session title");
        self.title.update(cx, |input, cx| {
            input.set_placeholder(placeholder, cx);
            input.set_query(record["title"].as_str().unwrap_or_default(), cx);
        });
        self.mode = Mode::Rename;
        cx.notify();
    }

    pub(super) fn receipt_archive(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let next = self.receipt_page["nextBeforeActionId"]
            .as_str()
            .map(str::to_owned);
        let previous = self.receipt_back.last().cloned();
        let mut rows = div()
            .id("management-receipt-archive-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2();
        if self.receipt_page["cursorExpired"] == true {
            rows = rows.child(self.t("Older records were pruned. Select Newest to reload."));
        } else if let Some(items) = self.receipt_page["items"].as_array() {
            if items.is_empty() {
                rows = rows.child(self.t("No saved receipt found in this session."));
            }
            for receipt in items {
                let task = if receipt["taskStatus"].is_string() {
                    self.tf(
                        "Native turn: {status} (success not verified)",
                        &[("status", &self.t(&field(receipt, "taskStatus")))],
                    )
                } else {
                    String::new()
                };
                rows = rows.child(
                    div()
                        .bg(rgb(ELEVATED))
                        .rounded_md()
                        .p_2()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(format!(
                            "{} - {}",
                            self.t(&field(receipt, "actionKind")),
                            self.t(&field(receipt, "status"))
                        ))
                        .child(div().text_xs().child(format!(
                            "{}\n{}\n{}\n{}",
                            field(receipt, "actionId"),
                            field(receipt, "createdAt"),
                            field(receipt, "note"),
                            task
                        ))),
                );
            }
        }
        div()
            .p_2()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.t("Saved receipt history (read-only)"))
            .child(self.receipt_query.clone())
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        localized_action(self.locale, "receipt-find", "Find", !self.busy).on_click(
                            cx.listener(|p, _, _, cx| {
                                let query = p.receipt_query.read(cx).query().trim().to_owned();
                                p.load_receipts(None, Some(query), true, false, cx);
                            }),
                        ),
                    )
                    .child(
                        localized_action(self.locale, "receipt-newest", "Newest", !self.busy)
                            .on_click(cx.listener(|p, _, _, cx| {
                                p.load_receipts(None, None, true, false, cx)
                            })),
                    )
                    .child(
                        localized_action(
                            self.locale,
                            "receipt-newer",
                            "Newer",
                            !self.busy && !self.receipt_searching && previous.is_some(),
                        )
                        .on_click(cx.listener(move |p, _, _, cx| {
                            if let Some(before) = previous.clone() {
                                p.load_receipts(before, None, false, true, cx);
                            }
                        })),
                    )
                    .child(
                        localized_action(
                            self.locale,
                            "receipt-older",
                            "Older",
                            !self.busy
                                && !self.receipt_searching
                                && self.receipt_page["hasOlder"] == true
                                && next.is_some(),
                        )
                        .on_click(cx.listener(move |p, _, _, cx| {
                            if let Some(before) = next.clone() {
                                p.load_receipts(Some(before), None, false, false, cx);
                            }
                        })),
                    ),
            )
            .child(rows)
            .into_any_element()
    }
    pub(super) fn form(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let mut form = div()
            .id("management-form")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            .p_2();
        if self.mode == Mode::Rename {
            let record = self.rename.clone();
            return form
                .child(self.t("Rename session"))
                .child(self.title.clone())
                .child(
                    localized_action(
                        self.locale,
                        "management-save-name",
                        "Save",
                        !self.busy && record.is_some(),
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        if let Some(r) = record.clone() {
                            let title = panel.title.read(cx).query().to_owned();
                            panel.update_record(
                                r.clone(),
                                title,
                                r["pinned"] == true,
                                r["archived"] == true,
                                cx,
                            );
                        }
                    })),
                )
                .into_any_element();
        }
        let create = self.mode == Mode::Create;
        if create {
            form = form.child(self.t("New session"));
            if let Some(entry) = &self.creation {
                return form
                    .child(self.tf(
                        "Creation pending: {id} / {provider}. Retry uses the same ID.",
                        &[("id", &entry.id), ("provider", &entry.provider)],
                    ))
                    .child(
                        localized_action(
                            self.locale,
                            "management-retry-create",
                            "Retry",
                            !self.busy,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| panel.create(cx))),
                    )
                    .child(
                        localized_action(
                            self.locale,
                            "management-discard-create",
                            "Discard pending creation",
                            !self.busy,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| {
                            panel.creation = None;
                            panel.list_due = true;
                            panel.open_form(Mode::Create, cx);
                        })),
                    )
                    .into_any_element();
            }
            form = form
                .child(self.t("Session title"))
                .child(self.title.clone())
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(self.t("Leave blank for Agent-generated title.")),
                );
        } else {
            form = form.child(self.t("Default Agent and ACP adapter"));
        }
        for provider in &self.providers {
            let id = field(provider, "provider");
            let selected = self.provider.as_deref() == Some(id.as_str());
            let label = format!(
                "{}{}",
                provider_label(&id),
                if provider["available"] == true {
                    String::new()
                } else {
                    format!(" ({})", self.t("adapter not found"))
                }
            );
            form = form.child(
                native_components::choice_button(
                    gpui::SharedString::from(format!("management-provider-{id}")),
                    label,
                    selected,
                    !self.busy,
                )
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.provider = Some(id.clone());
                    panel.load_adapter(cx);
                    cx.notify();
                })),
            );
        }
        if !create {
            if let Some(provider) = self
                .providers
                .iter()
                .find(|p| p["provider"].as_str() == self.provider.as_deref())
            {
                let connection = provider["connection"].as_str().map(|kind| match kind {
                    "native" => "Connected directly to the installed program.",
                    _ => "Connected through the ACP adapter.",
                });
                let sign_in = match provider["probe"]["signIn"].as_str() {
                    Some("subscription") => Some("Signed in with a subscription."),
                    Some("usage") => Some("Signed in with an API key, billed by usage."),
                    Some("provider") => Some("Billed by a cloud provider."),
                    _ => None,
                };
                // Only these two can do without an adapter.
                let chosen = (provider["connection"] == "acp"
                    && provider["configuredPath"].is_string()
                    && matches!(provider["provider"].as_str(), Some("claude" | "codex")))
                .then_some("You chose this adapter. Clear its path to connect directly to the installed program.");
                for text in connection.into_iter().chain(chosen).chain(sign_in) {
                    form = form.child(div().text_xs().child(self.t(text)));
                }
                let lines = self
                    .native_problem_lines(&field(provider, "provider"), &provider["nativeProblem"]);
                let explained = !lines.is_empty();
                for line in lines {
                    form = form.child(div().text_xs().child(line));
                }
                if provider["available"] == false && !explained {
                    let discovery = &provider["discovery"];
                    form = form.child(div().text_xs().child(self.t(match discovery["status"].as_str() {
                        Some("cliOnly") => "CLI found, but its separate ACP adapter is missing.",
                        Some("configuredPathUnavailable") => "The saved ACP adapter path is unavailable. Correct it or clear it to use PATH.",
                        _ => "ACP adapter not found. Install it separately or enter an existing adapter path.",
                    })));
                    if let Some(package) = discovery["adapterPackage"].as_str() {
                        form = form.child(div().text_xs().child(self.tf("ACP package: {package}. Install separately, then refresh or save its absolute adapter path.", &[("package", package)])));
                    }
                }
                if provider["provider"] == "pi" {
                    form = form.child(div().text_xs().child(self.t("Pi needs an explicit Pi SDK installation and the ACP adapter. Install @earendil-works/pi-coding-agent (>=1.3.0 <2) alongside @openma/pi-acp, sign in with Pi, then test the saved adapter.")));
                }
                let probe = &provider["probe"];
                if probe.is_object() {
                    let status = field(probe, "status");
                    let stored_path = self
                        .provider
                        .as_deref()
                        .and_then(|id| {
                            self.preferences
                                .as_ref()
                                .and_then(|p| p["preferences"]["adapterPaths"][id].as_str())
                        })
                        .unwrap_or("");
                    let same = self.adapter.read(cx).query().trim() == stored_path;
                    form = form.child(
                        self.tf("ACP initialize: {status}", &[("status", &self.t(&status))]),
                    );
                    if probe["shutdownOutcome"].is_string() {
                        form = form.child(self.tf(
                            "Adapter exit: {outcome}",
                            &[(
                                "outcome",
                                &self.t(adapter_exit_label(&probe["shutdownOutcome"])),
                            )],
                        ));
                    }
                    if probe["handshakeVerified"] == true {
                        form = form.child(self.tf(
                            "Protocol {version} · Resume: {resume}",
                            &[
                                ("version", &probe["protocolVersion"].to_string()),
                                (
                                    "resume",
                                    &self.t(if probe["loadSession"] == true {
                                        "supported"
                                    } else {
                                        "not advertised"
                                    }),
                                ),
                            ],
                        ));
                    }
                    if probe["handshakeVerified"] == true {
                        form = form.child(self.tf(
                            "MCP HTTP: {http} · SSE: {sse}",
                            &[
                                (
                                    "http",
                                    &self.t(if probe["mcpHttp"] == true {
                                        "supported"
                                    } else {
                                        "not advertised"
                                    }),
                                ),
                                (
                                    "sse",
                                    &self.t(if probe["mcpSse"] == true {
                                        "supported"
                                    } else {
                                        "not advertised"
                                    }),
                                ),
                            ],
                        ));
                    }
                    if let Some(at) = probe["checkedAt"].as_str() {
                        form = form.child(self.tf("Last checked: {time}", &[("time", at)]));
                    }
                    if let Some(code) = probe["remoteCode"].as_i64() {
                        form = form.child(
                            self.tf("Adapter error code: {code}", &[("code", &code.to_string())]),
                        );
                    }
                    form=form.child(div().text_xs().child(self.t("Tests saved adapter only; login, conversation creation and prompt are not verified.")));
                    if !same {
                        form = form.child(self.t("Save adapter path before testing."));
                    }
                    form = form.child(
                        div()
                            .flex()
                            .gap_1()
                            .child(
                                localized_action(
                                    self.locale,
                                    "management-probe-provider",
                                    "Test ACP connection",
                                    !self.busy
                                        && same
                                        && status != "checking"
                                        && provider["available"] == true
                                        && self.preferences.is_some(),
                                )
                                .on_click(cx.listener(
                                    |panel, _, _, cx| {
                                        let Some(provider) = panel.provider.clone() else {
                                            return;
                                        };
                                        let Some(revision) = panel
                                            .preferences
                                            .as_ref()
                                            .and_then(|p| p["revision"].as_u64())
                                        else {
                                            return;
                                        };
                                        panel.request(
                                        "probeProvider",
                                        json!({"provider":provider,"expectedRevision":revision}),
                                        move |panel, result, _| {
                                            if let Ok(probe) = result {
                                                if let Some(row) =
                                                    panel.providers.iter_mut().find(|p| {
                                                        p["provider"].as_str()
                                                            == Some(provider.as_str())
                                                    })
                                                {
                                                    row["probe"] = probe;
                                                }
                                                panel.probe_polls=0;
                                                panel.last_probe_poll=None;
                                            }
                                        },
                                        cx,
                                    );
                                    },
                                )),
                            )
                            .child(
                                localized_action(
                                    self.locale,
                                    "management-probe-refresh",
                                    "Refresh test result",
                                    !self.busy,
                                )
                                .on_click(cx.listener(
                                    |panel, _, _, cx| {
                                        panel.request(
                                            "providers",
                                            json!({}),
                                            |panel, result, _| {
                                                if let Ok(value) = result {
                                                    panel.apply_provider_snapshot(value);
                                                    panel.probe_polls = 0;
                                                    panel.last_probe_poll = None;
                                                }
                                            },
                                            cx,
                                        );
                                    },
                                )),
                            ),
                    );
                }
            }
            form = form
                .child(self.t("Local ACP adapter path (optional)"))
                .child(self.adapter.clone())
                .child(self.t("Paired mobile management access"))
                .child(div().text_xs().text_color(rgb(MUTED)).child(
                    self.t("Applies to authenticated paired or relay devices on this Host."),
                ));
            form = form.child(localized_action(self.locale, "management-mcp-direct", if self.mcp_auto_approve {"Alera MCP direct use: On"} else {"Alera MCP direct use: Off"}, !self.busy)
                .on_click(cx.listener(|panel,_,_,cx|{panel.mcp_auto_approve=!panel.mcp_auto_approve;cx.notify();})))
                .child(div().text_xs().text_color(rgb(MUTED)).child(self.t("Automatically allow known Alera MCP tools and apply validated actions. Other tools keep their own permissions.")));
            form = form.child(localized_action(self.locale, "management-history-search", if self.history_search_enabled {"Agent history search: On"} else {"Agent history search: Off"}, !self.busy)
                .on_click(cx.listener(|panel,_,_,cx|{panel.history_search_enabled=!panel.history_search_enabled;cx.notify();})))
                .child(div().text_xs().text_color(rgb(MUTED)).child(self.t("When enabled, matching historical user-message titles and session IDs may be sent to the management Agent.")));
            for (mode, label) in [
                ("disabled", "Disabled"),
                ("readOnly", "Read only"),
                ("control", "Conversation control"),
                ("review", "Control and approve actions"),
            ] {
                form = form.child(
                    native_components::choice_button(
                        gpui::SharedString::from(format!("management-mobile-{mode}")),
                        self.t(label),
                        self.mobile_access == mode,
                        !self.busy,
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.mobile_access = mode.to_owned();
                        cx.notify();
                    })),
                );
            }
        }
        form.child(
            localized_action(
                self.locale,
                "management-toggle-mcp",
                if self.mcp {
                    "Management MCP: On"
                } else {
                    "Management MCP: Off"
                },
                !self.busy,
            )
            .on_click(cx.listener(|panel, _, _, cx| {
                panel.mcp = !panel.mcp;
                cx.notify();
            })),
        )
        .child(
            localized_action(
                self.locale,
                "management-submit-form",
                if create { "Create" } else { "Save" },
                !self.busy && self.preferences.is_some() && (!create || self.provider.is_some()),
            )
            .on_click(cx.listener(move |panel, _, _, cx| {
                if create {
                    panel.create(cx)
                } else {
                    panel.save_preferences(cx)
                }
            })),
        )
        .into_any_element()
    }
}
