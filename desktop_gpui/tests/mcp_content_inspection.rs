//! Public-library integration coverage for read-only MCP snapshot projection.
//! This deliberately does not compile unrelated GPUI unit-test fixtures.
use alera_gpui_desktop::git_branch_compare::{
    BranchFileComparison, CompareDirection, ComparedFile, ComparisonBasis,
};
use alera_gpui_desktop::git_committed_preview_cache::{
    loaded_comparison_text, CommittedPreviewCache,
};
use alera_gpui_desktop::git_inspect::{GitChangeArea, GitOriginalSnapshot};
use alera_gpui_desktop::git_original_tabs::GitOriginalTabs;
use std::path::PathBuf;
use std::sync::Arc;

fn comparison() -> Arc<BranchFileComparison> {
    Arc::new(BranchFileComparison {
        current_branch: "main".into(),
        selected_branch: "topic".into(),
        direction: CompareDirection::CurrentToSelected,
        basis: ComparisonBasis::BranchTips,
        merge_base_oid: "base".into(),
        source_oid: "source".into(),
        source_branch: "main".into(),
        target_oid: "target".into(),
        target_branch: "topic".into(),
        ahead: 1,
        behind: 0,
        files: (0..32)
            .map(|i| ComparedFile {
                old_path: Some(format!("file-{i}.rs").into()),
                new_path: Some(format!("file-{i}.rs").into()),
                status: "M",
            })
            .collect(),
    })
}

#[test]
fn branch_snapshot_projects_only_current_resident_previews() {
    let snapshot = comparison();
    let mut cache = CommittedPreviewCache::<String>::default();
    cache.bind(1, &snapshot);
    for i in 0..16 {
        assert!(cache.insert(1, &snapshot, i, Arc::new(format!("cached patch {i}")), 64));
    }
    let projection = loaded_comparison_text(
        &snapshot,
        1,
        &cache,
        Some((2, "current selected needle")),
        String::as_str,
        16384,
    )
    .unwrap();
    assert!(projection.contains("current selected needle"));
    assert!(!projection.contains("cached patch 2\n"));
    assert!(projection.contains("cached patch 7\n"));
    assert!(projection.contains("file-31.rs [preview not included]"));
    assert!(cache.insert(1, &snapshot, 16, Arc::new("new patch".into()), 64));
    assert!(
        cache.get(1, &snapshot, 0).is_none(),
        "MCP inspection must not promote LRU"
    );
    let other = Arc::new((*snapshot).clone());
    assert!(
        !loaded_comparison_text(&other, 1, &cache, None, String::as_str, 16384)
            .unwrap()
            .contains("cached patch")
    );
    assert!(
        !loaded_comparison_text(&snapshot, 2, &cache, None, String::as_str, 16384)
            .unwrap()
            .contains("cached patch")
    );
    let large = "x".repeat(4096);
    let bounded =
        loaded_comparison_text(&snapshot, 1, &cache, Some((2, &large)), String::as_str, 512)
            .unwrap();
    assert!(bounded.len() <= 512 && bounded.contains("Snapshot size limit reached"));
}

#[test]
fn original_snapshot_is_exact_immutable_and_stale_ids_are_rejected() {
    let mut tabs = GitOriginalTabs::default();
    let first = GitOriginalSnapshot {
        relative: PathBuf::from("src/old.rs"),
        area: GitChangeArea::Staged,
        blob_oid: "a".repeat(40),
        content: "original revision needle".into(),
        revision_label: None,
    };
    let one = tabs.open(first.clone()).unwrap();
    let two = tabs
        .open(GitOriginalSnapshot {
            blob_oid: "b".repeat(40),
            content: "other revision".into(),
            ..first.clone()
        })
        .unwrap();
    assert_eq!(tabs.active().unwrap().instance, two);
    assert_eq!(
        tabs.get(one).unwrap().snapshot.content,
        "original revision needle"
    );
    assert_eq!(tabs.active().unwrap().instance, two);
    assert!(tabs.activate(one));
    assert!(tabs.close(one));
    assert!(tabs.get(one).is_none());
    assert_ne!(tabs.open(first.clone()).unwrap(), one);
    tabs.reset();
    assert!(tabs.get(two).is_none());
    assert_ne!(tabs.open(first).unwrap(), two);
}

#[test]
fn pinned_conflict_projection_preserves_loaded_stages_and_limits() {
    use alera_gpui_desktop::git_conflict_compare::GitConflictComparison;
    let conflict = GitConflictComparison::from_versions(
        PathBuf::from("src/merge.rs"),
        Some("base unique\n"),
        Some("ours 編譯😀\n"),
        Some("theirs unique\n"),
    )
    .unwrap();
    let text = conflict.mcp_loaded_text(4096).unwrap();
    assert!(text.contains("File: src/merge.rs") || text.contains("File: src\\merge.rs"));
    assert!(text.contains("--- Base ---\nbase unique\n"));
    assert!(text.contains("--- Ours ---\nours 編譯😀\n"));
    assert!(text.contains("--- Theirs ---\ntheirs unique\n"));
    assert!(conflict.mcp_loaded_text(16).is_none());
    let deleted = GitConflictComparison::from_versions(
        PathBuf::from("src/deleted.rs"),
        None,
        Some(""),
        Some("theirs"),
    )
    .unwrap()
    .mcp_loaded_text(4096)
    .unwrap();
    assert!(deleted.contains("--- Base ---\n[Stage absent]"));
    assert!(deleted.contains("--- Ours ---\n[Empty stage]"));
    assert!(deleted.contains("--- Theirs ---\ntheirs"));
}

#[test]
fn graph_projection_only_uses_selected_loaded_rows_and_bounds_records() {
    use alera_gpui_desktop::git_graph_render::{loaded_git_graph_text, PreparedGitGraphRow};
    use alera_gpui_desktop::git_history::GitCommitRow;
    let row = |oid: &str, subject: &str, labels: Vec<String>| PreparedGitGraphRow {
        commit: GitCommitRow {
            oid: oid.into(),
            short: oid.into(),
            subject: subject.into(),
            full_message: Some(Arc::from(format!("{subject}\n\nBody for {oid}: 正文😀"))),
            author: "Developer".into(),
            timestamp: 123,
            parents: 1,
            parent_ids: vec!["parent".into()],
            labels: vec!["hidden label".into()],
        },
        labels: Arc::from(labels),
        topology: None,
        is_head: false,
    };
    let first = row("abc", "編譯😀 graph needle", vec!["visible topic".into()]);
    let hidden = row("hidden", "filtered out secret", vec![]);
    let second = row("def", "Second", vec![]);
    let all = [first, hidden, second];
    let text = loaded_git_graph_text([&all[0], &all[0], &all[2]], true, 4096).unwrap();
    assert_eq!(text.matches("Commit: abc").count(), 1);
    assert!(text.contains("編譯😀 graph needle"));
    assert!(text.contains("Body for abc: 正文😀"));
    assert!(text.contains("Body for def: 正文😀"));
    assert!(text.contains("Parents: parent"));
    assert!(text.contains("Ref: visible topic"));
    assert!(!text.contains("hidden label"));
    assert!(!text.contains("filtered out secret"));
    assert!(text.contains("unloaded commits not searched"));
    let big = row("big", &"x".repeat(4096), vec![]);
    let bounded = loaded_git_graph_text([&all[0], &big], false, 512).unwrap();
    assert!(bounded.len() <= 512);
    assert!(bounded.contains("Commit: abc"));
    assert!(!bounded.contains("Commit: big"));
    assert!(bounded.contains("Snapshot size limit reached"));
    let mut omitted = row("omitted", "Subject still available", vec![]);
    omitted.commit.full_message = None;
    let text = loaded_git_graph_text([&omitted], false, 1024).unwrap();
    assert!(text.contains("Subject still available"));
    assert!(text.contains("Full commit message unavailable or omitted"));
}

#[test]
fn graph_mcp_finds_real_git_commit_message_body_without_refreshing_history() {
    use alera_core::mcp_editor::{native_editor_read, native_editor_search};
    use alera_gpui_desktop::git_graph_render::{loaded_git_graph_text, PreparedGitGraph};
    use alera_gpui_desktop::git_history::{GitHistorySnapshot, GitMergedBranchVisibility};
    let dir = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    let sig = git2::Signature::now("Fixture author", "fixture@example.invalid").unwrap();
    let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
    let message = "Short subject\n\nBody-only needle：完整提交😀\n";
    let oid = repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[]).unwrap();
    let history = GitHistorySnapshot::load(dir.path()).unwrap();
    let graph = PreparedGitGraph::new(&history, GitMergedBranchVisibility::ShowAll, false);
    // A newer commit must not enter the already prepared graph's MCP result.
    repo.commit(Some("HEAD"), &sig, &sig, "Unloaded newer commit", &tree,
        &[&repo.find_commit(oid).unwrap()]).unwrap();
    let text = loaded_git_graph_text(graph.rows.iter(), history.truncated, 4096).unwrap();
    assert!(text.contains(message));
    assert!(!text.contains("Unloaded newer commit"));
    let hit = native_editor_search(&text, false, "BODY-ONLY NEEDLE：完整提交😀").unwrap();
    assert_eq!(hit["found"], true);
    assert!(hit["snippet"].as_str().unwrap().contains("Body-only needle：完整提交😀"));
    let mut offset = 0;
    let mut reconstructed = String::new();
    loop {
        let page = native_editor_read(&text, false, offset, 17).unwrap();
        reconstructed.push_str(page["text"].as_str().unwrap());
        match page["nextOffset"].as_u64() {
            Some(next) => offset = next,
            None => break,
        }
    }
    assert_eq!(reconstructed, text);
}

#[test]
fn mcp_range_uses_immutable_refs_and_respects_directory_scope() {
    use alera_gpui_desktop::git_branch_compare::compare_mcp_ref_range;
    let dir = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    let sig = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
    std::fs::create_dir(dir.path().join("inside")).unwrap();
    std::fs::create_dir(dir.path().join("inside-other")).unwrap();
    let commit = |text: &str| {
        for folder in ["inside", "inside-other"] {
            std::fs::write(dir.path().join(folder).join("file.txt"), text).unwrap();
        }
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new("inside/file.txt")).unwrap();
        index.add_path(std::path::Path::new("inside-other/file.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
        let parents = parent.as_ref().into_iter().collect::<Vec<_>>();
        repo.commit(Some("HEAD"), &sig, &sig, text, &tree, &parents).unwrap()
    };
    let first = commit("base");
    repo.reference("refs/tags/base-fixture", first, true, "fixture").unwrap();
    let last = commit("head");
    let (_, full) = compare_mcp_ref_range(dir.path(), "base-fixture", "HEAD", None).unwrap();
    assert_eq!(full.source_oid, first.to_string());
    assert_eq!(full.target_oid, last.to_string());
    assert_eq!(full.files.len(), 2);
    let (_, scoped) = compare_mcp_ref_range(dir.path(), &first.to_string(), "HEAD", Some("inside")).unwrap();
    assert_eq!(scoped.files.len(), 1);
    assert_eq!(scoped.files[0].new_path.as_deref(), Some(std::path::Path::new("inside/file.txt")));
    assert!(compare_mcp_ref_range(dir.path(), "HEAD~1", "HEAD", None).is_err());
    assert!(compare_mcp_ref_range(dir.path(), "base-fixture", "HEAD", Some("..")).is_err());
    assert_eq!(repo.head().unwrap().target(), Some(last));
    assert!(repo.statuses(None).unwrap().is_empty());
}
