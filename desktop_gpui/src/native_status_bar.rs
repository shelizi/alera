//! The status bar as a view with its own state. A redraw of the Workbench,
//! such as terminal output or a blinking cursor, reuses what the bar painted.
//!
//! Quotas, resource readings and the Runtime chip belong to the bar. What the
//! rest of the app also uses stays in the Workbench and arrives as
//! `StatusBarInputs`. Each side changes the other only after its own update
//! has ended, because GPUI refuses to enter an entity twice.

use super::*;
use alera_gpui_desktop::agent_quota::{AgentUsageSummary, QuotaSnapshot, REFRESH_INTERVAL_SECS};
use alera_gpui_desktop::native_i18n::UiLocale;
use gpui::WeakEntity;

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
#[path = "native_status_bar_smoke.rs"]
pub(super) mod smoke;

/// After a failed refresh or with a failed reading the quotas are asked for
/// again sooner. The Host answers from what it has.
const FAILED_QUOTA_REFRESH_SECS: u64 = 45;

/// Everything the closed bar shows from the Workbench.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct StatusBarInputs {
    pub(super) locale: UiLocale,
    pub(super) unpinned_quotas: Vec<String>,
    pub(super) branch: String,
    pub(super) branch_busy: bool,
    pub(super) workspace_generation: u64,
    pub(super) keep_alive: KeepAliveChip,
    pub(super) management: ManagementChip,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct KeepAliveChip {
    pub(super) enabled: bool,
    pub(super) active: bool,
    pub(super) ready: bool,
    pub(super) failure: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ManagementChip {
    pub(super) pending: u64,
    pub(super) unread: usize,
    pub(super) open: bool,
}

pub(super) struct StatusBar {
    pub(super) workbench: WeakEntity<Workbench>,
    pub(super) inputs: StatusBarInputs,
    pub(super) runtime_host_ui: native_runtime_host_ui::RuntimeHostUi,
    pub(super) monitor: native_resource_ui::Monitor,
    pub(super) quota_snapshots: Vec<QuotaSnapshot>,
    pub(super) quota_loading: bool,
    pub(super) quota_error: Option<String>,
    pub(super) quota_last_refresh: Instant,
    pub(super) quota_request: u64,
    pub(super) codex_reset: alera_gpui_desktop::agent_quota_codex_reset::CodexResetUse,
    pub(super) quota_enabled_order: Option<Vec<String>>,
    pub(super) quota_popover_open: bool,
    pub(super) quota_popover_account: Option<String>,
    pub(super) quota_hover_target: Option<native_agent_quota_ui::QuotaHoverTarget>,
    pub(super) quota_forecast: native_quota_forecast_ui::QuotaForecastState,
    pub(super) quota_usage_open: bool,
    /// Whether the never set up providers are listed in the overview.
    pub(super) quota_unset_open: bool,
    pub(super) quota_usage_days: u8,
    pub(super) quota_usage_loading: bool,
    pub(super) quota_usage_error: Option<String>,
    pub(super) quota_usage_summary: Option<AgentUsageSummary>,
    pub(super) quota_usage_request: u64,
    pub(super) quota_usage_profiles: alera_gpui_desktop::usage_profiles::UsageProfilePanel,
}

impl StatusBar {
    pub(super) fn has_visible_overlay(&self) -> bool {
        self.shows_panel() || self.quota_usage_open
    }

    pub(super) fn new(workbench: WeakEntity<Workbench>, quiet: bool) -> Self {
        Self {
            workbench,
            inputs: Default::default(),
            // Tests of the input share the desktop of the user.
            runtime_host_ui: if quiet
                || std::env::var_os("ALERA_GPUI_ISOLATED_INPUT_MARKER").is_some()
            {
                Default::default()
            } else {
                native_runtime_host_ui::RuntimeHostUi::starting_the_host()
            },
            monitor: Default::default(),
            quota_snapshots: Vec::new(),
            quota_loading: false,
            quota_error: None,
            codex_reset: Default::default(),
            quota_last_refresh: Instant::now()
                .checked_sub(Duration::from_secs(REFRESH_INTERVAL_SECS))
                .unwrap_or_else(Instant::now),
            quota_request: 0,
            quota_enabled_order: None,
            // Test-only: show a *live Host* overview on launch when the
            // Windows remote mouse cannot reach the small status-bar target.
            // No effect in release.
            quota_popover_open: cfg!(all(feature = "quota-visual-fixture", debug_assertions))
                && std::env::var("ALERA_GPUI_QUOTA_LIVE_PREVIEW_OPEN").as_deref() == Ok("1"),
            quota_popover_account: None,
            quota_hover_target: None,
            quota_forecast: Default::default(),
            quota_usage_open: false,
            quota_unset_open: false,
            quota_usage_days: 7,
            quota_usage_loading: false,
            quota_usage_error: None,
            quota_usage_summary: None,
            quota_usage_request: 0,
            quota_usage_profiles: Default::default(),
        }
    }

    /// Changes the Workbench once the update of the bar has ended.
    pub(super) fn update_workbench(
        &self,
        cx: &mut App,
        change: impl FnOnce(&mut Workbench, &mut Context<Workbench>) + 'static,
    ) {
        let workbench = self.workbench.clone();
        cx.defer(move |cx| {
            let _ = workbench.update(cx, change);
        });
    }

    /// Not for code that runs while the Workbench is being updated.
    pub(super) fn runtime_bridge(&self, cx: &App) -> Option<RuntimeCliBridge> {
        self.workbench.upgrade()?.read(cx).runtime_bridge.clone()
    }

    /// A panel or hover card of the bar is on screen. These also show live
    /// data of the Workbench and times that count down.
    fn shows_panel(&self) -> bool {
        self.quota_popover_open
            || self.quota_hover_target.is_some()
            || self.monitor.is_open()
            || self.runtime_host_ui.is_open()
    }

    fn follow(&mut self, inputs: StatusBarInputs, cx: &mut Context<Self>) {
        if self.inputs != inputs {
            self.inputs = inputs;
            cx.notify();
        }
    }

    fn refresh_agent_quotas_if_due(&mut self, cx: &mut Context<Self>) {
        let failed = self
            .quota_snapshots
            .iter()
            .any(|snapshot| matches!(snapshot.status.as_str(), "error" | "stale"));
        let interval = if self.quota_error.is_some() || failed {
            FAILED_QUOTA_REFRESH_SECS
        } else {
            REFRESH_INTERVAL_SECS
        };
        if !self.quota_loading && self.quota_last_refresh.elapsed() >= Duration::from_secs(interval)
        {
            self.refresh_agent_quotas(false, None, cx);
        }
    }
}

impl Render for StatusBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
        let _render_timer =
            native_render_metrics::timer(native_render_metrics::Cost::StatusBarRender);
        // The branch list shares its state with the branch dialogs, so the
        // Workbench builds this chip.
        let branch = self
            .workbench
            .update(cx, |view, cx| view.render_status_branch_popover(window, cx))
            .ok();
        div()
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .bg(rgb(TOOLBAR))
            .border_t_1()
            .border_color(rgb(BORDER))
            .text_sm()
            .text_color(rgb(MUTED))
            .child(self.render_native_quota_status(window, cx))
            .children(branch)
            .child(self.resource_chip(window, cx))
            .child(self.render_keep_alive_chip(cx))
            .child(self.render_runtime_host_chip(cx))
            .child(self.render_management_entry(cx))
    }
}

impl Workbench {
    /// Keeps the bar in step with the Workbench from here on.
    pub(super) fn follow_with_status_bar(&mut self, cx: &mut Context<Self>) {
        let inputs = self.status_bar_inputs(cx);
        self.status_bar.update(cx, |bar, cx| bar.follow(inputs, cx));
        cx.observe_self(|view, cx| {
            let inputs = view.status_bar_inputs(cx);
            view.status_bar.update(cx, |bar, cx| bar.follow(inputs, cx));
        })
        .detach();
    }

    pub(super) fn render_status_bar(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        // Some of this changes without a notification of the Workbench, such
        // as the open state of the Bots panel. That shows one frame later.
        let inputs = self.status_bar_inputs(cx);
        if self.status_bar.read(cx).inputs != inputs {
            self.with_status_bar(cx, move |bar, cx| bar.follow(inputs, cx));
        }
        let live = self.git_branch_picker_mode == Some(GitGraphBranchPickerMode::StatusSwitch)
            || self.status_bar.read(cx).shows_panel();
        let bar = self.status_bar.clone();
        div()
            .w_full()
            .h(px(STATUS_BAR_HEIGHT))
            .flex_shrink_0()
            .child(if live {
                bar.into_any_element()
            } else {
                bar.cached(gpui::StyleRefinement::default().size_full())
                    .into_any_element()
            })
            .into_any_element()
    }

    pub(super) fn poll_status_bar(&self, cx: &mut Context<Self>) {
        self.with_status_bar(cx, |bar, cx| {
            bar.refresh_agent_quotas_if_due(cx);
            bar.refresh_runtime_host_if_due(cx);
            if bar.quota_surface_visible() {
                cx.notify();
            }
        });
    }

    pub(super) fn refresh_agent_quotas(&self, cx: &mut Context<Self>) {
        self.with_status_bar(cx, |bar, cx| bar.refresh_agent_quotas(false, None, cx));
    }

    pub(super) fn refresh_resources(&self, cx: &mut Context<Self>) {
        self.with_status_bar(cx, |bar, cx| bar.refresh_resources(cx));
    }

    pub(super) fn close_resources(&self, cx: &mut Context<Self>) {
        self.with_status_bar(cx, |bar, cx| bar.close_resources(cx));
    }

    /// Changes the bar once the update of the Workbench has ended.
    fn with_status_bar(
        &self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut StatusBar, &mut Context<StatusBar>) + 'static,
    ) {
        let bar = self.status_bar.clone();
        cx.defer(move |cx| bar.update(cx, change));
    }

    fn status_bar_inputs(&self, cx: &App) -> StatusBarInputs {
        StatusBarInputs {
            locale: self.settings_menu_locale,
            unpinned_quotas: self.quota_unpinned_keys(),
            branch: self.status_branch_label(),
            branch_busy: self.status_branch_busy(),
            workspace_generation: self.workspace_generation,
            keep_alive: self.keep_alive_chip(),
            management: self.management_chip(cx),
        }
    }
}
