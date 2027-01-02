//! Status-bar Runtime chip and panel, matching Classic's
//! `RuntimeHostStatusBarControl`.
use alera_gpui_desktop::workbench_toast::ToastTone;
use super::*;
use crate::native_status_bar::StatusBar;
use alera_gpui_desktop::runtime_host_status::{
    build_label, chip_label, chip_tone, version_label, HostStartup, RuntimeHostSnapshot, RuntimeHostStop,
    RuntimeHostTone,
};
use alera_gpui_desktop::visual_tokens::{ACCENT, FAINT};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{hover_card::HoverCard, popover::Popover};

const PANEL_WIDTH: f32 = 240.0;
const PANEL_MAX_HEIGHT: f32 = 360.0;
const STATUS_LABEL_WIDTH: f32 = 116.0;
const REFRESH_INTERVAL: Duration = Duration::from_secs(15);
/// A stopped Host has no control file, so this check spawns no process.
const STOPPED_REFRESH_INTERVAL: Duration = Duration::from_secs(3);
/// One slow answer is no reason to interrupt the user.
const UNCLEAR_CHECKS: u8 = 2;
/// With no Alera window in front, nobody is reading the chip.
const BACKGROUND_REFRESH_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct RuntimeHostUi {
    snapshot: Option<RuntimeHostSnapshot>,
    loading: bool,
    busy: bool,
    pinned: bool,
    hovered: bool,
    action_error: Option<String>,
    last_refresh: Option<Instant>,
    startup: HostStartup,
    starting: bool,
    /// How often the app could not tell whether there is a Host.
    unclear_checks: u8,
    /// The last start failed, so the panel offers another try.
    start_failed: bool,
}

impl RuntimeHostUi {
    /// A start or stop that is under way.
    pub(super) fn is_busy(&self) -> bool {
        self.busy
    }

    /// The panel is on screen, opened by a click or by the pointer.
    pub(super) fn is_open(&self) -> bool {
        self.pinned || self.hovered
    }

    /// For an app the user opened, which needs a Host for nearly everything.
    pub(super) fn starting_the_host() -> Self {
        Self { startup: HostStartup::Wanted, ..Default::default() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RuntimeHostAction {
    Start,
    Stop { force: bool },
    Update { force: bool },
}

impl RuntimeHostAction {
    fn forced(self) -> Self {
        match self {
            Self::Start => Self::Start,
            Self::Stop { .. } => Self::Stop { force: true },
            Self::Update { .. } => Self::Update { force: true },
        }
    }

    /// Runs off the UI thread. `Some` asks the user to confirm a forced stop.
    fn run(self, bridge: &RuntimeCliBridge) -> std::io::Result<Option<String>> {
        let (force, restart) = match self {
            Self::Start => return bridge.start_runtime_host_explicitly().map(|()| None),
            Self::Stop { force } => (force, false),
            Self::Update { force } => (force, true),
        };
        match bridge.stop_runtime_host(force)? {
            RuntimeHostStop::Busy(reason) => Ok(Some(reason)),
            RuntimeHostStop::Stopped if restart => {
                bridge.start_runtime_host_explicitly().map(|()| None)
            }
            RuntimeHostStop::Stopped => Ok(None),
        }
    }
}

fn tone_color(tone: RuntimeHostTone) -> u32 {
    match tone {
        RuntimeHostTone::Success => AGENT_DONE,
        RuntimeHostTone::Warning => AGENT_WAITING,
        RuntimeHostTone::Error => AGENT_BLOCKED,
        RuntimeHostTone::Muted => MUTED,
        RuntimeHostTone::Faint => FAINT,
    }
}

impl StatusBar {
    pub(super) fn refresh_runtime_host_if_due(&mut self, cx: &mut Context<Self>) {
        let stopped = self.runtime_host_ui.snapshot.as_ref()
            .is_some_and(|snapshot| !snapshot.running && snapshot.error.is_none());
        let interval = if stopped || self.runtime_host_ui.startup.waits() {
            STOPPED_REFRESH_INTERVAL
        } else if cx.active_window().is_some() {
            REFRESH_INTERVAL
        } else {
            BACKGROUND_REFRESH_INTERVAL
        };
        if self.runtime_host_ui.last_refresh.is_none_or(|at| at.elapsed() >= interval) {
            self.refresh_runtime_host(cx);
        }
    }

    fn refresh_runtime_host(&mut self, cx: &mut Context<Self>) {
        if self.runtime_host_ui.loading || self.runtime_host_ui.busy {
            return;
        }
        let Some(bridge) = self.runtime_bridge(cx) else {
            self.runtime_host_ui.last_refresh = Some(Instant::now());
            let missing = RuntimeHostSnapshot {
                error: Some("Alera CLI not found".into()),
                ..Default::default()
            };
            if self.runtime_host_ui.snapshot.as_ref() != Some(&missing) {
                self.runtime_host_ui.snapshot = Some(missing);
                cx.notify();
            }
            return;
        };
        self.runtime_host_ui.loading = true;
        let bundled = self.runtime_host_ui.snapshot.as_ref()
            .map(|snapshot| snapshot.bundled.clone())
            .filter(|bundled| !bundled.version.is_empty());
        let previous = self.runtime_host_ui.snapshot.clone();
        if self.runtime_host_ui.pinned || self.runtime_host_ui.hovered {
            cx.notify();
        }
        cx.spawn(async move |owner, cx| {
            let (snapshot, failure) = cx
                .background_spawn(async move {
                    bridge.runtime_host_refresh(bundled, previous.as_ref())
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                if let Some((error_kind, elapsed_ms)) = failure {
                    native_diagnostics::record_error(
                        native_diagnostics::Level::Warning,
                        "runtime.status_refresh_failed",
                        error_kind,
                        elapsed_ms,
                    );
                }
                let quitting = view.workbench.upgrade()
                    .is_some_and(|workbench| workbench.read(cx).runtime_quit_under_way());
                let ui = &mut view.runtime_host_ui;
                ui.loading = false;
                ui.last_refresh = Some(Instant::now());
                let changed = ui.snapshot.as_ref() != Some(&snapshot);
                if snapshot.running && std::mem::take(&mut ui.start_failed) {
                    ui.action_error = None;
                }
                let start = ui.startup.take(&snapshot, quitting);
                // Nothing works without a Host, so do not keep the reason to
                // the panel. Once is enough: the user may close it.
                if ui.startup.waits() && !quitting {
                    ui.unclear_checks = ui.unclear_checks.saturating_add(1);
                    ui.pinned |= ui.unclear_checks == UNCLEAR_CHECKS;
                }
                ui.snapshot = Some(snapshot);
                if changed || ui.pinned || ui.hovered {
                    cx.notify();
                }
                if start {
                    view.start_runtime_host_with_app(cx);
                }
            });
        }).detach();
    }

    /// The failure opens the panel, which has the reason and another try.
    fn start_runtime_host_with_app(&mut self, cx: &mut Context<Self>) {
        let Some(bridge) = self.runtime_bridge(cx).filter(|_| !self.runtime_host_ui.busy)
        else {
            return;
        };
        self.runtime_host_ui.busy = true;
        self.runtime_host_ui.starting = true;
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let started = cx
                .background_spawn(async move { RuntimeHostAction::Start.run(&bridge) })
                .await;
            let _ = owner.update(cx, |view, cx| {
                view.runtime_host_ui.busy = false;
                view.runtime_host_ui.pinned |= started.is_err();
                view.runtime_host_start_finished(started.err(), cx);
                view.refresh_runtime_host(cx);
                cx.notify();
            });
        }).detach();
    }

    fn runtime_host_start_finished(
        &mut self, failure: Option<std::io::Error>, cx: &mut Context<Self>,
    ) {
        self.runtime_host_ui.starting = false;
        self.runtime_host_ui.start_failed = failure.is_some();
        self.runtime_host_ui.action_error = failure.map(|error| error.to_string());
        if !self.runtime_host_ui.start_failed {
            // The Host brings back its tabs, and the saved layout waits for them.
            self.update_workbench(cx, |view, cx| view.refresh_terminals(cx));
        }
    }

    fn run_runtime_host_action(
        &mut self, action: RuntimeHostAction, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if self.runtime_host_ui.busy {
            return;
        }
        let Some(bridge) = self.runtime_bridge(cx) else { return; };
        self.runtime_host_ui.busy = true;
        self.runtime_host_ui.startup = HostStartup::Settled;
        self.runtime_host_ui.starting = action == RuntimeHostAction::Start;
        self.runtime_host_ui.start_failed = false;
        self.runtime_host_ui.action_error = None;
        cx.notify();
        let window_handle = window.window_handle();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move { action.run(&bridge) }).await;
            let confirm = owner.update(cx, |view, cx| {
                view.runtime_host_ui.busy = false;
                if std::mem::take(&mut view.runtime_host_ui.starting) {
                    let failure = result.as_ref().err();
                    let failure = failure.map(|error| std::io::Error::other(error.to_string()));
                    view.runtime_host_start_finished(failure, cx);
                }
                let reason = match result {
                    Ok(reason) => reason,
                    Err(error) => {
                        let error = error.to_string();
                        view.runtime_host_ui.action_error = Some(error.clone());
                        view.update_workbench(cx, move |view, cx| {
                            view.show_toast(ToastTone::Error, error, cx);
                        });
                        None
                    }
                };
                view.refresh_runtime_host(cx);
                cx.notify();
                reason
            }).ok().flatten();
            if let Some(reason) = confirm {
                let _ = window_handle.update(cx, |_, window, cx| {
                    let _ = owner.update(cx, |view, cx| {
                        view.confirm_forced_runtime_stop(action, reason, window, cx);
                    });
                });
            }
        }).detach();
    }

    fn confirm_forced_runtime_stop(
        &mut self, action: RuntimeHostAction, reason: String,
        window: &mut Window, cx: &mut Context<Self>,
    ) {
        self.runtime_host_ui.pinned = false;
        self.runtime_host_ui.hovered = false;
        let owner = cx.entity().downgrade();
        let locale = self.inputs.locale;
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            dialog
                .title(tr(locale, "Force Stop Runtime"))
                .width(px(440.))
                .description(div().min_w_0().flex().flex_col().gap_2()
                    .child(div().text_sm().child(tr_message(locale, &reason)))
                    .child(div().text_sm().text_color(rgb(AGENT_BLOCKED))
                        .child(tr(locale, "Force stop terminates them."))))
                .footer(crate::native_delete_question::question_footer(
                    locale,
                    tr(locale, "Force Stop"),
                    true,
                    std::rc::Rc::new(move |window: &mut Window, cx: &mut gpui::App| {
                    let _ = owner.update(cx, |view, cx| {
                        view.run_runtime_host_action(action.forced(), window, cx);
                    });
                    }),
                ))
                .on_ok(|_, _, _| false)
        });
        cx.notify();
    }

    pub(super) fn render_runtime_host_chip(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let ui = &self.runtime_host_ui;
        let snapshot = ui.snapshot.as_ref();
        let (label, tone) = if ui.starting {
            (tr(self.inputs.locale, "Starting Runtime"), RuntimeHostTone::Muted)
        } else if ui.start_failed {
            (tr(self.inputs.locale, "Runtime Not Started"), RuntimeHostTone::Error)
        } else {
            (tr(self.inputs.locale, &chip_label(snapshot)), chip_tone(snapshot))
        };
        let color = tone_color(tone);
        let trigger = Button::new("runtime-host-chip")
            .ghost().compact().rounded(px(0.0))
            .h(px(STATUS_BAR_HEIGHT)).flex_shrink_0().px(px(8.0)).py_0()
            .border_l_1().border_color(rgb(BORDER))
            .accessibility_label(label.clone())
            .child(
                div().flex().items_center().gap(px(6.0)).whitespace_nowrap()
                    .child(icon(UiIcon::Server, 13.0, color))
                    .child(div().font_family("JetBrains Mono").text_size(px(10.0))
                        .text_color(rgb(color)).child(label)),
            );
        let pinned = ui.pinned;
        let hovered = ui.hovered && !pinned;
        let popup = Popover::new("runtime-host-popover")
            .anchor(gpui::Anchor::BottomRight)
            .offset(px(0.0))
            .open(pinned)
            .trigger(trigger)
            .w(px(PANEL_WIDTH)).p_0().overflow_hidden()
            .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                view.runtime_host_ui.pinned = *open;
                view.runtime_host_ui.hovered = false;
                if *open {
                    view.refresh_runtime_host(cx);
                }
                cx.notify();
            }))
            .when(pinned, |popup| popup.child(self.render_runtime_host_panel(cx)));
        HoverCard::new("runtime-host-hover")
            .anchor(gpui::Anchor::BottomRight)
            .open_delay(Duration::from_millis(300))
            .close_delay(Duration::from_millis(180))
            .trigger(popup)
            .appearance(hovered)
            .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                let next = *open && !view.runtime_host_ui.pinned;
                if view.runtime_host_ui.hovered != next {
                    view.runtime_host_ui.hovered = next;
                    cx.notify();
                }
            }))
            .when(hovered, |card| {
                card.w(px(PANEL_WIDTH)).p_0().child(self.render_runtime_host_panel(cx))
            })
            .into_any_element()
    }

    fn render_runtime_host_panel(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.inputs.locale;
        let ui = &self.runtime_host_ui;
        let fallback = RuntimeHostSnapshot::default();
        let status = ui.snapshot.as_ref().unwrap_or(&fallback);
        let running = status.running;
        let row = |label: &str, value: String, color: u32| {
            div().flex().items_center().gap(px(8.0)).pb(px(4.0))
                .child(div().w(px(STATUS_LABEL_WIDTH)).flex_shrink_0().text_xs()
                    .text_color(rgb(MUTED)).child(tr(locale, label)))
                .child(div().flex_1().min_w_0().truncate().font_family("JetBrains Mono")
                    .text_size(px(11.0)).text_color(rgb(color)).child(value))
        };
        let state = if ui.starting { "Starting" } else if ui.loading { "Checking" } else if running { "Running" } else { "Stopped" };
        let state_color = if running && !ui.loading { AGENT_DONE } else { MUTED };
        let enabled = !ui.busy;
        let action = |id: &'static str, label: &str| {
            Button::new(id).compact().h(px(28.0)).px(px(10.0)).disabled(!enabled)
                .child(div().text_size(px(12.0)).child(tr(locale, label)))
        };
        let error = ui.action_error.clone().or_else(|| status.error.clone());
        div().id("runtime-host-panel")
            .w_full().max_h(px(PANEL_MAX_HEIGHT)).overflow_y_scroll()
            .p(px(12.0)).flex().flex_col().text_color(rgb(TEXT))
            .child(div().pb(px(8.0)).text_sm().font_weight(gpui::FontWeight::MEDIUM)
                .child(tr(locale, "Runtime")))
            .child(row("Status", tr(locale, state), state_color))
            .child(row("Host Version", version_label(status.host_version.as_deref()), MUTED))
            .child(row("Bundled Version", version_label(Some(&status.bundled.version)), MUTED))
            .when(status.has_build_mismatch(), |panel| panel
                .child(row("Host Build", build_label(status.host_commit.as_deref()), MUTED))
                .child(row("Bundled Build", build_label(status.bundled.commit.as_deref()), MUTED)))
            .when(status.persistent, |panel| {
                panel.child(row("Lifecycle", tr(locale, "Persistent"), MUTED))
            })
            .child(row("Sessions", status.active_sessions.to_string(), MUTED))
            .child(row("Agents", status.active_agents.to_string(), MUTED))
            .children(error.map(|error| {
                div().pt(px(4.0)).text_xs().text_color(rgb(AGENT_BLOCKED)).child(tr_message(locale, &error))
            }))
            .child(
                div().pt(px(8.0)).flex().flex_wrap().justify_end().gap(px(8.0))
                    .child(action("runtime-host-refresh", "Refresh").outline()
                        .border_1().border_color(rgb(BORDER_ACTIVE))
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.runtime_host_ui.action_error = None;
                            view.refresh_runtime_host(cx);
                        })))
                    .when(!running, |row| row.child(
                        action("runtime-host-start", if ui.start_failed { "Try Again" } else { "Start" }).bg(rgb(ACCENT)).text_color(rgb(BG))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.run_runtime_host_action(RuntimeHostAction::Start, window, cx);
                            }))))
                    .when(running, |row| row.child(
                        action("runtime-host-stop", "Stop").outline()
                            .border_1().border_color(rgb(BORDER_ACTIVE))
                            // Live work makes Stop destructive before the
                            // forced confirmation ever appears.
                            .when(status.has_live_work(), |button| button
                                .text_color(rgb(AGENT_BLOCKED))
                                .border_color(rgb(AGENT_BLOCKED)))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.run_runtime_host_action(
                                    RuntimeHostAction::Stop { force: false }, window, cx,
                                );
                            }))))
                    .when(status.update_available(), |row| row.child(
                        action("runtime-host-update", "Update Runtime").bg(rgb(ACCENT)).text_color(rgb(BG))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.run_runtime_host_action(
                                    RuntimeHostAction::Update { force: false }, window, cx,
                                );
                            })))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forcing_keeps_the_reviewed_action() {
        assert_eq!(
            RuntimeHostAction::Update { force: false }.forced(),
            RuntimeHostAction::Update { force: true }
        );
        assert_eq!(
            RuntimeHostAction::Stop { force: false }.forced(),
            RuntimeHostAction::Stop { force: true }
        );
    }

    #[test]
    fn chip_uses_the_classic_status_palette() {
        assert_eq!(tone_color(RuntimeHostTone::Success), AGENT_DONE);
        assert_eq!(tone_color(RuntimeHostTone::Warning), AGENT_WAITING);
        assert_eq!(tone_color(RuntimeHostTone::Error), AGENT_BLOCKED);
        assert_eq!(tone_color(RuntimeHostTone::Faint), FAINT);
    }
}
