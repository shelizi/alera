//! Restart-only device-local preference. No Host write or live parser change.
use super::*;
use alera_gpui_desktop::ghostty_backend_policy::GhosttyBackendPolicy;
use alera_gpui_desktop::native_i18n::tr;
use alera_gpui_desktop::terminal_engine_preference::{TerminalEnginePreference, TerminalEngineStore};

pub(super) struct TerminalEngineUi {
    store: Option<TerminalEngineStore>,
    saved: Option<TerminalEnginePreference>,
    startup: GhosttyBackendPolicy,
    busy: bool,
    status: &'static str,
}

impl TerminalEngineUi {
    pub(super) fn new(store: Option<TerminalEngineStore>) -> Self {
        let (saved, status) = match store.as_ref().map(TerminalEngineStore::read) {
            Some(Ok(value)) => (Some(value), ""),
            Some(Err(_)) => (None, "Terminal engine setting unreadable; using Alacritty."),
            None => (Some(TerminalEnginePreference::Automatic), "Native settings storage unavailable"),
        };
        let startup = saved.map(GhosttyBackendPolicy::from_preference)
            .unwrap_or(GhosttyBackendPolicy::Alacritty);
        Self { store, saved, startup, busy: false, status }
    }

    pub(super) fn startup_policy(&self) -> GhosttyBackendPolicy {
        self.startup
    }

    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    pub(super) fn smoke_state(&self) -> (Option<TerminalEnginePreference>, GhosttyBackendPolicy, bool, &'static str) {
        (self.saved, self.startup, self.busy, self.status)
    }
}

impl Workbench {
    fn save_terminal_engine_preference(&mut self, next: TerminalEnginePreference, cx: &mut Context<Self>) {
        let ui = &mut self.terminal_engine_ui;
        if ui.busy || (next == TerminalEnginePreference::Ghostty && !GhosttyBackendPolicy::ghostty_available()) {
            return;
        }
        let (Some(expected), Some(store)) = (ui.saved, ui.store.clone()) else { return; };
        if expected == next { return; }
        ui.busy = true;
        ui.status = "Saving terminal engine preference...";
        cx.spawn(async move |owner, cx| {
            let (result, latest) = cx.background_spawn(async move {
                let result = store.compare_and_set(expected, next);
                let latest = store.read().ok();
                (result, latest)
            }).await;
            let _ = owner.update(cx, |view, cx| {
                let ui = &mut view.terminal_engine_ui;
                ui.busy = false;
                ui.saved = latest;
                ui.status = match result {
                    Ok(saved) if latest == Some(saved) => "Terminal engine preference saved.",
                    _ => "Terminal engine preference not confirmed; review the saved choice and retry.",
                };
                // Deliberately do NOT touch startup, TerminalDock, parser,
                // current workspace or Host-owned sessions here.
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub(super) fn render_terminal_engine_setting(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let ui = &self.terminal_engine_ui;
        let locale = self.settings_menu_locale;
        let enabled = !ui.busy && ui.store.is_some() && ui.saved.is_some();
        let next = ui.saved.map(GhosttyBackendPolicy::from_preference);
        div().rounded_lg().bg(rgb(PANEL)).p_3().flex().flex_col().gap_2()
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(TEXT)).child(tr(locale, "Terminal Engine")))
            .child(div().text_xs().text_color(rgb(MUTED))
                .child(tr(locale, "Choose the Native terminal engine for the next app launch.")))
            .child(crate::native_git_compare_viewport::compare_toolbar_row(
                "terminal-engine-setting", &["automatic", "ghostty", "alacritty"],
            ).flex().flex_wrap().gap_2()
                .children(TerminalEnginePreference::ALL.into_iter().enumerate().map(|(index, choice)| {
                    let available = choice != TerminalEnginePreference::Ghostty || GhosttyBackendPolicy::ghostty_available();
                    native_components::choice_button(("terminal-engine-choice", index),
                        tr(locale, choice.label()), ui.saved == Some(choice), enabled && available)
                        .on_click(cx.listener(move |view, _, _, cx| view.save_terminal_engine_preference(choice, cx)))
                })))
            .child(div().text_xs().text_color(rgb(MUTED))
                .child(format!("{}: {}", tr(locale, "Current startup engine"), tr(locale, ui.startup.label()))))
            .when_some(next, |panel, policy| panel.child(div().text_xs().text_color(rgb(MUTED))
                .child(format!("{}: {}", tr(locale, "Next startup engine"), tr(locale, policy.label())))))
            .when(next.is_some_and(|policy| policy != ui.startup), |panel| panel.child(
                div().text_xs().text_color(rgb(TEXT)).child(tr(locale, "Restart Alera Native to apply."))))
            .when(!GhosttyBackendPolicy::ghostty_available(), |panel| panel.child(
                div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Ghostty is unavailable in this build."))))
            .when(GhosttyBackendPolicy::environment_override_active(), |panel| panel.child(
                div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "An environment override takes precedence."))))
            .child(div().text_xs().text_color(rgb(MUTED))
                .child(tr(locale, "Saving does not restart PTYs. Individual Ghostty terminals may fall back to Alacritty.")))
            .when(!ui.status.is_empty(), |panel| panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, ui.status))))
            .into_any_element()
    }
}
