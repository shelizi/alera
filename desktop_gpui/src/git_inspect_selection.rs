//! Selection and exact snapshot review for Source Control. No repository I/O.
use super::{GitSnapshot, MAX_CHANGES};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GitChangeArea {
    Conflicts,
    Staged,
    Changes,
    Untracked,
}

impl GitChangeArea {
    pub fn title(self) -> &'static str {
        match self {
            Self::Conflicts => "MERGE CONFLICTS",
            Self::Staged => "STAGED CHANGES",
            Self::Changes => "CHANGES",
            Self::Untracked => "UNTRACKED",
        }
    }
    pub fn can_stage(self) -> bool {
        matches!(self, Self::Changes | Self::Untracked)
    }
    pub fn can_unstage(self) -> bool {
        self == Self::Staged
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GitChangeRow {
    pub relative: PathBuf,
    pub label: &'static str,
    pub area: GitChangeArea,
}

/// Selection owned by one explicit Source Control snapshot. The caller clears
/// it on repository switches and refreshes; a range stays within one area.
#[derive(Debug, Default)]
pub struct ScopedChangeSelection {
    rows: std::collections::BTreeSet<GitChangeRow>,
    anchor: Option<GitChangeRow>,
}

/// A search revision is independent of the repository/worker ticket: editing
/// a search invalidates stale row actions, not a running operation's completion.
#[derive(Debug, Default)]
pub struct ScopedChangeFilter {
    query: String,
    revision: u64,
}

impl ScopedChangeFilter {
    pub fn update(&mut self, query: String, selection: &mut ScopedChangeSelection) -> bool {
        if self.query == query {
            return false;
        }
        self.query = query;
        self.revision = self.revision.wrapping_add(1);
        selection.clear();
        true
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn active(&self) -> bool {
        !self.query.trim().is_empty()
    }

    pub fn rows(&self, snapshot: &GitSnapshot) -> Vec<GitChangeRow> {
        snapshot.visible_rows(&self.query)
    }

    pub fn contains(&self, snapshot: &GitSnapshot, row: &GitChangeRow, revision: u64) -> bool {
        self.revision == revision && self.rows(snapshot).contains(row)
    }

    /// A filtered group never silently becomes the whole repository or changes
    /// membership between rendering and button activation.
    pub fn group_is_current(&self, snapshot: &GitSnapshot, area: GitChangeArea, reviewed: &[GitChangeRow], revision: u64) -> bool {
        !snapshot.truncated && self.revision == revision && !reviewed.is_empty()
            && self.rows(snapshot).into_iter().filter(|row| row.area == area).eq(reviewed.iter().cloned())
    }
}

impl ScopedChangeSelection {
    pub fn clear(&mut self) {
        self.rows.clear();
        self.anchor = None;
    }

    pub fn contains(&self, row: &GitChangeRow) -> bool {
        self.rows.contains(row)
    }

    pub fn select(&mut self, row: GitChangeRow, visible: &[GitChangeRow], toggle: bool, shift: bool) -> bool {
        if !visible.contains(&row) {
            return false;
        }
        self.rows.retain(|item| visible.contains(item));
        if shift {
            let area: Vec<_> = visible.iter().filter(|item| item.area == row.area).collect();
            if let Some(anchor) = self.anchor.as_ref().filter(|anchor| anchor.area == row.area) {
                if let (Some(from), Some(to)) = (
                    area.iter().position(|item| *item == anchor),
                    area.iter().position(|item| *item == &row),
                ) {
                    if !toggle { self.rows.clear(); }
                    for item in &area[from.min(to)..=from.max(to)] {
                        if self.rows.len() >= MAX_CHANGES { break; }
                        self.rows.insert((*item).clone());
                    }
                    return true;
                }
            }
        }
        if !toggle { self.rows.clear(); }
        if toggle && self.rows.contains(&row) {
            self.rows.remove(&row);
        } else if self.rows.len() < MAX_CHANGES {
            self.rows.insert(row.clone());
        }
        self.anchor = Some(row);
        true
    }

    pub fn eligible(&self, visible: &[GitChangeRow], stage: bool) -> Vec<GitChangeRow> {
        visible.iter().filter(|row| self.contains(row) &&
            if stage { row.area.can_stage() } else { row.area.can_unstage() }).cloned().collect()
    }
}

/// Validate the entire reviewed batch before any index mutation. Never add
/// files discovered by the fresh status read; require the exact reviewed row
/// (including area and status label) to still exist.
pub fn reviewed_scoped_batch_paths(
    reviewed: &[GitChangeRow],
    live: &[GitChangeRow],
    selected: &[GitChangeRow],
    stage: bool,
) -> Result<Vec<PathBuf>, String> {
    if selected.is_empty() || selected.len() > MAX_CHANGES {
        return Err("Select between 1 and 120 Git files".into());
    }
    let mut paths = std::collections::BTreeSet::new();
    for row in selected {
        if !(if stage { row.area.can_stage() } else { row.area.can_unstage() })
            || !reviewed.contains(row) || !live.contains(row)
            || !paths.insert(row.relative.clone())
        {
            return Err("Git selection changed; refresh and review again".into());
        }
    }
    Ok(paths.into_iter().collect())
}
