use super::*;
use std::cell::Cell;
use std::fs;


#[test]
fn history_retains_full_utf8_messages_and_rejects_incomplete_records() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let sig = git2::Signature::now("Message fixture", "fixture@example.invalid").unwrap();
    let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
    let message = "Short subject\n\n完整提交訊息：body-only needle 😀\n";
    let oid = repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[]).unwrap();
    let history = GitHistorySnapshot::load(dir.path()).unwrap();
    let row = history.commits.iter().find(|row| row.oid == oid.to_string()).unwrap();
    assert_eq!(row.subject, "Short subject");
    assert_eq!(row.full_message.as_deref(), Some(message));
    let mut remaining = 3;
    assert!(retain_commit_message(Some("😀"), &mut remaining).is_none());
    assert_eq!(remaining, 3);
    assert_eq!(retain_commit_message(Some("abc"), &mut remaining).as_deref(), Some("abc"));
    assert_eq!(remaining, 0);
    assert!(retain_commit_message(Some("x"), &mut remaining).is_none());
    let mut remaining = MAX_RETAINED_HISTORY_MESSAGE_BYTES;
    let oversized = "x".repeat(MAX_RETAINED_COMMIT_MESSAGE_BYTES + 1);
    assert!(retain_commit_message(Some(&oversized), &mut remaining).is_none());
    assert!(retain_commit_message(None, &mut remaining).is_none());
    assert_eq!(remaining, MAX_RETAINED_HISTORY_MESSAGE_BYTES);
}

#[test]
fn identical_graph_content_ignores_revision_cache_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let sig = git2::Signature::now("Incremental fixture", "fixture@example.invalid").unwrap();
    let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "stable commit", &tree, &[]).unwrap();

    let original = GitHistorySnapshot::load(dir.path()).unwrap();
    let mut same = original.clone();
    same.revision_order_reused = !same.revision_order_reused;
    assert!(original.same_display_content(&same));

    let mut changed_commit = same.clone();
    changed_commit.commits[0].subject.push_str(" changed");
    assert!(!original.same_display_content(&changed_commit));

    let mut changed_ref = same;
    changed_ref.branches[0].favorite = !changed_ref.branches[0].favorite;
    assert!(!original.same_display_content(&changed_ref));
}

#[test]
fn graph_tracking_reads_exact_local_upstream_and_anchors_real_divergence() {
    let dir=tempfile::tempdir().unwrap();
    let repo=Repository::init(dir.path()).unwrap();
    let sig=git2::Signature::now("Tracking fixture","tracking@example.invalid").unwrap();
    let tree=repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
    let base=repo.commit(Some("HEAD"),&sig,&sig,"base",&tree,&[]).unwrap();
    let local=repo.commit(Some("HEAD"),&sig,&sig,"local",&tree,&[&repo.find_commit(base).unwrap()]).unwrap();
    let remote1=repo.commit(None,&sig,&sig,"remote 1",&tree,&[&repo.find_commit(base).unwrap()]).unwrap();
    let remote2=repo.commit(None,&sig,&sig,"remote 2",&tree,&[&repo.find_commit(remote1).unwrap()]).unwrap();
    repo.remote("origin","https://example.invalid/never-fetch.git").unwrap();
    repo.reference("refs/remotes/origin/tracked",remote2,false,"fixture").unwrap();
    let name=repo.head().unwrap().shorthand().unwrap().to_owned();
    repo.find_branch(&name,BranchType::Local).unwrap().set_upstream(Some("origin/tracked")).unwrap();
    let before=repo.head().unwrap().target();
    let options=GitHistoryOptions{all_branches:true,..Default::default()};
    let snapshot=GitHistorySnapshot::load_filtered(dir.path(),&options).unwrap();
    let tracking=snapshot.tracking.as_ref().unwrap();
    assert_eq!(tracking.head_oid,local.to_string());
    assert_eq!(tracking.upstream_ref,"refs/remotes/origin/tracked");
    assert_eq!(tracking.upstream_oid,remote2.to_string());
    assert_eq!(tracking.merge_base,base.to_string());
    assert_eq!((tracking.ahead,tracking.behind),(1,2));
    let boundaries=snapshot.tracking_boundaries(&options,"");
    assert_eq!(boundaries.len(),2);
    assert_eq!(boundaries[0].kind,GitGraphBoundaryKind::Outgoing);
    assert_eq!(boundaries[0].anchor_oid,local.to_string());
    assert_eq!(boundaries[1].kind,GitGraphBoundaryKind::Incoming);
    assert_eq!(boundaries[1].anchor_oid,base.to_string());
    let graph=crate::git_graph_render::PreparedGitGraph::new(&snapshot,GitMergedBranchVisibility::ShowAll,false);
    let indices=std::sync::Arc::new((0..graph.rows.len()).collect());
    let projection=crate::git_graph_render::GraphViewportProjection::new(indices,&graph,boundaries.clone());
    let entries=projection.viewport(0..projection.len()).collect::<Vec<_>>();
    assert_eq!(entries.len(),snapshot.commits.len()+2);
    for pair in entries.windows(2) {
        if let crate::git_graph_render::GraphViewportEntry::Boundary{anchor,boundary}=&pair[0] {
            assert_eq!(pair[1],crate::git_graph_render::GraphViewportEntry::Commit(*anchor));
            assert_eq!(snapshot.commits[*anchor].oid,boundary.anchor_oid);
        }
    }
    assert!(snapshot.tracking_boundaries(&options,"local").is_empty());
    let unrelated=GitHistoryOptions{selected_ref:Some("refs/remotes/origin/tracked".into()),..options.clone()};
    assert!(snapshot.tracking_boundaries(&unrelated,"").is_empty());
    assert!(GitHistorySnapshot::load_filtered(dir.path(),&unrelated).unwrap().tracking.is_none());
    let favorite=GitHistoryOptions{favorites_only:true,..options.clone()};
    assert!(snapshot.tracking_boundaries(&favorite,"").is_empty());
    let local_index=graph.rows.iter().position(|row|row.commit.oid==local.to_string()).unwrap();
    let partial=crate::git_graph_render::GraphViewportProjection::new(std::sync::Arc::new(vec![local_index]),&graph,boundaries);
    assert_eq!(partial.len(),2,"off-page merge base must not fabricate an incoming row");
    assert_eq!(partial.viewport(1..100).collect::<Vec<_>>(),vec![crate::git_graph_render::GraphViewportEntry::Commit(local_index)]);
    assert!(partial.viewport(100..200).next().is_none());
    assert_eq!(repo.head().unwrap().target(),before);
    assert_eq!(repo.find_reference("refs/remotes/origin/tracked").unwrap().target(),Some(remote2));
    repo.reference("refs/remotes/origin/tracked",local,true,"now equal").unwrap();
    assert!(GitHistorySnapshot::load_filtered(dir.path(),&options).unwrap().tracking.is_none());
    repo.find_reference("refs/remotes/origin/tracked").unwrap().delete().unwrap();
    assert!(GitHistorySnapshot::load_filtered(dir.path(),&options).unwrap().tracking.is_none());
}

#[test]
fn page_expansion_preserves_only_identical_history_perspective() {
    let original=GitHistoryOptions{
        all_branches:true,favorites_only:true,favorites:vec!["main".into()],
        selected_ref:Some("refs/heads/main".into()),max_commits:96,
        merged_target_ref:Some("refs/heads/main".into()),
        ..Default::default()
    };
    let mut expanded=original.clone();
    expanded.max_commits=192;
    assert!(original.same_history_perspective(&expanded));
    for changed in [
        GitHistoryOptions{all_branches:false,..expanded.clone()},
        GitHistoryOptions{favorites_only:false,..expanded.clone()},
        GitHistoryOptions{favorites:vec!["other".into()],..expanded.clone()},
        GitHistoryOptions{selected_ref:None,..expanded.clone()},
        GitHistoryOptions{merged_target_ref:None,..expanded.clone()},
        GitHistoryOptions{merged_visibility:GitMergedBranchVisibility::HideMergedGraph,..expanded.clone()},
        GitHistoryOptions{git_diff_root:Some("nested".into()),..expanded.clone()},
        GitHistoryOptions{file_path:Some("src/lib.rs".into()),..expanded.clone()},
        GitHistoryOptions{search_query:Some("query".into()),..expanded.clone()},
    ] { assert!(!original.same_history_perspective(&changed)); }
}

#[test]
fn root_pins_do_not_decorate_nested_repo_or_invalidate_ordinary_history(){
    let root=GitHistoryOptions{favorites:vec!["main".into()],..Default::default()};
    let changed=GitHistoryOptions{favorites:vec!["other".into()],..root.clone()};
    assert!(root.same_history_perspective(&changed));
    let nested=GitHistoryOptions{git_diff_root:Some("nested".into()),..root.clone()};
    assert!(nested.graph_favorites().is_empty());
    assert!(!nested.supports_shared_favorites());
    assert!(!root.same_history_perspective(&nested));
}
#[test]
fn scoped_graph_reads_only_pins_for_actual_repository(){
    let dir=tempfile::tempdir().unwrap();
    let root=dir.path();
    let repo=Repository::init(root).unwrap();
    let nested=root.join("nested");
    let sub=Repository::init(&nested).unwrap();
    let sig=git2::Signature::now("fixture","fixture@example.invalid").unwrap();
    for repo in [&repo,&sub]{
        let tree=repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
        let commit=repo.commit(Some("HEAD"),&sig,&sig,"fixture",&tree,&[]).unwrap();
        let commit=repo.find_commit(commit).unwrap();
        repo.branch("topic",&commit,false).unwrap();
        repo.branch("other",&commit,false).unwrap();
    }
    let options=GitHistoryOptions{
        all_branches:true,favorites_only:true,favorites:vec!["other".into()],
        git_diff_root:Some("nested".into()),
        scoped_favorites:Some(ScopedGitFavorites{directory:"nested".into(),relative_root:Some("nested".into()),scope_key:"[\"p\",\"nested\"]".into(),branches:vec!["topic".into()],confirmed:true}),
        ..Default::default()
    };
    let history=GitHistorySnapshot::load_filtered(root,&options).unwrap();
    assert_eq!(history.repository_relative_root,Some(Some("nested".into())));
    assert_eq!(history.branches.iter().filter(|row|row.favorite).map(|row|row.name.as_str()).collect::<Vec<_>>(),vec!["topic"]);
    let stale=GitHistoryOptions{scoped_favorites:Some(ScopedGitFavorites{relative_root:None,..options.scoped_favorites.clone().unwrap()}),..options.clone()};
    let stale_history=GitHistorySnapshot::load_filtered(root,&stale).unwrap();
    assert!(stale_history.branches.iter().all(|row|!row.favorite));
    let root_options=GitHistoryOptions{git_diff_root:None,..options};
    let history=GitHistorySnapshot::load_filtered(root,&root_options).unwrap();
    assert_eq!(history.repository_relative_root,Some(None));
    assert_eq!(history.branches.iter().filter(|row|row.favorite).map(|row|row.name.as_str()).collect::<Vec<_>>(),vec!["other"]);
}

#[test]
fn searchable_branch_inventory_reaches_past_old_eighty_ref_cap_without_writing_git() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let sig = git2::Signature::now("Picker", "picker@example.invalid").unwrap();
    fs::write(dir.path().join("inventory.txt"), "base").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("inventory.txt")).unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let base = repo
        .commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
        .unwrap();
    let base_commit = repo.find_commit(base).unwrap();
    for n in 0..125 {
        repo.branch(&format!("feat/search-{n:03}"), &base_commit, false)
            .unwrap();
    }
    repo.reference(
        "refs/remotes/origin/search-remote-124",
        base,
        false,
        "picker test",
    )
    .unwrap();
    // Packed refs exercise the full inventory beyond the old 2,048 cap
    // without writing thousands of loose files in the test fixture.
    let mut packed = String::from("# pack-refs with: sorted\n");
    for n in 0..2050 {
        use std::fmt::Write as _;
        writeln!(packed, "{base} refs/heads/packed/topic-{n:04}").unwrap();
    }
    for n in 0..160 {
        use std::fmt::Write as _;
        writeln!(packed, "{base} refs/tags/release-{n:03}").unwrap();
    }
    fs::write(repo.path().join("packed-refs"), packed).unwrap();
    let before = repo.head().unwrap().target();
    let loaded = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            all_branches: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(loaded.branches.len(), 2177);
    assert_eq!(loaded.tags.len(), 160);
    assert_eq!(loaded.commits[0].labels.len(), 2337);
    assert!(loaded.commits[0].labels.contains(&"packed/topic-2049".into()));
    assert!(loaded.commits[0].labels.contains(&"refs/tags/release-159".into()));
    let prepared = crate::git_graph_render::PreparedGitGraph::new(&loaded, GitMergedBranchVisibility::ShowAll, false);
    assert_eq!(prepared.rows[0].labels.len(), 2337, "projection must not duplicate tag labels");
    let query = crate::git_graph_search::GitGraphSearch::parse("release-159");
    assert_eq!(prepared.matching_indices(&query, false), vec![0]);
    let tag = GitHistorySnapshot::load_filtered(dir.path(), &GitHistoryOptions { selected_ref: Some("refs/tags/release-159".into()), ..Default::default() }).unwrap();
    assert_eq!(tag.commits[0].labels.len(), 2337, "tag perspective must retain real refs");
    assert!(!loaded.truncated, "branch count must not masquerade as truncated commit history");
    assert!(loaded.branches.iter().any(|row| row.name == "packed/topic-2049"));
    let favorite_only = GitHistorySnapshot::load_filtered(
        dir.path(), &GitHistoryOptions { favorites_only: true, ..Default::default() }
    ).unwrap();
    assert!(favorite_only.commits.is_empty());
    assert_eq!(favorite_only.branches.len(), loaded.branches.len(), "zero favorites still permits adding a new one");
    assert!(!loaded
        .branches
        .iter()
        .all(|row| row.name != "feat/search-124"));
    let last = filter_git_branch_picker(&loaded.branches, "SEARCH-124", false);
    assert_eq!(last.match_count, 1);
    assert_eq!(last.rows[0].name, "feat/search-124");
    assert!(!last.rows[0].remote);
    let remote = filter_git_branch_picker(&loaded.branches, "remote:origin/search", false);
    assert_eq!(remote.match_count, 1);
    assert!(remote.rows[0].remote);
    assert_eq!(
        filter_git_branch_picker(&loaded.branches, "remote:origin/search", true).match_count,
        0
    );
    let all = filter_git_branch_picker(&loaded.branches, "", false);
    assert_eq!(all.match_count, loaded.branches.len());
    assert_eq!(all.rows.len(), MAX_BRANCH_PICKER_ROWS);
    // Remote refs remain searchable after choosing a HEAD-only scope.
    let head_only =
        GitHistorySnapshot::load_filtered(dir.path(), &GitHistoryOptions::default()).unwrap();
    assert_eq!(
        filter_git_branch_picker(&head_only.branches, "remote:origin/search", false)
            .match_count,
        1
    );
    let selected = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            selected_ref: Some("refs/heads/feat/search-124".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(selected.commits[0].oid, base.to_string());
    assert_eq!(repo.head().unwrap().target(), before);
}

#[test]
fn progressive_history_limit_grows_past_512_and_stops_at_the_budget() {
    let mut current = 0;
    let mut pages = 0;
    while let Some(next) = next_history_limit(current) {
        assert!(next > current);
        current = next;
        pages += 1;
    }
    assert_eq!(current, MAX_HISTORY_PAGE);
    assert!(pages < 20);
    assert_eq!(MAX_HISTORY_PAGE, 32_768);
    assert_eq!(next_history_limit(8192), Some(12_288));
    assert_eq!(next_history_limit(32_768), None);
}

#[test]
fn merged_projection_matches_classic_and_preserves_real_parent_edges() {
    fn commit(id: &str, parents: &[&str], labels: &[&str]) -> GitCommitRow {
        GitCommitRow {
            oid: id.into(),
            short: id.into(),
            subject: id.into(),
            full_message: Some(Arc::from(id)),
            author: "Test".into(),
            timestamp: 0,
            parents: parents.len(),
            parent_ids: parents.iter().map(|s| (*s).into()).collect(),
            labels: labels.iter().map(|s| (*s).into()).collect(),
        }
    }
    let source = vec![
        commit("m5", &["m4", "f2"], &["main"]),
        commit("f2", &["f1"], &["merged-feature"]),
        commit("f1", &["m3"], &[]),
        commit("m4", &["m3", "g2"], &[]),
        commit("g2", &["g1"], &["refs/tags/v1.0"]),
        commit("g1", &["m2"], &[]),
        commit("m3", &["m2"], &[]),
        commit("m2", &["m1"], &[]),
        commit("m1", &[], &[]),
    ];
    let snapshot = GitHistorySnapshot {
        current: "main".into(),
        repository_relative_root:Some(None),
        branches: vec![],
        tags: vec![],
        remotes: vec![],
        commits: source.clone(),
        truncated: false,
        scanned_commits: source.len(),
        scan_limit_reached: false,
        merged_branch_refs: vec!["merged-feature".into()],
        merged_target_oid: Some("m5".into()),
        selected_tip: None,
        tracking: None,
        revision_order: None,
        revision_order_reused: false,
    };
    assert_eq!(
        snapshot.display_commits(GitMergedBranchVisibility::ShowAll)[0].parent_ids,
        vec!["m4", "f2"]
    );
    let names = snapshot.display_commits(GitMergedBranchVisibility::HideMergedNames);
    assert!(names[1].labels.is_empty());
    assert_eq!(names[0].parent_ids, vec!["m4", "f2"]);
    assert_eq!(names[4].labels, vec!["refs/tags/v1.0"]);
    let flat = snapshot.display_commits(GitMergedBranchVisibility::HideMergedGraph);
    let parents = flat
        .iter()
        .map(|r| r.parent_ids.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        parents,
        vec![
            vec!["f2"],
            vec!["f1"],
            vec!["m4"],
            vec!["g2"],
            vec!["g1"],
            vec!["m3"],
            vec!["m2"],
            vec!["m1"],
            vec![],
        ]
    );
    assert!(flat[1].labels.is_empty());
    assert_eq!(
        flat[0].parents, 2,
        "real merge parents used by commit actions"
    );
    assert_eq!(snapshot.commits[0].parent_ids, vec!["m4", "f2"]);
    assert_eq!(snapshot.commits[1].labels, vec!["merged-feature"]);
    let layout = crate::git_graph_layout::layout_git_graph(
        &flat
            .iter()
            .map(|r| crate::git_graph_layout::GraphCommit {
                oid: r.oid.clone(),
                parents: r.parent_ids.clone(),
            })
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(layout.max_lanes, 1);
    let missing = GitHistorySnapshot {
        merged_target_oid: Some("older-than-current-page".into()),
        ..snapshot
    };
    let names_fallback = missing.display_commits(GitMergedBranchVisibility::HideMergedGraph);
    assert_eq!(names_fallback[0].parent_ids, vec!["m4", "f2"]);
    assert!(names_fallback[1].labels.is_empty());
}

#[test]
fn merged_ancestry_uses_exact_branch_tips_and_never_mutates_repository() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let sig = git2::Signature::now("Ancestry", "ancestry@example.invalid").unwrap();
    fs::write(dir.path().join("state.txt"), "base").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("state.txt")).unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let base = repo
        .commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
        .unwrap();
    repo.branch("merged", &repo.find_commit(base).unwrap(), false)
        .unwrap();
    repo.branch("not-merged", &repo.find_commit(base).unwrap(), false)
        .unwrap();
    repo.reference("refs/remotes/origin/stable", base, false, "test")
        .unwrap();
    fs::write(dir.path().join("state.txt"), "separate").unwrap();
    index.add_path(Path::new("state.txt")).unwrap();
    let other_tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let separate = repo
        .commit(
            Some("refs/heads/not-merged"),
            &sig,
            &sig,
            "not-merged tip",
            &other_tree,
            &[&repo.find_commit(base).unwrap()],
        )
        .unwrap();
    fs::write(dir.path().join("state.txt"), "current").unwrap();
    index.add_path(Path::new("state.txt")).unwrap();
    let head_tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let head = repo
        .commit(
            Some("HEAD"),
            &sig,
            &sig,
            "main tip",
            &head_tree,
            &[&repo.find_commit(base).unwrap()],
        )
        .unwrap();
    let before = repo.head().unwrap().target();
    let options = GitHistoryOptions {
        all_branches: true,
        merged_visibility: GitMergedBranchVisibility::HideMergedNames,
        ..Default::default()
    };
    let loaded = GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap();
    assert_eq!(
        loaded.merged_target_oid.as_deref(),
        Some(head.to_string().as_str())
    );
    assert!(loaded.merged_branch_refs.contains(&"merged".into()));
    assert!(loaded
        .merged_branch_refs
        .contains(&"refs/remotes/origin/stable".into()));
    assert!(!loaded.merged_branch_refs.contains(&"not-merged".into()));
    assert!(!loaded.merged_branch_refs.contains(&loaded.current));
    let raw = loaded
        .commits
        .iter()
        .find(|row| row.oid == base.to_string())
        .unwrap();
    assert!(raw.labels.iter().any(|label| label == "merged"));
    let display = loaded.display_commits(GitMergedBranchVisibility::HideMergedNames);
    let visual_base = display
        .iter()
        .find(|row| row.oid == base.to_string())
        .unwrap();
    assert!(!visual_base.labels.iter().any(|label| label == "merged"));
    assert!(!visual_base
        .labels
        .iter()
        .any(|label| label == "refs/remotes/origin/stable"));
    let selected = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            merged_target_ref: Some("not-merged".into()),
            ..options.clone()
        },
    )
    .unwrap();
    assert_eq!(
        selected.merged_target_oid.as_deref(),
        Some(separate.to_string().as_str())
    );
    assert!(!selected.merged_branch_refs.contains(&loaded.current));
    assert!(selected.merged_branch_refs.contains(&"merged".into()));
    let missing = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            merged_target_ref: Some("not-merged~1".into()),
            ..options
        },
    )
    .unwrap();
    assert!(missing.merged_branch_refs.is_empty());
    assert!(missing.merged_target_oid.is_none());
    assert_eq!(repo.head().unwrap().target(), before);
}

#[test]
fn full_history_search_can_cancel_during_walk_without_changing_git_state() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let signature = git2::Signature::now("Cancel Test", "cancel@example.invalid").unwrap();
    let mut parent: Option<Oid> = None;
    for n in 0..135 {
        fs::write(dir.path().join("history.txt"), format!("{n}")).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("history.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let parents = parent
            .map(|id| vec![repo.find_commit(id).unwrap()])
            .unwrap_or_default();
        parent = Some(
            repo.commit(
                Some("HEAD"),
                &signature,
                &signature,
                &format!("revision {n}"),
                &tree,
                &parents.iter().collect::<Vec<_>>(),
            )
            .unwrap(),
        );
    }
    let original_head = repo.head().unwrap().target();
    let original_file = fs::read(dir.path().join("history.txt")).unwrap();
    let calls = Cell::new(0);
    let options = GitHistoryOptions {
        search_query: Some("message:this-will-not-match".into()),
        ..Default::default()
    };
    let error = GitHistorySnapshot::load_filtered_cancellable(dir.path(), &options, || {
        calls.set(calls.get() + 1);
        calls.get() > 40
    })
    .unwrap_err();
    assert_eq!(error, "Git Graph history scan cancelled");
    assert!(calls.get() > 40);
    assert_eq!(repo.head().unwrap().target(), original_head);
    assert_eq!(
        fs::read(dir.path().join("history.txt")).unwrap(),
        original_file
    );
    assert!(repo.statuses(None).unwrap().is_empty());
}

#[test]
fn pre_cancelled_history_scan_never_opens_repository() {
    let options = GitHistoryOptions::default();
    let error = GitHistorySnapshot::load_filtered_cancellable(
        Path::new("this-repository-does-not-exist"),
        &options,
        || true,
    )
    .unwrap_err();
    assert_eq!(error, "Git Graph history scan cancelled");
}

#[test]
fn bounded_history_load_more_includes_older_commits_without_moving_head() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let sig = git2::Signature::now("History", "history@example.invalid").unwrap();
    let mut index = repo.index().unwrap();
    let mut parent: Option<git2::Oid> = None;
    for n in 0..110 {
        fs::write(dir.path().join("history.txt"), format!("revision {n}\n")).unwrap();
        index.add_path(Path::new("history.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let parents = parent
            .map(|oid| vec![repo.find_commit(oid).unwrap()])
            .unwrap_or_default();
        parent = Some(
            repo.commit(
                Some("HEAD"),
                &sig,
                &sig,
                &format!("revision {n}"),
                &tree,
                &parents.iter().collect::<Vec<_>>(),
            )
            .unwrap(),
        );
    }
    let before = repo.head().unwrap().target();
    let normal = GitHistorySnapshot::load(dir.path()).unwrap();
    assert_eq!(normal.commits.len(), MAX_HISTORY);
    assert!(normal.truncated);
    assert_eq!(normal.revision_order.as_ref().unwrap().oids.len(), 110);
    let expanded = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            max_commits: 192,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(expanded.commits.len(), 110);
    assert!(!expanded.truncated);
    assert_eq!(normal.commits[0].oid, expanded.commits[0].oid);
    assert_eq!(repo.head().unwrap().target(), before);

    let options = GitHistoryOptions {
        max_commits: 192,
        ..Default::default()
    };
    let (reused_page, reused) = GitHistorySnapshot::load_filtered_with_reuse(
        dir.path(), &options, Some(&normal), || false,
    ).unwrap();
    assert_eq!(reused, MAX_HISTORY);
    assert!(reused_page.revision_order_reused);
    assert!(Arc::ptr_eq(normal.revision_order.as_ref().unwrap(), reused_page.revision_order.as_ref().unwrap()));
    assert_eq!(reused_page.commits, expanded.commits);
    assert_eq!(reused_page.scanned_commits, expanded.scanned_commits);
    assert_eq!(reused_page.truncated, expanded.truncated);

    // Labels must come from current refs, not the retained page.
    let old_tip = Oid::from_str(&normal.commits[0].oid).unwrap();
    let older_tip = Oid::from_str(&normal.commits[5].oid).unwrap();
    repo.reference("refs/tags/page-marker", old_tip, false, "test").unwrap();
    let tagged_page = GitHistorySnapshot::load(dir.path()).unwrap();
    assert!(tagged_page.commits[0].labels.contains(&"refs/tags/page-marker".into()));
    repo.reference("refs/tags/page-marker", older_tip, true, "test").unwrap();
    let (relabeled, reused) = GitHistorySnapshot::load_filtered_with_reuse(
        dir.path(), &options, Some(&tagged_page), || false,
    ).unwrap();
    assert_eq!(reused, MAX_HISTORY);
    assert!(relabeled.revision_order_reused);
    assert!(!relabeled.commits[0].labels.contains(&"refs/tags/page-marker".into()));
    assert!(relabeled.commits[5].labels.contains(&"refs/tags/page-marker".into()));
    assert_eq!(relabeled.commits, GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap().commits);

    // Searches and path history continue to inspect real commit objects.
    for filtered in [
        GitHistoryOptions {search_query:Some("message:revision".into()), ..options.clone()},
        GitHistoryOptions {file_path:Some("history.txt".into()), ..options.clone()},
    ] {
        let (result, reused) = GitHistorySnapshot::load_filtered_with_reuse(
            dir.path(), &filtered, Some(&normal), || false,
        ).unwrap();
        assert_eq!(reused, 0);
        assert!(!result.revision_order_reused);
        assert!(result.revision_order.is_none());
        assert_eq!(result.commits, GitHistorySnapshot::load_filtered(dir.path(), &filtered).unwrap().commits);
    }
    let calls = Cell::new(0);
    let error = GitHistorySnapshot::load_filtered_reusing_cancellable(
        dir.path(), &options, Some(&normal), || {
            calls.set(calls.get()+1);
            calls.get()>40
        },
    ).unwrap_err();
    assert_eq!(error, "Git Graph history scan cancelled");
    assert_eq!(repo.head().unwrap().target(), before);

    // Changing the selected walk roots must invalidate even when the
    // added branch was already reachable from HEAD.
    let all_initial = GitHistoryOptions { all_branches: true, ..Default::default() };
    let all_expanded = GitHistoryOptions { all_branches: true, ..options.clone() };
    let old_all = GitHistorySnapshot::load_filtered(dir.path(), &all_initial).unwrap();
    repo.branch("older-alias", &repo.find_commit(older_tip).unwrap(), false).unwrap();
    let (new_all, _) = GitHistorySnapshot::load_filtered_with_reuse(
        dir.path(), &all_expanded, Some(&old_all), || false,
    ).unwrap();
    assert!(!new_all.revision_order_reused);
    assert_eq!(new_all.commits, GitHistorySnapshot::load_filtered(dir.path(), &all_expanded).unwrap().commits);

    // Special graph-altering metadata always disables cached ordering.
    let replacement = format!("refs/replace/{old_tip}");
    repo.reference(&replacement, older_tip, false, "test").unwrap();
    let (replaced, reused) = GitHistorySnapshot::load_filtered_with_reuse(
        dir.path(), &options, Some(&normal), || false,
    ).unwrap();
    assert_eq!(reused, 0);
    assert!(!replaced.revision_order_reused);
    assert!(replaced.revision_order.is_none());
    repo.find_reference(&replacement).unwrap().delete().unwrap();

    let grafts = repo.path().join("info/grafts");
    fs::create_dir_all(grafts.parent().unwrap()).unwrap();
    fs::write(&grafts, "").unwrap();
    let (grafted, reused) = GitHistorySnapshot::load_filtered_with_reuse(
        dir.path(), &options, Some(&normal), || false,
    ).unwrap();
    assert_eq!(reused, 0);
    assert!(grafted.revision_order.is_none());
    fs::remove_file(grafts).unwrap();

    // A newly committed HEAD changes walk order; do not append to stale history.
    let parent = repo.find_commit(old_tip).unwrap();
    let tree = parent.tree().unwrap();
    let new_head = repo.commit(Some("HEAD"), &sig, &sig, "new revision", &tree, &[&parent]).unwrap();
    let (changed, reused) = GitHistorySnapshot::load_filtered_with_reuse(
        dir.path(), &options, Some(&normal), || false,
    ).unwrap();
    assert_eq!(reused, 0);
    assert!(!changed.revision_order_reused);
    assert_eq!(changed.commits[0].oid, new_head.to_string());
    assert_eq!(changed.commits, GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap().commits);
    assert_eq!(repo.head().unwrap().target(), Some(new_head));
}

#[test]
fn shared_ref_objects_retain_distinct_labels_and_exact_head() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let options = GitHistoryOptions { all_branches: true, ..Default::default() };
    let unborn = GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap();
    assert!(unborn.branches.is_empty());
    assert!(unborn.commits.is_empty());

    let sig = git2::Signature::now("Ref Test", "refs@example.invalid").unwrap();
    let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
    let tip = repo.commit(Some("HEAD"), &sig, &sig, "shared tip", &tree, &[]).unwrap();
    let head_name = repo.head().unwrap().shorthand().unwrap().to_owned();
    let commit = repo.find_commit(tip).unwrap();
    repo.branch("alias", &commit, false).unwrap();
    repo.reference("refs/remotes/origin/alias", tip, false, "test").unwrap();
    repo.reference("refs/tags/lightweight", tip, false, "test").unwrap();
    let tag = repo.tag("annotated", commit.as_object(), &sig, "tag", false).unwrap();
    let blob = repo.blob(b"not a commit").unwrap();
    repo.reference("refs/tags/noncommit", blob, false, "test").unwrap();

    let loaded = GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap();
    assert_eq!(loaded.branches.len(), 3);
    assert_eq!(loaded.branches.iter().filter(|row| row.current).count(), 1);
    assert_eq!(loaded.branches[0].name, head_name);
    assert!(loaded.branches[0].current);
    assert!(loaded.branches.iter().all(|row| row.oid == tip.to_string()));
    assert_eq!(loaded.tags.len(), 2);
    assert!(loaded.tags.iter().any(|row| row.name == "annotated" && row.object_oid == tag.to_string()));
    assert!(loaded.tags.iter().all(|row| row.oid == tip.to_string()));
    assert_eq!(loaded.commits.len(), 1);
    let labels = &loaded.commits[0].labels;
    for label in [head_name.as_str(), "alias", "refs/remotes/origin/alias", "refs/tags/lightweight", "refs/tags/annotated"] {
        assert!(labels.iter().any(|value| value == label), "missing {label}");
    }
    assert_eq!(labels.len(), 5);

    repo.set_head_detached(tip).unwrap();
    let detached = GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap();
    assert!(detached.branches.iter().all(|row| !row.current));
    assert_eq!(detached.commits.len(), 1);
    assert_eq!(detached.commits[0].oid, tip.to_string());
}

#[test]
#[ignore = "opt-in read-only benchmark on a real repository"]
fn benchmark_git_history_page_reuse() {
    use std::time::{Duration, Instant};
    let root = std::env::var_os("ALERA_HISTORY_BENCH_REPO")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf());
    let old_options = GitHistoryOptions {
        max_commits: 2048,
        ..Default::default()
    };
    let new_options = GitHistoryOptions {
        max_commits: 3072,
        ..old_options.clone()
    };
    let previous = GitHistorySnapshot::load_filtered(&root, &old_options).unwrap();
    assert_eq!(previous.commits.len(), old_options.max_commits);
    assert!(previous.truncated);
    let measure = |old: Option<&GitHistorySnapshot>| {
        let started = Instant::now();
        let (snapshot, reused) = GitHistorySnapshot::load_filtered_with_reuse(
            &root, &new_options, old, || false,
        ).unwrap();
        (snapshot, reused, started.elapsed())
    };
    let (warm, _, _) = measure(None);
    let (warm_cached, reused, _) = measure(Some(&previous));
    assert_eq!(warm.commits.len(), new_options.max_commits);
    assert_eq!(warm.commits, warm_cached.commits);
    assert_eq!(reused, old_options.max_commits);
    assert!(warm_cached.revision_order_reused, "benchmark repository must allow revision-order reuse");
    let mut full = Vec::<Duration>::new();
    let mut cached = Vec::<Duration>::new();
    for sample in 0..5 {
        let (a, b) = if sample % 2 == 0 {
            let a = measure(None);
            let b = measure(Some(&previous));
            (a, b)
        } else {
            let b = measure(Some(&previous));
            let a = measure(None);
            (a, b)
        };
        assert_eq!(a.0.commits, b.0.commits);
        assert_eq!(a.0.scanned_commits, b.0.scanned_commits);
        assert_eq!(a.1, 0);
        assert_eq!(b.1, previous.commits.len());
        assert!(b.0.revision_order_reused);
        full.push(a.2);
        cached.push(b.2);
    }
    full.sort();
    cached.sort();
    println!(
        "history_page_bench old={} new={} reused={} samples={} full_median_ms={:.3} cached_median_ms={:.3}",
        previous.commits.len(), warm.commits.len(), reused, full.len(),
        full[full.len()/2].as_secs_f64()*1000.,
        cached[cached.len()/2].as_secs_f64()*1000.,
    );
}

#[test]
fn explicit_full_history_search_finds_old_subject_and_message_body_beyond_page_limit() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let sig = git2::Signature::now("Search Author", "search@example.invalid").unwrap();
    let mut parent: Option<Oid> = None;
    let mut expected = Vec::new();
    for n in 0..530 {
        fs::write(dir.path().join("history.txt"), format!("{n}\n")).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("history.txt")).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let parents = parent
            .map(|oid| vec![repo.find_commit(oid).unwrap()])
            .unwrap_or_default();
        let message = match n {
            0 => "ancient-needle in first subject",
            1 => "second commit\n\nancient-needle hidden in body",
            _ => "ordinary revision",
        };
        let oid = repo
            .commit(
                Some("HEAD"),
                &sig,
                &sig,
                message,
                &tree,
                &parents.iter().collect::<Vec<_>>(),
            )
            .unwrap();
        if n < 2 {
            expected.push(oid.to_string());
        }
        parent = Some(oid);
    }
    let head_before = repo.head().unwrap().target();
    let default = GitHistorySnapshot::load(dir.path()).unwrap();
    assert_eq!(default.commits.len(), MAX_HISTORY);
    let found = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            search_query: Some("message:ancient-needle".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(found.commits.len(), 2);
    assert!(expected
        .iter()
        .all(|oid| found.commits.iter().any(|row| &row.oid == oid)));
    assert_eq!(found.scanned_commits, 530);
    assert!(!found.scan_limit_reached);
    assert!(!found.truncated);
    assert_eq!(repo.head().unwrap().target(), head_before);
    assert!(GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            search_query: Some("branch:".into()),
            ..Default::default()
        },
    )
    .is_err());
}

#[test]
fn current_branch_perspective_excludes_divergent_local_branch() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let sig = git2::Signature::now("Perspective", "perspective@example.invalid").unwrap();
    fs::write(dir.path().join("scope.txt"), "base\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("scope.txt")).unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let base = repo
        .commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
        .unwrap();
    repo.branch("topic", &repo.find_commit(base).unwrap(), false)
        .unwrap();
    fs::write(dir.path().join("scope.txt"), "topic only\n").unwrap();
    index.add_path(Path::new("scope.txt")).unwrap();
    let topic_tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let topic = repo
        .commit(
            Some("refs/heads/topic"),
            &sig,
            &sig,
            "topic-only",
            &topic_tree,
            &[&repo.find_commit(base).unwrap()],
        )
        .unwrap();
    let current =
        GitHistorySnapshot::load_filtered(dir.path(), &GitHistoryOptions::default()).unwrap();
    assert!(current
        .commits
        .iter()
        .any(|row| row.oid == base.to_string()));
    assert!(!current
        .commits
        .iter()
        .any(|row| row.oid == topic.to_string()));
    assert!(current.branches.iter().any(|row| row.name == "topic"));
    let all = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            all_branches: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(all.commits.iter().any(|row| row.oid == topic.to_string()));
}

#[test]
fn history_compare_and_commit_preview_are_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    fs::write(dir.path().join("中文.txt"), "first\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("中文.txt")).unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
    let first = repo
        .commit(Some("HEAD"), &sig, &sig, "first", &tree, &[])
        .unwrap();
    repo.branch("feature", &repo.find_commit(first).unwrap(), false)
        .unwrap();
    repo.tag_lightweight(
        "v1.0.0",
        repo.find_commit(first).unwrap().as_object(),
        false,
    )
    .unwrap();
    drop(tree);
    fs::write(dir.path().join("中文.txt"), "second\n").unwrap();
    index.add_path(Path::new("中文.txt")).unwrap();
    let next = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let second = repo
        .commit(
            Some("HEAD"),
            &sig,
            &sig,
            "second",
            &next,
            &[&repo.find_commit(first).unwrap()],
        )
        .unwrap();
    repo.reference(
        "refs/remotes/origin/feature",
        second,
        false,
        "disposable fixture remote branch",
    )
    .unwrap();
    drop(next);
    drop(index);
    let snapshot = GitHistorySnapshot::load(dir.path()).unwrap();
    assert_eq!(snapshot.commits.len(), 2);
    assert_eq!(snapshot.branches.len(), 3);
    assert!(snapshot.branches.iter().any(|branch| branch.remote));
    assert_eq!(snapshot.tags.len(), 1);
    assert_eq!(snapshot.tags[0].name, "v1.0.0");
    assert_eq!(snapshot.tags[0].oid, first.to_string());
    let tagged = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            selected_ref: Some("refs/tags/v1.0.0".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(tagged.commits.len(), 1);
    assert_eq!(tagged.commits[0].oid, first.to_string());
    assert!(GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            selected_ref: Some("refs/tags/no-such-tag".into()),
            ..Default::default()
        },
    )
    .is_err());
    assert!(snapshot
        .commits
        .iter()
        .any(|row| row.oid == second.to_string() && row.parent_ids == vec![first.to_string()]));
    let all = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            all_branches: true,
            favorites: vec!["feature".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(all.branches.len(), 3);
    assert!(all
        .branches
        .iter()
        .any(|row| row.remote && row.name == "origin/feature"));
    assert!(all
        .branches
        .iter()
        .any(|row| row.favorite && row.name == "feature"));
    assert!(all.branches[0].current, "current ref must lead Git Graph");
    assert_eq!(
        all.branches[1].name, "feature",
        "starred branch follows HEAD before other refs"
    );
    let focused = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            favorites_only: true,
            selected_ref: Some("feature".into()),
            favorites: vec!["feature".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(focused.branches.len(), 3, "favorite perspective must not hide the branch picker inventory");
    assert_eq!(focused.branches.iter().filter(|row| row.favorite).count(), 1);
    assert_eq!(
        focused.commits.len(),
        1,
        "filter must not include unfavorited HEAD"
    );
    assert_eq!(focused.commits[0].oid, first.to_string());
    let remote = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            all_branches: true,
            selected_ref: Some("refs/remotes/origin/feature".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(remote.commits[0].oid, second.to_string());
    // History Tab's exact remote-branch perspective is a single ref,
    // independent of the all-branches graph switch. Raw ambiguous names
    // must still be rejected (see below).
    let focused_remote = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            selected_ref: Some("refs/remotes/origin/feature".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(focused_remote.commits[0].oid, second.to_string());
    assert!(focused_remote
        .branches
        .iter()
        .any(|row| row.remote && row.name == "origin/feature"));
    let favorite_remote = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            favorites_only: true,
            favorites: vec!["refs/remotes/origin/feature".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(favorite_remote.branches.len(), 3);
    assert!(favorite_remote.branches.iter().any(|row| row.remote && row.favorite));
    assert!(
        GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                selected_ref: Some("origin/feature".into()),
                ..Default::default()
            },
        )
        .is_err(),
        "remote shorthand must not bypass exact refs/remotes/ validation"
    );
    assert!(
        GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                selected_ref: Some("feature~1".into()),
                ..Default::default()
            },
        )
        .is_err(),
        "MCP cannot smuggle a revspec into branch selection"
    );
    assert!(preview_commit(dir.path(), &second.to_string())
        .unwrap()
        .contains("+second"));
    assert!(compare_local_branch(dir.path(), "feature")
        .unwrap()
        .contains("0 ahead / 1 behind"));
    let ref_comparison = compare_git_refs(dir.path(), "feature", "HEAD", None).unwrap();
    assert!(ref_comparison.contains("Compare feature..HEAD"));
    assert!(ref_comparison.contains("+second"));
    assert!(compare_git_refs(dir.path(), "../unsafe", "HEAD", None).is_err());
    assert!(compare_git_refs(dir.path(), "feature", "missing", None).is_err());
    assert!(compare_git_refs(dir.path(), "feature", "HEAD", Some("../outside")).is_err());
    assert!(preview_commit(dir.path(), "../invalid").is_err());
    assert!(compare_local_branch(dir.path(), "unknown").is_err());
    assert_eq!(repo.head().unwrap().peel_to_commit().unwrap().id(), second);
    assert_eq!(
        fs::read_to_string(dir.path().join("中文.txt")).unwrap(),
        "second\n"
    );
}

#[test]
fn file_scoped_git_graph_only_lists_matching_commits_and_refuses_path_escape() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::create_dir_all(dir.path().join("docs")).unwrap();
    let signature = git2::Signature::now("Native Scope Test", "scope@example.invalid").unwrap();
    for (path, text, message) in [
        ("src/entry.rs", "first\n", "initial source"),
        ("docs/notes.md", "doc\n", "documentation change"),
        ("src/entry.rs", "second\n", "source change"),
    ] {
        fs::write(dir.path().join(path), text).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new(path)).unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let parents = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
        if let Some(parent) = parents.as_ref() {
            repo.commit(
                Some("HEAD"),
                &signature,
                &signature,
                message,
                &tree,
                &[parent],
            )
            .unwrap();
        } else {
            repo.commit(Some("HEAD"), &signature, &signature, message, &tree, &[])
                .unwrap();
        }
    }
    let before_head = repo.head().unwrap().target();
    let source = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            file_path: Some("src/entry.rs".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(source.commits.len(), 2);
    assert!(source
        .commits
        .iter()
        .all(|commit| commit.subject.contains("source")));
    let subtree = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            git_diff_root: Some("src".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(subtree.commits.len(), 2);
    let selected = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            git_diff_root: Some("src".into()),
            file_path: Some("src/entry.rs".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(selected.commits.len(), 2);
    for options in [
        GitHistoryOptions {
            git_diff_root: Some("../outside".into()),
            ..Default::default()
        },
        GitHistoryOptions {
            file_path: Some("../outside.txt".into()),
            ..Default::default()
        },
        GitHistoryOptions {
            file_path: Some("docs/not-found.md".into()),
            ..Default::default()
        },
        GitHistoryOptions {
            git_diff_root: Some("src".into()),
            file_path: Some("docs/notes.md".into()),
            ..Default::default()
        },
    ] {
        assert!(GitHistorySnapshot::load_filtered(dir.path(), &options).is_err());
    }
    assert_eq!(repo.head().unwrap().target(), before_head);
    assert_eq!(
        fs::read_to_string(dir.path().join("src/entry.rs")).unwrap(),
        "second\n"
    );
}

/// A file's Git identity can outlive both its pathname and the on-disk
/// file. No real user repository is touched by this test.
#[test]
fn file_history_follows_first_parent_renames_and_deleted_paths() {
    fn commit_file(repo: &Repository, add: &[&str], remove: &[&str], message: &str) -> Oid {
        let mut index = repo.index().unwrap();
        for path in remove {
            index.remove_path(Path::new(path)).unwrap();
        }
        for path in add {
            index.add_path(Path::new(path)).unwrap();
        }
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Native Rename Test", "rename@example.invalid").unwrap();
        let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
        if let Some(parent) = parent.as_ref() {
            repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[parent])
                .unwrap()
        } else {
            repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &[])
                .unwrap()
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::create_dir_all(dir.path().join("docs")).unwrap();
    fs::write(dir.path().join("src/old.txt"), "hello\n").unwrap();
    commit_file(&repo, &["src/old.txt"], &[], "created old path");
    fs::write(dir.path().join("src/old.txt"), "hello\nworld\n").unwrap();
    commit_file(&repo, &["src/old.txt"], &[], "modified old path");
    fs::rename(
        dir.path().join("src/old.txt"),
        dir.path().join("src/new.txt"),
    )
    .unwrap();
    commit_file(
        &repo,
        &["src/new.txt"],
        &["src/old.txt"],
        "renamed old to new",
    );
    fs::write(dir.path().join("docs/readme.md"), "unrelated\n").unwrap();
    commit_file(&repo, &["docs/readme.md"], &[], "unrelated documentation");
    fs::write(dir.path().join("src/new.txt"), "hello\nworld\nthird\n").unwrap();
    commit_file(&repo, &["src/new.txt"], &[], "modified new path");

    let renamed = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            file_path: Some("src/new.txt".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        renamed
            .commits
            .iter()
            .map(|row| row.subject.as_str())
            .collect::<Vec<_>>(),
        vec![
            "modified new path",
            "renamed old to new",
            "modified old path",
            "created old path",
        ]
    );

    fs::remove_file(dir.path().join("src/new.txt")).unwrap();
    commit_file(&repo, &[], &["src/new.txt"], "deleted renamed file");
    fs::write(dir.path().join("docs/readme.md"), "unrelated newer\n").unwrap();
    commit_file(&repo, &["docs/readme.md"], &[], "newest documentation");

    let deleted = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            file_path: Some("src/new.txt".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        deleted
            .commits
            .iter()
            .map(|row| row.subject.as_str())
            .collect::<Vec<_>>(),
        vec![
            "deleted renamed file",
            "modified new path",
            "renamed old to new",
            "modified old path",
            "created old path",
        ]
    );
    let old = GitHistorySnapshot::load_filtered(
        dir.path(),
        &GitHistoryOptions {
            file_path: Some("src/old.txt".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(old
        .commits
        .iter()
        .any(|row| row.subject == "modified old path"));
    assert!(!old
        .commits
        .iter()
        .any(|row| row.subject == "modified new path"));
    assert!(
        GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                file_path: Some("src/never-existed.txt".into()),
                ..Default::default()
            },
        )
        .is_err(),
        "An unknown deleted path must fail rather than display empty success"
    );
    assert!(
        GitHistorySnapshot::load_filtered(
            dir.path(),
            &GitHistoryOptions {
                git_diff_root: Some("docs".into()),
                file_path: Some("src/old.txt".into()),
                ..Default::default()
            },
        )
        .is_err(),
        "Historical file paths cannot escape the requested Git root"
    );
    assert_eq!(
        repo.head()
            .unwrap()
            .peel_to_commit()
            .unwrap()
            .summary()
            .unwrap(),
        Some("newest documentation")
    );
}

#[test]
fn both_forms_of_a_remote_favorite_are_one_star_and_never_that_of_a_local_branch() {
    const FULL: &str = "refs/remotes/origin/topic";
    const SHORT: &str = "origin/topic";
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    let none = |_: &str| false;
    let local = |name: &str| name == SHORT;
    for stored in [names(&[SHORT]), names(&[FULL]), names(&[SHORT, FULL])] {
        assert!(is_favorite_branch(&stored, FULL, none));
        let mut all = stored.clone();
        all.push("main".into());
        assert_eq!(toggled_favorite_branches(&all, FULL, none), ["main"]);
    }
    assert_eq!(toggled_favorite_branches(&names(&["main"]), FULL, none), ["main", SHORT]);
    // With a local branch of that name, the short form belongs to it.
    let short = names(&[SHORT]);
    assert!(is_favorite_branch(&short, SHORT, local));
    assert!(!is_favorite_branch(&short, FULL, local));
    assert!(!is_favorite_branch(&names(&[FULL]), SHORT, local));
    assert_eq!(toggled_favorite_branches(&short, FULL, local), [SHORT, FULL]);
    assert_eq!(toggled_favorite_branches(&names(&[SHORT, FULL]), FULL, local), [SHORT]);
    assert_eq!(toggled_favorite_branches(&names(&[SHORT, FULL]), SHORT, local), [FULL]);
}

#[test]
fn favorites_only_history_reads_the_short_name_of_a_remote_branch() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let who = git2::Signature::now("fixture", "fixture@example.invalid").unwrap();
    let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
    let base = repo.commit(Some("HEAD"), &who, &who, "base", &tree, &[]).unwrap();
    let base = repo.find_commit(base).unwrap();
    let remote = repo.commit(Some("refs/remotes/origin/topic"), &who, &who, "remote", &tree, &[]).unwrap();
    let options = GitHistoryOptions {
        favorites_only: true, favorites: vec!["origin/topic".into()], ..Default::default()
    };
    let starred = |rows: &[GitBranchRow]| rows.iter().filter(|row| row.favorite)
        .map(|row| (row.name.clone(), row.remote)).collect::<Vec<_>>();
    let mut history = GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap();
    assert_eq!(starred(&history.branches), [("origin/topic".to_owned(), true)]);
    assert_eq!(history.commits[0].oid, remote.to_string());
    mark_favorite_branches(&mut history.branches, &[]);
    assert!(starred(&history.branches).is_empty());
    mark_favorite_branches(&mut history.branches, &options.favorites);
    assert_eq!(starred(&history.branches), [("origin/topic".to_owned(), true)]);

    repo.branch("origin/topic", &base, false).unwrap();
    let mut history = GitHistorySnapshot::load_filtered(dir.path(), &options).unwrap();
    assert_eq!(starred(&history.branches), [("origin/topic".to_owned(), false)]);
    assert_eq!(history.commits.len(), 1);
    assert_eq!(history.commits[0].oid, base.id().to_string());
    mark_favorite_branches(&mut history.branches, &options.favorites);
    assert_eq!(starred(&history.branches), [("origin/topic".to_owned(), false)]);
}
