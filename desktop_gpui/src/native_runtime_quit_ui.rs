//! Clean app quit, following Classic's preserve/soft-stop/confirm behavior.
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum QuitStage {
    #[default]
    Idle,
    Checking,
    Busy { instance: String, agents: u64, sessions: u64, jobs: u64, push: u64 },
    Unknown,
    /// Whether the user wants to keep the Host could not be read.
    SettingsUnreadable,
    Stopping,
    Committed,
}

impl QuitStage {
    const fn asks(&self) -> bool {
        matches!(self, Self::Busy { .. } | Self::Unknown | Self::SettingsUnreadable)
    }
}

/// Classic's sentence, naming only what is really active.
fn busy_message(locale: UiLocale, [agents, sessions, jobs, push]: [u64; 4]) -> String {
    let items: Vec<String> = [
        (agents, "{count} open agent(s)"),
        (sessions, "{count} active terminal session(s)"),
        (jobs, "{count} active background job(s)"),
        (push, "{count} active push subscription(s)"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, item)| tr(locale, item).replace("{count}", &count.to_string()))
    .collect();
    let separator = if locale == UiLocale::English { ", " } else { "、" };
    tr(locale, "The runtime has {items}. You can quit and leave the runtime running, or force stop it.")
        .replace("{items}", &items.join(separator))
}

#[derive(Default)]
pub(super) struct RuntimeQuitUi {
    stage: QuitStage,
    saving: bool,
    asking: bool,
    status: String,
}

impl Workbench {
    pub(super) fn change_runtime_quit_setting(&mut self, next: bool, cx: &mut Context<Self>) {
        if self.runtime_quit.saving || self.runtime_quit.stage != QuitStage::Idle { return; }
        let Some(store) = self.native_settings_store.clone() else { return; };
        let previous = self.native_settings.keep_runtime_open_on_quit;
        self.runtime_quit.saving = true;
        self.runtime_quit.status.clear();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                store.compare_and_set_keep_runtime_open(previous, next)
            }).await;
            let _ = owner.update(cx, |view, cx| {
                view.runtime_quit.saving = false;
                match result {
                    Ok(()) => {
                        view.native_settings.keep_runtime_open_on_quit = next;
                        view.runtime_quit.status.clear();
                    }
                    Err(error) => view.runtime_quit.status = format!("Not saved: {error}"),
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_runtime_quit_setting(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let enabled = self.native_settings.keep_runtime_open_on_quit;
        let ready = self.native_settings_store.is_some() && !self.runtime_quit.saving
            && self.runtime_quit.stage == QuitStage::Idle;
        let locale = self.settings_menu_locale;
        native_settings_row::setting_switch_row(
            "keep-runtime-open-toggle",
            tr(locale, "Keep Runtime Open When App Quits"),
            tr(locale, "Leave the app-launched sidecar running after a clean quit. Persistent CLI runtimes are never stopped by quitting, and unexpected exits always leave the host up."),
            enabled,
            ready,
            cx.listener(|view, next: &bool, _, cx| {
                if view.settings_section.as_deref() == Some("application") {
                    view.change_runtime_quit_setting(*next, cx);
                }
            }),
        )
        .when(!self.runtime_quit.status.is_empty(), |row| {
            row.child(native_settings_row::setting_note(native_settings_row::setting_status(locale, &self.runtime_quit.status)))
        })
        .into_any_element()
    }

    pub(super) fn runtime_quit_under_way(&self) -> bool {
        self.runtime_quit.stage != QuitStage::Idle
    }

    fn commit_runtime_quit(&mut self, cx: &mut Context<Self>) {
        self.runtime_quit.stage = QuitStage::Committed;
        #[cfg(windows)]
        crate::native_tray::shutdown();
        cx.quit();
    }

    fn cancel_runtime_quit(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.runtime_quit.stage.asks() {
            return self.runtime_quit.stage == QuitStage::Idle;
        }
        self.runtime_quit.stage = QuitStage::Idle;
        self.runtime_quit.asking = false;
        #[cfg(windows)]
        crate::native_tray::cancel_explicit_quit();
        cx.notify();
        true
    }

    pub(super) fn request_runtime_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.runtime_quit.stage == QuitStage::Committed { return true; }
        if self.runtime_quit.stage != QuitStage::Idle { return false; }
        // An unknown preference must neither leave the Host behind nor stop it
        // without asking.
        if self.native_settings_error.is_some() || self.runtime_quit.saving {
            let host_may_run = self.runtime_bridge.clone().or_else(|| RuntimeCliBridge::discover().ok())
                .is_none_or(|bridge| bridge.has_runtime_control_file());
            if host_may_run {
                self.runtime_quit.stage = QuitStage::SettingsUnreadable;
                self.ask_about_runtime_quit(window, cx);
                return false;
            }
        } else if self.native_settings.keep_runtime_open_on_quit {
            self.commit_runtime_quit(cx);
            return true;
        }
        self.runtime_quit.stage = QuitStage::Checking;
        self.run_runtime_quit(None, window, cx);
        false
    }

    /// Like Classic, the window stays as it is until there is a question.
    fn ask_about_runtime_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(windows)]
        crate::native_tray::show_for_question();
        #[cfg(not(windows))]
        window.activate_window();
        if std::mem::replace(&mut self.runtime_quit.asking, true) { return; }
        let owner = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let (title, content) = owner.upgrade().map(|entity| {
                entity.update(cx, |view, cx| {
                    let title = match view.runtime_quit.stage {
                        QuitStage::Busy { .. } => "Runtime Still Has Work",
                        _ => "Quit Alera",
                    };
                    (tr(view.settings_menu_locale, title), view.render_runtime_quit_dialog(cx))
                })
            }).unwrap_or_else(|| (String::new(), div().into_any_element()));
            let cancel = owner.clone();
            dialog.title(title).w(px(440.)).centered()
                .close_button(false).overlay_closable(false)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, _, cx| cancel.update(cx, |view, cx| view.cancel_runtime_quit(cx)).unwrap_or(true))
                .child(content)
        });
    }

    fn run_runtime_quit(&mut self, force: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(instance) = force.as_ref() {
            if !matches!(&self.runtime_quit.stage, QuitStage::Busy { instance: reviewed, .. } if reviewed == instance) {
                return;
            }
            self.runtime_quit.stage = QuitStage::Stopping;
        } else if self.runtime_quit.stage != QuitStage::Checking { return; }
        let Some(bridge) = self.runtime_bridge.clone().or_else(|| RuntimeCliBridge::discover().ok()) else {
            self.runtime_quit.stage = QuitStage::Unknown;
            self.ask_about_runtime_quit(window, cx);
            cx.notify();
            return;
        };
        let forced = force.is_some();
        cx.notify();
        cx.spawn_in(window, async move |owner, cx| {
            // A Host that is just being started or restarted would come up after
            // the check and outlive the app.
            while owner.read_with(cx, |view, cx| view.status_bar.read(cx).runtime_host_ui.is_busy()).unwrap_or(false) {
                cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
            }
            let result = cx.background_spawn(async move { bridge.prepare_runtime_quit(force.as_deref()) }).await;
            let _ = owner.update_in(cx, |view, window, cx| {
                if !matches!(view.runtime_quit.stage, QuitStage::Checking | QuitStage::Stopping) { return; }
                let next = match result {
                    Ok(value) => match value["status"].as_str() {
                        Some("notRunning" | "leftOpen" | "stopped") => {
                            view.commit_runtime_quit(cx);
                            return;
                        }
                        Some("busy") if !forced => QuitStage::Busy {
                            instance: value["instance"].as_str().unwrap_or_default().to_owned(),
                            agents: value["agents"].as_u64().unwrap_or_default(),
                            sessions: value["sessions"].as_u64().unwrap_or_default(),
                            jobs: value["jobs"].as_u64().unwrap_or_default(),
                            push: value["push"].as_u64().unwrap_or_default(),
                        },
                        _ => QuitStage::Unknown,
                    },
                    Err(_) => QuitStage::Unknown,
                };
                view.runtime_quit.stage = next;
                view.ask_about_runtime_quit(window, cx);
                cx.notify();
            });
        }).detach();
    }

    fn render_runtime_quit_dialog(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let detail = match &self.runtime_quit.stage {
            QuitStage::Checking => tr(locale, "Checking the existing Runtime Host…"),
            QuitStage::Stopping => tr(locale, "Stopping the confirmed Runtime Host…"),
            QuitStage::Busy { agents, sessions, jobs, push, .. } =>
                busy_message(locale, [*agents, *sessions, *jobs, *push]),
            QuitStage::Unknown => tr(locale, "The Runtime shutdown outcome could not be confirmed. You may quit without issuing another shutdown, or cancel."),
            QuitStage::SettingsUnreadable => tr(locale, "The setting for keeping the runtime open could not be read. Choose what happens to the runtime."),
            _ => tr(locale, "Closing Alera…"),
        };
        let stop = match &self.runtime_quit.stage {
            QuitStage::Busy { instance, .. } => Some(("Force Stop And Quit", Some(instance.clone()))),
            QuitStage::SettingsUnreadable => Some(("Stop Runtime And Quit", None)),
            _ => None,
        };
        div().flex().flex_col().gap_5()
            .child(div().text_sm().text_color(rgb(MUTED)).child(detail))
            .when(self.runtime_quit.stage.asks(), |panel| panel.child(
                div().flex().flex_col().gap_2()
                    .children(stop.map(|(label, instance)| {
                        native_components::action_button("quit-stop-runtime", tr(locale, label), false, true)
                            .w_full()
                            .on_click(cx.listener(move |view, _, window, cx| {
                                if instance.is_none() {
                                    if view.runtime_quit.stage != QuitStage::SettingsUnreadable { return; }
                                    view.runtime_quit.stage = QuitStage::Checking;
                                }
                                view.run_runtime_quit(instance.clone(), window, cx);
                            }))
                    }))
                    .child(div().flex().gap_2()
                        .child(native_components::action_button("quit-cancel", tr(locale, "Cancel"), false, false)
                            .on_click(cx.listener(|view, _, window, cx| {
                                if view.cancel_runtime_quit(cx) { window.close_dialog(cx); }
                            })))
                        .child(native_components::action_button("quit-leave-runtime", tr(locale, "Quit And Leave Runtime Open"), true, false)
                            .flex_1()
                            .on_click(cx.listener(|view, _, _, cx| {
                                if view.runtime_quit.stage.asks() { view.commit_runtime_quit(cx); }
                            }))))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quit_question_names_only_active_work_in_every_language() {
        assert_eq!(
            busy_message(UiLocale::English, [2, 0, 1, 0]),
            "The runtime has 2 open agent(s), 1 active background job(s). You can quit and leave the runtime running, or force stop it.",
        );
        let shown = busy_message(UiLocale::TraditionalChinese, [2, 3, 0, 0]);
        assert!(shown.contains("2 個") && shown.contains("3 個") && !shown.contains("背景工作"), "{shown}");
        for locale in [UiLocale::TraditionalChinese, UiLocale::SimplifiedChinese, UiLocale::Japanese] {
            assert!(!busy_message(locale, [1, 1, 1, 1]).contains("active"));
        }
    }
}
