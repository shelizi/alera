//! Pure, bounded projection of Git changes into Classic-like sidebar sections,
//! folders and files. No repository I/O or GPUI in this module.
//! Filtering, collapse state and layout mode must not change Git index state.

use crate::git_inspect::{GitChangeArea, GitChangeRow};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub type SectionKey = Option<GitChangeArea>;
pub type FolderKey = (SectionKey, PathBuf);

/// A selectable filesystem row in the Git tree. Sections are not selectable;
/// folder keys retain their Git section so identical paths in staged and
/// unstaged groups can be highlighted independently.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum GitSidebarSelectionItem {
    Folder(FolderKey),
    File(GitChangeRow),
}

impl GitSidebarSelectionItem {
    pub fn relative_path(&self) -> &Path {
        match self {
            Self::Folder((_, path)) => path,
            Self::File(row) => &row.relative,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitSidebarGroupMode {
    ByArea,
    Unified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitSidebarViewMode {
    Flat,
    Tree,
}

#[derive(Clone, Debug)]
pub struct GitSidebarOptions {
    pub filter: String,
    pub grouping: GitSidebarGroupMode,
    pub view: GitSidebarViewMode,
    pub collapsed_sections: BTreeSet<SectionKey>,
    pub collapsed_folders: BTreeSet<FolderKey>,
}

impl Default for GitSidebarOptions {
    fn default() -> Self {
        Self {
            filter: String::new(),
            grouping: GitSidebarGroupMode::ByArea,
            view: GitSidebarViewMode::Tree,
            collapsed_sections: BTreeSet::new(),
            collapsed_folders: BTreeSet::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitSidebarEntry {
    Section {
        key: SectionKey,
        total: usize,
        matching: usize,
        expanded: bool,
    },
    Folder {
        key: FolderKey,
        depth: usize,
        total: usize,
        matching: usize,
        expanded: bool,
    },
    File {
        change: GitChangeRow,
        depth: usize,
    },
    /// A read-only file of an expanded submodule, named from the parent.
    SubmoduleFile {
        change: GitChangeRow,
        depth: usize,
    },
    SubmoduleNote {
        message: &'static str,
        detail: Option<String>,
        depth: usize,
    },
}

impl GitSidebarEntry {
    pub fn file(&self) -> Option<&GitChangeRow> {
        match self {
            Self::File { change, .. } => Some(change),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct GitSidebarLayout {
    pub entries: Vec<GitSidebarEntry>,
    /// Total matching files irrespective of collapse state.
    pub matches: usize,
    /// Total GitChangeRow entries, including staged + unstaged copies.
    pub total: usize,
}

/// What Stage, Unstage and Discard cover for one row, folder or section.
/// Folders and sections use the unfiltered Git snapshot, matching Classic's
/// counts even when a search hides some file rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitChangeActions {
    pub stage: Vec<PathBuf>,
    pub unstage: Vec<PathBuf>,
    pub discard: GitDiscardSelection,
}

/// Tracked files return to the index; untracked files leave the working tree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitDiscardSelection {
    pub tracked: Vec<PathBuf>,
    pub untracked: Vec<PathBuf>,
    /// Renamed files, which appear in both lists.
    pub renamed: usize,
}

impl GitDiscardSelection {
    pub fn len(&self) -> usize {
        self.tracked.len() + self.untracked.len() - self.renamed
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Renamed files covered by `paths`. Such a file is two paths to Git but one
/// file to the user, so messages count it once.
pub fn renamed_files_in<'a>(rows: impl IntoIterator<Item = &'a GitChangeRow>, paths: &[PathBuf]) -> usize {
    let paths = paths.iter().collect::<std::collections::HashSet<_>>();
    rows.into_iter().filter(|row| {
        row.previous.as_ref().is_some_and(|previous| paths.contains(previous)) && paths.contains(&row.relative)
    }).count()
}

pub fn change_actions<'a>(rows: impl IntoIterator<Item = &'a GitChangeRow>) -> GitChangeActions {
    let mut actions = GitChangeActions::default();
    for row in rows {
        if row.can_stage() {
            actions.stage.extend(row.previous.iter().chain([&row.relative]).cloned());
        }
        if row.area.can_unstage() {
            actions.unstage.extend(row.previous.iter().chain([&row.relative]).cloned());
        }
        if !row.can_discard() {
            continue;
        }
        if let (GitChangeArea::Changes, Some(previous)) = (row.area, &row.previous) {
            // The old file comes back and the new name goes away.
            actions.discard.tracked.push(previous.clone());
            actions.discard.untracked.push(row.relative.clone());
            actions.discard.renamed += 1;
            continue;
        }
        match row.area {
            GitChangeArea::Changes => actions.discard.tracked.push(row.relative.clone()),
            GitChangeArea::Untracked => actions.discard.untracked.push(row.relative.clone()),
            GitChangeArea::Conflicts | GitChangeArea::Staged => {}
        }
    }
    for paths in [&mut actions.stage, &mut actions.unstage, &mut actions.discard.tracked, &mut actions.discard.untracked] {
        paths.sort();
        paths.dedup();
    }
    actions
}

pub fn section_actions(all: &[GitChangeRow], section: SectionKey) -> GitChangeActions {
    change_actions(all.iter().filter(|row| belongs(row, section)))
}

pub fn folder_actions(all: &[GitChangeRow], (section, folder): &FolderKey) -> GitChangeActions {
    change_actions(all.iter().filter(|row| belongs(row, *section) && row.relative.starts_with(folder)))
}

/// Every folder that Collapse All closes, in every section.
pub fn folder_keys(mode: GitSidebarGroupMode, all: &[GitChangeRow]) -> BTreeSet<FolderKey> {
    all.iter()
        .flat_map(|row| {
            let section = (mode == GitSidebarGroupMode::ByArea).then_some(row.area);
            ancestor_folders(&row.relative).into_iter().map(move |folder| (section, folder))
        })
        .collect()
}

/// Byte ranges of `text` that a filter matched: the whole text where it occurs,
/// otherwise its characters in order. `None` means the filter does not match.
pub fn filter_match_ranges(text: &str, query: &str) -> Option<Vec<std::ops::Range<usize>>> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Some(Vec::new());
    }
    let same = |left: char, right: char| left == right || left.to_lowercase().eq(std::iter::once(right));
    let chars = text.char_indices().collect::<Vec<_>>();
    let wanted = needle.chars().collect::<Vec<_>>();
    let end = |index: usize| chars.get(index).map_or(text.len(), |(offset, _)| *offset);
    let direct = (0..chars.len())
        .filter(|&start| start + wanted.len() <= chars.len())
        .find(|&start| wanted.iter().zip(&chars[start..]).all(|(want, (_, ch))| same(*ch, *want)));
    if let Some(start) = direct {
        return Some(vec![chars[start].0..end(start + wanted.len())]);
    }
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let mut next = wanted.iter().peekable();
    for (index, (offset, ch)) in chars.iter().enumerate() {
        let Some(want) = next.peek() else { break };
        if !same(*ch, **want) {
            continue;
        }
        next.next();
        match ranges.last_mut() {
            Some(last) if last.end == *offset => last.end = end(index + 1),
            _ => ranges.push(*offset..end(index + 1)),
        }
    }
    next.peek().is_none().then_some(ranges)
}

impl GitSidebarLayout {
    /// Only rendered folder/file rows are selectable. Collapsed children are
    /// deliberately omitted so Shift selection cannot act on hidden rows.
    pub fn visible_items(&self) -> Vec<GitSidebarSelectionItem> {
        self.entries
            .iter()
            .filter_map(|entry| match entry {
                GitSidebarEntry::Folder { key, .. } => {
                    Some(GitSidebarSelectionItem::Folder(key.clone()))
                }
                GitSidebarEntry::File { change, .. } => {
                    Some(GitSidebarSelectionItem::File(change.clone()))
                }
                _ => None,
            })
            .collect()
    }

    /// Rows in actual rendered order only. Shift selection must not traverse
    /// invisible rows in collapsed sections/folders.
    pub fn visible_files(&self) -> Vec<GitChangeRow> {
        self.entries
            .iter()
            .filter_map(|entry| entry.file().cloned())
            .collect()
    }
}

const AREA_ORDER: [GitChangeArea; 4] = [
    GitChangeArea::Conflicts,
    GitChangeArea::Staged,
    GitChangeArea::Changes,
    GitChangeArea::Untracked,
];

pub fn section_keys(mode: GitSidebarGroupMode, all: &[GitChangeRow]) -> Vec<SectionKey> {
    match mode {
        GitSidebarGroupMode::Unified => {
            if all.is_empty() {
                Vec::new()
            } else {
                vec![None]
            }
        }
        GitSidebarGroupMode::ByArea => AREA_ORDER
            .into_iter()
            .filter(|area| all.iter().any(|row| row.area == *area))
            .map(Some)
            .collect(),
    }
}

fn belongs(change: &GitChangeRow, section: SectionKey) -> bool {
    section.is_none_or(|area| change.area == area)
}

fn matches_filter(change: &GitChangeRow, filter: &str) -> bool {
    filter.is_empty() || [Some(&change.relative), change.previous.as_ref()].into_iter().flatten()
        .any(|path| filter_match_ranges(&path.to_string_lossy().replace('\\', "/"), filter).is_some())
}

fn ancestor_folders(path: &Path) -> Vec<PathBuf> {
    let mut ancestors = Vec::new();
    let mut current = PathBuf::new();
    if let Some(parent) = path.parent() {
        for component in parent.components() {
            current.push(component.as_os_str());
            ancestors.push(current.clone());
        }
    }
    ancestors
}

fn folder_counts(rows: &[&GitChangeRow]) -> BTreeMap<PathBuf, usize> {
    let mut counts = BTreeMap::new();
    for change in rows {
        for ancestor in ancestor_folders(&change.relative) {
            *counts.entry(ancestor).or_insert(0) += 1;
        }
    }
    counts
}

/// All inputs are UI snapshots, not operations. Group membership and totals
/// are calculated before filtering, so "3 / 9" remains accurate while typing.
pub fn layout_git_sidebar(all: &[GitChangeRow], options: &GitSidebarOptions) -> GitSidebarLayout {
    let filter = options.filter.trim().to_lowercase();
    let mut layout = GitSidebarLayout {
        entries: Vec::new(),
        matches: 0,
        total: all.len(),
    };

    for section in section_keys(options.grouping, all) {
        let section_all = all
            .iter()
            .filter(|row| belongs(row, section))
            .collect::<Vec<_>>();
        let mut matching = section_all
            .iter()
            .filter(|row| matches_filter(row, &filter))
            .copied()
            .collect::<Vec<_>>();
        layout.matches += matching.len();
        if matching.is_empty() {
            continue;
        }
        matching.sort_by(|a, b| {
            a.relative
                .cmp(&b.relative)
                .then_with(|| a.area.cmp(&b.area))
        });
        let expanded = !options.collapsed_sections.contains(&section);
        layout.entries.push(GitSidebarEntry::Section {
            key: section,
            total: section_all.len(),
            matching: matching.len(),
            expanded,
        });
        if !expanded {
            continue;
        }

        if options.view == GitSidebarViewMode::Flat {
            for change in matching {
                layout.entries.push(GitSidebarEntry::File {
                    change: change.clone(),
                    depth: 0,
                });
            }
            continue;
        }

        let all_folders = folder_counts(&section_all);
        let matching_folders = folder_counts(&matching);
        let mut seen_folders = BTreeSet::new();
        for change in matching {
            let mut hidden = false;
            let ancestors = ancestor_folders(&change.relative);
            for (depth, folder) in ancestors.iter().enumerate() {
                let key = (section, folder.clone());
                if seen_folders.insert(folder.clone()) && !hidden {
                    layout.entries.push(GitSidebarEntry::Folder {
                        key: key.clone(),
                        depth,
                        total: *all_folders.get(folder).unwrap_or(&0),
                        matching: *matching_folders.get(folder).unwrap_or(&0),
                        expanded: !options.collapsed_folders.contains(&key),
                    });
                }
                if options.collapsed_folders.contains(&key) {
                    hidden = true;
                    break;
                }
            }
            if !hidden {
                layout.entries.push(GitSidebarEntry::File {
                    change: change.clone(),
                    depth: ancestors.len(),
                });
            }
        }
    }

    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(area: GitChangeArea, path: &str) -> GitChangeRow {
        GitChangeRow {
            area,
            relative: PathBuf::from(path),
            label: "M",
            previous: None,
            submodule: None,
        }
    }

    fn sample() -> Vec<GitChangeRow> {
        vec![
            file(GitChangeArea::Changes, "src/ui/main.rs"),
            file(GitChangeArea::Staged, "src/ui/main.rs"),
            file(GitChangeArea::Changes, "src/utils/mod.rs"),
            file(GitChangeArea::Untracked, "notes.txt"),
            file(GitChangeArea::Conflicts, "src/conflict.rs"),
        ]
    }

    #[test]
    fn sections_have_real_counts_and_staged_worktree_copies_are_distinct() {
        let snapshot = sample();
        let layout = layout_git_sidebar(&snapshot, &GitSidebarOptions::default());
        assert_eq!(layout.total, 5);
        assert_eq!(layout.matches, 5);
        let titles = layout
            .entries
            .iter()
            .filter_map(|row| match row {
                GitSidebarEntry::Section {
                    key,
                    total,
                    matching,
                    ..
                } => Some((*key, *total, *matching)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            titles,
            vec![
                (Some(GitChangeArea::Conflicts), 1, 1),
                (Some(GitChangeArea::Staged), 1, 1),
                (Some(GitChangeArea::Changes), 2, 2),
                (Some(GitChangeArea::Untracked), 1, 1),
            ]
        );
        assert_eq!(layout.visible_files().len(), 5);
        assert_eq!(
            layout
                .visible_files()
                .iter()
                .filter(|r| r.relative == Path::new("src/ui/main.rs"))
                .count(),
            2
        );
    }

    #[test]
    fn filter_counts_remain_grounded_in_unfiltered_state() {
        let mut opts = GitSidebarOptions::default();
        opts.filter = "MAIN.RS".into();
        let layout = layout_git_sidebar(&sample(), &opts);
        assert_eq!(layout.total, 5);
        assert_eq!(layout.matches, 2);
        assert_eq!(layout.visible_files().len(), 2);
        let groups = layout
            .entries
            .iter()
            .filter_map(|e| match e {
                GitSidebarEntry::Section {
                    total, matching, ..
                } => Some((*total, *matching)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(groups, vec![(1, 1), (2, 1)]);
    }

    #[test]
    fn tree_groups_nested_folders_and_collapsing_hides_descendants_only() {
        let mut opts = GitSidebarOptions {
            view: GitSidebarViewMode::Tree,
            ..GitSidebarOptions::default()
        };
        let all = sample();
        let expanded = layout_git_sidebar(&all, &opts);
        let changes_folders = expanded
            .entries
            .iter()
            .filter_map(|e| match e {
                GitSidebarEntry::Folder {
                    key: (Some(GitChangeArea::Changes), path),
                    depth,
                    ..
                } => Some((path.to_string_lossy().replace('\\', "/"), *depth)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            changes_folders,
            vec![
                ("src".into(), 0),
                ("src/ui".into(), 1),
                ("src/utils".into(), 1)
            ]
        );
        opts.collapsed_folders
            .insert((Some(GitChangeArea::Changes), PathBuf::from("src/ui")));
        let collapsed = layout_git_sidebar(&all, &opts);
        let selected = collapsed.visible_items();
        assert!(selected.contains(&GitSidebarSelectionItem::Folder((
            Some(GitChangeArea::Changes),
            PathBuf::from("src/ui")
        ))));
        assert!(!selected.contains(&GitSidebarSelectionItem::File(file(
            GitChangeArea::Changes,
            "src/ui/main.rs"
        ))));
        assert!(collapsed
            .visible_files()
            .iter()
            .any(|r| r.area == GitChangeArea::Staged && r.relative == Path::new("src/ui/main.rs")));
        assert!(
            !collapsed
                .visible_files()
                .iter()
                .any(|r| r.area == GitChangeArea::Changes
                    && r.relative == Path::new("src/ui/main.rs"))
        );
        assert!(collapsed.visible_files().iter().any(
            |r| r.area == GitChangeArea::Changes && r.relative == Path::new("src/utils/mod.rs")
        ));
    }

    #[test]
    fn section_collapse_preserves_correct_counts_and_hides_shift_targets() {
        let mut opts = GitSidebarOptions::default();
        opts.collapsed_sections.insert(Some(GitChangeArea::Changes));
        let layout = layout_git_sidebar(&sample(), &opts);
        assert_eq!(layout.matches, 5);
        assert_eq!(layout.visible_files().len(), 3);
        assert!(layout.entries.iter().any(|e| matches!(
            e,
            GitSidebarEntry::Section {
                key: Some(GitChangeArea::Changes),
                total: 2,
                expanded: false,
                ..
            }
        )));
    }

    #[test]
    fn unified_group_keeps_staged_and_worktree_as_separate_file_rows() {
        let mut opts = GitSidebarOptions {
            grouping: GitSidebarGroupMode::Unified,
            view: GitSidebarViewMode::Tree,
            ..GitSidebarOptions::default()
        };
        let all = sample();
        let grouped = layout_git_sidebar(&all, &opts);
        assert_eq!(
            grouped
                .entries
                .iter()
                .filter(|e| matches!(e, GitSidebarEntry::Section { .. }))
                .count(),
            1
        );
        assert_eq!(grouped.visible_files().len(), 5);
        assert_eq!(
            grouped
                .entries
                .iter()
                .filter(|e| matches!(e, GitSidebarEntry::Folder { key: (None, _), .. }))
                .count(),
            3
        );
        opts.collapsed_folders
            .insert((None, PathBuf::from("src/ui")));
        let collapsed = layout_git_sidebar(&all, &opts);
        assert_eq!(collapsed.visible_files().len(), 3);
    }

    #[test]
    fn section_actions_use_all_rows_and_keep_index_areas_separate() {
        let all = sample();
        assert_eq!(
            section_actions(&all, Some(GitChangeArea::Changes)).stage,
            vec![
                PathBuf::from("src/ui/main.rs"),
                PathBuf::from("src/utils/mod.rs")
            ]
        );
        assert_eq!(
            section_actions(&all, Some(GitChangeArea::Staged)).unstage,
            vec![PathBuf::from("src/ui/main.rs")]
        );
        let unified = section_actions(&all, None);
        assert_eq!(unified.stage.len(), 3);
        assert_eq!(unified.unstage.len(), 1);
        assert!(!unified.stage.contains(&PathBuf::from("src/conflict.rs")));
    }

    #[test]
    fn discard_covers_unstaged_and_untracked_but_never_staged_or_conflicted_files() {
        let discard = section_actions(&sample(), None).discard;
        assert_eq!(discard.tracked, [PathBuf::from("src/ui/main.rs"), PathBuf::from("src/utils/mod.rs")]);
        assert_eq!(discard.untracked.len(), 1);
        assert!(!discard.tracked.contains(&PathBuf::from("src/conflict.rs")));
    }

    #[test]
    fn folder_actions_stay_in_their_section_and_below_the_folder() {
        let all = sample();
        let changes = folder_actions(&all, &(Some(GitChangeArea::Changes), "src/ui".into()));
        assert_eq!(changes.stage, [PathBuf::from("src/ui/main.rs")]);
        assert!(changes.unstage.is_empty());
        let staged = folder_actions(&all, &(Some(GitChangeArea::Staged), "src/ui".into()));
        assert_eq!(staged.unstage, [PathBuf::from("src/ui/main.rs")]);
        assert!(staged.discard.is_empty());
    }

    #[test]
    fn collapse_all_lists_every_ancestor_folder_per_section() {
        let all = [file(GitChangeArea::Staged, "a/b/c.rs"), file(GitChangeArea::Changes, "a/d.rs")];
        let grouped = folder_keys(GitSidebarGroupMode::ByArea, &all);
        assert_eq!(grouped.len(), 3);
        assert!(grouped.contains(&(Some(GitChangeArea::Staged), "a/b".into())));
        assert_eq!(folder_keys(GitSidebarGroupMode::Unified, &all).len(), 2);
    }

    #[test]
    fn a_filter_prefers_a_direct_match_and_falls_back_to_characters_in_order() {
        assert_eq!(filter_match_ranges("src/Main.rs", "main"), Some(vec![4..8]));
        assert_eq!(filter_match_ranges("src/main.rs", "smr"), Some(vec![0..1, 4..5, 9..10]));
        assert_eq!(filter_match_ranges("文件/a.txt", "a.t"), Some(vec![7..10]));
        assert_eq!(filter_match_ranges("main.rs", "xyz"), None);
        assert_eq!(filter_match_ranges("main.rs", " "), Some(vec![]));
    }
}
