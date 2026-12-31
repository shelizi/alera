//! Which Git repository Source Control, the Commits panel and the Git Graph
//! work on, and Classic's selector above the changed files.
use super::*;
use alera_gpui_desktop::git_repositories::{
    containing_repository_root, is_selectable_repository, repository_summary, scan_repositories, RepositorySummary,
    OVERVIEW_BATCH,
};
use alera_gpui_desktop::git_inspect::GitChangeRow;
use alera_gpui_desktop::git_submodules::load_submodule_changes;
use alera_gpui_desktop::native_i18n::UiLocale;
use alera_gpui_desktop::visual_tokens::FAINT;
use crate::native_ui_icons::menu_icon;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};

/// Workspace-relative with forward slashes, the form Git history scopes use.
pub(super) fn relative_root_name(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

pub(super) struct GitRepositorySelection {
    /// Checkout that contains the workspace. For a workspace in a subfolder
    /// this is a parent directory.
    workspace_checkout: PathBuf,
    workspace_has_repository: bool,
    /// Nested repository chosen instead of the workspace's own checkout.
    selected: Option<PathBuf>,
    selected_root: Option<PathBuf>,
    roots: Vec<String>,
    scanned: bool,
    scanning: bool,
    request: u64,
    /// A plain folder opens its first repository once, and never again after
    /// the user had one selected.
    had_repository: bool,
    overview_open: bool,
    overviews: HashMap<String, Option<RepositorySummary>>,
    /// Expanded submodule rows of the selected repository. None while a row
    /// is read for the first time.
    submodules: HashMap<SubmoduleKey, Option<Result<Vec<GitChangeRow>, String>>>,
    submodule_request: u64,
}

type SubmoduleKey = (GitChangeArea, PathBuf);

impl GitRepositorySelection {
    pub(super) fn new(workspace: &Path) -> Self {
        let has_repository = git2::Repository::discover(workspace).is_ok_and(|repo| !repo.is_bare());
        Self {
            workspace_checkout: containing_repository_root(workspace),
            workspace_has_repository: has_repository,
            selected: None,
            selected_root: None,
            roots: Vec::new(),
            scanned: false,
            scanning: false,
            request: 0,
            had_repository: has_repository,
            overview_open: false,
            overviews: HashMap::new(),
            submodules: HashMap::new(),
            submodule_request: 0,
        }
    }

    fn root(&self) -> &Path { self.selected_root.as_deref().unwrap_or(&self.workspace_checkout) }

    fn active(&self) -> bool { self.selected.is_some() || self.workspace_has_repository }

    fn active_name(&self) -> Option<String> {
        self.active().then(|| self.selected.as_deref().map(relative_root_name).unwrap_or_default())
    }

    /// The scan is bounded, so a deeper repository that is already selected
    /// stays in the list. The workspace's own checkout always comes first.
    fn choices(&self) -> Vec<String> {
        let mut choices: Vec<String> = self.roots.iter()
            .filter(|root| !root.is_empty() || self.workspace_has_repository).cloned().collect();
        if self.workspace_has_repository && !choices.iter().any(String::is_empty) {
            choices.insert(0, String::new());
        }
        if let Some(selected) = self.selected.as_deref().map(relative_root_name) {
            if !choices.contains(&selected) { choices.push(selected); }
        }
        choices
    }
}

fn summary_line(locale: UiLocale, summary: &RepositorySummary) -> String {
    let mut parts = vec![summary.branch.clone(), if summary.changed_files == 0 { tr(locale, "Clean") } else {
        tr(locale, "{count} changed files").replace("{count}", &summary.changed_files.to_string())
    }];
    if summary.ahead > 0 { parts.push(format!("↑{}", summary.ahead)); }
    if summary.behind > 0 { parts.push(format!("↓{}", summary.behind)); }
    if summary.conflicts { parts.push(tr(locale, "Conflicts")); }
    parts.join(" · ")
}

fn root_label(locale: UiLocale, root: &str) -> String {
    if root.is_empty() { tr(locale, "Workspace Root") } else { root.to_owned() }
}

impl Workbench {
    /// Checkout every Source Control row and action is relative to.
    pub(super) fn git_root(&self) -> &Path { self.git_repository.root() }

    pub(super) fn workspace_git_root(&self) -> &Path { &self.git_repository.workspace_checkout }

    pub(super) fn has_git_repository(&self) -> bool { self.git_repository.active() }

    /// The selected nested repository, as Git Graph scopes name it.
    pub(super) fn git_scope(&self) -> Option<String> {
        self.git_repository.selected.as_deref().map(relative_root_name)
    }

    /// Directory to resolve a reviewed Graph repository from. None means the
    /// workspace's own checkout, which may start above the workspace.
    pub(super) fn graph_repository_base(&self, repository: Option<&str>) -> &Path {
        if repository.is_some() { self.model.root() } else { &self.git_repository.workspace_checkout }
    }

    /// A changed file as the Explorer and the external editors name it.
    pub(super) fn git_workspace_path(&self, relative: &Path) -> PathBuf {
        let path = self.git_root().join(relative);
        path.strip_prefix(self.model.root()).map(Path::to_path_buf).unwrap_or(path)
    }

    /// Repository that owns a workspace file, and the file's path in it.
    pub(super) fn git_file_owner(&self, workspace_relative: &Path) -> (PathBuf, PathBuf) {
        let path = self.model.root().join(workspace_relative);
        let root = containing_repository_root(path.parent().unwrap_or(self.model.root()));
        match path.strip_prefix(&root) {
            Ok(relative) => (root.clone(), relative.to_path_buf()),
            Err(_) => (root, workspace_relative.to_path_buf()),
        }
    }

    pub(super) fn is_source_control_root(&self, folder: &Path) -> bool {
        self.git_repository.selected_root.as_deref() == Some(folder)
    }

    /// Explorer's "Use As Source Control Root".
    pub(super) fn choose_git_repository_folder(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let Ok(relative) = folder.strip_prefix(self.model.root()).map(Path::to_path_buf) else { return; };
        if !is_selectable_repository(self.model.root(), &relative) {
            self.model.set_error_status(tr(self.settings_menu_locale, "This folder is not a separate Git repository"));
            cx.notify();
            return;
        }
        self.right_sidebar_visible = true;
        self.right_sidebar_view = RightSidebarView::Git;
        self.save_sidebar_layout(cx);
        self.select_git_repository(Some(relative), true, cx);
    }

    /// Reselect what was chosen for this workspace last time. A repository
    /// that is gone stays selected and reports its error, so actions never
    /// fall back to the checkout around it.
    pub(super) fn restore_git_repository(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.session_store.as_ref() else { return; };
        match store.load_source_control_root(self.model.root()) {
            Ok(Some(relative)) => self.select_git_repository(Some(relative), false, cx),
            Ok(None) => {}
            Err(error) => {
                self.git_action_status = format!("Cannot restore Source Control root: {error}");
                cx.notify();
            }
        }
    }

    pub(super) fn select_git_repository(&mut self, relative: Option<PathBuf>, remember: bool, cx: &mut Context<Self>) {
        if self.git_repository.selected == relative { return; }
        if self.git_action_busy {
            self.git_action_status = "Finish the current Git operation first".into();
            cx.notify();
            return;
        }
        if remember {
            let saved = self.session_store.as_ref()
                .map(|store| store.save_source_control_root(self.model.root(), relative.as_deref()));
            if let Some(Err(error)) = saved {
                self.model.set_error_status(format!("Cannot save Source Control root: {error}"));
            }
        }
        self.git_repository.selected_root = relative.as_ref().map(|relative| self.model.root().join(relative));
        self.git_repository.selected = relative;
        self.git_repository.had_repository = true;
        self.git_repository.submodules.clear();
        // Everything below belongs to the previous repository.
        self.git_snapshot = None;
        self.git_error = None;
        self.git_line_stats.clear();
        self.git_line_stats_request = self.git_line_stats_request.wrapping_add(1);
        self.git_open_resolver_pending = false;
        self.git_force_delete_pending = None;
        self.git_local_branches.clear();
        self.git_selected_changes.clear();
        self.git_selected_folders.clear();
        self.git_selection_anchor = None;
        self.git_sidebar_options.collapsed_sections.clear();
        self.git_sidebar_options.collapsed_folders.clear();
        self.git_sidebar_scroll.scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        self.git_loading = false;
        self.git_refresh_gate.reset();
        self.git_metadata_queue.reset();
        self.git_metadata_error = None;
        self.git_merge_message_prefilled = false;
        self.git_action_request = self.git_action_request.wrapping_add(1);
        self.git_action_status.clear();
        self.git_commit_input.update(cx, |input, cx| input.clear(cx));
        self.git_commit_draft_request = self.git_commit_draft_request.wrapping_add(1);
        self.git_commit_draft_loading = false;
        self.git_ai_prompt_request = self.git_ai_prompt_request.wrapping_add(1);
        self.git_ai_prompt_preview = None;
        self.git_ai_prompt_loading = false;
        self.git_ai_auto_generate_after_preview = false;
        self.cancel_ai_commit_generation();
        self.close_center_git_conflict(cx);
        if self.git_branch_comparison.is_some() && !self.git_graph_compare_center { self.git_branch_comparison = None; }
        self.git_favorites_busy = false;
        self.git_favorites_scope = None;
        self.git_favorites_request = self.git_favorites_request.wrapping_add(1);
        self.git_history_options.favorites.clear();
        self.git_sidebar_commit_inspector.close();
        self.git_sidebar_history.clear();
        // An open graph follows the selection unless it shows one file.
        if self.git_history_options.file_path.is_none() {
            let options = &mut self.git_history_options;
            options.git_diff_root = self.git_repository.selected.as_deref().map(relative_root_name);
            options.selected_ref = None;
            options.merged_target_ref = None;
            options.favorites_only = false;
            self.git_graph_selected_commit = None;
            self.git_graph_range_anchor = None;
        }
        self.start_git_watch(cx);
        self.refresh_git(cx);
        self.refresh_git_histories(cx);
        self.refresh_shared_git_favorites(cx);
        cx.notify();
    }

    /// Called while the Git panel is visible; the scan runs once per workspace.
    pub(super) fn ensure_git_repositories(&mut self, cx: &mut Context<Self>) {
        if !self.git_repository.scanned && !self.git_repository.scanning { self.scan_git_repositories(cx); }
    }

    fn scan_git_repositories(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.git_repository;
        state.scanning = true;
        state.request = state.request.wrapping_add(1);
        state.overviews.clear();
        let request = state.request;
        let generation = self.workspace_generation;
        let root = self.model.root().to_path_buf();
        cx.spawn(async move |view, cx| {
            let worker = root.clone();
            let roots = cx.background_spawn(async move { scan_repositories(&worker) }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_repository.request != request { return; }
                let state = &mut view.git_repository;
                state.scanning = false;
                state.scanned = true;
                state.workspace_has_repository = roots.iter().any(String::is_empty)
                    || git2::Repository::discover(&root).is_ok_and(|repo| !repo.is_bare());
                let checkout = containing_repository_root(&root);
                let moved = std::mem::replace(&mut state.workspace_checkout, checkout.clone()) != checkout;
                state.roots = roots;
                let first = (!state.active() && !state.had_repository).then(|| state.roots.first().map(PathBuf::from)).flatten();
                let overview = state.overview_open;
                if let Some(first) = first {
                    view.select_git_repository(Some(first), true, cx);
                } else if moved && view.git_repository.selected.is_none() {
                    view.start_git_watch(cx);
                    view.refresh_git(cx);
                }
                if overview { view.load_git_repository_overview(cx); }
                cx.notify();
            }).ok();
        }).detach();
    }

    /// Reads a few repositories at a time and shows each batch at once.
    /// Closing the overview stops after the running batch.
    fn load_git_repository_overview(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.git_repository;
        state.request = state.request.wrapping_add(1);
        state.scanning = false;
        let request = state.request;
        let generation = self.workspace_generation;
        let workspace = self.model.root().to_path_buf();
        let checkout = self.git_repository.workspace_checkout.clone();
        let choices = self.git_repository.choices();
        cx.spawn(async move |view, cx| {
            for batch in choices.chunks(OVERVIEW_BATCH) {
                let mut reads = Vec::new();
                for name in batch {
                    let root = if name.is_empty() { checkout.clone() } else { workspace.join(name) };
                    reads.push((name.clone(), cx.background_spawn(async move { repository_summary(&root) })));
                }
                for (name, read) in reads {
                    let summary = read.await;
                    let current = view.update(cx, |view, cx| {
                        let state = &mut view.git_repository;
                        if view.workspace_generation != generation || state.request != request || !state.overview_open { return false; }
                        state.overviews.insert(name, summary);
                        cx.notify();
                        true
                    });
                    if !current.unwrap_or(false) { return; }
                }
            }
        }).detach();
    }

    fn toggle_git_repository_overview(&mut self, cx: &mut Context<Self>) {
        self.git_repository.overview_open = !self.git_repository.overview_open;
        if self.git_repository.overview_open { self.load_git_repository_overview(cx); }
        cx.notify();
    }

    fn pick_git_repository(&mut self, root: &str, cx: &mut Context<Self>) {
        self.select_git_repository((!root.is_empty()).then(|| PathBuf::from(root)), true, cx);
    }

    pub(super) fn render_git_repository_selector(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.git_repository;
        let generation = self.workspace_generation;
        let choices = state.choices();
        let active = state.active_name();
        let label = match &active {
            Some(root) => root_label(locale, root),
            None if state.scanning => tr(locale, "Finding Git Repositories..."),
            None => tr(locale, "Select Git Repository"),
        };
        let owner = cx.entity().downgrade();
        let (menu_choices, menu_active) = (choices.clone(), active.clone());
        let empty = choices.is_empty();
        let open = state.overview_open;
        let selector = Button::new("git-repository-selector").ghost().compact().flex_1().min_w_0().h(px(28.)).px_1()
            .tooltip(tr(locale, "Switch Git Repository")).accessibility_label(label.clone()).disabled(empty)
            .child(div().w_full().min_w_0().flex().items_center().gap_2()
                .child(icon(UiIcon::Branch, 16., MUTED))
                .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(rgb(TEXT)).child(label))
                .child(icon(UiIcon::ChevronDown, 14., MUTED)))
            .dropdown_menu(move |menu, _, _| menu_choices.iter().fold(menu.scrollable(true).max_h(px(320.)), |menu, root| {
                let (owner, root, chosen) = (owner.clone(), root.clone(), menu_active.as_ref() == Some(root));
                menu.item(PopupMenuItem::new(root_label(locale, &root)).icon(menu_icon(UiIcon::Branch)).checked(chosen)
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |view, cx| {
                            if view.workspace_generation == generation { view.pick_git_repository(&root, cx); }
                        });
                    }))
            }))
            .on_open_change(cx.listener(|view, open: &bool, _, cx| {
                view.native_popup_menu_open = *open;
                cx.notify();
            }));
        let row = div().px_2().py_1().flex().items_center().gap_1().border_b_1().border_color(rgb(BORDER)).flex_shrink_0()
            .child(selector)
            .child(div().text_size(px(11.)).text_color(rgb(FAINT)).child(choices.len().to_string()))
            .child(icon_button("git-repositories-overview", if open { UiIcon::ChevronUp } else { UiIcon::ChevronDown },
                tr(locale, if open { "Hide Git Repositories" } else { "Show Git Repositories" }), false).disabled(empty)
                .on_click(cx.listener(|view, _, _, cx| view.toggle_git_repository_overview(cx))))
            .child(icon_button("git-repositories-rescan", UiIcon::GitRefresh, tr(locale, "Rescan Git Repositories"), false)
                .disabled(state.scanning).on_click(cx.listener(|view, _, _, cx| { view.scan_git_repositories(cx); cx.notify(); })));
        let overview = open.then(|| div().id("git-repositories-list").max_h(px(210.)).overflow_y_scroll().flex_shrink_0()
            .border_b_1().border_color(rgb(BORDER))
            .children(choices.into_iter().enumerate().map(|(index, root)| {
                let chosen = active.as_ref() == Some(&root);
                let summary = state.overviews.get(&root);
                let changed = summary.and_then(Option::as_ref).map_or(0, |summary| summary.changed_files);
                let detail = match summary {
                    None => tr(locale, "Loading..."),
                    Some(None) => tr(locale, "Status Unavailable"),
                    Some(Some(summary)) => summary_line(locale, summary),
                };
                let marker = div().size(px(14.)).flex_shrink_0().rounded_full().border_1()
                    .border_color(rgb(if chosen { TEXT } else { MUTED })).flex().items_center().justify_center()
                    .when(chosen, |marker| marker.child(div().size(px(6.)).rounded_full().bg(rgb(TEXT))));
                div().id(("git-repository-overview", index)).px_2().py(px(6.)).flex().items_center().gap_2().cursor_pointer()
                    .hover(|style| style.bg(rgb(ELEVATED)))
                    .child(marker)
                    .child(div().flex_1().min_w_0().flex().flex_col()
                        .child(div().truncate().text_size(px(13.)).child(root_label(locale, &root)))
                        .child(div().truncate().text_size(px(11.)).text_color(rgb(FAINT)).child(tr_message(locale, &detail))))
                    .when(changed > 0, |row| row.child(div().text_size(px(12.)).child(changed.to_string())))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view.workspace_generation == generation { view.pick_git_repository(&root, cx); }
                    }))
            })));
        div().flex_shrink_0().flex().flex_col().child(row).children(overview).into_any_element()
    }

    pub(super) fn submodule_expanded(&self, row: &GitChangeRow) -> bool {
        self.git_repository.submodules.contains_key(&(row.area, row.relative.clone()))
    }

    pub(super) fn toggle_git_submodule(&mut self, row: &GitChangeRow, cx: &mut Context<Self>) {
        let key = (row.area, row.relative.clone());
        if self.git_repository.submodules.remove(&key).is_none() {
            self.git_repository.submodules.insert(key, None);
            self.load_submodule_rows(cx);
        }
        cx.notify();
    }

    /// Rows stay open across a refresh while the submodule still has changes.
    pub(super) fn refresh_submodule_rows(&mut self, cx: &mut Context<Self>) {
        if self.git_repository.submodules.is_empty() { return; }
        let open = self.git_snapshot.as_ref().map(|snapshot| snapshot.visible_rows("")).unwrap_or_default().into_iter()
            .filter(|row| row.submodule.is_some_and(|state| state.expandable()))
            .map(|row| (row.area, row.relative)).collect::<HashSet<_>>();
        self.git_repository.submodules.retain(|key, _| open.contains(key));
        self.load_submodule_rows(cx);
    }

    fn load_submodule_rows(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.git_repository;
        state.submodule_request = state.submodule_request.wrapping_add(1);
        let request = state.submodule_request;
        let keys = state.submodules.keys().cloned().collect::<Vec<_>>();
        let root = state.root().to_path_buf();
        let generation = self.workspace_generation;
        cx.spawn(async move |view, cx| {
            let loaded = cx.background_spawn(async move {
                keys.into_iter().map(|(area, path)| {
                    let rows = load_submodule_changes(&root, &path, area);
                    ((area, path), rows)
                }).collect::<Vec<_>>()
            }).await;
            view.update(cx, |view, cx| {
                if view.workspace_generation != generation || view.git_repository.submodule_request != request { return; }
                for (key, rows) in loaded {
                    if let Some(slot) = view.git_repository.submodules.get_mut(&key) { *slot = Some(rows); }
                }
                cx.notify();
            }).ok();
        }).detach();
    }

    /// Put the files of expanded submodules below their rows.
    pub(super) fn with_submodule_rows(&self, entries: Vec<GitSidebarEntry>) -> Vec<GitSidebarEntry> {
        if self.git_repository.submodules.is_empty() { return entries; }
        let mut shown = Vec::with_capacity(entries.len());
        for entry in entries {
            let open = match &entry {
                GitSidebarEntry::File { change, depth } => self.git_repository.submodules
                    .get(&(change.area, change.relative.clone())).map(|rows| (rows, depth + 1)),
                _ => None,
            };
            shown.push(entry);
            let Some((rows, depth)) = open else { continue };
            let note = |message, detail| GitSidebarEntry::SubmoduleNote { message, detail, depth };
            match rows {
                None => shown.push(note("Loading submodule changes…", None)),
                Some(Err(error)) => shown.push(note("Could not load submodule changes", Some(error.clone()))),
                Some(Ok(rows)) if rows.is_empty() => shown.push(note("No changes in submodule", None)),
                Some(Ok(rows)) => shown.extend(rows.iter().cloned().map(|change| GitSidebarEntry::SubmoduleFile { change, depth })),
            }
        }
        shown
    }

    /// Shown instead of the changed files while no repository is selected.
    pub(super) fn render_git_unavailable(&self) -> Option<gpui::AnyElement> {
        if self.git_repository.active() { return None; }
        let locale = self.settings_menu_locale;
        Some(div().id("git-unavailable").flex_1().min_h_0().p_4().flex().flex_col().items_center().justify_center().gap_2()
            .child(icon(UiIcon::Branch, 28., FAINT))
            .child(div().text_sm().child(tr(locale, "Source Control Unavailable")))
            .child(div().text_xs().text_center().text_color(rgb(MUTED)).child(tr(locale, if self.git_repository.choices().is_empty() {
                "No Git repository selected. Rescan or open a Git repository."
            } else {
                "Select a Git repository above to show its changes."
            })))
            .into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_names_the_checkout_and_keeps_a_deep_repository_listed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let mut plain = GitRepositorySelection::new(&root);
        assert!(!plain.active() && plain.choices().is_empty() && plain.active_name().is_none());
        plain.roots = vec!["app".into()];
        plain.selected = Some(PathBuf::from("very").join("deep"));
        plain.selected_root = Some(root.join("very/deep"));
        assert_eq!(plain.choices(), ["app", "very/deep"]);
        assert_eq!(plain.active_name().as_deref(), Some("very/deep"));
        git2::Repository::init(&root).unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        let sub = GitRepositorySelection::new(&root.join("sub"));
        assert_eq!((sub.root(), sub.choices()), (root.as_path(), vec![String::new()]));
        assert_eq!(sub.active_name().as_deref(), Some(""));
    }

    #[test]
    fn summary_reads_like_classic() {
        let summary = RepositorySummary { branch: "main".into(), changed_files: 2, ahead: 1, behind: 3, conflicts: true };
        assert_eq!(summary_line(UiLocale::English, &summary), "main · 2 changed files · ↑1 · ↓3 · Conflicts");
    }
}
