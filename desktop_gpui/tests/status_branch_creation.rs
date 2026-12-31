//! Native status action's exact Git writer, exercised in disposable worktrees.
#[path = "../src/status_branch_creation.rs"]
mod action;

use action::{create_local_branch, valid_new_branch, DEFAULT_SWITCH_AFTER_CREATE};
use alera_core::git_cli::git_in_dir;
use git2::{Oid, Repository, Signature};
use std::{fs, path::PathBuf};
use tempfile::TempDir;

struct Fixture {
    _tmp: TempDir,
    root: PathBuf,
    repo: Repository,
    head: Oid,
}

fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(temp.path()).unwrap();
    let repo = Repository::init(&root).unwrap();
    repo.set_head("refs/heads/main").unwrap();
    fs::write(root.join("tracked.txt"), "initial\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(std::path::Path::new("tracked.txt")).unwrap();
    index.write().unwrap();
    let oid = index.write_tree().unwrap();
    let person = Signature::now("Branch fixture", "branch@example.test").unwrap();
    let head = repo
        .commit(
            Some("HEAD"),
            &person,
            &person,
            "initial",
            &repo.find_tree(oid).unwrap(),
            &[],
        )
        .unwrap();
    Fixture {
        _tmp: temp,
        root,
        repo,
        head,
    }
}

#[test]
fn default_creates_and_switches_at_the_same_commit_without_upstream() {
    let f = fixture();
    assert!(DEFAULT_SWITCH_AFTER_CREATE);
    assert_eq!(
        create_local_branch(
            &f.root,
            "main",
            "feat/from-status",
            DEFAULT_SWITCH_AFTER_CREATE
        )
        .unwrap(),
        "Created and switched to local branch feat/from-status"
    );
    assert_eq!(
        f.repo.head().unwrap().shorthand().unwrap(),
        "feat/from-status"
    );
    assert_eq!(f.repo.head().unwrap().target(), Some(f.head));
    assert_eq!(f.repo.refname_to_id("refs/heads/main").unwrap(), f.head);
    assert!(f
        .repo
        .find_branch("feat/from-status", git2::BranchType::Local)
        .unwrap()
        .upstream()
        .is_err());
    assert_eq!(
        fs::read_to_string(f.root.join("tracked.txt")).unwrap(),
        "initial\n"
    );
}

#[test]
fn unchecked_leaves_branch_unsaved_disk_changes_and_index_untouched() {
    let f = fixture();
    fs::write(f.root.join("tracked.txt"), "modified\n").unwrap();
    fs::write(f.root.join("untracked.txt"), "new\n").unwrap();
    let original_index = fs::read(f.repo.path().join("index")).unwrap();
    create_local_branch(&f.root, "main", "without-switch", false).unwrap();
    assert_eq!(f.repo.head().unwrap().shorthand().unwrap(), "main");
    assert_eq!(
        f.repo.refname_to_id("refs/heads/without-switch").unwrap(),
        f.head
    );
    assert_eq!(
        fs::read_to_string(f.root.join("tracked.txt")).unwrap(),
        "modified\n"
    );
    assert_eq!(
        fs::read_to_string(f.root.join("untracked.txt")).unwrap(),
        "new\n"
    );
    assert_eq!(
        fs::read(f.repo.path().join("index")).unwrap(),
        original_index
    );
}

#[test]
fn invalid_existing_or_stale_target_is_not_overwritten_or_switched() {
    let f = fixture();
    for name in ["", "a b", "-unsafe", "HEAD", "bad.lock", "a..b"] {
        assert!(!valid_new_branch(name), "{name}");
        assert!(create_local_branch(&f.root, "main", name, true).is_err());
    }
    assert!(create_local_branch(&f.root, "main", "main", true).is_err());
    assert!(create_local_branch(&f.root, "stale", "never-created", true).is_err());
    assert!(f.repo.find_reference("refs/heads/never-created").is_err());
    assert_eq!(f.repo.head().unwrap().shorthand().unwrap(), "main");
    assert_eq!(f.repo.refname_to_id("refs/heads/main").unwrap(), f.head);
}

#[test]
fn switch_refuses_dirty_worktree_without_creating_or_altering_anything() {
    let f = fixture();
    fs::write(f.root.join("tracked.txt"), "dirty\n").unwrap();
    let error = create_local_branch(&f.root, "main", "blocked", true).unwrap_err();
    assert!(error.contains("before switching"), "{error}");
    assert_eq!(f.repo.head().unwrap().shorthand().unwrap(), "main");
    assert!(f.repo.find_reference("refs/heads/blocked").is_err());
    assert_eq!(
        fs::read_to_string(f.root.join("tracked.txt")).unwrap(),
        "dirty\n"
    );
}

#[test]
fn linked_worktree_changes_only_its_checkout_not_the_primary_one() {
    let f = fixture();
    let outside = tempfile::tempdir().unwrap();
    let linked = outside.path().join("linked");
    git_in_dir(
        &f.root,
        &[
            "worktree",
            "add",
            "-b",
            "linked-base",
            linked.to_str().unwrap(),
        ],
    )
    .unwrap();
    let linked = dunce::canonicalize(&linked).unwrap();
    create_local_branch(&linked, "linked-base", "linked-child", true).unwrap();
    assert_eq!(
        Repository::open(&linked)
            .unwrap()
            .head()
            .unwrap()
            .shorthand()
            .unwrap(),
        "linked-child"
    );
    assert_eq!(f.repo.head().unwrap().shorthand().unwrap(), "main");
}

#[test]
fn actual_status_picker_only_opens_this_form_in_status_switch_mode() {
    let status_bar = include_str!("../src/native_status_bar.rs");
    let footer = include_str!("../src/native_git_graph_center_ui.rs");
    let form = include_str!("../src/native_status_branch_create_ui.rs");
    assert!(status_bar.contains(
        ".update(cx, |view, cx| view.render_status_branch_popover(window, cx))"
    ));
    assert!(footer.contains(".when(mode == GitGraphBranchPickerMode::StatusSwitch, |panel| {\n                panel.child(self.render_status_create_branch_action("));
    assert!(form.contains("Checkbox::new(\"status-create-branch-switch\")"));
    assert!(form.contains("Cell::new(mutation::DEFAULT_SWITCH_AFTER_CREATE)"));
    assert!(form.contains("mutation::create_local_branch(&root, &base, &name, switch_after)"));
}
