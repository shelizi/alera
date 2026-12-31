use super::*;
use git2::{build::CheckoutBuilder, Signature};
use std::{
    fs,
    path::Path,
};
#[cfg(windows)]
use std::path::PathBuf;
use tempfile::TempDir;

const LINK_TARGET: &str = "child/marker.txt";
const SUBMODULE_MARKER: &str = "keep this submodule checkout\n";

fn signature() -> Signature<'static> {
    Signature::now("Test User", "test@example.com").unwrap()
}

fn make_base_repo() -> (TempDir, Repository, Oid) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let mut config = repo.config().unwrap();
    config.set_str("user.name", "Test User").unwrap();
    config.set_str("user.email", "test@example.com").unwrap();
    config.set_bool("core.autocrlf", false).unwrap();
    config.set_bool("core.symlinks", false).unwrap();
    drop(config);

    fs::write(dir.path().join("base.txt"), "base\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("base.txt")).unwrap();
    index.write().unwrap();
    let tree_id = index.write_tree().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    let base = repo
        .commit(Some("HEAD"), &signature(), &signature(), "base", &tree, &[])
        .unwrap();
    drop(tree);
    let parent = repo.find_commit(base).unwrap();
    repo.branch("integration", &parent, true).unwrap();
    drop(parent);
    repo.set_head("refs/heads/integration").unwrap();
    repo.checkout_head(Some(CheckoutBuilder::new().force()))
        .unwrap();
    (dir, repo, base)
}

#[test]
fn clean_checkout_reports_pending_paths_and_omitted_count() {
    let (_dir, repo, _) = make_base_repo();
    let root = repo.workdir().unwrap();
    fs::write(root.join("base.txt"), "modified base\n").unwrap();
    for index in 0..7 {
        fs::write(root.join(format!("untracked-{index}.txt")), "pending\n").unwrap();
    }

    let error = clean_checkout(&repo).unwrap_err();
    assert!(
        error.contains("base.txt"),
        "missing modified path: {error}"
    );
    assert!(
        error.contains("untracked-0.txt"),
        "missing first path: {error}"
    );
    assert!(
        error.contains("untracked-3.txt"),
        "missing fifth path: {error}"
    );
    assert!(
        !error.contains("untracked-4.txt"),
        "path list was not capped: {error}"
    );
    assert!(error.contains("and 3 more"), "missing omitted count: {error}");
}

fn make_submodule_repo() -> (TempDir, Oid) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let mut config = repo.config().unwrap();
    config.set_str("user.name", "Test User").unwrap();
    config.set_str("user.email", "test@example.com").unwrap();
    drop(config);
    fs::write(dir.path().join("marker.txt"), SUBMODULE_MARKER).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("marker.txt")).unwrap();
    index.write().unwrap();
    let tree_id = index.write_tree().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    let commit = repo
        .commit(
            Some("HEAD"),
            &signature(),
            &signature(),
            "submodule base",
            &tree,
            &[],
        )
        .unwrap();
    (dir, commit)
}

fn make_special_head(repo: &Repository, base: Oid, child_commit: Oid) -> (Oid, Oid) {
    let parent = repo.find_commit(base).unwrap();
    let parent_tree = parent.tree().unwrap();
    let modules = repo
        .blob(b"[submodule \"child\"]\n\tpath = child\n\turl = https://example.invalid/child\n")
        .unwrap();
    let link = repo.blob(LINK_TARGET.as_bytes()).unwrap();
    let mut builder = repo.treebuilder(Some(&parent_tree)).unwrap();
    builder.insert(".gitmodules", modules, 0o100644).unwrap();
    builder.insert("link", link, 0o120000).unwrap();
    builder.insert("child", child_commit, 0o160000).unwrap();
    let tree_id = builder.write().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    let head = repo
        .commit(
            Some("refs/heads/integration"),
            &signature(),
            &signature(),
            "add special entries",
            &tree,
            &[&parent],
        )
        .unwrap();
    let mut index = repo.index().unwrap();
    index.read_tree(&tree).unwrap();
    index.write().unwrap();
    let root = repo.workdir().unwrap();
    fs::write(
        root.join(".gitmodules"),
        b"[submodule \"child\"]\n\tpath = child\n\turl = https://example.invalid/child\n",
    )
    .unwrap();
    fs::write(root.join("link"), LINK_TARGET).unwrap();
    (head, link)
}

fn special_repo(with_submodule_checkout: bool) -> (TempDir, Repository, Oid, Oid, Oid) {
    let (dir, repo, base) = make_base_repo();
    let (submodule_dir, submodule_commit) = make_submodule_repo();
    let (head, link) = make_special_head(&repo, base, submodule_commit);
    if with_submodule_checkout {
        let path = dir.path().join("child");
        if path.exists() {
            fs::remove_dir(&path).unwrap();
        }
        fs::rename(submodule_dir.path(), path).unwrap();
    }
    (dir, repo, head, submodule_commit, link)
}

fn create_branch_with_file(repo: &Repository, branch: &str, parent_id: Oid) -> Oid {
    let parent = repo.find_commit(parent_id).unwrap();
    repo.branch(branch, &parent, true).unwrap();
    let blob = repo.blob(b"ordinary change\n").unwrap();
    let parent_tree = parent.tree().unwrap();
    let mut builder = repo.treebuilder(Some(&parent_tree)).unwrap();
    builder.insert("ordinary.txt", blob, 0o100644).unwrap();
    let tree_id = builder.write().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    repo.commit(
        Some(&format!("refs/heads/{branch}")),
        &signature(),
        &signature(),
        "ordinary change",
        &tree,
        &[&parent],
    )
    .unwrap()
}

fn create_branch_with_entry(
    repo: &Repository,
    branch: &str,
    parent_id: Oid,
    path: &str,
    oid: Oid,
    mode: i32,
) -> Oid {
    let parent = repo.find_commit(parent_id).unwrap();
    repo.branch(branch, &parent, true).unwrap();
    let parent_tree = parent.tree().unwrap();
    let mut builder = repo.treebuilder(Some(&parent_tree)).unwrap();
    builder.insert(path, oid, mode).unwrap();
    let tree_id = builder.write().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    repo.commit(
        Some(&format!("refs/heads/{branch}")),
        &signature(),
        &signature(),
        "change special entry",
        &tree,
        &[&parent],
    )
    .unwrap()
}

#[cfg(windows)]
fn create_branch_with_nested_file(
    repo: &Repository,
    branch: &str,
    parent_id: Oid,
    directory: &str,
    file: &str,
) -> Oid {
    let parent = repo.find_commit(parent_id).unwrap();
    repo.branch(branch, &parent, true).unwrap();
    let blob = repo.blob(b"merge write through link\n").unwrap();
    let mut child = repo.treebuilder(None).unwrap();
    child.insert(file, blob, 0o100644).unwrap();
    let child_tree = child.write().unwrap();
    let parent_tree = parent.tree().unwrap();
    let mut builder = repo.treebuilder(Some(&parent_tree)).unwrap();
    builder.insert(directory, child_tree, 0o040000).unwrap();
    let tree_id = builder.write().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    repo.commit(
        Some(&format!("refs/heads/{branch}")),
        &signature(),
        &signature(),
        "add nested file",
        &tree,
        &[&parent],
    )
    .unwrap()
}

#[cfg(windows)]
fn commit_gitignore(repo: &Repository, text: &str) {
    let root = repo.workdir().unwrap();
    fs::write(root.join(".gitignore"), text).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(".gitignore")).unwrap();
    index.write().unwrap();
    let tree_id = index.write_tree().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    repo.commit(
        Some("HEAD"),
        &signature(),
        &signature(),
        "ignore junction",
        &tree,
        &[&parent],
    )
    .unwrap();
}

#[cfg(windows)]
struct DirectoryLinkGuard(PathBuf);

#[cfg(windows)]
impl Drop for DirectoryLinkGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

#[cfg(windows)]
fn create_junction(link: &Path, target: &Path) -> DirectoryLinkGuard {
    let output = alera_core::child_process::windowless_command("cmd.exe")
        .args(["/D", "/C", "mklink", "/J"])
        // `mklink` reads a forward slash as a switch, and git2 writes them.
        .arg(link.components().collect::<PathBuf>())
        .arg(target)
        .output()
        .expect("create junction");
    assert!(
        output.status.success(),
        "junction setup failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    DirectoryLinkGuard(link.to_path_buf())
}

fn commit_integration_file(repo: &Repository) -> Oid {
    let root = repo.workdir().unwrap();
    fs::write(root.join("integration.txt"), "integration change\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("integration.txt")).unwrap();
    index.write().unwrap();
    let tree_id = index.write_tree().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    repo.commit(
        Some("HEAD"),
        &signature(),
        &signature(),
        "integration change",
        &tree,
        &[&parent],
    )
    .unwrap()
}

fn integration_tip(repo: &Repository) -> Oid {
    repo.find_branch("integration", git2::BranchType::Local)
        .unwrap()
        .get()
        .target()
        .unwrap()
}

fn assert_special_checkout(repo: &Repository, child_commit: Oid) {
    let root = repo.workdir().unwrap();
    assert_eq!(fs::read_to_string(root.join("link")).unwrap(), LINK_TARGET);
    let submodule = Repository::open(root.join("child")).unwrap();
    assert_eq!(submodule.head().unwrap().target(), Some(child_commit));
    assert_eq!(
        fs::read_to_string(root.join("child/marker.txt")).unwrap(),
        SUBMODULE_MARKER
    );
}

fn worktree_snapshot(repo: &Repository) -> Vec<(&'static str, Vec<u8>)> {
    let root = repo.workdir().unwrap();
    [
        ".gitmodules",
        "base.txt",
        "link",
        "integration.txt",
        "child/marker.txt",
    ]
    .into_iter()
    .filter_map(|path| fs::read(root.join(path)).ok().map(|bytes| (path, bytes)))
    .collect()
}

#[test]
fn clean_merge_preserves_unmodified_submodule_and_symlink_checkouts() {
    let (_dir, repo, head, child_commit, link) = special_repo(true);
    let source = create_branch_with_file(&repo, "feature/ordinary", head);
    let result = merge_checked(
        repo.workdir().unwrap().to_str().unwrap(),
        "feature/ordinary",
        "integration",
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    assert!(matches!(
        result,
        MergeRun::Merged {
            fast_forward: true,
            ..
        }
    ));
    assert_eq!(integration_tip(&repo), source);
    assert_special_checkout(&repo, child_commit);
    let tree = repo.head().unwrap().peel_to_tree().unwrap();
    let child = tree.get_path(Path::new("child")).unwrap();
    let symlink = tree.get_path(Path::new("link")).unwrap();
    assert_eq!((child.filemode(), child.id()), (0o160000, child_commit));
    assert_eq!((symlink.filemode(), symlink.id()), (0o120000, link));
}

#[test]
fn clean_merge_keeps_an_uninitialized_submodule_path_absent() {
    let (_dir, repo, head, child_commit, _) = special_repo(false);
    let child_path = repo.workdir().unwrap().join("child");
    assert!(!child_path.exists());
    let source = create_branch_with_file(&repo, "feature/ordinary", head);
    let result = merge_checked(
        repo.workdir().unwrap().to_str().unwrap(),
        "feature/ordinary",
        "integration",
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    assert!(matches!(
        result,
        MergeRun::Merged {
            fast_forward: true,
            ..
        }
    ));
    assert_eq!(integration_tip(&repo), source);
    assert!(!child_path.exists());
    let tree = repo.head().unwrap().peel_to_tree().unwrap();
    let child = tree.get_path(Path::new("child")).unwrap();
    assert_eq!((child.filemode(), child.id()), (0o160000, child_commit));
}

#[test]
fn merge_rejects_changed_special_entries_without_touching_the_worktree() {
    let (_dir, repo, head, child_commit, _) = special_repo(true);
    let new_link = repo.blob(b"child/other.txt").unwrap();
    create_branch_with_entry(
        &repo,
        "feature/link-change",
        head,
        "link",
        new_link,
        0o120000,
    );
    let new_child = Oid::from_bytes(&[0x42; 20]).unwrap();
    create_branch_with_entry(
        &repo,
        "feature/submodule-change",
        head,
        "child",
        new_child,
        0o160000,
    );
    commit_integration_file(&repo);
    let integration_before = integration_tip(&repo);
    let worktree_before = worktree_snapshot(&repo);

    for (branch, path) in [
        ("feature/link-change", "link"),
        ("feature/submodule-change", "child"),
    ] {
        let error = merge_checked(
            repo.workdir().unwrap().to_str().unwrap(),
            branch,
            "integration",
            Vec::new(),
            Vec::new(),
        )
        .err()
        .expect("a merge that changes a special Git entry must be rejected");
        assert!(error.contains(path), "missing changed path in: {error}");
        assert_eq!(integration_tip(&repo), integration_before);
        assert_eq!(worktree_snapshot(&repo), worktree_before);
        assert_special_checkout(&repo, child_commit);
    }
}

#[cfg(windows)]
#[test]
fn clean_merge_ignores_junction_and_preserves_its_target() {
    let (_dir, repo, _) = make_base_repo();
    commit_gitignore(&repo, "build/\n");
    let target = tempfile::tempdir().unwrap();
    fs::write(target.path().join("marker.txt"), "outside content\n").unwrap();
    let _junction = create_junction(&repo.workdir().unwrap().join("build"), target.path());
    let head = repo.head().unwrap().peel_to_commit().unwrap().id();
    let source = create_branch_with_file(&repo, "feature/ordinary", head);

    let result = merge_checked(
        repo.workdir().unwrap().to_str().unwrap(),
        "feature/ordinary",
        "integration",
        Vec::new(),
        Vec::new(),
    )
    .unwrap();

    assert!(matches!(result, MergeRun::Merged { .. }));
    assert_eq!(integration_tip(&repo), source);
    assert_eq!(
        fs::read_to_string(target.path().join("marker.txt")).unwrap(),
        "outside content\n"
    );
}

#[cfg(windows)]
#[test]
fn clean_checkout_rejects_nonignored_junction_and_preserves_its_target() {
    let (_dir, repo, _) = make_base_repo();
    let target = tempfile::tempdir().unwrap();
    fs::write(target.path().join("marker.txt"), "outside content\n").unwrap();
    let _junction = create_junction(&repo.workdir().unwrap().join("visible-link"), target.path());

    let error = clean_checkout(&repo).unwrap_err();
    assert!(
        error.contains("visible-link"),
        "missing junction path: {error}"
    );
    assert_eq!(
        fs::read_to_string(target.path().join("marker.txt")).unwrap(),
        "outside content\n"
    );
}

#[cfg(windows)]
#[test]
fn merge_rejects_paths_that_would_write_through_a_junction() {
    let (_dir, repo, _) = make_base_repo();
    commit_gitignore(&repo, "build/\n");
    let target = tempfile::tempdir().unwrap();
    fs::write(target.path().join("marker.txt"), "outside content\n").unwrap();
    let _junction = create_junction(&repo.workdir().unwrap().join("build"), target.path());
    let head = repo.head().unwrap().peel_to_commit().unwrap().id();
    let source = create_branch_with_nested_file(
        &repo,
        "feature/through-link",
        head,
        "build",
        "marker.txt",
    );
    let integration_before = integration_tip(&repo);

    let error = merge_checked(
        repo.workdir().unwrap().to_str().unwrap(),
        "feature/through-link",
        "integration",
        Vec::new(),
        Vec::new(),
    )
    .unwrap_err();

    assert!(
        error.contains("build/marker.txt"),
        "missing merge path: {error}"
    );
    assert!(error.contains("build"), "missing junction path: {error}");
    assert_eq!(integration_tip(&repo), integration_before);
    assert_eq!(repo.find_commit(source).unwrap().id(), source);
    assert_eq!(
        fs::read_to_string(target.path().join("marker.txt")).unwrap(),
        "outside content\n"
    );
}
