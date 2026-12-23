//! Explicit Source Control selection for a nested repository. Until every
//! Classic operation is routed, this panel owns only its reviewed actions;
//! the workspace-root Source Control panel is never reused with foreign rows.
use super::*;
use alera_gpui_desktop::git_inspect::{GitChangeArea, GitChangeRow, GitSourceControlScope, ScopedLocalBranch, ScopedChangeSelection, ScopedChangeFilter, reviewed_scoped_batch_paths};
use super::native_branch_picker_ui::{BranchPickerRow, BranchPickerViewport, render_branch_picker_results};
use std::rc::Rc;
use alera_gpui_desktop::git_actions::{GitTrackedDiscardPlan, ScopedRemoteAction, ScopedUntrackedTrashPlan, ScopedConflictReview, ScopedConflictResolution};
use alera_gpui_desktop::git_stash_review::{ScopedStashRepository, ScopedStashSavePlan, StashRestoreMode, StashTarget};

/// Route identity is held by the shared page cursor, not inferred from the
/// outer workbench root or the currently highlighted filename.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ScopedGitDiffRoute {
    pub(super) scope: GitSourceControlScope,
    pub(super) row: GitChangeRow,
    ticket: u64,
    filter_revision: u64,
}

/// A repository-wide read-only preview is bound to the selected scope and
/// its snapshot ticket, not to a synthetic changed-file row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ScopedGitAllChangesRoute {
    pub(super) scope: GitSourceControlScope,
    ticket: u64,
}

#[derive(Default)]
pub(super) struct ScopedGitUi {
    pub(super) scope: Option<GitSourceControlScope>,
    pending: Option<PathBuf>,
    unavailable: Option<PathBuf>,
    snapshot: Option<GitSnapshot>,
    local_branches: Vec<ScopedLocalBranch>,
    commit_input: Option<Entity<QuickOpenInput>>,
    ticket: u64,
    busy: bool,
    status: String,
    selection: ScopedChangeSelection,
    filter: ScopedChangeFilter,
    filter_input: Option<Entity<QuickOpenInput>>,
    discard_review: Option<(Vec<GitChangeRow>, GitTrackedDiscardPlan)>,
    trash_review: Option<(Vec<GitChangeRow>, ScopedUntrackedTrashPlan)>,
    stash_save_review: Option<ScopedStashSavePlan>,
    stash_message: Option<Entity<QuickOpenInput>>,
}

impl ScopedGitUi {
    pub(super) fn active(&self) -> bool { self.scope.is_some() || self.pending.is_some() || self.unavailable.is_some() }
    fn visible_row_is_current(&self, row: &GitChangeRow, ticket: u64, filter_revision: u64) -> bool {
        !self.busy && self.pending.is_none() && self.unavailable.is_none()
            && self.ticket == ticket
            && self.snapshot.as_ref().is_some_and(|snapshot| self.filter.contains(snapshot, row, filter_revision))
    }
    pub(super) fn diff_route_is_current(&self, route: &ScopedGitDiffRoute) -> bool {
        self.scope.as_ref() == Some(&route.scope)
            && self.visible_row_is_current(&route.row, route.ticket, route.filter_revision)
    }
    pub(super) fn all_changes_route_is_current(&self, route: &ScopedGitAllChangesRoute) -> bool {
        self.snapshot.is_some() && self.stash_route_is_current(&route.scope, route.ticket)
    }
    pub(super) fn external_row_is_current(&self, scope: &GitSourceControlScope, row: &GitChangeRow, relative: &Path, ticket: u64, filter_revision: u64) -> bool {
        self.visible_row_is_current(row, ticket, filter_revision)
            && self.scope.as_ref() == Some(scope)
            && scope.to_workspace_relative(&row.relative).as_deref() == Some(relative)
    }
    fn selected_discard_rows(&self) -> Vec<GitChangeRow> {
        self.snapshot.as_ref().map(|snapshot| self.selection.eligible(&self.filter.rows(snapshot), true)
            .into_iter().filter(|row| row.area == GitChangeArea::Changes && matches!(row.label, "M" | "D")).collect())
            .unwrap_or_default()
    }

    fn selected_trash_rows(&self) -> Vec<GitChangeRow> {
        self.snapshot.as_ref().map(|snapshot| self.filter.rows(snapshot).into_iter()
            .filter(|row| row.area == GitChangeArea::Untracked && self.selection.contains(row))
            .collect()).unwrap_or_default()
    }

    fn clear_delete_reviews(&mut self) {
        self.discard_review = None;
        self.trash_review = None;
    }

    pub(super) fn stash_route_is_current(&self, scope: &GitSourceControlScope, ticket: u64) -> bool {
        self.ticket == ticket && !self.busy && self.pending.is_none() && self.unavailable.is_none()
            && self.scope.as_ref() == Some(scope)
    }

    fn clear_stash_save_review(&mut self) {
        self.stash_save_review = None;
        self.stash_message = None;
    }

    pub(super) fn reset(&mut self) {
        let ticket = self.ticket.wrapping_add(1);
        *self = Self { ticket, ..Self::default() };
    }
}

#[derive(Clone)]
enum ScopedAction {
    Stage(Vec<GitChangeRow>),
    Unstage(Vec<GitChangeRow>),
    Discard(GitTrackedDiscardPlan),
    Trash(ScopedUntrackedTrashPlan),
    ResolveConflict(Arc<ScopedConflictReview>, ScopedConflictResolution),
    StashSave(ScopedStashSavePlan, String),
    StashRestore(ScopedStashRepository, StashTarget, StashRestoreMode),
    Commit(String),
    SwitchBranch(ScopedLocalBranch),
    Remote(ScopedRemoteAction),
}

fn load_scoped_view(scope: &GitSourceControlScope) -> Result<(GitSnapshot, Vec<ScopedLocalBranch>), String> {
    Ok((GitSnapshot::load_scoped(scope)?, scope.local_branch_targets()?))
}

impl Workbench {
    pub(super) fn choose_scoped_git_root(&mut self, path: PathBuf, generation: u64, cx: &mut Context<Self>) {
        if self.workspace_generation != generation || self.git_action_busy || self.scoped_git.busy || self.settings_section.is_some() {
            return;
        }
        let root = self.model.root().to_path_buf();
        let Ok(relative) = path.strip_prefix(&root) else { return; };
        if relative.as_os_str().is_empty() || !self.visible_explorer_paths(cx).contains(&path) {
            self.model.set_status("Select a visible nested repository in Explorer");
            cx.notify(); return;
        }
        let relative = relative.to_path_buf();
        self.begin_scoped_git_root(relative, true, cx);
    }

    /// Restore the last explicit selection before root Git actions become available.
    /// Missing repositories remain visibly unavailable until an explicit clear.
    pub(super) fn restore_scoped_git_root(&mut self, cx: &mut Context<Self>) {
        let root = self.model.root().to_path_buf();
        let Some(store) = self.session_store.as_ref() else { return; };
        match store.load_source_control_root(&root) {
            Ok(Some(relative)) => self.begin_scoped_git_root(relative, false, cx),
            Ok(None) => {},
            Err(error) => {
                self.scoped_git.unavailable = Some(root);
                self.scoped_git.status = format!("Cannot restore Source Control root: {error}");
                cx.notify();
            }
        }
    }

    fn begin_scoped_git_root(&mut self, relative: PathBuf, explicit: bool, cx: &mut Context<Self>) {
        let root = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        // Never revive an old root file projection when a scope is entered
        // and later cleared without selecting another change.
        self.invalidate_git_file_diff_projection();
        self.close_center_git_conflict(cx);
        self.scoped_git.pending = Some(root.join(&relative));
        self.scoped_git.clear_stash_save_review();
        self.scoped_git.clear_delete_reviews();
        self.scoped_git.selection.clear();
        self.scoped_git.ticket = self.scoped_git.ticket.wrapping_add(1);
        let ticket = self.scoped_git.ticket;
        if explicit {
            self.right_sidebar_visible = true;
            self.right_sidebar_view = RightSidebarView::Git;
            self.save_sidebar_layout(cx);
        }
        self.clear_git_change_selection();
        let selected = relative.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                let scope = GitSourceControlScope::new(&root, Some(&relative))?;
                let (snapshot, branches) = load_scoped_view(&scope)?;
                Ok::<_, String>((scope, snapshot, branches))
            }).await;
            owner.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.scoped_git.ticket != ticket { return; }
                view.scoped_git.pending = None;
                if view.git_action_busy { view.model.set_status("Finish current Git operation first"); cx.notify(); return; }
                match result {
                    Ok((scope, snapshot, branches)) => {
                        if explicit {
                            if let Some(store) = view.session_store.as_ref() {
                                if let Err(error) = store.save_source_control_root(view.model.root(), Some(&selected)) {
                                    view.scoped_git.status = format!("Cannot save Source Control root: {error}");
                                    view.model.set_status(view.scoped_git.status.clone());
                                    cx.notify(); return;
                                }
                            }
                        }
                        view.scoped_git.unavailable = None;
                        view.scoped_git.scope = Some(scope);
                        view.scoped_git.snapshot = Some(snapshot);
                        view.scoped_git.local_branches = branches;
                        view.scoped_git.commit_input = Some(cx.new(|cx| QuickOpenInput::with_placeholder("Commit message", cx)));
                        view.install_scoped_git_filter(cx);
                        view.scoped_git.status.clear();
                    }
                    Err(error) => {
                        if !explicit {
                            view.scoped_git.unavailable = Some(view.model.root().join(&selected));
                            view.scoped_git.scope = None;
                            view.scoped_git.snapshot = None;
                            view.scoped_git.local_branches.clear();
                            view.scoped_git.commit_input = None;
                            view.scoped_git.filter_input = None;
                            view.scoped_git.filter = ScopedChangeFilter::default();
                        }
                        view.scoped_git.status = format!("Source Control root refused: {error}");
                        view.model.set_status(view.scoped_git.status.clone());
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    pub(super) fn clear_scoped_git_root(&mut self, cx: &mut Context<Self>) {
        if self.scoped_git.busy || self.git_action_busy { return; }
        let save_error = self.session_store.as_ref().and_then(|store| store.save_source_control_root(self.model.root(), None).err());
        self.invalidate_scoped_file_diff();
        self.invalidate_scoped_git_conflict();
        self.scoped_git.reset();
        self.clear_git_change_selection();
        self.refresh_git(cx);
        self.model.set_status(match save_error {
            Some(error) => format!("Restored workspace root for this session only; saved state retained: {error}"),
            None => "Restored workspace Source Control root".into(),
        });
        cx.notify();
    }

    fn install_scoped_git_filter(&mut self, cx: &mut Context<Self>) {
        let input = cx.new(|cx| QuickOpenInput::with_placeholder("Filter files...", cx));
        cx.observe(&input, |view: &mut Workbench, input, cx| {
            let ui = &mut view.scoped_git;
            if ui.filter_input.as_ref().map(|field| field.entity_id()) != Some(input.entity_id()) { return; }
            if ui.filter.update(input.read(cx).query().to_owned(), &mut ui.selection) {
                ui.clear_delete_reviews();
                view.invalidate_scoped_file_diff();
                view.invalidate_scoped_git_conflict();
            }
            cx.notify();
        }).detach();
        self.scoped_git.filter = ScopedChangeFilter::default();
        self.scoped_git.clear_delete_reviews();
        self.scoped_git.selection.clear();
        self.scoped_git.filter_input = Some(input);
    }

    fn refresh_scoped_git(&mut self, cx: &mut Context<Self>) {
        if self.scoped_git.busy || self.scoped_git.pending.is_some() { return; }
        let Some(scope) = self.scoped_git.scope.clone() else {
            self.restore_scoped_git_root(cx);
            return;
        };
        self.invalidate_scoped_file_diff();
        self.invalidate_scoped_git_conflict();
        self.scoped_git.busy = true;
        self.scoped_git.clear_stash_save_review();
        self.scoped_git.clear_delete_reviews();
        self.scoped_git.selection.clear();
        self.scoped_git.ticket = self.scoped_git.ticket.wrapping_add(1);
        let ticket = self.scoped_git.ticket;
        let generation = self.workspace_generation;
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move { load_scoped_view(&scope) }).await;
            owner.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.scoped_git.ticket != ticket { return; }
                view.scoped_git.busy = false;
                match result {
                    Ok((snapshot, branches)) => { view.scoped_git.snapshot = Some(snapshot); view.scoped_git.local_branches = branches; view.scoped_git.status.clear(); }
                    Err(error) => { view.scoped_git.snapshot = None; view.scoped_git.local_branches.clear(); view.scoped_git.status = error; }
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn open_scoped_branch_picker(&mut self, ticket: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.scoped_git.ticket != ticket || self.scoped_git.busy || self.scoped_git.pending.is_some() || self.git_action_busy || window.has_active_dialog(cx) { return; }
        let Some(snapshot) = self.scoped_git.snapshot.as_ref() else { return; };
        let current_branch = snapshot.branch.clone();
        let branches = Rc::new(self.scoped_git.local_branches.clone());
        let root = self.scoped_git.scope.as_ref().map(|scope| scope.repository_root().display().to_string()).unwrap_or_default();
        let generation = self.workspace_generation;
        let input = cx.new(|cx| QuickOpenInput::with_placeholder("Search local branches…", cx));
        cx.observe(&input, |_: &mut Workbench, _, cx| cx.notify()).detach();
        let owner = cx.entity().downgrade();
        let viewport = Rc::new(BranchPickerViewport::new());
        let first_focus = std::cell::Cell::new(true);
        let locale = self.settings_menu_locale;
        window.open_dialog(cx, move |dialog, window, cx| {
            if first_focus.replace(false) { window.focus(&input.read(cx).focus_handle(cx), cx); }
            let current = viewport.is_active() && owner.upgrade().is_some_and(|entity| {
                let view = entity.read(cx);
                view.workspace_generation == generation && view.scoped_git.ticket == ticket && !view.scoped_git.busy && !view.git_action_busy
            });
            let raw_query = input.read(cx).query().to_owned();
            viewport.sync_query(&raw_query);
            let query = raw_query.trim().to_lowercase();
            let mut matching = 0;
            let mut rows = Vec::new();
            if current {
                for branch in branches.iter().filter(|branch| branch.name != current_branch && branch.name.to_lowercase().contains(&query)) {
                    matching += 1;
                    if rows.len() < 60 { rows.push(BranchPickerRow { name: branch.name.clone(), remote: false, label: branch.name.clone() }); }
                }
            }
            let select_owner = owner.clone();
            let select_input = input.clone();
            let select_viewport = viewport.clone();
            let targets = branches.clone();
            let content = if !current {
                div().text_sm().child("Repository changed; close and reopen branch search").into_any_element()
            } else if rows.is_empty() {
                div().text_xs().text_color(rgb(MUTED)).child("No matching local branches").into_any_element()
            } else {
                render_branch_picker_results("scoped-branch-results", Rc::new(rows), &viewport, move |row, window, cx| {
                    if !select_input.update(cx, |input, cx| input.form_action_ready(window, cx)) || !select_viewport.can_select(&raw_query, select_input.read(cx).query()) { return; }
                    let Some(entity) = select_owner.upgrade() else { return; };
                    if entity.read(cx).workspace_generation != generation || entity.read(cx).scoped_git.ticket != ticket { return; }
                    let Some(target) = targets.iter().find(|branch| branch.name == row.name).cloned() else { return; };
                    select_viewport.close();
                    window.close_dialog(cx);
                    entity.update(cx, |view, cx| {
                        view.run_scoped_git_action(ScopedAction::SwitchBranch(target), ticket, cx);
                    });
                })
            };
            let close_viewport = viewport.clone();
            let cancel_viewport = viewport.clone();
            let cancel_input = input.clone();
            dialog.title(tr(locale, "Switch Branch")).w(px(540.)).centered().close_button(true).overlay_closable(true)
                .on_cancel(move |_, window, cx| {
                    if cancel_viewport.is_active() && !cancel_input.update(cx, |input, cx| input.form_action_ready(window, cx)) { return false; }
                    cancel_viewport.close(); true
                })
                .on_close(move |_, _, _| close_viewport.close())
                .on_ok(|_, _, _| false)
                .child(div().p_3().flex().flex_col().gap_2()
                    .child(div().text_xs().text_color(rgb(MUTED)).child(root.clone()))
                    .child(div().text_sm().child(format!("Current: {current_branch}")))
                    .child(div().child(input.clone()))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{matching} matching local branch(es); showing up to 60")))
                    .child(div().h(px(300.)).w_full().flex().flex_col().min_h_0().child(content)))
        });
    }

    fn run_scoped_git_action(&mut self, action: ScopedAction, expected: u64, cx: &mut Context<Self>) {
        if self.scoped_git.busy || self.git_action_busy || self.scoped_git.pending.is_some() || self.scoped_git.ticket != expected { return; }
        let Some(scope) = self.scoped_git.scope.clone() else { return; };
        let Some(snapshot) = self.scoped_git.snapshot.as_ref() else { return; };
        let reviewed = snapshot.visible_rows("");
        if let ScopedAction::SwitchBranch(target) = &action {
            if !self.scoped_git.local_branches.contains(target) || target.name == snapshot.branch || snapshot.truncated || !reviewed.is_empty() || self.editor_dirty(cx) {
                self.scoped_git.status = "Save editor buffers and commit or stash changes before switching branches".into();
                cx.notify(); return;
            }
        }
        if matches!(&action, ScopedAction::ResolveConflict(_, _)) && self.editor_dirty(cx) {
            self.scoped_git.status = "Save editor buffers and reopen the conflict review before resolving".into();
            cx.notify(); return;
        }
        if matches!(&action, ScopedAction::Discard(_) | ScopedAction::Trash(_)) && (self.editor_dirty(cx) || snapshot.truncated || reviewed.iter().any(|row| row.area == GitChangeArea::Conflicts)) {
            self.scoped_git.status = "Save editor buffers and resolve conflicts before a reviewed file removal".into();
            cx.notify(); return;
        }
        if matches!(&action, ScopedAction::StashSave(_, _) | ScopedAction::StashRestore(_, _, _))
            && (self.editor_dirty(cx) || snapshot.truncated || reviewed.iter().any(|r| r.area == GitChangeArea::Conflicts)) {
            self.scoped_git.status = "Save editor buffers and resolve Git conflicts before Stash".into();
            cx.notify(); return;
        }
        match &action {
            ScopedAction::ResolveConflict(review, _) if review.scope() != &scope => return,
            ScopedAction::Trash(plan) if plan.scope() != &scope => return,
            ScopedAction::StashSave(plan, _) if plan.repository().scope() != &scope => return,
            ScopedAction::StashRestore(repository, _, _) if repository.scope() != &scope => return,
            ScopedAction::Stage(rows) | ScopedAction::Unstage(rows) => {
                if let Err(error) = reviewed_scoped_batch_paths(&reviewed, &reviewed, rows, matches!(&action, ScopedAction::Stage(_))) {
                    self.scoped_git.status = error;
                    cx.notify(); return;
                }
            }
            ScopedAction::Commit(message) if message.trim().is_empty() || snapshot.truncated || !reviewed.iter().any(|r| r.area == GitChangeArea::Staged) || reviewed.iter().any(|r| r.area == GitChangeArea::Conflicts) => return,
            _ => {}
        }
        if matches!(&action, ScopedAction::Remote(ScopedRemoteAction::Pull | ScopedRemoteAction::Sync)) && (self.editor_dirty(cx) || snapshot.truncated || !reviewed.is_empty()) {
            self.scoped_git.status = "Save editor buffers and commit or stash changes before Pull or Sync".into();
            cx.notify(); return;
        }
        let branch = snapshot.branch.clone();
        let expected_upstream = snapshot.upstream.as_ref().map(|upstream| upstream.name.clone());
        let generation = self.workspace_generation;
        self.scoped_git.busy = true;
        self.git_action_busy = true;
        self.invalidate_scoped_file_diff();
        self.invalidate_scoped_git_conflict();
        self.scoped_git.clear_stash_save_review();
        self.scoped_git.clear_delete_reviews();
        self.scoped_git.selection.clear();
        self.scoped_git.ticket = self.scoped_git.ticket.wrapping_add(1);
        let ticket = self.scoped_git.ticket;
        let committed_message = match &action { ScopedAction::Commit(message) => Some(message.clone()), _ => None };
        cx.spawn(async move |owner, cx| {
            let (result, fresh) = cx.background_spawn(async move {
                let result = (|| -> Result<String, String> {
                    let live = GitSnapshot::load_scoped(&scope)?;
                    if live.branch != branch { return Err("Repository branch changed; review again".into()); }
                    let rows = live.visible_rows("");
                    let writer = GitActions::open_scoped(&scope)?;
                    match action {
                        ScopedAction::Stage(selected) => {
                            let paths = reviewed_scoped_batch_paths(&reviewed, &rows, &selected, true)?;
                            writer.stage_files(&paths).map(|count| format!("Staged {count} selected file(s)"))
                        }
                        ScopedAction::Unstage(selected) => {
                            let paths = reviewed_scoped_batch_paths(&reviewed, &rows, &selected, false)?;
                            writer.unstage_files(&paths).map(|count| format!("Unstaged {count} selected file(s)"))
                        }
                        ScopedAction::Discard(plan) => writer.apply_reviewed_tracked_discard(&plan)
                            .map(|count| format!("Restored {count} reviewed unstaged file(s); staged content and untracked files kept")),
                        ScopedAction::Trash(plan) => {
                            if live.truncated || rows.iter().any(|r| r.area == GitChangeArea::Conflicts) {
                                return Err("Refresh a complete conflict-free repository before Trash".into());
                            }
                            plan.apply(&scope).map(|count| format!("Moved {count} reviewed untracked file(s) to Recycle Bin"))
                        }
                        ScopedAction::ResolveConflict(review, resolution) => review.apply(&scope, resolution),
                        ScopedAction::StashSave(plan, message) => plan.repository().save(&plan, &message),
                        ScopedAction::StashRestore(repository, target, mode) => repository.restore(&target, mode),
                        ScopedAction::Remote(action) => writer.run_scoped_remote(action, &branch, expected_upstream.as_deref()),
                        ScopedAction::SwitchBranch(target) => {
                            writer.switch_reviewed_branch(&target.name, &target.oid)?;
                            Ok(format!("Switched to branch {}", target.name))
                        }
                        ScopedAction::Commit(message) => {
                            let staged = |items: &[GitChangeRow]| items.iter().filter(|r| r.area == GitChangeArea::Staged).cloned().collect::<Vec<_>>();
                            if live.truncated || rows.iter().any(|r| r.area == GitChangeArea::Conflicts) || staged(&rows) != staged(&reviewed) {
                                return Err("Staged file list changed; review again".into());
                            }
                            writer.commit(&message).map(|oid| format!("Committed {oid}"))
                        }
                    }
                })();
                (result, load_scoped_view(&scope))
            }).await;
            owner.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.scoped_git.ticket != ticket { return; }
                view.scoped_git.busy = false;
                view.git_action_busy = false;
                if result.is_ok() {
                    if let (Some(message), Some(input)) = (&committed_message, &view.scoped_git.commit_input) {
                        if input.read(cx).query() == message { input.update(cx, |input, cx| input.clear(cx)); }
                    }
                }
                view.scoped_git.status = result.unwrap_or_else(|error| format!("Operation refused: {error}"));
                match fresh {
                    Ok((snapshot, branches)) => { view.scoped_git.snapshot = Some(snapshot); view.scoped_git.local_branches = branches; }
                    Err(error) => { view.scoped_git.snapshot = None; view.scoped_git.local_branches.clear(); view.scoped_git.status.push_str(&format!("; refresh failed: {error}")); }
                }
                view.refresh_git(cx); // parent may have a changed submodule pointer
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn prepare_scoped_stash_save(&mut self, expected: u64, cx: &mut Context<Self>) {
        if self.git_action_busy || self.scoped_git.busy || self.scoped_git.pending.is_some()
            || self.scoped_git.ticket != expected || self.editor_dirty(cx) {
            self.scoped_git.status = "Save editor buffers before Stash".into();
            cx.notify(); return;
        }
        let Some(scope) = self.scoped_git.scope.clone() else { return; };
        let Some(snapshot) = self.scoped_git.snapshot.as_ref() else { return; };
        let tracked: Vec<_> = snapshot.visible_rows("").into_iter().filter(|r| r.area != GitChangeArea::Untracked).collect();
        if snapshot.truncated || tracked.is_empty() || tracked.iter().any(|r| r.area == GitChangeArea::Conflicts) { return; }
        self.invalidate_scoped_file_diff();
        self.invalidate_scoped_git_conflict();
        self.scoped_git.busy = true;
        self.scoped_git.clear_delete_reviews();
        self.scoped_git.clear_stash_save_review();
        self.scoped_git.ticket = self.scoped_git.ticket.wrapping_add(1);
        let ticket = self.scoped_git.ticket;
        let generation = self.workspace_generation;
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                let plan = ScopedStashRepository::new(&scope)?.prepare_save()?;
                if plan.rows() != tracked.as_slice() {
                    return Err("Tracked changes changed; refresh Source Control".into());
                }
                Ok::<_, String>(plan)
            }).await;
            owner.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.scoped_git.ticket != ticket { return; }
                view.scoped_git.busy = false;
                match result {
                    Ok(plan) => {
                        view.scoped_git.stash_save_review = Some(plan);
                        let placeholder = tr(view.settings_menu_locale, "Stash description (optional)");
                        view.scoped_git.stash_message = Some(cx.new(|cx| QuickOpenInput::with_placeholder(placeholder, cx)));
                        view.scoped_git.status.clear();
                    }
                    Err(error) => view.scoped_git.status = format!("Stash review refused: {error}"),
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn confirm_scoped_stash_save(&mut self, expected: u64, cx: &mut Context<Self>) {
        if self.git_action_busy || self.scoped_git.busy || self.scoped_git.pending.is_some()
            || self.scoped_git.ticket != expected { return; }
        let Some(plan) = self.scoped_git.stash_save_review.clone() else { return; };
        let message = self.scoped_git.stash_message.as_ref().map(|input| input.read(cx).query().to_owned()).unwrap_or_default();
        if message.len() > 512 || message.contains(['\0', '\n', '\r']) {
            self.scoped_git.status = "Stash description must be a single line of at most 512 bytes".into();
            cx.notify(); return;
        }
        self.run_scoped_git_action(ScopedAction::StashSave(plan, message), expected, cx);
    }

    pub(super) fn run_scoped_stash_restore(&mut self, repository: ScopedStashRepository, target: StashTarget, mode: StashRestoreMode, ticket: u64, cx: &mut Context<Self>) -> bool {
        if !self.scoped_git.stash_route_is_current(repository.scope(), ticket) || self.git_action_busy { return false; }
        self.run_scoped_git_action(ScopedAction::StashRestore(repository, target, mode), ticket, cx);
        self.git_action_busy
    }

    fn prepare_scoped_discard(&mut self, selected: Vec<GitChangeRow>, expected: u64, filter_revision: u64, cx: &mut Context<Self>) {
        if self.git_action_busy || self.scoped_git.busy || self.scoped_git.pending.is_some()
            || self.scoped_git.ticket != expected || self.scoped_git.filter.revision() != filter_revision
            || self.scoped_git.selected_discard_rows() != selected || selected.is_empty() {
            return;
        }
        let Some(scope) = self.scoped_git.scope.clone() else { return; };
        let Some(snapshot) = self.scoped_git.snapshot.as_ref() else { return; };
        if snapshot.truncated || snapshot.visible_rows("").iter().any(|row| row.area == GitChangeArea::Conflicts)
            || self.editor_dirty(cx) {
            self.scoped_git.status = "Save editor buffers and resolve conflicts before discarding reviewed edits".into();
            cx.notify(); return;
        }
        let branch = snapshot.branch.clone();
        let paths = selected.iter().map(|row| row.relative.clone()).collect::<Vec<_>>();
        self.scoped_git.busy = true;
        self.scoped_git.clear_delete_reviews();
        self.scoped_git.ticket = self.scoped_git.ticket.wrapping_add(1);
        let ticket = self.scoped_git.ticket;
        let generation = self.workspace_generation;
        self.invalidate_scoped_file_diff();
        self.invalidate_scoped_git_conflict();
        let reviewed_rows = selected.clone();
        cx.spawn(async move |owner, cx| {
            let result = cx.background_spawn(async move {
                let live = GitSnapshot::load_scoped(&scope)?;
                let rows = live.visible_rows("");
                if live.branch != branch || live.truncated || rows.iter().any(|row| row.area == GitChangeArea::Conflicts)
                    || reviewed_rows.iter().any(|row| !rows.contains(row)) {
                    return Err("Git changes are stale; refresh and review again".to_owned());
                }
                GitActions::open_scoped(&scope)?.preview_reviewed_tracked_discard(&paths)
            }).await;
            owner.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.scoped_git.ticket != ticket { return; }
                view.scoped_git.busy = false;
                if view.scoped_git.filter.revision() == filter_revision
                    && view.scoped_git.selected_discard_rows() == selected {
                    match result {
                        Ok(plan) => { view.scoped_git.discard_review = Some((selected, plan)); view.scoped_git.status.clear(); }
                        Err(error) => { view.scoped_git.status = format!("Discard review refused: {error}"); }
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn confirm_scoped_discard(&mut self, expected: u64, filter_revision: u64, cx: &mut Context<Self>) {
        if self.git_action_busy || self.scoped_git.busy || self.scoped_git.pending.is_some()
            || self.scoped_git.ticket != expected || self.scoped_git.filter.revision() != filter_revision { return; }
        let Some((selected, plan)) = self.scoped_git.discard_review.take() else { return; };
        if selected != self.scoped_git.selected_discard_rows() || self.editor_dirty(cx) {
            self.scoped_git.status = "Selection or editor state changed; review again".into();
            cx.notify(); return;
        }
        self.run_scoped_git_action(ScopedAction::Discard(plan), expected, cx);
    }

    fn prepare_scoped_trash(&mut self, selected: Vec<GitChangeRow>, expected: u64, filter_revision: u64, cx: &mut Context<Self>) {
        if self.git_action_busy || self.scoped_git.busy || self.scoped_git.pending.is_some()
            || self.scoped_git.ticket != expected || self.scoped_git.filter.revision() != filter_revision
            || self.scoped_git.selected_trash_rows() != selected || selected.is_empty() { return; }
        let Some(scope) = self.scoped_git.scope.clone() else { return; };
        let Some(snapshot) = self.scoped_git.snapshot.as_ref() else { return; };
        if snapshot.truncated || snapshot.visible_rows("").iter().any(|row| row.area == GitChangeArea::Conflicts)
            || self.editor_dirty(cx) || selected.len() > 80 {
            self.scoped_git.status = "Save editor buffers and select 1–80 untracked files in a complete conflict-free repository".into();
            cx.notify(); return;
        }
        let branch = snapshot.branch.clone();
        let paths = selected.iter().map(|row| row.relative.clone()).collect::<Vec<_>>();
        self.scoped_git.clear_delete_reviews();
        self.scoped_git.clear_stash_save_review();
        self.scoped_git.busy = true;
        self.scoped_git.ticket = self.scoped_git.ticket.wrapping_add(1);
        let ticket = self.scoped_git.ticket;
        let generation = self.workspace_generation;
        self.invalidate_scoped_file_diff();
        self.invalidate_scoped_git_conflict();
        let reviewed = selected.clone();
        cx.spawn(async move |owner,cx| {
            let result = cx.background_spawn(async move {
                let live = GitSnapshot::load_scoped(&scope)?;
                let rows = live.visible_rows("");
                if live.branch != branch || live.truncated || rows.iter().any(|row| row.area == GitChangeArea::Conflicts)
                    || reviewed.iter().any(|row| !rows.contains(row)) {
                    return Err("Git changes are stale; refresh and review Trash again".to_owned());
                }
                ScopedUntrackedTrashPlan::prepare(&scope, &paths)
            }).await;
            owner.update(cx, |view,cx| {
                if view.workspace_generation != generation || view.scoped_git.ticket != ticket { return; }
                view.scoped_git.busy = false;
                if view.scoped_git.filter.revision() == filter_revision
                    && view.scoped_git.selected_trash_rows() == selected {
                    match result {
                        Ok(plan) => { view.scoped_git.trash_review = Some((selected,plan)); view.scoped_git.status.clear(); }
                        Err(error) => view.scoped_git.status = format!("Trash review refused: {error}"),
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn confirm_scoped_trash(&mut self, expected: u64, filter_revision: u64, cx: &mut Context<Self>) {
        if self.git_action_busy || self.scoped_git.busy || self.scoped_git.pending.is_some()
            || self.scoped_git.ticket != expected || self.scoped_git.filter.revision() != filter_revision { return; }
        let Some((selected, plan)) = self.scoped_git.trash_review.take() else { return; };
        if selected != self.scoped_git.selected_trash_rows() || self.editor_dirty(cx) {
            self.scoped_git.status = "Selection or editor state changed; review Trash again".into();
            cx.notify(); return;
        }
        self.run_scoped_git_action(ScopedAction::Trash(plan), expected, cx);
    }

    fn run_scoped_selected_batch(&mut self, selected: Vec<GitChangeRow>, stage: bool, expected: u64, filter_revision: u64, cx: &mut Context<Self>) {
        if self.scoped_git.ticket != expected || self.scoped_git.busy || self.scoped_git.pending.is_some() { return; }
        let Some(snapshot) = self.scoped_git.snapshot.as_ref() else { return; };
        if self.scoped_git.filter.revision() != filter_revision
            || self.scoped_git.selection.eligible(&self.scoped_git.filter.rows(snapshot), stage) != selected {
            self.scoped_git.status = "Git selection changed; review again".into();
            cx.notify(); return;
        }
        self.run_scoped_git_action(if stage { ScopedAction::Stage(selected) } else { ScopedAction::Unstage(selected) }, expected, cx);
    }

    fn run_scoped_group_batch(&mut self, area: GitChangeArea, rows: Vec<GitChangeRow>, expected: u64, filter_revision: u64, cx: &mut Context<Self>) {
        if self.scoped_git.ticket != expected || self.scoped_git.busy || self.scoped_git.pending.is_some() { return; }
        let Some(snapshot) = self.scoped_git.snapshot.as_ref() else { return; };
        if !self.scoped_git.filter.group_is_current(snapshot, area, &rows, filter_revision) {
            self.scoped_git.status = "Git filter or group changed; review again".into();
            cx.notify(); return;
        }
        let action = if area.can_stage() { ScopedAction::Stage(rows) } else if area.can_unstage() { ScopedAction::Unstage(rows) } else { return; };
        self.run_scoped_git_action(action, expected, cx);
    }

    fn select_scoped_git_row(&mut self, row: GitChangeRow, expected: u64, filter_revision: u64, toggle: bool, shift: bool, cx: &mut Context<Self>) {
        if self.git_action_busy || !self.scoped_git.visible_row_is_current(&row, expected, filter_revision) { return; }
        let Some(snapshot) = self.scoped_git.snapshot.as_ref() else { return; };
        if !self.scoped_git.selection.select(row.clone(), &self.scoped_git.filter.rows(snapshot), toggle, shift) { return; }
        self.scoped_git.clear_delete_reviews();
        self.git_original_request = self.git_original_request.wrapping_add(1);
        if toggle || shift {
            // Multi-select must not leave the previous single-file projection armed.
            self.invalidate_scoped_file_diff();
            self.invalidate_scoped_git_conflict();
            cx.notify();
        } else {
            self.preview_scoped_git_row(row, expected, filter_revision, cx);
        }
    }

    pub(super) fn resolve_scoped_conflict(&mut self, route: &ScopedGitDiffRoute, review: Arc<ScopedConflictReview>, resolution: ScopedConflictResolution, cx: &mut Context<Self>) {
        if self.git_action_busy || !self.scoped_git.diff_route_is_current(route)
            || route.row.area != GitChangeArea::Conflicts || review.scope() != &route.scope
            || review.relative() != route.row.relative || !review.can_resolve(resolution) {
            self.model.set_status("Conflict review is stale; select the unresolved file again");
            cx.notify(); return;
        }
        if self.editor_dirty(cx) {
            self.model.set_status("Save editor buffers and reopen the conflict review first");
            cx.notify(); return;
        }
        self.run_scoped_git_action(ScopedAction::ResolveConflict(review, resolution), route.ticket, cx);
    }

    fn open_scoped_all_changes(&mut self, expected: u64, cx: &mut Context<Self>) {
        let Some(scope) = self.scoped_git.scope.clone() else { return; };
        let route = ScopedGitAllChangesRoute { scope, ticket: expected };
        if self.git_action_busy || !self.scoped_git.all_changes_route_is_current(&route) {
            return;
        }
        self.open_git_all_changes_diff_for_scope(Some(route), cx);
    }

    fn preview_scoped_git_row(&mut self, row: GitChangeRow, expected: u64, filter_revision: u64, cx: &mut Context<Self>) {
        if !self.scoped_git.visible_row_is_current(&row, expected, filter_revision) || self.git_action_busy { return; }
        let Some(scope) = self.scoped_git.scope.clone() else { return; };
        let route = ScopedGitDiffRoute { scope, row: row.clone(), ticket: expected, filter_revision };
        if row.area == GitChangeArea::Conflicts {
            self.invalidate_scoped_file_diff();
            self.open_scoped_index_git_conflict(route, cx);
            return;
        }
        self.center_git_conflict_request = self.center_git_conflict_request.wrapping_add(1);
        self.center_git_conflict = None;
        self.center_git_diff_source = None;
        self.center_git_diff_hunk = None;
        self.center_git_diff_rows = Arc::new(Vec::new());
        self.git_file_diff_paging = None;
        self.load_git_file_diff_page(row.relative.clone(), Some(row.area), 0, Vec::new(), Some(route), cx);
        if let Some(page) = self.git_file_diff_paging.as_ref() {
            self.center_git_diff_source = Some(super::native_action_dialog_ui::GitDialogFileSource {
                workspace_generation: self.workspace_generation,
                source_ticket: page.source_ticket,
                relative: page.relative.clone(),
                area: page.area,
            });
            self.git_original_active = false;
            self.center_git_diff_scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
        }
        cx.notify();
    }

    fn open_scoped_git_original(&mut self, row: GitChangeRow, expected: u64, filter_revision: u64, cx: &mut Context<Self>) {
        if self.git_action_busy || !self.scoped_git.visible_row_is_current(&row, expected, filter_revision)
            || !matches!(row.area, GitChangeArea::Staged | GitChangeArea::Changes) { return; }
        let Some(scope) = self.scoped_git.scope.clone() else { return; };
        self.git_original_request = self.git_original_request.wrapping_add(1);
        let request = self.git_original_request;
        let generation = self.workspace_generation;
        let route = ScopedGitDiffRoute { scope, row, ticket: expected, filter_revision };
        let worker = route.clone();
        cx.spawn(async move |owner,cx| {
            let result = cx.background_spawn(async move {
                alera_gpui_desktop::git_inspect::read_scoped_git_original_snapshot(
                    &worker.scope, &worker.row.relative, worker.row.area,
                )
            }).await;
            owner.update(cx, |view,cx| {
                if view.workspace_generation != generation || view.git_original_request != request
                    || !view.scoped_git.diff_route_is_current(&route) || view.git_action_busy { return; }
                match result.and_then(|snapshot| view.git_original_tabs.open(snapshot)) {
                    Ok(_) => {
                        view.center_git_conflict_request = view.center_git_conflict_request.wrapping_add(1);
                        view.center_git_conflict = None;
                        view.active_git_compare_tab = None;
                        view.active_branch_range_tab = None;
                        view.center_git_diff_source = None;
                        view.git_original_active = true;
                        view.explorer_preview_active = false;
                        view.center_view = CenterView::Editor;
                        view.model.set_status("Opened immutable scoped Git original; editing and saving are disabled");
                    }
                    Err(error) => view.model.set_status(format!("Cannot open scoped Git original: {error}")),
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    pub(super) fn render_scoped_git_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ui = &self.scoped_git;
        let enabled = !ui.busy && ui.pending.is_none() && !self.git_action_busy;
        let ticket = ui.ticket;
        let locale = self.settings_menu_locale;
        let root = ui.pending.as_deref().or_else(|| ui.scope.as_ref().map(|s| s.repository_root())).or(ui.unavailable.as_deref()).map(|p| p.display().to_string()).unwrap_or_default();
        let snapshot = ui.snapshot.as_ref();
        let all_rows = snapshot.map(|s| s.visible_rows("")).unwrap_or_default();
        let rows = snapshot.map(|s| ui.filter.rows(s)).unwrap_or_default();
        let filter_revision = ui.filter.revision();
        let filtering = ui.filter.active();
        // Repository-wide operations always use the unfiltered snapshot.
        let can_commit = enabled && snapshot.is_some_and(|s| !s.truncated) && all_rows.iter().any(|r| r.area == GitChangeArea::Staged) && !all_rows.iter().any(|r| r.area == GitChangeArea::Conflicts);
        let mut panel = div().id("scoped-source-control").flex_1().min_h_0().min_w_0().flex().flex_col().overflow_hidden()
            .child(div().p_2().flex().flex_col().gap_1().border_b_1().border_color(rgb(BORDER))
                .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tr(locale,"Source Control")))
                .child(div().text_xs().text_color(rgb(MUTED)).child(root))
                .child(div().flex().items_center().gap_1()
                    .child(native_components::compact_action("scoped-git-refresh",tr(locale,"Refresh"),enabled && (ui.scope.is_some() || ui.unavailable.is_some())).on_click(cx.listener(|view,_,_,cx| view.refresh_scoped_git(cx))))
                    .child(native_components::compact_action("scoped-git-clear",tr(locale,"Clear Source Control Root"),enabled).on_click(cx.listener(|view,_,_,cx| view.clear_scoped_git_root(cx)))))
                .when(snapshot.is_some() && ui.scope.is_some(), |body| body.child(
                    native_components::compact_action("scoped-git-all-changes",tr(locale,"All Changes"),enabled && ui.unavailable.is_none())
                        .on_click(cx.listener(move |view,_,_,cx| view.open_scoped_all_changes(ticket,cx)))))
                .when_some(snapshot, |body,s| body.child(native_components::select_trigger("scoped-git-branch", format!("{}{}",s.branch,if s.truncated {" · truncated"} else {""}), false)
                    .compact().disabled(!enabled || ui.local_branches.is_empty())
                    .on_click(cx.listener(move |view,_,window,cx| view.open_scoped_branch_picker(ticket,window,cx)))))
                .when(ui.pending.is_some() || ui.busy, |body| body.child(div().text_xs().child("Loading repository…")))
                .when(!ui.status.is_empty(), |body| body.child(div().text_xs().child(ui.status.clone()))));
        if let Some(snapshot) = snapshot {
            let tracked = snapshot.upstream.is_some();
            let clean = !snapshot.truncated && all_rows.is_empty();
            let mut remote = div().px_2().py_1().flex().flex_col().gap_1().border_b_1().border_color(rgb(BORDER));
            if let Some(upstream) = &snapshot.upstream {
                remote = remote.child(div().text_xs().text_color(rgb(MUTED)).truncate().child(format!("{}  ↑{} ↓{}", upstream.name, upstream.ahead, upstream.behind)));
            } else if snapshot.upstream_configured {
                remote = remote.child(div().text_xs().text_color(rgb(MUTED)).child("Tracking ref unavailable; Fetch first"));
            }
            let controls = [
                ("scoped-git-fetch", "Fetch", ScopedRemoteAction::Fetch, enabled),
                ("scoped-git-pull", "Pull", ScopedRemoteAction::Pull, enabled && tracked && clean),
                ("scoped-git-push", "Push", ScopedRemoteAction::Push, enabled && tracked),
                ("scoped-git-sync", "Sync", ScopedRemoteAction::Sync, enabled && tracked && clean),
            ];
            let mut actions = div().flex().items_center().gap_1();
            for (id, label, action, available) in controls {
                actions = actions.child(native_components::compact_action(id,tr(locale,label),available).on_click(cx.listener(move |view,_,_,cx| {
                    view.run_scoped_git_action(ScopedAction::Remote(action),ticket,cx);
                })));
            }
            remote = remote.child(actions);
            if !snapshot.upstream_configured && snapshot.has_head_commit && ui.local_branches.iter().any(|branch| branch.name == snapshot.branch) {
                remote = remote.child(native_components::compact_action("scoped-git-publish",tr(locale,"Publish Branch"),enabled).on_click(cx.listener(move |view,_,_,cx| {
                    view.run_scoped_git_action(ScopedAction::Remote(ScopedRemoteAction::Publish),ticket,cx);
                })));
            }
            panel = panel.child(remote);
        }
        if let (Some(snapshot), Some(scope)) = (snapshot, ui.scope.as_ref()) {
            let scope = scope.clone();
            let can_save = enabled && snapshot.has_head_commit && !snapshot.truncated
                && all_rows.iter().any(|r| r.area == GitChangeArea::Changes || r.area == GitChangeArea::Staged)
                && !all_rows.iter().any(|r| r.area == GitChangeArea::Conflicts);
            panel = panel.child(div().px_2().py_1().flex().items_center().gap_1()
                .child(native_components::compact_action("scoped-git-stash-save",tr(locale,"Stash"),can_save && ui.stash_save_review.is_none())
                    .on_click(cx.listener(move |view,_,_,cx| view.prepare_scoped_stash_save(ticket,cx))))
                .child(native_components::compact_action("scoped-git-stash-list",tr(locale,"Restore Stash"),enabled)
                    .on_click(cx.listener(move |view,_,window,cx| view.open_scoped_git_stash_review(scope.clone(),ticket,window,cx)))));
        }
        if let Some(plan) = &ui.stash_save_review {
            panel = panel.child(div().id("scoped-stash-save-review").px_2().py_2().flex().flex_col().gap_1()
                .border_b_1().border_color(rgb(BORDER))
                .child(div().text_xs().child(tr(locale,"Stash all reviewed tracked changes? Untracked files stay in place.")))
                .child(div().id("scoped-stash-save-rows").max_h(px(120.)).overflow_y_scroll().flex().flex_col()
                    .children(plan.rows().iter().map(|row| div().text_xs().child(format!("{} {} {}",tr(locale,row.area.title()),row.label,row.relative.display())))))
                .when_some(ui.stash_message.clone(), |body,input| body.child(input))
                .child(div().flex().items_center().gap_1()
                    .child(native_components::compact_action("scoped-stash-confirm",tr(locale,"Confirm Stash"),enabled)
                        .on_click(cx.listener(move |view,_,_,cx| view.confirm_scoped_stash_save(ticket,cx))))
                    .child(native_components::compact_action("scoped-stash-cancel",tr(locale,"Cancel"),enabled)
                        .on_click(cx.listener(move |view,_,_,cx| {
                            if view.scoped_git.ticket == ticket && !view.scoped_git.busy {
                                view.scoped_git.clear_stash_save_review();
                                cx.notify();
                            }
                        })))));
        }
        if let Some(input) = ui.commit_input.clone() {
            panel = panel.child(div().p_2().flex().flex_col().gap_1()
                .child(div().border_1().border_color(rgb(BORDER)).rounded_md().p_1().child(input))
                .child(native_components::compact_action("scoped-git-commit",tr(locale,"Commit"),can_commit).on_click(cx.listener(move |view,_,_,cx| {
                    if let Some(input) = &view.scoped_git.commit_input {
                        let message = input.read(cx).query().to_owned();
                        if message.trim().is_empty() { view.scoped_git.status = "Enter a commit message".into(); cx.notify(); return; }
                        view.run_scoped_git_action(ScopedAction::Commit(message),ticket,cx);
                    }
                }))));
        }
        if let Some(input) = ui.filter_input.clone() {
            panel = panel.child(div().px_2().py_1().flex().flex_col().gap_1()
                .child(input)
                .when(filtering, |bar| bar.child(div().flex().items_center().gap_1()
                    .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(MUTED)).child(format!("{} / {}", rows.len(), all_rows.len())))
                    .child(native_components::compact_action("scoped-git-clear-filter",tr(locale,"Clear Filter"),true)
                        .on_click(cx.listener(move |view,_,_,cx| {
                            if view.scoped_git.ticket != ticket || view.scoped_git.filter.revision() != filter_revision { return; }
                            if let Some(input) = view.scoped_git.filter_input.clone() { input.update(cx, |input,cx| input.clear(cx)); }
                        }))))));
        }
        let stage_selected = ui.selection.eligible(&rows, true);
        let unstage_selected = ui.selection.eligible(&rows, false);
        let discard_selected = ui.selected_discard_rows();
        let trash_selected = ui.selected_trash_rows();
        let discard_enabled = enabled && snapshot.is_some_and(|s| !s.truncated)
            && !all_rows.iter().any(|row| row.area == GitChangeArea::Conflicts);
        if rows.iter().any(|row| ui.selection.contains(row)) {
            let mut actions = div().id("scoped-git-selection-actions").px_2().py_1().flex().flex_col().gap_1().border_b_1().border_color(rgb(BORDER));
            if !stage_selected.is_empty() {
                actions = actions.child(native_components::compact_action("scoped-git-stage-selected", format!("{} ({})", tr(locale, "Stage selected"), stage_selected.len()), enabled)
                    .on_click(cx.listener(move |view,_,_,cx| view.run_scoped_selected_batch(stage_selected.clone(),true,ticket,filter_revision,cx))));
            }
            if !unstage_selected.is_empty() {
                actions = actions.child(native_components::compact_action("scoped-git-unstage-selected", format!("{} ({})", tr(locale, "Unstage selected"), unstage_selected.len()), enabled)
                    .on_click(cx.listener(move |view,_,_,cx| view.run_scoped_selected_batch(unstage_selected.clone(),false,ticket,filter_revision,cx))));
            }
            if !discard_selected.is_empty() && ui.discard_review.is_none() {
                actions = actions.child(native_components::compact_action("scoped-git-review-discard",
                    format!("{} ({})", tr(locale, "Review Discard"), discard_selected.len()), discard_enabled)
                    .on_click(cx.listener(move |view,_,_,cx| view.prepare_scoped_discard(discard_selected.clone(),ticket,filter_revision,cx))));
            }
            if !trash_selected.is_empty() && ui.trash_review.is_none() {
                actions = actions.child(native_components::compact_action("scoped-git-review-trash",
                    format!("{} ({})", tr(locale, "Review Recycle Bin"), trash_selected.len()), discard_enabled && trash_selected.len() <= 80)
                    .on_click(cx.listener(move |view,_,_,cx| view.prepare_scoped_trash(trash_selected.clone(),ticket,filter_revision,cx))));
            }
            actions = actions.child(native_components::compact_action("scoped-git-clear-selection",tr(locale,"Clear Selection"),enabled)
                .on_click(cx.listener(move |view,_,_,cx| {
                    if view.scoped_git.ticket == ticket && view.scoped_git.filter.revision() == filter_revision && !view.scoped_git.busy {
                        view.scoped_git.selection.clear(); view.scoped_git.clear_delete_reviews(); cx.notify();
                    }
                })));
            panel = panel.child(actions);
        }
        if let Some((_, plan)) = &ui.discard_review {
            panel = panel.child(div().id("scoped-git-discard-review").px_2().py_2().flex().flex_col().gap_1()
                .border_b_1().border_color(rgb(BORDER))
                .child(div().text_xs().child(tr(locale, "Discard selected unstaged edits? This cannot be undone. Staged content and untracked files are kept.")))
                .child(div().id("scoped-git-discard-files").max_h(px(120.)).overflow_y_scroll().flex().flex_col()
                    .children(plan.files().iter().map(|file| {
                        div().text_xs().child(format!("{}  {}", if file.deleted {"D"} else {"M"}, file.relative.display()))
                    })))
                .child(div().flex().flex_wrap().items_center().gap_1()
                    .child(native_components::compact_action("scoped-git-confirm-discard",
                        format!("{} ({})",tr(locale,"Confirm Discard"),plan.files().len()),discard_enabled)
                        .on_click(cx.listener(move |view,_,_,cx| view.confirm_scoped_discard(ticket,filter_revision,cx))))
                    .child(native_components::compact_action("scoped-git-cancel-discard",tr(locale,"Cancel"),enabled)
                        .on_click(cx.listener(move |view,_,_,cx| {
                            if view.scoped_git.ticket == ticket && view.scoped_git.filter.revision() == filter_revision && !view.scoped_git.busy {
                                view.scoped_git.clear_delete_reviews();
                                cx.notify();
                            }
                        })))));
        }
        if let Some((_, plan)) = &ui.trash_review {
            let total: u64 = plan.files().iter().map(|file| file.size).sum();
            panel = panel.child(div().id("scoped-git-trash-review").px_2().py_2().flex().flex_col().gap_1()
                .border_b_1().border_color(rgb(BORDER))
                .child(div().text_xs().child(tr(locale, "Move only these untracked files to the Recycle Bin? No permanent-delete fallback.")))
                .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{} · {} bytes", plan.scope().repository_root().display(), total)))
                .child(div().id("scoped-git-trash-files").max_h(px(120.)).overflow_y_scroll().flex().flex_col()
                    .children(plan.files().iter().map(|file| div().text_xs().child(format!("{} · {} bytes", file.relative.display(), file.size)))))
                .child(div().flex().flex_wrap().items_center().gap_1()
                    .child(native_components::compact_action("scoped-git-confirm-trash",
                        format!("{} ({})",tr(locale,"Confirm Recycle Bin"),plan.files().len()),discard_enabled)
                        .on_click(cx.listener(move |view,_,_,cx| view.confirm_scoped_trash(ticket,filter_revision,cx))))
                    .child(native_components::compact_action("scoped-git-cancel-trash",tr(locale,"Cancel"),enabled)
                        .on_click(cx.listener(move |view,_,_,cx| {
                            if view.scoped_git.ticket == ticket && view.scoped_git.filter.revision() == filter_revision && !view.scoped_git.busy {
                                view.scoped_git.trash_review = None;
                                cx.notify();
                            }
                        })))));
        }
        let mut list = div().id("scoped-git-rows").flex_1().min_h_0().overflow_y_scroll().flex().flex_col();
        for area in [GitChangeArea::Conflicts,GitChangeArea::Staged,GitChangeArea::Changes,GitChangeArea::Untracked] {
            let group:Vec<_> = rows.iter().filter(|r| r.area == area).collect();
            if group.is_empty() { continue; }
            let mut header = div().px_2().py_1().bg(rgb(ACTIVE)).text_xs().flex().items_center().gap_1()
                .child(div().flex_1().min_w_0().truncate().child(format!("{} ({})",tr(locale,area.title()),group.len())));
            if area.can_stage() || area.can_unstage() {
                let batch = group.iter().map(|row| (**row).clone()).collect::<Vec<_>>();
                let label = match (area.can_stage(), filtering) {
                    (true, true) => "Stage Matching",
                    (false, true) => "Unstage Matching",
                    (true, false) => "Stage All",
                    (false, false) => "Unstage All",
                };
                header = header.child(native_components::compact_action(format!("scoped-git-{}-all",area.title()),
                    tr(locale,label), enabled && snapshot.is_some_and(|s| !s.truncated))
                    .on_click(cx.listener(move |view,_,_,cx| view.run_scoped_group_batch(area,batch.clone(),ticket,filter_revision,cx))));
            }
            list = list.child(header);
            for (index,row) in group.into_iter().enumerate() {
                let row = row.clone(); let preview = row.clone(); let open = row.clone();
                let external_target = ui.scope.as_ref().and_then(|scope| {
                    let relative = scope.to_workspace_relative(&row.relative)?;
                    Some(crate::native_external_editor_ui::SelectedExternalEditorTarget::ScopedGitChange {
                        scope: scope.clone(), row: row.clone(), relative, ticket, filter_revision,
                    })
                });
                let label = row.relative.to_string_lossy().into_owned();
                let id = format!("scoped-git-{}-{index}",area.title());
                let selected = ui.selection.contains(&row);
                let original = row.clone();
                let mut item = div().id(id.clone()).px_2().py_1().flex().items_center().gap_1().min_w_0()
                    .when(selected, |item| item.bg(rgb(ACTIVE)))
                    .child(div().flex_1().min_w_0().truncate().text_xs().cursor_pointer().child(label)
                        .on_mouse_down(gpui::MouseButton::Left,cx.listener(move |view,event:&gpui::MouseDownEvent,_,cx| {
                            let modifiers = event.modifiers;
                            view.select_scoped_git_row(preview.clone(),ticket,filter_revision,modifiers.control || modifiers.platform,modifiers.shift,cx);
                        })))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(row.label));
                item = item.child(native_components::compact_action(format!("{id}-open"),"Open",enabled).on_click(cx.listener(move |view,_,window,cx| {
                    if !view.scoped_git.visible_row_is_current(&open,ticket,filter_revision) { return; }
                    let relative = view.scoped_git.scope.as_ref().and_then(|scope| scope.to_workspace_relative(&open.relative));
                    if let Some(relative) = relative { let path = view.model.root().join(relative); view.open_explorer_file_in_alera(&path,window,cx); }
                })));
                if matches!(area, GitChangeArea::Staged | GitChangeArea::Changes) {
                    item = item.child(native_components::compact_action(format!("{id}-original"),tr(locale,"Open Original"),enabled)
                        .on_click(cx.listener(move |view,_,_,cx| view.open_scoped_git_original(original.clone(),ticket,filter_revision,cx))));
                }
                if area.can_stage() || area.can_unstage() {
                    item = item.child(native_components::compact_action(format!("{id}-action"),tr(locale,if area.can_stage(){"Stage (Git)"}else{"Unstage"}),enabled)
                        .on_click(cx.listener(move |view,_,_,cx| {
                            if !view.scoped_git.visible_row_is_current(&row,ticket,filter_revision) { return; }
                            let action = if area.can_stage() { ScopedAction::Stage(vec![row.clone()]) } else { ScopedAction::Unstage(vec![row.clone()]) };
                            view.run_scoped_git_action(action,ticket,cx);
                        })));
                }
                if let Some(target) = external_target.filter(|_| enabled) {
                    list = list.child(item.context_menu(Self::kit_selected_external_editor_menu(
                        cx.entity().downgrade(), target, self.workspace_generation,
                    )));
                } else {
                    list = list.child(item);
                }
            }
        }
        if rows.is_empty() && snapshot.is_some() {
            list = list.child(div().p_2().text_xs().child(tr(locale,if all_rows.is_empty() {"No changes"} else {"No matching changes"})));
        }
        panel = panel.child(list);
        panel
    }
}
