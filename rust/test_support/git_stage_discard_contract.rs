use git2::{Index, Repository, Signature};
use std::fs;
use std::path::{Path, PathBuf};

pub const MODIFIED_PATH: &str = "space and 中文.txt";
pub const DELETED_PATH: &str = "delete-me.txt";
pub const NEW_PATH: &str = "new space 中文.txt";
pub const IGNORED_PATH: &str = "not-staged.ignored";
pub const INDEXED_BYTES: &[u8] = b"indexed\r\n";
pub const LATER_BYTES: &[u8] = b"later worktree edit\r\n";
pub const NEW_BYTES: &[u8] = b"new file\r\n";

pub struct Fixture {
    pub _directory: tempfile::TempDir,
    pub root: PathBuf,
    pub repo: Repository,
}

pub fn stage_fixture() -> Fixture {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().to_path_buf();
    let repo = Repository::init(&root).unwrap();
    configure(&repo);
    fs::write(root.join(".gitignore"), "*.ignored\n").unwrap();
    fs::write(root.join(MODIFIED_PATH), b"base\r\n").unwrap();
    fs::write(root.join(DELETED_PATH), b"delete this tracked file\r\n").unwrap();
    commit_paths(&repo, &[".gitignore", MODIFIED_PATH, DELETED_PATH]);

    fs::write(root.join(MODIFIED_PATH), INDEXED_BYTES).unwrap();
    fs::remove_file(root.join(DELETED_PATH)).unwrap();
    fs::write(root.join(NEW_PATH), NEW_BYTES).unwrap();
    fs::write(root.join(IGNORED_PATH), b"ignored user data\r\n").unwrap();

    Fixture {
        _directory: directory,
        root,
        repo,
    }
}

pub fn stage_paths() -> Vec<&'static str> {
    vec![MODIFIED_PATH, DELETED_PATH, NEW_PATH]
}

pub fn run_stage_unstage_batch_contract(mut mutate: impl FnMut(&Path, &[String], bool)) {
    let fixture = stage_fixture();
    let paths = stage_paths()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    mutate(&fixture.root, &paths, true);
    assert_staged(&fixture);

    add_later_worktree_edit(&fixture);
    mutate(&fixture.root, &paths, false);
    assert_unstaged(&fixture);
}

pub fn run_stage_unstage_single_contract(mut mutate: impl FnMut(&Path, &str, bool)) {
    let fixture = stage_fixture();
    for path in stage_paths() {
        mutate(&fixture.root, path, true);
    }
    assert_staged(&fixture);

    add_later_worktree_edit(&fixture);
    for path in stage_paths() {
        mutate(&fixture.root, path, false);
    }
    assert_unstaged(&fixture);
}

pub fn run_unborn_stage_unstage_contract(mut mutate: impl FnMut(&Path, &str, bool)) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().to_path_buf();
    let repo = Repository::init(&root).unwrap();
    configure(&repo);
    fs::write(root.join(".gitignore"), "*.ignored\n").unwrap();
    fs::write(root.join(NEW_PATH), NEW_BYTES).unwrap();
    fs::write(root.join(IGNORED_PATH), b"ignored user data\r\n").unwrap();
    let fixture = Fixture {
        _directory: directory,
        root,
        repo,
    };

    mutate(&fixture.root, NEW_PATH, true);
    assert_eq!(
        indexed_bytes(&fixture.repo, NEW_PATH),
        Some(NEW_BYTES.to_vec())
    );
    assert_eq!(indexed_bytes(&fixture.repo, IGNORED_PATH), None);
    mutate(&fixture.root, NEW_PATH, false);
    assert_index_matches_unborn(&fixture.repo);
    assert_eq!(fs::read(fixture.root.join(NEW_PATH)).unwrap(), NEW_BYTES);
    assert_eq!(
        fs::read(fixture.root.join(IGNORED_PATH)).unwrap(),
        b"ignored user data\r\n"
    );
}

pub fn assert_staged(fixture: &Fixture) {
    assert_eq!(
        indexed_bytes(&fixture.repo, MODIFIED_PATH),
        Some(INDEXED_BYTES.to_vec())
    );
    assert_eq!(indexed_bytes(&fixture.repo, DELETED_PATH), None);
    assert_eq!(
        indexed_bytes(&fixture.repo, NEW_PATH),
        Some(NEW_BYTES.to_vec())
    );
    assert_eq!(indexed_bytes(&fixture.repo, IGNORED_PATH), None);
    assert_eq!(
        fs::read(fixture.root.join(MODIFIED_PATH)).unwrap(),
        INDEXED_BYTES
    );
    assert!(!fixture.root.join(DELETED_PATH).exists());
    assert_eq!(fs::read(fixture.root.join(NEW_PATH)).unwrap(), NEW_BYTES);
    assert_eq!(
        fs::read(fixture.root.join(IGNORED_PATH)).unwrap(),
        b"ignored user data\r\n"
    );
}

pub fn add_later_worktree_edit(fixture: &Fixture) {
    fs::write(fixture.root.join(MODIFIED_PATH), LATER_BYTES).unwrap();
}

pub fn assert_unstaged(fixture: &Fixture) {
    assert_index_matches_head(&fixture.repo);
    assert_eq!(
        fs::read(fixture.root.join(MODIFIED_PATH)).unwrap(),
        LATER_BYTES
    );
    assert!(!fixture.root.join(DELETED_PATH).exists());
    assert_eq!(fs::read(fixture.root.join(NEW_PATH)).unwrap(), NEW_BYTES);
    assert_eq!(
        fs::read(fixture.root.join(IGNORED_PATH)).unwrap(),
        b"ignored user data\r\n"
    );
}

pub const DISCARD_PATH: &str = "discard space 中文.txt";
pub const STAGED_BYTES: &[u8] = b"staged version\r\n";
pub const UNSTAGED_BYTES: &[u8] = b"working-only version\r\n";

pub fn discard_fixture() -> Fixture {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().to_path_buf();
    let repo = Repository::init(&root).unwrap();
    configure(&repo);
    fs::write(root.join(DISCARD_PATH), b"base\r\n").unwrap();
    fs::write(root.join("untouched.txt"), b"unselected\r\n").unwrap();
    commit_paths(&repo, &[DISCARD_PATH, "untouched.txt"]);

    fs::write(root.join(DISCARD_PATH), STAGED_BYTES).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(DISCARD_PATH)).unwrap();
    index.write().unwrap();
    drop(index);
    fs::write(root.join(DISCARD_PATH), UNSTAGED_BYTES).unwrap();
    fs::write(root.join("keep-untracked.txt"), b"untracked sentinel\n").unwrap();

    Fixture {
        _directory: directory,
        root,
        repo,
    }
}

pub fn assert_discarded_from_index(fixture: &Fixture) {
    assert_eq!(
        indexed_bytes(&fixture.repo, DISCARD_PATH),
        Some(STAGED_BYTES.to_vec())
    );
    assert_eq!(
        fs::read(fixture.root.join(DISCARD_PATH)).unwrap(),
        STAGED_BYTES
    );
    assert_eq!(
        fs::read(fixture.root.join("untouched.txt")).unwrap(),
        b"unselected\r\n"
    );
    assert_eq!(
        fs::read(fixture.root.join("keep-untracked.txt")).unwrap(),
        b"untracked sentinel\n"
    );
}

pub fn run_tracked_discard_contract(mut discard: impl FnMut(&Path, &str)) {
    let fixture = discard_fixture();
    discard(&fixture.root, DISCARD_PATH);
    assert_discarded_from_index(&fixture);
}

/// A rename is a removal plus an addition: both ends are selected.
pub fn run_rename_contract(mut mutate: impl FnMut(&Path, &[String], bool)) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().to_path_buf();
    let repo = Repository::init(&root).unwrap();
    configure(&repo);
    fs::write(root.join("old name.txt"), b"renamed contents\n").unwrap();
    commit_paths(&repo, &["old name.txt"]);
    fs::rename(root.join("old name.txt"), root.join("new name.txt")).unwrap();
    let paths = ["old name.txt".to_owned(), "new name.txt".to_owned()];

    mutate(&root, &paths, true);
    assert_eq!(indexed_bytes(&repo, "old name.txt"), None);
    assert_eq!(
        indexed_bytes(&repo, "new name.txt"),
        Some(b"renamed contents\n".to_vec())
    );
    mutate(&root, &paths, false);
    assert_index_matches_head(&repo);
    assert!(!root.join("old name.txt").exists());
    assert_eq!(
        fs::read(root.join("new name.txt")).unwrap(),
        b"renamed contents\n"
    );
}

/// The index gets LF, the working file keeps its CRLF bytes.
pub fn run_autocrlf_contract(mut mutate: impl FnMut(&Path, &str, bool)) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().to_path_buf();
    let repo = Repository::init(&root).unwrap();
    configure(&repo);
    fs::write(root.join("eol.txt"), b"base\n").unwrap();
    commit_paths(&repo, &["eol.txt"]);
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", true)
        .unwrap();
    fs::write(root.join("eol.txt"), b"edited\r\n").unwrap();

    mutate(&root, "eol.txt", true);
    assert_eq!(indexed_bytes(&repo, "eol.txt"), Some(b"edited\n".to_vec()));
    mutate(&root, "eol.txt", false);
    assert_index_matches_head(&repo);
    assert_eq!(fs::read(root.join("eol.txt")).unwrap(), b"edited\r\n");
}

/// A staged submodule commit returns to the one of HEAD.
pub fn run_submodule_unstage_contract(mut unstage: impl FnMut(&Path, &str)) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().to_path_buf();
    let repo = Repository::init(&root).unwrap();
    configure(&repo);
    fs::write(root.join("file.txt"), b"base\n").unwrap();
    commit_paths(&repo, &["file.txt"]);
    let old = repo.head().unwrap().target().unwrap();
    fs::create_dir(root.join("dep")).unwrap();
    set_gitlink(&repo, "dep", old);
    commit_index(&repo);
    let new = repo.head().unwrap().target().unwrap();
    set_gitlink(&repo, "dep", new);

    unstage(&root, "dep");
    assert_index_matches_head(&repo);
    assert!(root.join("dep").is_dir());
}

/// Unstaging a conflicted path is refused and changes nothing.
// Only the requests of a phone run this one.
#[allow(dead_code)]
pub fn run_conflict_unstage_contract(mut unstage: impl FnMut(&Path, &str) -> bool) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().to_path_buf();
    let repo = Repository::init(&root).unwrap();
    configure(&repo);
    fs::write(root.join("conflict.txt"), b"base\n").unwrap();
    commit_paths(&repo, &["conflict.txt"]);
    let base = repo.head().unwrap().peel_to_commit().unwrap();
    let author = Signature::now("Contract Test", "contract@example.invalid").unwrap();
    let mut builder = repo.treebuilder(Some(&base.tree().unwrap())).unwrap();
    builder
        .insert("conflict.txt", repo.blob(b"theirs\n").unwrap(), 0o100644)
        .unwrap();
    let tree = repo.find_tree(builder.write().unwrap()).unwrap();
    let theirs = repo
        .commit(None, &author, &author, "theirs", &tree, &[&base])
        .unwrap();
    fs::write(root.join("conflict.txt"), b"ours\n").unwrap();
    commit_paths(&repo, &["conflict.txt"]);
    let theirs = repo.find_annotated_commit(theirs).unwrap();
    repo.merge(&[&theirs], None, None).unwrap();
    assert!(repo.index().unwrap().has_conflicts());
    let index = fs::read(repo.path().join("index")).unwrap();
    let worktree = fs::read(root.join("conflict.txt")).unwrap();

    assert!(!unstage(&root, "conflict.txt"), "a conflict was unstaged");
    assert_eq!(fs::read(repo.path().join("index")).unwrap(), index);
    assert_eq!(fs::read(root.join("conflict.txt")).unwrap(), worktree);
}

fn set_gitlink(repo: &Repository, path: &str, target: git2::Oid) {
    let mut index = repo.index().unwrap();
    index
        .add(&git2::IndexEntry {
            ctime: git2::IndexTime::new(0, 0),
            mtime: git2::IndexTime::new(0, 0),
            dev: 0,
            ino: 0,
            mode: 0o160000,
            uid: 0,
            gid: 0,
            file_size: 0,
            id: target,
            flags: path.len() as u16,
            flags_extended: 0,
            path: path.as_bytes().to_vec(),
        })
        .unwrap();
    index.write().unwrap();
}

fn configure(repo: &Repository) {
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    repo.config()
        .unwrap()
        .set_bool("core.filemode", false)
        .unwrap();
    repo.config()
        .unwrap()
        .set_str("user.name", "Contract Test")
        .unwrap();
    repo.config()
        .unwrap()
        .set_str("user.email", "contract@example.invalid")
        .unwrap();
}

fn commit_paths(repo: &Repository, paths: &[&str]) {
    let mut index: Index = repo.index().unwrap();
    for path in paths {
        index.add_path(Path::new(path)).unwrap();
    }
    index.write().unwrap();
    commit_index(repo);
}

fn commit_index(repo: &Repository) {
    let mut index = repo.index().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let author = Signature::now("Contract Test", "contract@example.invalid").unwrap();
    let parent = repo.head().ok().map(|head| head.peel_to_commit().unwrap());
    let parents = parent.iter().collect::<Vec<_>>();
    repo.commit(
        Some("HEAD"),
        &author,
        &author,
        "contract commit",
        &tree,
        &parents,
    )
    .unwrap();
}

fn indexed_bytes(repo: &Repository, path: &str) -> Option<Vec<u8>> {
    let mut index = repo.index().ok()?;
    index.read(true).ok()?;
    let entry = index.get_path(Path::new(path), 0)?;
    repo.find_blob(entry.id)
        .ok()
        .map(|blob| blob.content().to_vec())
}

fn assert_index_matches_head(repo: &Repository) {
    let head = repo.head().unwrap().peel_to_tree().unwrap();
    let mut index = repo.index().unwrap();
    index.read(true).unwrap();
    assert_eq!(index.write_tree().unwrap(), head.id());
}

fn assert_index_matches_unborn(repo: &Repository) {
    let mut index = repo.index().unwrap();
    index.read(true).unwrap();
    assert!(index.is_empty());
}
