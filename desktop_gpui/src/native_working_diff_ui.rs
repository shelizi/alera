//! Working-tree and index diffs in their own workbench tabs.
//!
//! As in Classic, one click opens a preview tab that the next click replaces,
//! and a double click keeps it. The view is read-only: it owns no Editor
//! document, Terminal session or Git write.

use super::*;
use alera_gpui_desktop::git_working_diff_tabs::{
    working_diff_area_from_key, working_diff_area_key, WorkingDiffKey, WorkingDiffOpen,
    WorkingDiffTarget,
};
use alera_gpui_desktop::git_inspect::GitPatchPage;
use alera_gpui_desktop::plain_relative_path::is_plain_relative_path;
use alera_gpui_desktop::workbench_layout_store::SavedGitDiffTab;
use native_action_dialog_ui::{git_patch_line_color, parse_git_diff_rows};
use native_branch_range_ui::reading_ui::Reading;

const MAX_DIFF_PAGES: usize = 32;

/// What one diff tab shows. It starts empty and is read when first drawn.
#[derive(Default)]
pub(super) struct WorkingDiffView {
    /// Newest read of this tab; an older answer is dropped.
    request: u64,
    loading: bool,
    /// Changes only when the shown text does, so a refresh without changes
    /// keeps the scroll position, the selected hunk and an AI review.
    content: u64,
    start_line: usize,
    next_line: Option<usize>,
    previous_starts: Vec<usize>,
    text: Option<String>,
    error: Option<String>,
    rows: Arc<Vec<CenterGitDiffRow>>,
    hunk: Option<usize>,
    scroll: UniformListScrollHandle,
    pub(super) reading: Reading,
}

impl WorkingDiffView {
    /// The page on screen, or None before it was read from Git.
    pub(super) fn mcp_text(&self) -> Option<&str> {
        self.text.as_deref().filter(|text| self.error.is_none() && text.len() <= alera_core::mcp_editor::MAX_EDITOR_CHARS)
    }

    /// One page as the AI reading tools take it.
    pub(super) fn reading_patch(&self, all_changes: bool) -> Option<Vec<u8>> {
        alera_gpui_desktop::reading_diff::file_patch(
            self.text.as_deref()?, self.start_line, self.previous_starts.len(), self.next_line, all_changes,
        ).map(|patch| patch.as_bytes().to_vec())
    }

    pub(super) fn content(&self) -> u64 { self.content }

    pub(super) fn shows(&self, content: u64) -> bool { self.content == content && !self.loading }
}

/// All Changes is the largest text this view shows.
const MAX_CENTER_DIFF_SOURCE_BYTES: usize = alera_gpui_desktop::git_inspect::MAX_ALL_CHANGES_BYTES + 1024;
const MAX_CENTER_DISPLAY_LINE_CHARS: usize = 4096;

#[derive(Clone)]
struct CenterGitDiffRow {
    text: String,
    old: Option<usize>,
    new: Option<usize>,
    hunk: Option<(usize, usize)>,
}

fn center_git_diff_rows(patch: &str) -> Vec<CenterGitDiffRow> {
    if patch.len() > MAX_CENTER_DIFF_SOURCE_BYTES {
        return Vec::new();
    }
    // A bounded page can have up to 32k one-byte lines. UniformList paints
    // only the visible range, rather than creating 32k GPUI Div elements.
    parse_git_diff_rows(patch, MAX_CENTER_DIFF_SOURCE_BYTES)
        .into_iter()
        .map(|row| {
            let mut text = row
                .text
                .chars()
                .take(MAX_CENTER_DISPLAY_LINE_CHARS)
                .collect::<String>();
            if row.text.chars().count() > MAX_CENTER_DISPLAY_LINE_CHARS {
                text.push_str(" … row display clipped; expand Diff for original");
            }
            CenterGitDiffRow {
                text,
                old: row.old,
                new: row.new,
                hunk: row.hunk,
            }
        })
        .collect()
}

fn hunk_positions(rows: &[CenterGitDiffRow]) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter_map(|(index, row)| row.hunk.map(|_| index))
        .collect()
}

fn is_non_diffable_git_patch(
    result: &Result<alera_gpui_desktop::git_inspect::GitPatchPage, String>,
    relative: &std::path::Path,
) -> bool {
    match result {
        Err(error) => error.contains("binary or not UTF-8"),
        Ok(page) => {
            if page.text.lines().any(|line| line.starts_with("@@ ")) {
                return false;
            }
            page.text.lines().any(|line| {
                line.starts_with("Binary files ")
                    || line == "GIT binary patch"
                    || line == "Untracked file is too large for Native text preview"
            }) || alera_gpui_desktop::model::external_document_format(relative)
        }
    }
}

/// A fresh page starts at its first hunk; a previous/next click never wraps,
/// overflows or jumps to a hunk from an obsolete page.
fn adjacent_hunk_index(selected: Option<usize>, count: usize, next: bool) -> Option<usize> {
    if next {
        match selected {
            None if count > 0 => Some(0),
            Some(index) => index.checked_add(1).filter(|next| *next < count),
            _ => None,
        }
    } else {
        selected
            .filter(|index| *index < count)
            .and_then(|index| index.checked_sub(1))
    }
}

fn center_hunk_controls(selected: Option<usize>, count: usize) -> (usize, bool, bool) {
    if selected.is_some_and(|index| index >= count) {
        return (0, false, false);
    }
    (
        selected.map_or(0, |index| index.saturating_add(1)),
        adjacent_hunk_index(selected, count, false).is_some(),
        adjacent_hunk_index(selected, count, true).is_some(),
    )
}

fn center_hunk_target(
    rows: &[CenterGitDiffRow],
    selected: Option<usize>,
    next: bool,
) -> Option<(usize, usize)> {
    let positions = hunk_positions(rows);
    let target = adjacent_hunk_index(selected, positions.len(), next)?;
    positions.get(target).copied().map(|row| (target, row))
}

impl Workbench {
    /// A click on a changed file. The second click of a double click keeps
    /// the preview, and the open-beside modifier uses the other pane.
    pub(super) fn open_git_sidebar_file_diff(
        &mut self, relative: PathBuf, area: GitChangeArea, event: &gpui::ClickEvent, cx: &mut Context<Self>,
    ) {
        if area == GitChangeArea::Conflicts {
            self.open_index_git_conflict(relative, cx);
            return;
        }
        let beside = Self::is_open_beside_modifier(&event.modifiers());
        let target = WorkingDiffTarget::File { relative, area: Some(area) };
        self.open_working_diff(target.clone(), true, beside, cx);
        // The list keeps this diff when a second click follows.
        let key = WorkingDiffKey { root: self.git_root().to_path_buf(), repository: self.git_scope(), target };
        self.git_clicked_diff = self.working_diffs.find(&key);
    }

    pub(super) fn open_git_all_changes_diff(&mut self, cx: &mut Context<Self>) {
        if self.git_snapshot.is_none() {
            self.git_action_status = "Load Source Control before opening All Changes".into();
            cx.notify();
            return;
        }
        self.open_working_diff(WorkingDiffTarget::AllChanges, false, false, cx);
    }

    pub(super) fn open_working_diff(
        &mut self, target: WorkingDiffTarget, preview: bool, beside: bool, cx: &mut Context<Self>,
    ) {
        let key = WorkingDiffKey { root: self.git_root().to_path_buf(), repository: self.git_scope(), target };
        let pane = match (self.mixed_panes.focused_pane(), beside) {
            (PaneSlot::Primary, true) | (PaneSlot::Secondary, false) => PaneSlot::Secondary,
            _ => PaneSlot::Primary,
        };
        // Diffs and commits share one preview per pane, whichever was opened.
        let previous = (preview && self.working_diffs.find(&key).is_none())
            .then(|| self.preview_tab_in(pane)).flatten();
        let replace = match &previous { Some(WorkbenchTabIdentity::GitWorkingDiff(id)) => Some(*id), _ => None };
        let Some(opened) = self.working_diffs.open(key, preview, replace) else {
            self.model.set_error_status(tr(self.settings_menu_locale, "Close a diff tab before opening another one"));
            cx.notify();
            return;
        };
        let instance = opened.instance();
        let identity = WorkbenchTabIdentity::GitWorkingDiff(instance);
        self.reveal_git_tab(&identity, cx);
        if matches!(opened, WorkingDiffOpen::Added(_)) && pane == PaneSlot::Secondary && self.mixed_panes.has_secondary() {
            self.mixed_panes.move_to(&identity, pane);
            self.mixed_panes.activate(&identity);
        }
        if beside && !self.mixed_panes.tabs_in(pane).contains(&identity) {
            self.move_non_editor_tab_beside(&identity, cx);
        }
        if let Some(previous) = previous.filter(|id| *id != identity) {
            self.close_mixed_tab(&previous, cx);
        }
        // A replaced view holds no request number, so its old answer is dropped.
        match opened {
            WorkingDiffOpen::Existing(_) => self.refresh_working_diff(instance, cx),
            _ => self.load_working_diff(instance, 0, Vec::new(), false, cx),
        }
        self.save_mixed_pane_layout(cx);
        cx.notify();
    }

    /// Show a Git tab above every other center view and give it the focus.
    pub(super) fn reveal_git_tab(&mut self, identity: &WorkbenchTabIdentity, cx: &mut Context<Self>) {
        self.clear_dashboard_popup_state();
        self.global_agent_maximized = false;
        self.uncover_workspace();
        self.global_agent_history_open = false;
        self.agent_navigation.cancel();
        self.active_git_compare_tab = None;
        self.active_pinned_conflict = None;
        self.active_branch_range_tab = match identity { WorkbenchTabIdentity::GitBranchCompare(id) => Some(*id), _ => None };
        self.active_working_diff = match identity { WorkbenchTabIdentity::GitWorkingDiff(id) => Some(*id), _ => None };
        self.markdown_previews.active = match identity { WorkbenchTabIdentity::MarkdownPreview(id) => Some(*id), _ => None };
        self.git_graph_center_open = false;
        self.git_original_active = false;
        self.explorer_preview_active = false;
        self.center_git_conflict_request = self.center_git_conflict_request.wrapping_add(1);
        self.center_git_conflict = None;
        self.clear_terminal_text_inputs(cx);
        self.sync_mixed_tabs(cx);
        self.mixed_tabs.select(identity);
        self.mixed_panes.activate(identity);
        // A replaced preview keeps its place, so ask for the scroll again.
        for strip in &mut self.tab_strips { strip.1 = None; }
    }

    pub(super) fn is_preview_tab(&self, identity: &WorkbenchTabIdentity) -> bool {
        match identity {
            WorkbenchTabIdentity::GitWorkingDiff(id) => self.working_diffs.is_preview(*id),
            WorkbenchTabIdentity::GitBranchCompare(id) =>
                self.git_branch_range_tabs.iter().any(|tab| tab.instance == *id && tab.preview),
            WorkbenchTabIdentity::Editor { instance, .. } => self.preview_editors.contains(instance),
            _ => false,
        }
    }

    pub(super) fn preview_tab_in(&self, pane: PaneSlot) -> Option<WorkbenchTabIdentity> {
        self.mixed_panes.tabs_in(pane).iter().find(|id| self.is_preview_tab(id)).cloned()
    }

    pub(super) fn keep_preview_tab(&mut self, identity: &WorkbenchTabIdentity, cx: &mut Context<Self>) {
        let kept = match identity {
            WorkbenchTabIdentity::GitWorkingDiff(id) => self.working_diffs.keep(*id),
            WorkbenchTabIdentity::GitBranchCompare(id) => self.git_branch_range_tabs.iter_mut()
                .find(|tab| tab.instance == *id).is_some_and(|tab| std::mem::take(&mut tab.preview)),
            WorkbenchTabIdentity::Editor { instance, .. } => self.preview_editors.remove(instance),
            _ => false,
        };
        if kept {
            self.save_mixed_pane_layout(cx);
            cx.notify();
        }
    }

    /// Quick Open's Open Beside: the file takes the preview place of the other
    /// pane, as in Classic. A file that was open to stay keeps its tab.
    pub(super) fn open_file_preview_beside(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let before = self.editor_instance_for_path(path, cx).map(|(_, instance)| instance);
        let preview = before.is_none_or(|instance| self.preview_editors.contains(&instance));
        if !self.open_file_beside(path, window, cx) { return false; }
        let Some((pane, instance)) = self.editor_instance_for_path(path, cx).filter(|_| preview) else { return true; };
        self.sync_mixed_tabs(cx);
        let previous = self.preview_tab_in(pane);
        self.preview_editors.insert(instance);
        if let Some(previous) = previous { self.close_mixed_tab(&previous, cx); }
        self.save_mixed_pane_layout(cx);
        true
    }

    /// A diff for a view of another worktree. A newer one takes the place of
    /// `previous`, and the same one is read again.
    pub(super) fn review_working_diff(
        &mut self, previous: Option<u64>, target: WorkingDiffTarget, cx: &mut Context<Self>,
    ) -> Option<u64> {
        let key = WorkingDiffKey { root: self.git_root().to_path_buf(), repository: self.git_scope(), target };
        if let Some(previous) = previous.filter(|id| self.working_diffs.get(*id).is_some_and(|tab| tab.key != key)) {
            self.working_diffs.close(previous);
        }
        let opened = self.working_diffs.open(key, false, None)?;
        match opened {
            WorkingDiffOpen::Existing(instance) => self.refresh_working_diff(instance, cx),
            _ => self.load_working_diff(opened.instance(), 0, Vec::new(), false, cx),
        }
        Some(opened.instance())
    }

    pub(super) fn close_working_diff(&mut self, instance: u64) {
        self.working_diffs.close(instance);
        if self.active_working_diff == Some(instance) { self.active_working_diff = None; }
    }

    /// Read the shown page again without blanking it.
    pub(super) fn refresh_working_diff(&mut self, instance: u64, cx: &mut Context<Self>) {
        let Some(view) = self.working_diffs.get(instance).map(|tab| &tab.view) else { return; };
        if view.loading { return; }
        let (start, previous) = (view.start_line, view.previous_starts.clone());
        self.load_working_diff(instance, start, previous, view.content != 0, cx);
    }

    /// Git changed: visible diffs of this repository follow it. A hidden one
    /// is read again when it is selected.
    pub(super) fn refresh_visible_working_diffs(&mut self, cx: &mut Context<Self>) {
        for pane in [PaneSlot::Primary, PaneSlot::Secondary] {
            let Some(WorkbenchTabIdentity::GitWorkingDiff(instance)) = self.mixed_panes.active_in(pane) else { continue; };
            let instance = *instance;
            if self.working_diffs.get(instance).is_some_and(|tab| tab.key.root == self.git_root()) {
                self.refresh_working_diff(instance, cx);
            }
        }
    }

    fn change_working_diff_page(&mut self, instance: u64, next: bool, cx: &mut Context<Self>) {
        let Some(view) = self.working_diffs.get(instance).map(|tab| &tab.view) else { return; };
        if view.loading { return; }
        let mut previous = view.previous_starts.clone();
        let start = if next {
            let Some(start) = view.next_line.filter(|_| previous.len() + 1 < MAX_DIFF_PAGES) else { return; };
            previous.push(view.start_line);
            start
        } else {
            let Some(start) = previous.pop() else { return; };
            start
        };
        self.load_working_diff(instance, start, previous, false, cx);
    }

    fn load_working_diff(
        &mut self, instance: u64, start_line: usize, previous_starts: Vec<usize>, quiet: bool, cx: &mut Context<Self>,
    ) {
        self.working_diff_request += 1;
        let request = self.working_diff_request;
        let generation = self.workspace_generation;
        let Some(tab) = self.working_diffs.get_mut(instance) else { return; };
        let key = tab.key.clone();
        tab.view.request = request;
        if !quiet {
            tab.view.loading = true;
            tab.view.start_line = start_line;
            tab.view.previous_starts = previous_starts;
        }
        cx.spawn(async move |view, cx| {
            let (result, document) = cx.background_spawn(async move {
                let result = match &key.target {
                    WorkingDiffTarget::AllChanges => read_all_changes_diff(&key.root),
                    WorkingDiffTarget::Recorded { patch, .. } => Ok(GitPatchPage {
                        text: patch.to_string(), start_line: 0, next_line: None, clipped_long_line: false,
                    }),
                    WorkingDiffTarget::File { relative, area: Some(area) } =>
                        read_file_diff_page_for_area(&key.root, relative, *area, start_line),
                    WorkingDiffTarget::File { relative, area: None } => read_file_diff_page(&key.root, relative, start_line),
                };
                let document = key.target.relative().filter(|relative| {
                    !quiet && start_line == 0 && is_non_diffable_git_patch(&result, relative)
                }).and_then(|relative| previewable_document(&key.root, relative));
                (result, document)
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation { return; }
                let identity = WorkbenchTabIdentity::GitWorkingDiff(instance);
                let shown = view.mixed_panes.active_in(view.mixed_panes.focused_pane()) == Some(&identity);
                let ticket = view.working_diff_request + 1;
                let Some(tab) = view.working_diffs.get_mut(instance).filter(|tab| tab.view.request == request) else { return; };
                // A binary document has no text diff: show the document itself.
                if let Some(document) = document.filter(|_| shown) {
                    view.close_mixed_tab(&identity, cx);
                    view.open_native_document_preview_from_git_diff(&document, cx);
                    return;
                }
                let state = &mut tab.view;
                state.loading = false;
                let (text, next_line, error) = match result {
                    Ok(page) => (Some(page.text), page.next_line, None),
                    Err(error) => (None, None, Some(error)),
                };
                state.next_line = next_line;
                let same = state.content != 0 && quiet && state.text == text && state.error == error;
                if !same {
                    state.content = ticket;
                    state.rows = Arc::new(text.as_deref().map(center_git_diff_rows).unwrap_or_default());
                    state.text = text;
                    state.error = error;
                    state.hunk = None;
                    state.reading = Reading::default();
                    if !quiet { state.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top); }
                    view.working_diff_request = ticket;
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }

    fn go_to_working_diff_hunk(&mut self, instance: u64, next: bool, cx: &mut Context<Self>) {
        let Some(view) = self.working_diffs.get_mut(instance).map(|tab| &mut tab.view).filter(|view| !view.loading) else { return; };
        if let Some((selected, row)) = center_hunk_target(&view.rows, view.hunk, next) {
            view.hunk = Some(selected);
            view.scroll.scroll_to_item(row, gpui::ScrollStrategy::Center);
            cx.notify();
        }
    }

    /// Open diffs as the saved layout describes them. A replaceable preview is
    /// saved too, as in Classic.
    pub(super) fn saved_working_diffs(&self) -> Vec<SavedGitDiffTab> {
        self.working_diffs.entries().iter().filter_map(|tab| {
            let identity = WorkbenchTabIdentity::GitWorkingDiff(tab.instance);
            let (path, area) = match &tab.key.target {
                WorkingDiffTarget::Recorded { .. } => return None,
                WorkingDiffTarget::AllChanges => (None, None),
                WorkingDiffTarget::File { relative, area } => (
                    Some(relative.to_str()?.replace('\\', "/")),
                    match area { Some(area) => Some(working_diff_area_key(*area)?.to_owned()), None => None },
                ),
            };
            let pane = if self.mixed_panes.tabs_in(PaneSlot::Secondary).contains(&identity) { PaneSlot::Secondary } else { PaneSlot::Primary };
            Some(SavedGitDiffTab {
                repository: tab.key.repository.clone(), path, area,
                preview: tab.preview,
                secondary: pane == PaneSlot::Secondary,
                pinned: self.mixed_tabs.is_pinned(&identity),
                active: self.mixed_panes.active_in(pane) == Some(&identity),
            })
        }).collect()
    }

    /// Recreate the tabs only. Each diff is read from Git when it is shown.
    pub(super) fn load_saved_working_diffs(&mut self, saved: &[SavedGitDiffTab]) {
        self.working_diffs.reset();
        self.active_working_diff = None;
        self.markdown_previews.active = None;
        for item in saved {
            if let Some(key) = self.saved_working_diff_key(item) { self.working_diffs.open(key, item.preview, None); }
        }
    }

    fn saved_working_diff_key(&self, saved: &SavedGitDiffTab) -> Option<WorkingDiffKey> {
        let root = match &saved.repository {
            None => self.workspace_git_root().to_path_buf(),
            Some(repository) => {
                let relative = Path::new(repository);
                let root = self.model.root().join(relative);
                (is_plain_relative_path(relative) && root.is_dir()).then_some(root)?
            }
        };
        let target = match &saved.path {
            None => WorkingDiffTarget::AllChanges,
            Some(path) => WorkingDiffTarget::File {
                relative: is_plain_relative_path(Path::new(path)).then(|| Path::new(path).components().collect())?,
                area: match &saved.area { Some(area) => Some(working_diff_area_from_key(area)?), None => None },
            },
        };
        Some(WorkingDiffKey { root, repository: saved.repository.clone(), target })
    }

    /// Put restored diff tabs back into their panes. `active` runs after the
    /// other tabs were activated, or they would take the saved selection.
    pub(super) fn place_saved_working_diffs(&mut self, saved: &SavedWorkbenchLayoutV1, active: bool, cx: &mut Context<Self>) {
        let focused = if saved.focused_pane == SavedWorkbenchPane::Secondary && self.mixed_panes.has_secondary() {
            PaneSlot::Secondary
        } else {
            PaneSlot::Primary
        };
        for item in &saved.git_diff_tabs {
            let Some(instance) = self.saved_working_diff_key(item).and_then(|key| self.working_diffs.find(&key)) else { continue; };
            let identity = WorkbenchTabIdentity::GitWorkingDiff(instance);
            if !active {
                if item.secondary && saved.split_enabled { self.mixed_panes.move_to(&identity, PaneSlot::Secondary); }
                if item.pinned { self.mixed_tabs.set_pinned(&identity, true); }
            } else if item.active {
                self.mixed_panes.activate(&identity);
                if self.mixed_panes.tabs_in(focused).contains(&identity) {
                    self.mixed_tabs.select(&identity);
                    self.git_graph_center_open = false;
                    self.active_working_diff = Some(instance);
                }
            }
        }
        if active { self.mixed_panes.focus_pane(focused); }
        cx.notify();
    }

    pub(super) fn render_working_diff(&mut self, instance: u64, cx: &mut Context<Self>) -> gpui::AnyElement {
        // Restored tabs are read when they are first shown.
        if self.working_diffs.get(instance).is_some_and(|tab| tab.view.content == 0 && !tab.view.loading) {
            self.load_working_diff(instance, 0, Vec::new(), false, cx);
        }
        let locale = self.settings_menu_locale;
        let Some(tab) = self.working_diffs.get(instance) else { return div().into_any_element(); };
        let view = &tab.view;
        let loading = view.loading;
        let all_changes = tab.key.target.relative().is_none();
        let read_only = self.read_only_view;
        let title = match &tab.key.target {
            WorkingDiffTarget::AllChanges | WorkingDiffTarget::Recorded { .. } => tab.key.title(locale),
            WorkingDiffTarget::File { relative, .. } => {
                let path = relative.to_string_lossy().replace('\\', "/");
                match &tab.key.repository { Some(repository) => format!("{repository}/{path}"), None => path }
            }
        };
        let area = match &tab.key.target {
            WorkingDiffTarget::File { area: Some(area), .. } => Some(match area {
                GitChangeArea::Staged => "Staged",
                GitChangeArea::Untracked => "Untracked",
                GitChangeArea::Changes | GitChangeArea::Conflicts => "Unstaged",
            }),
            _ => None,
        };
        let page = view.previous_starts.len() + 1;
        let paged = page > 1 || view.next_line.is_some();
        let can_previous_page = !loading && page > 1;
        let can_next_page = !loading && view.next_line.is_some() && page < MAX_DIFF_PAGES;
        let notice = if loading {
            Some(tr(locale, "Loading changes..."))
        } else if let Some(error) = &view.error {
            // A discarded new file is unknown to Git altogether.
            Some(if error.contains("stale") || error.contains("status of nonexistent file") {
                tr(locale, "This file has no changes here anymore.")
            } else {
                tr(locale, "Cannot show these changes: {error}").replace("{error}", error)
            })
        } else if view.rows.is_empty() {
            Some(tr(locale, "This file has no changes here anymore."))
        } else {
            None
        };
        let rows = if notice.is_none() { view.rows.clone() } else { Arc::new(Vec::new()) };
        let hunk_count = rows.iter().filter(|row| row.hunk.is_some()).count();
        let (selected_hunk, can_previous_hunk, can_next_hunk) = center_hunk_controls(view.hunk, hunk_count);
        let count = rows.len();
        let scroll = view.scroll.clone();
        let open_path = tab.key.target.relative().map(|relative| tab.key.root.join(relative))
            .filter(|path| !read_only && !loading && path.is_file());
        let (reading_bar, reading_body) = self.working_diff_reading_ui(instance, cx);
        let reading_visible = reading_body.is_some();
        div()
            .id(("working-git-diff", instance as usize))
            .flex_1().min_h_0().min_w_0().flex().flex_col()
            .bg(rgb(BG)).border_t_1().border_color(rgb(BORDER))
            .child(
                div().px_3().py_2().flex().items_center().gap_2().bg(rgb(TOOLBAR))
                    .child(div().min_w_0().text_sm().text_color(rgb(TEXT)).truncate().child(title))
                    .children(area.map(|area| div().flex_shrink_0().text_xs().text_color(rgb(MUTED)).child(tr(locale, area))))
                    .child(div().flex_1())
                    .when_some(open_path, |header, open_path| {
                        let beside_path = open_path.clone();
                        header
                            .child(native_components::compact_action("open-file", tr(locale, "Open File"), true)
                                .on_click(cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                                    let opened = if Self::is_open_beside_modifier(&event.modifiers()) {
                                        view.open_file_beside(&open_path, window, cx)
                                    } else {
                                        view.open_main_working_editor_path(&open_path, cx).is_ok()
                                    };
                                    if opened { view.persist_session(); }
                                    cx.notify();
                                })))
                            .child(native_components::compact_action("open-beside", tr(locale, "Open in Other Pane"), true)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    if view.open_file_beside(&beside_path, window, cx) { view.persist_session(); }
                                    cx.notify();
                                })))
                    }),
            )
            .when_some(reading_bar, |panel, bar| panel.child(bar))
            .when_some(reading_body, |panel, body| panel.child(body))
            .when(!reading_visible, |panel| panel
                .child(div().px_3().py_1().flex().flex_wrap().items_center().gap_2()
                    .when(paged && !all_changes, |bar| bar
                        .child(native_components::compact_action("previous-page", tr(locale, "Previous page"), can_previous_page)
                            .on_click(cx.listener(move |view, _, _, cx| view.change_working_diff_page(instance, false, cx))))
                        .child(div().text_xs().text_color(rgb(MUTED)).child(page.to_string()))
                        .child(native_components::compact_action("next-page", tr(locale, "Next page"), can_next_page)
                            .on_click(cx.listener(move |view, _, _, cx| view.change_working_diff_page(instance, true, cx)))))
                    .child(native_components::compact_action("previous-hunk", tr(locale, "Previous hunk"), can_previous_hunk)
                        .on_click(cx.listener(move |view, _, _, cx| view.go_to_working_diff_hunk(instance, false, cx))))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(format!("{selected_hunk}/{hunk_count}")))
                    .child(native_components::compact_action("next-hunk", tr(locale, "Next hunk"), can_next_hunk)
                        .on_click(cx.listener(move |view, _, _, cx| view.go_to_working_diff_hunk(instance, true, cx)))))
                .when_some(notice, |panel, notice| panel.child(
                    div().px_3().py_2().text_sm().text_color(rgb(MUTED)).child(tr_message(locale, &notice))))
                .child(gpui::uniform_list(
                    "working-git-diff-rows", count,
                    cx.processor(move |_, range: std::ops::Range<usize>, _, _| {
                        let number = |line: Option<usize>| div().w(px(55.0)).flex().justify_end().text_xs().text_color(rgb(MUTED))
                            .child(line.map_or_else(String::new, |line| line.to_string()));
                        range.filter_map(|index| rows.get(index)).map(|row| {
                            div().h(px(22.0)).flex().items_center().gap_2().whitespace_nowrap()
                                .font_family("JetBrains Mono").text_sm()
                                .when(row.hunk.is_some(), |line| line.bg(rgb(0x28364a)))
                                .child(number(row.old))
                                .child(number(row.new))
                                .child(div().min_w_0().whitespace_nowrap().text_color(rgb(git_patch_line_color(&row.text))).child(row.text.clone()))
                                .into_any_element()
                        }).collect::<Vec<_>>()
                    }),
                ).flex_1().min_h_0().w_full().px_3().py_2().track_scroll(&scroll)))
            .into_any_element()
    }
}

/// A document the native preview can show, such as a PDF.
#[cfg(windows)]
fn previewable_document(root: &Path, relative: &Path) -> Option<PathBuf> {
    let candidate = root.join(relative);
    alera_native_preview::probe(root, &candidate).ok().map(|()| candidate)
}

#[cfg(not(windows))]
fn previewable_document(_: &Path, _: &Path) -> Option<PathBuf> { None }

#[cfg(test)]
mod tests {
    use super::{
        adjacent_hunk_index, center_git_diff_rows, center_hunk_controls, center_hunk_target, hunk_positions,
        is_non_diffable_git_patch, MAX_CENTER_DIFF_SOURCE_BYTES,
    };

    #[test]
    fn center_diff_virtual_rows_include_hunks_beyond_modal_first_400_lines() {
        let mut patch = String::from("diff --git a/x b/x\n");
        patch.push_str("@@ -1,1 +1,1 @@\n");
        for _ in 0..510 {
            patch.push_str(" unchanged\n");
        }
        patch.push_str("@@ -512,1 +512,1 @@\n+new\n");
        let rows = center_git_diff_rows(&patch);
        assert!(rows.len() > 400);
        let targets = hunk_positions(&rows);
        assert_eq!(targets, vec![1, 512]);
        assert_eq!(rows[513].new, Some(512));
        assert_eq!(rows[513].old, None);
        assert!(rows.len() <= patch.len() + 1);
    }

    #[test]
    fn center_diff_limits_long_single_row_and_total_bytes() {
        let patch = format!("@@ -1 +1 @@\n+{}\n", "🙂".repeat(6000));
        let rows = center_git_diff_rows(&patch);
        assert_eq!(rows.len(), 2);
        assert!(rows[1].text.contains("row display clipped"));
        assert!(rows[1].text.chars().count() <= 4200);
        let oversized = "x".repeat(MAX_CENTER_DIFF_SOURCE_BYTES + 1);
        assert!(center_git_diff_rows(&oversized).is_empty());
    }
    #[test]
    fn center_diff_hunk_navigation_never_wraps_overflows_or_targets_stale_page() {
        assert_eq!(adjacent_hunk_index(None, 0, true), None);
        assert_eq!(adjacent_hunk_index(None, 3, true), Some(0));
        assert_eq!(adjacent_hunk_index(Some(0), 3, true), Some(1));
        assert_eq!(adjacent_hunk_index(Some(2), 3, true), None);
        assert_eq!(adjacent_hunk_index(Some(0), 3, false), None);
        assert_eq!(adjacent_hunk_index(Some(2), 3, false), Some(1));
        assert_eq!(adjacent_hunk_index(Some(9), 3, false), None);
        assert_eq!(adjacent_hunk_index(Some(usize::MAX), 3, true), None);
        assert_eq!(adjacent_hunk_index(Some(usize::MAX), 3, false), None);
    }
    #[test]
    fn center_diff_hunk_buttons_fail_closed_on_invalid_or_overflowed_selection() {
        assert_eq!(center_hunk_controls(None, 0), (0, false, false));
        assert_eq!(center_hunk_controls(None, 3), (0, false, true));
        assert_eq!(center_hunk_controls(Some(0), 3), (1, false, true));
        assert_eq!(center_hunk_controls(Some(1), 3), (2, true, true));
        assert_eq!(center_hunk_controls(Some(2), 3), (3, true, false));
        assert_eq!(center_hunk_controls(Some(3), 3), (0, false, false));
        assert_eq!(center_hunk_controls(Some(usize::MAX), 3), (0, false, false));
    }
    #[test]
    fn center_hunk_jump_targets_cached_virtual_rows_and_refuses_outdated_positions() {
        let mut patch = String::from("diff --git a/x b/x\n@@ -1 +1 @@\n");
        for _ in 0..530 {
            patch.push_str(" context\n");
        }
        patch.push_str("@@ -532 +532 @@\n+new\n");
        let rows = center_git_diff_rows(&patch);
        assert_eq!(center_hunk_target(&rows, None, true), Some((0, 1)));
        assert_eq!(center_hunk_target(&rows, Some(0), true), Some((1, 532)));
        assert_eq!(center_hunk_target(&rows, Some(1), true), None);
        assert_eq!(center_hunk_target(&rows, Some(1), false), Some((0, 1)));
        assert_eq!(center_hunk_target(&rows, Some(999), true), None);
        assert_eq!(center_hunk_target(&[], Some(0), false), None);
    }
    #[test]
    fn non_diffable_git_patch_detects_binary_and_document_fallbacks() {
        let page = |text: &str| {
            Ok(alera_gpui_desktop::git_inspect::GitPatchPage {
                text: text.to_owned(),
                start_line: 0,
                next_line: None,
                clipped_long_line: false,
            })
        };
        assert!(!is_non_diffable_git_patch(
            &page("Changes: notes.txt\n@@ -1 +1 @@\n-old\n+new\n"),
            std::path::Path::new("notes.txt"),
        ));
        assert!(is_non_diffable_git_patch(
            &page("Changes: report.pdf\nBinary files a/report.pdf and b/report.pdf differ\n"),
            std::path::Path::new("report.pdf"),
        ));
        assert!(is_non_diffable_git_patch(
            &page("Staged: spec.docx\nGIT binary patch\n"),
            std::path::Path::new("spec.docx"),
        ));
        assert!(is_non_diffable_git_patch(
            &Err("Untracked file is binary or not UTF-8".to_owned()),
            std::path::Path::new("deck.pptx"),
        ));
        assert!(is_non_diffable_git_patch(
            &page("Untracked file is too large for Native text preview"),
            std::path::Path::new("report.pdf"),
        ));
        assert!(is_non_diffable_git_patch(
            &page("Changes: sheet.xlsx\n"),
            std::path::Path::new("sheet.xlsx"),
        ));
        assert!(!is_non_diffable_git_patch(
            &Err("Git change area is stale; refresh Source Control".to_owned()),
            std::path::Path::new("report.pdf"),
        ));
    }
}
