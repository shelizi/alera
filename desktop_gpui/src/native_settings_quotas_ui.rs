//! Quotas settings rows. Provider switches and order show what the Host uses;
//! the Host has no request that lets this edition change them.
use super::*;
use crate::native_settings_resource_layout::{confirm_settings_action, stacked_field};
use crate::native_settings_row::{
    divided_rows,
    setting_note, setting_row, setting_switch_row, setting_text, CONTROL_WIDTH, WIDE_CONTROL_WIDTH,
};
use gpui_kit::component::switch::Switch;

/// Classic's providers in its order, with the text under each switch.
const PROVIDERS: [(&str, &str, &str); 10] = [
    ("claude", "Claude Code", "Read default Claude Code usage and any configured CCS profiles."),
    ("codex", "Codex", "Read Codex rate limits through the official app server."),
    ("kimi", "Kimi", "Read Kimi Coding Plan usage with an API key from the host environment."),
    ("grok", "Grok Build", "Read Grok Build usage through its official interactive CLI."),
    ("cursor", "Cursor", "Read Cursor plan usage from the local Cursor CLI session."),
    ("agy", "Antigravity", "Read Antigravity usage through the official agy CLI."),
    ("minimax", "MiniMax", "Read MiniMax Token Plan usage with an API key from the host environment."),
    ("zai", "Z.ai", "Read Z.ai limits with an API key from the host environment."),
    ("devin", "Devin", "Read Devin daily and weekly quota from the host's signed-in Devin CLI session."),
    ("opencode", "OpenCode", "Estimate OpenCode Go quota and local OpenCode Zen spend from the host database."),
];

fn provider_label(id: &str) -> &str {
    PROVIDERS
        .iter()
        .find(|(provider, _, _)| *provider == id)
        .map_or(id, |(_, label, _)| label)
}

/// Classic's key for hiding one account's quota from the status bar.
fn pin_key(provider: &str, account: &str) -> String {
    match provider {
        "claude" | "opencode" => format!("{provider}:{account}"),
        "codex" if account != "default" => format!("codex:{account}"),
        _ => provider.to_owned(),
    }
}

impl Workbench {
    fn quota_provider_row(&self, id: &str, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let label = provider_label(id);
        let detail = PROVIDERS
            .iter()
            .find(|(provider, _, _)| *provider == id)
            .map_or("", |(_, _, detail)| detail);
        let title = tr(locale, "{provider} Quotas").replace("{provider}", label);
        let enabled = self
            .status_bar
            .read(cx)
            .quota_enabled_order
            .as_ref()
            .is_some_and(|order| order.iter().any(|provider| provider == id));
        // Claude is pinned per account, in its own rows.
        let pin = (id != "claude" && enabled)
            .then(|| self.quota_pin_for(format!("quota-provider-pin-{id}"), pin_key(id, "default"), cx));
        setting_row(
            title.clone(),
            tr(locale, detail),
            CONTROL_WIDTH,
            div()
                .flex()
                .items_center()
                .gap_2()
                .children(pin)
                .child(
                    Switch::new(gpui::SharedString::from(format!("quota-provider-{id}")))
                        .accessibility_label(title)
                        .checked(enabled)
                        .disabled(true),
                ),
        )
        .into_any_element()
    }

    fn quota_pin_for(&self, id: String, key: String, cx: &mut Context<Self>) -> gpui::AnyElement {
        let pinned = !self.quota_unpinned_keys().contains(&key);
        native_agent_quota_ui::quota_pin_button(
            self.settings_menu_locale,
            id,
            key,
            pinned,
            true,
            cx.entity().downgrade(),
        )
    }

    pub(crate) fn render_quota_providers(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let mut rows = vec![setting_row(
            tr(locale, "Active Quota Host"),
            tr(locale, "Run quota commands locally or through the installed Alera runtime for this workspace."),
            CONTROL_WIDTH,
            div()
                .font_family("JetBrains Mono")
                .text_sm()
                .child(tr(locale, "Local")),
        )
        .into_any_element()];
        rows.extend(
            PROVIDERS
                .iter()
                .filter(|(id, _, _)| *id != "claude")
                .map(|(id, _, _)| self.quota_provider_row(id, cx)),
        );
        let order = match &self.status_bar.read(cx).quota_enabled_order {
            Some(order) if order.is_empty() => tr(locale, "No providers enabled"),
            Some(order) => order
                .iter()
                .map(|id| provider_label(id))
                .collect::<Vec<_>>()
                .join("  ›  "),
            None => tr(locale, "Not reported by the host yet"),
        };
        rows.push(
            setting_row(
                tr(locale, "Quota Display Order"),
                tr(locale, "Set the left-to-right order of enabled providers in the status bar."),
                WIDE_CONTROL_WIDTH,
                div().text_xs().text_color(rgb(MUTED)).child(order),
            )
            .child(setting_note(tr(locale, "Providers and their order can only be changed in Alera Classic. Pins can be changed here.")))
            .into_any_element(),
        );
        divided_rows(rows).into_any_element()
    }

    pub(crate) fn render_claude_quotas(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.quota_settings_ui;
        let ready = state.ready();
        let flag = |key: &str| {
            state
                .snapshot
                .as_ref()
                .and_then(|snapshot| snapshot[key].as_bool())
                .unwrap_or(false)
        };
        let default_enabled = flag("claudeDefaultEnabled");
        let title = tr(locale, "Claude Default Quotas");
        let mut rows = vec![
            self.quota_provider_row("claude", cx),
            setting_row(
                title.clone(),
                tr(locale, "Query the default Claude account separately from configured CCS profiles."),
                CONTROL_WIDTH,
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(default_enabled.then(|| {
                        self.quota_pin_for("claude-default-pin".into(), pin_key("claude", "default"), cx)
                    }))
                    .child(
                        Switch::new("claude-default-quotas")
                            .accessibility_label(title)
                            .checked(default_enabled)
                            .disabled(!ready)
                            .on_change(cx.listener(|view, next: &bool, _, cx| {
                                view.run_quota_settings(
                                    Some(json!({"action":"defaultQuota","enabled":next})),
                                    cx,
                                )
                            })),
                    ),
            )
            .into_any_element(),
            setting_switch_row(
                "claude-default-usage",
                tr(locale, "Claude Default in Usage"),
                tr(locale, "Include the default Claude account in Usage independently of quota polling."),
                flag("claudeDefaultShowInUsage"),
                ready,
                cx.listener(|view, next: &bool, _, cx| {
                    view.run_quota_settings(
                        Some(json!({"action":"defaultUsage","enabled":next})),
                        cx,
                    )
                }),
            )
            .into_any_element(),
        ];
        let mut accounts = div().p_4().flex().flex_col().gap_2().child(setting_text(
            tr(locale, "Claude Accounts"),
            tr(locale, "Add a CCS instance name or an absolute CLAUDE_CONFIG_DIR. Switch accounts from the quota card."),
        ));
        let profiles = state.profiles();
        for (index, row) in profiles.iter().enumerate() {
            accounts = accounts.child(self.render_claude_account(index, row, profiles.len(), cx));
        }
        accounts = if state.editing {
            accounts.child(self.render_claude_account_form(cx))
        } else {
            accounts.child(
                div().flex().justify_end().child(
                    native_components::action_button(
                        "claude-profile-add",
                        tr(locale, "Add Account"),
                        false,
                        false,
                    )
                    .disabled(!ready)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.quota_settings_ui.begin_edit(None, cx);
                        cx.notify();
                    })),
                ),
            )
        };
        rows.push(accounts.children(self.quota_settings_status()).into_any_element());
        divided_rows(rows).into_any_element()
    }

    fn render_claude_account(
        &self,
        index: usize,
        row: &Value,
        count: usize,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.quota_settings_ui;
        let ready = state.ready() && !state.editing;
        let alias = row["alias"].as_str().unwrap_or_default().to_owned();
        let profile = row["profile"].as_str().unwrap_or_default().to_owned();
        let usage = if row["showInUsage"] == true {
            let name = row["usageDisplayName"].as_str().unwrap_or(&alias);
            format!("{}: {name}", tr(locale, "Usage"))
        } else {
            tr(locale, "Not shown in Usage")
        };
        let mut actions = div().flex().items_center().gap_1().child(self.quota_pin_for(
            format!("claude-profile-pin-{index}"),
            pin_key("claude", &profile),
            cx,
        ));
        for (delta, icon, label, enabled) in [
            (-1_isize, UiIcon::ArrowUp, "Move Up", index > 0),
            (1, UiIcon::ArrowDown, "Move Down", index + 1 < count),
        ] {
            actions = actions.child(
                icon_button(
                    gpui::SharedString::from(format!("claude-move-{index}-{delta}")),
                    icon,
                    tr(locale, label),
                    false,
                )
                .disabled(!ready || !enabled)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.change_claude_profile_order(index, delta, cx)
                })),
            );
        }
        let removed = alias.clone();
        actions = actions
            .child(
                icon_button(
                    ("claude-edit", index),
                    UiIcon::Edit,
                    tr(locale, "Edit Account"),
                    false,
                )
                .disabled(!ready)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.quota_settings_ui.begin_edit(Some(index), cx);
                    cx.notify();
                })),
            )
            .child(
                icon_button(
                    ("claude-remove", index),
                    UiIcon::Delete,
                    tr(locale, "Remove Account"),
                    false,
                )
                .disabled(!ready)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.confirm_claude_account_removal(index, &removed, window, cx)
                })),
            );
        div()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER))
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().truncate().child(alias))
                    .child(
                        div()
                            .text_xs()
                            .font_family("JetBrains Mono")
                            .text_color(rgb(MUTED))
                            .truncate()
                            .child(profile),
                    )
                    .child(setting_note(usage)),
            )
            .child(actions)
            .into_any_element()
    }

    fn confirm_claude_account_removal(
        &mut self,
        index: usize,
        alias: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        let profiles = self.quota_settings_ui.profiles();
        let Some(observed) = profiles.get(index).cloned() else { return };
        confirm_settings_action(
            tr(locale, "Remove Account?"),
            tr(locale, "{name} will no longer be listed. Its sign-in and history files are not deleted.")
                .replace("{name}", alias),
            tr(locale, "Remove"),
            tr(locale, "Cancel"),
            true,
            move |view, _, cx| {
                // The list may have been reloaded while the dialog was open.
                if view.quota_settings_ui.profiles().get(index) == Some(&observed) {
                    view.remove_claude_profile(index, cx);
                }
            },
            window,
            cx,
        );
    }

    fn render_claude_account_form(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.quota_settings_ui;
        let ready = state.ready();
        div()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER))
            .flex()
            .flex_col()
            .child(stacked_field(tr(locale, "Alias"), "", state.alias.clone()))
            .child(stacked_field(
                tr(locale, "CCS Instance Or Config Directory"),
                "",
                state.profile.clone(),
            ))
            .child(setting_switch_row(
                "claude-edit-show-usage",
                tr(locale, "Show in Usage"),
                "",
                state.show_usage,
                ready,
                cx.listener(|view, next: &bool, _, cx| {
                    view.quota_settings_ui.show_usage = *next;
                    cx.notify();
                }),
            ))
            .when(state.show_usage, |form| {
                form.child(stacked_field(tr(locale, "Usage Name"), "", state.usage_name.clone()))
            })
            .child(
                div()
                    .p_4()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        native_components::action_button(
                            "claude-profile-cancel",
                            tr(locale, "Cancel"),
                            false,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.quota_settings_ui.editing = false;
                            view.quota_settings_ui.edit_index = None;
                            view.quota_settings_ui.status.clear();
                            cx.notify();
                        })),
                    )
                    .child(
                        native_components::action_button(
                            "claude-profile-save",
                            tr(locale, "Save Profile"),
                            true,
                            false,
                        )
                        .disabled(!ready)
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.save_claude_profile(window, cx)
                        })),
                    ),
            )
            .into_any_element()
    }

    /// Codex accounts the Host already reads; it has no request to edit them.
    pub(crate) fn render_codex_accounts(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let codex = self
            .status_bar
            .read(cx)
            .quota_snapshots
            .iter()
            .filter(|row| row.provider == "codex")
            .cloned()
            .collect::<Vec<_>>();
        let accounts = codex
            .iter()
            .enumerate()
            .map(|(index, row)| {
                // The default account is pinned from its provider row.
                let pin = (row.account_id != "default")
                    .then(|| self.quota_pin_for(format!("codex-account-pin-{index}"), row.pin_key(), cx));
                div()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(BORDER))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().text_sm().truncate().child(row.title()))
                    .children(pin)
            })
            .collect::<Vec<_>>();
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(setting_text(
                tr(locale, "Codex Accounts"),
                tr(locale, "Each directory keeps its own CLI login, configuration, and history. The default account is retained."),
            ))
            .children(accounts)
            .child(setting_note(tr(locale, "Codex accounts can only be added or removed in Alera Classic.")))
            .into_any_element()
    }

    pub(crate) fn render_quota_environment(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.quota_settings_ui;
        let ready = state.ready();
        let mut rows = ENV_FIELDS
            .iter()
            .zip(&state.environment)
            .map(|((key, label), input)| {
                let saved = state
                    .snapshot
                    .as_ref()
                    .and_then(|snapshot| snapshot["environment"][*key].as_str());
                let present = state.presence.as_ref().and_then(|found| found[*key].as_bool());
                let state = if saved != Some(input.read(cx).query().trim()) {
                    "Not checked (unsaved)"
                } else {
                    match present {
                        Some(true) => "Present",
                        Some(false) => "Not present",
                        None => "Not checked",
                    }
                };
                setting_row(
                    tr(locale, label),
                    tr(locale, state),
                    CONTROL_WIDTH,
                    div().w_full().child(input.clone()),
                )
                .into_any_element()
            })
            .collect::<Vec<_>>();
        let buttons = div()
            .flex()
            .gap_2()
            .child(
                native_components::action_button("quota-env-check", tr(locale, "Refresh"), false, false)
                    .disabled(!ready)
                    .on_click(cx.listener(|view, _, _, cx| view.check_quota_environment(cx))),
            )
            .child(
                native_components::action_button("quota-env-save", tr(locale, "Save Names"), true, false)
                    .disabled(!ready)
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.save_quota_environment(window, cx)
                    })),
            );
        rows.push(
            setting_row(
                tr(locale, "Credential Availability"),
                tr(locale, "Check whether each configured variable exists without reading its secret value."),
                WIDE_CONTROL_WIDTH,
                buttons,
            )
            .children(self.quota_settings_status())
            .into_any_element(),
        );
        divided_rows(rows).into_any_element()
    }

    fn quota_settings_status(&self) -> Option<gpui::Div> {
        let status = &self.quota_settings_ui.status;
        (!status.is_empty()).then(|| setting_note(tr(self.settings_menu_locale, status)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_providers_keep_their_reported_name() {
        assert_eq!(provider_label("agy"), "Antigravity");
        assert_eq!(provider_label("future"), "future");
    }

    #[test]
    fn pin_keys_match_classic() {
        assert_eq!(pin_key("claude", "default"), "claude:default");
        assert_eq!(pin_key("opencode", "default"), "opencode:default");
        assert_eq!(pin_key("codex", "default"), "codex");
        assert_eq!(pin_key("codex", "work"), "codex:work");
        assert_eq!(pin_key("kimi", "default"), "kimi");
    }
}
