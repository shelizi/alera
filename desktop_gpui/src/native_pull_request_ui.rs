//! Classic-compatible sidebar PR state and opt-in failure notification.
use super::*;
use alera_gpui_desktop::pull_request_monitor::{
    self as monitor, CheckGroup, PullRequestComment, PullRequestDetails, PullRequestFilter,
    PullRequestListItem, Snapshot, State, Target,
};
use std::collections::BTreeSet;

#[path = "native_pull_request_detail_ui.rs"]
mod detail_ui;
#[path = "native_pull_request_comments_ui.rs"]
mod comments_ui;
#[path = "native_pull_request_create_ui.rs"]
mod create_ui;

fn pr_state_color(state: State) -> u32 {
    match state {
        State::Failed => 0xe66b6b,
        State::Running => AGENT_WAITING,
        State::Ready => AGENT_DONE,
        State::Merged => 0xb392f0,
        _ => MUTED,
    }
}

#[derive(Default)]
pub(super) struct PullRequestUi {
    observations: Snapshot,
    refreshing: bool,
    saving: bool,
    last_poll: Option<Instant>,
    status: String,
    notification_epoch: u64,
    list_filter: PullRequestFilter,
    list_loading: bool,
    list_generation: u64,
    list_request: u64,
    list_repo: Option<String>,
    list_items: Vec<PullRequestListItem>,
    list_error: Option<String>,
    list_loaded: bool,
    list_query_input: Option<Entity<QuickOpenInput>>,
    selected_number: Option<u64>,
    detail_loading: bool,
    detail_request: u64,
    detail: Option<PullRequestDetails>,
    detail_error: Option<String>,
    collapsed_check_groups: BTreeSet<CheckGroup>,
    comments_loading: bool,
    comments_request: u64,
    comments: Vec<PullRequestComment>,
    comments_error: Option<String>,
    comments_loaded: bool,
    action_busy: bool,
    action_request: u64,
    action_error: Option<String>,
    comment_composing: bool,
    comment_input: Option<Entity<QuickOpenInput>>,
    editing: bool,
    edit_title_input: Option<Entity<QuickOpenInput>>,
    edit_base_input: Option<Entity<QuickOpenInput>>,
    create_open: bool,
    create_draft: bool,
    create_title_input: Option<Entity<QuickOpenInput>>,
    create_base_input: Option<Entity<QuickOpenInput>>,
    create_body_input: Option<Entity<QuickOpenInput>>,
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
        let color = pr_state_color(summary.state);
        let text = format!("#{} {}",summary.number,summary.state.label());
        Some(div().flex_shrink_0().text_xs().text_color(rgb(color)).child(text).into_any_element())
    }

    fn reset_pull_request_list_for_workspace(&mut self) {
        if self.pull_request_ui.list_generation != self.workspace_generation {
            self.pull_request_ui.list_generation = self.workspace_generation;
            self.pull_request_ui.list_request = self.pull_request_ui.list_request.wrapping_add(1);
            self.pull_request_ui.list_loading = false;
            self.pull_request_ui.list_repo = None;
            self.pull_request_ui.list_items.clear();
            self.pull_request_ui.list_error = None;
            self.pull_request_ui.list_loaded = false;
            self.pull_request_ui.list_query_input = None;
            self.pull_request_ui.selected_number = None;
            self.pull_request_ui.detail_loading = false;
            self.pull_request_ui.detail_request =
                self.pull_request_ui.detail_request.wrapping_add(1);
            self.pull_request_ui.detail = None;
            self.pull_request_ui.detail_error = None;
            self.pull_request_ui.collapsed_check_groups.clear();
            self.pull_request_ui.comments_loading = false;
            self.pull_request_ui.comments_request =
                self.pull_request_ui.comments_request.wrapping_add(1);
            self.pull_request_ui.comments.clear();
            self.pull_request_ui.comments_error = None;
            self.pull_request_ui.comments_loaded = false;
            self.pull_request_ui.action_busy = false;
            self.pull_request_ui.action_request =
                self.pull_request_ui.action_request.wrapping_add(1);
            self.pull_request_ui.action_error = None;
            self.pull_request_ui.comment_composing = false;
            self.pull_request_ui.comment_input = None;
            self.pull_request_ui.editing = false;
            self.pull_request_ui.edit_title_input = None;
            self.pull_request_ui.edit_base_input = None;
            self.pull_request_ui.create_open = false;
            self.pull_request_ui.create_title_input = None;
            self.pull_request_ui.create_base_input = None;
            self.pull_request_ui.create_body_input = None;
        }
    }

    fn set_pull_request_filter(&mut self, next: PullRequestFilter, cx: &mut Context<Self>) {
        self.reset_pull_request_list_for_workspace();
        if self.pull_request_ui.list_filter == next && self.pull_request_ui.list_loaded {
            return;
        }
        self.pull_request_ui.list_filter = next;
        self.refresh_pull_request_list(true, cx);
    }

    pub(super) fn refresh_pull_request_list(&mut self, force: bool, cx: &mut Context<Self>) {
        self.reset_pull_request_list_for_workspace();
        if !force && (self.pull_request_ui.list_loading || self.pull_request_ui.list_loaded) {
            return;
        }
        let generation = self.workspace_generation;
        let filter = self.pull_request_ui.list_filter;
        let root = self.model.root().to_path_buf();
        self.pull_request_ui.list_request = self.pull_request_ui.list_request.wrapping_add(1);
        let request = self.pull_request_ui.list_request;
        self.pull_request_ui.list_loading = true;
        self.pull_request_ui.list_error = None;
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move { monitor::list_pull_requests(&root, filter) })
                .await;
            let _ = owner.update(cx, |view, cx| {
                if view.workspace_generation != generation
                    || view.pull_request_ui.list_request != request
                {
                    return;
                }
                view.pull_request_ui.list_loading = false;
                view.pull_request_ui.list_loaded = true;
                match result {
                    Ok(snapshot) => {
                        view.pull_request_ui.list_repo = Some(snapshot.repository);
                        view.pull_request_ui.list_items = snapshot.items;
                        view.pull_request_ui.list_error = None;
                    }
                    Err(error) => {
                        view.pull_request_ui.list_items.clear();
                        view.pull_request_ui.list_error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn current_git_branch(&self) -> Option<&str> {
        self.git_snapshot
            .as_ref()
            .filter(|_| self.git_scope().is_none())
            .map(|snapshot| snapshot.branch.as_str())
            .filter(|name| !name.is_empty() && *name != "HEAD")
            .or_else(|| {
                let branch = self.model.branch();
                (!branch.is_empty() && branch != "HEAD" && branch != "No Git repository")
                    .then_some(branch)
            })
    }

    fn ensure_pull_request_query_input(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Entity<QuickOpenInput> {
        if let Some(existing) = &self.pull_request_ui.list_query_input {
            return existing.clone();
        }
        let placeholder = tr(self.settings_menu_locale, "Filter pull requests...");
        let input = cx.new(|cx| QuickOpenInput::with_placeholder(placeholder, cx));
        cx.observe(&input, |_: &mut Workbench, _, cx| cx.notify())
            .detach();
        self.pull_request_ui.list_query_input = Some(input.clone());
        input
    }

    pub(super) fn render_pull_request_panel(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        self.reset_pull_request_list_for_workspace();
        if self.pull_request_ui.create_open {
            return self.render_pull_request_create_panel(cx);
        }
        if self.pull_request_ui.selected_number.is_some() {
            return self.render_pull_request_detail_panel(cx);
        }
        let locale = self.settings_menu_locale;
        let query_input = self.ensure_pull_request_query_input(cx);
        let query = query_input.read(cx).query().to_owned();
        let current_branch = self.current_git_branch().map(str::to_owned);
        let filter = self.pull_request_ui.list_filter;
        let loading = self.pull_request_ui.list_loading;
        let loaded = self.pull_request_ui.list_loaded;
        let repo = self.pull_request_ui.list_repo.clone();
        let error = self.pull_request_ui.list_error.clone();
        let items = self.pull_request_ui.list_items.clone();
        let filtered_items: Vec<(PullRequestListItem, bool)> =
            monitor::filter_and_sort_pull_requests(&items, &query, current_branch.as_deref())
                .into_iter()
                .map(|(item, is_current)| (item.clone(), is_current))
                .collect();
        let has_query_empty = !loading
            && loaded
            && !items.is_empty()
            && filtered_items.is_empty()
            && error.is_none();
        let browser_url = self.review_browser_url.clone();
        let browser_error = self.review_browser_error.clone();
        div()
            .id("right-pr-browser-panel")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .min_w_0()
            .overflow_hidden()
            .child(
                div()
                    .h(px(SECTION_HEADER_HEIGHT))
                    .px_2()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_shrink_0()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(tr(locale, "Pull Requests").to_uppercase()),
                    )
                    .child(
                        icon_button(
                            "pr-header-create",
                            UiIcon::Add,
                            tr(locale, "Create Pull Request"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_pull_request_create_panel(window, cx);
                        })),
                    )
                    .when(browser_url.is_some(), |header| {
                        header.child(
                            icon_button(
                                "pr-header-open-browser",
                                UiIcon::PanelRight,
                                tr(locale, "Open Pull Requests in browser"),
                                false,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_pull_requests_in_browser(cx);
                            })),
                        )
                    })
                    .child(
                        icon_button(
                            "pr-refresh-remote",
                            UiIcon::Refresh,
                            tr(locale, "Refresh"),
                            loading,
                        )
                        .disabled(loading)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh_review_browser_url();
                            this.refresh_pull_request_list(true, cx);
                        })),
                    ),
            )
            .child(
                div()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_shrink_0()
                    .children(PullRequestFilter::ALL.into_iter().map(|option| {
                        native_components::choice_button(
                            match option {
                                PullRequestFilter::Open => "pr-filter-open",
                                PullRequestFilter::Closed => "pr-filter-closed",
                                PullRequestFilter::All => "pr-filter-all",
                            },
                            tr(locale, option.label()),
                            filter == option,
                            !loading,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_pull_request_filter(option, cx);
                        }))
                    })),
            )
            .child(
                div()
                    .id("pr-list-search")
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .flex_shrink_0()
                    .child(query_input),
            )
            .when_some(repo, |panel, repo| {
                panel.child(
                    div()
                        .px_3()
                        .py_1()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .truncate()
                        .flex_shrink_0()
                        .child(repo),
                )
            })
            .child(
                div()
                    .id("pr-list-scroll")
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .when(loading, |body| {
                        body.child(
                            div()
                                .px_3()
                                .py_3()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(tr(locale, "Loading pull requests...")),
                        )
                    })
                    .when_some(error, |body, message| {
                        body.child(
                            div()
                                .px_3()
                                .py_2()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(div().text_xs().text_color(rgb(MUTED)).child(message))
                                .when(browser_url.is_some(), |box_div| {
                                    box_div.child(
                                        native_components::action_button(
                                            "pr-open-browser",
                                            tr(locale, "Open Pull Requests in browser"),
                                            true,
                                            false,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.open_pull_requests_in_browser(cx);
                                        })),
                                    )
                                }),
                        )
                    })
                    .when(!loading && loaded && items.is_empty() && self.pull_request_ui.list_error.is_none(), |body| {
                        body.child(
                            div()
                                .px_3()
                                .py_3()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(tr(locale, "No pull requests found.")),
                        )
                    })
                    .when(has_query_empty, |body| {
                        body.child(
                            div()
                                .px_3()
                                .py_3()
                                .text_xs()
                                .text_color(rgb(MUTED))
                                .child(tr(locale, "No matching pull requests.")),
                        )
                    })
                    .children(filtered_items.into_iter().map(|(item, is_current)| {
                        let color = pr_state_color(item.state);
                        let number = item.number;
                        let state_label = tr(locale, item.state.label());
                        let tooltip_text = format!(
                            "#{} {} ({})\n{} -> {}{}",
                            item.number,
                            item.title,
                            state_label,
                            item.head_ref,
                            item.base_ref,
                            if item.head_is_same_repo { "" } else { " (fork)" }
                        );
                        let branch_line = format!(
                            "{} · {} -> {}{}",
                            item.author,
                            item.head_ref,
                            item.base_ref,
                            if item.head_is_same_repo { "" } else { " (fork)" }
                        );
                        gpui_kit::component::list::ListItem::new(("pr-list-item", number as usize))
                            .w_full()
                            .min_w_0()
                            .px_3()
                            .py_2()
                            .border_b_1()
                            .border_color(rgb(BORDER))
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(tooltip_text.clone())
                                    .build(window, cx)
                            })
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .w_full()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_xs()
                                                    .text_color(rgb(MUTED))
                                                    .child(format!("#{}", item.number)),
                                            )
                                            .when(is_current, |row| {
                                                row.child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_xs()
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .text_color(rgb(AGENT_DONE))
                                                        .child(tr(locale, "Current")),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_sm()
                                                    .text_color(rgb(TEXT))
                                                    .child(item.title),
                                            )
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_xs()
                                                    .text_color(rgb(color))
                                                    .child(state_label),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_xs()
                                            .text_color(rgb(MUTED))
                                            .child(branch_line),
                                    ),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_pull_request_detail(number, cx);
                            }))
                    }))
                    .when(
                        browser_url.is_none() && self.pull_request_ui.list_error.is_none(),
                        |body| {
                            body.child(
                                div()
                                    .px_3()
                                    .py_2()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(browser_error.unwrap_or_else(|| {
                                        "No supported remote found; check Git remote settings and refresh"
                                            .into()
                                    })),
                            )
                        },
                    ),
            )
            .child(
                div()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .flex_shrink_0()
                    .child(tr(locale, "Select a pull request to view details")),
            )
            .into_any_element()
    }
}
