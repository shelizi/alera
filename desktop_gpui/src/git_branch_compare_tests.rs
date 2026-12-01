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
    let full = full_compared_file(dir.path(), &comparison, 0, &preview).unwrap();
    assert_eq!((full.additions, full.deletions), (0, 0));
    assert_eq!(full.rows[0].old.as_ref().unwrap().text, "same retained text");
    assert_eq!(full.rows[0].new.as_ref().unwrap().text, "same retained text");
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
fn commit_comparison_lists_exact_files_and_ignores_live_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let repo = Repository::init(root).unwrap();
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    commit_file(&repo, root, "a.txt", "first a\n", "root");
    let root_oid = repo.head().unwrap().target().unwrap().to_string();
    let root_compare = compare_commit_files(root, &root_oid).unwrap();
    assert_eq!(root_compare.basis, ComparisonBasis::CommitParent);
    assert!(root_compare.source_oid.is_empty());
    assert_eq!(root_compare.files.len(), 1);
    assert_eq!(root_compare.files[0].status, "A");
    let root_patch = diff_compared_file(root, &root_compare, 0).unwrap();
    assert!(root_patch.contains("+first a"));
    let root_full = full_compared_file(root, &root_compare, 0, &root_patch).unwrap();
    assert_eq!((root_full.additions, root_full.deletions), (1, 0));
    assert_eq!(root_full.rows[0].new.as_ref().unwrap().text, "first a");
    assert!(root_full.rows[0].old.is_none());
    assert!(open_compared_original_snapshot(root, &root_compare, 0).is_err());
    commit_file(&repo, root, "b.txt", "first b\n", "second");
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    std::fs::write(root.join("a.txt"), "committed a\n").unwrap();
    std::fs::write(root.join("b.txt"), "committed b\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("a.txt")).unwrap();
    index.add_path(Path::new("b.txt")).unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let author = Signature::now("Test", "test@example.invalid").unwrap();
    let target = repo
        .commit(
            Some("HEAD"),
            &author,
            &author,
            "change both",
            &tree,
            &[&parent],
        )
        .unwrap();
    index.write().unwrap();
    let before_index = std::fs::read(repo.path().join("index")).unwrap();
    std::fs::write(root.join("a.txt"), "live uncommitted a\n").unwrap();
    let comparison = compare_commit_files(root, &target.to_string()).unwrap();
    assert_eq!(comparison.source_oid, parent.id().to_string());
    assert_eq!(comparison.files.len(), 2);
    assert!(comparison.title().contains("change both"));
    for (index, file) in comparison.files.iter().enumerate() {
        let patch = diff_compared_file(root, &comparison, index).unwrap();
        let is_a = file.display_path() == "a.txt";
        assert!(patch.contains(if is_a { "+committed a" } else { "+committed b" }));
        assert!(!patch.contains(if is_a { "+committed b" } else { "+committed a" }));
        assert!(!patch.contains("live uncommitted"));
        let full = full_compared_file(root, &comparison, index, &patch).unwrap();
        assert_eq!((full.additions, full.deletions), (1, 1));
        let old = full.rows.iter().find_map(|row| row.old.as_ref()).unwrap();
        let new = full.rows.iter().find_map(|row| row.new.as_ref()).unwrap();
        assert_eq!(old.text, if is_a { "first a" } else { "first b" });
        assert_eq!(new.text, if is_a { "committed a" } else { "committed b" });
        let original = open_compared_original_snapshot(root, &comparison, index).unwrap();
        assert_eq!(
            original.content,
            if is_a { "first a\n" } else { "first b\n" }
        );
        assert!(original.revision_label.unwrap().starts_with("PARENT"));
    }
    assert_eq!(repo.head().unwrap().target().unwrap(), target);
    assert_eq!(
        std::fs::read(repo.path().join("index")).unwrap(),
        before_index
    );
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "live uncommitted a\n"
    );
    assert!(compare_commit_files(root, "HEAD").is_err());
}

#[test]
fn committed_full_file_restores_context_and_handles_add_delete_binary_and_stale_patch() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let repo = Repository::init(root).unwrap();
    repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
    let original = (1..=30).map(|i| format!("line {i}\n")).collect::<String>();
    commit_file(&repo, root, "context.txt", &original, "root");
    commit_file(&repo, root, "delete.txt", "deleted contents\n", "second");
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    let updated = original.replace("line 15\n", "changed middle\n");
    std::fs::write(root.join("context.txt"), &updated).unwrap();
    std::fs::remove_file(root.join("delete.txt")).unwrap();
    std::fs::write(root.join("added.txt"), "new file\n").unwrap();
    std::fs::write(root.join("binary.bin"), [0u8, 1, 2]).unwrap();
    let mut index = repo.index().unwrap();
    for path in ["context.txt", "added.txt", "binary.bin"] {
        index.add_path(Path::new(path)).unwrap();
    }
    index.remove_path(Path::new("delete.txt")).unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let author = Signature::now("Test", "test@example.invalid").unwrap();
    let target = repo.commit(Some("HEAD"), &author, &author, "mixed changes", &tree, &[&parent]).unwrap();
    index.write().unwrap();
    let before_index = std::fs::read(repo.path().join("index")).unwrap();
    std::fs::write(root.join("context.txt"), "uncommitted replacement\n").unwrap();
    std::fs::write(root.join("delete.txt"), "untracked replacement\n").unwrap();
    let snapshot = compare_commit_files(root, &target.to_string()).unwrap();
    assert_eq!(snapshot.files.len(), 4);
    for (i, file) in snapshot.files.iter().enumerate() {
        let patch = diff_compared_file(root, &snapshot, i).unwrap();
        let full = full_compared_file(root, &snapshot, i, &patch);
        match file.display_path().as_str() {
            "context.txt" => {
                let full = full.unwrap();
                assert!(!patch.contains("line 30"));
                assert_eq!((full.additions, full.deletions), (1, 1));
                let old = full.rows.iter().filter_map(|r| r.old.as_ref()).map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n");
                let new = full.rows.iter().filter_map(|r| r.new.as_ref()).map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n");
                assert_eq!(old, original.trim_end());
                assert_eq!(new, updated.trim_end());
                assert!(full_compared_file(root, &snapshot, i, &patch.replace("changed middle", "wrong")).is_err());
                assert!(full_compared_file(root, &snapshot, i, &format!("{patch}\n... preview truncated")).is_err());
            }
            "added.txt" => {
                let full = full.unwrap();
                assert_eq!((full.additions, full.deletions), (1, 0));
                assert!(full.rows.iter().all(|r| r.old.is_none()));
            }
            "delete.txt" => {
                let full = full.unwrap();
                assert_eq!((full.additions, full.deletions), (0, 1));
                assert!(full.rows.iter().all(|r| r.new.is_none()));
                assert_eq!(full.rows[0].old.as_ref().unwrap().text, "deleted contents");
            }
            "binary.bin" => assert!(full.unwrap_err().contains("binary")),
            path => panic!("Unexpected file: {path}"),
        }
    }
    assert_eq!(repo.head().unwrap().target(), Some(target));
    assert_eq!(std::fs::read(repo.path().join("index")).unwrap(), before_index);
    assert_eq!(std::fs::read_to_string(root.join("context.txt")).unwrap(), "uncommitted replacement\n");
}

#[test]
fn commit_comparison_merge_uses_first_parent_not_head_or_second_parent() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let repo = Repository::init(root).unwrap();
    commit_file(&repo, root, "base.txt", "base\n", "base");
    let base = repo.head().unwrap().peel_to_commit().unwrap();
    let branch = repo.head().unwrap().shorthand().unwrap().to_owned();
    repo.branch("topic", &base, false).unwrap();
    commit_file(&repo, root, "first.txt", "first\n", "first parent");
    let first = repo.head().unwrap().peel_to_commit().unwrap();
    repo.set_head("refs/heads/topic").unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    commit_file(&repo, root, "second.txt", "second\n", "second parent");
    let second = repo.head().unwrap().peel_to_commit().unwrap();
    repo.set_head(&format!("refs/heads/{branch}")).unwrap();
    repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
        .unwrap();
    std::fs::write(root.join("second.txt"), "second\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("second.txt")).unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let author = Signature::now("Test", "test@example.invalid").unwrap();
    let merge = repo
        .commit(
            Some("HEAD"),
            &author,
            &author,
            "merge",
            &tree,
            &[&first, &second],
        )
        .unwrap();
    let comparison = compare_commit_files(root, &merge.to_string()).unwrap();
    assert_eq!(comparison.source_oid, first.id().to_string());
    assert_eq!(comparison.files.len(), 1);
    assert_eq!(comparison.files[0].display_path(), "second.txt");
    assert!(diff_compared_file(root, &comparison, 0)
        .unwrap()
        .contains("+second"));
}
