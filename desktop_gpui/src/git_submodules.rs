//! Changes inside submodules, read the way Classic reads them: an expanded
//! submodule row lists the files of its new commits and of its working tree.
use crate::git_inspect::{GitChangeArea, GitChangeRow, GitSnapshot};
use git2::{Oid, Repository, Submodule, SubmoduleIgnore};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// libgit2's WD_INDEX_MODIFIED, the one flag git2 has no accessor for.
const WD_INDEX_MODIFIED: u32 = 1 << 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GitSubmoduleState {
    /// The recorded commit differs, which the parent can stage.
    pub commit_changed: bool,
    /// Uncommitted work inside the submodule.
    pub dirty: bool,
    pub inspectable: bool,
}

impl GitSubmoduleState {
    pub fn expandable(self) -> bool { self.inspectable && (self.commit_changed || self.dirty) }
}

pub(crate) fn submodule_paths(repo: &Repository) -> BTreeSet<PathBuf> {
    repo.submodules().map(|all| all.iter().map(|submodule| submodule.path().to_path_buf()).collect()).unwrap_or_default()
}

fn commit_range(submodule: &Submodule<'_>, area: GitChangeArea) -> (Option<Oid>, Option<Oid>) {
    if area == GitChangeArea::Staged {
        (submodule.head_id(), submodule.index_id())
    } else {
        (submodule.index_id(), submodule.workdir_id())
    }
}

pub(crate) fn submodule_state(repo: &Repository, path: &Path, area: GitChangeArea) -> Option<GitSubmoduleState> {
    let submodule = repo.find_submodule(path.to_str()?).ok()?;
    let status = repo.submodule_status(submodule.name().ok()?, SubmoduleIgnore::None).ok()?;
    let (from, to) = commit_range(&submodule, area);
    Some(GitSubmoduleState {
        commit_changed: from != to,
        dirty: status.is_wd_wd_modified() || status.is_wd_untracked() || status.bits() & WD_INDEX_MODIFIED != 0,
        inspectable: from.is_some() && to.is_some() && !status.is_wd_uninitialized() && !status.is_wd_deleted(),
    })
}

fn range_diff<'repo>(child: &'repo Repository, from: Oid, to: Oid, path: Option<&Path>) -> Result<git2::Diff<'repo>, String> {
    let tree = |oid| child.find_commit(oid).and_then(|commit| commit.tree())
        .map_err(|_| "The submodule does not have the recorded commit; update it first".to_owned());
    let mut options = git2::DiffOptions::new();
    options.context_lines(3);
    if let Some(path) = path { options.pathspec(path).disable_pathspec_match(true); }
    let mut diff = child.diff_tree_to_tree(Some(&tree(from)?), Some(&tree(to)?), Some(&mut options)).map_err(|error| error.to_string())?;
    // A pathspec already leaves one side of a rename out.
    if path.is_none() { diff.find_similar(None).map_err(|error| error.to_string())?; }
    Ok(diff)
}

/// Files of one expanded submodule, named relative to the parent repository.
pub fn load_submodule_changes(root: &Path, path: &Path, area: GitChangeArea) -> Result<Vec<GitChangeRow>, String> {
    let parent = Repository::open(root).map_err(|error| error.to_string())?;
    let submodule = parent.find_submodule(path.to_str().ok_or("Submodule path must be Unicode")?).map_err(|error| error.to_string())?;
    let child = submodule.open().map_err(|_| "The submodule is not initialized".to_owned())?;
    let mut rows = Vec::new();
    if let (Some(from), Some(to)) = commit_range(&submodule, area) {
        if from != to {
            for delta in range_diff(&child, from, to, None)?.deltas() {
                let (label, file) = match delta.status() {
                    git2::Delta::Added => ("A", delta.new_file()),
                    git2::Delta::Deleted => ("D", delta.old_file()),
                    git2::Delta::Renamed => ("R", delta.new_file()),
                    git2::Delta::Typechange => ("T", delta.new_file()),
                    _ => ("M", delta.new_file()),
                };
                if let Some(relative) = file.path() {
                    rows.push(GitChangeRow { relative: relative.to_path_buf(), label, area, previous: None, submodule: None });
                }
            }
        }
    }
    if area != GitChangeArea::Staged {
        let child_root = child.workdir().ok_or("The submodule has no working tree")?;
        let working = GitSnapshot::load(child_root)?.visible_rows("");
        rows.retain(|row| !working.iter().any(|other| other.area == row.area && other.relative == row.relative));
        rows.extend(working);
    }
    for row in &mut rows {
        row.relative = path.join(&row.relative);
        row.previous = None;
        // A submodule inside a submodule is not expanded further.
        row.submodule = None;
    }
    rows.sort_by(|a, b| a.area.cmp(&b.area).then_with(|| a.relative.cmp(&b.relative)));
    Ok(rows)
}

/// Where the patch of a file inside a submodule comes from.
pub(crate) enum SubmoduleFile {
    /// The submodule's own working tree or index, with the path inside it.
    Worktree(PathBuf, PathBuf),
    Range { child: Repository, from: Oid, to: Oid, relative: PathBuf },
}

impl SubmoduleFile {
    pub(crate) fn range_diff<'repo>(child: &'repo Repository, from: Oid, to: Oid, relative: &Path) -> Result<git2::Diff<'repo>, String> {
        range_diff(child, from, to, Some(relative))
    }
}

pub(crate) fn resolve_submodule_file(repo: &Repository, relative: &Path, area: GitChangeArea) -> Result<Option<SubmoduleFile>, String> {
    let Some(path) = submodule_paths(repo).into_iter().find(|path| relative != path && relative.starts_with(path)) else { return Ok(None) };
    let submodule = repo.find_submodule(path.to_str().ok_or("Submodule path must be Unicode")?).map_err(|error| error.to_string())?;
    let child = submodule.open().map_err(|_| "The submodule is not initialized".to_owned())?;
    let inner = relative.strip_prefix(&path).map_err(|error| error.to_string())?.to_path_buf();
    let root = dunce::canonicalize(child.workdir().ok_or("The submodule has no working tree")?).map_err(|error| error.to_string())?;
    let range = commit_range(&submodule, area);
    let working = GitSnapshot::load(&root)?.visible_rows("").iter().any(|row| row.area == area && row.relative == inner);
    match range {
        (Some(from), Some(to)) if from != to && !working => Ok(Some(SubmoduleFile::Range { child, from, to, relative: inner })),
        _ => Ok(Some(SubmoduleFile::Worktree(root, inner))),
    }
}

/// Classic's Discard for a submodule row: check out the recorded commit.
/// Refused while the submodule has uncommitted work.
pub(crate) fn reset_submodule_to_index(repo: &Repository, path: &Path) -> Result<(), String> {
    let submodule = repo.find_submodule(path.to_str().ok_or("Submodule path must be Unicode")?).map_err(|error| error.to_string())?;
    let target = submodule.index_id().ok_or("The submodule is not recorded in the index")?;
    let child = submodule.open().map_err(|_| "The submodule is not initialized".to_owned())?;
    if !GitSnapshot::load(child.workdir().ok_or("The submodule has no working tree")?)?.changed_files.is_empty() {
        return Err(format!("Commit, stash or discard the changes inside {} first", path.display()));
    }
    let commit = child.find_commit(target).map_err(|_| "The submodule does not have the recorded commit; update it first".to_owned())?;
    let mut checkout = git2::build::CheckoutBuilder::new();
    checkout.safe();
    child.checkout_tree(commit.as_object(), Some(&mut checkout)).map_err(|error| error.to_string())?;
    child.set_head_detached(target).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_actions::GitActions;
    use crate::git_inspect::{read_file_diff_page_for_area, GitSnapshot};
    use std::fs;

    fn commit_all(repo: &Repository, message: &str) -> Oid {
        let mut index = repo.index().unwrap();
        index.add_all(["*"], git2::IndexAddOption::DEFAULT, None).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
        repo.commit(Some("HEAD"), &signature, &signature, message, &tree, &parent.iter().collect::<Vec<_>>()).unwrap()
    }

    fn fixture() -> (tempfile::TempDir, PathBuf, Oid) {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let parent = Repository::init(&root).unwrap();
        let child = Repository::init(root.join("libs/dep")).unwrap();
        for repo in [&parent, &child] { repo.config().unwrap().set_bool("core.autocrlf", false).unwrap(); }
        fs::write(root.join("libs/dep/lib.txt"), "one\n").unwrap();
        let base = commit_all(&child, "child base");
        fs::write(root.join(".gitmodules"), "[submodule \"libs/dep\"]\n\tpath = libs/dep\n\turl = ./dep\n").unwrap();
        let mut index = parent.index().unwrap();
        index.add_path(Path::new(".gitmodules")).unwrap();
        index.add_path(Path::new("libs/dep")).unwrap();
        index.write().unwrap();
        let tree = parent.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
        parent.commit(Some("HEAD"), &signature, &signature, "base", &tree, &[]).unwrap();
        (dir, root, base)
    }

    fn row(root: &Path) -> GitChangeRow {
        let rows = GitSnapshot::load(root).unwrap().visible_rows("");
        assert_eq!(rows.len(), 1, "{rows:?}");
        rows[0].clone()
    }

    #[test]
    fn dirty_submodule_lists_its_files_and_cannot_be_staged_from_the_parent() {
        let (_dir, root, _) = fixture();
        fs::write(root.join("libs/dep/lib.txt"), "two\n").unwrap();
        fs::write(root.join("libs/dep/new.txt"), "new\n").unwrap();
        let row = row(&root);
        assert_eq!(row.submodule, Some(GitSubmoduleState { commit_changed: false, dirty: true, inspectable: true }));
        assert!(!row.can_stage() && !row.can_discard());
        let files = load_submodule_changes(&root, &row.relative, row.area).unwrap();
        assert_eq!(files.iter().map(|row| (row.relative.to_string_lossy().replace('\\', "/"), row.label)).collect::<Vec<_>>(),
            [("libs/dep/lib.txt".to_owned(), "M"), ("libs/dep/new.txt".to_owned(), "?")]);
        let patch = read_file_diff_page_for_area(&root, &files[0].relative, files[0].area, 0).unwrap();
        assert!(patch.text.contains("+two"), "{}", patch.text);
        let untracked = read_file_diff_page_for_area(&root, &files[1].relative, files[1].area, 0).unwrap();
        assert!(untracked.text.contains("new"));
    }

    /// Classic lists a submodule inside a submodule as one plain row whose
    /// click opens the change of its recorded commit.
    #[test]
    fn nested_submodule_is_one_row_with_a_readable_diff() {
        let (_dir, root, _) = fixture();
        let child = Repository::open(root.join("libs/dep")).unwrap();
        let inner = Repository::init(root.join("libs/dep/inner")).unwrap();
        inner.config().unwrap().set_bool("core.autocrlf", false).unwrap();
        fs::write(root.join("libs/dep/inner/deep.txt"), "one\n").unwrap();
        commit_all(&inner, "inner base");
        fs::write(root.join("libs/dep/.gitmodules"), "[submodule \"inner\"]\n\tpath = inner\n\turl = ./inner\n").unwrap();
        let mut index = child.index().unwrap();
        index.add_path(Path::new(".gitmodules")).unwrap();
        index.add_path(Path::new("inner")).unwrap();
        index.write().unwrap();
        let tree = child.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let head = child.head().unwrap().peel_to_commit().unwrap();
        child.commit(Some("HEAD"), &signature, &signature, "add inner", &tree, &[&head]).unwrap();
        let writer = GitActions::open(&root).unwrap();
        writer.stage_files(&[PathBuf::from("libs/dep")]).unwrap();
        let nested = |rows: Vec<GitChangeRow>| rows.into_iter()
            .find(|row| row.area == GitChangeArea::Changes && row.relative == Path::new("libs/dep").join("inner")).unwrap();
        let open = |row: &GitChangeRow| read_file_diff_page_for_area(&root, &row.relative, row.area, 0);

        fs::write(root.join("libs/dep/inner/deep.txt"), "two\n").unwrap();
        let dirty = nested(load_submodule_changes(&root, Path::new("libs/dep"), GitChangeArea::Changes).unwrap());
        assert!(dirty.submodule.is_none());
        let page = open(&dirty).unwrap();
        assert!(page.text.contains("-dirty"), "{}", page.text);

        commit_all(&inner, "inner next");
        let moved = nested(load_submodule_changes(&root, Path::new("libs/dep"), GitChangeArea::Changes).unwrap());
        assert!(open(&moved).unwrap().text.contains("Subproject commit"));
    }

    #[test]
    fn new_submodule_commit_stages_lists_and_discards() {
        let (_dir, root, base) = fixture();
        let child = Repository::open(root.join("libs/dep")).unwrap();
        fs::write(root.join("libs/dep/lib.txt"), "two\n").unwrap();
        let next = commit_all(&child, "child next");
        let changed = row(&root);
        assert!(changed.can_stage() && changed.can_discard());
        let writer = GitActions::open(&root).unwrap();
        writer.stage_files(&[changed.relative.clone()]).unwrap();
        let staged = row(&root);
        assert_eq!((staged.area, staged.submodule.unwrap().commit_changed), (GitChangeArea::Staged, true));
        let files = load_submodule_changes(&root, &staged.relative, staged.area).unwrap();
        assert_eq!(files.len(), 1);
        let patch = read_file_diff_page_for_area(&root, &files[0].relative, files[0].area, 0).unwrap();
        assert!(patch.text.contains("-one") && patch.text.contains("+two"));
        writer.unstage_files(&[staged.relative.clone()]).unwrap();
        fs::write(root.join("libs/dep/lib.txt"), "dirty\n").unwrap();
        assert!(writer.discard_changes(&[changed.relative.clone()], &[]).is_err());
        assert_eq!(child.head().unwrap().target(), Some(next));
        fs::write(root.join("libs/dep/lib.txt"), "two\n").unwrap();
        writer.discard_changes(&[changed.relative], &[]).unwrap();
        assert_eq!(child.head().unwrap().target(), Some(base));
        assert_eq!(fs::read_to_string(root.join("libs/dep/lib.txt")).unwrap(), "one\n");
        assert!(GitSnapshot::load(&root).unwrap().changed_files.is_empty());
    }
}
