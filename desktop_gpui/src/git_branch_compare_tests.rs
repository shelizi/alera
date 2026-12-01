//! Regression tests for immutable branch-tip and merge-base comparisons.

use super::*;
use git2::{Repository, Signature};

fn commit_file(repo: &Repository, root: &Path, path: &str, contents: &str, title: &str) {
    std::fs::write(root.join(path), contents).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(path)).unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    let author = Signature::now("Test", "test@example.invalid").unwrap();
    if let Some(parent) = &parent {
        repo.commit(Some("HEAD"), &author, &author, title, &tree, &[parent])
            .unwrap();
    } else {
        repo.commit(Some("HEAD"), &author, &author, title, &tree, &[])
            .unwrap();
    }
    index.write().unwrap();
}

#[test]
fn directional_comparison_only_reads_committed_tree_contents() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    commit_file(&repo, dir.path(), "shared.txt", "base\n", "base");
    let base = repo.head().unwrap().peel_to_commit().unwrap();
    let current_name = repo.head().unwrap().shorthand().unwrap().to_owned();
    repo.branch("topic", &base, false).unwrap();
    drop(base);
    commit_file(
        &repo,
        dir.path(),
        "shared.txt",
        "current\n",
        "current change",
    );
    let current_id = repo.head().unwrap().target().unwrap();
    repo.set_head("refs/heads/topic").unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    commit_file(&repo, dir.path(), "shared.txt", "topic\n", "topic change");
    let topic_id = repo.head().unwrap().target().unwrap();
    repo.set_head(&format!("refs/heads/{current_name}"))
        .unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    std::fs::write(dir.path().join("shared.txt"), "uncommitted secret\n").unwrap();
    let current_to_selected =
        compare_branch_files(dir.path(), "topic", CompareDirection::CurrentToSelected).unwrap();
    assert_eq!(current_to_selected.target_oid, topic_id.to_string());
    assert_eq!(current_to_selected.files.len(), 1);
    assert_eq!(current_to_selected.ahead, 1);
    assert_eq!(current_to_selected.behind, 1);
    assert!(diff_compared_file(dir.path(), &current_to_selected, 0)
        .unwrap()
        .contains("+topic"));
    assert!(!diff_compared_file(dir.path(), &current_to_selected, 0)
        .unwrap()
        .contains("uncommitted secret"));
    assert!(original_compared_file(dir.path(), &current_to_selected, 0)
        .unwrap()
        .contains("base\n"));
    let snap = open_compared_original_snapshot(dir.path(), &current_to_selected, 0).unwrap();
    assert_eq!(snap.content, "base\n");
    assert!(snap
        .revision_label
        .as_deref()
        .unwrap_or_default()
        .contains("MERGE BASE"));
    let mut originals = crate::git_original_tabs::GitOriginalTabs::default();
    originals.open(snap).unwrap();
    assert!(originals.active().unwrap().title().contains("MERGE BASE"));
    let selected_to_current =
        compare_branch_files(dir.path(), "topic", CompareDirection::SelectedToCurrent).unwrap();
    assert_eq!(selected_to_current.target_oid, current_id.to_string());
    assert!(diff_compared_file(dir.path(), &selected_to_current, 0)
        .unwrap()
        .contains("+current"));
    assert_eq!(repo.head().unwrap().target().unwrap(), current_id);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("shared.txt")).unwrap(),
        "uncommitted secret\n"
    );
}

#[test]
fn full_tip_comparison_reverses_additions_deletions_and_file_content() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    commit_file(&repo, dir.path(), "shared.txt", "base\n", "base");
    let base = repo.head().unwrap().peel_to_commit().unwrap();
    let current_name = repo.head().unwrap().shorthand().unwrap().to_owned();
    repo.branch("topic", &base, false).unwrap();
    drop(base);
    commit_file(&repo, dir.path(), "shared.txt", "current\n", "current");
    commit_file(
        &repo,
        dir.path(),
        "current-only.txt",
        "exclusive current\n",
        "current only",
    );
    let current_oid = repo.head().unwrap().target().unwrap();
    repo.set_head("refs/heads/topic").unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    commit_file(&repo, dir.path(), "shared.txt", "topic\n", "topic");
    commit_file(
        &repo,
        dir.path(),
        "topic-only.txt",
        "exclusive topic\n",
        "topic only",
    );
    let topic_oid = repo.head().unwrap().target().unwrap();
    repo.reference("refs/remotes/origin/topic", topic_oid, true, "test remote")
        .unwrap();
    repo.set_head(&format!("refs/heads/{current_name}"))
        .unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    std::fs::write(dir.path().join("shared.txt"), "uncommitted secret\n").unwrap();
    let forward =
        compare_branch_trees(dir.path(), "topic", CompareDirection::CurrentToSelected).unwrap();
    assert_eq!(forward.basis, ComparisonBasis::BranchTips);
    assert_eq!(forward.source_oid, current_oid.to_string());
    assert_eq!(forward.target_oid, topic_oid.to_string());
    assert_eq!(forward.ahead, 2);
    assert_eq!(forward.behind, 2);
    let status_for = |comparison: &BranchFileComparison, path: &str| {
        let (index, item) = comparison
            .files
            .iter()
            .enumerate()
            .find(|(_, f)| f.display_path() == path)
            .unwrap();
        (index, item.status)
    };
    assert_eq!(status_for(&forward, "current-only.txt").1, "D");
    assert_eq!(status_for(&forward, "topic-only.txt").1, "A");
    let modified = status_for(&forward, "shared.txt").0;
    let patch = diff_compared_file(dir.path(), &forward, modified).unwrap();
    assert!(patch.contains("-current\n"), "{patch}");
    assert!(patch.contains("+topic\n"), "{patch}");
    assert!(!patch.contains("uncommitted secret"));
    let snap = open_compared_original_snapshot(dir.path(), &forward, modified).unwrap();
    assert_eq!(snap.content, "current\n");
    assert!(snap.revision_label.unwrap().starts_with("SOURCE"));
    let reverse =
        compare_branch_trees(dir.path(), "topic", CompareDirection::SelectedToCurrent).unwrap();
    assert_eq!(reverse.source_oid, topic_oid.to_string());
    assert_eq!(reverse.target_oid, current_oid.to_string());
    assert_eq!(status_for(&reverse, "current-only.txt").1, "A");
    assert_eq!(status_for(&reverse, "topic-only.txt").1, "D");
    let patch =
        diff_compared_file(dir.path(), &reverse, status_for(&reverse, "shared.txt").0).unwrap();
    assert!(patch.contains("-topic\n"), "{patch}");
    assert!(patch.contains("+current\n"), "{patch}");
    assert_eq!(repo.head().unwrap().target().unwrap(), current_oid);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("shared.txt")).unwrap(),
        "uncommitted secret\n"
    );
    let remote = compare_branch_trees(
        dir.path(),
        "refs/remotes/origin/topic",
        CompareDirection::CurrentToSelected,
    )
    .unwrap();
    assert_eq!(remote.target_oid, topic_oid.to_string());
    assert_eq!(remote.files.len(), forward.files.len());
    assert!(remote.title().contains("origin/topic"));
    assert!(compare_branch_files(
        dir.path(),
        "refs/remotes/origin/topic",
        CompareDirection::CurrentToSelected
    )
    .is_err());
}

#[test]
fn rename_preview_is_exact_and_bounded_utf8() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    commit_file(&repo, dir.path(), "old.txt", "same retained text\n", "old");
    let base = repo.head().unwrap().peel_to_commit().unwrap();
    let current_name = repo.head().unwrap().shorthand().unwrap().to_owned();
    repo.branch("topic", &base, false).unwrap();
    drop(base);
    repo.set_head("refs/heads/topic").unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    std::fs::rename(dir.path().join("old.txt"), dir.path().join("renamed.txt")).unwrap();
    let mut index = repo.index().unwrap();
    index.remove_path(Path::new("old.txt")).unwrap();
    index.add_path(Path::new("renamed.txt")).unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    let sig = Signature::now("Test", "test@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "rename", &tree, &[&parent])
        .unwrap();
    drop(tree);
    index.write().unwrap();
    repo.set_head(&format!("refs/heads/{current_name}"))
        .unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    let comparison =
        compare_branch_trees(dir.path(), "topic", CompareDirection::CurrentToSelected).unwrap();
    assert_eq!(comparison.files.len(), 1);
    assert_eq!(comparison.files[0].status, "R");
    let preview = diff_compared_file(dir.path(), &comparison, 0).unwrap();
    assert!(preview.contains("old.txt"), "{preview}");
    assert!(preview.contains("renamed.txt"), "{preview}");
    assert_eq!(
        open_compared_original_snapshot(dir.path(), &comparison, 0)
            .unwrap()
            .content,
        "same retained text\n"
    );
    let mut stale = comparison.clone();
    stale.files[0].old_path = Some(PathBuf::from("../unsafe"));
    assert!(diff_compared_file(dir.path(), &stale, 0).is_err());
    stale = comparison.clone();
    stale.files[0].status = "M";
    assert!(diff_compared_file(dir.path(), &stale, 0).is_err());
}
#[test]
fn binary_and_large_multibyte_patch_previews_remain_bounded() {
    assert!(bounded_text(b"binary\0object").unwrap().contains("Binary"));
    assert!(bounded_text(&vec![b'x'; MAX_PREVIEW_BYTES + 1])
        .unwrap()
        .contains("preview unavailable"));
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    commit_file(&repo, dir.path(), "base.txt", "baseline\n", "base");
    let base = repo.head().unwrap().peel_to_commit().unwrap();
    let current_name = repo.head().unwrap().shorthand().unwrap().to_owned();
    repo.branch("topic", &base, false).unwrap();
    drop(base);
    repo.set_head("refs/heads/topic").unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    let unicode_line = format!("{}\n", "界".repeat(25000));
    commit_file(&repo, dir.path(), "large.txt", &unicode_line, "large");
    repo.set_head(&format!("refs/heads/{current_name}"))
        .unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    let comparison =
        compare_branch_trees(dir.path(), "topic", CompareDirection::CurrentToSelected).unwrap();
    let index = comparison
        .files
        .iter()
        .position(|f| f.display_path() == "large.txt")
        .unwrap();
    let text = diff_compared_file(dir.path(), &comparison, index).unwrap();
    assert!(text.len() <= MAX_PREVIEW_BYTES + 96);
    assert!(text.contains("large.txt"));
    assert!(!text.contains("uncommitted secret"));
    assert!(diff_compared_file(dir.path(), &comparison, index + 10).is_err());
}

#[test]
fn invalid_names_paths_and_stale_indices_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    commit_file(&repo, dir.path(), "file.txt", "base\n", "initial");
    for name in ["", "topic~1", "../topic", "missing"] {
        assert!(
            compare_branch_files(dir.path(), name, CompareDirection::CurrentToSelected).is_err(),
            "{name}"
        );
    }
    let snapshot = compare_branch_files(
        dir.path(),
        repo.head().unwrap().shorthand().unwrap(),
        CompareDirection::CurrentToSelected,
    )
    .unwrap();
    assert!(diff_compared_file(dir.path(), &snapshot, 0).is_err());
}

#[test]
fn arbitrary_range_uses_merge_base_and_remains_immutable_after_refs_move() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
    commit_file(&repo, dir.path(), "shared.txt", "common\n", "common");
    let common = repo.head().unwrap().peel_to_commit().unwrap();
    let common_oid = common.id();
    let current_ref = repo.head().unwrap().name().unwrap().to_owned();
    repo.branch("base-side", &common, false).unwrap();
    repo.branch("head-side", &common, false).unwrap();
    drop(common);
    repo.set_head("refs/heads/base-side").unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force())).unwrap();
    commit_file(&repo, dir.path(), "base-only.txt", "base side\n", "base change");
    let base_oid = repo.head().unwrap().target().unwrap();
    repo.set_head("refs/heads/head-side").unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force())).unwrap();
    commit_file(&repo, dir.path(), "shared.txt", "target\n", "target change");
    let head_oid = repo.head().unwrap().target().unwrap();
    repo.reference("refs/remotes/origin/head-side", head_oid, false, "remote fixture").unwrap();
    repo.reference_symbolic("refs/remotes/origin/HEAD", "refs/remotes/origin/head-side", true, "alias fixture").unwrap();
    repo.set_head(&current_ref).unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force())).unwrap();
    commit_file(&repo, dir.path(), "shared.txt", "unrelated HEAD\n", "unrelated head");
    let current_oid = repo.head().unwrap().target().unwrap();
    std::fs::write(dir.path().join("shared.txt"), "dirty working copy\n").unwrap();
    let index_before = std::fs::read(repo.path().join("index")).unwrap();

    let base = "refs/heads/base-side";
    let head = "refs/remotes/origin/head-side";
    let range = compare_branch_range(dir.path(), base, head).unwrap();
    assert_eq!(range.basis, ComparisonBasis::MergeBase);
    assert_eq!(range.merge_base_oid, common_oid.to_string());
    assert_eq!(range.source_oid, common_oid.to_string());
    assert_eq!(range.target_oid, head_oid.to_string());
    assert_eq!((range.ahead, range.behind), (1, 1));
    assert_eq!(range.files.len(), 1);
    assert_eq!(range.files[0].display_path(), "shared.txt");
    let before = diff_compared_file(dir.path(), &range, 0).unwrap();
    assert!(before.contains("-common\n") && before.contains("+target\n"), "{before}");
    assert!(!before.contains("dirty working copy"));
    assert!(!before.contains("unrelated HEAD"));
    let reverse = compare_branch_range(dir.path(), head, base).unwrap();
    assert_eq!(reverse.target_oid, base_oid.to_string());
    assert_eq!(reverse.files.len(), 1);
    assert_eq!(reverse.files[0].display_path(), "base-only.txt");
    assert!(compare_branch_range(dir.path(), base, base).is_err());
    assert!(compare_branch_range(dir.path(), "base-side", head).is_err());
    assert!(compare_branch_range(dir.path(), "refs/heads/base-side~1", head).is_err());
    assert!(compare_branch_range(dir.path(), base, "refs/remotes/origin/HEAD").is_err());

    repo.reference(head, base_oid, true, "move remote after snapshot").unwrap();
    let after = diff_compared_file(dir.path(), &range, 0).unwrap();
    assert_eq!(before, after);
    assert_eq!(open_compared_original_snapshot(dir.path(), &range, 0).unwrap().content, "common\n");
    assert!(compare_branch_range(dir.path(), base, head).unwrap().files.is_empty());
    assert_eq!(repo.head().unwrap().target().unwrap(), current_oid);
    assert_eq!(std::fs::read(repo.path().join("index")).unwrap(), index_before);
    assert_eq!(std::fs::read_to_string(dir.path().join("shared.txt")).unwrap(), "dirty working copy\n");
}

#[test]
fn range_scope_selects_nested_repo_and_refuses_ancestor_or_escape() {
    let dir = tempfile::tempdir().unwrap();
    let _repo = Repository::init(dir.path()).unwrap();
    let nested = dir.path().join("nested");
    std::fs::create_dir_all(nested.join("src")).unwrap();
    let _nested_repo = Repository::init(&nested).unwrap();
    assert_eq!(range_comparison_root(dir.path(), None).unwrap(), dunce::canonicalize(dir.path()).unwrap());
    assert_eq!(range_comparison_root(dir.path(), Some("nested/src")).unwrap(), dunce::canonicalize(&nested).unwrap());
    assert!(range_comparison_root(&nested.join("src"), None).is_err());
    assert!(range_comparison_root(dir.path(), Some("../")).is_err());
}