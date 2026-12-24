//! Tabs of one commit, or of one file of a commit. As in Classic each file has
//! its own tab, a click in the history shows it in the pane's preview tab, and
//! open tabs come back after a restart.
use super::*;
use alera_gpui_desktop::git_working_diff_tabs::is_plain_relative_path;
use alera_gpui_desktop::workbench_layout_store::{SavedGitCommitTab, MAX_COMMIT_TABS};

const MAX_SAVED_SUBJECT: usize = 200;

impl Workbench {
    fn commit_tab(&self, wanted: &str, path: Option<&Path>, scope: Option<&str>) -> Option<u64> {
        self.git_branch_range_tabs.iter().find(|tab| tab.scope.as_deref() == scope
            && matches!(&tab.source, ComparisonSource::Commit { oid, file, .. } if oid == wanted && file.as_deref() == path))
            .map(|tab| tab.instance)
    }

    /// Show a commit, or one file of it. A tab that is already open is focused
    /// instead of loaded again.
    pub(crate) fn open_commit_tab(
        &mut self, oid: String, subject: String, scope: Option<String>, file: Option<PathBuf>, preview: bool, beside: bool, cx: &mut Context<Self>,
    ) {
        let pane = match (self.mixed_panes.focused_pane(), beside) {
            (PaneSlot::Primary, true) | (PaneSlot::Secondary, false) => PaneSlot::Secondary,
            _ => PaneSlot::Primary,
        };
        let existing = self.commit_tab(&oid, file.as_deref(), scope.as_deref());
        let previous = (preview && existing.is_none()).then(|| self.preview_tab_in(pane)).flatten();
        let source = ComparisonSource::Commit { oid, subject, file };
        let (instance, added) = match (existing, &previous) {
            (Some(instance), _) => {
                if !preview { self.keep_preview_tab(&WorkbenchTabIdentity::GitBranchCompare(instance), cx); }
                (instance, false)
            }
            (None, Some(WorkbenchTabIdentity::GitBranchCompare(instance))) => {
                self.replace_commit_preview(*instance, source, scope);
                (*instance, false)
            }
            _ => {
                if !self.make_room_for_commit_tab(cx) { return; }
                let instance = self.add_comparison_tab(source, scope, cx);
                if let Some(tab) = self.git_branch_range_tabs.last_mut() { tab.preview = preview; }
                (instance, true)
            }
        };
        self.focus_comparison_tab(instance, cx);
        if existing.is_none() { self.load_comparison_tab(instance, None, cx); }
        let identity = WorkbenchTabIdentity::GitBranchCompare(instance);
        if added && pane == PaneSlot::Secondary && self.mixed_panes.has_secondary() {
            self.mixed_panes.move_to(&identity, pane);
            self.mixed_panes.activate(&identity);
        }
        if beside && !self.mixed_panes.tabs_in(pane).contains(&identity) { self.move_non_editor_tab_beside(&identity, cx); }
        if let Some(previous) = previous.filter(|previous| *previous != identity) { self.close_mixed_tab(&previous, cx); }
        self.save_mixed_pane_layout(cx);
        cx.notify();
    }

    /// The preview keeps its place in the strip. Its request numbers go on, so
    /// an answer for the file it showed before is dropped.
    fn replace_commit_preview(&mut self, instance: u64, source: ComparisonSource, scope: Option<String>) {
        self.retire_branch_range_viewports(instance);
        let Some(tab) = self.git_branch_range_tabs.iter_mut().find(|tab| tab.instance == instance) else { return; };
        tab.preview_queue.cancel();
        let mut next = NativeBranchRangeTab::new(instance, source, scope, tab.file_filter.clone());
        next.preview = true;
        next.load_request = tab.load_request;
        next.file_request = tab.file_request;
        *tab = next;
    }

    /// Browsing history opens many commits, so the oldest one in the
    /// background makes room instead of blocking the next.
    fn make_room_for_commit_tab(&mut self, cx: &mut Context<Self>) -> bool {
        if self.git_branch_range_tabs.iter().filter(|tab| tab.is_commit()).count() < MAX_COMMIT_TABS { return true; }
        let shown = [PaneSlot::Primary, PaneSlot::Secondary].map(|pane| self.mixed_panes.active_in(pane).cloned());
        let oldest = self.git_branch_range_tabs.iter().filter(|tab| tab.is_commit())
            .map(|tab| WorkbenchTabIdentity::GitBranchCompare(tab.instance))
            .find(|identity| !self.mixed_tabs.is_pinned(identity) && !shown.iter().flatten().any(|active| active == identity));
        if let Some(oldest) = oldest {
            self.close_mixed_tab(&oldest, cx);
            return true;
        }
        self.model.set_error_status(tr(self.settings_menu_locale, "Close a diff tab before opening another one"));
        cx.notify();
        false
    }

    pub(crate) fn saved_commit_tabs(&self) -> Vec<SavedGitCommitTab> {
        self.git_branch_range_tabs.iter().filter_map(|tab| {
            let ComparisonSource::Commit { oid, subject, file } = &tab.source else { return None; };
            let identity = WorkbenchTabIdentity::GitBranchCompare(tab.instance);
            let pane = if self.mixed_panes.tabs_in(PaneSlot::Secondary).contains(&identity) { PaneSlot::Secondary } else { PaneSlot::Primary };
            Some(SavedGitCommitTab {
                repository: tab.scope.clone(),
                commit: oid.clone(),
                subject: subject.chars().filter(|ch| !ch.is_control()).take(MAX_SAVED_SUBJECT).collect(),
                path: match file { Some(file) => Some(file.to_str()?.replace('\\', "/")), None => None },
                preview: tab.preview,
                secondary: pane == PaneSlot::Secondary,
                pinned: self.mixed_tabs.is_pinned(&identity),
                active: self.mixed_panes.active_in(pane) == Some(&identity),
            })
        }).collect()
    }

    /// Recreate the tabs only. Each commit is read from Git when it is shown.
    pub(crate) fn load_saved_commit_tabs(&mut self, saved: &[SavedGitCommitTab], cx: &mut Context<Self>) {
        self.git_branch_range_tabs.retain(|tab| !tab.is_commit());
        for item in saved {
            let Some(file) = saved_commit_file(item) else { continue; };
            if self.commit_tab(&item.commit, file.as_deref(), item.repository.as_deref()).is_some() { continue; }
            let source = ComparisonSource::Commit { oid: item.commit.clone(), subject: item.subject.clone(), file };
            self.add_comparison_tab(source, item.repository.clone(), cx);
            if let Some(tab) = self.git_branch_range_tabs.last_mut() { tab.preview = item.preview; }
        }
    }

    /// Put restored commit tabs back into their panes. `active` runs after the
    /// other tabs were activated, or they would take the saved selection.
    pub(crate) fn place_saved_commit_tabs(&mut self, saved: &SavedWorkbenchLayoutV1, active: bool, cx: &mut Context<Self>) {
        let focused = if saved.focused_pane == SavedWorkbenchPane::Secondary && self.mixed_panes.has_secondary() {
            PaneSlot::Secondary
        } else {
            PaneSlot::Primary
        };
        for item in &saved.git_commit_tabs {
            let Some(instance) = saved_commit_file(item)
                .and_then(|file| self.commit_tab(&item.commit, file.as_deref(), item.repository.as_deref())) else { continue; };
            let identity = WorkbenchTabIdentity::GitBranchCompare(instance);
            if !active {
                if item.secondary && saved.split_enabled { self.mixed_panes.move_to(&identity, PaneSlot::Secondary); }
                if item.pinned { self.mixed_tabs.set_pinned(&identity, true); }
            } else if item.active {
                self.mixed_panes.activate(&identity);
                if self.mixed_panes.tabs_in(focused).contains(&identity) {
                    self.mixed_tabs.select(&identity);
                    self.git_graph_center_open = false;
                    self.active_branch_range_tab = Some(instance);
                }
            }
        }
        if active { self.mixed_panes.focus_pane(focused); }
        cx.notify();
    }
}

/// None when the saved names are not usable; Some(None) is a whole commit.
fn saved_commit_file(saved: &SavedGitCommitTab) -> Option<Option<PathBuf>> {
    if saved.repository.as_deref().is_some_and(|repository| !is_plain_relative_path(Path::new(repository))) { return None; }
    match &saved.path {
        None => Some(None),
        Some(path) => is_plain_relative_path(Path::new(path)).then(|| Some(Path::new(path).components().collect())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_gpui_desktop::native_i18n::UiLocale;

    #[test]
    fn commit_tabs_are_named_after_their_file_or_their_hash() {
        let commit = |file: Option<&str>| ComparisonSource::Commit {
            oid: "0123456789".repeat(4), subject: "subject".into(), file: file.map(PathBuf::from),
        };
        assert_eq!(commit(None).title(UiLocale::English), "Commit 0123456");
        assert_eq!(commit(Some("src/main.rs")).title(UiLocale::English), "main.rs 0123456");
        assert!(!commit(None).is_file() && commit(Some("a")).is_file());
    }

    #[test]
    fn saved_commit_paths_cannot_leave_the_repository() {
        let saved = |path: Option<&str>, repository: Option<&str>| SavedGitCommitTab {
            path: path.map(Into::into), repository: repository.map(Into::into), ..Default::default()
        };
        assert_eq!(saved_commit_file(&saved(None, None)), Some(None));
        assert_eq!(saved_commit_file(&saved(Some("a/b.rs"), Some("libs/dep"))), Some(Some(["a", "b.rs"].iter().collect())));
        assert_eq!(saved_commit_file(&saved(Some("../b"), None)), None);
        assert_eq!(saved_commit_file(&saved(None, Some("../other"))), None);
    }
}
