//! Devices of the private cloud account: asks once about each new one, and
//! lists them all in the account settings.
use super::*;
use crate::native_settings_row::{divided_rows, setting_note, setting_text};
use alera_gpui_desktop::account_devices_model::{
    AccountDevice, DeviceAction, DeviceQuestions, DeviceReport,
};
use alera_gpui_desktop::workbench_toast::ToastTone;

/// The server does not announce a new device, so this asks as often as Classic.
const REFRESH_EVERY: Duration = Duration::from_secs(15);
/// How soon a question appears after a refresh or once other dialogs closed.
const LOOK_EVERY: Duration = Duration::from_secs(5);

#[derive(Default, PartialEq)]
enum DeviceList {
    #[default]
    Loading,
    /// No private cloud account is in use.
    SignedOut,
    Failed,
    Ready(DeviceReport),
}

#[derive(Default)]
pub(super) struct AccountDevicesUi {
    list: DeviceList,
    questions: DeviceQuestions,
    last_refresh: Option<Instant>,
    refreshing: bool,
    /// Something changed while a refresh was already on its way.
    refresh_again: bool,
    changes: usize,
    pub(super) admin: crate::native_account_admin_ui::AccountAdminUi,
}

pub(super) fn window_shown() -> bool {
    #[cfg(windows)]
    {
        crate::native_tray::main_window_visible()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Lets the next device be asked about once this dialog is gone.
fn question_closed(owner: &gpui::WeakEntity<Workbench>, window: &mut Window, cx: &mut App) {
    let _ = owner.update(cx, |view, _| view.account_devices_ui.questions.closed());
    let owner = owner.clone();
    window.defer(cx, move |window, cx| {
        let _ = owner.update(cx, |view, cx| {
            view.ask_about_new_device(true, window, cx);
        });
    });
}

impl Workbench {
    pub(super) fn start_account_devices_watch(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.observe_window_activation(window, |view, window, cx| {
            if window.is_window_active() {
                view.look_for_new_devices(window, cx);
            }
        })
        .detach();
        let handle = window.window_handle();
        cx.spawn(async move |owner, cx| loop {
            cx.background_executor().timer(LOOK_EVERY).await;
            let open = handle.update(cx, |_, window, cx| {
                owner
                    .update(cx, |view, cx| view.look_for_new_devices(window, cx))
                    .is_ok()
            });
            if !matches!(open, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn look_for_new_devices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !window_shown() {
            return;
        }
        let state = &self.account_devices_ui;
        let due = state
            .last_refresh
            .is_none_or(|last| last.elapsed() >= REFRESH_EVERY);
        if due && !state.refreshing {
            self.refresh_account_devices(cx);
        }
        self.ask_about_new_device(false, window, cx);
    }

    pub(super) fn refresh_account_devices(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.account_devices_ui;
        if state.refreshing {
            state.refresh_again = true;
            return;
        }
        state.refreshing = true;
        state.last_refresh = Some(Instant::now());
        let bridge = self.runtime_bridge.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge
                        .map_or_else(RuntimeCliBridge::discover, Ok)?
                        .account_devices()
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let state = &mut view.account_devices_ui;
                state.refreshing = false;
                let list = match result {
                    Ok(Some(report)) => DeviceList::Ready(DeviceReport::read(&report)),
                    Ok(None) => DeviceList::SignedOut,
                    Err(_) => DeviceList::Failed,
                };
                if state.list != list {
                    state.list = list;
                    cx.notify();
                }
                if std::mem::take(&mut state.refresh_again) {
                    view.refresh_account_devices(cx);
                }
            });
        })
        .detach();
    }

    /// Asks over the workbench or the settings. Another dialog is finished
    /// first, because its owner may close whatever is on top.
    fn ask_about_new_device(
        &mut self,
        after_question: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let covered = window.has_active_dialog(cx);
        let state = &mut self.account_devices_ui;
        if !covered {
            // Also when something else closed the question.
            state.questions.closed();
        } else if !after_question && !self.settings_kit_dialog_open {
            return;
        }
        let DeviceList::Ready(report) = &state.list else {
            return;
        };
        if let Some(device) = state.questions.next(report) {
            self.review_account_device(device, DeviceAction::Approve, true, window, cx);
        }
    }

    /// `unasked` is a question the user did not open.
    fn review_account_device(
        &mut self,
        device: AccountDevice,
        action: DeviceAction,
        unasked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.settings_menu_locale;
        let owner = cx.entity().downgrade();
        let question = action.question();
        let review = device.review(action, locale);
        let later = if unasked { "Later" } else { "Cancel" };
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let paragraphs = review.iter().map(|lines| {
                div()
                    .min_w_0()
                    .children(lines.iter().cloned().map(|line| div().child(line)))
            });
            let (escaped, cancelled, confirmed) = (owner.clone(), owner.clone(), owner.clone());
            let device = device.clone();
            dialog
                .title(tr(locale, question.title))
                .width(px(460.))
                .description(
                    div()
                        .text_sm()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .children(paragraphs),
                )
                .footer(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            native_components::action_button(
                                "account-device-cancel",
                                tr(locale, later),
                                false,
                                false,
                            )
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                if unasked {
                                    question_closed(&cancelled, window, cx);
                                }
                            }),
                        )
                        .child(
                            native_components::action_button(
                                "account-device-confirm",
                                tr(locale, question.confirm),
                                action != DeviceAction::Remove,
                                action == DeviceAction::Remove,
                            )
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                let _ = confirmed.update(cx, |view, cx| {
                                    view.change_account_device(&device, action, cx);
                                });
                                if unasked {
                                    question_closed(&confirmed, window, cx);
                                }
                            }),
                        ),
                )
                // Enter must not decide: the question can appear while the
                // user types into a terminal.
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, window, cx| {
                    if unasked {
                        question_closed(&escaped, window, cx);
                    }
                    true
                })
        });
    }

    fn change_account_device(
        &mut self,
        device: &AccountDevice,
        action: DeviceAction,
        cx: &mut Context<Self>,
    ) {
        let change = device.change(action);
        let bridge = self.runtime_bridge.clone();
        self.account_devices_ui.changes += 1;
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    bridge
                        .map_or_else(RuntimeCliBridge::discover, Ok)?
                        .change_account_device(change)
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.account_devices_ui.changes -= 1;
                if result.is_err() {
                    let message = tr(
                        view.settings_menu_locale,
                        "The device was not changed. Check the list in the account settings and try again.",
                    );
                    view.show_toast(ToastTone::Error, message, cx);
                }
                // An unanswered change may still have been made.
                view.refresh_account_devices(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_account_devices(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let note = |text: &str| {
            div()
                .p_4()
                .child(setting_note(tr(locale, text)))
                .into_any_element()
        };
        let mut rows = vec![div()
            .p_4()
            .flex()
            .child(setting_text(
                tr(locale, "Devices"),
                tr(locale, "The first desktop of an account is approved on its own. Approve every other device here."),
            ))
            .into_any_element()];
        match &self.account_devices_ui.list {
            DeviceList::Loading => rows.push(note("Loading devices.")),
            DeviceList::SignedOut => {
                rows.push(note("Sign in to your private server to see its devices."));
            }
            DeviceList::Failed => {
                rows.push(note("The devices could not be loaded. Alera tries again on its own."));
            }
            DeviceList::Ready(report) if !report.approved => rows.push(
                div()
                    .p_4()
                    .flex()
                    .child(
                        setting_text(
                            tr(locale, "This Desktop Needs Approval"),
                            tr(locale, "Approve it on a desktop that is already approved, or ask the administrator to reset the device approvals."),
                        )
                        .child(setting_note(report.fingerprint.clone())),
                    )
                    .into_any_element(),
            ),
            DeviceList::Ready(report) => rows.extend(
                report
                    .devices()
                    .iter()
                    .map(|device| self.render_account_device(report, device, cx)),
            ),
        }
        rows.extend(self.render_account_admin(cx));
        divided_rows(rows).into_any_element()
    }

    fn render_account_device(
        &self,
        report: &DeviceReport,
        device: &AccountDevice,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let idle = self.account_devices_ui.changes == 0;
        let summary = format!(
            "{} · {}",
            device.platform_name(locale),
            tr(locale, report.state(device))
        );
        let text = setting_text(device.name.clone(), summary)
            .child(setting_note(device.facts(locale).join(" · ")))
            .children(
                device
                    .awaiting_fingerprint()
                    .map(|print| setting_note(print.to_owned())),
            );
        let buttons = report.actions(device).into_iter().map(|action| {
            let reviewed = device.clone();
            native_components::action_button(
                format!("account-device-{}-{}", action.id(), device.id),
                tr(locale, action.question().confirm),
                action == DeviceAction::Approve,
                false,
            )
            .disabled(!idle)
            .on_click(cx.listener(move |view, _, window, cx| {
                view.review_account_device(reviewed.clone(), action, false, window, cx);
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
