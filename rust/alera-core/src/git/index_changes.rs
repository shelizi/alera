//! How stage and unstage change the Git index, for every interface.
//!
//! Each interface decides which paths it accepts and words its own errors. It
//! checks the whole selection first, turns it into [`IndexChange`]s, applies
//! them together and writes the index itself. Nothing here touches a working
//! file.

use git2::{Error, ErrorCode, Index, IndexEntry, IndexTime, ObjectType, Tree};
use std::path::{Component, Path, PathBuf};

/// One change to one exact repository-relative path, never a pathspec.
#[derive(Debug)]
pub enum IndexChange {
    /// Record what the working tree holds now.
    Add(PathBuf),
    /// Drop the stage-0 entry, if there is one.
    Remove(PathBuf),
    /// Put HEAD's entry back, or drop the entry when HEAD has none.
    RestoreHead(PathBuf),
}

/// Applies the changes to the in-memory index of a repository, without writing
/// it. `head` is `None` before the first commit. A failure reloads the index
/// from disk, so a long-lived repository never keeps half of a batch.
pub fn apply_index_changes(
    index: &mut Index,
    changes: &[IndexChange],
    mut head: Option<&mut HeadIndexEntries<'_>>,
) -> Result<(), Error> {
    let applied = changes.iter().try_for_each(|change| match change {
        IndexChange::Add(path) => index.add_path(path),
        IndexChange::Remove(path) => remove_index_path_if_present(index, path),
        IndexChange::RestoreHead(path) => {
            let entry = match head.as_deref_mut() {
                Some(head) => head.get_path(path)?,
                None => None,
            };
            match entry {
                Some(entry) => index.add(&entry),
                None => remove_index_path_if_present(index, path),
            }
        }
    });
    if applied.is_err() {
        let _ = index.read(true);
    }
    applied
}

fn remove_index_path_if_present(index: &mut Index, path: &Path) -> Result<(), Error> {
    if index.get_path(path, 0).is_some() {
        index.remove_path(path)?;
    }
    Ok(())
}

/// Whether an index mode is an ordinary file, not a link or a submodule.
pub fn is_regular_file_mode(mode: u32) -> bool {
    matches!(mode, 0o100644 | 0o100755)
}

/// Limit direct tree lookups to a small selection (including rename sources).
/// A large selection reads the whole HEAD index once.
pub const MAX_DIRECT_HEAD_PATHS: usize = 32;

/// The index entries of one HEAD tree.
pub struct HeadIndexEntries<'repo> {
    tree: Tree<'repo>,
    full_index: Option<Index>,
}

impl<'repo> HeadIndexEntries<'repo> {
    pub fn new(tree: Tree<'repo>, direct: bool) -> Result<Self, Error> {
        let mut entries = Self {
            tree,
            full_index: None,
        };
        if !direct {
            entries.load_full_index()?;
        }
        Ok(entries)
    }

    pub fn has_full_index(&self) -> bool {
        self.full_index.is_some()
    }

    fn load_full_index(&mut self) -> Result<(), Error> {
        let mut index = Index::new()?;
        index.read_tree(&self.tree)?;
        self.full_index = Some(index);
        Ok(())
    }

    fn get_path(&mut self, path: &Path) -> Result<Option<IndexEntry>, Error> {
        // Index paths use forward slashes on every platform.
        let text = path
            .components()
            .map(|part| match part {
                Component::Normal(name) => name.to_str(),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(|parts| parts.join("/"));
        if let Some(text) = text {
            return self.get(&text);
        }
        if self.full_index.is_none() {
            self.load_full_index()?;
        }
        Ok(self
            .full_index
            .as_ref()
            .and_then(|index| index.get_path(path, 0)))
    }

    /// `path` uses forward slashes.
    pub fn get(&mut self, path: &str) -> Result<Option<IndexEntry>, Error> {
        if let Some(index) = self.full_index.as_ref() {
            return Ok(index.get_path(Path::new(path), 0));
        }

        match self.tree.get_path(Path::new(path)) {
            Ok(entry) => {
                if entry.kind() == Some(ObjectType::Tree) {
                    // read_tree flattens trees; directories have no stage-0 entry.
                    return Ok(None);
                }
                let mode = entry.filemode_raw() as u32;
                if matches!(mode, 0o100644 | 0o100755 | 0o120000 | 0o160000) {
                    // libgit2 1.9 read_tree_cb on a fresh detached Index
                    // zero-initializes stat/extended flags, copies the raw
                    // tree mode and OID, and encodes the path length.
                    // Index::add also recalculates the name-length mask.
                    return Ok(Some(IndexEntry {
                        ctime: IndexTime::new(0, 0),
                        mtime: IndexTime::new(0, 0),
                        dev: 0,
                        ino: 0,
                        mode,
                        uid: 0,
                        gid: 0,
                        file_size: 0,
                        id: entry.id(),
                        flags: path.len().min(0x0fff) as u16,
                        flags_extended: 0,
                        path: path.as_bytes().to_vec(),
                    }));
                }
                // Retain the library's original behavior for legacy or
                // unexpected raw modes rather than inventing an index entry.
            }
            Err(error) if error.code() == ErrorCode::NotFound => return Ok(None),
            Err(_) => {
                // Non-missing lookup failures use the authoritative fallback,
                // so an unreadable object is not interpreted as a deletion.
            }
        }

        self.load_full_index()?;
        Ok(self
            .full_index
            .as_ref()
            .and_then(|index| index.get_path(Path::new(path), 0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::Repository;

    #[test]
    fn a_failed_batch_leaves_no_half_change_in_the_cached_index() {
        let directory = tempfile::tempdir().unwrap();
        let repo = Repository::init(directory.path()).unwrap();
        std::fs::write(directory.path().join("kept.txt"), "kept\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("kept.txt")).unwrap();
        index.write().unwrap();

        let changes = [
            IndexChange::Remove("kept.txt".into()),
            IndexChange::Add("missing.txt".into()),
        ];
        assert!(apply_index_changes(&mut index, &changes, None).is_err());
        assert!(index.get_path(Path::new("kept.txt"), 0).is_some());
    }
}
