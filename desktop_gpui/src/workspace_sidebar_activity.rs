//! Folds idle and archived worktrees of one project into Classic's Not Active
//! and Archived groups. View-only: expansion lasts for the session.
use crate::workspace_sidebar_order::{visible_worktree_rows, SidebarWorktreeRow};
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SidebarFold {
    NotActive,
    Archived,
}

impl SidebarFold {
    pub fn label(self) -> &'static str {
        match self {
            Self::NotActive => "Not Active",
            Self::Archived => "Archived",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SidebarFoldHeader {
    pub fold: SidebarFold,
    /// Position in [`SidebarFoldedRows::rows`] the header is drawn before.
    pub before: usize,
    pub count: usize,
    pub expanded: bool,
}

#[derive(Debug, Default)]
pub struct SidebarFoldedRows {
    pub rows: Vec<(SidebarWorktreeRow, bool)>,
    pub headers: Vec<SidebarFoldHeader>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarRowState {
    Active,
    Idle,
    Archived,
}

/// Split ordered tree rows into the open list, Not Active and Archived.
/// Ancestors of an active worktree stay with it, up to an archived one. A row
/// whose parent went elsewhere becomes a root of its own group.
pub fn fold_sidebar_rows(
    rows: Vec<SidebarWorktreeRow>,
    collapsed: &HashSet<PathBuf>,
    is_expanded: impl Fn(SidebarFold) -> bool,
    mut state_of: impl FnMut(&SidebarWorktreeRow) -> SidebarRowState,
) -> SidebarFoldedRows {
    let mut states: Vec<_> = rows.iter().map(&mut state_of).collect();
    let mut parents = Vec::with_capacity(rows.len());
    let mut chain: Vec<usize> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        while chain.last().is_some_and(|&last| rows[last].depth >= row.depth) {
            chain.pop();
        }
        parents.push(chain.last().copied());
        chain.push(index);
    }
    // Descendants follow their parent, so one backward pass reaches the root.
    for index in (0..rows.len()).rev() {
        if states[index] == SidebarRowState::Active {
            if let Some(parent) = parents[index] {
                if states[parent] == SidebarRowState::Idle {
                    states[parent] = SidebarRowState::Active;
                }
            }
        }
    }

    let mut groups: [Vec<SidebarWorktreeRow>; 3] = Default::default();
    let mut printed: [Option<String>; 3] = Default::default();
    let mut depths = vec![0usize; rows.len()];
    let mut section = None::<String>;
    for (index, mut row) in rows.into_iter().enumerate() {
        if row.section_header.is_some() {
            section = row.section_header.take();
        }
        let group = states[index] as usize;
        let base = usize::from(group != 0);
        depths[index] = match parents[index] {
            Some(parent) if states[parent] == states[index] => depths[parent] + 1,
            _ => base,
        };
        row.depth = depths[index];
        // Section titles belong to the group's own roots, once per change.
        if row.depth == base && printed[group] != section {
            printed[group] = section.clone();
            row.section_header = section.clone();
        }
        groups[group].push(row);
    }

    let mut result = SidebarFoldedRows::default();
    let [active, idle, archived] = groups;
    result.rows.extend(visible_worktree_rows(active, collapsed));
    for (fold, group) in [(SidebarFold::NotActive, idle), (SidebarFold::Archived, archived)] {
        if group.is_empty() {
            continue;
        }
        let expanded = is_expanded(fold);
        result.headers.push(SidebarFoldHeader {
            fold,
            before: result.rows.len(),
            count: group.len(),
            expanded,
        });
        if expanded {
            result.rows.extend(visible_worktree_rows(group, collapsed));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worktree_manager::WorktreeEntry;

    fn row(path: &str, depth: usize, section: Option<&str>) -> SidebarWorktreeRow {
        SidebarWorktreeRow {
            entry: WorktreeEntry {
                path: PathBuf::from(path),
                branch: Some(path.into()),
                detached: false,
                locked: false,
                prunable: false,
                is_primary: false,
            },
            depth,
            section_header: section.map(str::to_owned),
        }
    }

    fn state(active: &'static [&str], archived: &'static [&str]) -> impl FnMut(&SidebarWorktreeRow) -> SidebarRowState {
        move |row| {
            let path = row.entry.path.to_str().unwrap();
            if archived.contains(&path) {
                SidebarRowState::Archived
            } else if active.contains(&path) {
                SidebarRowState::Active
            } else {
                SidebarRowState::Idle
            }
        }
    }

    fn drawn(folded: &SidebarFoldedRows) -> Vec<(&str, usize)> {
        folded.rows.iter().map(|(row, _)| (row.entry.path.to_str().unwrap(), row.depth)).collect()
    }

    #[test]
    fn folds_start_closed_and_open_independently() {
        let rows = || vec![row("main", 0, None), row("idle", 0, None), row("old", 0, None)];
        let closed = fold_sidebar_rows(rows(), &HashSet::new(), |_| false, state(&["main"], &["old"]));
        assert_eq!(drawn(&closed), [("main", 0)]);
        assert_eq!(closed.headers, [
            SidebarFoldHeader { fold: SidebarFold::NotActive, before: 1, count: 1, expanded: false },
            SidebarFoldHeader { fold: SidebarFold::Archived, before: 1, count: 1, expanded: false },
        ]);
        let open = fold_sidebar_rows(rows(), &HashSet::new(), |fold| fold == SidebarFold::NotActive, state(&["main"], &["old"]));
        assert_eq!(drawn(&open), [("main", 0), ("idle", 1)]);
        assert_eq!(open.headers[1].before, 2);
    }

    #[test]
    fn active_child_keeps_its_ancestors_and_idle_siblings_become_roots() {
        let rows = vec![
            row("root", 0, None), row("middle", 1, None), row("running", 2, None),
            row("idle", 1, None), row("idle-child", 2, None),
        ];
        let folded = fold_sidebar_rows(rows, &HashSet::new(), |_| true, state(&["running"], &[]));
        assert_eq!(drawn(&folded), [
            ("root", 0), ("middle", 1), ("running", 2), ("idle", 1), ("idle-child", 2),
        ]);
        assert_eq!(folded.headers.len(), 1);
        assert_eq!((folded.headers[0].before, folded.headers[0].count), (3, 2));
    }

    #[test]
    fn archived_parent_stays_archived_when_its_child_is_active() {
        let rows = vec![row("old", 0, None), row("running", 1, None)];
        let folded = fold_sidebar_rows(rows, &HashSet::new(), |_| false, state(&["running"], &["old"]));
        assert_eq!(drawn(&folded), [("running", 0)]);
        assert_eq!(folded.headers[0].fold, SidebarFold::Archived);
    }

    #[test]
    fn sections_are_titled_again_inside_each_group_and_collapse_still_counts() {
        let rows = vec![
            row("a", 0, Some("Work")), row("b", 0, None), row("b-child", 1, None), row("c", 0, Some("Later")),
        ];
        let folded = fold_sidebar_rows(rows, &HashSet::from([PathBuf::from("b")]), |_| true, state(&["a"], &[]));
        assert_eq!(drawn(&folded), [("a", 0), ("b", 1), ("c", 1)]);
        assert_eq!(folded.headers[0].count, 3);
        assert!(folded.rows[1].1);
        assert_eq!(
            folded.rows.iter().map(|(row, _)| row.section_header.as_deref()).collect::<Vec<_>>(),
            [Some("Work"), Some("Work"), Some("Later")],
        );
    }

    #[test]
    fn no_idle_or_archived_rows_means_no_headers() {
        let folded = fold_sidebar_rows(vec![row("main", 0, None)], &HashSet::new(), |_| false, state(&["main"], &[]));
        assert!(folded.headers.is_empty());
        assert_eq!(folded.rows.len(), 1);
    }
}
