//! Open diffs of the current worktree and index.
//!
//! Like Classic, a click shows a file in one replaceable preview tab and a
//! second click keeps it. The store owns identity and replacement only; the
//! view state `V` belongs to the native renderer and starts empty again when
//! a preview is replaced.
use crate::git_inspect::GitChangeArea;
use crate::native_i18n::{tr, UiLocale};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

pub const MAX_WORKING_DIFF_TABS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkingDiffTarget {
    AllChanges,
    /// `area: None` shows the file's staged and unstaged changes together.
    File { relative: PathBuf, area: Option<GitChangeArea> },
    /// A difference that somebody else recorded. Git is not asked.
    Recorded { name: String, patch: Arc<str> },
}

impl WorkingDiffTarget {
    pub fn relative(&self) -> Option<&Path> {
        match self {
            Self::AllChanges | Self::Recorded { .. } => None,
            Self::File { relative, .. } => Some(relative),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkingDiffKey {
    /// Checkout the paths belong to.
    pub root: PathBuf,
    /// Nested repository below the workspace; None for the workspace's own.
    pub repository: Option<String>,
    pub target: WorkingDiffTarget,
}

impl WorkingDiffKey {
    pub fn title(&self, locale: UiLocale) -> String {
        let name = |path: &Path| path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        let changes = |name: String| tr(locale, "{name} changes").replace("{name}", &name);
        match &self.target {
            WorkingDiffTarget::AllChanges => match &self.repository {
                None => tr(locale, "All changes"),
                Some(repository) => changes(name(Path::new(repository))),
            },
            WorkingDiffTarget::Recorded { name, .. } => name.clone(),
            WorkingDiffTarget::File { relative, area: None } => changes(name(relative)),
            WorkingDiffTarget::File { relative, area: Some(area) } => {
                tr(locale, match area {
                    GitChangeArea::Staged => "{name} staged",
                    GitChangeArea::Untracked => "{name} untracked",
                    GitChangeArea::Changes | GitChangeArea::Conflicts => "{name} unstaged",
                }).replace("{name}", &name(relative))
            }
        }
    }
}

#[derive(Debug)]
pub struct WorkingDiffTab<V> {
    pub instance: u64,
    pub key: WorkingDiffKey,
    pub preview: bool,
    pub view: V,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkingDiffOpen {
    Existing(u64),
    /// The preview tab keeps its place and identity but shows a new diff.
    Replaced(u64),
    Added(u64),
}

impl WorkingDiffOpen {
    pub fn instance(self) -> u64 {
        match self { Self::Existing(id) | Self::Replaced(id) | Self::Added(id) => id }
    }
}

#[derive(Debug)]
pub struct WorkingDiffTabs<V> {
    tabs: Vec<WorkingDiffTab<V>>,
    next_instance: u64,
}

impl<V> Default for WorkingDiffTabs<V> {
    fn default() -> Self { Self { tabs: Vec::new(), next_instance: 0 } }
}

impl<V: Default> WorkingDiffTabs<V> {
    pub fn entries(&self) -> &[WorkingDiffTab<V>] { &self.tabs }

    pub fn get(&self, instance: u64) -> Option<&WorkingDiffTab<V>> {
        self.tabs.iter().find(|tab| tab.instance == instance)
    }

    pub fn get_mut(&mut self, instance: u64) -> Option<&mut WorkingDiffTab<V>> {
        self.tabs.iter_mut().find(|tab| tab.instance == instance)
    }

    pub fn find(&self, key: &WorkingDiffKey) -> Option<u64> {
        self.tabs.iter().find(|tab| tab.key == *key).map(|tab| tab.instance)
    }

    /// A diff that is already open is reused, and opening it to stay keeps its
    /// preview. `replace` is only honored while it still is a preview. None
    /// means the tab limit is reached.
    pub fn open(&mut self, key: WorkingDiffKey, preview: bool, replace: Option<u64>) -> Option<WorkingDiffOpen> {
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.key == key) {
            tab.preview &= preview;
            return Some(WorkingDiffOpen::Existing(tab.instance));
        }
        if let Some(tab) = replace.filter(|_| preview)
            .and_then(|id| self.tabs.iter_mut().find(|tab| tab.instance == id && tab.preview))
        {
            tab.key = key;
            tab.view = V::default();
            return Some(WorkingDiffOpen::Replaced(tab.instance));
        }
        if self.tabs.len() >= MAX_WORKING_DIFF_TABS { return None; }
        self.next_instance += 1;
        self.tabs.push(WorkingDiffTab { instance: self.next_instance, key, preview, view: V::default() });
        Some(WorkingDiffOpen::Added(self.next_instance))
    }

    pub fn is_preview(&self, instance: u64) -> bool { self.get(instance).is_some_and(|tab| tab.preview) }

    pub fn keep(&mut self, instance: u64) -> bool {
        self.get_mut(instance).is_some_and(|tab| std::mem::take(&mut tab.preview))
    }

    pub fn close(&mut self, instance: u64) -> bool {
        let before = self.tabs.len();
        self.tabs.retain(|tab| tab.instance != instance);
        self.tabs.len() != before
    }

    /// Instances are never reused, so an old tab identity cannot name a diff
    /// of the next workspace.
    pub fn reset(&mut self) { self.tabs.clear(); }
}

/// Saved area name. Conflicts open their own view and are never saved here.
pub fn working_diff_area_key(area: GitChangeArea) -> Option<&'static str> {
    match area {
        GitChangeArea::Staged => Some("staged"),
        GitChangeArea::Changes => Some("unstaged"),
        GitChangeArea::Untracked => Some("untracked"),
        GitChangeArea::Conflicts => None,
    }
}

pub fn working_diff_area_from_key(key: &str) -> Option<GitChangeArea> {
    [GitChangeArea::Staged, GitChangeArea::Changes, GitChangeArea::Untracked]
        .into_iter().find(|area| working_diff_area_key(*area) == Some(key))
}

/// Saved paths come from a file on disk: only plain relative names are used.
pub fn is_plain_relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty() && path.components().all(|part| matches!(part, Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(path: &str, area: GitChangeArea) -> WorkingDiffKey {
        WorkingDiffKey {
            root: "repo".into(), repository: None,
            target: WorkingDiffTarget::File { relative: path.into(), area: Some(area) },
        }
    }

    #[test]
    fn a_preview_is_replaced_in_place_and_a_kept_tab_is_not() {
        let mut tabs = WorkingDiffTabs::<u32>::default();
        let first = tabs.open(key("a", GitChangeArea::Changes), true, None).unwrap();
        assert_eq!(first, WorkingDiffOpen::Added(1));
        tabs.get_mut(1).unwrap().view = 7;
        assert_eq!(tabs.open(key("b", GitChangeArea::Changes), true, Some(1)), Some(WorkingDiffOpen::Replaced(1)));
        assert_eq!(tabs.get(1).unwrap().view, 0);
        // The second click of a double click keeps the same tab.
        assert_eq!(tabs.open(key("b", GitChangeArea::Changes), false, None), Some(WorkingDiffOpen::Existing(1)));
        assert!(!tabs.is_preview(1));
        assert_eq!(tabs.open(key("c", GitChangeArea::Changes), true, Some(1)), Some(WorkingDiffOpen::Added(2)));
        assert_eq!(tabs.entries().len(), 2);
    }

    #[test]
    fn a_kept_diff_stays_kept_and_each_area_has_its_own_tab() {
        let mut tabs = WorkingDiffTabs::<()>::default();
        tabs.open(key("a", GitChangeArea::Changes), false, None);
        tabs.open(key("a", GitChangeArea::Changes), true, None);
        assert!(!tabs.is_preview(1));
        assert_eq!(tabs.open(key("a", GitChangeArea::Staged), true, None), Some(WorkingDiffOpen::Added(2)));
        assert!(tabs.keep(2));
        assert!(!tabs.keep(2));
        assert!(tabs.close(2));
        assert!(!tabs.close(2));
        tabs.reset();
        assert_eq!(tabs.open(key("a", GitChangeArea::Staged), true, None), Some(WorkingDiffOpen::Added(3)));
    }

    #[test]
    fn the_tab_limit_still_lets_a_preview_be_replaced() {
        let mut tabs = WorkingDiffTabs::<()>::default();
        for index in 0..MAX_WORKING_DIFF_TABS {
            assert!(tabs.open(key(&index.to_string(), GitChangeArea::Changes), index == 0, None).is_some());
        }
        assert_eq!(tabs.open(key("more", GitChangeArea::Changes), true, None), None);
        assert_eq!(tabs.open(key("more", GitChangeArea::Changes), true, Some(1)), Some(WorkingDiffOpen::Replaced(1)));
    }

    #[test]
    fn titles_match_classic() {
        let title = |key: WorkingDiffKey| key.title(UiLocale::English);
        assert_eq!(title(key("src/a.rs", GitChangeArea::Changes)), "a.rs unstaged");
        assert_eq!(title(key("src/a.rs", GitChangeArea::Staged)), "a.rs staged");
        let all = |repository: Option<&str>| WorkingDiffKey {
            root: "repo".into(), repository: repository.map(str::to_owned), target: WorkingDiffTarget::AllChanges,
        };
        assert_eq!(title(all(None)), "All changes");
        assert_eq!(title(all(Some("tools/nested"))), "nested changes");
    }

    #[test]
    fn saved_areas_round_trip_and_unsafe_paths_are_refused() {
        for area in [GitChangeArea::Staged, GitChangeArea::Changes, GitChangeArea::Untracked] {
            assert_eq!(working_diff_area_from_key(working_diff_area_key(area).unwrap()), Some(area));
        }
        assert_eq!(working_diff_area_from_key("conflicts"), None);
        assert!(is_plain_relative_path(Path::new("src/a.rs")));
        assert!(!is_plain_relative_path(Path::new("../a.rs")));
        assert!(!is_plain_relative_path(Path::new("")));
    }
}
