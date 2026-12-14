use super::*;

fn fixture() -> (tempfile::TempDir, Repository, WorkspaceFileRoot) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    repo.config()
        .unwrap()
        .set_bool("core.filemode", false)
        .unwrap();
    fs::write(dir.path().join("a.txt"), "first\nold1\nold2\nkeep\nold3").unwrap();
    fs::write(dir.path().join("other.txt"), "other\n").unwrap();
    let mut index = repo.index().unwrap();
    for name in ["a.txt", "other.txt"] {
        index.add_path(Path::new(name)).unwrap();
    }
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
        .unwrap();
    drop(tree);
    fs::write(dir.path().join("other.txt"), "other staged\n").unwrap();
    index.add_path(Path::new("other.txt")).unwrap();
    index.write().unwrap();
    fs::write(dir.path().join("a.txt"), "first\nnew1\nnew2\nkeep\nnew3").unwrap();
    let root = open_workspace_file_root(dir.path().to_str().unwrap()).unwrap();
    (dir, repo, root)
}
fn selection(
    repo: &Repository,
    area: Area,
    line: usize,
    evidence: &str,
    single: Option<usize>,
) -> Selection {
    let wire_area = match area {
        Area::Unstaged => MobileGitDiffArea::Unstaged,
        Area::Staged => MobileGitDiffArea::Staged,
    };
    let result = workspace_git_patch_in_repository(repo, "a.txt", false, Some(wire_area)).unwrap();
    Selection {
        workspace_id: "fixture".into(),
        relative_path: "a.txt".into(),
        area,
        full_context: false,
        patch_sha256: digest(result["patch"].as_str().unwrap().as_bytes()),
        anchor: Anchor {
            side: Side::Before,
            line,
            text: evidence.into(),
        },
        line_index: single,
    }
}
fn indexed(repo: &Repository, path: &str) -> Vec<u8> {
    let mut index = repo.index().unwrap();
    index.read(true).unwrap();
    repo.find_blob(index.get_path(Path::new(path), 0).unwrap().id)
        .unwrap()
        .content()
        .to_vec()
}

#[test]
fn partial_stage_block_and_line_preserve_other_index_and_worktree() {
    let (dir, repo, root) = fixture();
    let whole = selection(&repo, Area::Unstaged, 2, "-old1", None);
    let review = prepare(&root, &repo, &whole, 7, "instance").unwrap();
    assert_eq!(review.candidate, b"first\nnew1\nnew2\nkeep\nold3");
    assert_eq!(indexed(&repo, "a.txt"), b"first\nold1\nold2\nkeep\nold3");
    assert_eq!(review.block.choices().unwrap().len(), 2);
    let single = selection(&repo, Area::Unstaged, 2, "-old1", Some(1));
    let reviewed = prepare(&root, &repo, &single, 7, "instance").unwrap();
    assert_eq!(reviewed.candidate, b"first\nold1\nnew2\nkeep\nold3");
    apply(&root, &repo, &single, 7, "instance", &reviewed.token).unwrap();
    assert_eq!(indexed(&repo, "a.txt"), reviewed.candidate);
    assert_eq!(indexed(&repo, "other.txt"), b"other staged\n");
    assert_eq!(
        fs::read(dir.path().join("a.txt")).unwrap(),
        b"first\nnew1\nnew2\nkeep\nnew3"
    );
    assert!(!repo.path().join("index.lock").exists());
    let eof = selection(&repo, Area::Unstaged, 5, "-old3", None);
    let reviewed = prepare(&root, &repo, &eof, 7, "instance").unwrap();
    apply(&root, &repo, &eof, 7, "instance", &reviewed.token).unwrap();
    assert_eq!(indexed(&repo, "a.txt"), b"first\nold1\nnew2\nkeep\nnew3");
    let undo = selection(&repo, Area::Staged, 3, "-old2", None);
    let reviewed = prepare(&root, &repo, &undo, 7, "instance").unwrap();
    apply(&root, &repo, &undo, 7, "instance", &reviewed.token).unwrap();
    assert_eq!(indexed(&repo, "a.txt"), b"first\nold1\nold2\nkeep\nnew3");
    assert_eq!(indexed(&repo, "other.txt"), b"other staged\n");
    assert_eq!(
        fs::read(dir.path().join("a.txt")).unwrap(),
        b"first\nnew1\nnew2\nkeep\nnew3"
    );
}

#[test]
fn partial_stage_conflicts_and_review_owner_leave_index_untouched() {
    let (dir, repo, root) = fixture();
    let chosen = selection(&repo, Area::Unstaged, 2, "-old1", None);
    let reviewed = prepare(&root, &repo, &chosen, 7, "instance").unwrap();
    let original = index_bytes(&repo.path().join("index")).unwrap();
    assert!(apply(&root, &repo, &chosen, 8, "instance", &reviewed.token).is_err());
    assert!(apply(&root, &repo, &chosen, 7, "other-instance", &reviewed.token).is_err());
    let lock = repo.path().join("index.lock");
    fs::write(&lock, "other writer").unwrap();
    assert!(apply(&root, &repo, &chosen, 7, "instance", &reviewed.token).is_err());
    assert_eq!(fs::read_to_string(&lock).unwrap(), "other writer");
    fs::remove_file(&lock).unwrap();
    fs::write(dir.path().join("a.txt"), "different\n").unwrap();
    assert!(apply(&root, &repo, &chosen, 7, "instance", &reviewed.token).is_err());
    assert_eq!(index_bytes(&repo.path().join("index")).unwrap(), original);
    assert!(!lock.exists());
    fs::write(dir.path().join("a.txt"), "first\nnew1\nnew2\nkeep\nnew3").unwrap();
    fs::write(dir.path().join("other.txt"), "other newer\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("other.txt")).unwrap();
    index.write().unwrap();
    assert!(apply(&root, &repo, &chosen, 7, "instance", &reviewed.token).is_err());
    assert_eq!(indexed(&repo, "other.txt"), b"other newer\n");
    assert_eq!(indexed(&repo, "a.txt"), b"first\nold1\nold2\nkeep\nold3");
    let mut wrong = chosen.clone();
    wrong.anchor.text = "-invented".into();
    assert!(prepare(&root, &repo, &wrong, 7, "instance").is_err());
    wrong = chosen;
    wrong.line_index = Some(9);
    assert!(prepare(&root, &repo, &wrong, 7, "instance").is_err());
}

#[test]
fn partial_stage_literal_add_delete_and_unequal_groups() {
    let hunk = Hunk {
        old_start: 0,
        new_start: 0,
        old: vec![
            b"head\r\n".to_vec(),
            b"old\r\n".to_vec(),
            b"tail\n".to_vec(),
        ],
        new: vec![
            b"head\r\n".to_vec(),
            b"one\r\n".to_vec(),
            b"two\r\n".to_vec(),
            b"tail\n".to_vec(),
        ],
        blocks: vec![],
    };
    let block = Block {
        old_start: 1,
        new_start: 1,
        old: vec![b"old\r\n".to_vec()],
        new: vec![b"one\r\n".to_vec(), b"two\r\n".to_vec()],
    };
    assert!(block.choices().unwrap().is_empty());
    assert!(candidate(&hunk, &block, Area::Unstaged, Some(0)).is_err());
    assert_eq!(
        candidate(&hunk, &block, Area::Unstaged, None).unwrap(),
        hunk.new.concat()
    );
    assert_eq!(
        candidate(&hunk, &block, Area::Staged, None).unwrap(),
        hunk.old.concat()
    );
    let insertion = Block {
        old_start: 1,
        new_start: 1,
        old: vec![],
        new: vec![b"one\r\n".to_vec(), b"two\r\n".to_vec()],
    };
    assert_eq!(
        candidate(&hunk, &insertion, Area::Unstaged, Some(1)).unwrap(),
        b"head\r\ntwo\r\nold\r\ntail\n"
    );
    assert_eq!(
        candidate(&hunk, &insertion, Area::Staged, Some(1)).unwrap(),
        b"head\r\none\r\ntail\n"
    );
}
