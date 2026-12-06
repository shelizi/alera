//! Clean app quit, following Classic's preserve/soft-stop/confirm behavior.
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum QuitStage {
    #[default]
    Idle,
    Checking,
    Busy { instance: String, agents: u64, sessions: u64, jobs: u64, push: u64 },
    Unknown,
    Stopping,
    Committed,
}

#[derive(Default)]
pub(super) struct RuntimeQuitUi {
    stage: QuitStage,
    saving: bool,
    status: String,
}

impl Workbench {
    fn change_runtime_quit_setting(&mut self, next: bool, cx: &mut Context<Self>) {
        if self.runtime_quit.saving || self.runtime_quit.stage != QuitStage::Idle { return; }
        let Some(store) = self.native_settings_store.clone() else { return; };
        let previous = self.native_settings.keep_runtime_open_on_quit;
        self.runtime_quit.saving = true;
        self.runtime_quit.status = "Saving…".into();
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
                        view.runtime_quit.status = "Saved.".into();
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
        div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().flex().items_center().gap_2()
                .child(div().flex_1().text_sm().child(tr(self.settings_menu_locale, "Keep Runtime Open When App Quits")))
                .child(native_components::compact_action("keep-runtime-open-toggle", if enabled { "On" } else { "Off" }, ready)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view.settings_section.as_deref() == Some("application") {
                            view.change_runtime_quit_setting(!enabled, cx);
                        }
                    }))))
            .child(div().text_xs().text_color(rgb(MUTED)).child("Leave the app-launched sidecar running after a clean quit. Persistent CLI runtimes and unexpected exits always leave the host up."))
            .when(!self.runtime_quit.status.is_empty(), |row| row.child(div().text_xs().text_color(rgb(MUTED)).child(self.runtime_quit.status.clone())))
            .into_any_element()
    }

    fn commit_runtime_quit(&mut self, cx: &mut Context<Self>) {
        self.runtime_quit.stage = QuitStage::Committed;
        #[cfg(windows)]
        crate::native_tray::shutdown();
        cx.quit();
    }

    fn cancel_runtime_quit(&mut self, cx: &mut Context<Self>) -> bool {
        if !matches!(self.runtime_quit.stage, QuitStage::Busy { .. } | QuitStage::Unknown) {
            return self.runtime_quit.stage == QuitStage::Idle;
        }
        self.runtime_quit.stage = QuitStage::Idle;
        #[cfg(windows)]
        crate::native_tray::cancel_explicit_quit();
        cx.notify();
        true
    }

    pub(super) fn request_runtime_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.runtime_quit.stage == QuitStage::Committed { return true; }
        if self.runtime_quit.stage != QuitStage::Idle { return false; }
        // A failed or pending settings write must never opt into shutdown.
        if self.native_settings.keep_runtime_open_on_quit || self.runtime_quit.saving
            || self.native_settings_error.is_some()
        {
            self.commit_runtime_quit(cx);
            return true;
        }
        self.runtime_quit.stage = QuitStage::Checking;
        let owner = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let content = owner.upgrade().map(|entity| {
                entity.update(cx, |view, cx| view.render_runtime_quit_dialog(cx))
            }).unwrap_or_else(|| div().into_any_element());
            let cancel = owner.clone();
            dialog.title("Quit Alera").w(px(480.)).centered()
                .close_button(false).overlay_closable(false)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, _, cx| cancel.update(cx, |view, cx| view.cancel_runtime_quit(cx)).unwrap_or(true))
                .child(content)
        });
        self.run_runtime_quit(None, cx);
        false
    }

    fn run_runtime_quit(&mut self, force: Option<String>, cx: &mut Context<Self>) {
        if let Some(instance) = force.as_ref() {
            if !matches!(&self.runtime_quit.stage, QuitStage::Busy { instance: reviewed, .. } if reviewed == instance) {
                return;
            }
            self.runtime_quit.stage = QuitStage::Stopping;
        } else if self.runtime_quit.stage != QuitStage::Checking { return; }
        let Some(bridge) = self.runtime_bridge.clone().or_else(|| RuntimeCliBridge::discover().ok()) else {
            self.runtime_quit.stage = QuitStage::Unknown;
            cx.notify();
            return;
        };
        let forced = force.is_some();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move { bridge.prepare_runtime_quit(force.as_deref()) }).await;
            let _ = owner.update(cx, |view, cx| {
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
                cx.notify();
            });
        }).detach();
    }

    fn render_runtime_quit_dialog(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let mut panel = div().flex().flex_col().gap_3();
        let detail = match &self.runtime_quit.stage {
            QuitStage::Checking => "Checking the existing Runtime Host…".to_owned(),
            QuitStage::Stopping => "Stopping the confirmed Runtime Host…".to_owned(),
            QuitStage::Busy { agents, sessions, jobs, push, .. } =>
                format!("Runtime still has work: {agents} agent(s), {sessions} terminal session(s), {jobs} background job(s), {push} push subscription(s). Force stop ends active work."),
            QuitStage::Unknown => "The Runtime shutdown outcome could not be confirmed. You may quit without issuing another shutdown, or cancel.".to_owned(),
            _ => "Closing Alera…".to_owned(),
        };
        panel = panel.child(div().text_sm().child(detail));
        if matches!(self.runtime_quit.stage, QuitStage::Busy { .. } | QuitStage::Unknown) {
            panel = panel.child(native_components::compact_action("quit-leave-runtime", "Quit and leave Runtime open", true)
                .on_click(cx.listener(|view, _, _, cx| {
                    if matches!(view.runtime_quit.stage, QuitStage::Busy { .. } | QuitStage::Unknown) {
                        view.commit_runtime_quit(cx);
                    }
                })));
            if let QuitStage::Busy { instance, .. } = &self.runtime_quit.stage {
                let reviewed = instance.clone();
                panel = panel.child(native_components::compact_action("quit-force-runtime", "Force stop and quit", true)
                    .on_click(cx.listener(move |view, _, _, cx| view.run_runtime_quit(Some(reviewed.clone()), cx))));
            }
            panel = panel.child(native_components::compact_action("quit-cancel", "Cancel", true)
                .on_click(cx.listener(|view, _, window, cx| {
                    if view.cancel_runtime_quit(cx) { window.close_dialog(cx); }
                })));
        }
        panel.into_any_element()
    }
}
