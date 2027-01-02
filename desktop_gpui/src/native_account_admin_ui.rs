//! Accounts of the private server, shown under its devices to an administrator
//! only. The server decides who that is and checks the password for a change.
use super::*;
use crate::native_settings_row::{setting_note, setting_text};
use alera_gpui_desktop::workbench_toast::ToastTone;
use gpui_kit::component::input::{Input, InputState};
use serde_json::{json, Value};

#[derive(Default)]
pub(super) struct AccountAdminUi {
    /// The answer of the Host, kept only while this account manages accounts.
    list: Option<Value>,
    changing: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AccountChange {
    Grant,
    Revoke,
    Remove,
}

impl AccountChange {
    fn action(self) -> &'static str {
        match self {
            Self::Grant => "grantAdmin",
            Self::Revoke => "revokeAdmin",
            Self::Remove => "remove",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Grant => "Make Administrator",
            Self::Revoke => "Remove Administrator",
            Self::Remove => "Remove Account",
        }
    }
}

fn text_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn device_names(account: &Value) -> Vec<String> {
    account["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|device| text_of(device, "name").to_owned())
        .collect()
}

/// The day and minute of a server timestamp, which is in UTC.
fn time_of(value: &Value, unknown: &str) -> String {
    match value.as_str().and_then(|text| text.get(..16)) {
        Some(text) => format!("{} UTC", text.replace('T', " ")),
        None => unknown.to_owned(),
    }
}

impl Workbench {
    pub(super) fn refresh_account_admin(&mut self, cx: &mut Context<Self>) {
        let bridge = self.runtime_bridge.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge
                        .map_or_else(RuntimeCliBridge::discover, Ok)?
                        .admin_accounts()
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                // An older Host or an unapproved desktop has nothing to manage.
                view.account_devices_ui.admin.list =
                    result.ok().flatten().filter(|list| list["manages"] == true);
                cx.notify();
            });
        })
        .detach();
    }

    fn change_account_admin(&mut self, change: Value, cx: &mut Context<Self>) {
        let bridge = self.runtime_bridge.clone();
        self.account_devices_ui.admin.changing = true;
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge
                        .map_or_else(RuntimeCliBridge::discover, Ok)?
                        .change_admin_account(change)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.account_devices_ui.admin.changing = false;
                if result.is_err() {
                    let message = tr(
                        view.settings_menu_locale,
                        "The account was not changed. Check the password and the list, then try again.",
                    );
                    view.show_toast(ToastTone::Error, message, cx);
                }
                view.refresh_account_admin(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn review_account_change(
        &mut self,
        account: Value,
        change: AccountChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        let password_required = self
            .account_devices_ui
            .admin
            .list
            .as_ref()
            .is_some_and(|list| list["passwordRequired"] == true);
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr(locale, "Your Password"))
        });
        let mut lines = vec![text_of(&account, "email").to_owned()];
        if change == AccountChange::Remove {
            lines.push(
                tr(locale, "This cannot be undone. The account can no longer sign in, and these are lost with it:")
                    .to_string(),
            );
            let names = device_names(&account);
            if names.is_empty() {
                lines.push(tr(locale, "No devices").to_string());
            }
            lines.extend(names);
            lines.push(format!(
                "{}: {}",
                tr(locale, "Saved settings versions"),
                account["settingsRevisions"].as_u64().unwrap_or_default()
            ));
            lines.push(format!(
                "{}: {}",
                tr(locale, "Saved Bot settings versions"),
                account["botsRevisions"].as_u64().unwrap_or_default()
            ));
        }
        let account_id = text_of(&account, "accountId").to_owned();
        let owner = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (owner, password_input, account_id) =
                (owner.clone(), password.clone(), account_id.clone());
            let mut body = div()
                .text_sm()
                .flex()
                .flex_col()
                .gap_2()
                .children(lines.iter().cloned().map(|line| div().child(line)));
            if password_required {
                body = body.child(Input::new(&password).w_full());
            }
            dialog
                .title(tr(locale, change.label()))
                .width(px(460.))
                .description(body)
                .footer(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            native_components::action_button(
                                "account-admin-cancel",
                                tr(locale, "Cancel"),
                                false,
                                false,
                            )
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            native_components::action_button(
                                "account-admin-confirm",
                                tr(locale, change.label()),
                                change != AccountChange::Remove,
                                change == AccountChange::Remove,
                            )
                            .on_click(move |_, window, cx| {
                                let typed = password_input.read(cx).value().to_string();
                                if password_required && typed.is_empty() {
                                    return;
                                }
                                let mut request = json!({
                                    "accountId": account_id,
                                    "action": change.action(),
                                });
                                if password_required {
                                    request["password"] = typed.into();
                                }
                                window.close_dialog(cx);
                                let _ = owner.update(cx, |view, cx| {
                                    view.change_account_admin(request, cx);
                                });
                            }),
                        ),
                )
                .on_ok(|_, _, _| false)
        });
    }

    /// Nothing unless this account manages accounts.
    pub(super) fn render_account_admin(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let locale = self.settings_menu_locale;
        let Some(list) = &self.account_devices_ui.admin.list else {
            return Vec::new();
        };
        let mut rows = vec![div()
            .p_4()
            .flex()
            .child(setting_text(
                tr(locale, "Account Management"),
                tr(
                    locale,
                    "Accounts of your private server. You cannot see what they hold.",
                ),
            ))
            .into_any_element()];
        let accounts = list["accounts"].as_array().into_iter().flatten();
        rows.extend(accounts.map(|account| self.render_admin_account(account, cx)));
        rows
    }

    fn render_admin_account(&self, account: &Value, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let idle = !self.account_devices_ui.admin.changing;
        let admin = account["admin"] == true;
        let current = account["current"] == true;
        let mut marks = Vec::new();
        if admin {
            marks.push(tr(locale, "Administrator").to_string());
        }
        if current {
            marks.push(tr(locale, "This Account").to_string());
        }
        let unknown = tr(locale, "Unknown").to_string();
        let facts = format!(
            "{}: {} · {}: {} · {}: {}",
            tr(locale, "Created"),
            time_of(&account["createdAt"], &unknown),
            tr(locale, "Last sign-in"),
            time_of(&account["lastSignInAt"], &unknown),
            tr(locale, "Devices"),
            device_names(account).len(),
        );
        let text = setting_text(text_of(account, "email").to_owned(), marks.join(" · "))
            .child(setting_note(facts));
        let mut changes = vec![if admin {
            AccountChange::Revoke
        } else {
            AccountChange::Grant
        }];
        if !current {
            changes.push(AccountChange::Remove);
        }
        let id = text_of(account, "accountId").to_owned();
        let buttons = changes.into_iter().map(|change| {
            let reviewed = account.clone();
            native_components::action_button(
                format!("account-admin-{}-{id}", change.action()),
                tr(locale, change.label()),
                false,
                false,
            )
            .disabled(!idle)
            .on_click(cx.listener(move |view, _, window, cx| {
                view.review_account_change(reviewed.clone(), change, window, cx);
            }))
        });
        div()
            .p_4()
            .flex()
            .items_center()
            .gap_4()
            .child(text)
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .children(buttons),
            )
            .into_any_element()
    }
}
