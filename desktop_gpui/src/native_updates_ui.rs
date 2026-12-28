//! Manual update discovery is separate from the Classic signed installer.
use super::*;
use alera_gpui_desktop::native_updates::{self, CheckResult, InstalledBuild};

pub(super) struct NativeUpdatesUi {
    installed: InstalledBuild,
    busy: bool,
    result: Option<CheckResult>,
    failed: bool,
}

impl Default for NativeUpdatesUi {
    fn default() -> Self {
        Self { installed: native_updates::installed_build(), busy: false, result: None, failed: false }
    }
}

impl Workbench {
    fn check_native_updates(&mut self, cx: &mut Context<Self>) {
        if self.native_updates_ui.busy || native_updates::network_disabled() || !native_updates::supported() {
            return;
        }
        self.native_updates_ui.busy = true;
        self.native_updates_ui.result = None;
        self.native_updates_ui.failed = false;
        let installed = self.native_updates_ui.installed.clone();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move { native_updates::check(&installed) }).await;
            let _ = owner.update(cx, |view, cx| {
                view.native_updates_ui.busy = false;
                match result {
                    Ok(result) => view.native_updates_ui.result = Some(result),
                    Err(_) => view.native_updates_ui.failed = true,
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_native_updates(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let state = &self.native_updates_ui;
        let allowed = native_updates::supported() && !native_updates::network_disabled();
        let locale = self.settings_menu_locale;
        let status = if !allowed {
            tr(locale, "Update checks are not available on this device.").to_string()
        } else if state.busy {
            tr(locale, "Checking for updates...").to_string()
        } else if state.failed {
            tr(locale, "Could not check for updates. Try again, or open GitHub Releases.").to_string()
        } else {
            match &state.result {
                None => tr(locale, "Check releases for this platform.").to_string(),
                Some(CheckResult::NoPreview) => tr(locale, "No release for this platform was found.").to_string(),
                Some(CheckResult::Same(_) | CheckResult::Older(_)) => tr(locale, "Alera is up to date.").to_string(),
                Some(CheckResult::Newer(release)) => format!("{} {}", tr(locale, "Update available:"), release.version),
                Some(CheckResult::Different(release)) => format!("{} {}", tr(locale, "Latest published version:"), release.version),
            }
        };
        let candidate = match &state.result {
            Some(CheckResult::Newer(release) | CheckResult::Different(release)) => Some(release.page.clone()),
            _ => None,
        };
        let mut actions = div().flex().items_center().gap_2();
        if let Some(page) = candidate {
            actions = actions.child(native_components::action_button("native-updates-download", tr(locale, "Download"), true, false)
                .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&page))));
        }
        actions = actions.child(native_components::action_button("native-updates-check",
            tr(locale, if state.busy {"Checking..."} else {"Check for Updates"}), false, false)
            .disabled(!allowed || state.busy)
            .on_click(cx.listener(|view, _, _, cx| view.check_native_updates(cx))));
        native_settings_row::setting_row(tr(locale, "Updates"), status, native_settings_row::WIDE_CONTROL_WIDTH, actions)
            .child(div().flex().items_center().gap_2()
                .child(native_settings_row::setting_note(tr_message(locale, &state.installed.label())).flex_1())
                .child(native_components::compact_action("native-updates-releases", tr(locale, "GitHub Releases"), true)
                    .on_click(cx.listener(|_, _, _, cx| cx.open_url(native_updates::RELEASES_PAGE))))
                .child(native_components::compact_action("native-updates-previews", tr(locale, "Preview Builds"), true)
                    .on_click(cx.listener(|_, _, _, cx| cx.open_url(native_updates::PREVIEW_RUNS_PAGE)))))
            .into_any_element()
    }
}
