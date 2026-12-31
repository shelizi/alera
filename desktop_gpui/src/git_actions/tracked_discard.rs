//! Read-only, exact-selection review for tracked working-tree discard.
use super::{GitActions, MAX_TRASH_BYTES};
use alera_core::git::is_regular_file_mode;
use git2::{ObjectType, Oid, RepositoryState, Status};
use std::{collections::BTreeSet, fs, io::Read, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitTrackedDiscardFile {
    pub relative: PathBuf,
    pub deleted: bool,
    status: u32,
    index_oid: Oid,
    index_mode: u32,
    disk_blob: Option<Oid>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitTrackedDiscardPlan {
    root: PathBuf,
    metadata: PathBuf,
    head_ref: String,
    head_oid: Oid,
    files: Vec<GitTrackedDiscardFile>,
}

impl GitTrackedDiscardPlan {
    pub fn files(&self) -> &[GitTrackedDiscardFile] {
        &self.files
    }
}

impl GitActions {
    /// No index, object or working-tree writes. Reopen the exact repository,
    /// validate the complete batch, and fingerprint up to 32 MiB of disk data.
    pub fn preview_reviewed_tracked_discard(&self, paths: &[PathBuf]) -> Result<GitTrackedDiscardPlan, String> {
        let current = Self::open(&self.root)?;
        let metadata = dunce::canonicalize(current.repo.path()).map_err(|e| e.to_string())?;
        if dunce::canonicalize(self.repo.path()).ok().as_ref() != Some(&metadata) {
            return Err("Git repository metadata changed".into());
        }
        if current.repo.state() != RepositoryState::Clean {
            return Err("Finish the current Git operation first".into());
        }
        if paths.is_empty() || paths.len() > 120 {
            return Err("Select between 1 and 120 tracked changed files to restore".into());
        }
        let head = current.repo.head().map_err(|_| "Discard review requires an existing local HEAD")?;
        if !head.is_branch() {
            return Err("Check out a local branch before discarding reviewed edits".into());
        }
        let head_ref = head.name().map_err(|_| "Non-Unicode Git branch")?.to_owned();
        let head_oid = head.peel_to_commit().map_err(|e| e.to_string())?.id();
        let mut index = current.repo.index().map_err(|e| e.to_string())?;
        index.read(true).map_err(|e| e.to_string())?;
        if index.has_conflicts() {
            return Err("Resolve index conflicts first".into());
        }
        let mut selected = BTreeSet::new();
        for path in paths {
            if !selected.insert(current.relative(path, true)?) {
                return Err("Duplicate discard path".into());
            }
        }
        let mut files = Vec::new();
        let mut total = 0u64;
        for relative in selected {
            let name = relative.to_str().ok_or("Non-Unicode Git discard path")?;
            if name.len() > 1024 {
                return Err("Git discard file path exceeds safety limit".into());
            }
            let entry = index.get_path(&relative, 0).ok_or("Discard requires a tracked index entry")?;
            let status = current.repo.status_file(&relative).map_err(|e| e.to_string())?;
            if !is_regular_file_mode(entry.mode)
                || !status.intersects(Status::WT_MODIFIED | Status::WT_DELETED)
                || status.intersects(Status::WT_NEW | Status::WT_RENAMED | Status::WT_TYPECHANGE | Status::CONFLICTED | Status::INDEX_RENAMED | Status::INDEX_TYPECHANGE)
            {
                return Err(format!("{} no longer has safe unstaged tracked edits", relative.display()));
            }
            let full = current.root.join(&relative);
            let deleted = status.contains(Status::WT_DELETED);
            let disk_blob = match fs::symlink_metadata(&full) {
                Ok(meta) if meta.file_type().is_file() && !deleted => {
                    let remaining = MAX_TRASH_BYTES.saturating_sub(total);
                    if meta.len() > remaining {
                        return Err("Discard review limited to 32 MiB total".into());
                    }
                    let mut bytes = Vec::new();
                    fs::File::open(&full).map_err(|e| e.to_string())?
                        .take(remaining + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
                    if bytes.len() as u64 != meta.len() || bytes.len() as u64 > remaining {
                        return Err("File changed while preparing discard review".into());
                    }
                    total += bytes.len() as u64;
                    Some(Oid::hash_object(ObjectType::Blob, &bytes).map_err(|e| e.to_string())?)
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && deleted => None,
                Ok(_) => return Err("Discard target changed or is not a regular file".into()),
                Err(e) => return Err(e.to_string()),
            };
            files.push(GitTrackedDiscardFile {
                relative, deleted, status: status.bits() as u32,
                index_oid: entry.id, index_mode: entry.mode, disk_blob,
            });
        }
        Ok(GitTrackedDiscardPlan { root: current.root.clone(), metadata, head_ref, head_oid, files })
    }

    /// Revalidate the exact reviewed paths and content before restoring from
    /// the index. Never extend a confirmed selection to newly changed files.
    pub fn apply_reviewed_tracked_discard(&self, plan: &GitTrackedDiscardPlan) -> Result<usize, String> {
        let paths = plan.files.iter().map(|file| file.relative.clone()).collect::<Vec<_>>();
        if self.preview_reviewed_tracked_discard(&paths)? != *plan {
            return Err("Discard review is stale; inspect and confirm again".into());
        }
        self.discard_unstaged_tracked(&paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_inspect::GitSourceControlScope;
    use git2::{Repository, Signature};
    use std::path::Path;

    fn committed(root: &Path) -> Repository {
        fs::create_dir_all(root).unwrap();
        let repo = Repository::init(root).unwrap();
        for name in ["same.txt", "deleted.txt", "untouched.txt"] {
            fs::write(root.join(name), "base").unwrap();
        }
        let mut index = repo.index().unwrap();
        for name in ["same.txt", "deleted.txt", "untouched.txt"] {
            index.add_path(Path::new(name)).unwrap();
        }
        index.write().unwrap();
        {
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let sig = Signature::now("Test", "test@example.invalid").unwrap();
            repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
        }
        repo
    }

    #[test]
    fn reviewed_tracked_discard_restores_index_version_only_in_child() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let parent = committed(&root);
        let child_root = root.join("nested");
        let child = committed(&child_root);
        fs::write(root.join("same.txt"), "parent dirty").unwrap();
        fs::write(child_root.join("same.txt"), "child staged").unwrap();
        let scope = GitSourceControlScope::new(&root, Some(Path::new("nested"))).unwrap();
        let writer = GitActions::open_scoped(&scope).unwrap();
        writer.stage_file(Path::new("same.txt")).unwrap();
        fs::write(child_root.join("same.txt"), "child unstaged").unwrap();
        fs::remove_file(child_root.join("deleted.txt")).unwrap();
        fs::write(child_root.join("untouched.txt"), "unselected dirty").unwrap();
        fs::write(child_root.join("new.txt"), "untracked").unwrap();
        let staged = child.index().unwrap().get_path(Path::new("same.txt"), 0).unwrap().id;
        let parent_index = fs::read(parent.path().join("index")).unwrap();
        let paths = ["same.txt", "deleted.txt"].map(PathBuf::from);
        let plan = writer.preview_reviewed_tracked_discard(&paths).unwrap();
        assert_eq!(plan.files().len(), 2);
        assert!(plan.files().iter().any(|f| f.relative == Path::new("deleted.txt") && f.deleted));
        assert_eq!(fs::read_to_string(child_root.join("same.txt")).unwrap(), "child unstaged");
        assert!(!child_root.join("deleted.txt").exists());
        assert_eq!(writer.apply_reviewed_tracked_discard(&plan).unwrap(), 2);
        assert_eq!(fs::read_to_string(child_root.join("same.txt")).unwrap(), "child staged");
        assert_eq!(fs::read_to_string(child_root.join("deleted.txt")).unwrap(), "base");
        assert_eq!(fs::read_to_string(child_root.join("untouched.txt")).unwrap(), "unselected dirty");
        assert_eq!(fs::read_to_string(child_root.join("new.txt")).unwrap(), "untracked");
        assert_eq!(child.index().unwrap().get_path(Path::new("same.txt"), 0).unwrap().id, staged);
        assert_eq!(fs::read(parent.path().join("index")).unwrap(), parent_index);
        assert_eq!(fs::read_to_string(root.join("same.txt")).unwrap(), "parent dirty");
    }

    #[test]
    fn reviewed_tracked_discard_rejects_stale_bytes_index_and_invalid_batch() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let _repo = committed(&root);
        let writer = GitActions::open(&root).unwrap();
        let paths = [PathBuf::from("same.txt")];
        fs::write(root.join("same.txt"), "first").unwrap();
        fs::write(root.join("new.txt"), "untracked").unwrap();
        let plan = writer.preview_reviewed_tracked_discard(&paths).unwrap();
        fs::write(root.join("same.txt"), "other").unwrap();
        assert!(writer.apply_reviewed_tracked_discard(&plan).is_err());
        assert_eq!(fs::read_to_string(root.join("same.txt")).unwrap(), "other");
        let plan = writer.preview_reviewed_tracked_discard(&paths).unwrap();
        writer.stage_file(Path::new("same.txt")).unwrap();
        fs::write(root.join("same.txt"), "first").unwrap();
        assert!(writer.apply_reviewed_tracked_discard(&plan).is_err());
        for invalid in ["new.txt", "../outside", ".git/config", "same.txt"] {
            assert!(writer.preview_reviewed_tracked_discard(&[paths[0].clone(), invalid.into()]).is_err());
        }
        assert_eq!(fs::read_to_string(root.join("same.txt")).unwrap(), "first");
        assert_eq!(fs::read_to_string(root.join("new.txt")).unwrap(), "untracked");
    }

    #[test]
    fn reviewed_tracked_discard_refuses_removed_nested_metadata() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let parent = committed(&root);
        let nested = root.join("nested");
        let child = committed(&nested);
        fs::write(nested.join("same.txt"), "child dirty").unwrap();
        fs::write(root.join("same.txt"), "parent dirty").unwrap();
        let scope = GitSourceControlScope::new(&root, Some(Path::new("nested"))).unwrap();
        let writer = GitActions::open_scoped(&scope).unwrap();
        let plan = writer.preview_reviewed_tracked_discard(&[PathBuf::from("same.txt")]).unwrap();
        let parent_index = fs::read(parent.path().join("index")).unwrap();
        drop(child);
        fs::rename(nested.join(".git"), nested.join(".retired-git")).unwrap();
        assert!(writer.apply_reviewed_tracked_discard(&plan).is_err());
        assert_eq!(fs::read_to_string(nested.join("same.txt")).unwrap(), "child dirty");
        assert_eq!(fs::read_to_string(root.join("same.txt")).unwrap(), "parent dirty");
        assert_eq!(fs::read(parent.path().join("index")).unwrap(), parent_index);
    }
}
