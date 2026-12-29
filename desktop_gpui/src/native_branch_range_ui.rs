//! Independent, pinned Classic-style two-ref comparisons. Reuses immutable
//! committed-file previews and Kit rows; no checkout, index or disk writes.
use super::*;
use crate::native_branch_picker_ui::{BranchPickerRow, BranchPickerViewport, FavoriteBranchRow, render_favorite_branch_picker_results};
use crate::native_compared_file_ui::{compared_all_files_row, compared_file_row, ComparedFileAction};
use crate::native_git_graph_compare_ui::{CachedGraphPreview, CenterBranchPatch, InlineComparedFileFilter};
use crate::native_git_compare_viewport::{CompareViewport, CompareViewportOwner};
use crate::native_git_compare_find_ui::CompareFindUi;
use alera_gpui_desktop::git_branch_compare::{compare_branch_range, compare_commit_files, compare_commit_range, compare_mcp_ref_range, range_comparison_root};
use alera_gpui_desktop::git_committed_preview_cache::CommittedPreviewCache;
use alera_gpui_desktop::git_committed_preview_queue::{CommittedPreviewQueue, CommittedPreviewRequest};
use alera_gpui_desktop::native_i18n::tr;
use std::rc::Rc;

#[path = "native_branch_reading_ui.rs"]
pub(crate) mod reading_ui;
#[path = "native_commit_tabs_ui.rs"]
mod commit_tabs_ui;

/// What a comparison tab shows. Both sides are immutable objects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ComparisonSource {
    Refs { base: String, head: String },
    /// Two commits, with the names the reader knows them by.
    Commits { base: String, head: String, names: (String, String) },
    /// One commit against its first parent, or one file of it.
    Commit { oid: String, subject: String, file: Option<PathBuf> },
}

impl ComparisonSource {
    fn title(&self, locale: alera_gpui_desktop::native_i18n::UiLocale) -> String {
        match self {
            Self::Refs { base, head } => format!("{} … {}", display_label(base), display_label(head)),
            Self::Commits { names: (base, head), .. } => format!("{} … {}", display_label(base), display_label(head)),
            Self::Commit { oid, file, .. } => {
                let short = oid.get(..7).unwrap_or(oid);
                match file.as_deref().and_then(Path::file_name) {
                    Some(name) => format!("{} {short}", name.to_string_lossy()),
                    None => tr(locale, "Commit {hash}").replace("{hash}", short),
                }
            }
        }
    }

    fn is_commit(&self) -> bool { matches!(self, Self::Commit { .. }) }

    fn is_file(&self) -> bool { matches!(self, Self::Commit { file: Some(_), .. }) }
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
impl NativeBranchRangeTab {
    /// The files that differ, or None while they are being read.
    pub(super) fn smoke_files(&self) -> Result<Option<Vec<String>>, String> {
        if let Some(error) = &self.error { return Err(error.clone()); }
        let snapshot = self.snapshot.as_ref();
        Ok(snapshot.map(|snapshot| snapshot.files.iter().map(|file| file.display_path()).collect()))
    }
}

/// Exact path first; a workspace inside a repository names its files from its
/// own folder, so a unique trailing match is accepted next.
fn compared_file_index(snapshot: &BranchFileComparison, path: &Path) -> Option<usize> {
    let position = |matches: &dyn Fn(&Path) -> bool| snapshot.files.iter().position(|file| {
        [&file.new_path, &file.old_path].into_iter().flatten().any(|candidate| matches(candidate))
    });
    position(&|candidate| candidate == path).or_else(|| position(&|candidate| candidate.ends_with(path)))
}

/// Leave only the file a commit tab was opened for. False when the commit has
/// it under another name, as file history can tell: then every file stays.
fn keep_compared_file(snapshot: &mut BranchFileComparison, path: &Path) -> bool {
    let Some(index) = compared_file_index(snapshot, path) else { return false; };
    snapshot.files = vec![snapshot.files.swap_remove(index)];
    true
}

pub(super) struct NativeBranchRangeTab {
    pub instance: u64,
    /// Replaced by the next preview of its pane until it is kept.
    pub(super) preview: bool,
    source: ComparisonSource,
    /// Nested repository below the workspace; None for the workspace's own.
    scope: Option<String>,
    /// Newest inventory read of this tab; an older answer is dropped.
    load_request: u64,
    root: Option<PathBuf>,
    snapshot: Option<Arc<BranchFileComparison>>,
    loading: bool,
    error: Option<String>,
    show_all: bool,
    selected: Option<usize>,
    file_request: u64,
    file_loading: bool,
    file_error: Option<String>,
    patch: Arc<CenterBranchPatch>,
    text: Option<String>,
    full: bool,
    split: bool,
    preview_queue: CommittedPreviewQueue,
    preview_cache: CommittedPreviewCache<CachedGraphPreview>,
    files_scroll: UniformListScrollHandle,
    file_filter: Rc<InlineComparedFileFilter>,
    patch_scroll: UniformListScrollHandle,
    hunk: Option<usize>,
    reading: reading_ui::Reading,
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
pub(super) struct BranchRangeSmokeState {
    pub(super) owner: CompareViewportOwner,
    pub(super) ticket: u64,
    pub(super) snapshot: Arc<BranchFileComparison>,
    pub(super) patch: Arc<CenterBranchPatch>,
    pub(super) text: String,
    pub(super) selected: usize,
    pub(super) full: bool,
    pub(super) split: bool,
    pub(super) files_scroll: UniformListScrollHandle,
}

#[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
impl NativeBranchRangeTab {
    pub(super) fn smoke_file_filter(&self) -> Rc<InlineComparedFileFilter> {
        self.file_filter.clone()
    }

    /// Inventory and loaded text of a whole commit, which shows all its files.
    pub(super) fn smoke_commit(&self) -> Option<(Arc<BranchFileComparison>, String)> {
        if self.loading || self.file_loading || !self.show_all || !self.is_commit() { return None; }
        Some((self.snapshot.clone()?, self.text.clone()?))
    }

    /// Compared tips and files, also when no file differs.
    pub(super) fn smoke_inventory(&self) -> Option<Arc<BranchFileComparison>> {
        if self.loading || self.file_loading { None } else { self.snapshot.clone() }
    }

    /// Why this tab shows nothing yet, for the timeout report.
    pub(super) fn smoke_status(&self) -> String {
        let source = match &self.source {
            ComparisonSource::Refs { base, head } => format!("{base}..{head}"),
            ComparisonSource::Commits { base, head, .. } => format!("{base}..{head}"),
            ComparisonSource::Commit { oid, file, .. } => format!("{oid} {file:?}"),
        };
        format!("{source} scope={:?} files={:?} selected={:?} loading={}/{} error={:?}/{:?}", self.scope,
            self.snapshot.as_ref().map(|snapshot| snapshot.files.len()), self.selected, self.loading, self.file_loading, self.error, self.file_error)
    }

    pub(super) fn smoke_state(&self) -> Option<BranchRangeSmokeState> {
        if self.loading || self.file_loading { return None; }
        Some(BranchRangeSmokeState {
            owner: CompareViewportOwner::BranchRange(self.instance, self.file_request),
            ticket: self.file_request,
            snapshot: self.snapshot.clone()?,
            patch: self.patch.clone(),
            text: self.text.clone()?,
            selected: self.selected?,
            full: self.full,
            split: self.split,
            files_scroll: self.files_scroll.clone(),
        })
    }
}

const MAX_COMPARISON_TABS: usize = 8;

fn branch_key(name: &str, remote: bool) -> String {
    format!("refs/{}/{}", if remote { "remotes" } else { "heads" }, name)
}

fn branch_label(reference: &str) -> String {
    if let Some(name) = reference.strip_prefix("refs/remotes/") {
        format!("Remote: {name}")
    } else {
        reference.strip_prefix("refs/heads/").unwrap_or(reference).to_owned()
    }
}

fn display_label(reference: &str) -> String {
    let label = branch_label(reference);
    if label.chars().count() > 36 { format!("{}…", label.chars().take(35).collect::<String>()) } else { label }
}

impl NativeBranchRangeTab {
    fn new(instance: u64, source: ComparisonSource, scope: Option<String>, file_filter: Rc<InlineComparedFileFilter>) -> Self {
        Self {
            instance, preview: false, source, scope, load_request: 0, root: None, snapshot: None,
            loading: false, error: None, show_all: false, selected: None, file_request: 0, file_loading: false,
            file_error: None, patch: Arc::new(CenterBranchPatch::default()),
            text: None, full: false, split: false, preview_queue: Default::default(), preview_cache: Default::default(),
            files_scroll: UniformListScrollHandle::new(), file_filter, patch_scroll: UniformListScrollHandle::new(), hunk: None,
            reading: Default::default(),
        }
    }

    pub(super) fn title(&self, locale: alera_gpui_desktop::native_i18n::UiLocale) -> String {
        self.source.title(locale)
    }

    pub(super) fn is_commit(&self) -> bool { self.source.is_commit() }

    /// Current pinned file inventory plus immutable resident previews.
    /// A loading/failed selected preview never substitutes stale selected text.
    pub(super) fn mcp_loaded_diff_snapshot(&self, generation: u64) -> Option<String> {
        if self.loading || self.error.is_some() { return None; }
        let snapshot = self.snapshot.as_ref()?;
        let selected = if !self.file_loading && self.file_error.is_none() {
            self.selected.zip(self.text.as_deref())
        } else {
            None
        };
        alera_gpui_desktop::git_committed_preview_cache::loaded_comparison_text(
            snapshot, generation, &self.preview_cache, selected,
            |preview| preview.text.as_str(), alera_core::mcp_editor::MAX_EDITOR_CHARS,
        )
    }
}

pub(super) struct BranchRangeDraft {
    ticket: u64,
    generation: u64,
    /// The graph surface the dialog was opened from.
    request: u64,
    scope: Option<String>,
    base: String,
    head: String,
    editing_base: bool,
    query: Entity<QuickOpenInput>,
    viewport: Rc<BranchPickerViewport>,
}

fn default_pair(branches: &[String], current: Option<&str>, selected: Option<&str>) -> Option<(String, String)> {
    let exists = |reference: &str| branches.iter().any(|branch| branch == reference);
    let base = if exists("refs/heads/main") { "refs/heads/main" }
        else if let Some(current) = current.filter(|name| exists(name)) { current }
        else { branches.first()?.as_str() };
    let head = selected.filter(|name| *name != base && exists(name))
        .or_else(|| current.filter(|name| *name != base && exists(name)))
        .or_else(|| branches.iter().find(|name| name.as_str() != base).map(String::as_str))?;
    Some((base.to_owned(), head.to_owned()))
}

impl Workbench {
    fn branch_range_draft_current(&self, ticket: u64, generation: u64) -> bool {
        self.workspace_generation == generation && self.git_branch_range_draft.as_ref().is_some_and(|draft| {
                draft.ticket == ticket && draft.generation == generation
                    && draft.scope == self.graph_scope(draft.request)
                    && draft.viewport.is_active()
            })
    }

    fn dismiss_branch_range_draft(&mut self, ticket: u64, cx: &mut Context<Self>) {
        if self.git_branch_range_draft.as_ref().is_some_and(|draft| draft.ticket == ticket) {
            if let Some(draft) = self.git_branch_range_draft.take() { draft.viewport.close(); }
            cx.notify();
        }
    }

    pub(super) fn open_branch_range_dialog(&mut self, request: u64, initial_head: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) { return; }
        let Some(history) = self.graph_history(request) else { return; };
        let mut branches = history.branches.iter().map(|row| branch_key(&row.name, row.remote)).collect::<Vec<_>>();
        branches.sort();
        branches.dedup();
        let current = history.branches.iter().find(|row| row.current && !row.remote).map(|row| branch_key(&row.name, false));
        let selected = initial_head.or_else(|| self.git_history_options.selected_ref.clone())
            .map(|name| if name.starts_with("refs/") { name } else { branch_key(&name, false) });
        let Some((mut base, mut head)) = default_pair(&branches, current.as_deref(), selected.as_deref()) else {
            self.model.set_info_status(tr(self.settings_menu_locale, "At least two existing branches are required"));
            cx.notify(); return;
        };
        // A branch context menu seeds the reviewed branch even when it is main.
        if let Some(selected) = selected.as_ref().filter(|reference| branches.contains(reference)) {
            if &base == selected { std::mem::swap(&mut base, &mut head); }
        }
        self.next_branch_range_id = self.next_branch_range_id.wrapping_add(1);
        let ticket = self.next_branch_range_id;
        let generation = self.workspace_generation;
        let locale = self.settings_menu_locale;
        let query = cx.new(|cx| QuickOpenInput::with_placeholder(tr(locale, "Search local or remote branches..."), cx));
        cx.observe(&query, |_: &mut Workbench, _, cx| cx.notify()).detach();
        self.git_branch_range_draft = Some(BranchRangeDraft {
            ticket, generation, request, scope: self.graph_scope(request),
            base, head, editing_base: false, query: query.clone(),
            viewport: Rc::new(BranchPickerViewport::new()),
        });
        let owner = cx.entity().downgrade();
        let first_focus = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let content = owner.upgrade().map(|entity| entity.update(cx, |view, cx| {
                if first_focus.replace(false) && view.branch_range_draft_current(ticket, generation) {
                    window.focus(&query.read(cx).focus_handle(cx), cx);
                }
                let height = (f32::from(window.viewport_size().height) - 174.).clamp(200., 440.);
                view.render_branch_range_draft(ticket, generation, height, cx)
            })).unwrap_or_else(|| div().into_any_element());
            let cancel = owner.clone();
            let close = owner.clone();
            let cancel_query = query.clone();
            let width = (f32::from(window.viewport_size().width) - 48.).clamp(280., 540.);
            dialog.title(tr(locale, "Compare Branches")).w(px(width)).centered().close_button(true).overlay_closable(true)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, window, cx| {
                    if !cancel_query.update(cx, |input, cx| input.form_action_ready(window, cx)) { return false; }
                    let _ = cancel.update(cx, |view, cx| view.dismiss_branch_range_draft(ticket, cx));
                    true
                })
                .on_close(move |_, _, cx| { let _ = close.update(cx, |view, cx| view.dismiss_branch_range_draft(ticket, cx)); })
                .child(content)
        });
        cx.notify();
    }

    fn render_branch_range_draft(&self, ticket: u64, generation: u64, height: f32, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        if !self.branch_range_draft_current(ticket, generation) {
            return div().p_2().child(tr(locale, "Git Graph context changed. Reopen Compare Branches.")).into_any_element();
        }
        let draft = self.git_branch_range_draft.as_ref().unwrap();
        let viewport = draft.viewport.clone();
        let raw = draft.query.read(cx).query().to_owned();
        viewport.sync_query(&raw);
        let needle = raw.trim().to_lowercase();
        let active = if draft.editing_base { &draft.base } else { &draft.head };
        let rows = self.graph_history(draft.request).map(|history| history.branches.as_slice()).unwrap_or_default();
        let matched = rows.iter().filter_map(|row| {
            let key = branch_key(&row.name, row.remote);
            if !row.name.to_lowercase().contains(&needle) && !key.to_lowercase().contains(&needle) { return None; }
            Some(FavoriteBranchRow {
                branch: BranchPickerRow { name: row.name.clone(), remote: row.remote, label: branch_label(&key) },
                current: &key == active, favorite: self.graph_favorites_for(draft.request).contains(&if row.remote { key } else { row.name.clone() }),
            })
        }).collect::<Vec<_>>();
        let matched_count = matched.len();
        let entries = Rc::new(viewport.entries(matched));
        let owner = cx.entity().downgrade();
        let tree_owner = owner.clone();
        let select_viewport = viewport.clone();
        let query = draft.query.clone();
        let selecting_base = draft.editing_base;
        let count = rows.len();
        let can_submit = draft.base != draft.head
            && rows.iter().any(|row| branch_key(&row.name, row.remote) == draft.base)
            && rows.iter().any(|row| branch_key(&row.name, row.remote) == draft.head);
        let list = if matched_count == 0 {
            div().flex_1().p_2().text_xs().text_color(rgb(MUTED)).child(tr(locale, "No matching branches")).into_any_element()
        } else {
            render_favorite_branch_picker_results("branch-range-refs", entries, &viewport, false, false,
                move |row, window, cx| {
                    if !query.update(cx, |input, cx| input.form_action_ready(window, cx))
                        || !select_viewport.can_select(&raw, query.read(cx).query()) { return; }
                    let reference = branch_key(&row.name, row.remote);
                    let _ = owner.update(cx, |view, cx| {
                        if !view.branch_range_draft_current(ticket, generation)
                            || !view.git_branch_range_draft.as_ref().and_then(|draft| view.graph_history(draft.request)).is_some_and(|history| history.branches.iter().any(|row| branch_key(&row.name,row.remote) == reference)) { return; }
                        let draft = view.git_branch_range_draft.as_mut().unwrap();
                        if draft.editing_base != selecting_base { return; }
                        if selecting_base { draft.base = reference; } else { draft.head = reference; }
                        cx.notify();
                    });
                }, |_, _, _| {}, move |cx| { let _ = tree_owner.update(cx, |_, cx| cx.notify()); }, None)
        };
        let slot = |base: bool, value: &str, active: bool, cx: &mut Context<Self>| {
            div().flex().flex_col().gap_1().flex_1().min_w_0()
                .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, if base { "Base branch" } else { "Compare branch" })))
                .child(native_components::choice_button(("branch-range-slot", usize::from(base)), display_label(value), active, true)
                    .w_full().tooltip(tr_message(locale, &branch_label(value))).on_click(cx.listener(move |view, _, window, cx| {
                        if !view.branch_range_draft_current(ticket, generation) { return; }
                        let draft = view.git_branch_range_draft.as_mut().unwrap();
                        if !draft.query.update(cx, |input, cx| input.form_action_ready(window, cx)) { return; }
                        draft.editing_base = base;
                        draft.query.update(cx, |input, cx| input.clear(cx));
                        draft.viewport.scroll_handle().scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                        window.focus(&draft.query.read(cx).focus_handle(cx), cx);
                        cx.notify();
                    })))
        };
        div().id("branch-range-dialog").h(px(height)).w_full().p_2().flex().flex_col().gap_2().min_h_0()
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Compare changes on the target branch since its merge base with the base branch (A...B).")))
            .child(div().flex().items_end().gap_2()
                .child(slot(true, &draft.base, draft.editing_base, cx))
                .child(icon_button("branch-range-swap", UiIcon::GitCompare, tr(locale, "Swap base and compare branches"), false)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if !view.branch_range_draft_current(ticket, generation) { return; }
                        let draft = view.git_branch_range_draft.as_mut().unwrap();
                        if !draft.query.update(cx, |input, cx| input.form_action_ready(window, cx)) { return; }
                        std::mem::swap(&mut draft.base, &mut draft.head);
                        cx.notify();
                    })))
                .child(slot(false, &draft.head, !draft.editing_base, cx)))
            .child(draft.query.clone())
            .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{} · {matched_count} / {count}", tr(locale, if draft.editing_base { "Select base branch" } else { "Select compare branch" }))))
            .child(list)
            .child(div().flex().items_center().justify_end().gap_2().flex_shrink_0()
                .when(draft.base == draft.head, |row| row.child(div().flex_1().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Choose different branches."))))
                .child(native_components::action_button("branch-range-cancel", tr(locale, "Cancel"), false, false)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if view.git_branch_range_draft.as_ref().is_some_and(|draft| draft.ticket == ticket) {
                            view.dismiss_branch_range_draft(ticket, cx);
                            window.close_dialog(cx);
                        }
                    })))
                .child(native_components::action_button("branch-range-compare-beside", tr(locale, "Open in Other Pane"), false, false)
                    .disabled(!can_submit).on_click(cx.listener(move |view, _, window, cx| {
                        if !view.branch_range_draft_current(ticket, generation) { return; }
                        let draft = view.git_branch_range_draft.as_ref().unwrap();
                        if !draft.query.update(cx, |input, cx| input.form_action_ready(window, cx)) { return; }
                        let base = draft.base.clone(); let head = draft.head.clone(); let scope = draft.scope.clone();
                        if view.open_branch_range_tab_with_mode(base, head, scope, true, cx) {
                            view.dismiss_branch_range_draft(ticket, cx);
                            window.close_dialog(cx);
                        }
                    })))
                .child(native_components::action_button("branch-range-compare", tr(locale, "Compare"), true, false)
                    .disabled(!can_submit).on_click(cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                        if !view.branch_range_draft_current(ticket, generation) { return; }
                        let draft = view.git_branch_range_draft.as_ref().unwrap();
                        if !draft.query.update(cx, |input, cx| input.form_action_ready(window, cx)) { return; }
                        let base = draft.base.clone(); let head = draft.head.clone(); let scope = draft.scope.clone();
                        let beside = Self::is_open_beside_modifier(&event.modifiers());
                        if view.open_branch_range_tab_with_mode(base, head, scope, beside, cx) {
                            view.dismiss_branch_range_draft(ticket, cx);
                            window.close_dialog(cx);
                        }
                    }))))
            .into_any_element()
    }

    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    pub(super) fn open_branch_range_tab(&mut self, base: String, head: String, scope: Option<String>, cx: &mut Context<Self>) -> bool {
        self.open_branch_range_tab_with_mode(base, head, scope, false, cx)
    }

    pub(super) fn open_branch_range_tab_with_mode(&mut self, base: String, head: String, scope: Option<String>, beside: bool, cx: &mut Context<Self>) -> bool {
        if base == head { return false; }
        if !self.start_branch_range_tab(base, head, scope, None, cx) {
            return false;
        }
        if beside {
            if let Some(instance) = self.active_branch_range_tab {
                let identity = WorkbenchTabIdentity::GitBranchCompare(instance);
                self.move_non_editor_tab_beside(&identity, cx);
            }
        }
        true
    }

    pub(super) fn start_branch_range_tab(&mut self, base: String, head: String, scope: Option<String>, mcp: Option<NativeMcpUiCommand>, cx: &mut Context<Self>) -> bool {
        self.start_comparison_tab(ComparisonSource::Refs { base, head }, scope, mcp, cx).is_some()
    }

    fn focus_comparison_tab(&mut self, instance: u64, cx: &mut Context<Self>) {
        let identity = WorkbenchTabIdentity::GitBranchCompare(instance);
        self.reveal_git_tab(&identity, cx);
        // Commits open like files do. Only a branch comparison starts pinned.
        if self.git_branch_range_tabs.iter().any(|tab| tab.instance == instance && !tab.source.is_commit()) {
            self.mixed_tabs.set_pinned(&identity, true);
        }
        self.save_mixed_pane_layout(cx);
    }

    fn start_comparison_tab(&mut self, source: ComparisonSource, scope: Option<String>, mcp: Option<NativeMcpUiCommand>, cx: &mut Context<Self>) -> Option<u64> {
        if self.git_branch_range_tabs.iter().filter(|tab| !tab.source.is_commit()).count() >= MAX_COMPARISON_TABS {
            self.model.set_status("Close an older branch comparison tab first (limit 8)"); cx.notify(); return None;
        }
        if mcp.is_some() && !self.allow_terminal_handoff(cx) { return None; }
        let instance = self.add_comparison_tab(source, scope, cx);
        self.focus_comparison_tab(instance, cx);
        self.load_comparison_tab(instance, mcp, cx);
        Some(instance)
    }

    /// The comparison of two commits for a view of another worktree. A newer
    /// one takes the place of `previous`.
    pub(super) fn review_commits(
        &mut self, previous: Option<u64>, base: String, head: String, names: (String, String), cx: &mut Context<Self>,
    ) -> u64 {
        let source = ComparisonSource::Commits { base, head, names };
        if let Some(previous) = previous {
            if self.git_branch_range_tabs.iter().any(|tab| tab.instance == previous && tab.source == source && tab.error.is_none()) {
                return previous;
            }
            self.retire_branch_range_viewports(previous);
            self.git_branch_range_tabs.retain(|tab| tab.instance != previous);
        }
        let instance = self.add_comparison_tab(source, None, cx);
        self.load_comparison_tab(instance, None, cx);
        instance
    }

    /// Add a tab without reading Git.
    fn add_comparison_tab(&mut self, source: ComparisonSource, scope: Option<String>, cx: &mut Context<Self>) -> u64 {
        self.next_branch_range_id = self.next_branch_range_id.wrapping_add(1);
        let instance = self.next_branch_range_id;
        let file_filter = InlineComparedFileFilter::new(self.settings_menu_locale, cx);
        self.git_branch_range_tabs.push(NativeBranchRangeTab::new(instance, source, scope, file_filter));
        instance
    }

    fn load_comparison_tab(&mut self, instance: u64, mcp: Option<NativeMcpUiCommand>, cx: &mut Context<Self>) {
        let Some(tab) = self.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance) else { return; };
        tab.loading = true;
        tab.load_request = tab.load_request.wrapping_add(1);
        let (request, source, scope) = (tab.load_request, tab.source.clone(), tab.scope.clone());
        let mcp_ticket = mcp.as_ref().map(|_| {
            self.mcp_compare_busy = true;
            self.mcp_compare_request = self.mcp_compare_request.wrapping_add(1);
            self.mcp_compare_request
        });
        let from_mcp = mcp.is_some();
        let workspace = self.model.root().to_path_buf();
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move {
                if let (true, ComparisonSource::Refs { base, head }) = (from_mcp, &source) {
                    return compare_mcp_ref_range(&workspace, base, head, scope.as_deref()).map(|(root, snapshot)| (root, snapshot, true));
                }
                let root = range_comparison_root(&workspace, scope.as_deref())?;
                let mut one_file = true;
                let snapshot = match &source {
                    ComparisonSource::Refs { base, head } => compare_branch_range(&root, base, head)?,
                    ComparisonSource::Commits { base, head, .. } => compare_commit_range(&root, base, head)?,
                    ComparisonSource::Commit { oid, file, .. } => {
                        let mut snapshot = compare_commit_files(&root, oid)?;
                        if let Some(file) = file { one_file = keep_compared_file(&mut snapshot, file); }
                        snapshot
                    }
                };
                Ok::<_, String>((root, snapshot, one_file))
            }).await;
            view.update(cx, |view, cx| {
                let current = view.workspace_generation == generation && mcp_ticket.is_none_or(|ticket| view.mcp_compare_request == ticket);
                if mcp_ticket == Some(view.mcp_compare_request) { view.mcp_compare_busy = false; }
                let mut loaded = false;
                let mut visible = false;
                if current {
                    if let Some(tab) = view.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance && tab.load_request == request) {
                        tab.loading = false;
                        match result {
                            Ok((root, snapshot, one_file)) => {
                                if let (false, ComparisonSource::Commit { file, .. }) = (one_file, &mut tab.source) { *file = None; }
                                let has_files = !snapshot.files.is_empty();
                                let show_all = tab.source.is_commit() && !tab.source.is_file();
                                tab.root = Some(root);
                                tab.snapshot = Some(Arc::new(snapshot));
                                loaded = true;
                                if has_files && show_all { view.load_branch_range_all(instance, cx); }
                                else if has_files { view.load_branch_range_file(instance, 0, cx); }
                            }
                            Err(error) => tab.error = Some(error),
                        }
                        visible = view.mixed_panes.active_in(view.mixed_panes.focused_pane()) == Some(&WorkbenchTabIdentity::GitBranchCompare(instance));
                    }
                }
                if let Some(command) = mcp {
                    let applied = current && loaded && visible;
                    if let Some(bridge) = view.mcp_ui_bridge.as_mut() {
                        let _ = bridge.complete(&command.request_id, applied, None,
                            if applied { None } else if !current || !visible { Some("not_visible") } else { Some("git_compare_failed") });
                    }
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    pub(super) fn retire_branch_range_viewports(&mut self, instance: u64) {
        let belongs = |owner: CompareViewportOwner| matches!(owner, CompareViewportOwner::BranchRange(id, _) if id == instance);
        self.git_compare_page_restore.retain(|owner, _| !belongs(*owner));
        self.git_compare_viewports.retain(|key, _| !belongs(key.owner));
        self.git_compare_find.retain(|owner, find| {
            if belongs(*owner) { find.retire(); false } else { true }
        });
    }

    pub(super) fn load_branch_range_all(&mut self, instance: u64, cx: &mut Context<Self>) {
        let generation = self.workspace_generation;
        let Some(tab) = self.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance) else { return; };
        let (Some(root), Some(snapshot)) = (tab.root.clone(), tab.snapshot.clone()) else { return; };
        if snapshot.files.is_empty()
            || (tab.show_all && (tab.file_loading || tab.text.is_some()))
        {
            return;
        }
        tab.preview_queue.cancel();
        tab.reading = Default::default();
        tab.file_request = tab.file_request.wrapping_add(1);
        let ticket = tab.file_request;
        tab.show_all = true;
        tab.selected = None;
        tab.file_loading = true;
        tab.file_error = None;
        tab.patch = Arc::new(CenterBranchPatch::default());
        tab.text = None;
        tab.hunk = None;
        tab.patch_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        tab.preview_cache.bind(generation, &snapshot);
        let worker = if let Some(preview) = tab.preview_cache.get_all(generation, &snapshot) {
            tab.text = Some(preview.text.clone());
            tab.patch = preview.patch.clone();
            tab.file_loading = false;
            None
        } else {
            tab.preview_queue.enqueue(CommittedPreviewRequest::new_all(
                generation, ticket, root, snapshot, true,
            ))
        };
        self.retire_branch_range_viewports(instance);
        if let Some(worker) = worker {
            self.start_branch_range_preview(instance, worker, cx);
        }
        cx.notify();
    }

    pub(super) fn load_branch_range_file(&mut self, instance: u64, index: usize, cx: &mut Context<Self>) {
        let generation = self.workspace_generation;
        let Some(tab) = self.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance) else { return; };
        let (Some(root), Some(snapshot)) = (tab.root.clone(), tab.snapshot.clone()) else { return; };
        if index >= snapshot.files.len()
            || (!tab.show_all && tab.selected == Some(index) && (tab.file_loading || tab.text.is_some())) { return; }
        tab.preview_queue.cancel();
        tab.reading = Default::default();
        tab.file_request = tab.file_request.wrapping_add(1);
        let ticket = tab.file_request;
        tab.show_all = false;
        tab.selected = Some(index);
        tab.file_loading = true;
        tab.file_error = None;
        tab.patch = Arc::new(CenterBranchPatch::default());
        tab.text = None;
        tab.hunk = None;
        tab.patch_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        tab.preview_cache.bind(generation, &snapshot);
        let cached = tab.preview_cache.get(generation, &snapshot, index);
        let full = tab.full;
        let worker = if let Some(preview) = cached {
            tab.text = Some(preview.text.clone());
            tab.patch = preview.patch.clone();
            tab.file_loading = false;
            None
        } else {
            tab.preview_queue.enqueue(CommittedPreviewRequest::new(
                generation, ticket, root, snapshot, index, true, false,
            ).with_full(full))
        };
        self.retire_branch_range_viewports(instance);
        if let Some(worker) = worker {
            self.start_branch_range_preview(instance, worker, cx);
        } else {
            self.ensure_branch_range_full(instance, cx);
        }
        cx.notify();
    }

    fn ensure_branch_range_full(&mut self, instance: u64, cx: &mut Context<Self>) {
        let generation = self.workspace_generation;
        let Some(tab) = self.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance) else { return; };
        let (Some(root), Some(snapshot), Some(index)) = (tab.root.clone(), tab.snapshot.clone(), tab.selected) else { return; };
        if !tab.full || tab.file_loading || !tab.patch.full_deferred()
            || tab.preview_queue.contains(generation, tab.file_request, &snapshot, index, true, false) { return; }
        let request = CommittedPreviewRequest::new(generation, tab.file_request, root, snapshot, index, true, false).with_full(true);
        if let Some(worker) = tab.preview_queue.enqueue(request) {
            self.start_branch_range_preview(instance, worker, cx);
        }
        cx.notify();
    }

    pub(super) fn set_branch_range_mode(&mut self, instance: u64, ticket: u64, expected: &Arc<CenterBranchPatch>,
        full: Option<bool>, split: Option<bool>, cx: &mut Context<Self>) {
        let Some(tab) = self.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance && tab.file_request == ticket
            && !tab.file_loading && Arc::ptr_eq(&tab.patch, expected)) else { return; };
        if let Some(full) = full {
            tab.full = full;
            if !full { tab.preview_queue.cancel(); }
        }
        if let Some(split) = split { tab.split = split; }
        self.ensure_branch_range_full(instance, cx);
        cx.notify();
    }

    pub(super) fn request_branch_range_page(&mut self, instance: u64, ticket: u64, expected: &Arc<CenterBranchPatch>,
        page: usize, search: bool, cx: &mut Context<Self>) {
        self.request_branch_range_page_with_change(instance, ticket, expected, page, search, None, cx);
    }

    pub(super) fn request_branch_range_page_with_change(&mut self, instance: u64, ticket: u64, expected: &Arc<CenterBranchPatch>,
        page: usize, search: bool, change: Option<usize>, cx: &mut Context<Self>) {
        let generation = self.workspace_generation;
        let Some(tab) = self.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance && tab.file_request == ticket
            && !tab.file_loading && tab.full && Arc::ptr_eq(&tab.patch, expected)) else { return; };
        if expected.full_page.is_none_or(|info| page == info.page || page >= info.page_count()) { return; }
        let (Some(root), Some(snapshot), Some(index)) = (tab.root.clone(), tab.snapshot.clone(), tab.selected) else { return; };
        if tab.preview_queue.contains(generation, ticket, &snapshot, index, true, false) { return; }
        let request = CommittedPreviewRequest::new(generation, ticket, root, snapshot, index, true, false).with_page(page);
        let request = if search { request.for_search_page() } else if let Some(change) = change {
            request.for_change_page(change)
        } else { request };
        if let Some(worker) = tab.preview_queue.enqueue(request) {
            self.start_branch_range_preview(instance, worker, cx);
        }
        cx.notify();
    }

    pub(super) fn branch_range_navigation(&self, instance: u64, ticket: u64, split: bool) -> Option<(Arc<CenterBranchPatch>, bool)> {
        let tab = self.git_branch_range_tabs.iter().find(|tab| tab.instance == instance && tab.file_request == ticket
            && !tab.file_loading && tab.full && tab.split == split)?;
        tab.patch.full_page?;
        tab.patch.full_index.as_ref()?;
        Some((tab.patch.clone(), tab.preview_queue.manual_page_pending(ticket)))
    }

    pub(super) fn cancel_branch_range_search_page(&mut self, instance: u64, ticket: u64) {
        if let Some(tab) = self.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance && tab.file_request == ticket) {
            tab.preview_queue.cancel_search_page_except(ticket, None);
        }
    }

    pub(super) fn refresh_branch_range_paged_find(&mut self, instance: u64, ticket: u64, find: &CompareFindUi,
        viewport: &CompareViewport, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance && tab.file_request == ticket && tab.full) else { return false; };
        let patch = tab.patch.clone();
        let (Some(page), Some(index)) = (patch.full_page, patch.full_index.as_ref()) else { return false; };
        let target = find.refresh_paged(index.clone(), page.page, viewport, window, cx);
        if tab.preview_queue.cancel_search_page_except(ticket, target) { cx.notify(); }
        if let Some(target) = target {
            self.request_branch_range_page(instance, ticket, &patch, target, true, cx);
        }
        true
    }

    fn start_branch_range_preview(&mut self, instance: u64, request: CommittedPreviewRequest, cx: &mut Context<Self>) {
        let Some(tab) = self.git_branch_range_tabs.iter().find(|tab| tab.instance == instance) else { return; };
        let base = if !request.all_files && request.full && !tab.file_loading && tab.file_request == request.ticket
            && !tab.show_all && tab.selected == Some(request.index) && (tab.patch.full_deferred() || request.page.is_some()) {
            tab.text.clone().map(|text| (text, tab.patch.clone()))
        } else { None };
        let upgrading = base.is_some();
        let worker = request.clone();
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move { CachedGraphPreview::load(&worker, base) }).await;
            view.update(cx, |view, cx| {
                let owner = CompareViewportOwner::BranchRange(instance, request.ticket);
                let Some(tab) = view.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance) else { return; };
                if !tab.preview_queue.finish(&request) { return; }
                let mut restore = None;
                let search_current = !request.is_search_page() || (tab.full && view.git_compare_find.get(&owner)
                    .is_some_and(|find| find.wants_page(request.page, cx)));
                let selection_matches = if request.all_files {
                    tab.show_all && tab.selected.is_none()
                } else {
                    !tab.show_all && tab.selected == Some(request.index)
                };
                if view.workspace_generation == request.generation && !request.cancelled() && search_current
                    && tab.file_request == request.ticket && selection_matches
                    && tab.snapshot.as_ref().is_some_and(|snapshot| Arc::ptr_eq(snapshot, &request.snapshot)) {
                    tab.file_loading = false;
                    match result {
                        Ok(preview) => {
                            tab.file_error = None;
                            if request.all_files {
                                tab.preview_cache.insert_all(request.generation, &request.snapshot, preview.clone());
                            } else {
                                tab.preview_cache.insert(request.generation, &request.snapshot, request.index, preview.clone(), preview.retained_bytes);
                            }
                            tab.text = Some(preview.text.clone());
                            if request.page.is_some() {
                                restore = Some((preview.patch.clone(), tab.split));
                            }
                            tab.patch = preview.patch.clone();
                        }
                        Err(error) => {
                            tab.file_error = Some(error);
                            if upgrading && request.page.is_none() { tab.full = false; }
                            if request.is_search_page() {
                                if let Some(find) = view.git_compare_find.get(&owner) { find.reject_page(request.page, cx); }
                            }
                        }
                    }
                }
                let next = tab.preview_queue.start_next();
                if let Some((patch, split)) = restore {
                    view.restore_compare_page(owner, request.change_ordinal, &patch, split);
                }
                if let Some(next) = next { view.start_branch_range_preview(instance, next, cx); }
                cx.notify();
            }).ok();
        }).detach();
    }


    fn open_branch_range_original(&mut self, instance: u64, index: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.git_branch_range_tabs.iter().find(|tab| tab.instance == instance) else { return; };
        let (Some(root), Some(snapshot)) = (tab.root.clone(), tab.snapshot.clone()) else { return; };
        let expected = snapshot.clone();
        let generation = self.workspace_generation;
        self.git_original_request = self.git_original_request.wrapping_add(1);
        let request = self.git_original_request;
        cx.spawn(async move |view, cx| {
            let result = cx.background_spawn(async move { open_compared_original_snapshot(&root, &snapshot, index) }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_original_request != request
                    || !view.git_branch_range_tabs.iter().any(|tab| tab.instance == instance && tab.snapshot.as_ref().is_some_and(|snapshot| Arc::ptr_eq(snapshot, &expected))) { return; }
                match result.and_then(|original| view.git_original_tabs.open(original)) {
                    Ok(_) => {
                        // Preserve both underlying mixed selections. The
                        // original is a temporary primary read-only surface.
                        view.uncover_workspace();
                        view.git_original_active = true;
                        view.explorer_preview_active = false;
                        view.center_git_conflict_request = view.center_git_conflict_request.wrapping_add(1);
                        view.center_git_conflict = None;
                        view.center_view = CenterView::Editor;
                        view.mixed_panes.focus_pane(PaneSlot::Primary);
                        view.model.set_status("Opened immutable merge-base original");
                    }
                    Err(error) => view.model.set_status(format!("Cannot open comparison original: {error}")),
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    fn jump_branch_range_hunk(&mut self, instance: u64, ticket: u64, expected: &Arc<CenterBranchPatch>, next: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance && tab.file_request == ticket && Arc::ptr_eq(&tab.patch, expected) && !tab.file_loading) else { return; };
        if let Some((hunk, row)) = tab.patch.hunk_target(tab.hunk, next) {
            tab.hunk = Some(hunk);
            tab.patch_scroll.scroll_to_item(row, gpui::ScrollStrategy::Center);
            cx.notify();
        }
    }

    pub(super) fn render_branch_range_tab(&mut self, instance: u64, pane_width: f32, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        // Restored commit tabs are read when they are first shown.
        if self.git_branch_range_tabs.iter().any(|tab| tab.instance == instance && !tab.loading && tab.snapshot.is_none() && tab.error.is_none()) {
            self.load_comparison_tab(instance, None, cx);
        }
        let locale = self.settings_menu_locale;
        let Some(tab) = self.git_branch_range_tabs.iter().find(|tab| tab.instance == instance) else {
            return div().child(tr(locale, "Comparison closed")).into_any_element();
        };
        let generation = self.workspace_generation;
        let snapshot = tab.snapshot.clone();
        let count = snapshot.as_ref().map_or(0, |snapshot| snapshot.files.len());
        let show_all = tab.show_all;
        let selected = tab.selected;
        let patch = tab.patch.clone();
        let title = tab.title(locale);
        let subject = match &tab.source { ComparisonSource::Commit { subject, .. } => Some(subject.clone()), _ => None };
        let single_file = tab.source.is_file();
        let ticket = tab.file_request;
        let owner = CompareViewportOwner::BranchRange(instance, ticket);
        let compact = self.mixed_panes.has_secondary() || pane_width < 720.;
        // A tab of one file has no other files to choose from.
        let inline_files = !single_file && native_compared_file_ui::committed_files_inline(pane_width);
        let file_picker = !single_file && !inline_files;
        let loading = tab.loading;
        let file_loading = tab.file_loading;
        let error = tab.error.clone();
        let file_error = tab.file_error.clone();
        let ready = !loading && !file_loading && tab.text.is_some() && (selected.is_some() || show_all);
        let (full, split) = patch.displayed_modes(!show_all && tab.full, tab.split);
        let busy = if show_all {
            snapshot.as_ref().is_some_and(|snapshot| {
                tab.preview_queue.contains_all(generation, ticket, snapshot, true)
            })
        } else {
            snapshot.as_ref().zip(selected).is_some_and(|(snapshot, index)| {
                tab.preview_queue.contains(generation, ticket, snapshot, index, true, false)
            })
        };
        let full_available = !show_all && ready && (patch.projection.full_rows.is_some() || patch.full_deferred());
        let full_selected = !show_all && (full || (tab.full && patch.full_deferred() && busy));
        let split_available = ready && (full || patch.projection.split_rows.is_some());
        let file_label = if show_all {
            format!("{} ({count})", tr(locale, "All changes"))
        } else {
            selected.and_then(|index| snapshot.as_ref()?.files.get(index)).map(|file| file.display_path()).unwrap_or_default()
        };
        let read_only = self.read_only_view;
        let review = matches!(tab.source, ComparisonSource::Commits { .. });
        let open_target = (!show_all && ready && !read_only)
            .then(|| {
                let root = tab.root.as_ref()?;
                let relative = selected
                    .and_then(|index| snapshot.as_ref()?.files.get(index))
                    .and_then(|file| file.working_relative_path())?;
                alera_gpui_desktop::git_branch_compare::resolve_compared_worktree_file(
                    self.model.root(),
                    root,
                    relative,
                )
                .map(|_| (root.clone(), relative.to_path_buf()))
            })
            .flatten();
        let open_snapshot = snapshot.clone();
        let toolbar_controls: &[&str] = match (file_picker, open_target.is_some()) {
            (false, false) => &["file", "content", "layout"],
            (false, true) => &["file", "content", "layout", "open", "beside"],
            (true, false) => &["file", "picker", "content", "layout"],
            (true, true) => &["file", "picker", "content", "layout", "open", "beside"],
        };
        let mode_notice = (!show_all && ready).then(|| patch.projection.full_error.clone()).flatten();
        let page_info = (!show_all && ready && full).then_some(patch.full_page).flatten();
        let fallback_empty = tab.text.as_ref().is_some_and(|text| text.is_empty());
        let patch_scroll = tab.patch_scroll.clone();
        let files_scroll = tab.files_scroll.clone();
        let filter = tab.file_filter.clone();
        let hunk = tab.hunk;
        let (reading_bar, reading_body) = if ready { self.reading_ui(tab, cx) } else { (None, None) };
        let reading_visible = reading_body.is_some();
        let shared_patch = if ready && !reading_visible { self.render_committed_projection(&patch, full, split, owner, !inline_files, window, cx) } else { None };
        let patch_count = if ready && !reading_visible && shared_patch.is_none() { patch.rows.len() } else { 0 };
        let previous = patch.hunk_target(hunk, false).is_some();
        let next = patch.hunk_target(hunk, true).is_some();
        let prev_patch = patch.clone();
        let next_patch = patch.clone();
        let hunk_label = format!("{} {}/{}", tr(locale, "Hunk"), hunk.map_or(0, |hunk| hunk + 1), patch.hunks.len());
        let full_patch = patch.clone();
        let split_patch = patch.clone();
        let page_patch = patch.clone();
        let summary = snapshot.as_ref().map(|s| format!("{} {} | {} {} / {} {} | {} -> {}", s.files.len(), tr(locale, "files"), s.ahead, tr(locale, "ahead"), s.behind, tr(locale, "behind"), s.merge_base_oid.get(..8).unwrap_or("-"), s.target_oid.get(..8).unwrap_or("-"))).unwrap_or_default();

        let picker_snapshot = snapshot.clone();
        let all_snapshot = snapshot.clone();
        let all_owner = cx.entity().downgrade();
        let all_row = (inline_files && count > 0).then(|| {
            compared_all_files_row(("branch-range-all", instance as usize), count, show_all, locale, move |_, cx| {
                let Some(expected) = all_snapshot.clone() else { return; };
                let _ = all_owner.update(cx, |view, cx| {
                    if view.workspace_generation == generation
                        && view.git_branch_range_tabs.iter().any(|tab| tab.instance == instance && tab.snapshot.as_ref().is_some_and(|other| Arc::ptr_eq(other, &expected)))
                    {
                        view.load_branch_range_all(instance, cx);
                    }
                });
            })
        });
        let indices = snapshot.as_ref().filter(|_| inline_files).map(|snapshot|
            filter.sync(&snapshot.files,selected,&files_scroll,cx)).unwrap_or_default();
        let filtered_count = indices.len();
        let filter_controls = inline_files.then(||filter.controls(&format!("range-files-filter-{instance}"),filtered_count,count,self.settings_menu_locale,cx));
        let files = if let Some(snapshot) = snapshot.filter(|_| inline_files) {
            let list_filter=filter.clone();
            gpui::uniform_list(("branch-range-files", instance as usize), filtered_count,
                cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                    if view.workspace_generation != generation || !view.git_branch_range_tabs.iter().any(|tab| tab.instance == instance && tab.snapshot.as_ref().is_some_and(|other| Arc::ptr_eq(other, &snapshot))) {
                        return Vec::new();
                    }
                    range.filter_map(|position| indices.get(position).copied())
                        .filter_map(|index| snapshot.files.get(index).map(|file| (index,file)))
                        .map(|(index,file)| {
                            let expected = snapshot.clone();
                            let owner = cx.entity().downgrade();
                            let row_filter=list_filter.clone();
                            compared_file_row(ui_locale(cx), index, file, !show_all && selected == Some(index), true, !read_only, move |action, _, cx| {
                                let _ = owner.update(cx, |view,cx| {
                                    if view.workspace_generation != generation || !view.git_branch_range_tabs.iter().any(|tab| tab.instance == instance && tab.snapshot.as_ref().is_some_and(|other| Arc::ptr_eq(other,&expected))) || !row_filter.accepts(index,cx) { return; }
                                    match action {
                                        ComparedFileAction::Preview => view.load_branch_range_file(instance,index,cx),
                                        ComparedFileAction::Original => view.open_branch_range_original(instance,index,cx),
                                    }
                                });
                            })
                        }).collect::<Vec<_>>()
                })).track_scroll(&files_scroll).flex_1().min_h_0().w_full().into_any_element()
        } else { div().into_any_element() };
        div().id(("branch-range-tab", instance as usize)).flex_1().min_w_0().min_h_0().flex().flex_col().bg(rgb(BG))
            // A view of another worktree names what it compares itself.
            .when(!review, |panel| panel.child(div().h(px(if compact { 30. } else { 36. })).px_3().flex_shrink_0().flex().items_center().gap_2().border_b_1().border_color(rgb(BORDER))
                .child(icon(UiIcon::GitCompare, 15., TEXT))
                .child(div().min_w_0().truncate().text_sm().child(title))
                .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(MUTED)).children(subject))
                .when(!read_only, |bar| bar.child(icon_button(("branch-range-tab-beside", instance as usize), UiIcon::PanelRight, tr(locale, "Open in Other Pane"), false)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.move_non_editor_tab_beside(&WorkbenchTabIdentity::GitBranchCompare(instance), cx);
                    }))))
                .child(icon_button(("branch-range-tab-close", instance as usize), UiIcon::Close, tr(locale, "Close comparison"), false)
                    .on_click(cx.listener(move |view, _, _, cx| view.close_mixed_tab(&WorkbenchTabIdentity::GitBranchCompare(instance), cx))))))
            .child(div().h(px(28.)).px_3().flex_shrink_0().flex().items_center().text_xs().text_color(rgb(MUTED)).truncate().child(tr_message(locale, &summary)))
            .when(loading, |panel| panel.child(div().p_3().text_sm().child(tr(locale, "Loading immutable comparison..."))))
            .when_some(error.clone(), |panel, error| panel.child(div().p_3().text_sm().child(tr_message(locale, &error))))
            .when(!loading && count == 0 && error.is_none(), |panel| panel.child(div().p_3().text_sm().child(tr(locale, "No changed files"))))
            .when(count > 0, |panel| panel.child(div().flex_1().min_h_0().min_w_0().flex()
                .when(inline_files, |panel| panel.child(div().min_h_0().min_w_0().flex().flex_col().border_color(rgb(BORDER))
                    .w(px(if compact { 144. } else { 248. })).max_w(gpui::relative(if compact { 0.32 } else { 0.4 }))
                    .flex_shrink_0().border_r_1()
                    .when_some(all_row, |panel, row| panel.child(div().border_b_1().border_color(rgb(BORDER)).child(row)))
                    .when_some(filter_controls, |panel, controls| panel.child(controls))
                    .when(filtered_count>0,|panel|panel.child(files))
                    .when(filtered_count==0,|panel|panel.child(div().p_2().text_xs().text_color(rgb(MUTED)).child(tr(locale, "No matching files"))))))
                .child(div().flex_1().min_h_0().min_w_0().flex().flex_col()
                    .when(ready || (!inline_files && count > 0), |pane| pane.child(
                        native_git_compare_viewport::compare_toolbar_row(&format!("range-{instance}-mode"), toolbar_controls)
                            .h(px(28.)).min_w_0().px_1().flex_shrink_0().flex().items_center().gap_1()
                            .border_b_1().border_color(rgb(BORDER))
                            .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(TEXT)).child(file_label))
                            .when(file_picker, |bar| bar.child(icon_button(
                                format!("range-files-{instance}"), UiIcon::List, tr(locale, "Changed files"), false,
                            ).w(px(24.)).h(px(24.)).flex_shrink_0()
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    let Some(snapshot) = picker_snapshot.clone() else { return; };
                                    let expected = snapshot.clone();
                                    view.open_committed_file_picker(snapshot, selected, show_all,
                                        move |view| view.workspace_generation == generation
                                            && view.git_branch_range_tabs.iter().any(|tab| tab.instance == instance
                                                && tab.snapshot.as_ref().is_some_and(|snapshot| Arc::ptr_eq(snapshot, &expected))),
                                        move |view, index, action, cx| match action {
                                            ComparedFileAction::Preview => view.load_branch_range_file(instance, index, cx),
                                            ComparedFileAction::Original => view.open_branch_range_original(instance, index, cx),
                                        },
                                        move |view, cx| view.load_branch_range_all(instance, cx),
                                        window, cx);
                                }))))
                            .child(icon_button(format!("range-content-{instance}"),
                                if full_selected { UiIcon::File } else { UiIcon::GitCompare },
                                tr(locale, if full_selected { "Differences only" } else { "Full file" }), full_selected)
                                .w(px(24.)).h(px(24.)).flex_shrink_0().disabled(!full_available)
                                .when(full_available, |button| button.on_click(cx.listener(move |view, _, _, cx| {
                                    if view.workspace_generation == generation {
                                        view.set_branch_range_mode(instance, ticket, &full_patch, Some(!full_selected), None, cx);
                                    }
                                }))))
                            .child(icon_button(format!("range-layout-{instance}"),
                                if split { UiIcon::GridView } else { UiIcon::List },
                                tr(locale, if split { "Unified view" } else { "Side-by-side view" }), split)
                                .w(px(24.)).h(px(24.)).flex_shrink_0().disabled(!split_available)
                                .when(split_available, |button| button.on_click(cx.listener(move |view, _, _, cx| {
                                    if view.workspace_generation == generation {
                                        view.set_branch_range_mode(instance, ticket, &split_patch, None, Some(!split), cx);
                                    }
                                }))))
                            .when_some(open_target, |bar, (open_root, open_relative)| {
                                let open_expected = open_snapshot.clone();
                                let beside_expected = open_snapshot.clone();
                                let beside_root = open_root.clone();
                                let beside_relative = open_relative.clone();
                                bar.child(icon_button(
                                    format!("range-open-{instance}"),
                                    UiIcon::File,
                                    tr(locale, "Open File"),
                                    false,
                                )
                                .w(px(24.)).h(px(24.)).flex_shrink_0()
                                .on_click(cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                                    let Some(expected) = open_expected.as_ref() else { return; };
                                    if view.workspace_generation != generation
                                        || !view.git_branch_range_tabs.iter().any(|tab| tab.instance == instance
                                            && tab.snapshot.as_ref().is_some_and(|snapshot| Arc::ptr_eq(snapshot, expected)))
                                    {
                                        return;
                                    }
                                    let Some(path) = alera_gpui_desktop::git_branch_compare::resolve_compared_worktree_file(
                                        view.model.root(),
                                        &open_root,
                                        &open_relative,
                                    ) else {
                                        view.model.set_status("Worktree file is missing or cannot be opened; no Git original was modified");
                                        cx.notify();
                                        return;
                                    };
                                    if Self::is_open_beside_modifier(&event.modifiers()) {
                                        if view.open_file_beside(&path, window, cx) {
                                            view.persist_session();
                                        }
                                    } else if view.open_main_working_editor_path(&path, cx).is_ok() {
                                        view.persist_session();
                                    } else {
                                        view.model.set_status("Worktree file is missing or cannot be opened; no Git original was modified");
                                    }
                                    cx.notify();
                                })))
                                .child(icon_button(
                                    format!("range-beside-{instance}"),
                                    UiIcon::PanelRight,
                                    tr(locale, "Open in Other Pane"),
                                    false,
                                )
                                .w(px(24.)).h(px(24.)).flex_shrink_0()
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    let Some(expected) = beside_expected.as_ref() else { return; };
                                    if view.workspace_generation != generation
                                        || !view.git_branch_range_tabs.iter().any(|tab| tab.instance == instance
                                            && tab.snapshot.as_ref().is_some_and(|snapshot| Arc::ptr_eq(snapshot, expected)))
                                    {
                                        return;
                                    }
                                    let Some(path) = alera_gpui_desktop::git_branch_compare::resolve_compared_worktree_file(
                                        view.model.root(),
                                        &beside_root,
                                        &beside_relative,
                                    ) else {
                                        view.model.set_status("Worktree file is missing or cannot be opened; no Git original was modified");
                                        cx.notify();
                                        return;
                                    };
                                    if view.open_file_beside(&path, window, cx) {
                                        view.persist_session();
                                    }
                                    cx.notify();
                                })))
                            })))
                    .when_some(reading_bar, |pane, bar| pane.child(bar))
                    .when_some(reading_body, |pane, body| pane.child(body))
                    .when(!reading_visible, |pane| pane
                        .when_some(page_info, |pane, page| {
                            let expected = page_patch.clone();
                            pane.child(self.render_committed_page_controls(&format!("range-{instance}"), &page_patch, page, busy,
                                move |view, target, cx| {
                                    if view.workspace_generation == generation {
                                        view.request_branch_range_page(instance, ticket, &expected, target, false, cx);
                                    }
                                }, cx))
                        })
                        .when(ready && busy && page_info.is_none(), |pane| pane.child(div().px_2().py_1().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Loading full file..."))))
                        .when_some(mode_notice, |pane, notice| pane.child(div().px_2().py_1().text_xs().text_color(rgb(MUTED)).child(format!("{}: {notice}", tr(locale, "Full file unavailable")))))
                        .when_some(shared_patch, |pane, content| pane.child(content))
                        .when(patch_count > 0, |pane| pane.child(div().h(px(30.)).px_2().flex_shrink_0().flex().items_center().gap_2()
                            .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(MUTED)).child(tr(locale, "Committed differences - read-only")))
                            .child(div().text_xs().text_color(rgb(MUTED)).child(tr_message(locale, &hunk_label)))
                            .child(icon_button(("branch-range-prev", instance as usize), UiIcon::ChevronUp, tr(locale, "Previous hunk"), false).disabled(!previous)
                                .on_click(cx.listener(move |view, _, _, cx| view.jump_branch_range_hunk(instance,ticket,&prev_patch,false,cx))))
                            .child(icon_button(("branch-range-next", instance as usize), UiIcon::ChevronDown, tr(locale, "Next hunk"), false).disabled(!next)
                                .on_click(cx.listener(move |view, _, _, cx| view.jump_branch_range_hunk(instance,ticket,&next_patch,true,cx))))))
                        .when(file_loading, |panel| panel.child(div().p_2().text_xs().child(tr(locale, "Loading file differences..."))))
                        .when_some(file_error, |panel,error| panel.child(div().p_2().text_xs().child(tr_message(locale, &error))))
                        .when(ready && patch_count == 0 && fallback_empty, |panel| panel.child(div().p_2().text_xs().child(tr(locale, "No textual differences"))))
                        .when(patch_count > 0 && !file_loading, |panel| panel.child(
                            gpui::uniform_list(("branch-range-patch",instance as usize), patch_count,
                                cx.processor(move |view, range: std::ops::Range<usize>, _, _| {
                                    if view.workspace_generation != generation || !view.git_branch_range_tabs.iter().any(|tab| tab.instance == instance && tab.file_request == ticket && Arc::ptr_eq(&tab.patch,&patch)) { return Vec::new(); }
                                    range.filter_map(|index| patch.rows.get(index)).map(|line| {
                                        div().h(px(21.)).px_2().flex().items_center().gap_1().font_family("JetBrains Mono").text_xs().whitespace_nowrap()
                                            .when(line.hunk.is_some(), |row| row.bg(rgb(0x28364a)))
                                            .child(div().w(px(44.)).flex_shrink_0().text_color(rgb(MUTED)).child(line.old.map_or_else(String::new,|n|n.to_string())))
                                            .child(div().w(px(44.)).flex_shrink_0().text_color(rgb(MUTED)).child(line.new.map_or_else(String::new,|n|n.to_string())))
                                            .child(div().min_w_0().text_color(rgb(native_action_dialog_ui::git_patch_line_color(&line.text))).child(line.text.clone()))
                                            .into_any_element()
                                    }).collect::<Vec<_>>()
                                })).track_scroll(&patch_scroll).flex_1().min_h_0().w_full()
                        ))))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_pair_preserves_distinct_local_and_remote_refs() {
        let refs = vec!["refs/heads/main".to_owned(), "refs/heads/topic".to_owned(), "refs/remotes/origin/topic".to_owned()];
        assert_eq!(default_pair(&refs, Some("refs/heads/topic"), Some("refs/remotes/origin/topic")), Some((refs[0].clone(),refs[2].clone())));
        assert!(default_pair(&refs[..1], Some(&refs[0]), None).is_none());
    }
}
