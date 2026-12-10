//! Exact-scope, content-reviewed untracked file recycling.
use super::{GitActions, GitUntrackedTrashCandidate, MAX_TRASH_FILES, send_file_to_os_trash};
use crate::git_inspect::GitSourceControlScope;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedUntrackedTrashPlan {
    scope: GitSourceControlScope,
    metadata: PathBuf,
    files: Vec<GitUntrackedTrashCandidate>,
}

impl ScopedUntrackedTrashPlan {
    pub fn scope(&self) -> &GitSourceControlScope { &self.scope }
    pub fn files(&self) -> &[GitUntrackedTrashCandidate] { &self.files }

    fn checked_writer(&self) -> Result<GitActions, String> {
        let writer = GitActions::open_scoped(&self.scope)?;
        if dunce::canonicalize(writer.repo.path()).ok().as_ref() != Some(&self.metadata) {
            return Err("Repository metadata changed; review Trash again".into());
        }
        Ok(writer)
    }

    /// Reject deeper repository paths even if an enclosing repository reports
    /// them as untracked. Never recursively recycle folders or submodules.
    fn reviewed_paths(writer: &GitActions, paths: &[PathBuf]) -> Result<Vec<GitUntrackedTrashCandidate>, String> {
        if paths.is_empty() || paths.len() > MAX_TRASH_FILES {
            return Err("Select between 1 and 80 untracked files for Trash".into());
        }
        let mut unique = std::collections::BTreeSet::new();
        for path in paths {
            let relative = writer.relative(path, false)?;
            if !unique.insert(relative.clone()) {
                return Err("Duplicate untracked Trash path".into());
            }
            let mut parent = writer.root.join(&relative);
            parent.pop();
            let repo = git2::Repository::discover(&parent).map_err(|e| e.to_string())?;
            let workdir = repo.workdir().ok_or("Trash target has no worktree")?;
            if dunce::canonicalize(workdir).ok().as_ref() != Some(&writer.root) {
                return Err("Trash target belongs to a different repository".into());
            }
        }
        writer.preview_untracked_trash(paths)
    }

    pub fn prepare(scope: &GitSourceControlScope, paths: &[PathBuf]) -> Result<Self, String> {
        let writer = GitActions::open_scoped(scope)?;
        let metadata = dunce::canonicalize(writer.repo.path()).map_err(|e| e.to_string())?;
        let files = Self::reviewed_paths(&writer, paths)?;
        Ok(Self { scope: scope.clone(), metadata, files })
    }

    pub fn apply(&self, scope: &GitSourceControlScope) -> Result<usize, String> {
        self.apply_with(scope, send_file_to_os_trash)
    }

    /// Separate the filesystem boundary from the validation so regression
    /// tests can prove exactly which files would be recycled without deleting
    /// anything or depending on the interactive OS shell.
    fn apply_with(&self, scope: &GitSourceControlScope, mut recycle: impl FnMut(&Path) -> Result<(), String>) -> Result<usize, String> {
        if scope != &self.scope { return Err("Trash scope changed; review again".into()); }
        let writer = self.checked_writer()?;
        let paths: Vec<_> = self.files.iter().map(|f| f.relative.clone()).collect();
        if Self::reviewed_paths(&writer, &paths)? != self.files {
            return Err("Untracked content changed; review Trash again".into());
        }
        for (moved, entry) in self.files.iter().enumerate() {
            let result = (|| {
                let writer = self.checked_writer()?;
                if Self::reviewed_paths(&writer, std::slice::from_ref(&entry.relative))? != [entry.clone()] {
                    return Err("Untracked content or status changed".into());
                }
                recycle(&writer.root.join(&entry.relative))
            })();
            result.map_err(|e| format!("Trash stopped after {moved} confirmed move(s); review remaining files: {e}"))?;
        }
        Ok(self.files.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf, GitSourceControlScope) {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let child = root.join("nested");
        fs::create_dir_all(&child).unwrap();
        for folder in [&root, &child] {
            let repo = git2::Repository::init(folder).unwrap();
            fs::write(folder.join("tracked.txt"), "tracked").unwrap();
            let mut index = repo.index().unwrap();
            index.add_path(Path::new("tracked.txt")).unwrap();
            index.write().unwrap();
            let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
            let sig = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
            repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[]).unwrap();
            fs::write(folder.join("same.txt"), "untracked same name").unwrap();
            fs::write(folder.join("keep.txt"), "keep").unwrap();
        }
        let scope = GitSourceControlScope::new(&root, Some(Path::new("nested"))).unwrap();
        (dir, root, child, scope)
    }

    #[test]
    fn scoped_trash_reviews_exact_files_and_keeps_other_repositories_and_index() {
        let (_dir, root, child, scope) = fixture();
        let parent_index = fs::read(root.join(".git/index")).unwrap();
        let child_index = fs::read(child.join(".git/index")).unwrap();
        fs::write(child.join("second.txt"), "second").unwrap();
        let paths = ["same.txt", "second.txt"].map(PathBuf::from);
        let plan = ScopedUntrackedTrashPlan::prepare(&scope, &paths).unwrap();
        assert_eq!(plan.files().len(), 2);
        assert!(plan.files().iter().all(|f| child.join(&f.relative).is_file()));
        let parent = GitSourceControlScope::new(&root, None).unwrap();
        assert!(plan.apply_with(&parent, |_| panic!("Wrong scope reached recycler")).is_err());
        let recycle = tempfile::tempdir().unwrap();
        let mut moved = Vec::new();
        assert_eq!(plan.apply_with(&scope, |path| {
            assert!(path.starts_with(&child));
            moved.push(path.to_path_buf());
            fs::rename(path, recycle.path().join(path.file_name().unwrap())).map_err(|e| e.to_string())
        }).unwrap(), 2);
        assert_eq!(moved, vec![child.join("same.txt"), child.join("second.txt")]);
        assert_eq!(fs::read_to_string(recycle.path().join("same.txt")).unwrap(), "untracked same name");
        assert_eq!(fs::read_to_string(root.join("same.txt")).unwrap(), "untracked same name");
        assert_eq!(fs::read_to_string(child.join("keep.txt")).unwrap(), "keep");
        assert_eq!(fs::read(root.join(".git/index")).unwrap(), parent_index);
        assert_eq!(fs::read(child.join(".git/index")).unwrap(), child_index);
    }

    #[test]
    fn scoped_trash_refuses_invalid_stale_and_disappeared_repositories_before_moving() {
        let (_dir, root, child, scope) = fixture();
        let nested = child.join("deeper");
        git2::Repository::init(&nested).unwrap();
        fs::write(nested.join("foreign.txt"), "foreign").unwrap();
        let first = PathBuf::from("same.txt");
        for bad in ["tracked.txt", "../same.txt", ".git/config", "deeper", "deeper/foreign.txt", "same.txt"] {
            assert!(ScopedUntrackedTrashPlan::prepare(&scope, &[first.clone(), bad.into()]).is_err(), "{bad}");
        }
        let plan = ScopedUntrackedTrashPlan::prepare(&scope, std::slice::from_ref(&first)).unwrap();
        fs::write(child.join("same.txt"), "changed after review").unwrap();
        assert!(plan.apply_with(&scope, |_| panic!("Stale data reached recycler")).is_err());
        let plan = ScopedUntrackedTrashPlan::prepare(&scope, std::slice::from_ref(&first)).unwrap();
        GitActions::open_scoped(&scope).unwrap().stage_file(&first).unwrap();
        assert!(plan.apply_with(&scope, |_| panic!("Staged file reached recycler")).is_err());
        let plan = ScopedUntrackedTrashPlan::prepare(&scope, &[PathBuf::from("keep.txt")]).unwrap();
        fs::rename(child.join(".git"), child.join(".retired-git")).unwrap();
        assert!(plan.apply_with(&scope, |_| panic!("Missing metadata reached recycler")).is_err());
        assert_eq!(fs::read_to_string(root.join("same.txt")).unwrap(), "untracked same name");
        assert_eq!(fs::read_to_string(nested.join("foreign.txt")).unwrap(), "foreign");
        assert_eq!(fs::read_to_string(child.join("keep.txt")).unwrap(), "keep");
    }

    #[test]
    fn scoped_trash_reports_partial_failure_and_rechecks_each_remaining_file() {
        let (_dir, _root, child, scope) = fixture();
        let plan = ScopedUntrackedTrashPlan::prepare(&scope, &["keep.txt", "same.txt"].map(PathBuf::from)).unwrap();
        let mut moved = 0;
        let result = plan.apply_with(&scope, |path| {
            moved += 1;
            assert_eq!(path, child.join("keep.txt"));
            // Simulate a concurrent edit after the first OS operation.
            fs::write(child.join("same.txt"), "new data").unwrap();
            Ok(())
        });
        assert!(result.unwrap_err().contains("after 1 confirmed move(s)"));
        assert_eq!(moved, 1);
        assert_eq!(fs::read_to_string(child.join("same.txt")).unwrap(), "new data");
        let plan = ScopedUntrackedTrashPlan::prepare(&scope, &[PathBuf::from("same.txt")]).unwrap();
        assert!(plan.apply_with(&scope, |_| Err("OS refused".into())).unwrap_err().contains("after 0 confirmed move(s)"));
        assert_eq!(fs::read_to_string(child.join("same.txt")).unwrap(), "new data");
    }
}
