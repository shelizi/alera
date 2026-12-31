//! Read-only, bounded, virtualized branch-tip Diff in the mixed Git History tab.
//! It does not replace an Editor buffer or own a Terminal/Host session.

use super::*;
use std::rc::Rc;
use crate::native_git_compare_viewport::CompareViewportOwner;
use alera_gpui_desktop::git_branch_compare::CommittedFileProjection;
use alera_gpui_desktop::git_file_split_diff::{
    align_git_file_patch, project_unified_patch, FullFilePageInfo, GitSplitDiffView,
};
use alera_gpui_desktop::native_i18n::tr;
use crate::native_compared_file_ui::{compared_all_files_row, compared_file_row, matches_comparison_snapshot, ComparedFileAction, ComparedFileStatus, CommittedFilePickerResults};

/// Parsed once by the comparison background reader; uniform-list renders
/// these owned rows without rescanning the Git patch on every GPUI frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CenterBranchPatchRow {
    pub(super) text: String,
    pub(super) old: Option<usize>,
    pub(super) new: Option<usize>,
    pub(super) hunk: Option<(usize, usize)>,
}

pub(super) fn parse_center_branch_patch_rows(patch: &str) -> Vec<CenterBranchPatchRow> {
    const ROW_LIMIT: usize = 8192;
    let mut rows = native_action_dialog_ui::parse_git_diff_rows(patch, ROW_LIMIT + 1)
        .into_iter()
        .map(|row| {
            let mut text = row.text.chars().take(4097).collect::<String>();
            if text.chars().count() > 4096 {
                text = text.chars().take(4096).collect();
                text.push_str(" ... row clipped");
            }
            CenterBranchPatchRow {
                text,
                old: row.old,
                new: row.new,
                hunk: row.hunk,
            }
        })
        .collect::<Vec<_>>();
    if rows.len() > ROW_LIMIT {
        rows.truncate(ROW_LIMIT);
        rows.push(CenterBranchPatchRow {
            text: "... preview row limit reached".to_owned(),
            old: None,
            new: None,
            hunk: None,
        });
    }
    rows
}

/// Immutable patch and hunk index share the same lifetime. The worker builds
/// this once; drawing the toolbar and moving to adjacent hunks are O(1).
#[derive(Clone, Debug, Default)]
pub(super) struct CenterBranchPatch {
    pub(super) rows: Arc<Vec<CenterBranchPatchRow>>,
    pub(super) hunks: Arc<Vec<usize>>,
    pub(super) projection: CommittedFileProjection,
    pub(super) full_page: Option<FullFilePageInfo>,
    pub(super) full_index: Option<Arc<alera_gpui_desktop::git_file_split_diff::PagedFullFileIndex>>,
}

impl CenterBranchPatch {
    pub(super) fn parse(patch: &str) -> Self {
        let mut parsed = Self::from_rows(parse_center_branch_patch_rows(patch));
        let aligned = align_git_file_patch(patch);
        parsed.projection.structured = project_unified_patch(patch, &aligned.rows).map(Arc::new);
        parsed
    }

    fn differences(patch: &str) -> Self {
        Self {
            projection: CommittedFileProjection::differences(patch),
            ..Self::from_rows(parse_center_branch_patch_rows(patch))
        }
    }

    fn differences_all(patch: &str) -> Self {
        Self {
            projection: CommittedFileProjection::differences_all(patch),
            ..Self::from_rows(parse_center_branch_patch_rows(patch))
        }
    }

    #[cfg(test)]
    pub(super) fn with_full(patch: &str, full: Result<GitSplitDiffView, String>) -> Self {
        Self::differences(patch).upgrade_full(full)
    }

    fn upgrade_full(mut self, full: Result<GitSplitDiffView, String>) -> Self {
        self.projection = self.projection.with_full(full);
        self
    }

    pub(super) fn full_deferred(&self) -> bool {
        self.projection.full_deferred
    }

    pub(super) fn displayed_modes(&self, want_full: bool, want_split: bool) -> (bool, bool) {
        self.projection.displayed_modes(want_full, want_split)
    }

    fn from_rows(rows: Vec<CenterBranchPatchRow>) -> Self {
        let hunks = rows.iter().enumerate()
            .filter_map(|(index, row)| row.hunk.map(|_| index))
            .collect();
        Self { rows: Arc::new(rows), hunks: Arc::new(hunks), ..Self::default() }
    }

    pub(super) fn hunk_target(&self, selected: Option<usize>, next: bool) -> Option<(usize, usize)> {
        if selected.is_some_and(|index| index >= self.hunks.len()) {
            return None;
        }
        let target = if next {
            selected.map_or(Some(0), |index| index.checked_add(1))
        } else {
            selected.and_then(|index| index.checked_sub(1))
        }?;
        self.hunks.get(target).copied().map(|row| (target, row))
    }
}

/// Reusable immutable preview; UI focus, search and viewport state are
/// deliberately not cached. Weight includes all owned projection allocations.
pub(super) struct CachedGraphPreview {
    pub(super) text: String,
    pub(super) patch: Arc<CenterBranchPatch>,
    pub(super) retained_bytes: usize,
}

impl CachedGraphPreview {
    pub(super) fn load(
        request: &alera_gpui_desktop::git_committed_preview_queue::CommittedPreviewRequest,
        base: Option<(String, Arc<CenterBranchPatch>)>,
    ) -> Result<Arc<Self>, String> {
        use alera_gpui_desktop::git_branch_compare::{
            diff_all_compared_files_cancellable, diff_compared_file_cancellable,
            full_compared_file_indexed_preview, original_compared_file,
        };
        request.check()?;
        let (text, mut patch) = if let Some((text, patch)) = base {
            (text, (*patch).clone())
        } else {
            let text = if request.all_files {
                diff_all_compared_files_cancellable(&request.root, &request.snapshot, request.cancellation())
            } else if request.original {
                original_compared_file(&request.root, &request.snapshot, request.index)
            } else {
                diff_compared_file_cancellable(&request.root, &request.snapshot, request.index, request.cancellation())
            }?;
            request.check()?;
            let patch = if request.center && request.all_files {
                CenterBranchPatch::differences_all(&text)
            } else if request.center && !request.original {
                CenterBranchPatch::differences(&text)
            } else if request.center {
                CenterBranchPatch::parse(&text)
            } else {
                CenterBranchPatch::default()
            };
            (text, patch)
        };
        request.check()?;
        if !request.all_files && request.full && (patch.full_deferred() || request.page.is_some()) {
            let full = match (request.page, patch.full_index.as_ref()) {
                (Some(page), Some(index)) => index.page(page, || request.check()).map(|preview| (preview, Some(index.clone()))),
                _ => full_compared_file_indexed_preview(
                    &request.root, &request.snapshot, request.index, &text, request.page, || request.check(),
                ),
            };
            request.check()?;
            match full {
                Ok((full, index)) => {
                    patch.full_page = full.page;
                    patch.full_index = index;
                    patch = patch.upgrade_full(Ok(full.view));
                }
                // Preserve the previously verified visible page on failure.
                Err(error) if request.page.is_some() => return Err(error),
                Err(error) => patch = patch.upgrade_full(Err(error)),
            }
        }
        request.check()?;
        let preview = Arc::new(Self::new(text, patch));
        request.check()?;
        Ok(preview)
    }

    pub(super) fn new(text: String, patch: CenterBranchPatch) -> Self {
        use alera_gpui_desktop::git_file_split_diff::{GitDiffCell, GitSplitDiffRow};
        use std::mem::{size_of, size_of_val};
        fn cell_heap(cell: &GitDiffCell) -> usize {
            cell.text.capacity() + cell.highlights.capacity() * size_of::<std::ops::Range<usize>>()
        }
        fn split_heap(rows: &Vec<GitSplitDiffRow>) -> usize {
            rows.capacity() * size_of::<GitSplitDiffRow>() + rows.iter().map(|row| {
                row.old.as_ref().map_or(0, cell_heap)
                    + row.new.as_ref().map_or(0, cell_heap)
                    + row.label.as_ref().map_or(0, String::capacity)
            }).sum::<usize>()
        }
        let p = &patch.projection;
        let mut bytes = size_of::<Self>() + size_of_val(&patch) + text.capacity()
            + size_of_val(patch.rows.as_ref()) + patch.rows.capacity() * size_of::<CenterBranchPatchRow>()
            + patch.rows.iter().map(|row| row.text.capacity()).sum::<usize>()
            + size_of_val(patch.hunks.as_ref()) + patch.hunks.capacity() * size_of::<usize>()
            + p.full_error.as_ref().map_or(0, String::capacity);
        if let Some(rows) = &p.structured {
            bytes += size_of_val(rows.as_ref()) + rows.capacity() * size_of::<alera_gpui_desktop::git_file_split_diff::GitUnifiedPatchRow>()
                + rows.iter().map(|row| cell_heap(&row.cell)).sum::<usize>();
        }
        if let Some(rows) = &p.split_rows {
            bytes += size_of_val(rows.as_ref()) + split_heap(rows);
        }
        if let Some(rows) = &p.full_rows {
            bytes += size_of_val(rows.as_ref()) + split_heap(rows);
        }
        if let Some(rows) = &p.full_unified_rows {
            bytes += size_of_val(rows.as_ref()) + rows.capacity() * size_of::<GitDiffCell>()
                + rows.iter().map(cell_heap).sum::<usize>();
        }
        // Allowance for the Arc headers and LRU metadata. This is a retention
        // estimate, not a cap on allocator overhead or currently displayed UI.
        bytes += 256 + patch.full_index.as_ref().map_or(0, |index| index.retained_bytes());
        Self { text, patch: Arc::new(patch), retained_bytes: bytes }
    }
}

type PickerCurrent = dyn Fn(&Workbench) -> bool;
type PickerAction = dyn Fn(&mut Workbench, usize, ComparedFileAction, &mut Context<Workbench>);
type PickerAllAction = dyn Fn(&mut Workbench, &mut Context<Workbench>);

/// Shared status menu for the inline navigator and the modal picker.
/// Its state is scoped to one navigator instance, not the workbench.
pub(super) fn compared_file_status_menu(
    id: impl Into<gpui::ElementId>, status: Rc<std::cell::Cell<ComparedFileStatus>>,
    locale: alera_gpui_desktop::native_i18n::UiLocale, cx: &mut Context<Workbench>,
) -> gpui::AnyElement {
    let owner = cx.entity().downgrade();
    native_components::select_trigger(id, tr(locale, status.get().label()), false)
        .compact().min_w_0().w_full().h(px(28.))
        .tooltip(tr(locale, "Filter changed files by Git status"))
        .dropdown_menu(move |mut menu, _, _| {
            for choice in ComparedFileStatus::OPTIONS {
                let status = status.clone();
                let owner = owner.clone();
                let text = tr(locale, choice.label());
                let label = if status.get() == choice {
                    format!("✓ {text}")
                } else { text };
                menu = menu.item(gpui_kit::component::menu::PopupMenuItem::new(label)
                    .on_click(move |_,_,cx| {
                        if status.replace(choice) != choice {
                            let _ = owner.update(cx,|_,cx|cx.notify());
                        }
                    }));
            }
            menu
        })
        .on_open_change(cx.listener(|view, open: &bool, _, cx| {
            view.native_popup_menu_open = *open;
            cx.notify();
        }))
        .into_any_element()
}

/// One independent inline navigator per pinned Branch Compare tab. Store
/// only original snapshot indices and keep the selected patch unchanged
/// when its row is filtered out, exactly as Classic does.
pub(super) struct InlineComparedFileFilter {
    pub(super) input: Entity<QuickOpenInput>,
    pub(super) status: Rc<std::cell::Cell<ComparedFileStatus>>,
    results: std::cell::RefCell<CommittedFilePickerResults>,
}

impl InlineComparedFileFilter {
    /// The caller passes the locale: it is already updating the Workbench, and
    /// reading that entity again from here aborts the process.
    pub(super) fn new(locale: alera_gpui_desktop::native_i18n::UiLocale, cx: &mut Context<Workbench>) -> Rc<Self> {
        let input = cx.new(|cx| QuickOpenInput::with_placeholder(tr(locale, "Filter changed files"), cx));
        cx.observe(&input, |_,_,cx|cx.notify()).detach();
        Rc::new(Self { input, status: Default::default(), results: Default::default() })
    }

    pub(super) fn sync(&self, files: &[alera_gpui_desktop::git_branch_compare::ComparedFile],
        selected: Option<usize>, scroll: &UniformListScrollHandle, cx: &App,
    ) -> Arc<Vec<usize>> {
        let mut results=self.results.borrow_mut();
        if results.sync_filtered(files, self.input.read(cx).query(), self.status.get(), selected) {
            scroll.scroll_to_item_strict(results.position().unwrap_or(0),gpui::ScrollStrategy::Top);
        }
        results.indices.clone()
    }

    pub(super) fn accepts(&self, index: usize, cx: &App) -> bool {
        let results=self.results.borrow();
        results.is_displayed_filtered(self.input.read(cx).query(),self.status.get())
            && results.indices.binary_search(&index).is_ok()
    }

    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    pub(super) fn smoke_indices(&self) -> Vec<usize> {
        self.results.borrow().indices.as_ref().clone()
    }

    pub(super) fn controls(&self, scope: &str, count: usize, total: usize, locale: alera_gpui_desktop::native_i18n::UiLocale, cx: &mut Context<Workbench>) -> gpui::AnyElement {
        native_git_compare_viewport::compare_toolbar_row(scope, &["search","status","count"])
            .flex().flex_col().gap_1().px_1().py_1().min_w_0().flex_shrink_0()
            .child(self.input.clone())
            .child(compared_file_status_menu(scope.to_owned(),self.status.clone(),locale,cx))
            .child(div().px_1().text_xs().text_color(rgb(MUTED)).child(format!("{count} / {total} {}", tr(locale, "files"))))
            .into_any_element()
    }
}

pub(super) struct CommittedFilePicker {
    pub(super) input: Entity<QuickOpenInput>,
    snapshot: Arc<BranchFileComparison>,
    initial: Option<usize>,
    show_all: bool,
    current: Box<PickerCurrent>,
    action: Box<PickerAction>,
    all_action: Box<PickerAllAction>,
    results: std::cell::RefCell<CommittedFilePickerResults>,
    status: Rc<std::cell::Cell<ComparedFileStatus>>,
    scroll: UniformListScrollHandle,
    focus_pending: std::cell::Cell<bool>,
}

impl CommittedFilePicker {
    #[cfg(all(feature = "workbench-graph-smoke", debug_assertions))]
    pub(super) fn smoke_selection(&self) -> (Option<usize>, usize) {
        let results = self.results.borrow();
        (results.selected(), results.indices.len())
    }

    fn sync(&self, raw: &str) -> bool {
        let mut results = self.results.borrow_mut();
        let changed = results.sync_filtered(&self.snapshot.files, raw, self.status.get(), self.initial);
        if changed {
            self.scroll.scroll_to_item_strict(results.position().unwrap_or(0), gpui::ScrollStrategy::Nearest);
        }
        changed
    }
}

impl Workbench {
    fn committed_picker_is_active(&self, picker: &Rc<CommittedFilePicker>) -> bool {
        self.git_committed_file_picker.as_ref().is_some_and(|active| Rc::ptr_eq(active, picker))
    }

    fn dismiss_committed_file_picker(&mut self, picker: &Rc<CommittedFilePicker>, cx: &mut Context<Self>) {
        if self.committed_picker_is_active(picker) {
            self.git_committed_file_picker = None;
            cx.notify();
        }
    }

    pub(super) fn choose_committed_picker_file(
        &mut self, picker: &Rc<CommittedFilePicker>, raw: &str, index: usize, choice: ComparedFileAction,
        window: &mut Window, cx: &mut Context<Self>,
    ) {
        if !self.committed_picker_is_active(picker) || !(picker.current)(self)
            || !window.has_active_dialog(cx)
            || picker.input.read(cx).query() != raw
            || !picker.input.update(cx, |input, cx| input.form_action_ready(window, cx))
            || !picker.results.borrow().is_displayed_filtered(raw, picker.status.get())
            || picker.results.borrow().indices.binary_search(&index).is_err()
            || !picker.snapshot.files.get(index).is_some_and(|file|
                choice != ComparedFileAction::Original || file.status != "A") { return; }
        self.dismiss_committed_file_picker(picker, cx);
        window.close_dialog(cx);
        (picker.action)(self, index, choice, cx);
        cx.notify();
    }

    /// The existing Workbench pre-keymap interceptor routes only bare keys
    /// while the actual Kit input owns focus and has no pending IME edit.
    pub(super) fn handle_committed_file_picker_navigation(
        &mut self, key: &str, window: &mut Window, cx: &mut Context<Self>,
    ) -> bool {
        let Some(picker) = self.git_committed_file_picker.clone() else { return false; };
        if !window.has_active_dialog(cx) {
            self.dismiss_committed_file_picker(&picker, cx);
            return false;
        }
        if !picker.input.update(cx, |input, cx| input.navigation_ready(window, cx)) { return false; }
        if key == "escape" {
            self.dismiss_committed_file_picker(&picker, cx);
            window.close_dialog(cx);
            return true;
        }
        if !(picker.current)(self) { return true; }
        let raw = picker.input.read(cx).query().to_owned();
        // A result list that has not rendered the committed query must never
        // submit a selection from an earlier query.
        if !picker.results.borrow().is_displayed_filtered(&raw, picker.status.get()) {
            // Only the dialog render marks a query as displayed.
            cx.notify();
            return true;
        }
        if key == "enter" {
            let selected = picker.results.borrow().selected();
            if let Some(index) = selected {
                self.choose_committed_picker_file(&picker, &raw, index, ComparedFileAction::Preview, window, cx);
            }
        } else if let Some(row) = picker.results.borrow_mut().navigate(key) {
            picker.scroll.scroll_to_item(row, gpui::ScrollStrategy::Nearest);
            cx.notify();
        }
        true
    }

    pub(super) fn choose_committed_picker_all(
        &mut self, picker: &Rc<CommittedFilePicker>, window: &mut Window, cx: &mut Context<Self>,
    ) {
        if !self.committed_picker_is_active(picker) || !(picker.current)(self)
            || !window.has_active_dialog(cx)
            || !picker.input.update(cx, |input, cx| input.form_action_ready(window, cx))
        {
            return;
        }
        self.dismiss_committed_file_picker(picker, cx);
        window.close_dialog(cx);
        (picker.all_action)(self, cx);
        cx.notify();
    }

    /// Narrow panes use a real dialog with the same virtualized Kit file
    /// rows as the inline navigator. Capture the immutable snapshot and
    /// revalidate the owning comparison on every mouse/keyboard action.
    pub(super) fn open_committed_file_picker(
        &mut self, snapshot: Arc<BranchFileComparison>, selected: Option<usize>, show_all: bool,
        current: impl Fn(&Self) -> bool + 'static,
        action: impl Fn(&mut Self, usize, ComparedFileAction, &mut Context<Self>) + 'static,
        on_all: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        window: &mut Window, cx: &mut Context<Self>,
    ) {
        if snapshot.files.is_empty() || !current(self) || window.has_active_dialog(cx) { return; }
        let locale = self.settings_menu_locale;
        let owner = cx.entity().downgrade();
        let input = cx.new(|cx| QuickOpenInput::with_placeholder(tr(locale, "Search changed files"), cx));
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        let picker = Rc::new(CommittedFilePicker {
            input, snapshot, initial: selected, show_all, current: Box::new(current),
            action: Box::new(action), all_action: Box::new(on_all),
            results: Default::default(), status: Default::default(), scroll: UniformListScrollHandle::new(),
            focus_pending: std::cell::Cell::new(true),
        });
        self.git_committed_file_picker = Some(picker.clone());
        window.open_dialog(cx, move |dialog, window, cx| {
            let width = (f32::from(window.viewport_size().width) - 48.).clamp(240., 620.);
            let height = (f32::from(window.viewport_size().height) - 168.).clamp(160., 440.);
            let content = owner.upgrade().map(|entity| entity.update(cx, |view, cx| {
                if !view.committed_picker_is_active(&picker) {
                    return div().into_any_element();
                }
                // Initial proxy focus plus a post-layout handoff to the real
                // Kit field. Never refocus on subsequent filter renders.
                if picker.focus_pending.replace(false) {
                    window.focus(&picker.input.read(cx).focus_handle(cx), cx);
                    let owner = cx.entity().downgrade();
                    let picker = picker.clone();
                    window.on_next_frame(move |window, cx| {
                        if owner.upgrade().is_some_and(|owner| owner.read(cx).committed_picker_is_active(&picker))
                            && window.has_active_dialog(cx) {
                            window.focus(&picker.input.read(cx).focus_handle(cx), cx);
                        }
                    });
                }
                if !(picker.current)(view) {
                    return div().flex().flex_col().gap_2().p_2()
                        .child(picker.input.clone())
                        .child(tr(locale, "Comparison changed")).into_any_element();
                }
                let raw = picker.input.read(cx).query().to_owned();
                picker.sync(&raw);
                let (indices, selected) = {
                    let results = picker.results.borrow();
                    (results.indices.clone(), results.selected())
                };
                let count = indices.len();
                let total = picker.snapshot.files.len();
                let list_picker = picker.clone();
                let expected_status = picker.status.get();
                let list = gpui::uniform_list("committed-file-picker-list", count,
                    cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                        if !view.committed_picker_is_active(&list_picker) || !(list_picker.current)(view) || list_picker.status.get()!=expected_status { return Vec::new(); }
                        range.filter_map(|row| indices.get(row).copied())
                            .filter_map(|index| list_picker.snapshot.files.get(index).map(|file| (index, file)))
                            .map(|(index, file)| {
                                let owner = cx.entity().downgrade();
                                let picker = list_picker.clone();
                                let expected_query = raw.clone();
                                native_compared_file_ui::compared_file_picker_row(ui_locale(cx), index, file, selected == Some(index), !view.read_only_view, move |choice, window, cx| {
                                    let _ = owner.update(cx, |view, cx| {
                                        if picker.status.get()==expected_status { view.choose_committed_picker_file(&picker, &expected_query, index, choice, window, cx); }
                                    });
                                })
                            }).collect::<Vec<_>>()
                    })).track_scroll(&picker.scroll).size_full().min_h_0();
                let all_picker = picker.clone();
                let all_owner = cx.entity().downgrade();
                let all_row = compared_all_files_row("committed-file-picker-all", total, picker.show_all, locale, move |window, cx| {
                    let _ = all_owner.update(cx, |view, cx| {
                        view.choose_committed_picker_all(&all_picker, window, cx);
                    });
                });
                native_git_compare_viewport::compare_toolbar_row("committed-file-picker", &["all", "search", "status", "count", "list"])
                    .h(px(height)).w_full().p_2().min_h_0().flex().flex_col().gap_2()
                    .child(div().border_b_1().border_color(rgb(BORDER)).child(all_row))
                    .child(picker.input.clone())
                    .child(compared_file_status_menu("committed-file-picker-status",picker.status.clone(),locale,cx))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{count} / {total}")))
                    .child(native_git_compare_viewport::compare_toolbar_row("committed-file-picker-viewport", &["list"])
                        .flex_1().min_h_0().min_w_0().flex().flex_col()
                        .when(count > 0, |pane| pane.child(list))
                        .when(count == 0, |pane| pane.child(div().p_2().child(tr(locale, "No matching files")))))
                    .into_any_element()
            })).unwrap_or_else(|| div().into_any_element());
            let cancel_picker = picker.clone();
            let cancel_owner = owner.clone();
            let close_picker = picker.clone();
            let close_owner = owner.clone();
            dialog.title(tr(locale, "Changed files")).w(px(width)).centered().close_button(true).overlay_closable(true)
                .keyboard(false)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, window, cx| {
                    if !cancel_picker.input.update(cx, |input, cx| input.form_action_ready(window, cx)) { return false; }
                    let _ = cancel_owner.update(cx, |view, cx| view.dismiss_committed_file_picker(&cancel_picker, cx));
                    true
                })
                .on_close(move |_, _, cx| {
                    let _ = close_owner.update(cx, |view, cx| view.dismiss_committed_file_picker(&close_picker, cx));
                })
                .child(content)
        });
        cx.notify();
    }

    /// Both Graph and pinned immutable branch ranges use the same projection,
    /// viewport, find controller, folds, and navigation widgets.
    pub(super) fn render_committed_projection(
        &mut self, patch: &CenterBranchPatch, full: bool, split: bool,
        owner: CompareViewportOwner, compact_code: bool, window: &mut Window, cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let rendered = if full && split {
            patch.projection.full_rows.clone().map(|rows| self.render_git_file_split_rows(rows, true, true, owner, compact_code, window, cx))
        } else if full {
            patch.projection.full_unified_rows.clone().map(|rows| self.render_git_file_full_unified_rows(rows, true, owner, compact_code, window, cx))
        } else if split {
            patch.projection.split_rows.clone().map(|rows| self.render_git_file_split_rows(rows, false, true, owner, compact_code, window, cx))
        } else {
            patch.projection.structured.clone().map(|rows| self.render_git_file_patch_unified_rows(rows, true, owner, compact_code, window, cx))
        };
        if rendered.is_none() && !full {
            self.apply_review_finding_jump(owner, |_| false, cx);
        }
        rendered
    }

    pub(super) fn render_committed_page_controls(
        &self, scope: &str, patch: &CenterBranchPatch, page: FullFilePageInfo,
        busy: bool, on_page: impl Fn(&mut Self, usize, &mut Context<Self>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let visible = page.visible_rows();
        let previous = page.page.checked_sub(1);
        let next = (page.page + 1 < page.page_count()).then_some(page.page + 1);
        let details = format!("{} {}/{} | {} {}-{} / {} | {}",
            tr(locale, "Page"), page.page + 1, page.page_count(),
            tr(locale, "Aligned rows"), visible.start + 1, visible.end, page.total_rows,
            tr(locale, "Search entire file"));
        let controls = [
            ("First page", (page.page > 0).then_some(0)),
            ("Last page", (page.page + 1 < page.page_count()).then_some(page.page_count() - 1)),
            ("First change page", page.first_change_page.filter(|target| *target != page.page)),
            ("Previous change page", patch.full_index.as_ref().and_then(|index| index.adjacent_change_page(page.page, false))),
            ("Next change page", patch.full_index.as_ref().and_then(|index| index.adjacent_change_page(page.page, true))),
        ];
        let prev_action = on_page.clone();
        let next_action = on_page.clone();
        let owner = cx.entity().downgrade();
        native_git_compare_viewport::compare_toolbar_row(&format!("{scope}-page"), &["prev", "menu", "next", "status"])
            .id(format!("compare-page-controls-{scope}")).h(px(28.)).min_w_0()
            .flex().items_center().flex_shrink_0().gap_1().px_1()
            .border_b_1().border_color(rgb(BORDER))
            .child(icon_button(format!("{scope}-prev-page"), UiIcon::ChevronLeft,
                tr(locale, "Previous page"), false).w(px(24.)).h(px(24.)).flex_shrink_0()
                .disabled(busy || previous.is_none())
                .on_click(cx.listener(move |view, _, _, cx| {
                    if !busy { if let Some(target) = previous { prev_action(view, target, cx); } }
                })))
            .child(native_components::select_trigger(format!("{scope}-page-menu"),
                format!("{}/{}", page.page + 1, page.page_count()), false)
                .compact().h(px(24.)).flex_shrink_0().tooltip(details.clone()).disabled(busy)
                .dropdown_menu(move |mut menu, _, _| {
                    menu = menu.label(details.clone());
                    for (label, target) in controls {
                        let owner = owner.clone();
                        let action = on_page.clone();
                        menu = menu.item(PopupMenuItem::new(tr(locale, label)).disabled(busy || target.is_none())
                            .on_click(move |_, _, cx| {
                                if !busy {
                                    if let Some(target) = target {
                                        let _ = owner.update(cx, |view, cx| action(view, target, cx));
                                    }
                                }
                            }));
                    }
                    menu
                })
                .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                    view.native_popup_menu_open = *open;
                    cx.notify();
                })))
            .child(icon_button(format!("{scope}-next-page"), UiIcon::ChevronRight,
                tr(locale, "Next page"), false).w(px(24.)).h(px(24.)).flex_shrink_0()
                .disabled(busy || next.is_none())
                .on_click(cx.listener(move |view, _, _, cx| {
                    if !busy { if let Some(target) = next { next_action(view, target, cx); } }
                })))
            .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(MUTED)).child(
                if busy { tr(locale, "Loading full file...") } else { tr(locale, "Search entire file") }))
            .into_any_element()

    }

    pub(super) fn advance_git_diff_request(&mut self) {
        self.git_reading = Default::default();
        self.git_comparison_discovery.cancel();
        self.git_graph_preview_queue.cancel();
        self.git_diff_request = self.git_diff_request.wrapping_add(1);
    }

    pub(super) fn reset_center_branch_patch(&mut self) {
        self.git_graph_compact_history_only = false;
        self.git_comparison_discovery.cancel();
        self.git_branch_comparison_root = None;
        self.git_graph_compare_scope = None;
        self.git_graph_preview_queue.cancel();
        self.git_graph_preview_cache.clear();
        self.reset_center_branch_viewport();
    }

    pub(super) fn reset_center_branch_viewport(&mut self) {
        self.git_compare_page_restore.retain(|owner, _| !matches!(owner, CompareViewportOwner::Graph(_)));
        self.git_compare_viewports.retain(|key, _| !matches!(key.owner, CompareViewportOwner::Graph(_)));
        self.git_compare_find.retain(|owner, find| {
            let keep = !matches!(owner, CompareViewportOwner::Graph(_));
            if !keep { find.retire(); }
            keep
        });
        self.git_graph_compare_patch = Arc::new(CenterBranchPatch::default());
        self.git_graph_compare_hunk = None;
        self.git_graph_compare_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
    }

    pub(super) fn comparison_snapshot_is_current(
        &self, generation: u64, snapshot: &Arc<BranchFileComparison>, center: bool,
    ) -> bool {
        self.workspace_generation == generation
            && self.git_graph_compare_center == center
            && !self.git_branch_compare_loading
            && self.git_branch_comparison_root.is_some()
            && (!center || (self.git_history_tab_open && self.git_graph_compare_scope == self.git_history_options.git_diff_root))
            && matches_comparison_snapshot(self.git_branch_comparison.as_ref(), snapshot)
    }

    pub(super) fn compared_file_snapshot_is_current(
        &self, generation: u64, snapshot: &Arc<BranchFileComparison>, center: bool, index: usize,
    ) -> bool {
        self.comparison_snapshot_is_current(generation, snapshot, center)
            && index < snapshot.files.len()
    }

    /// Both comparison surfaces use the same lazy Kit rows, exact snapshot
    /// identity and separate scroll handles. Only the requested files clone
    /// their display paths; the full comparison is shared by Arc.
    pub(super) fn render_compared_file_list(
        &self, snapshot: Arc<BranchFileComparison>, center: bool, cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let generation = self.workspace_generation;
        let show_all = center && self.git_graph_compare_all;
        let selected_index = self.git_graph_compare_selected;
        let count = snapshot.files.len();
        let scroll = if center { &self.git_graph_compare_files_scroll } else { &self.git_sidebar_compare_files_scroll };
        gpui::uniform_list(
            if center { "git-center-compare-virtual-files" } else { "git-sidebar-compare-virtual-files" },
            count,
            cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                if !view.comparison_snapshot_is_current(generation, &snapshot, center) {
                    return Vec::new();
                }
                range.filter_map(|index| snapshot.files.get(index).map(|file| (index, file)))
                    .map(|(index, file)| {
                        let row_snapshot = snapshot.clone();
                        let owner = cx.entity().downgrade();
                        compared_file_row(ui_locale(cx), index, file, !show_all && selected_index == Some(index), center, !view.read_only_view,
                            move |action, _, cx| {
                                let _ = owner.update(cx, |view, cx| {
                                    if !view.compared_file_snapshot_is_current(generation, &row_snapshot, center, index) {
                                        return;
                                    }
                                    match action {
                                        ComparedFileAction::Preview => view.preview_git_compared_file(index, false, cx),
                                        ComparedFileAction::Original => view.open_git_compared_original_tab(index, cx),
                                    }
                                });
                            })
                    }).collect::<Vec<_>>()
            }),
        ).track_scroll(scroll).size_full().into_any_element()
    }
    pub(super) fn close_center_branch_compare(&mut self, cx: &mut Context<Self>) {
        self.advance_git_diff_request();
        self.git_graph_compare_center = false;
        self.git_graph_compare_all = false;
        self.git_graph_compare_selected = None;
        self.reset_center_branch_patch();
        self.git_branch_compare_loading = false;
        self.git_branch_comparison = None;
        self.git_diff_loading = false;
        self.git_diff = None;
        cx.notify();
    }

    fn jump_center_branch_compare_hunk(
        &mut self, expected: &Arc<CenterBranchPatch>, generation: u64, ticket: u64, next: bool, cx: &mut Context<Self>,
    ) {
        if self.workspace_generation != generation
            || self.git_diff_request != ticket
            || !self.git_graph_compare_center
            || !self.git_history_tab_open
            || self.git_branch_comparison.is_none()
            || self.git_diff_loading
            || self.git_branch_compare_loading
            || !Arc::ptr_eq(expected, &self.git_graph_compare_patch)
        {
            return;
        }
        if let Some((hunk, row)) = self.git_graph_compare_patch.hunk_target(
            self.git_graph_compare_hunk, next,
        ) {
            self.git_graph_compare_hunk = Some(hunk);
            self.git_graph_compare_scroll
                .scroll_to_item(row, gpui::ScrollStrategy::Center);
            cx.notify();
        }
    }

    pub(super) fn render_center_branch_compare(
        &mut self,
        pane_width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let comparison = self.git_branch_comparison.clone();
        let show_all = self.git_graph_compare_all;
        let selected_index = self.git_graph_compare_selected;
        let loading = self.git_branch_compare_loading;
        let preview_loading = self.git_diff_loading;
        let patch = self.git_graph_compare_patch.clone();
        let previous_patch = patch.clone();
        let next_patch = patch.clone();
        let generation = self.workspace_generation;
        let locale = self.settings_menu_locale;
        let compact = self.mixed_panes.has_secondary() || pane_width < 720.;
        let summary = comparison
            .as_ref()
            .map(|c| {
                if c.basis == ComparisonBasis::CommitParent {
                    return format!("{} | {} {} | {}", c.title(), c.files.len(), tr(locale, "files"), tr(locale, "Read-only"));
                }
                format!(
                    "{} | {} {} / {} {} | {} {} | {}",
                    c.title(),
                    c.ahead,
                    tr(locale, "ahead"),
                    c.behind,
                    tr(locale, "behind"),
                    c.files.len(),
                    tr(locale, "files"),
                    tr(locale, "Read-only")
                )
            })
            .unwrap_or_else(|| {
                if loading {
                    tr(locale, "Loading immutable comparison...")
                } else {
                    self.git_diff
                        .clone()
                        .unwrap_or_else(|| tr(locale, "No comparison selected"))
                }
            });
        let selected_branch = comparison.as_ref().filter(|c| matches!(c.basis,ComparisonBasis::BranchTips|ComparisonBasis::MergeBase)).map(|c| c.selected_branch.clone());
        let reverse = comparison
            .as_ref()
            .is_some_and(|c| c.direction == CompareDirection::SelectedToCurrent);
        let has_comparison = comparison.is_some();
        let file_count = comparison.as_ref().map_or(0, |c| c.files.len());
        let inline_files = native_compared_file_ui::committed_files_inline(pane_width);
        let picker_snapshot = comparison.clone();
        let all_snapshot = comparison.clone();
        let all_owner = cx.entity().downgrade();
        let all_row = (file_count > 0 && inline_files).then(|| {
            compared_all_files_row("git-center-compare-all", file_count, show_all, locale, move |_, cx| {
                let Some(expected) = all_snapshot.clone() else { return; };
                let _ = all_owner.update(cx, |view, cx| {
                    if view.comparison_snapshot_is_current(generation, &expected, true) {
                        view.preview_git_compared_all(cx);
                    }
                });
            })
        });
        let list = comparison.as_ref().filter(|_| inline_files).map(|snapshot| self.render_compared_file_list(snapshot.clone(), true, cx))
            .unwrap_or_else(|| div().into_any_element());
        let reverse_snapshot = comparison.clone();
        let ticket = self.git_diff_request;
        let owner = CompareViewportOwner::Graph(ticket);
        let ready = has_comparison && !preview_loading && !loading && (selected_index.is_some() || show_all);
        let (full, split) = patch.displayed_modes(!show_all && self.git_graph_compare_full, self.git_graph_compare_split);
        let full_available = !show_all && ready && (patch.projection.full_rows.is_some() || patch.full_deferred());
        let full_loading = !show_all && ready && patch.full_deferred() && self.git_graph_compare_full
            && comparison.as_ref().zip(selected_index).is_some_and(|(snapshot, index)| {
                self.git_graph_preview_queue.contains(generation, ticket, snapshot, index, true, false)
            });
        let page_info = (!show_all && ready && full).then_some(patch.full_page).flatten();
        let page_loading = page_info.is_some()
            && comparison.as_ref().zip(selected_index).is_some_and(|(snapshot, index)| {
                self.git_graph_preview_queue.contains(generation, ticket, snapshot, index, true, false)
            });
        let page_patch = patch.clone();
        let full_selected = !show_all && (full || full_loading);
        let split_available = ready && (full || patch.projection.split_rows.is_some());
        let (reading_bar, reading_body) = if ready { self.center_reading_ui(cx) } else { (None,None) };
        let reading_visible = reading_body.is_some();
        let shared_patch = if ready && !reading_visible {
            self.render_committed_projection(&patch, full, split, owner, !inline_files, window, cx)
        } else { None };
        let full_patch = patch.clone();
        let split_patch = patch.clone();
        let mode_notice = (!show_all && ready).then(|| patch.projection.full_error.clone()).flatten();
        let file_label = if show_all {
            Some(format!("{} ({file_count})", tr(locale, "All changes")))
        } else {
            selected_index.and_then(|index| comparison.as_ref()?.files.get(index)).map(|file| file.display_path())
        };
        let open_target = (!show_all && ready && !self.read_only_view)
            .then(|| {
                let root = alera_gpui_desktop::git_branch_compare::range_comparison_root(
                    self.model.root(),
                    self.git_graph_compare_scope.as_deref(),
                )
                .ok()?;
                let relative = selected_index
                    .and_then(|index| comparison.as_ref()?.files.get(index))
                    .and_then(|file| file.working_relative_path())?;
                alera_gpui_desktop::git_branch_compare::resolve_compared_worktree_file(
                    self.model.root(),
                    &root,
                    relative,
                )
                .map(|_| (root, relative.to_path_buf()))
            })
            .flatten();
        let open_snapshot = comparison.clone();
        let graph_toolbar_controls: &[&str] = if open_target.is_some() {
            &["file", "picker", "content", "layout", "open", "beside"]
        } else {
            &["file", "picker", "content", "layout"]
        };
        let patch_count = if has_comparison && !reading_visible && shared_patch.is_none() { patch.rows.len() } else { 0 };
        let hunk_count = if has_comparison && !reading_visible && shared_patch.is_none() { patch.hunks.len() } else { 0 };
        let active_hunk = self.git_graph_compare_hunk.filter(|index| *index < hunk_count).map_or(0, |index| index + 1);
        let previous_available = patch.hunk_target(self.git_graph_compare_hunk, false).is_some();
        let next_available = patch.hunk_target(self.git_graph_compare_hunk, true).is_some();
        div()
            .id("git-center-branch-diff")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(rgb(BORDER))
            .bg(rgb(PANEL))
            .child(
                div()
                    .h(px(if compact { 26. } else { 38. }))
                    .flex_shrink_0()
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon(UiIcon::Branch, 15.0, TEXT))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_xs()
                            .text_color(rgb(TEXT))
                            .child(tr_message(locale, &summary)),
                    )
                    .when_some(selected_branch, |row, branch| {
                        row.child(
                            icon_button(
                                "git-center-compare-reverse",
                                UiIcon::History,
                                tr(locale, "Reverse committed branch tips and Diff additions/deletions"),
                                false,
                            ).h(px(24.))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let Some(snapshot) = reverse_snapshot.as_ref() else { return; };
                                    if !this.comparison_snapshot_is_current(generation, snapshot, true) { return; }
                                    let next = if reverse {
                                        CompareDirection::CurrentToSelected
                                    } else {
                                        CompareDirection::SelectedToCurrent
                                    };
                                    this.compare_git_graph_center_branch(
                                        branch.clone(),
                                        next,
                                        generation,
                                        cx,
                                    );
                                },
                            )),
                        )
                    })
                    .child(
                        icon_button(
                            "git-center-compare-close",
                            UiIcon::Close,
                            tr(locale, "Close Git Graph comparison (does not change Git or Editor state)"),
                            false,
                        ).h(px(24.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_center_branch_compare(cx);
                        })),
                    ),
            )

            .when(file_count == 0 && !loading && has_comparison, |panel| {
                panel.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(tr(locale, "No changed files")),
                )
            })
            .child(
                div().flex().flex_1().min_h_0().min_w_0()
                    .when(file_count > 0 && inline_files, |panel| panel.child(
                        div().id("git-center-compare-files")
                            .w(px(if compact { 144. } else { 248. }))
                            .max_w(gpui::relative(if compact { 0.32 } else { 0.4 }))
                            .flex_shrink_0().min_h_0().flex().flex_col()
                            .border_r_1().border_color(rgb(BORDER))
                            .when_some(all_row, |panel, row| panel.child(div().border_b_1().border_color(rgb(BORDER)).child(row)))
                            .child(div().h(px(28.)).flex_shrink_0().px_2().flex().items_center()
                                .text_xs().text_color(rgb(MUTED)).child(format!("{} ({file_count})", tr(locale, "Changed files"))))
                            .child(div().flex_1().min_h_0().min_w_0().child(list))
                    ))
                    .child(
                div()
                    .id("git-center-compare-patch")
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .when(ready || file_count > 0, |pane| {
                        pane.child(
                            native_git_compare_viewport::compare_toolbar_row("graph-mode", graph_toolbar_controls)
                                .h(px(28.)).min_w_0().flex_shrink_0().flex().items_center().gap_1().px_1()
                                .border_b_1().border_color(rgb(BORDER))
                                .child(div().flex_1().min_w_0().truncate().text_xs().text_color(rgb(TEXT))
                                    .child(file_label.unwrap_or_default()))
                                .child(icon_button(
                                    "git-graph-file-picker", UiIcon::List, tr(locale, "Search changed files"), false,
                                ).w(px(24.)).h(px(24.)).flex_shrink_0()
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        let Some(snapshot) = picker_snapshot.clone() else { return; };
                                        let expected = snapshot.clone();
                                        view.open_committed_file_picker(snapshot, selected_index, show_all,
                                            move |view| view.comparison_snapshot_is_current(generation, &expected, true),
                                            |view, index, action, cx| match action {
                                                ComparedFileAction::Preview => view.preview_git_compared_file(index, false, cx),
                                                ComparedFileAction::Original => view.open_git_compared_original_tab(index, cx),
                                            },
                                            |view, cx| view.preview_git_compared_all(cx),
                                            window, cx);
                                    })))
                                .child(icon_button(
                                    "git-graph-content-toggle",
                                    if full_selected { UiIcon::File } else { UiIcon::GitCompare },
                                    tr(locale, if full_selected { "Differences only" } else { "Full file" }),
                                    full_selected,
                                ).w(px(24.)).h(px(24.)).flex_shrink_0().disabled(!full_available).when(full_available, |button| button.on_click(cx.listener(move |view, _, _, cx| {
                                    if view.workspace_generation == generation && view.git_diff_request == ticket
                                        && view.git_graph_compare_center && !view.git_diff_loading
                                        && Arc::ptr_eq(&view.git_graph_compare_patch, &full_patch) {
                                        view.git_graph_compare_full = !full_selected;
                                        if view.git_graph_compare_full {
                                            view.ensure_graph_full_preview(cx);
                                        } else if full_loading || page_loading {
                                            view.git_graph_preview_queue.cancel();
                                        }
                                        cx.notify();
                                    }
                                }))))
                                .child(icon_button(
                                    "git-graph-layout-toggle",
                                    if split { UiIcon::GridView } else { UiIcon::List },
                                    tr(locale, if split { "Unified view" } else { "Side-by-side view" }),
                                    split,
                                ).w(px(24.)).h(px(24.)).flex_shrink_0().disabled(!split_available).when(split_available, |button| button.on_click(cx.listener(move |view, _, _, cx| {
                                    if view.workspace_generation == generation && view.git_diff_request == ticket
                                        && view.git_graph_compare_center && !view.git_diff_loading
                                        && Arc::ptr_eq(&view.git_graph_compare_patch, &split_patch) {
                                        view.git_graph_compare_split = !split;
                                        cx.notify();
                                    }
                                }))))
                                .when_some(open_target, |bar, (open_root, open_relative)| {
                                    let open_expected = open_snapshot.clone();
                                    let beside_expected = open_snapshot.clone();
                                    let beside_root = open_root.clone();
                                    let beside_relative = open_relative.clone();
                                    bar.child(icon_button(
                                        "git-graph-open-file",
                                        UiIcon::File,
                                        tr(locale, "Open File"),
                                        false,
                                    ).w(px(24.)).h(px(24.)).flex_shrink_0()
                                        .on_click(cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                                            let Some(expected) = open_expected.as_ref() else { return; };
                                            if !view.comparison_snapshot_is_current(generation, expected, true) {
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
                                        "git-graph-open-beside",
                                        UiIcon::PanelRight,
                                        tr(locale, "Open in Other Pane"),
                                        false,
                                    ).w(px(24.)).h(px(24.)).flex_shrink_0()
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            let Some(expected) = beside_expected.as_ref() else { return; };
                                            if !view.comparison_snapshot_is_current(generation, expected, true) {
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
                                })
                        )
                    })
                    .when_some(reading_bar, |pane, bar| pane.child(bar))
                    .when_some(reading_body, |pane, body| pane.child(body))
                    .when(!reading_visible, |pane| pane
                        .when_some(page_info, |pane, page| {
                            let expected = page_patch.clone();
                            pane.child(self.render_committed_page_controls("graph", &page_patch, page, page_loading,
                                move |view, target, cx| view.request_graph_full_page(target, &expected, generation, ticket, cx), cx))
                        })
                        .when(full_loading && page_info.is_none(), |pane| {
                            pane.child(div().px_2().py_1().text_xs().text_color(rgb(MUTED))
                                .child(tr(locale, "Loading full file...")))
                        })
                        .when_some(mode_notice, |pane, notice| {
                            pane.child(div().px_2().py_1().text_xs().text_color(rgb(MUTED))
                                .child(format!("{}: {notice}", tr(locale, "Full file unavailable"))))
                        })
                        .when_some(shared_patch, |pane, content| pane.child(content))
                        .when(!preview_loading && hunk_count > 0, |pane| {
                            pane.child(
                                div()
                                    .h(px(30.0))
                                    .flex_shrink_0()
                                    .px_3()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .border_b_1()
                                    .border_color(rgb(BORDER))
                                    .child(div().text_xs().text_color(rgb(MUTED))
                                        .child(format!("{} {active_hunk}/{hunk_count}", tr(locale, "Hunk"))))
                                    .child(icon_button(
                                        "git-center-compare-prev-hunk",
                                        UiIcon::ChevronUp,
                                        tr(locale, "Previous hunk"),
                                        false,
                                    ).disabled(!previous_available).on_click(cx.listener(move |this, _, _, cx| {
                                        this.jump_center_branch_compare_hunk(&previous_patch, generation, ticket, false, cx);
                                    })))
                                    .child(icon_button(
                                        "git-center-compare-next-hunk",
                                        UiIcon::ChevronDown,
                                        tr(locale, "Next hunk"),
                                        false,
                                    ).disabled(!next_available).on_click(cx.listener(move |this, _, _, cx| {
                                        this.jump_center_branch_compare_hunk(&next_patch, generation, ticket, true, cx);
                                    }))),
                            )
                        })
                        .when(preview_loading && !loading, |pane| {
                            pane.child(
                                div()
                                    .px_3()
                                    .py_1()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(tr(locale, "Loading file differences...")),
                            )
                        })
                        .when(!preview_loading && !show_all && selected_index.is_none(), |pane| {
                            pane.child(
                                div()
                                    .px_3()
                                    .py_1()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(tr(locale, "Select a changed file to inspect its committed patch")),
                            )
                        })
                        .when(!preview_loading && patch_count > 0, |pane| {
                            pane.child(
                                gpui::uniform_list(
                                    "git-center-compare-virtual-lines",
                                    patch_count,
                                    cx.processor(move |view, range: std::ops::Range<usize>, _, _| {
                                        if view.workspace_generation != generation
                                            || !view.git_graph_compare_center || !view.git_history_tab_open
                                            || view.git_diff_loading || view.git_branch_comparison.is_none()
                                            || !Arc::ptr_eq(&view.git_graph_compare_patch, &patch)
                                        {
                                            return Vec::new();
                                        }
                                        range
                                            .filter_map(|index| patch.rows.get(index))
                                            .map(|line| {
                                                div()
                                                    .h(px(21.0))
                                                    .px_2()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .font_family("JetBrains Mono")
                                                    .text_xs()
                                                    .whitespace_nowrap()
                                                    .when(line.hunk.is_some(), |row| {
                                                        row.bg(rgb(0x28364a))
                                                    })
                                                    .child(div().w(px(44.0)).flex_shrink_0()
                                                        .text_color(rgb(MUTED))
                                                        .child(line.old.map_or_else(String::new, |n| n.to_string())))
                                                    .child(div().w(px(44.0)).flex_shrink_0()
                                                        .text_color(rgb(MUTED))
                                                        .child(line.new.map_or_else(String::new, |n| n.to_string())))
                                                    .child(div().min_w_0()
                                                        .text_color(rgb(native_action_dialog_ui::git_patch_line_color(
                                                            &line.text,
                                                        )))
                                                        .child(line.text.clone()))
                                                    .into_any_element()
                                            })
                                            .collect::<Vec<_>>()
                                    }),
                                )
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .px_2()
                                .py_1()
                                .track_scroll(&self.git_graph_compare_scroll),
                            )
                        }))
                )
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_graph_preview_reuses_real_git_projection_allocations() {
        use alera_gpui_desktop::git_branch_compare::{diff_compared_file, full_compared_file};
        use alera_gpui_desktop::git_committed_preview_cache::CommittedPreviewCache;
        use git2::{Repository, Signature};
        use std::hint::black_box;
        use std::time::Instant;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let repo = Repository::init(root).unwrap();
        let sig = Signature::now("Test", "test@example.invalid").unwrap();
        let commit = |updated: bool| {
            let mut tree = repo.treebuilder(None).unwrap();
            for file in 0..3 {
                let text = (0..200).map(|line| {
                    let value = if updated && line % 13 == 0 { "new" } else { "old" };
                    format!("file {file} line {line}: {value}\n")
                }).collect::<String>();
                tree.insert(format!("file-{file}.txt"), repo.blob(text.as_bytes()).unwrap(), 0o100644).unwrap();
            }
            let tree = repo.find_tree(tree.write().unwrap()).unwrap();
            let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
            let parents = parent.iter().collect::<Vec<_>>();
            repo.commit(Some("HEAD"), &sig, &sig, "fixture", &tree, &parents).unwrap()
        };
        commit(false);
        let oid = commit(true);
        let snapshot = Arc::new(alera_gpui_desktop::git_branch_compare::compare_commit_files(root, &oid.to_string()).unwrap());
        let load = |index| {
            let text = diff_compared_file(root, &snapshot, index).unwrap();
            let full = full_compared_file(root, &snapshot, index, &text);
            let patch = CenterBranchPatch::with_full(&text, full);
            assert!(patch.projection.full_error.is_none());
            Arc::new(CachedGraphPreview::new(text, patch))
        };
        let mut cache = CommittedPreviewCache::default();
        cache.bind(1, &snapshot);
        let previews = (0..3).map(|index| {
            let preview = load(index);
            assert!(preview.retained_bytes > preview.text.capacity());
            assert!(cache.insert(1, &snapshot, index, preview.clone(), preview.retained_bytes));
            preview
        }).collect::<Vec<_>>();
        let mut cold = Vec::new();
        let mut warm = Vec::new();
        for round in 0..7 {
            let cold_run = || {
                let start = Instant::now();
                let actual = (0..3).map(|index| black_box(load(index))).collect::<Vec<_>>();
                let elapsed = start.elapsed().as_secs_f64() * 1000. / 3.;
                for (a, b) in actual.iter().zip(&previews) {
                    assert_eq!(a.text, b.text);
                    assert_eq!(a.patch.rows, b.patch.rows);
                    assert_eq!(a.patch.projection.full_rows, b.patch.projection.full_rows);
                    assert_eq!(a.patch.projection.structured, b.patch.projection.structured);
                    assert_eq!(a.patch.projection.split_rows, b.patch.projection.split_rows);
                    assert_eq!(a.patch.projection.full_unified_rows, b.patch.projection.full_unified_rows);
                }
                elapsed
            };
            let mut warm_run = || {
                let start = Instant::now();
                for _ in 0..1000 {
                    for (index, expected) in previews.iter().enumerate() {
                        let actual = cache.get(1, &snapshot, index).unwrap();
                        assert!(Arc::ptr_eq(&actual, expected));
                        black_box(actual.text.clone());
                        black_box(actual.patch.clone());
                    }
                }
                start.elapsed().as_secs_f64() * 1000. / 3000.
            };
            if round % 2 == 0 {
                cold.push(cold_run());
                warm.push(warm_run());
            } else {
                warm.push(warm_run());
                cold.push(cold_run());
            }
        }
        cold.sort_by(f64::total_cmp);
        warm.sort_by(f64::total_cmp);
        println!("GRAPH_PREVIEW_CACHE files=3 lines_per_file=200 rounds=7 cold_median_ms={:.6} warm_median_ms={:.6} retained_bytes={} hits=21000",
            cold[3], warm[3], previews.iter().map(|p| p.retained_bytes).sum::<usize>());
        // Force a deterministic selection burst while the first real worker
        // owns its slot. The other 126 intermediate requests never start.
        use alera_gpui_desktop::git_committed_preview_queue::{CommittedPreviewQueue, CommittedPreviewRequest};
        let mut queue = CommittedPreviewQueue::default();
        let request = |ticket: u64, index: usize| {
            CommittedPreviewRequest::new(1, ticket, root.to_path_buf(), snapshot.clone(), index, true, false).with_full(true)
        };
        let first = queue.enqueue(request(1, 0)).unwrap();
        let worker = first.clone();
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (resume_tx, resume_rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            entered_tx.send(()).unwrap();
            resume_rx.recv().unwrap();
            CachedGraphPreview::load(&worker, None)
        });
        entered_rx.recv().unwrap();
        for ticket in 2..=128 {
            let index = ticket as usize % 3;
            assert!(queue.enqueue(request(ticket, index)).is_none());
            assert!(queue.contains(1, ticket, &snapshot, index, true, false));
            // A duplicate click would take the foreground contains fast path.
            assert!(queue.start_next().is_none());
        }
        resume_tx.send(()).unwrap();
        let cancelled = thread.join().unwrap();
        assert_eq!(cancelled.err().as_deref(), Some("Committed preview cancelled"));
        assert!(queue.finish(&first));
        let last = queue.start_next().unwrap();
        assert_eq!(last.ticket, 128);
        assert_eq!(last.index, 2);
        let result = CachedGraphPreview::load(&last, None).unwrap();
        assert_eq!(result.text, previews[2].text);
        assert_eq!(result.patch.projection.full_rows, previews[2].patch.projection.full_rows);
        assert_eq!(result.patch.projection.structured, previews[2].patch.projection.structured);
        assert_eq!(result.patch.projection.split_rows, previews[2].patch.projection.split_rows);
        assert_eq!(result.patch.projection.full_unified_rows, previews[2].patch.projection.full_unified_rows);
        assert!(queue.finish(&last));
        assert!(queue.start_next().is_none());
        println!("GRAPH_PREVIEW_BURST requests=128 dispatched=2 cancelled=1 skipped=126 completed=1 max_inflight=1");

        let refreshed = Arc::new((*snapshot).clone());
        cache.bind(1, &refreshed);
        assert!(cache.get(1, &snapshot, 0).is_none());
        assert!(cache.get(1, &refreshed, 0).is_none());
        assert!(!cache.insert(1, &snapshot, 0, previews[0].clone(), previews[0].retained_bytes));
    }


    #[test]
    fn lazy_full_projection_loads_only_on_demand_and_reuses_changed_rows() {
        use alera_gpui_desktop::git_committed_preview_queue::{CommittedPreviewQueue, CommittedPreviewRequest};
        use git2::{Repository, Signature};
        use std::hint::black_box;
        use std::time::Instant;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let repo = Repository::init(root).unwrap();
        let sig = Signature::now("Test", "test@example.invalid").unwrap();
        let commit = |updated: bool| {
            let mut tree = repo.treebuilder(None).unwrap();
            for (name, count) in [("large.txt", 7000), ("over-limit.txt", 9000)] {
                let text = (0..count).map(|line| {
                    let value = if updated && line == 3500 { "new" } else { "old" };
                    format!("line {line:04} {value}\n")
                }).collect::<String>();
                tree.insert(name, repo.blob(text.as_bytes()).unwrap(), 0o100644).unwrap();
            }
            tree.insert("binary.bin", repo.blob(if updated { b"\0new\0" } else { b"\0old\0" }).unwrap(), 0o100644).unwrap();
            let tree = repo.find_tree(tree.write().unwrap()).unwrap();
            let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
            let parents = parent.iter().collect::<Vec<_>>();
            repo.commit(Some("HEAD"), &sig, &sig, "fixture", &tree, &parents).unwrap()
        };
        commit(false);
        let oid = commit(true);
        let snapshot = Arc::new(alera_gpui_desktop::git_branch_compare::compare_commit_files(root, &oid.to_string()).unwrap());
        let index = |name: &str| snapshot.files.iter().position(|file| file.display_path() == name).unwrap();
        let request = |index, full| CommittedPreviewRequest::new(
            1, 1, root.to_path_buf(), snapshot.clone(), index, true, false,
        ).with_full(full);
        let large = index("large.txt");
        let diff = CachedGraphPreview::load(&request(large, false), None).unwrap();
        assert!(diff.patch.full_deferred());
        assert!(diff.patch.projection.full_error.is_none());
        assert!(diff.patch.projection.full_rows.is_none());
        assert!(diff.patch.projection.full_unified_rows.is_none());
        assert_eq!(diff.patch.displayed_modes(true, true), (false, true));

        let upgrade = || CachedGraphPreview::load(
            &request(large, true), Some((diff.text.clone(), diff.patch.clone())),
        ).unwrap();
        let full = upgrade();
        assert!(!full.patch.full_deferred());
        assert_eq!(full.patch.displayed_modes(true, true), (true, true));
        assert_eq!(full.patch.projection.full_rows.as_ref().unwrap().len(), 7000);
        assert_eq!(full.text, diff.text);
        assert!(Arc::ptr_eq(&full.patch.rows, &diff.patch.rows));
        assert!(Arc::ptr_eq(&full.patch.hunks, &diff.patch.hunks));
        assert!(Arc::ptr_eq(full.patch.projection.structured.as_ref().unwrap(), diff.patch.projection.structured.as_ref().unwrap()));
        assert!(Arc::ptr_eq(full.patch.projection.split_rows.as_ref().unwrap(), diff.patch.projection.split_rows.as_ref().unwrap()));
        let eager = CachedGraphPreview::load(&request(large, true), None).unwrap();
        assert_eq!(full.patch.projection.full_rows, eager.patch.projection.full_rows);
        assert_eq!(full.patch.projection.full_unified_rows, eager.patch.projection.full_unified_rows);
        assert!(full.retained_bytes > diff.retained_bytes);

        // An upgrade cancelled before dispatch must leave the existing
        // changed-row projection unchanged and available for a later retry.
        let mut queue = CommittedPreviewQueue::default();
        let cancelled = queue.enqueue(request(large, true)).unwrap();
        queue.cancel();
        assert_eq!(CachedGraphPreview::load(&cancelled, Some((diff.text.clone(), diff.patch.clone()))).err().as_deref(), Some("Committed preview cancelled"));
        assert!(diff.patch.full_deferred());
        assert!(queue.finish(&cancelled));


        let big_index = index("over-limit.txt");
        let paged = CachedGraphPreview::load(&request(big_index, true), None).unwrap();
        let info = paged.patch.full_page.unwrap();
        assert_eq!(info.total_rows, 9000);
        assert_eq!(info.page_count(), 18);
        assert_eq!(info.first_change_page, Some(6));
        assert_eq!(paged.patch.projection.full_rows.as_ref().unwrap().len(), 512);
        assert_eq!(paged.patch.displayed_modes(true, true), (true, true));
        let retained_index = paged.patch.full_index.as_ref().unwrap().clone();
        assert!(paged.retained_bytes >= retained_index.retained_bytes());
        assert_eq!(retained_index.adjacent_change_page(0, true), Some(6));
        // The next page must not reopen Git: deliberately provide a path
        // that is not a repository, keeping the exact verified base.
        let mut page_request = request(big_index, true).with_page(info.first_change_page.unwrap());
        page_request.root = root.join("missing-repository");
        let changed = CachedGraphPreview::load(
            &page_request,
            Some((paged.text.clone(), paged.patch.clone())),
        ).unwrap();
        assert_eq!(changed.patch.full_page.unwrap().page, 6);
        assert!(Arc::ptr_eq(&retained_index, changed.patch.full_index.as_ref().unwrap()));
        assert!(changed.patch.projection.full_rows.as_ref().unwrap().iter().any(|row| {
            row.new.as_ref().is_some_and(|cell| cell.line == 3501 && cell.text.contains("new"))
        }));
        assert!(Arc::ptr_eq(paged.patch.projection.split_rows.as_ref().unwrap(), changed.patch.projection.split_rows.as_ref().unwrap()));
        assert_eq!(paged.text, changed.text);
        let last = CachedGraphPreview::load(
            &request(big_index, true).with_page(info.page_count() - 1),
            Some((changed.text.clone(), changed.patch.clone())),
        ).unwrap();
        assert_eq!(last.patch.projection.full_rows.as_ref().unwrap().last().unwrap().new.as_ref().unwrap().line, 9000);
        assert_eq!(last.patch.projection.full_rows.as_ref().unwrap().len(), 296);
        assert!(Arc::ptr_eq(&retained_index, last.patch.full_index.as_ref().unwrap()));
        assert!(CachedGraphPreview::load(
            &request(big_index, true).with_page(info.page_count()),
            Some((last.text.clone(), last.patch.clone())),
        ).is_err());
        assert_eq!(last.patch.full_page.unwrap().page, 17);
        println!("PAGED_GRAPH_FULL rows=9000 pages={} first_change_page={} first_page_bytes={} last_page_bytes={}",
            info.page_count(), info.first_change_page.unwrap() + 1, paged.retained_bytes, last.retained_bytes);

        for name in ["binary.bin"] {
            let selected = index(name);
            let diff = CachedGraphPreview::load(&request(selected, false), None).unwrap();
            assert!(diff.patch.full_deferred());
            assert!(diff.patch.projection.full_error.is_none());
            let failed = CachedGraphPreview::load(
                &request(selected, true), Some((diff.text.clone(), diff.patch.clone())),
            ).unwrap();
            assert!(!failed.patch.full_deferred());
            assert!(failed.patch.projection.full_error.is_some());
            assert!(failed.patch.projection.full_rows.is_none());
            assert_eq!(failed.text, diff.text);
            assert!(Arc::ptr_eq(&failed.patch.rows, &diff.patch.rows));
        }
        let truncated = CenterBranchPatch::differences("@@ -1 +1 @@\n-old\n+new\n... preview truncated");
        assert!(!truncated.full_deferred());
        assert!(truncated.projection.full_error.is_some());

        let mut lazy_times = Vec::new();
        let mut eager_times = Vec::new();
        let mut upgrade_times = Vec::new();
        let timed = |full| {
            let start = Instant::now();
            let value = black_box(CachedGraphPreview::load(&request(large, full), None).unwrap());
            let elapsed = start.elapsed().as_secs_f64() * 1000.;
            assert_eq!(value.patch.full_deferred(), !full);
            elapsed
        };
        for round in 0..7 {
            if round % 2 == 0 {
                eager_times.push(timed(true)); lazy_times.push(timed(false));
            } else {
                lazy_times.push(timed(false)); eager_times.push(timed(true));
            }
            let start = Instant::now();
            let value = black_box(upgrade());
            upgrade_times.push(start.elapsed().as_secs_f64() * 1000.);
            assert_eq!(value.patch.projection.full_rows, eager.patch.projection.full_rows);
        }
        lazy_times.sort_by(f64::total_cmp);
        eager_times.sort_by(f64::total_cmp);
        upgrade_times.sort_by(f64::total_cmp);
        println!("LAZY_GRAPH_FULL lines=7000 rounds=7 eager_ms={:.6} lazy_ms={:.6} upgrade_ms={:.6} eager_bytes={} lazy_bytes={}",
            eager_times[3], lazy_times[3], upgrade_times[3], full.retained_bytes, diff.retained_bytes);
    }


    #[test]
    fn graph_comparison_projects_all_four_modes_and_preserves_safe_fallback() {
        let patch = "@@ -2 +2 @@\n-old\n+new\n";
        let full = alera_gpui_desktop::git_file_split_diff::expand_git_patch_to_full_file(
            patch, "context\nold\nend\n", "context\nnew\nend\n",
        );
        let projection = CenterBranchPatch::with_full(patch, full);
        for (full, split) in [(false, false), (false, true), (true, false), (true, true)] {
            assert_eq!(projection.displayed_modes(full, split), (full, split));
        }
        assert!(projection.projection.structured.is_some());
        assert!(projection.projection.split_rows.is_some());
        let rows = projection.projection.full_unified_rows.as_ref().unwrap();
        assert!(rows.iter().any(|row| row.text == "context"));
        assert!(rows.iter().any(|row| row.text == "end"));
        assert!(projection.projection.full_error.is_none());
        let fallback = CenterBranchPatch::with_full(patch, Err("Binary object".into()));
        assert_eq!(fallback.displayed_modes(true, true), (false, true));
        assert_eq!(fallback.projection.full_error.as_deref(), Some("Binary object"));
        let truncated = CenterBranchPatch::with_full(
            "@@ -1 +1 @@\n-old\n+new\n... preview truncated",
            Err("Truncated".into()),
        );
        assert_eq!(truncated.displayed_modes(true, true), (false, false));
        assert!(truncated.projection.split_rows.is_none());
    }

    #[test]
    fn branch_patch_gutters_track_both_directions_and_header_resets() {
        let patch = concat!(
            "main -> topic (committed tips)\n",
            "shared.txt [M]\n",
            "\n",
            "diff --git a/shared.txt b/shared.txt\n",
            "--- a/shared.txt\n",
            "+++ b/shared.txt\n",
            "@@ -3,2 +3,2 @@\n",
            "-old\n",
            "+new\n",
            " shared\n",
            "@@ -21 +21 @@\n",
            "-before\n",
            "+after\n",
        );
        let parsed = CenterBranchPatch::parse(patch);
        let rows = &parsed.rows;
        let delete = rows.iter().find(|row| row.text == "-old").unwrap();
        assert_eq!((delete.old, delete.new), (Some(3), None));
        let add = rows.iter().find(|row| row.text == "+new").unwrap();
        assert_eq!((add.old, add.new), (None, Some(3)));
        let context = rows.iter().find(|row| row.text == " shared").unwrap();
        assert_eq!((context.old, context.new), (Some(4), Some(4)));
        assert_eq!(
            parsed.hunk_target(None, true).map(|t| t.0),
            Some(0)
        );
        assert_eq!(
            parsed.hunk_target(Some(0), true).map(|t| t.0),
            Some(1)
        );
        assert_eq!(
            parsed.hunk_target(Some(1), false).map(|t| t.0),
            Some(0)
        );
        assert_eq!(parsed.hunk_target(Some(1), true), None);
        assert_eq!(parsed.hunk_target(Some(0), false), None);
        assert_eq!(parsed.hunk_target(None, false), None);
    }

    #[test]
    fn cached_hunk_index_matches_complete_scan_and_rejects_stale_ordinals() {
        let mut patch = String::new();
        for index in 0..2048 {
            let line = index * 4 + 1;
            patch.push_str(&format!("@@ -{line},2 +{line},2 @@\n-old\n+new\n ctx\n"));
        }
        let parsed = CenterBranchPatch::parse(&patch);
        assert_eq!(parsed.rows.len(), 8192);
        let expected = parsed.rows.iter().enumerate()
            .filter_map(|(index, row)| row.hunk.map(|_| index)).collect::<Vec<_>>();
        assert_eq!(parsed.hunks.as_ref(), &expected);
        assert_eq!(parsed.hunks.len(), 2048);
        for (ordinal, &row) in expected.iter().enumerate() {
            assert_eq!(parsed.hunk_target(if ordinal == 0 { None } else { Some(ordinal - 1) }, true), Some((ordinal, row)));
            if ordinal + 1 < expected.len() {
                assert_eq!(parsed.hunk_target(Some(ordinal + 1), false), Some((ordinal, row)));
            }
        }
        for stale in [expected.len(), expected.len() + 1, usize::MAX] {
            assert_eq!(parsed.hunk_target(Some(stale), false), None);
            assert_eq!(parsed.hunk_target(Some(stale), true), None);
        }
        assert_eq!(parsed.hunk_target(Some(expected.len() - 1), true), None);
    }

    #[test]
    #[ignore = "paired CPU benchmark of hunk navigation only"]
    fn benchmark_cached_branch_hunk_navigation() {
        use std::hint::black_box;
        use std::time::Instant;
        let mut text = String::new();
        for index in 0..1024 {
            let line = index * 8 + 1;
            text.push_str(&format!("@@ -{line},4 +{line},4 @@\n-old\n+new\n a\n b\n c\n"));
        }
        let parsed = CenterBranchPatch::parse(&text);
        let count = parsed.hunks.len();
        let mut scan_times = Vec::new();
        let mut indexed_times = Vec::new();
        let reps = 1000usize;
        let scan = || {
            let start = Instant::now();
            let mut result = 0usize;
            for i in 0..reps {
                let rows = black_box(&parsed.rows);
                let positions = rows.iter().enumerate().filter_map(|(index, row)| row.hunk.map(|_| index)).collect::<Vec<_>>();
                result ^= black_box(positions[(i % count + 1) % count]);
            }
            (start.elapsed().as_secs_f64() * 1000., result)
        };
        let indexed = || {
            let start = Instant::now();
            let mut result = 0usize;
            for i in 0..reps {
                let target = (i % count + 1) % count;
                let selected = if target == 0 { None } else { Some(target - 1) };
                result ^= black_box(black_box(&parsed).hunk_target(selected, true).unwrap().1);
            }
            (start.elapsed().as_secs_f64() * 1000., result)
        };
        for round in 0..7 {
            let (old, new) = if round % 2 == 0 {
                let old = scan(); let new = indexed(); (old, new)
            } else {
                let new = indexed(); let old = scan(); (old, new)
            };
            assert_eq!(old.1, new.1);
            scan_times.push(old.0); indexed_times.push(new.0);
        }
        scan_times.sort_by(f64::total_cmp); indexed_times.sort_by(f64::total_cmp);
        println!("BRANCH_HUNK_INDEX rows={} hunks={} lookups={reps} old_ms={:.6} new_ms={:.6}",
            parsed.rows.len(), count, scan_times[3], indexed_times[3]);
    }

    #[test]
    fn branch_patch_limits_are_bounded_and_renames_have_no_false_hunks() {
        let rename = "main -> topic\nold.txt -> renamed.txt [R]\n\n\
diff --git a/old.txt b/renamed.txt\nsimilarity index 100%\n\
rename from old.txt\nrename to renamed.txt\n";
        let parsed = CenterBranchPatch::parse(rename);
        let rows = &parsed.rows;
        assert!(rows.iter().all(|row| row.hunk.is_none()));
        assert!(rows
            .iter()
            .all(|row| row.old.is_none() && row.new.is_none()));
        assert_eq!(parsed.hunk_target(None, true), None);
        let huge = format!("@@ -1 +1 @@\n+{}\n", "界".repeat(6000));
        let rows = parse_center_branch_patch_rows(&huge);
        assert!(rows[1].text.chars().count() <= 4120);
        assert!(rows[1].text.contains("row clipped"));
        let huge_rows = format!("@@ -1 +1 @@\n{}", " ctx\n".repeat(8300));
        let rows = parse_center_branch_patch_rows(&huge_rows);
        assert_eq!(rows.len(), 8193);
        assert!(rows.last().unwrap().text.contains("row limit"));
    }
}
