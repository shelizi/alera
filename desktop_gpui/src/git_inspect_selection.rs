//! The rows of the Source Control list. No repository I/O.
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
    /// Old path of a renamed file. Every action also covers it.
    pub previous: Option<PathBuf>,
    pub submodule: Option<crate::git_submodules::GitSubmoduleState>,
}

impl GitChangeRow {
    /// Only edits inside a submodule: there is nothing the parent can record.
    pub fn submodule_worktree_only(&self) -> bool {
        self.area == GitChangeArea::Changes && self.submodule.is_some_and(|state| !state.commit_changed)
    }

    pub fn can_stage(&self) -> bool { self.area.can_stage() && !self.submodule_worktree_only() }

    pub fn can_discard(&self) -> bool {
        self.area.can_stage() && !self.submodule_worktree_only()
            && self.submodule.is_none_or(|state| state.inspectable && !state.dirty)
    }
}
