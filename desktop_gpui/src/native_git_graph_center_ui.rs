//! Read-only mixed-pane Git History tab backed by the bounded Native Git Graph.
//! A first-class mixed tab now owns only presentation and pane placement.
//! It never owns, saves, closes or duplicates Editor buffers or Host PTYs.

use super::*;
use alera_gpui_desktop::git_history::{has_local_branch, is_favorite_branch};
use crate::native_branch_picker_ui::{BranchPickerRow, BranchPickerViewport, FavoriteBranchRow, render_favorite_branch_picker_results};
use alera_gpui_desktop::visual_tokens::{ACCENT, FAINT};
use gpui_kit::component::Sizable as _;
use crate::native_spinner::Spinner;
use std::rc::Rc;

pub(super) const DENSE_RAIL_CONTROL_HEIGHT: f32 = 30.;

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

fn graph_header_action(id:&'static str,kind:UiIcon,tooltip:String)->Button{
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
        // A file or folder history shares this tab; the graph shows everything.
        let scope = self.git_scope();
        let options = &mut self.git_history_options;
        let filtered = options.file_path.take().is_some() | (options.git_diff_root != scope);
        options.git_diff_root = scope;
        if filtered { options.all_branches = true; }
        self.activate_center_git_graph_tab(cx);
        self.refresh_git(cx);
        if first_open || filtered || expand_all || self.git_history.is_none() {
            self.git_graph_focus_pending = true;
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
        self.uncover_workspace();
        self.global_agent_history_open = false;
        self.set_mcp_git_history_tab_open(true);
        self.git_graph_center_open = true;
        self.active_git_compare_tab = None;
        self.active_branch_range_tab = None;
        self.active_working_diff = None;
        self.markdown_previews.active = None;
        self.active_pinned_conflict = None;
        self.git_history_open = true;
        self.sync_mixed_tabs(cx);
        let identity = WorkbenchTabIdentity::GitHistory;
        self.mixed_panes.activate(&identity);
        self.mixed_tabs.select(&identity);
        self.save_mixed_pane_layout(cx);
    }

    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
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
        &self, window: &Window, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        use gpui_kit::component::popover::Popover;
        let label = self.status_branch_label();
        if label.trim().is_empty() {
            return div().into_any_element();
        }
        let mode = GitGraphBranchPickerMode::StatusSwitch;
        let generation = self.workspace_generation;
        let ticket = self.git_branch_picker_ticket;
        let viewport = self.git_status_branch_picker_viewport.clone();
        let open = self.git_branch_picker_mode == Some(mode)
            && viewport.as_ref().is_some_and(|viewport| viewport.is_active());
        // Classic's branch menu is 288 x 300.
        let width = (f32::from(window.viewport_size().width) - 24.).clamp(1., 288.);
        let height = (f32::from(window.viewport_size().height) - 64.).clamp(120., 300.);
        let switching = self.status_branch_busy();
        let tooltip = format!("{}: {label}", tr(self.settings_menu_locale, "Current Branch"));
        let trigger = Button::new("status-branch-picker")
            .ghost()
            .compact()
            .rounded(px(0.0))
            .h(px(STATUS_BAR_HEIGHT))
            .max_w(px(192.0))
            .min_w_0()
            .flex_shrink(1.0)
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
                    .child(icon(UiIcon::Branch, 13.0, MUTED).flex_shrink_0())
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
                        icon(UiIcon::ChevronDown, 12.0, MUTED).flex_shrink_0().into_any_element()
                    }),
            );
        let mut popup = Popover::new("status-branch-anchored-popover")
            .anchor(gpui::Anchor::BottomRight)
            .offset(px(0.))
            .open(open)
            .trigger(trigger)
            .w(px(width)).p_0().overflow_hidden()
            .on_open_change(cx.listener(move |view, next: &bool, window, cx| {
                view.native_popup_menu_open = *next;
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
        let branch_control = div()
            .id("status-branch-context")
            .min_w_0()
            .flex_shrink(1.0)
            .child(popup)
            .context_menu(Self::status_branch_menu(cx.entity().downgrade(), label, generation));
        let graph_label = tr(self.settings_menu_locale, "Open Commit Graph");
        let graph_button = Button::new("status-git-graph-button")
            .ghost()
            .compact()
            .rounded(px(0.0))
            .h(px(STATUS_BAR_HEIGHT))
            .flex_shrink_0()
            .px(px(6.0))
            .py_0()
            .border_l_1()
            .border_color(rgb(BORDER))
            .tooltip(graph_label.clone())
            .accessibility_label(graph_label)
            .child(icon(UiIcon::Graph, 13.0, MUTED))
            .on_click(cx.listener(|view, _, _, cx| {
                cx.stop_propagation();
                view.open_center_git_graph(cx);
            }));
        div()
            .flex()
            .items_center()
            .min_w_0()
            .flex_shrink(1.0)
            .child(branch_control)
            .child(graph_button)
            .into_any_element()
    }

    /// The workspace model's branch was captured at open. Use the fresh Git
    /// snapshot so the status bar reflects an in-place checkout.
    pub(super) fn status_branch_label(&self) -> String {
        self.git_snapshot.as_ref()
            .filter(|snapshot| snapshot.repository_root.as_path() == self.git_root())
            .map_or_else(|| self.model.branch().to_owned(), |snapshot| snapshot.branch.clone())
    }

    pub(super) fn status_branch_busy(&self) -> bool {
        self.git_action_busy || self.worktree_busy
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
        let locale = self.settings_menu_locale;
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
            let title = tr(locale, match mode {
                GitGraphBranchPickerMode::Perspective => "Choose Commits to Show",
                GitGraphBranchPickerMode::MergeTarget => "Merged Into",
                GitGraphBranchPickerMode::Compare => "Compare with Branch",
                GitGraphBranchPickerMode::StatusSwitch => "Switch Branch",
                GitGraphBranchPickerMode::SourceControl => "Choose Branch",
            });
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
            return div().p_3().text_sm().child(alera_gpui_desktop::native_i18n::tr(self.settings_menu_locale, "Branch context changed. Close and reopen branch search.")).into_any_element();
        }
        let locale = self.settings_menu_locale;
        let tr = |text: &str| alera_gpui_desktop::native_i18n::tr(locale, text);
        let query = self.git_branch_picker_input.read(cx).query().to_owned();
        viewport.sync_query(&query);
        let favorites = if mode.local_inventory(){self.git_history_options.favorites.as_slice()}else{self.git_history_options.graph_favorites()};
        let favorite_scope_supported=mode.local_inventory() || self.git_history_options.supports_shared_favorites();
        let loading = if mode.local_inventory() { self.git_loading || !self.git_metadata_queue.ready() } else { self.git_history_loading };
        if mode.local_inventory() {
            if self.git_snapshot.is_some() && (!loading || !viewport.has_inventory()) {
                let current = self.git_snapshot.as_ref().map(|snapshot| snapshot.branch.as_str());
                let rows = self.git_local_branches.iter().map(|name| {
                    let is_current = current == Some(name.as_str());
                    let branch = BranchPickerRow {
                        name: name.clone(), remote: false,
                        label: format!("{}{}", if is_current { "✓ " } else { "" }, name),
                    };
                    FavoriteBranchRow { favorite: favorites.contains(name), current: is_current, branch }
                }).collect::<Vec<_>>();
                viewport.update_inventory(rows, self.git_local_branches.len());
            } else if !loading && self.git_snapshot.is_none() {
                viewport.update_inventory(Vec::new(), 0);
            }
        } else {
            if let Some(history) = self.git_history.as_ref() {
                if !loading || !viewport.has_inventory() {
                    let branches = history.branches.as_slice();
                    let rows = branches.iter().filter(|row| mode != GitGraphBranchPickerMode::Compare || !row.current)
                        .map(|row| {
                            let branch = BranchPickerRow {
                                name: row.name.clone(), remote: row.remote,
                                label: format!("{}{}{}", if row.current { "✓ " } else { "" }, if row.remote { "☁ " } else { "" }, row.name),
                            };
                            let favorite = is_favorite_branch(favorites, &branch.reference(), |name| has_local_branch(branches, name));
                            FavoriteBranchRow { branch, favorite, current: row.current }
                        }).collect::<Vec<_>>();
                    viewport.update_inventory(rows, branches.len());
                }
            } else if !loading && self.git_history_error.is_none() {
                viewport.update_inventory(Vec::new(), 0);
            }
        }
        let matched = viewport.matched_count();
        let available = viewport.available_count();
        let entries = viewport.entries();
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
                .child(if loading && !viewport.has_inventory() { tr("Loading branches...") } else { tr("No matching branches") }).into_any_element()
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
                        let favorite = if mode.local_inventory() { view.git_history_options.favorites.contains(&key) } else {
                            let branches = view.git_history.as_ref().map(|history| history.branches.as_slice()).unwrap_or_default();
                            is_favorite_branch(view.git_history_options.graph_favorites(), &key, |name| has_local_branch(branches, name))
                        };
                        if favorite == row.favorite {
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
                    [("Current Branch", GitGraphCenterPerspective::Current),
                        ("All Branches", GitGraphCenterPerspective::AllBranches),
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
            .child(div().h(px(16.)).min_h(px(16.)).flex().items_center().justify_between().gap_2().text_xs().text_color(rgb(MUTED))
                .child(div().min_w_0().truncate().child(format!("{matched} / {available} {}", tr("Branches"))))
                .when(mode.allows_favorites(), |row| row.child(
                    div().min_w_0().truncate().child(if !favorite_scope_supported { String::new() }
                    else if self.git_favorites_busy { tr("Syncing favorites...") }
                    else if !favorite_enabled { tr("Favorites are not synchronized") }
                    else { String::new() })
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
        let show_search = show_history && (self.git_graph_search_open || full_search || !filter_text.is_empty());
        let locale = self.settings_menu_locale;
        let count = graph_indices.len();
        let loading = self.git_history_loading;
        let failed = self.git_history_error.is_some() && !loading;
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
            GitGraphCenterPerspective::Current => selected_ref.as_deref().and_then(|reference| reference.strip_prefix("refs/tags/"))
                .map(|tag| format!("{} · {tag}", tr(locale, "Tag"))).unwrap_or_else(|| tr(locale, "Current Branch")),
            GitGraphCenterPerspective::AllBranches => tr(locale, "All Branches"),
            GitGraphCenterPerspective::Favorites => tr(locale, "Favorite Branches"),
            GitGraphCenterPerspective::Branch { name, .. } => name.clone(),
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
        let has_retained_history =
            self.git_history.is_some() && self.git_graph_render_cache.is_some();
        let refresh_error = if !loading {
            self.git_history_error
                .as_deref()
                .filter(|_| has_retained_history)
                .or_else(|| {
                    self.git_error
                        .as_deref()
                        .filter(|_| self.git_snapshot.is_some())
                })
        } else {
            None
        };
        let status = if let Some(error) = refresh_error {
            Some(format!(
                "{}: {error}",
                tr(locale, "Git refresh failed; showing previous data")
            ))
        } else if filtering {
            Some(tr(locale, "Filtering loaded commits..."))
        } else if self.git_history.as_ref().is_some_and(|history| {
            history.scan_limit_reached || history.truncated && !more
        }) {
            Some(tr(locale, "Older commits are not shown because the history is too long"))
        } else if full_search {
            Some(tr(locale, "Search results are shown without graph lines"))
        } else {
            topology_error.as_ref().map(|error| format!("{}: {error}", tr(locale, "Graph lines are unavailable")))
        };
        let title = self.git_history_options.file_path.clone().or_else(|| self.git_history_options.git_diff_root.clone())
            .unwrap_or_else(|| tr(locale, "Commits"));
        self.focus_graph_head(prepared.as_ref(), projection.as_ref(), more, &filter_text, window, cx);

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
                    if more && interactive && show_history {this.observe_graph_auto_page(&graph,&projection,&range,window,cx);}
                    let show_more = footer && range.contains(&entry_count);
                    let mut rows=projection.viewport(range).filter_map(|entry|match entry {
                        GraphViewportEntry::Commit(index)=>graph.rows.get(index).map(|row|this.render_git_graph_viewport_row(index,row,lane_count,geometry,interactive,cx)),
                        GraphViewportEntry::Boundary{anchor,boundary}=>graph.rows.get(anchor).map(|row|this.render_graph_tracking_boundary(boundary,row.topology.clone(),geometry.rail,this.installed_graph_request(),interactive,cx)),
                    })
                        .collect::<Vec<_>>();
                    if show_more {
                        rows.push(div().id("git-center-load-older-row").h(px(28.)).w_full().flex().items_center().justify_center()
                            .gap_2()
                            .when(loading_older,|row|row.child(Spinner::new().with_size(px(12.)).color(rgb(ACCENT).into())))
                            .when(more && !auto_page,|row|row.child(native_components::compact_action("git-center-load-older", tr(this.settings_menu_locale,"Load Older Commits"), interactive && !loading)
                                .when(interactive && !loading,|button|button.on_click(cx.listener(|view, _, _, cx| view.load_more_git_history(cx))))))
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
                    .h(px(32.))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_1()
                    // Only the perspective/filter group scrolls. Compare and
                    // load-more remain anchored at the trailing edge.
                    .child(div().id("git-center-control-filters").flex_1().min_w_0().overflow_x_scroll()
                    .child(div().flex().items_center().flex_shrink_0().gap_1()
                    .child(
                        native_components::select_trigger(
                            "git-center-perspective-menu", compact_graph_label(&scope, if compact_graph{16}else{24}), false,
                        ).compact().h(px(32.)).flex_shrink_0().tooltip(scope.clone())
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.open_git_center_branch_picker(
                                    GitGraphBranchPickerMode::Perspective, graph_generation, window, cx,
                                );
                            })),
                    )
                    .when(merge_controls, |bar| {
                        bar.child(native_components::select_trigger(
                            "git-center-merged-visibility-menu",
                            tr(locale, merged_mode.label()),
                            false,
                        ).compact().h(px(32.)).flex_shrink_0().tooltip(tr(locale, "Merged Branch Visibility"))
                            .dropdown_menu(Self::kit_git_center_merged_visibility_menu(
                                cx.entity().downgrade(), merged_mode, graph_generation, locale,
                            ))
                            .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                                view.native_popup_menu_open = *open;
                                cx.notify();
                            })))
                        .when(merged_mode != GitMergedBranchVisibility::ShowAll, |bar| {
                            let target_label = if merged_target_missing { tr(locale, "Target Missing") }
                                else if merged_target_off_page { tr(locale, "Target Not Loaded") }
                                else { format!("{} {}", tr(locale, "Merged Into"), compact_graph_label(&merged_target_display, 22)) };
                            bar.child(native_components::select_trigger(
                                "git-center-merged-target-menu", target_label, false,
                            ).compact().h(px(32.)).flex_shrink_0().tooltip(format!("{} {merged_target_display}", tr(locale, "Merged Into")))
                                .dropdown_menu(Self::kit_git_center_merged_target_menu(
                                    cx.entity().downgrade(), branch_source.clone(), current_branch_for_merge,
                                    merged_target.clone(), graph_generation, locale,
                                ))
                                .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                                    view.native_popup_menu_open = *open;
                                    cx.notify();
                                })))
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
                                .when(!compact_graph,|content|content.child(tr(locale, "Compare Branches"))))
                            .flex_shrink_0().tooltip(tr(locale, "Compare Branches"))
                            .disabled(loading || branch_count<2)
                            .on_click(cx.listener(move |view,_,window,cx|{
                                if view.workspace_generation==graph_generation{view.open_branch_range_dialog(view.git_history_request,None,window,cx);}
                            }));
                        #[cfg(all(feature="workbench-graph-smoke",debug_assertions))]
                        if std::env::var("ALERA_GPUI_WORKBENCH_GRAPH_SMOKE").as_deref()==Ok("1"){
                            native_components::probe_review_action("graph-toolbar-compare",!loading && branch_count>=2,button)
                        }else{button.into_any_element()}
                        #[cfg(not(all(feature="workbench-graph-smoke",debug_assertions)))]
                        {button.into_any_element()}
                    })
                    .into_any_element()
        });
        div()
            .id("git-center-full-graph")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(TOOLBAR))
            .child(
                native_git_compare_viewport::compare_toolbar_row("graph-header",
                    if short_compare { &["icon", "title", "count", "controls", "switch", "search", "spinner", "refresh"] } else { &["icon", "title", "count", "controls", "search", "spinner", "refresh"] })
                    .h(px(if compact_chrome { 32. } else { 44. }))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .bg(rgb(TOOLBAR))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(icon(UiIcon::Graph, 16.0, MUTED))
                    .child(div().id("git-center-graph-title").min_w_0().max_w(px((pane_width * 0.24).min(220.))).flex_shrink_0().truncate()
                        .text_size(px(13.)).line_height(px(18.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(TEXT))
                        .tooltip({ let title = title.clone(); move |window, cx| gpui_kit::component::tooltip::Tooltip::new(title.clone()).build(window, cx) })
                        .child(title))
                    .child(div().flex_shrink_0().text_size(px(10.)).text_color(rgb(FAINT)).child(format!("{count}{}", if more { "+" } else { "" })))
                    .child(div().min_w_0().flex_1().flex().items_center().pl(px(4.)).children(controls))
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
                    .child(graph_header_action("git-center-search-toggle", UiIcon::Search, tr(locale, "Search Commits"))
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.git_graph_search_open = !show_search;
                            if show_search {
                                view.git_graph_search_input.update(cx, |input, cx| input.clear(cx));
                                view.exit_git_history_search(cx);
                            } else {
                                window.focus(&view.git_graph_search_input.read(cx).focus_handle(cx), cx);
                            }
                            cx.notify();
                        })))
                    .child(div().size(px(12.)).flex_shrink_0()
                        .when(loading && self.git_history.is_some(), |slot| slot.child(Spinner::new().with_size(px(12.)).color(rgb(ACCENT).into()))))
                    .child(
                        graph_header_action("git-center-refresh",UiIcon::Refresh,tr(locale, "Refresh Commits"))
                            .disabled(loading)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh_git(cx);
                            this.refresh_git_history(cx);
                        })),
                    ),
            )
            .when(show_search, |pane| pane.child(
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
                            tr(locale, "Search the Whole History"),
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
                                tr(locale, "Back to the Graph"),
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
                            tr(locale, "Clear Search"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.git_graph_search_input
                                .update(cx, |input, cx| input.clear(cx));
                            this.git_graph_search_open = false;
                            this.exit_git_history_search(cx);
                            cx.notify();
                        })),
                    ),
            ))
            .when(show_history, |pane| {
                pane.child(
                    div()
                        .h(px(22.))
                        .flex_shrink_0()
                        .px_3()
                        .py_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(10.))
                        .line_height(px(14.))
                        .text_color(rgb(MUTED))
                        .when_some(status, |row, message| row.child(message)),
                )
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
                    .when_some(range_hint,|pane,hint|pane.child(hint))
                    .when_some(working_boundary,|pane,boundary|pane.child(boundary))
                    .when_some(graph_view, |pane, viewport| pane.child(viewport))
                    .when(count == 0 && !filtering, |pane| pane.child(
                        div().flex_1().min_h_0().w_full().flex().flex_col().items_center().justify_center().gap_2()
                            .text_size(px(12.)).text_color(rgb(MUTED))
                            .map(|body| if loading {
                                body.child(Spinner::new().with_size(px(16.)).color(rgb(ACCENT).into()))
                            } else if failed {
                                body.child(tr(locale, "Could not load commits"))
                                    .child(native_components::compact_action("git-center-retry", tr(locale, "Retry"), true)
                                        .on_click(cx.listener(|view, _, _, cx| view.refresh_git_history(cx))))
                            } else {
                                body.child(tr(locale, if show_search { "No matching commits" } else { "No commits yet" }))
                            })
                    )),
            ))
            .when_some(compare_panel, |pane, comparison| pane.child(comparison))
            .into_any_element()
    }
}

impl Workbench{
    /// Opening the graph centers the checked-out commit once, reading older
    /// pages until it is found.
    fn focus_graph_head(
        &mut self, graph: Option<&Arc<PreparedGitGraph>>, projection: Option<&Arc<GraphViewportProjection>>,
        more: bool, filter: &str, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if !self.git_graph_focus_pending || self.git_history_loading { return; }
        let (Some(graph), Some(projection)) = (graph, projection) else { return; };
        let options = &self.git_history_options;
        let head = graph.rows.iter().find(|row| row.is_head).and_then(|row| projection.commit_position(graph, &row.commit.oid));
        if !options.all_branches || options.favorites_only || !filter.is_empty() || head.is_none() && !more {
            self.git_graph_focus_pending = false;
        } else if let Some(position) = head {
            self.git_graph_focus_pending = false;
            self.git_center_graph_scroll.scroll_to_item(position, gpui::ScrollStrategy::Center);
        } else {
            let owner = cx.entity().downgrade();
            window.defer(cx, move |_, cx| { let _ = owner.update(cx, |view, cx| view.load_more_git_history(cx)); });
        }
    }

    fn render_dense_rail_controls(&self,lanes:usize,fit:native_git_graph_ui::GraphRailViewport,cx:&mut Context<Self>)->gpui::AnyElement{
        let navigation=self.git_graph_rail_navigation;
        let rail=navigation.viewport(lanes,fit);
        let (first,last)=rail.visible_range(lanes);
        let generation=self.workspace_generation;
        let request=self.installed_graph_request();
        let current=move |view:&Workbench|view.workspace_generation==generation
            && view.installed_graph_request()==request
            && view.git_graph_render_cache.as_ref().is_some_and(|cache|cache.prepared.lane_count==lanes);
        let fit_button=native_components::compact_action("git-rail-fit",tr(self.settings_menu_locale, "Fit"),!navigation.is_fit())
            .tooltip(tr(self.settings_menu_locale, "Fit all graph lanes"))
            .on_click(cx.listener(move |view,_,_,cx|{
                if current(view){view.git_graph_rail_navigation=Default::default();cx.notify();}
            }));
        let zoom_out=native_components::compact_action("git-rail-zoom-out","-",!navigation.is_fit())
            .tooltip(tr(self.settings_menu_locale, "Reduce graph lane spacing"))
            .on_click(cx.listener(move |view,_,_,cx|{
                if current(view){view.git_graph_rail_navigation=view.git_graph_rail_navigation.zoom(lanes,fit,false);cx.notify();}
            }));
        let zoom_in=native_components::compact_action("git-rail-zoom-in","+",navigation.can_zoom_in(lanes,fit))
            .tooltip(tr(self.settings_menu_locale, "Increase graph lane spacing"))
            .on_click(cx.listener(move |view,_,_,cx|{
                if current(view){view.git_graph_rail_navigation=view.git_graph_rail_navigation.zoom(lanes,fit,true);cx.notify();}
            }));
        let pan_left=native_components::compact_action("git-rail-pan-left","<",navigation.can_pan(lanes,fit,false))
            .tooltip(tr(self.settings_menu_locale, "Browse graph lanes to the left"))
            .on_click(cx.listener(move |view,_,_,cx|{
                if current(view){view.git_graph_rail_navigation=view.git_graph_rail_navigation.pan(lanes,fit,false);cx.notify();}
            }));
        let pan_right=native_components::compact_action("git-rail-pan-right",">",navigation.can_pan(lanes,fit,true))
            .tooltip(tr(self.settings_menu_locale, "Browse graph lanes to the right"))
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
        div().id("git-center-dense-rail-controls").h(px(DENSE_RAIL_CONTROL_HEIGHT)).flex_shrink_0().w_full().min_w_0()
            .flex().items_center().gap_1().px_2().border_b_1().border_color(rgb(BORDER))
            .child(probe("rail:fit",fit_button)).child(probe("rail:out",zoom_out))
            .child(probe("rail:in",zoom_in)).child(probe("rail:left",pan_left)).child(probe("rail:right",pan_right))
            .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(MUTED))
                .child(tr(self.settings_menu_locale, "Lanes {range}").replace("{range}", &format!("{first}-{last} / {lanes}"))))
            .into_any_element()
    }
}

#[cfg(test)]
mod compact_graph_controls_tests {
    use super::{compact_center_graph_controls, comparing_history_height};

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
}
