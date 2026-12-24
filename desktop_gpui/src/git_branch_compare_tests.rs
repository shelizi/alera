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
fn sidebar_commit_line_stats_match_exact_inventory_and_skip_non_text_or_oversized_blobs() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let mut before = repo.treebuilder(None).unwrap();
    fixture_blob(&repo, &mut before, "changed.txt", b"one\nold\nlast\n", 0o100644);
    fixture_blob(&repo, &mut before, "delete.txt", b"gone\nagain\n", 0o100644);
    fixture_blob(&repo, &mut before, "rename.txt", b"unchanged rename\n", 0o100644);
    let root_oid = commit_fixture_tree(&repo, before.write().unwrap(), "root");
    let (_, root_stats) = compare_commit_files_with_stats(dir.path(), &root_oid.to_string(), || false).unwrap();
    assert!(root_stats.iter().all(|stat| stat.is_some_and(|s| s.additions > 0 && s.deletions == 0)));
    let mut after = repo.treebuilder(None).unwrap();
    fixture_blob(&repo, &mut after, "changed.txt", b"one\nnew\nextra\nlast\n", 0o100644);
    fixture_blob(&repo, &mut after, "added.txt", b"added\n", 0o100644);
    fixture_blob(&repo, &mut after, "renamed.txt", b"unchanged rename\n", 0o100644);
    fixture_blob(&repo, &mut after, "binary.dat", b"\0binary\0content", 0o100644);
    let big = vec![b'x'; MAX_COMMIT_STAT_FILE_BYTES + 1];
    fixture_blob(&repo, &mut after, "too-big.txt", &big, 0o100644);
    let oid = commit_fixture_tree(&repo, after.write().unwrap(), "target");
    std::fs::write(dir.path().join("changed.txt"), b"uncommitted\n").unwrap();
    let (snapshot, stats) = compare_commit_files_with_stats(dir.path(), &oid.to_string(), || false).unwrap();
    let plain = compare_commit_files(dir.path(), &oid.to_string()).unwrap();
    assert_eq!(snapshot.files, plain.files);
    assert_eq!(snapshot.source_oid, root_oid.to_string());
    assert_eq!(stats.len(), snapshot.files.len());
    let stat = |path: &str| {
        let index = snapshot.files.iter().position(|file| file.display_path() == path).unwrap();
        stats[index]
    };
    assert_eq!(stat("changed.txt"), Some(CommitFileLineStats { additions: 2, deletions: 1 }));
    assert_eq!(stat("added.txt"), Some(CommitFileLineStats { additions: 1, deletions: 0 }));
    assert_eq!(stat("delete.txt"), Some(CommitFileLineStats { additions: 0, deletions: 2 }));
    assert_eq!(stat("rename.txt → renamed.txt"), Some(CommitFileLineStats { additions: 0, deletions: 0 }));
    assert_eq!(stat("binary.dat"), None);
    assert_eq!(stat("too-big.txt"), None);
    assert_eq!(std::fs::read(dir.path().join("changed.txt")).unwrap(), b"uncommitted\n");
    assert_eq!(repo.head().unwrap().target(), Some(oid));
    assert!(compare_commit_files_with_stats(dir.path(), &oid.to_string(), || true).is_err());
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


// Build committed trees directly: no checkout, user files or index needed.
fn commit_fixture_tree(repo: &Repository, tree: Oid, title: &str) -> Oid {
    let tree = repo.find_tree(tree).unwrap();
    let sig = Signature::now("Test", "test@example.invalid").unwrap();
    let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
    let parents = parent.iter().collect::<Vec<_>>();
    repo.commit(Some("HEAD"), &sig, &sig, title, &tree, &parents).unwrap()
}

fn fixture_blob(
    repo: &Repository,
    builder: &mut git2::TreeBuilder<'_>,
    name: &str,
    bytes: &[u8],
    mode: i32,
) {
    builder.insert(name, repo.blob(bytes).unwrap(), mode).unwrap();
}

#[test]
fn scoped_preview_matches_full_tree_for_literal_paths_renames_and_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let repo = Repository::init(root).unwrap();
    let mut old = repo.treebuilder(None).unwrap();
    let mut new = repo.treebuilder(None).unwrap();
    for (name, before, after) in [
        ("a[1].txt", "literal bracket old\n", "literal bracket new\n"),
        ("a1.txt", "different path old\n", "different path new\n"),
        ("mode.txt", "same mode content\n", "same mode content\n"),
    ] {
        fixture_blob(&repo, &mut old, name, before.as_bytes(), 0o100644);
        fixture_blob(&repo, &mut new, name, after.as_bytes(), if name == "mode.txt" { 0o100755 } else { 0o100644 });
    }
    fixture_blob(&repo, &mut old, "binary.bin", &[0, 1, 2], 0o100644);
    fixture_blob(&repo, &mut new, "binary.bin", &[0, 3, 4], 0o100644);
    fixture_blob(&repo, &mut old, "deleted.txt", b"only in old\n", 0o100644);
    fixture_blob(&repo, &mut new, "added.txt", b"only in new\n", 0o100644);
    let renamed = (0..40).map(|i| format!("renamed content unique line {i}\n")).collect::<String>();
    fixture_blob(&repo, &mut old, "rename-old.txt", renamed.as_bytes(), 0o100644);
    fixture_blob(&repo, &mut new, "rename-new.txt",
        renamed.replace("unique line 20", "unique revised line 20").as_bytes(), 0o100644);
    fixture_blob(&repo, &mut old, "shape", b"old top-level file\n", 0o100644);
    let mut directory = repo.treebuilder(None).unwrap();
    fixture_blob(&repo, &mut directory, "inside.txt", b"new nested file\n", 0o100644);
    new.insert("shape", directory.write().unwrap(), 0o040000).unwrap();
    let base = commit_fixture_tree(&repo, old.write().unwrap(), "mixed base");
    let target = commit_fixture_tree(&repo, new.write().unwrap(), "mixed target");
    let snapshot = compare_commit_files(root, &target.to_string()).unwrap();
    assert!(snapshot.files.iter().any(|file| file.status == "R"));
    assert!(snapshot.files.iter().any(|file| file.status == "A"));
    assert!(snapshot.files.iter().any(|file| file.status == "D"));
    let source = repo.find_commit(base).unwrap().tree().unwrap();
    let target = repo.find_commit(target).unwrap().tree().unwrap();
    for (i, file) in snapshot.files.iter().enumerate() {
        let fast = diff_compared_file(root, &snapshot, i).unwrap();
        let original = diff_compared_file_impl(root, &snapshot, i, false).unwrap();
        assert_eq!(fast, original, "{}", file.display_path());
        if ["a[1].txt", "a1.txt", "mode.txt", "binary.bin", "added.txt", "deleted.txt"].contains(&file.display_path().as_str()) || file.status == "R" {
            let narrow = scoped_file_diff(&repo, Some(&source), &target, file).unwrap().expect("ordinary deltas must use the scoped path");
            assert_eq!(narrow.deltas().len(), 1);
            assert!(matches_delta(file, &narrow.get_delta(0).unwrap()));
        }
        if file.display_path() == "a[1].txt" {
            assert!(fast.contains("+literal bracket new"));
            assert!(!fast.contains("different path"));
        }
        if file.status == "R" {
            assert!(fast.contains("rename-old.txt") && fast.contains("rename-new.txt"));
            assert!(full_compared_file(root, &snapshot, i, &fast).is_ok());
        }
    }
    let root_snapshot = compare_commit_files(root, &base.to_string()).unwrap();
    for i in 0..root_snapshot.files.len() {
        assert_eq!(
            diff_compared_file(root, &root_snapshot, i).unwrap(),
            diff_compared_file_impl(root, &root_snapshot, i, false).unwrap(),
        );
    }
}

fn large_comparison_fixture(
    count: usize,
    lines: usize,
) -> (tempfile::TempDir, BranchFileComparison) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let mut old = repo.treebuilder(None).unwrap();
    let mut new = repo.treebuilder(None).unwrap();
    for i in 0..count {
        let path = format!("file-{i:05}.txt");
        let before = (0..lines).map(|line| format!("file {i:05} value {line:03} = old\n")).collect::<String>();
        let after = before.replace("= old", "= new");
        fixture_blob(&repo, &mut old, &path, before.as_bytes(), 0o100644);
        fixture_blob(&repo, &mut new, &path, after.as_bytes(), 0o100644);
    }
    // The global rename threshold deliberately leaves this pair as A / D.
    // Scoping the preview to one file must not silently reclassify it.
    fixture_blob(&repo, &mut old, "renamed-before.txt", b"same rename candidate\n", 0o100644);
    fixture_blob(&repo, &mut new, "renamed-after.txt", b"same rename candidate\n", 0o100644);
    commit_fixture_tree(&repo, old.write().unwrap(), "large base");
    let oid = commit_fixture_tree(&repo, new.write().unwrap(), "large target");
    let snapshot = compare_commit_files(dir.path(), &oid.to_string()).unwrap();
    assert_eq!(snapshot.files.len(), count + 2);
    (dir, snapshot)
}

#[test]
fn large_commit_scopes_preview_to_one_delta_without_reclassifying_renames() {
    let (dir, snapshot) = large_comparison_fixture(600, 8);
    let repo = Repository::open(dir.path()).unwrap();
    let source = repo.find_commit(Oid::from_str(&snapshot.source_oid).unwrap()).unwrap().tree().unwrap();
    let target = repo.find_commit(Oid::from_str(&snapshot.target_oid).unwrap()).unwrap().tree().unwrap();
    assert_eq!(snapshot.files[600].status, "A");
    assert_eq!(snapshot.files[601].status, "D");
    for index in [0, 299, 599, 600, 601] {
        let file = &snapshot.files[index];
        let narrow = scoped_file_diff(&repo, Some(&source), &target, file).unwrap().unwrap();
        assert_eq!(narrow.deltas().len(), 1);
        let fast = diff_compared_file(dir.path(), &snapshot, index).unwrap();
        assert_eq!(fast, diff_compared_file_impl(dir.path(), &snapshot, index, false).unwrap());
        assert!(full_compared_file(dir.path(), &snapshot, index, &fast).is_ok());
    }
}

#[test]
#[ignore = "paired wall-clock benchmark on a large committed tree"]
fn benchmark_large_commit_single_file_preview() {
    use std::hint::black_box;
    use std::time::Instant;
    let (dir, snapshot) = large_comparison_fixture(1200, 96);
    let root = dir.path();
    let indices = [0, 599, 1199];
    let run = |scoped| {
        let start = Instant::now();
        let previews = indices.iter().map(|&index| {
            black_box(diff_compared_file_impl(root, &snapshot, index, scoped).unwrap())
        }).collect::<Vec<_>>();
        (start.elapsed().as_secs_f64() * 1000., previews)
    };
    let (warm_old, warm_fast) = (run(false), run(true));
    assert_eq!(warm_old.1, warm_fast.1);
    let (mut old, mut fast) = (Vec::new(), Vec::new());
    for round in 0..7 {
        let (baseline, scoped) = if round % 2 == 0 {
            (run(false), run(true))
        } else {
            let scoped = run(true);
            (run(false), scoped)
        };
        assert_eq!(baseline.1, scoped.1);
        old.push(baseline.0 / indices.len() as f64);
        fast.push(scoped.0 / indices.len() as f64);
    }
    old.sort_by(f64::total_cmp);
    fast.sort_by(f64::total_cmp);
    println!("LARGE_COMMIT_PREVIEW files={} lines_per_file=96 switches_per_round={} rounds=7 old_median_ms={:.3} scoped_median_ms={:.3} speedup={:.2}x",
        snapshot.files.len(), indices.len(), old[3], fast[3], old[3] / fast[3]);
}

#[test]
fn cancelled_patch_read_never_returns_partial_output() {
    use std::sync::atomic::AtomicBool;
    use std::cell::Cell;
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let mut old = repo.treebuilder(None).unwrap();
    let mut new = repo.treebuilder(None).unwrap();
    let before = (0..96).map(|i| format!("line {i} old\n")).collect::<String>();
    let after = before.replace("old", "new");
    fixture_blob(&repo, &mut old, "file.txt", before.as_bytes(), 0o100644);
    fixture_blob(&repo, &mut new, "file.txt", after.as_bytes(), 0o100644);
    commit_fixture_tree(&repo, old.write().unwrap(), "base");
    let target = commit_fixture_tree(&repo, new.write().unwrap(), "target");
    let snapshot = compare_commit_files(dir.path(), &target.to_string()).unwrap();
    let cancelled = AtomicBool::new(true);
    assert_eq!(
        diff_compared_file_cancellable(&dir.path().join("not-a-repo"), &snapshot, 0, &cancelled).unwrap_err(),
        "Committed preview cancelled",
    );
    // Four pre-print checks on the normal scoped path. Stop after output
    // starts and ensure libgit2's aborted callback cannot yield partial text.
    let calls = Cell::new(0);
    let result = diff_compared_file_checked(dir.path(), &snapshot, 0, true, || {
        calls.set(calls.get() + 1);
        calls.get() >= 12
    });
    assert_eq!(result.unwrap_err(), "Committed preview cancelled");
    assert!(calls.get() <= 13, "callback continued after cancellation");
    let active = AtomicBool::new(false);
    assert_eq!(
        diff_compared_file_cancellable(dir.path(), &snapshot, 0, &active).unwrap(),
        diff_compared_file(dir.path(), &snapshot, 0).unwrap()
    );
}

#[test]
fn paged_committed_preview_supports_larger_blobs_and_keeps_hard_limits() {
    use crate::git_file_split_diff::FULL_FILE_PAGE_ROWS;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let repo = Repository::init(root).unwrap();
    let mut old = repo.treebuilder(None).unwrap();
    let mut new = repo.treebuilder(None).unwrap();
    let mut before = String::new();
    let mut after = String::new();
    for line in 1..=60_000 {
        let value = format!("record {line:06} unchanged source line\n");
        before.push_str(&value);
        if line == 30_001 {
            after.push_str("record 030001 new source line\n");
        } else {
            after.push_str(&value);
        }
    }
    assert!(before.len() > MAX_FULL_FILE_BYTES);
    assert!(before.len() < MAX_PAGED_FULL_FILE_BYTES);
    fixture_blob(&repo, &mut old, "large.txt", before.as_bytes(), 0o100644);
    fixture_blob(&repo, &mut new, "large.txt", after.as_bytes(), 0o100644);
    // Metadata-only changes keep the patch short, exercising the actual
    // committed object size/line bounds independently of patch truncation.
    let excessive_bytes = "a".repeat(MAX_PAGED_FULL_FILE_BYTES + 1);
    fixture_blob(&repo, &mut old, "huge.txt", excessive_bytes.as_bytes(), 0o100644);
    fixture_blob(&repo, &mut new, "huge.txt", excessive_bytes.as_bytes(), 0o100755);
    let excessive_lines = "\n".repeat(crate::git_file_split_diff::MAX_PAGED_FULL_FILE_LINES + 1);
    fixture_blob(&repo, &mut old, "many.txt", excessive_lines.as_bytes(), 0o100644);
    fixture_blob(&repo, &mut new, "many.txt", excessive_lines.as_bytes(), 0o100755);
    commit_fixture_tree(&repo, old.write().unwrap(), "base");
    let target = commit_fixture_tree(&repo, new.write().unwrap(), "target");
    let snapshot = compare_commit_files(root, &target.to_string()).unwrap();
    let index = |name| snapshot.files.iter().position(|file| file.display_path() == name).unwrap();
    let i = index("large.txt");
    let patch = diff_compared_file(root, &snapshot, i).unwrap();
    assert!(full_compared_file(root, &snapshot, i, &patch).is_err());
    let started = std::time::Instant::now();
    let first = full_compared_file_preview(root, &snapshot, i, &patch, None, || Ok(())).unwrap();
    let first_ms = started.elapsed().as_secs_f64() * 1000.;
    let info = first.page.unwrap();
    assert_eq!(info.total_rows, 60_000);
    assert_eq!(info.first_change_page, Some(30_000 / FULL_FILE_PAGE_ROWS));
    assert_eq!(first.view.rows.len(), FULL_FILE_PAGE_ROWS);
    let started = std::time::Instant::now();
    let changed = full_compared_file_preview(root, &snapshot, i, &patch, info.first_change_page, || Ok(())).unwrap();
    let change_ms = started.elapsed().as_secs_f64() * 1000.;
    assert!(changed.view.rows.iter().any(|row| row.new.as_ref().is_some_and(|cell| {
        cell.line == 30_001 && cell.text == "record 030001 new source line"
    })));
    let last = full_compared_file_preview(root, &snapshot, i, &patch, Some(info.page_count() - 1), || Ok(())).unwrap();
    assert_eq!(last.view.rows.last().unwrap().new.as_ref().unwrap().line, 60_000);
    for (name, limit) in [("huge.txt", "4096 KiB"), ("many.txt", "200,000 lines")] {
        let i = index(name);
        let patch = diff_compared_file(root, &snapshot, i).unwrap();
        let error = full_compared_file_preview(root, &snapshot, i, &patch, None, || Ok(())).unwrap_err();
        assert!(error.contains(limit), "{name}: {error}");
    }

    // Compare the production indexed path to the previous cold-per-page
    // implementation on the same immutable Git fixture, with exact parity.
    let (initial, retained) = full_compared_file_indexed_preview(root, &snapshot, i, &patch, None, || Ok(())).unwrap();
    let retained = retained.unwrap();
    assert_eq!(initial.view.rows, first.view.rows);
    assert!(retained.retained_bytes() < 4 * 1024 * 1024);
    let targets = [0, info.first_change_page.unwrap(), info.page_count() - 1];
    let cold = || {
        let start = std::time::Instant::now();
        let pages = targets.iter().map(|&page| full_compared_file_preview(root, &snapshot, i, &patch, Some(page), || Ok(())).unwrap()).collect::<Vec<_>>();
        (start.elapsed().as_secs_f64() * 1000. / targets.len() as f64, pages)
    };
    let warm = || {
        let start = std::time::Instant::now();
        let pages = targets.iter().map(|&page| retained.page(page, || Ok(())).unwrap()).collect::<Vec<_>>();
        (start.elapsed().as_secs_f64() * 1000. / targets.len() as f64, pages)
    };
    let mut cold_times = Vec::new();
    let mut warm_times = Vec::new();
    for round in 0..7 {
        let (cold_result, warm_result) = if round % 2 == 0 {
            let a = cold(); let b = warm(); (a, b)
        } else {
            let b = warm(); let a = cold(); (a, b)
        };
        cold_times.push(cold_result.0);
        warm_times.push(warm_result.0);
        for (old, new) in cold_result.1.iter().zip(&warm_result.1) {
            assert_eq!(old.page, new.page);
            assert_eq!(old.view.rows, new.view.rows);
            assert_eq!((old.view.additions, old.view.deletions), (new.view.additions, new.view.deletions));
        }
    }
    cold_times.sort_by(f64::total_cmp);
    warm_times.sort_by(f64::total_cmp);
    println!("PAGED_INDEX_BENCH lines=60000 rounds=7 pages_per_round=3 cold_median_ms={:.6} indexed_median_ms={:.6} speedup={:.2}x index_bytes={}",
        cold_times[3], warm_times[3], cold_times[3] / warm_times[3], retained.retained_bytes());

    println!("PAGED_LARGE_GIT_BLOB bytes={} lines=60000 pages={} visible_rows={} first_ms={first_ms:.3} changed_ms={change_ms:.3}",
        before.len(), info.page_count(), FULL_FILE_PAGE_ROWS);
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
    // A two-commit selection uses the exact same Classic three-dot
    // comparison as two refs, but captures the picked full OIDs.
    let base_id=base_oid.to_string();
    let head_id=head_oid.to_string();
    let commit_range=compare_commit_range(dir.path(),&base_id,&head_id).unwrap();
    assert_eq!(commit_range.basis,ComparisonBasis::CommitRange);
    assert_eq!(commit_range.merge_base_oid,common_oid.to_string());
    assert_eq!(commit_range.source_oid,range.source_oid);
    assert_eq!(commit_range.target_oid,range.target_oid);
    assert_eq!(commit_range.files,range.files);
    assert_eq!((commit_range.ahead,commit_range.behind),(1,1));
    let range_patch=diff_compared_file(dir.path(),&commit_range,0).unwrap();
    assert_eq!(range_patch.split_once('\n').unwrap().1,before.split_once('\n').unwrap().1);
    assert!(range_patch.starts_with(&commit_range.title()));
    assert!(commit_range.title().contains("merge-base..target"));
    let reversed_commit_range=compare_commit_range(dir.path(),&head_id,&base_id).unwrap();
    assert_eq!(reversed_commit_range.files.len(),1);
    assert_eq!(reversed_commit_range.files[0].display_path(),"base-only.txt");
    assert!(compare_commit_range(dir.path(),&base_id,&base_id).is_err());
    assert!(compare_commit_range(dir.path(),&base_id[..8],&head_id).is_err());
    assert!(compare_commit_range(dir.path(),"HEAD",&head_id).is_err());
    assert!(compare_commit_range(dir.path(),&base_id,&"f".repeat(40)).is_err());
    let checks=std::cell::Cell::new(0);
    compare_commit_range_discovery(dir.path(),&base_id,&head_id,||{checks.set(checks.get()+1);false}).unwrap();
    let total=checks.get();
    assert!(total>=6);
    for stop in 1..=total {
        checks.set(0);
        assert!(compare_commit_range_discovery(dir.path(),&base_id,&head_id,||{
            checks.set(checks.get()+1);checks.get()>=stop
        }).unwrap_err().contains("cancelled"),"range stop {stop}");
    }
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
    assert_eq!(diff_compared_file(dir.path(),&commit_range,0).unwrap(),range_patch);
    assert_eq!(compare_commit_range(dir.path(),&base_id,&head_id).unwrap().files,commit_range.files);
    let original=open_compared_original_snapshot(dir.path(),&commit_range,0).unwrap();
    assert_eq!(original.content,"common\n");
    assert!(original.revision_label.unwrap().starts_with("MERGE BASE "));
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
    assert_eq!(range_comparison_root(&nested.join("src"), None).unwrap(), dunce::canonicalize(&nested).unwrap());
    assert!(range_comparison_root(&nested.join("src"), Some("../")).is_err());
    assert!(range_comparison_root(dir.path(), Some("../")).is_err());
}

#[test]
fn comparison_discovery_cancels_at_each_checkpoint_without_partial_snapshots() {
    use std::cell::Cell;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let repo = Repository::init(root).unwrap();
    repo.config().unwrap().set_bool("core.autocrlf", false).unwrap();
    commit_file(&repo, root, "a.txt", "old\n", "base");
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    repo.branch("base-side", &parent, false).unwrap();
    commit_file(&repo, root, "a.txt", "new\n", "change");
    commit_file(&repo, root, "b.txt", "added\n", "second change");
    let oid = repo.head().unwrap().target().unwrap().to_string();
    let index = std::fs::read(repo.path().join("index")).unwrap();
    std::fs::write(root.join("a.txt"), "dirty sentinel\n").unwrap();

    for center in [false, true] {
        let checks = Cell::new(0);
        let normal = compare_branch_discovery(root, "base-side", CompareDirection::SelectedToCurrent, center, || {
            checks.set(checks.get() + 1);
            false
        }).unwrap();
        let expected = if center {
            compare_branch_trees(root, "base-side", CompareDirection::SelectedToCurrent)
        } else {
            compare_branch_files(root, "base-side", CompareDirection::SelectedToCurrent)
        }.unwrap();
        assert_eq!(normal.summary(), expected.summary());
        assert_eq!(normal.files, expected.files);
        let total = checks.get();
        assert!(total >= 8);
        for stop in 1..=total {
            checks.set(0);
            assert!(compare_branch_discovery(root, "base-side", CompareDirection::SelectedToCurrent, center, || {
                checks.set(checks.get() + 1);
                checks.get() >= stop
            }).unwrap_err().contains("cancelled"), "branch stop {stop}");
        }
    }

    let checks = Cell::new(0);
    let normal = compare_commit_discovery(root, &oid, || {
        checks.set(checks.get() + 1);
        false
    }).unwrap();
    let expected = compare_commit_files(root, &oid).unwrap();
    assert_eq!(normal.summary(), expected.summary());
    assert_eq!(normal.files, expected.files);
    let total = checks.get();
    assert!(total >= 6);
    for stop in 1..=total {
        checks.set(0);
        assert!(compare_commit_discovery(root, &oid, || {
            checks.set(checks.get() + 1);
            checks.get() >= stop
        }).unwrap_err().contains("cancelled"), "commit stop {stop}");
    }
    assert_eq!(repo.head().unwrap().target().unwrap().to_string(), oid);
    assert_eq!(std::fs::read(repo.path().join("index")).unwrap(), index);
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "dirty sentinel\n");
}

#[test]
fn diff_all_and_raw_diff_cover_all_changed_files_and_keep_file_headers() {
    use std::sync::atomic::AtomicBool;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let repo = Repository::init(root).unwrap();
    let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
    let commit = |files: &[(&str, &str)]| {
        let mut tree = repo.treebuilder(None).unwrap();
        for (name, body) in files {
            tree.insert(name, repo.blob(body.as_bytes()).unwrap(), 0o100644)
                .unwrap();
        }
        let tree = repo.find_tree(tree.write().unwrap()).unwrap();
        let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
        let parents = parent.iter().collect::<Vec<_>>();
        repo.commit(Some("HEAD"), &sig, &sig, "fixture", &tree, &parents)
            .unwrap()
    };
    commit(&[("a.txt", "one\n"), ("b.txt", "two\n")]);
    let head = commit(&[("a.txt", "one-updated\n"), ("b.txt", "two-updated\n")]);
    let snapshot = compare_commit_files(root, &head.to_string()).unwrap();
    assert_eq!(snapshot.files.len(), 2);

    let cancel = AtomicBool::new(false);
    let preview = diff_all_compared_files_cancellable(root, &snapshot, &cancel).unwrap();
    assert!(preview.contains("diff --git a/a.txt b/a.txt"));
    assert!(preview.contains("diff --git a/b.txt b/b.txt"));
    assert!(preview.contains("+one-updated"));
    assert!(preview.contains("+two-updated"));

    let projection = CommittedFileProjection::differences_all(&preview);
    assert!(!projection.full_deferred);
    let split = projection.split_rows.as_ref().unwrap();
    assert!(split
        .iter()
        .any(|row| row.label.as_deref() == Some("diff --git a/a.txt b/a.txt")));
    assert!(split
        .iter()
        .any(|row| row.label.as_deref() == Some("diff --git a/b.txt b/b.txt")));

    let raw_all = raw_compared_diff_cancellable(root, &snapshot, None, &cancel).unwrap();
    let raw_all_str = std::str::from_utf8(&raw_all).unwrap();
    assert!(raw_all_str.starts_with("diff --git "));
    assert!(raw_all_str.contains("a.txt") && raw_all_str.contains("b.txt"));

    let raw_one = raw_compared_diff_cancellable(root, &snapshot, Some(0), &cancel).unwrap();
    let raw_one_str = std::str::from_utf8(&raw_one).unwrap();
    assert!(raw_one_str.starts_with("diff --git "));
    assert!(raw_one_str.contains("a.txt"));
    assert!(!raw_one_str.contains("diff --git a/b.txt"));
}

#[test]
fn reviewed_diverged_branch_payload_and_deleted_anchor_are_immutable() {
    use alera_core::reading_diff::committed_review::{changed_anchors, Side};
    use std::sync::atomic::AtomicBool;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut options = git2::RepositoryInitOptions::new();
    options.initial_head("base");
    let repo = Repository::init_opts(root, &options).unwrap();
    let signature = Signature::now("Test", "test@example.invalid").unwrap();
    let common_text = "stable contents for rename detection\n";
    let deleted_text = "deleted line stays on the old side\n";
    let commit = |reference: &str, parent: Option<Oid>, files: &[(&str, &str)]| {
        let mut builder = repo.treebuilder(None).unwrap();
        for (path, contents) in files {
            builder
                .insert(path, repo.blob(contents.as_bytes()).unwrap(), 0o100644)
                .unwrap();
        }
        let tree = repo.find_tree(builder.write().unwrap()).unwrap();
        let parent = parent.map(|oid| repo.find_commit(oid).unwrap());
        let parents = parent.iter().collect::<Vec<_>>();
        repo.commit(Some(reference), &signature, &signature, reference, &tree, &parents)
            .unwrap()
    };
    let common = commit(
        "refs/heads/base",
        None,
        &[("old-name.txt", common_text), ("removed.txt", deleted_text)],
    );
    let base = commit(
        "refs/heads/base",
        Some(common),
        &[
            ("old-name.txt", common_text),
            ("removed.txt", deleted_text),
            ("base-only.txt", "base-only committed change\n"),
        ],
    );
    let topic = commit(
        "refs/heads/topic",
        Some(common),
        &[("renamed.txt", common_text)],
    );
    repo.set_head("refs/heads/base").unwrap();
    std::fs::write(root.join("old-name.txt"), "DIRTY_WORKTREE_SENTINEL\n").unwrap();
    std::fs::write(root.join("base-only.txt"), "DIRTY_INDEX_SENTINEL\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("base-only.txt")).unwrap();
    index.write().unwrap();
    let index_before = std::fs::read(repo.path().join("index")).unwrap();

    let range = compare_branch_range(root, "refs/heads/base", "refs/heads/topic").unwrap();
    let tips = compare_branch_trees(root, "topic", CompareDirection::CurrentToSelected).unwrap();
    assert_eq!(range.basis, ComparisonBasis::MergeBase);
    assert_eq!(range.source_oid, common.to_string());
    assert_eq!(tips.basis, ComparisonBasis::BranchTips);
    assert_eq!(tips.source_oid, base.to_string());
    assert_eq!(range.target_oid, topic.to_string());
    assert_eq!(tips.target_oid, topic.to_string());
    assert!(range.files.iter().any(|file| {
        file.old_path.as_deref() == Some(Path::new("old-name.txt"))
            && file.new_path.as_deref() == Some(Path::new("renamed.txt"))
    }));
    let deletion = range
        .files
        .iter()
        .position(|file| file.status == "D" && file.old_path.as_deref() == Some(Path::new("removed.txt")))
        .unwrap();

    // A branch moving after consent must not replace the pinned comparison.
    repo.reference("refs/heads/topic", base, true, "synthetic move")
        .unwrap();
    let cancel = AtomicBool::new(false);
    let all = raw_compared_diff_cancellable(root, &range, None, &cancel).unwrap();
    let one = raw_compared_diff_cancellable(root, &range, Some(deletion), &cancel).unwrap();
    let tips = raw_compared_diff_cancellable(root, &tips, None, &cancel).unwrap();
    let all = std::str::from_utf8(&all).unwrap();
    let one = std::str::from_utf8(&one).unwrap();
    let tips = std::str::from_utf8(&tips).unwrap();
    assert!(all.contains("renamed.txt") && all.contains("removed.txt"));
    assert!(!all.contains("base-only.txt") && tips.contains("base-only.txt"));
    assert!(one.contains("removed.txt") && !one.contains("renamed.txt"));
    for raw in [all, one, tips] {
        assert!(!raw.contains("DIRTY_"));
    }

    let anchors = changed_anchors(all.as_bytes()).unwrap();
    let removed = anchors.values().find(|anchor| {
        anchor.path == "removed.txt" && anchor.side == Side::Before
    }).unwrap();
    let mut calls = 0;
    let review = crate::reading_diff::generate_code_review(
        all.as_bytes(),
        65536,
        Some("en"),
        &cancel,
        |prompt, _| {
            calls += 1;
            assert!(prompt.contains("removed.txt"));
            assert!(!prompt.contains("DIRTY_") && !prompt.contains("base-only.txt"));
            Ok(serde_json::json!({
                "summary": "A line was removed.",
                "findings": [{
                    "severity": "low",
                    "row": removed.row,
                    "title": "Deletion changes behavior",
                    "explanation": "This fixture removed the old line.",
                    "suggestion": "Review the removed behavior."
                }]
            })
            .to_string())
        },
    )
    .unwrap();
    assert_eq!(calls, 1);
    assert_eq!(review.findings[0].anchor.path, "removed.txt");
    assert_eq!(review.findings[0].anchor.side, Side::Before);
    assert_eq!(review.findings[0].anchor.line, 1);
    let finding = &review.findings[0].anchor;
    assert_eq!(crate::reading_diff::finding_file_index(&range.files, None, finding), Some(deletion));
    let rows = crate::git_file_split_diff::align_git_file_patch(one).rows;
    let split_row = crate::reading_diff::finding_split_row(&rows, finding).unwrap();
    assert_eq!(rows[split_row].old.as_ref().unwrap().text, finding.evidence);
    assert!(rows[split_row].new.is_none());
    let unified = crate::git_file_split_diff::project_unified_patch(one, &rows).unwrap();
    let unified_row = crate::reading_diff::finding_unified_row(&unified, finding).unwrap();
    assert_eq!(unified[unified_row].cell.line, 1);

    // Back to review uses the already reviewed All Changes result, never a
    // new agent request or a lookalike snapshot with a different lifetime.
    let snapshot = std::sync::Arc::new(range);
    let original = std::sync::Arc::new(review);
    let retained = crate::reading_diff::ScopedReviewReturn::new(
        &snapshot, 7, "en", (original.clone(), Some(alera_core::reading_diff::committed_review::Severity::High)),
    );
    let (returned, filter) = retained.result(&snapshot, 7, "en").unwrap();
    assert!(std::sync::Arc::ptr_eq(returned, &original));
    assert_eq!(*filter, Some(alera_core::reading_diff::committed_review::Severity::High));
    assert!(retained.result(&snapshot, 8, "en").is_none());
    assert!(retained.result(&snapshot, 7, "ja").is_none());
    let replacement = std::sync::Arc::new((*snapshot).clone());
    assert!(retained.result(&replacement, 7, "en").is_none());
    let weak_snapshot = std::sync::Arc::downgrade(&snapshot);
    drop(snapshot);
    assert!(weak_snapshot.upgrade().is_none());

    // A re-created committed comparison is a cache hit after a fresh settings
    // gate, unlike the live-only Back to review token. Different inventories,
    // settings, mode, locale, roots, and file scopes must be disjoint.
    use crate::reading_diff::{CommittedReviewCache, CommittedReviewKey, ReviewMode};
    let mut cache = CommittedReviewCache::default();
    let key = CommittedReviewKey::new(root, &replacement, None).unwrap();
    cache.insert(key, ReviewMode::CodeReview, 7, "en", original.clone(), 4096);
    let reopened = repo.find_commit(topic).unwrap();
    assert_eq!(replacement.target_oid, reopened.id().to_string());
    let reopened_key = CommittedReviewKey::new(root, &replacement, None).unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &cache.lookup(&reopened_key, ReviewMode::CodeReview, 7, "en").unwrap(), &original,
    ));
    let selected_key = CommittedReviewKey::new(root, &replacement, Some(deletion)).unwrap();
    assert!(cache.lookup(&selected_key, ReviewMode::CodeReview, 7, "en").is_none());
    assert!(cache.lookup(&reopened_key, ReviewMode::ReadingDiff, 7, "en").is_none());
    assert!(cache.lookup(&reopened_key, ReviewMode::CodeReview, 8, "en").is_none());
    assert!(cache.lookup(&reopened_key, ReviewMode::CodeReview, 7, "ja").is_none());
    let mut reduced = (*replacement).clone();
    reduced.files.remove(deletion);
    let limited = CommittedReviewKey::new(root, &reduced, None).unwrap();
    assert!(cache.lookup(&limited, ReviewMode::CodeReview, 7, "en").is_none());
    let other_root = CommittedReviewKey::new(&root.join("other"), &replacement, None).unwrap();
    assert!(cache.lookup(&other_root, ReviewMode::CodeReview, 7, "en").is_none());
    let moved = compare_branch_range(root, "refs/heads/base", "refs/heads/topic").unwrap();
    assert!(CommittedReviewKey::new(root, &moved, None)
        .is_none_or(|moved| cache.lookup(&moved, ReviewMode::CodeReview, 7, "en").is_none()));
    cache.remove(&reopened_key, ReviewMode::CodeReview);
    assert!(cache.lookup(&reopened_key, ReviewMode::CodeReview, 7, "en").is_none());
    // Oversized successes remain usable live without entering the cache.
    cache.insert(reopened_key, ReviewMode::CodeReview, 7, "en", original.clone(), 8 * 1024 * 1024);
    let key = CommittedReviewKey::new(root, &replacement, None).unwrap();
    assert!(cache.lookup(&key, ReviewMode::CodeReview, 7, "en").is_none());
    // LRU bookkeeping includes retained key/answer bytes. Touch the first
    // of eight entries and ensure that the second is the one evicted.
    let indexed_key = |index: usize| CommittedReviewKey::new(
        &root.join(format!("fixture-{index}")), &replacement, None,
    ).unwrap();
    for i in 0..8 {
        cache.insert(indexed_key(i), ReviewMode::CodeReview, 7, "en", original.clone(), 4096);
    }
    assert!(cache.lookup(&indexed_key(0), ReviewMode::CodeReview, 7, "en").is_some());
    cache.insert(indexed_key(8), ReviewMode::CodeReview, 7, "en", original.clone(), 4096);
    assert!(cache.lookup(&indexed_key(1), ReviewMode::CodeReview, 7, "en").is_none());
    assert!(cache.lookup(&indexed_key(0), ReviewMode::CodeReview, 7, "en").is_some());
    cache.clear();
    assert!(cache.lookup(&indexed_key(8), ReviewMode::CodeReview, 7, "en").is_none());
    assert_eq!(calls, 1);
    assert_eq!(repo.head().unwrap().target(), Some(base));
    assert_eq!(std::fs::read(repo.path().join("index")).unwrap(), index_before);
    assert_eq!(
        std::fs::read_to_string(root.join("old-name.txt")).unwrap(),
        "DIRTY_WORKTREE_SENTINEL\n"
    );
}

#[test]
fn scoped_comparison_never_previews_or_sends_unlisted_files() {
    use std::sync::atomic::AtomicBool;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let repo = Repository::init(root).unwrap();
    std::fs::create_dir_all(root.join("visible")).unwrap();
    std::fs::create_dir_all(root.join("sibling")).unwrap();
    commit_file(&repo, root, "visible/a.txt", "visible base\n", "visible base");
    commit_file(&repo, root, "sibling/a.txt", "sibling base\n", "sibling base");
    repo.branch("fixture-base", &repo.head().unwrap().peel_to_commit().unwrap(), false)
        .unwrap();
    commit_file(&repo, root, "visible/a.txt", "visible changed\n", "visible changed");
    commit_file(&repo, root, "sibling/a.txt", "OUT_OF_SCOPE_SENTINEL\n", "sibling changed");
    repo.branch("fixture-topic", &repo.head().unwrap().peel_to_commit().unwrap(), false)
        .unwrap();
    let (comparison_root, mut snapshot) = compare_mcp_ref_range(
        root,
        "fixture-base",
        "fixture-topic",
        Some("visible"),
    )
    .unwrap();
    assert_eq!(snapshot.files.len(), 1);
    assert_eq!(
        snapshot.files[0].new_path.as_deref(),
        Some(Path::new("visible/a.txt"))
    );

    let cancel = AtomicBool::new(false);
    let preview = diff_all_compared_files_cancellable(&comparison_root, &snapshot, &cancel).unwrap();
    let patch = raw_compared_diff_cancellable(&comparison_root, &snapshot, None, &cancel).unwrap();
    let patch = std::str::from_utf8(&patch).unwrap();
    for text in [&*preview, patch] {
        assert!(text.contains("visible/a.txt"));
        assert!(text.contains("+visible changed"));
        assert!(!text.contains("sibling/a.txt"));
        assert!(!text.contains("OUT_OF_SCOPE_SENTINEL"));
    }

    // If the exact approved delta is unavailable, do not return a partial
    // or broader preview/AI patch just because its path is familiar.
    snapshot.files[0].status = "D";
    assert!(diff_all_compared_files_cancellable(&comparison_root, &snapshot, &cancel).is_err());
    assert!(raw_compared_diff_cancellable(&comparison_root, &snapshot, None, &cancel).is_err());
}

#[test]
fn resolve_compared_worktree_file_maps_existing_files_and_rejects_escapes() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().join("workspace");
    let nested = workspace.join("sub");
    let outside = dir.path().join("outside");
    fs::create_dir_all(nested.join("dir")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let file = workspace.join("src.rs");
    let nested_file = nested.join("dir/mod.rs");
    let outside_file = outside.join("secret.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    fs::write(&nested_file, "pub fn ok() {}\n").unwrap();
    fs::write(&outside_file, "secret").unwrap();

    let modified = ComparedFile {
        old_path: Some(PathBuf::from("src.rs")),
        new_path: Some(PathBuf::from("src.rs")),
        status: "M",
    };
    assert_eq!(modified.working_relative_path(), Some(Path::new("src.rs")));
    assert_eq!(
        resolve_compared_worktree_file(&workspace, &workspace, Path::new("src.rs")),
        Some(dunce::canonicalize(&file).unwrap())
    );

    let renamed = ComparedFile {
        old_path: Some(PathBuf::from("old.rs")),
        new_path: Some(PathBuf::from("dir/mod.rs")),
        status: "R",
    };
    assert_eq!(
        renamed.working_relative_path(),
        Some(Path::new("dir/mod.rs"))
    );
    assert_eq!(
        resolve_compared_worktree_file(&workspace, &nested, Path::new("dir/mod.rs")),
        Some(dunce::canonicalize(&nested_file).unwrap())
    );

    let deleted = ComparedFile {
        old_path: Some(PathBuf::from("src.rs")),
        new_path: Some(PathBuf::from("src.rs")),
        status: "D",
    };
    assert_eq!(deleted.working_relative_path(), None);

    assert_eq!(
        resolve_compared_worktree_file(&workspace, &workspace, Path::new("../outside/secret.rs")),
        None
    );
    assert_eq!(
        resolve_compared_worktree_file(&workspace, &outside, Path::new("secret.rs")),
        None
    );
    assert_eq!(
        resolve_compared_worktree_file(&workspace, &workspace, Path::new("missing.rs")),
        None
    );
    assert_eq!(
        resolve_compared_worktree_file(&workspace, &workspace, Path::new("sub/dir")),
        None
    );
    assert_eq!(
        resolve_compared_worktree_file(&workspace, &workspace, Path::new("")),
        None
    );
}
