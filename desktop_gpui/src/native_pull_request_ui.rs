//! Classic-compatible sidebar PR state and opt-in failure notification.
use super::*;
use alera_gpui_desktop::pull_request_monitor::{self as monitor, Snapshot, Target, State};

#[derive(Default)]
pub(super) struct PullRequestUi {
    observations: Snapshot,
    refreshing: bool,
    saving: bool,
    last_poll: Option<Instant>,
    status: String,
    notification_epoch: u64,
}

impl Workbench {
    fn pull_request_targets(&self) -> Vec<Target> {
        let mut targets = Vec::new();
        for group in &self.project_tree_groups {
            for entry in &group.worktrees {
                if entry.detached || entry.prunable || self.runtime_catalog.as_ref().is_some_and(|catalog| {
                    catalog.workspaces.iter().any(|workspace| workspace.path == entry.path && workspace.is_archived)
                }) { continue; }
                let Some(branch) = entry.branch.as_ref().filter(|branch| !branch.is_empty() && *branch != "HEAD" && branch.len() <= 1024) else { continue; };
                targets.push(Target { root:group.root.clone(), path:entry.path.clone(), branch:branch.clone() });
            }
        }
        targets.sort();
        targets.dedup();
        targets
    }

    pub(super) fn start_pull_request_monitor(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |owner,cx| loop {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            if owner.update(cx, |view,cx| view.refresh_pull_request_monitor(false,cx)).is_err() { break; }
        }).detach();
    }

    fn refresh_pull_request_monitor(&mut self, force: bool, cx: &mut Context<Self>) {
        if self.pull_request_ui.refreshing || self.pull_request_ui.saving
            || self.native_settings_error.is_some() { return; }
        let show = self.native_settings.show_pull_request_status;
        let notify = self.native_settings.pull_request_failure_notifications;
        if !show && !notify { return; }
        #[cfg(windows)]
        if !notify && !crate::native_tray::main_window_visible() { return; }
        let interval = if self.pull_request_ui.observations.values().any(|o| o.summary.as_ref().is_some_and(|s| s.state == State::Running)) {
            Duration::from_secs(30)
        } else { Duration::from_secs(60) };
        if !force && self.pull_request_ui.last_poll.is_some_and(|last| last.elapsed() < interval) { return; }
        let targets = self.pull_request_targets();
        if targets.is_empty() { return; }
        self.pull_request_ui.refreshing = true;
        self.pull_request_ui.last_poll = Some(Instant::now());
        let epoch = self.pull_request_ui.notification_epoch;
        let old = self.pull_request_ui.observations.clone();
        cx.spawn(async move |owner,cx| {
            let result = cx.background_spawn(async move { monitor::refresh(&targets,&old) }).await;
            let _ = owner.update(cx, |view,cx| {
                view.pull_request_ui.refreshing = false;
                let current: std::collections::BTreeSet<_> = view.pull_request_targets().into_iter().collect();
                if view.pull_request_ui.notification_epoch != epoch {
                    view.pull_request_ui.last_poll = None;
                    return;
                }
                if !view.native_settings.show_pull_request_status && !view.native_settings.pull_request_failure_notifications { return; }
                let before = view.pull_request_ui.observations.clone();
                view.pull_request_ui.observations.retain(|_,o| current.contains(&o.target));
                let mut notification_failed = false;
                #[cfg(windows)]
                let mut delivered = std::collections::HashSet::new();
                for (path, observation) in result.updates {
                    if !current.contains(&observation.target) { continue; }
                    #[cfg(windows)]
                    if notify && view.native_settings.pull_request_failure_notifications
                        && !view.pull_request_ui.saving
                        && monitor::new_failure(before.get(&path), &observation) {
                        if let Some(summary) = observation.summary.as_ref() {
                            if delivered.insert((summary.url.clone(),summary.sha.clone()))
                                && view.agent_windows_toast.show_pr_failure(summary).is_err() {
                                notification_failed = true;
                            }
                        }
                    }
                    view.pull_request_ui.observations.insert(path,observation);
                }
                if notification_failed {
                    view.pull_request_ui.status = "Windows did not accept a PR notification.".into();
                } else if result.errors > 0 {
                    view.pull_request_ui.status = "Some GitHub queries failed. Last known status retained; check gh authentication.".into();
                } else if result.repositories == 0 {
                    view.pull_request_ui.status = "No supported GitHub origin remotes.".into();
                    view.pull_request_ui.observations.clear();
                } else {
                    view.pull_request_ui.status = format!("Checked {} GitHub repositories.",result.repositories);
                }
                cx.notify();
            });
        }).detach();
    }

    fn set_pull_request_preference(&mut self, notifications: bool, next: bool, cx: &mut Context<Self>) {
        if self.pull_request_ui.saving || (notifications && !cfg!(windows)) { return; }
        let Some(store) = self.native_settings_store.clone() else { return; };
        let previous = if notifications { self.native_settings.pull_request_failure_notifications } else { self.native_settings.show_pull_request_status };
        self.pull_request_ui.saving = true;
        cx.notify();
        cx.spawn(async move |owner,cx| {
            let result = cx.background_spawn(async move { store.compare_and_set_pr_setting(notifications,previous,next) }).await;
            let _ = owner.update(cx, |view,cx| {
                view.pull_request_ui.saving = false;
                if result.is_ok() {
                    if notifications { view.native_settings.pull_request_failure_notifications = next; }
                    else { view.native_settings.show_pull_request_status = next; }
                    // Establish a new baseline after enabling/disabling either setting.
                    view.pull_request_ui.notification_epoch = view.pull_request_ui.notification_epoch.wrapping_add(1);
                    view.pull_request_ui.observations.clear();
                    view.pull_request_ui.last_poll = None;
                    view.pull_request_ui.status = "Saved.".into();
                    view.refresh_pull_request_monitor(true,cx);
                } else { view.pull_request_ui.status = "Could not save Pull Request setting.".into(); }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_pull_request_setting(&self, notifications: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let enabled = if notifications { self.native_settings.pull_request_failure_notifications } else { self.native_settings.show_pull_request_status };
        let ready = self.native_settings_store.is_some() && !self.pull_request_ui.saving && (!notifications || cfg!(windows));
        let title = if notifications {"Notify When Checks Fail"} else {"Show Pull Request Status"};
        let description = if notifications {
            "Notify on a new failed GitHub PR check state, even while hidden. Windows only; off by default."
        } else { "Show compact GitHub PR and CI status next to each workspace. Requires authenticated gh and a github.com origin." };
        div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().flex().items_center().gap_2()
                .child(div().flex_1().text_sm().child(tr(self.settings_menu_locale,title)))
                .child(native_components::compact_action(if notifications {"pr-notify-toggle"} else {"pr-status-toggle"},if enabled {"On"} else {"Off"},ready)
                    .on_click(cx.listener(move |view,_,_,cx| view.set_pull_request_preference(notifications,!enabled,cx)))))
            .child(div().text_xs().text_color(rgb(MUTED)).child(description))
            .when(!notifications, |row| row
                .child(native_components::compact_action("pr-refresh","Refresh",ready && !self.pull_request_ui.refreshing && (enabled || self.native_settings.pull_request_failure_notifications))
                    .on_click(cx.listener(|view,_,_,cx| view.refresh_pull_request_monitor(true,cx))))
                .child(div().text_xs().text_color(rgb(MUTED)).child(if self.pull_request_ui.refreshing {"Checking PR status…".into()} else {self.pull_request_ui.status.clone()})))
            .into_any_element()
    }

    pub(super) fn render_workspace_pull_request_badge(&self, path: &Path, branch: Option<&str>) -> Option<gpui::AnyElement> {
        if !self.native_settings.show_pull_request_status { return None; }
        let observed = self.pull_request_ui.observations.get(path)?;
        if branch != Some(observed.target.branch.as_str()) { return None; }
        let summary = observed.summary.as_ref()?;
        let color = match summary.state {
            State::Failed => 0xe66b6b,
            State::Running => AGENT_WAITING,
            State::Ready => AGENT_DONE,
            State::Merged => 0xb392f0,
            _ => MUTED,
        };
        let text = format!("#{} {}",summary.number,summary.state.label());
        Some(div().flex_shrink_0().text_xs().text_color(rgb(color)).child(text).into_any_element())
    }
}
