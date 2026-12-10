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
        let status = if !allowed {
            "Online preview checks are disabled or not supported on this platform.".to_owned()
        } else if state.busy {
            "Checking GitHub for completed Native previews…".to_owned()
        } else if state.failed {
            "Could not check GitHub. Retry, or open the release page manually.".to_owned()
        } else {
            match &state.result {
                None => "Check for manually downloadable GPUI previews.".into(),
                Some(CheckResult::NoPreview) => "No completed Windows x64 GPUI preview with a checksum was found among the latest 20 public GitHub releases. Private final-link packages and CI artifacts are separate.".into(),
                Some(CheckResult::Same(release)) => format!("A published preview matches this build version: {}.", release.version),
                Some(CheckResult::Newer(release)) => format!("GPUI preview {} is available for manual download.", release.version),
                Some(CheckResult::Different(release)) => format!("Published GPUI preview: {}. Cannot determine whether this is newer than your build.", release.version),
                Some(CheckResult::Older(release)) => format!("Published GPUI preview {} is older than your installed preview.", release.version),
            }
        };
        let candidate = match &state.result {
            Some(CheckResult::Newer(release) | CheckResult::Different(release)) => Some(release.page.clone()),
            _ => None,
        };
        let mut actions = div().flex().flex_wrap().gap_2()
            .child(native_components::compact_action("native-updates-check",
                if state.busy {"Checking…"} else {"Check for Updates"}, allowed && !state.busy)
                .on_click(cx.listener(|view, _, _, cx| view.check_native_updates(cx))));
        if let Some(page) = candidate {
            actions = actions.child(native_components::compact_action("native-updates-download", "Download Manually", true)
                .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&page))));
        }
        actions = actions
            .child(native_components::compact_action("native-updates-releases", "GitHub Releases", true)
                .on_click(cx.listener(|_, _, _, cx| cx.open_url(native_updates::RELEASES_PAGE))))
            .child(native_components::compact_action("native-updates-previews", "Preview Builds", true)
                .on_click(cx.listener(|_, _, _, cx| cx.open_url(native_updates::PREVIEW_RUNS_PAGE))));
        div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().text_sm().child(tr(self.settings_menu_locale, "Updates")))
            .child(div().text_sm().child(state.installed.label()))
            .child(div().text_xs().text_color(rgb(MUTED)).child(status))
            .child(div().text_xs().text_color(rgb(MUTED)).child("Manual preview downloads only. Verify the published checksum; do not install a Classic package over GPUI."))
            .child(actions)
            .into_any_element()
    }
}
