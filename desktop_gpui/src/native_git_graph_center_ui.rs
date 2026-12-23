//! Read-only mixed-pane Git History tab backed by the bounded Native Git Graph.
//! A first-class mixed tab now owns only presentation and pane placement.
//! It never owns, saves, closes or duplicates Editor buffers or Host PTYs.

use super::*;
use crate::native_branch_picker_ui::{BranchPickerRow, BranchPickerViewport, FavoriteBranchRow, render_favorite_branch_picker_results};
use gpui_kit::component::{spinner::Spinner, Sizable as _};
use std::rc::Rc;

#[path = "native_status_branch_create_ui.rs"]
mod status_branch_create_ui;
#[path = "native_status_branch_menu_ui.rs"]
mod status_branch_menu_ui;
pub(super) use status_branch_menu_ui::BranchRowMenu;

/// Match Classic's logical-pane breakpoint, not the outer window or split state.
fn compact_center_graph_controls(pane_width:f32)->bool{pane_width<700.}

/// Use the actual pane budget after sidebars, tabs and split chrome are
/// deducted. Keep history scrollable while assigning most vertical space
/// to the selected file. In very short stacked panes reduce history to
/// one or two rows rather than forcing a fixed 120px minimum.
fn comparing_history_height(pane_height: f32) -> f32 {
    if !pane_height.is_finite() { return 72.; }
    (pane_height * 0.23).clamp(48., 240.)
}

fn compact_graph_label(label: &str, limit: usize) -> String {
    if label.chars().count() > limit {
        format!("{}…", label.chars().take(limit.saturating_sub(1)).collect::<String>())
    } else { label.to_owned() }
}

fn center_graph_title(compact: bool, commits: usize, more: bool) -> String {
    let title=if compact {"Graph"}else{"Git Graph"};
    format!("{title} · {commits}{}",if more{"+"}else{""})
}

/// Classic groups the history title, filters and Compare in one 44px
/// header. The native version also has Search and Close, so only merge
/// the filter row when those controls have enough real pane width.
fn integrated_graph_toolbar(pane_width:f32,show_history:bool,compact_chrome:bool)->bool{
    pane_width.is_finite() && pane_width>=1100. && show_history && !compact_chrome
}

fn graph_header_action(id:&'static str,kind:UiIcon,tooltip:&'static str)->Button{
    Button::new(id).compact().ghost().w(px(30.)).h(px(30.)).p_0().flex_shrink_0()
        .child(icon(kind,16.,MUTED)).tooltip(tooltip)
}

impl Workbench {
    pub(super) fn open_center_git_graph(&mut self, cx: &mut Context<Self>) {
        // Classic's main-area Graph starts with all reachable branch tips.
        let expand_all = self.git_history_options.selected_ref.is_none()
            && !self.git_history_options.favorites_only
            && !self.git_history_options.all_branches;
        if expand_all {
            self.git_history_options.all_branches = true;
        }
        let first_open = !self.git_history_open;
        self.activate_center_git_graph_tab(cx);
        self.refresh_git(cx);
        if first_open || expand_all || self.git_history.is_none() {
            self.refresh_git_history(cx);
        } else {
            cx.notify();
        }
    }

    /// Open the same first-class tab without overriding an explicit MCP
    /// perspective or starting a duplicate history request.
    pub(super) fn activate_center_git_graph_tab(&mut self, cx: &mut Context<Self>) {
        // The large Commit Graph is a central workbench tab, not a sidebar
        // preview. Opening from Source Control must leave the Dashboard page
        // before selecting GitHistory, without touching any running Agent.
        self.clear_dashboard_popup_state();
        self.global_agent_maximized = false;
        self.global_agent_history_open = false;
        self.set_mcp_git_history_tab_open(true);
        self.git_graph_center_open = true;
        self.active_git_compare_tab = None;
        self.active_branch_range_tab = None;
        self.active_pinned_conflict = None;
        self.git_history_open = true;
        self.sync_mixed_tabs(cx);
        let identity = WorkbenchTabIdentity::GitHistory;
        self.mixed_panes.activate(&identity);
        self.mixed_tabs.select(&identity);
        self.save_mixed_pane_layout(cx);
    }

    pub(super) fn close_center_git_graph(&mut self, cx: &mut Context<Self>) {
        if self.git_graph_compare_center {
            self.close_center_branch_compare(cx);
        }
        self.close_mixed_tab(&WorkbenchTabIdentity::GitHistory, cx);
    }

    /// Switch History Tab perspective without accepting arbitrary revspecs.
    /// Only a branch still present in the read-only snapshot may be selected.
    pub(super) fn select_git_graph_center_perspective(
        &mut self,
        choice: GitGraphCenterPerspective,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        if generation != self.workspace_generation || !self.git_history_tab_open {
            return;
        }
        let next = match choice {
            GitGraphCenterPerspective::Current => (false, false, None),
            GitGraphCenterPerspective::AllBranches => (true, false, None),
            GitGraphCenterPerspective::Favorites => {
                if !self.git_history_options.supports_shared_favorites(){return;}
                (true,true,None)
            },
            GitGraphCenterPerspective::Branch { name, remote } => {
                let verified = self.git_history.as_ref().is_some_and(|history| {
                    history
                        .branches
                        .iter()
                        .any(|branch| branch.name == name && branch.remote == remote)
                });
                if !verified {
                    self.model
                        .set_status("Git Graph branch changed; refresh perspective menu");
                    cx.notify();
                    return;
                }
                let reference = if remote {
                    format!("refs/remotes/{name}")
                } else {
                    name
                };
                (false, false, Some(reference))
            }
        };
        if (
            self.git_history_options.all_branches,
            self.git_history_options.favorites_only,
            self.git_history_options.selected_ref.clone(),
        ) == next
        {
            return;
        }
        self.git_history_options.all_branches = next.0;
        self.git_history_options.favorites_only = next.1;
        self.git_history_options.selected_ref = next.2;
        self.save_mixed_pane_layout(cx);
        self.refresh_git_history(cx);
    }

    /// Read-only comparison reuses the Source Control engine and verifies
    /// both the snapshot's local-branch identity and Workspace generation.
    pub(super) fn compare_git_graph_center_branch(
        &mut self,
        name: String,
        direction: CompareDirection,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        if generation != self.workspace_generation || !self.git_history_tab_open {
            return;
        }
        let (short, remote) = name
            .strip_prefix("refs/remotes/")
            .map_or((name.as_str(), false), |short| (short, true));
        let live = self.git_history.as_ref().is_some_and(|history| {
            history
                .branches
                .iter()
                .any(|branch| branch.remote == remote && !branch.current && branch.name == short)
        });
        if !live {
            self.model
                .set_status("Git Graph comparison branch is stale; refresh Graph");
            cx.notify();
            return;
        }
        self.compare_git_center_branch_files(name, direction, cx);
    }

    /// Read-only merged branch display settings; switching cancels any stale
    /// graph load and persists only the existing workspace-local tab layout.
    pub(super) fn set_git_graph_merged_visibility(
        &mut self,
        visibility: GitMergedBranchVisibility,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        if generation != self.workspace_generation || !self.git_history_tab_open {
            return;
        }
        if self.git_history_options.merged_visibility == visibility {
            return;
        }
        self.git_history_options.merged_visibility = visibility;
        self.save_mixed_pane_layout(cx);
        self.refresh_git_history(cx);
    }

    /// Accept only a branch in the current snapshot, never arbitrary revspecs.
    pub(super) fn set_git_graph_merged_target(
        &mut self,
        target: Option<String>,
        generation: u64,
        cx: &mut Context<Self>,
    ) {
        if generation != self.workspace_generation || !self.git_history_tab_open {
            return;
        }
        if let Some(reference) = target.as_deref() {
            let valid = self.git_history.as_ref().is_some_and(|history| {
                history.branches.iter().any(|branch| {
                    let key = if branch.remote {
                        format!("refs/remotes/{}", branch.name)
                    } else {
                        branch.name.clone()
                    };
                    key == reference
                })
            });
            if !valid {
                self.model
                    .set_status("Git Graph merge target changed; refresh and retry");
                cx.notify();
                return;
            }
        }
        if self.git_history_options.merged_target_ref == target {
            return;
        }
        self.git_history_options.merged_target_ref = target;
        self.save_mixed_pane_layout(cx);
        self.refresh_git_history(cx);
    }

    /// Open a modal over exact enumerated Git refs, without shrinking the
    /// Graph or accepting a typed revspec. Popup callers defer dismissal first.
    /// One viewport per status-bar Popover session.
    pub(super) fn render_status_branch_popover(
        &self, label: String, window: &Window, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        use gpui_kit::component::popover::Popover;
        let mode = GitGraphBranchPickerMode::StatusSwitch;
        let generation = self.workspace_generation;
        let ticket = self.git_branch_picker_ticket;
        let viewport = self.git_status_branch_picker_viewport.clone();
        let open = self.git_branch_picker_mode == Some(mode)
            && viewport.as_ref().is_some_and(|viewport| viewport.is_active());
        // The workspace model's branch was captured at open. Use the fresh
        // Git snapshot so this footer reflects an in-place checkout.
        let label = self.git_snapshot.as_ref()
            .filter(|snapshot| snapshot.repository_root.as_path() == self.model.root())
            .map(|snapshot| snapshot.branch.clone())
            .unwrap_or(label);
        // Classic's branch menu is 288 x 300.
        let width = (f32::from(window.viewport_size().width) - 24.).clamp(1., 288.);
        let height = (f32::from(window.viewport_size().height) - 64.).clamp(120., 300.);
        let switching = self.git_action_busy || self.worktree_busy;
        let tooltip = format!("{}: {label}", tr(self.settings_menu_locale, "Current Branch"));
        let trigger = Button::new("status-branch-picker")
            .ghost()
            .compact()
            .rounded(px(0.0))
            .h(px(STATUS_BAR_HEIGHT))
            .max_w(px(192.0))
            .flex_shrink_0()
            .px(px(6.0))
            .py_0()
            .border_l_1()
            .border_color(rgb(BORDER))
            .tooltip(tooltip)
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap(px(4.0))
                    .child(icon(UiIcon::Branch, 13.0, MUTED))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family("JetBrains Mono")
                            .text_size(px(10.0))
                            .text_color(rgb(MUTED))
                            .child(label.clone()),
                    )
                    .child(if switching {
                        Spinner::new().with_size(px(10.0)).color(rgb(MUTED).into()).into_any_element()
                    } else {
                        icon(UiIcon::ChevronDown, 12.0, MUTED).into_any_element()
                    }),
            );
        let mut popup = Popover::new("status-branch-anchored-popover")
            .anchor(gpui::Anchor::BottomRight)
            .offset(px(0.))
            .open(open)
            .trigger(trigger)
            .w(px(width)).p_0().overflow_hidden()
            .on_open_change(cx.listener(move |view, next: &bool, window, cx| {
                if *next {
                    if generation != view.workspace_generation
                        || window.has_active_dialog(cx)
                        || view.git_branch_picker_mode.is_some()
                    { return; }
                    view.refresh_git(cx);
                    view.refresh_shared_git_favorites(cx);
                    view.git_branch_picker_input.update(cx, |input, cx| input.clear(cx));
                    view.git_branch_picker_mode = Some(mode);
                    view.git_branch_picker_ticket = view.git_branch_picker_ticket.wrapping_add(1);
                    view.git_status_branch_picker_viewport = Some(Rc::new(BranchPickerViewport::new()));
                    let ticket = view.git_branch_picker_ticket;
                    cx.defer_in(window, move |view, window, cx| {
                        if view.git_center_branch_picker_current(mode, generation, ticket) {
                            window.focus(&view.git_branch_picker_input.read(cx).focus_handle(cx), cx);
                        }
                    });
                } else if view.git_branch_picker_mode == Some(mode) && view.status_branch_row_menu.is_none() {
                    // A row's own menu paints outside this Popover, so using it
                    // must not count as clicking away.
                    view.dismiss_git_center_branch_picker(ticket, cx);
                }
                cx.notify();
            }));
        if open {
            if let Some(viewport) = viewport.as_ref() {
                popup = popup.child(self.render_git_center_branch_picker(
                    mode, generation, ticket, viewport, height, cx,
                ));
            }
        }
        div()
            .id("status-branch-context")
            .flex_shrink_0()
            .child(popup)
            .context_menu(Self::status_branch_menu(cx.entity().downgrade(), label, generation))
            .into_any_element()
    }

    pub(super) fn open_git_center_branch_picker(
        &mut self,
        mode: GitGraphBranchPickerMode,
        generation: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if generation != self.workspace_generation || (!mode.local_inventory() && !self.git_history_tab_open)
            || window.has_active_dialog(cx)
        {
            return;
        }
        if self.git_branch_picker_mode == Some(GitGraphBranchPickerMode::StatusSwitch) {
            self.dismiss_git_center_branch_picker(self.git_branch_picker_ticket, cx);
        }
        if mode.local_inventory() { self.refresh_git(cx); }
        if mode.allows_favorites() { self.refresh_shared_git_favorites(cx); }
        self.git_branch_picker_input.update(cx, |input, cx| input.clear(cx));
        self.git_branch_picker_mode = Some(mode);
        self.git_branch_picker_ticket = self.git_branch_picker_ticket.wrapping_add(1);
        let ticket = self.git_branch_picker_ticket;
        let input = self.git_branch_picker_input.clone();
        let owner = cx.entity().downgrade();
        let viewport = Rc::new(BranchPickerViewport::new());
        let first_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let content = owner.upgrade().map(|entity| entity.update(cx, |view, cx| {
                if first_focus.replace(false) && view.git_center_branch_picker_current(mode, generation, ticket) {
                    window.focus(&input.read(cx).focus_handle(cx), cx);
                }
                let height = (f32::from(window.viewport_size().height) - 160.).clamp(180., 400.);
                view.render_git_center_branch_picker(mode, generation, ticket, &viewport, height, cx)
            })).unwrap_or_else(|| div().into_any_element());
            let cancel_owner = owner.clone();
            let close_owner = owner.clone();
            let cancel_input = input.clone();
            let cancel_viewport = viewport.clone();
            let close_viewport = viewport.clone();
            let title = match mode {
                GitGraphBranchPickerMode::Perspective => "Choose graph perspective",
                GitGraphBranchPickerMode::MergeTarget => "Choose merged-into target",
                GitGraphBranchPickerMode::Compare => "Compare local or remote branch with HEAD",
                GitGraphBranchPickerMode::StatusSwitch => "Switch Branch",
                GitGraphBranchPickerMode::SourceControl => "Choose local branch",
            };
            let width = (f32::from(window.viewport_size().width) - 48.).clamp(260., 520.);
            dialog.title(title).w(px(width)).centered().close_button(true).overlay_closable(true)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, window, cx| {
                    if cancel_viewport.is_active() && !cancel_input.update(cx, |input, cx| input.form_action_ready(window, cx)) {
                        return false;
                    }
                    cancel_viewport.close();
                    let _ = cancel_owner.update(cx, |view, cx| view.dismiss_git_center_branch_picker(ticket, cx));
                    true
                })
                .on_close(move |_, _, cx| {
                    close_viewport.close();
                    let _ = close_owner.update(cx, |view, cx| view.dismiss_git_center_branch_picker(ticket, cx));
                })
                .child(content)
        });
        cx.notify();
    }

    fn git_center_branch_picker_current(&self, mode: GitGraphBranchPickerMode, generation: u64, ticket: u64) -> bool {
        self.workspace_generation == generation && (mode.local_inventory() || self.git_history_tab_open)
            && self.git_branch_picker_mode == Some(mode) && self.git_branch_picker_ticket == ticket
    }

    fn dismiss_git_center_branch_picker(&mut self, ticket: u64, cx: &mut Context<Self>) {
        if self.git_branch_picker_ticket == ticket && self.git_branch_picker_mode.is_some() {
            if let Some(viewport) = self.git_status_branch_picker_viewport.take() {
                viewport.close();
            }
            self.git_branch_picker_mode = None;
            self.git_branch_picker_input.update(cx, |input, cx| input.clear(cx));
            cx.notify();
        }
    }

    fn render_git_center_branch_picker(
        &self, mode: GitGraphBranchPickerMode, generation: u64, ticket: u64,
        viewport: &Rc<BranchPickerViewport>, height: f32, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if !viewport.is_active() || !self.git_center_branch_picker_current(mode, generation, ticket) {
            return div().p_3().text_sm().child("Branch context changed. Close and reopen branch search.").into_any_element();
        }
        let locale = self.settings_menu_locale;
        let tr = |text: &str| alera_gpui_desktop::native_i18n::tr(locale, text);
        let query = self.git_branch_picker_input.read(cx).query().to_owned();
        let needle = query.trim().to_lowercase();
        viewport.sync_query(&query);
        let favorites = if mode.local_inventory(){self.git_history_options.favorites.as_slice()}else{self.git_history_options.graph_favorites()};
        let favorite_scope_supported=mode.local_inventory() || self.git_history_options.supports_shared_favorites();
        let current = self.git_snapshot.as_ref().map(|snapshot| snapshot.branch.as_str());
        let mut rows = Vec::new();
        let available;
        let loading = if mode.local_inventory() { self.git_loading || !self.git_metadata_queue.ready() } else { self.git_history_loading };
        if mode.local_inventory() {
            available = self.git_local_branches.len();
            if !loading && self.git_snapshot.is_some() {
                for name in &self.git_local_branches {
                    if !name.to_lowercase().contains(&needle) { continue; }
                    let is_current = current == Some(name.as_str());
                    let branch = BranchPickerRow {
                        name: name.clone(), remote: false,
                        label: format!("{}{}", if is_current { "✓ " } else { "" }, name),
                    };
                    rows.push(FavoriteBranchRow { favorite: favorites.contains(name), current: is_current, branch });
                }
            }
        } else {
            let branches = self.git_history.as_ref().map(|history| history.branches.as_slice()).unwrap_or_default();
            available = branches.len();
            // Virtualization makes the full loaded branch inventory searchable.
            for row in branches {
                if mode == GitGraphBranchPickerMode::Compare && row.current { continue; }
                let lower = row.name.to_lowercase();
                let typed = format!("{}:{lower}", if row.remote { "remote" } else { "local" });
                if !lower.contains(&needle) && !typed.contains(&needle) { continue; }
                let branch = BranchPickerRow {
                    name: row.name.clone(), remote: row.remote,
                    label: format!("{}{}{}", if row.current { "✓ " } else { "" }, if row.remote { "☁ " } else { "" }, row.name),
                };
                let favorite = favorites.contains(&branch.reference());
                rows.push(FavoriteBranchRow { branch, favorite, current: row.current });
            }
        }
        let matched = rows.len();
        let entries = Rc::new(viewport.entries(rows));
        let owner = cx.entity().downgrade();
        let favorite_owner = owner.clone();
        let tree_owner = owner.clone();
        let menu_owner = owner.clone();
        let select_input = self.git_branch_picker_input.clone();
        let favorite_input = select_input.clone();
        let favorite_viewport = viewport.clone();
        let select_viewport = viewport.clone();
        let favorite_query = query.clone();
        let favorite_enabled = !loading && favorite_scope_supported && if mode.local_inventory(){self.can_edit_root_git_favorites()}else{self.can_edit_graph_git_favorites()};
        let content = if matched == 0 {
            div().flex_1().p_2().text_xs().text_color(rgb(MUTED))
                .child(if loading { "Loading branches…" } else { "No matching branches" }).into_any_element()
        } else {
            render_favorite_branch_picker_results(
                "git-center-branch-picker-results", entries, viewport, mode.allows_favorites() && favorite_scope_supported, favorite_enabled,
                move |row, window, cx| {
                    if !select_input.update(cx, |input, cx| input.form_action_ready(window, cx))
                        || !select_viewport.can_select(&query, select_input.read(cx).query()) {
                        return;
                    }
                    let selected = owner.update(cx, |view, cx| {
                        if !view.git_center_branch_picker_current(mode, generation, ticket) { return false; }
                        view.pick_git_center_searched_branch(row.name.clone(), row.remote, mode, generation, cx)
                    }).unwrap_or(false);
                    if selected {
                        select_viewport.close();
                        if mode != GitGraphBranchPickerMode::StatusSwitch {
                            window.close_dialog(cx);
                        }
                    }
                },
                move |row, window, cx| {
                    if !favorite_input.update(cx, |input, cx| input.form_action_ready(window, cx))
                        || !favorite_viewport.can_select(&favorite_query, favorite_input.read(cx).query()) {
                        return;
                    }
                    let _ = favorite_owner.update(cx, |view, cx| {
                        if !view.git_center_branch_picker_current(mode, generation, ticket)
                            || !mode.allows_favorites() || view.git_favorites_busy
                            || !view.picker_branch_is_current(&row.branch.name, row.branch.remote, mode) {
                            return;
                        }
                        let key = row.branch.reference();
                        // A delayed click may not invert a newer Host favorite.
                        let favorites=if mode.local_inventory(){view.git_history_options.favorites.as_slice()}else{view.git_history_options.graph_favorites()};
                        if favorites.contains(&key) == row.favorite {
                            if mode.local_inventory(){view.persist_root_git_favorite(key,cx);}else{view.persist_shared_git_favorite(key, cx);}
                        }
                    });
                },
                move |cx| { let _ = tree_owner.update(cx, |_, cx| cx.notify()); },
                (mode == GitGraphBranchPickerMode::StatusSwitch).then(|| Self::branch_row_context_menu(menu_owner, generation, ticket)),
            )
        };
        let active_scope = if self.git_history_options.favorites_only { 2 }
            else if self.git_history_options.all_branches { 1 }
            else if self.git_history_options.selected_ref.is_some() { 3 } else { 0 };
        div().id("git-center-branch-picker").w_full().h(px(height)).min_h_0().p_2().flex().flex_col().gap_2()
            .when(mode == GitGraphBranchPickerMode::Perspective, |panel| {
                panel.child(div().flex().flex_wrap().items_center().gap_1().children(
                    [("Current branch", GitGraphCenterPerspective::Current),
                        ("All branches", GitGraphCenterPerspective::AllBranches),
                        ("Favorite Branches", GitGraphCenterPerspective::Favorites)]
                        .into_iter().enumerate().map(|(index, (label, choice))| {
                            let viewport = viewport.clone();
                            native_components::choice_button(("graph-picker-scope", index), tr(label), index == active_scope, index!=2 || favorite_scope_supported)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    if !view.git_center_branch_picker_current(mode, generation, ticket)
                                        || !viewport.is_active()
                                        || !view.git_branch_picker_input.update(cx, |input, cx| input.form_action_ready(window, cx)) { return; }
                                    view.select_git_graph_center_perspective(choice.clone(), generation, cx);
                                    viewport.close();
                                    view.dismiss_git_center_branch_picker(ticket, cx);
                                    window.close_dialog(cx);
                                }))
                        })
                ))
            })
            .when(mode == GitGraphBranchPickerMode::StatusSwitch, |panel| {
                panel.child(self.render_status_create_branch_action(generation, ticket, viewport, cx))
            })
            .child(self.git_branch_picker_input.clone())
            .child(div().flex().items_center().justify_between().gap_2().text_xs().text_color(rgb(MUTED))
                .child(format!("{matched} / {available} {}", tr("Branches")))
                .when(mode.allows_favorites(), |row| row.child(
                    if !favorite_scope_supported { "Waiting for scoped Git favorites" }
                    else if self.git_favorites_busy { "Syncing favorites…" }
                    else if !favorite_enabled { "Favorites: Host not synchronized" }
                    else { "☆ Add · ★ Remove" }
                )))

            .child(content)
            .into_any_element()
    }

    fn picker_branch_is_current(&self, name: &str, remote: bool, mode: GitGraphBranchPickerMode) -> bool {
        if mode.local_inventory() {
            !remote && !self.git_loading && self.git_metadata_queue.ready() && self.git_snapshot.is_some()
                && self.git_local_branches.iter().any(|branch| branch == name)
        } else {
            !self.git_history_loading && self.git_history.as_ref().is_some_and(|history| {
                history.branches.iter().any(|branch| branch.name == name && branch.remote == remote
                    && (mode != GitGraphBranchPickerMode::Compare || !branch.current))
            })
        }
    }

    pub(super) fn pick_git_center_searched_branch(
        &mut self,
        name: String,
        remote: bool,
        mode: GitGraphBranchPickerMode,
        generation: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        if generation != self.workspace_generation
            || self.git_branch_picker_mode != Some(mode)
            || (!mode.local_inventory() && !self.git_history_tab_open)
            || (mode.local_inventory() && self.git_action_busy) {
            return false;
        }
        if !self.picker_branch_is_current(&name, remote, mode) {
            self.model.set_status("Branch inventory changed; refresh and select again");
            cx.notify();
            return false;
        }
        self.git_branch_picker_mode = None;
        if let Some(viewport) = self.git_status_branch_picker_viewport.take() {
            viewport.close();
        }
        self.git_branch_picker_input.update(cx, |input, cx| input.clear(cx));
        match mode {
            GitGraphBranchPickerMode::StatusSwitch => {
                if self.git_snapshot.as_ref().is_some_and(|snapshot| snapshot.branch != name) {
                    self.run_git_action(GitUiAction::SwitchBranch(name), cx);
                }
            }
            GitGraphBranchPickerMode::SourceControl => self.select_kit_branch(name, cx),
            GitGraphBranchPickerMode::Perspective => {
                self.select_git_graph_center_perspective(
                    GitGraphCenterPerspective::Branch { name, remote }, generation, cx,
                );
            }
            GitGraphBranchPickerMode::MergeTarget => {
                let target = if remote { format!("refs/remotes/{name}") } else { name };
                self.set_git_graph_merged_target(Some(target), generation, cx);
            }
            GitGraphBranchPickerMode::Compare => {
                self.compare_git_graph_center_branch(
                    if remote { format!("refs/remotes/{name}") } else { name },
                    CompareDirection::CurrentToSelected, generation, cx,
                );
            }
        }
        true
    }

    pub(super) fn render_center_git_graph(
        &mut self,
        pane_width: f32,
        pane_height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let filter_text = self.git_graph_search_input.read(cx).query().to_owned();
        let full_search = self.git_history_options.search_query.is_some();
        let filter_identity = format!("{full_search}:{filter_text}");
        if self.git_center_graph_filter != filter_identity {
            self.git_center_graph_filter = filter_identity;
            self.git_center_graph_scroll
                .scroll_to_item(0, gpui::ScrollStrategy::Top);
        }
        let (prepared,graph_indices,projection)=self.prepared_git_graph_for_filter(&filter_text,full_search,cx);
        let filtering=self.git_graph_local_filter_pending();
        let topology_error = prepared
            .as_ref()
            .and_then(|graph| graph.topology_error.clone());
        let compact_graph=compact_center_graph_controls(pane_width);
        let compare_open = self.git_graph_compare_center;
        let compact_chrome = compare_open && (compact_graph || pane_height < 600.);
        // A stacked short pane cannot show three history toolbars, history
        // rows, comparison toolbars and meaningful code simultaneously.
        // Offer an explicit reversible history/compare switch in its header.
        let short_compare = compare_open && pane_height < 380.;
        let show_history = !short_compare || self.git_graph_compact_history_only;
        let show_compare = compare_open && (!short_compare || !self.git_graph_compact_history_only);
        let integrated_toolbar = integrated_graph_toolbar(pane_width,show_history,compact_chrome);
        let locale = self.settings_menu_locale;
        let count = graph_indices.len();
        let loading = self.git_history_loading;
        let more=self.git_graph_more_available();
        let loading_older=self.git_graph_loading_older();
        let footer=more || loading_older;
        let auto_page=filter_text.trim().is_empty() && !full_search;
        let all_branches = self.git_history_options.all_branches;
        let favorite_scope = self.git_history_options.favorites_only;
        let selected_ref = self.git_history_options.selected_ref.clone();
        let branch_source = self.git_history.as_ref().map(Arc::downgrade);
        let branch_count = self.git_history.as_ref().map_or(0, |history| history.branches.len());
        let perspective = if favorite_scope {
            GitGraphCenterPerspective::Favorites
        } else if all_branches {
            GitGraphCenterPerspective::AllBranches
        } else if let Some(reference) = selected_ref.as_deref() {
            let selected = self.git_history.as_ref().and_then(|history| history.branches.iter().find(|branch| {
                if branch.remote {
                    reference.strip_prefix("refs/remotes/") == Some(branch.name.as_str())
                } else {
                    reference == branch.name || reference.strip_prefix("refs/heads/") == Some(branch.name.as_str())
                }
            }));
            selected
                .map(|branch| GitGraphCenterPerspective::Branch {
                    name: branch.name.clone(),
                    remote: branch.remote,
                })
                .unwrap_or(GitGraphCenterPerspective::Current)
        } else {
            GitGraphCenterPerspective::Current
        };
        let scope = match &perspective {
            GitGraphCenterPerspective::Current => selected_ref.as_deref().and_then(|reference| reference.strip_prefix("refs/tags/")).map(|tag| format!("Tag: {tag}")).unwrap_or_else(|| "HEAD".into()),
            GitGraphCenterPerspective::AllBranches => "All branches".into(),
            GitGraphCenterPerspective::Favorites => "Favorite branches".into(),
            GitGraphCenterPerspective::Branch { name, remote } => {
                if *remote {
                    format!("Remote: {name}")
                } else {
                    name.clone()
                }
            }
        };
        let merged_mode = self.git_history_options.merged_visibility;
        let merged_target = self.git_history_options.merged_target_ref.clone();
        let merge_controls = all_branches && !favorite_scope && selected_ref.is_none();
        let merged_target_display = merged_target
            .as_deref()
            .map(|reference| reference.strip_prefix("refs/remotes/").unwrap_or(reference))
            .unwrap_or("HEAD")
            .to_owned();
        let merged_target_missing = merged_mode != GitMergedBranchVisibility::ShowAll
            && merged_target.is_some()
            && self
                .git_history
                .as_ref()
                .is_some_and(|history| history.merged_target_oid.is_none());
        let merged_target_off_page = merged_mode == GitMergedBranchVisibility::HideMergedGraph
            && self.git_history.as_ref().is_some_and(|history| {
                history
                    .merged_target_oid
                    .as_deref()
                    .is_some_and(|oid| !history.commits.iter().any(|row| row.oid == oid))
            });
        let current_branch_for_merge = self
            .git_history
            .as_ref()
            .map(|history| history.current.clone())
            .unwrap_or_else(|| "HEAD".into());
        let graph_generation = self.workspace_generation;
        // The title owns the count and the perspective trigger owns the
        // scope. Only show a status message here when it adds information.
        // A narrow/merged toolbar must not hide loading and limit warnings.
        let status = if filtering {
            "Filtering loaded commits…".into()
        } else if loading_older {
            "Loading older commits…".into()
        } else if loading {
            if prepared.is_some(){"Refreshing Git history · previous snapshot (read-only)".into()}
            else{"Loading Git history…".into()}
        } else if let Some(history)=self.git_history.as_ref(){
            if history.scan_limit_reached {"Scan limit reached".into()}
            else if history.truncated && !more {"History memory limit reached".into()}
            else {String::new()}
        } else if let Some(error) = &self.git_history_error {
            format!("Git history unavailable: {error}")
        } else {
            "No Git history loaded".into()
        };
        let description=if status.is_empty(){
            format!("{count} commit(s) · {scope}")
        }else{
            format!("{count} commit(s) · {scope} · {status}")
        };

        let range_hint=self.render_graph_range_hint(cx);
        let graph_lane_count = prepared.as_ref().map_or(1, |graph| graph.lane_count.max(1));
        let mut geometry=native_git_graph_rows_ui::GraphRowGeometry::new(pane_width,graph_lane_count,false);
        let fit=geometry.rail;
        let dense_controls=graph_lane_count>12 && !full_search && topology_error.is_none();
        if dense_controls{
            geometry.rail=self.git_graph_rail_navigation.viewport(graph_lane_count,fit);
        }
        let rail_navigation=dense_controls.then(||self.render_dense_rail_controls(graph_lane_count,fit,cx));
        let working_boundary=self.render_graph_working_boundary(&filter_text,geometry.rail,false,cx);
        let graph_view = prepared.zip(projection).map(|(graph,projection)| {
            let entry_count=projection.len();
            let lane_count = graph.lane_count;
            gpui::uniform_list(
                "git-center-graph-virtual-commits",
                entry_count + usize::from(footer),
                cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                    let Some(interactive)=this.graph_viewport_interaction(&graph,&projection)else{
                        return range.map(|_|div().h(px(28.)).w_full().into_any_element()).collect();
                    };
                    if more && interactive && show_history {this.observe_graph_auto_page(&graph,&projection,&range,false,window,cx);}
                    let show_more = footer && range.contains(&entry_count);
                    let mut rows=projection.viewport(range).filter_map(|entry|match entry {
                        GraphViewportEntry::Commit(index)=>graph.rows.get(index).map(|row|this.render_git_graph_viewport_row(index,row,lane_count,geometry,interactive,cx)),
                        GraphViewportEntry::Boundary{anchor,boundary}=>graph.rows.get(anchor).map(|row|this.render_graph_tracking_boundary(boundary,row.topology.clone(),geometry.rail,false,interactive,cx)),
                    })
                        .collect::<Vec<_>>();
                    if show_more {
                        rows.push(div().id("git-center-load-older-row").h(px(28.)).w_full().flex().items_center().justify_center()
                            .gap_2()
                            .when(loading_older,|row|row.child(div().text_xs().text_color(rgb(MUTED)).child("Loading older commits…")))
                            .when(more && auto_page,|row|row.child(div().text_xs().text_color(rgb(MUTED)).child("Scroll to load more")))
                            .when(more,|row|row.child(native_components::compact_action("git-center-load-older", if auto_page{"Load now"}else{"Load older commits…"}, interactive)
                                .when(interactive,|button|button.on_click(cx.listener(|view, _, _, cx| view.load_more_git_history(cx))))))
                            .into_any_element());
                    }
                    rows
                }),
            )
            .flex_1()
            .min_h_0()
            .w_full()
            .track_scroll(&self.git_center_graph_scroll)
            .into_any_element()
        });
        let compare_panel = show_compare.then(|| self.render_center_branch_compare(pane_width, window, cx));
        let controls=show_history.then(|| {
                div()
                    .id("git-center-control-toolbar")
                    .h(px(if integrated_toolbar{32.}else{36.}))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(integrated_toolbar,|bar|bar.flex_1())
                    .when(!integrated_toolbar,|bar|bar.flex_shrink_0().w_full().px_3()
                        .border_b_1().border_color(rgb(BORDER)))
                    // Only the perspective/filter group scrolls. Compare and
                    // load-more remain anchored at the trailing edge.
                    .when(compact_graph, |bar| bar.gap_1().px_2())
                    .child(div().id("git-center-control-filters").flex_1().min_w_0().overflow_x_scroll()
                    .child(div().flex().items_center().flex_shrink_0().gap_1()
                    .child(
                        native_components::select_trigger(
                            "git-center-perspective-menu", compact_graph_label(&scope, if compact_graph{16}else{24}), false,
                        ).compact().h(px(32.)).flex_shrink_0().tooltip(format!("Perspective: {scope}"))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.open_git_center_branch_picker(
                                    GitGraphBranchPickerMode::Perspective, graph_generation, window, cx,
                                );
                            })),
                    )
                    .when(merge_controls, |bar| {
                        bar.child(native_components::select_trigger(
                            "git-center-merged-visibility-menu",
                            if compact_graph { merged_mode.label().to_owned() } else { format!("Merged: {}", merged_mode.label()) },
                            false,
                        ).compact().h(px(32.)).flex_shrink_0().tooltip("Merged Branch Visibility")
                            .dropdown_menu(Self::kit_git_center_merged_visibility_menu(
                                cx.entity().downgrade(), merged_mode, graph_generation,
                            )))
                        .when(merged_mode != GitMergedBranchVisibility::ShowAll, |bar| {
                            let target_label = if merged_target_missing { "Target missing".to_owned() }
                                else if merged_target_off_page { "Target off page".to_owned() }
                                else { format!("Into: {}", compact_graph_label(&merged_target_display, 22)) };
                            bar.child(native_components::select_trigger(
                                "git-center-merged-target-menu", target_label, false,
                            ).compact().h(px(32.)).flex_shrink_0().tooltip(format!("Merged into: {merged_target_display}"))
                                .dropdown_menu(Self::kit_git_center_merged_target_menu(
                                    cx.entity().downgrade(), branch_source.clone(), current_branch_for_merge,
                                    merged_target.clone(), graph_generation,
                                )))
                        })
                    })))
                    .child({
                        // Classic's 36 x 32 compact Compare target and 16px
                        // icon, with the same Kit outline in both widths.
                        let button=Button::new("git-center-compare-range").outline().h(px(32.))
                            .when(compact_graph,|button|button.w(px(36.)).p_0())
                            .when(!compact_graph,|button|button.px_2())
                            .child(div().flex().items_center().gap_1()
                                .child(icon(UiIcon::GitCompare,16.,TEXT))
                                .when(!compact_graph,|content|content.child("Compare Branches")))
                            .flex_shrink_0().tooltip("Compare any two committed branches in a pinned tab")
                            .disabled(loading || branch_count<2)
                            .on_click(cx.listener(move |view,_,window,cx|{
                                if view.workspace_generation==graph_generation{view.open_branch_range_dialog(None,window,cx);}
                            }));
                        #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
                        if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1"){
                            native_components::probe_review_action("graph-toolbar-compare",!loading && branch_count>=2,button)
                        }else{button.into_any_element()}
                        #[cfg(not(all(feature="workbench-graph-smoke",debug_assertions)))]
                        {button.into_any_element()}
                    })
                    .child(
                        icon_button("git-center-compare-menu", UiIcon::ChevronDown, "Compare with HEAD (committed tips)", false).flex_shrink_0()
                            .dropdown_menu(Self::kit_git_center_compare_menu(cx.entity().downgrade(), branch_source, selected_ref, graph_generation)),
                    )
                    .when(more, |bar| {
                        bar.child(
                            icon_button(
                                "git-center-load-more",
                                UiIcon::Add,
                                "Load older commits",
                                false,
                            ).flex_shrink_0()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load_more_git_history(cx);
                            })),
                        )
                    })
                    .into_any_element()
        });
        let (header_controls,standalone_controls)=if integrated_toolbar{
            (controls,None)
        }else{(None,controls)};
        div()
            .id("git-center-full-graph")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .child(
                native_git_compare_viewport::compare_toolbar_row("graph-header",
                    if short_compare { &["icon", "title", "description", "switch", "refresh", "close"] } else { &["icon", "title", "description", "refresh", "close"] })
                    .h(px(if compact_chrome { 32. } else { 44. }))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .bg(rgb(PANEL))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(icon(UiIcon::Graph, 16.0, MUTED))
                    .child(
                        div()
                            .id("git-center-graph-title").min_w_0().max_w(px(168.)).flex_shrink_0().truncate().text_size(px(13.)).line_height(px(18.)).font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(TEXT))
                            .tooltip({let detail=description.clone();move |window,cx|gpui_kit::component::tooltip::Tooltip::new(detail.clone()).build(window,cx)})
                            .child(center_graph_title(compact_graph, count,more)),
                    )
                    .child(
                        div()
                            .min_w_0().flex_1().flex().items_center()
                            .when_some(header_controls,|slot,controls|slot.child(controls)),
                    )
                    .when(short_compare, |bar| bar.child(
                        icon_button("git-center-compact-history-switch",
                            if show_history { UiIcon::GitCompare } else { UiIcon::History },
                            tr(locale, if show_history { "Git Diff Preview" } else { "Git History" }), show_history)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if view.workspace_generation == graph_generation && view.git_graph_compare_center {
                                    view.git_graph_compact_history_only = !show_history;
                                    cx.notify();
                                }
                            }))
                    ))
                    .child(
                        graph_header_action("git-center-refresh",UiIcon::Refresh,"Refresh Git Graph (read-only)")
                            .disabled(loading)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh_git(cx);
                            this.refresh_git_history(cx);
                        })),
                    )
                    .child(
                        graph_header_action("git-center-close",UiIcon::Close,"Close Git History tab without closing other workbench tabs")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_center_git_graph(cx);
                        })),
                    ),
            )
            .when(show_history, |pane| pane.child(
                div()
                    .h(px(if compact_chrome { 32. } else { 36. }))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .when(compact_graph, |bar| bar.gap_1().px_2())
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(30.0))
                            .overflow_hidden()
                            .child(self.git_graph_search_input.clone()),
                    )
                    .child(
                        icon_button(
                            "git-center-search-all",
                            UiIcon::Search,
                            "Search reachable history in the background (up to 50,000 commits)",
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.search_all_git_history(cx);
                        })),
                    )
                    .when(full_search, |panel| {
                        panel.child(
                            icon_button(
                                "git-center-return-paged",
                                UiIcon::History,
                                "Return to paged graph history",
                                false,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.exit_git_history_search(cx);
                            })),
                        )
                    })
                    .child(
                        icon_button(
                            "git-center-clear-query",
                            UiIcon::Close,
                            "Clear Git Graph filter",
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.git_graph_search_input
                                .update(cx, |input, cx| input.clear(cx));
                            this.exit_git_history_search(cx);
                            cx.notify();
                        })),
                    ),
            ))
            .when_some(standalone_controls,|pane,controls|pane.child(controls))
            .when(show_history && !status.is_empty(),|pane|pane.child(
                div().px_3().py_1().min_w_0().truncate().text_size(px(10.)).line_height(px(14.))
                    .text_color(rgb(MUTED)).child(status)
            ))
            .when(show_history && (full_search || topology_error.is_some()), |pane| {
                pane.child(div().px_3().py_1().text_xs().text_color(rgb(MUTED)).child(
                    if full_search {
                        "Sparse search matches: parent rails are intentionally hidden".into()
                    } else if let Some(error)=topology_error {
                        format!("Graph topology unavailable: {error}")
                    } else {String::new()},
                ))
            })
            .when_some(rail_navigation.filter(|_|show_history),|pane,controls|pane.child(controls))
            .when(show_history, |root| root.child(
                div()
                    .id("git-center-graph-scroll")
                    .min_h_0()
                    .flex()
                    .flex_col()
                    // Reserve a bounded share for scrollable history and give the file viewer the rest.
                    .when(show_compare, |pane| {
                        pane.h(px(comparing_history_height(pane_height))).flex_shrink_0()
                            .border_b_1().border_color(rgb(BORDER))
                    })
                    .when(!show_compare, |pane| pane.flex_1())
                    .child(native_git_graph_rows_ui::graph_column_header(graph_lane_count, geometry))
                    .when_some(range_hint,|pane,hint|pane.child(hint))
                    .when_some(working_boundary,|pane,boundary|pane.child(boundary))
                    .when_some(graph_view, |pane, viewport| pane.child(viewport))
                    .when(count == 0 && !loading && !filtering, |pane| {
                        pane.child(div().px_3().py_2().text_xs().text_color(rgb(MUTED))
                            .child("No matching commits in this Git Graph view"))
                    }),
            ))
            .when_some(compare_panel, |pane, comparison| pane.child(comparison))
            .into_any_element()
    }
}

impl Workbench{
    fn render_dense_rail_controls(&self,lanes:usize,fit:native_git_graph_ui::GraphRailViewport,cx:&mut Context<Self>)->gpui::AnyElement{
        let navigation=self.git_graph_rail_navigation;
        let rail=navigation.viewport(lanes,fit);
        let (first,last)=rail.visible_range(lanes);
        let generation=self.workspace_generation;
        let request=self.installed_graph_request();
        let current=move |view:&Workbench|view.workspace_generation==generation
            && view.installed_graph_request()==request
            && view.git_graph_render_cache.as_ref().is_some_and(|cache|cache.prepared.lane_count==lanes);
        let fit_button=native_components::compact_action("git-rail-fit","Fit",!navigation.is_fit())
            .tooltip("Fit all graph lanes")
            .on_click(cx.listener(move |view,_,_,cx|{
                if current(view){view.git_graph_rail_navigation=Default::default();cx.notify();}
            }));
        let zoom_out=native_components::compact_action("git-rail-zoom-out","-",!navigation.is_fit())
            .tooltip("Reduce graph lane spacing")
            .on_click(cx.listener(move |view,_,_,cx|{
                if current(view){view.git_graph_rail_navigation=view.git_graph_rail_navigation.zoom(lanes,fit,false);cx.notify();}
            }));
        let zoom_in=native_components::compact_action("git-rail-zoom-in","+",navigation.can_zoom_in(lanes,fit))
            .tooltip("Increase graph lane spacing")
            .on_click(cx.listener(move |view,_,_,cx|{
                if current(view){view.git_graph_rail_navigation=view.git_graph_rail_navigation.zoom(lanes,fit,true);cx.notify();}
            }));
        let pan_left=native_components::compact_action("git-rail-pan-left","<",navigation.can_pan(lanes,fit,false))
            .tooltip("Browse graph lanes to the left")
            .on_click(cx.listener(move |view,_,_,cx|{
                if current(view){view.git_graph_rail_navigation=view.git_graph_rail_navigation.pan(lanes,fit,false);cx.notify();}
            }));
        let pan_right=native_components::compact_action("git-rail-pan-right",">",navigation.can_pan(lanes,fit,true))
            .tooltip("Browse graph lanes to the right")
            .on_click(cx.listener(move |view,_,_,cx|{
                if current(view){view.git_graph_rail_navigation=view.git_graph_rail_navigation.pan(lanes,fit,true);cx.notify();}
            }));
        let probe=|_key:&str,button:Button|{
            #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
            if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1"){
                let key=_key.to_owned();
                return div().relative().flex_shrink_0().child(button)
                    .child(gpui::canvas(|bounds,_,_|bounds,move |bounds,_,_,_|{
                        crate::native_git_graph_workbench_smoke::record_graph_subject(key.clone(),bounds);
                    }).absolute().inset_0()).into_any_element();
            }
            button.into_any_element()
        };
        div().id("git-center-dense-rail-controls").h(px(30.)).flex_shrink_0().w_full().min_w_0()
            .flex().items_center().gap_1().px_2().border_b_1().border_color(rgb(BORDER))
            .child(probe("rail:fit",fit_button)).child(probe("rail:out",zoom_out))
            .child(probe("rail:in",zoom_in)).child(probe("rail:left",pan_left)).child(probe("rail:right",pan_right))
            .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(MUTED))
                .child(format!("Lanes {first}-{last} / {lanes}")))
            .into_any_element()
    }
}

#[cfg(test)]
mod compact_graph_controls_tests {
    use super::{center_graph_title, compact_center_graph_controls, comparing_history_height, integrated_graph_toolbar};

    #[test]
    fn comparison_history_budget_is_bounded_and_tracks_available_pane_height() {
        assert_eq!(comparing_history_height(f32::NAN), 72.);
        assert_eq!(comparing_history_height(0.), 48.);
        assert_eq!(comparing_history_height(200.), 48.);
        assert!((comparing_history_height(500.) - 115.).abs() < 0.01);
        assert_eq!(comparing_history_height(1500.), 240.);
    }

    #[test]
    fn compact_breakpoint_uses_actual_logical_pane_width(){
        assert!(compact_center_graph_controls(0.));
        assert!(compact_center_graph_controls(699.9));
        assert!(!compact_center_graph_controls(700.));
        assert!(!compact_center_graph_controls(1200.));
    }

    #[test]
    fn narrow_graph_title_keeps_commit_count_visible_without_long_label() {
        assert_eq!(center_graph_title(true,512,false),"Graph · 512");
        assert_eq!(center_graph_title(true,512,true),"Graph · 512+");
        assert_eq!(center_graph_title(true,0,false),"Graph · 0");
        assert_eq!(center_graph_title(false,512,true),"Git Graph · 512+");
    }

    #[test]
    fn integrated_toolbar_only_in_real_wide_history_panes(){
        assert!(!integrated_graph_toolbar(f32::NAN,true,false));
        assert!(!integrated_graph_toolbar(473.6,true,false));
        assert!(!integrated_graph_toolbar(1099.9,true,false));
        assert!(integrated_graph_toolbar(1100.,true,false));
        assert!(integrated_graph_toolbar(1242.4,true,false));
        assert!(!integrated_graph_toolbar(1242.4,false,false));
        assert!(!integrated_graph_toolbar(1242.4,true,true));
    }
}
