use super::*;

#[test]
fn mobile_git_branch_history_and_diff_are_scoped_to_actual_refs() {
    use super::{
        workspace_git_compare_scoped, workspace_git_history_scoped,
        workspace_git_revision_patch_scoped, MobileGitBranchScope,
    };
    use serde_json::Value;
    let directory = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(directory.path()).unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    let path = Path::new("notes.txt");
    let sig = git2::Signature::now("Mobile Test", "mobile@test.invalid").unwrap();
    let mut index = repo.index().unwrap();
    let mut make_tree = |content: &str| {
        std::fs::write(root.join(path), content).unwrap();
        index.add_path(path).unwrap();
        index.write().unwrap();
        repo.find_tree(index.write_tree().unwrap()).unwrap()
    };
    let tree = make_tree("base\n");
    let base = repo
        .commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
        .unwrap();
    let parent = repo.find_commit(base).unwrap();
    let local = repo
        .commit(None, &sig, &sig, "local", &make_tree("local\n"), &[&parent])
        .unwrap();
    let remote = repo
        .commit(
            None,
            &sig,
            &sig,
            "remote",
            &make_tree("remote\n"),
            &[&parent],
        )
        .unwrap();
    let hidden = repo
        .commit(None, &sig, &sig, "tag only", &make_tree("tag\n"), &[])
        .unwrap();
    repo.reference("refs/heads/feature/local", local, true, "test")
        .unwrap();
    repo.reference("refs/remotes/origin/feature/remote", remote, true, "test")
        .unwrap();
    repo.reference_symbolic(
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/feature/remote",
        true,
        "test",
    )
    .unwrap();
    repo.reference("refs/tags/hidden", hidden, true, "test")
        .unwrap();
    let ids = |history: &Value| {
        history["commits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|commit| commit["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let head = workspace_git_history(&root, 100).unwrap();
    assert_eq!(ids(&head), vec![base.to_string()]);
    let all = workspace_git_history_scoped(&root, 100, MobileGitBranchScope::All, &[]).unwrap();
    let all_ids = ids(&all);
    assert_eq!(all_ids.len(), 3);
    assert_eq!(all_ids.last().unwrap(), &base.to_string());
    assert!(all_ids.contains(&local.to_string()) && all_ids.contains(&remote.to_string()));
    assert_eq!(all["branchScope"], "all");
    assert_eq!(all["refs"].as_array().unwrap().len(), 3);
    assert!(!all["refs"].to_string().contains("origin/HEAD"));
    assert_eq!(all["truncated"], false);
    let recent = workspace_git_history_scoped(&root, 1, MobileGitBranchScope::All, &[]).unwrap();
    assert_eq!(recent["truncated"], true);
    assert_eq!(ids(&recent).len(), 1);
    let local_history =
        workspace_git_history_scoped(&root, 100, MobileGitBranchScope::Local, &[]).unwrap();
    assert_eq!(
        ids(&local_history),
        vec![local.to_string(), base.to_string()]
    );
    let remote_history =
        workspace_git_history_scoped(&root, 100, MobileGitBranchScope::Remote, &[]).unwrap();
    assert_eq!(
        ids(&remote_history),
        vec![remote.to_string(), base.to_string()]
    );
    assert_eq!(remote_history["refs"][0]["remote"], true);
    let favorites = workspace_git_history_scoped(
        &root,
        100,
        MobileGitBranchScope::Favorites,
        &["feature/local".into(), "missing".into()],
    )
    .unwrap();
    assert_eq!(ids(&favorites), vec![local.to_string(), base.to_string()]);
    assert_eq!(favorites["refs"][0]["favorite"], true);
    let empty =
        workspace_git_history_scoped(&root, 100, MobileGitBranchScope::Favorites, &[]).unwrap();
    assert!(ids(&empty).is_empty());
    // Many aliases of HEAD must not change the traversed commits, and
    // favorite lookup must retain exact local-name semantics.
    for n in 0..128 {
        repo.reference(&format!("refs/heads/alias/{n:03}"), base, true, "test")
            .unwrap();
    }
    let favorite_names = vec![
        "feature/local".into(),
        "feature/local".into(),
        "alias/007".into(),
        "origin/feature/remote".into(),
        "missing".into(),
    ];
    let aliases =
        workspace_git_history_scoped(&root, 100, MobileGitBranchScope::All, &favorite_names)
            .unwrap();
    let alias_ids = ids(&aliases);
    assert_eq!(alias_ids.len(), 3);
    assert_eq!(alias_ids.last().unwrap(), &base.to_string());
    assert!(alias_ids.contains(&local.to_string()) && alias_ids.contains(&remote.to_string()));
    let rows = aliases["refs"].as_array().unwrap();
    assert_eq!(rows.len(), 131);
    let favorites = rows
        .iter()
        .filter(|row| row["favorite"] == true)
        .map(|row| row["name"].as_str().unwrap())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(
        favorites,
        std::collections::HashSet::from(["feature/local", "alias/007"])
    );
    let favorites =
        workspace_git_history_scoped(&root, 100, MobileGitBranchScope::Favorites, &favorite_names)
            .unwrap();
    assert_eq!(ids(&favorites), vec![local.to_string(), base.to_string()]);
    assert_eq!(favorites["refs"].as_array().unwrap().len(), 2);
    assert!(workspace_git_compare(&root, Some(&base.to_string()), &remote.to_string()).is_err());
    let comparison =
        workspace_git_compare_scoped(&root, Some(&local.to_string()), &remote.to_string(), true)
            .unwrap();
    assert_eq!(comparison["includeBranches"], true);
    assert_eq!(comparison["items"][0]["relativePath"], "notes.txt");
    let patch = workspace_git_revision_patch_scoped(
        &root,
        Some(&local.to_string()),
        &remote.to_string(),
        "notes.txt",
        true,
        true,
    )
    .unwrap();
    assert_eq!(patch["includeBranches"], true);
    assert!(patch["patch"].as_str().unwrap().contains("+remote"));
    assert!(workspace_git_compare_scoped(&root, None, &hidden.to_string(), true).is_err());
    assert!(workspace_git_compare_scoped(&root, None, "refs/tags/hidden", true).is_err());
    assert!(workspace_git_revision_patch_scoped(
        &root,
        None,
        &hidden.to_string(),
        "notes.txt",
        false,
        true
    )
    .is_err());
    // Only an explicitly reviewed exact tag unlocks tag-only history and
    // comparisons. The original branch-scoped requests remain unchanged.
    let tag =
        json!({"name":"hidden","objectOid":hidden.to_string(),"commitOid":hidden.to_string()});
    use super::{workspace_git_history_page, MobileGitHistoryPage};
    let selected = MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"selectedTag":tag}),
        MobileGitBranchScope::All,
    )
    .unwrap();
    let tag_history =
        workspace_git_history_page(&root, 1, MobileGitBranchScope::All, &[], &selected).unwrap();
    assert_eq!(ids(&tag_history), vec![hidden.to_string()]);
    assert_eq!(tag_history["selectedTag"], tag);
    assert_eq!(tag_history["refs"][0]["name"], "tag: hidden");
    let parsed_tag = selected.selected_tag.as_ref().unwrap();
    let comparison = super::workspace_git_compare_with_tag(
        &root,
        None,
        &hidden.to_string(),
        false,
        Some(parsed_tag),
    )
    .unwrap();
    assert_eq!(comparison["selectedTag"], tag);
    let patch = super::workspace_git_revision_patch_with_tag(
        &root,
        None,
        &hidden.to_string(),
        "notes.txt",
        false,
        false,
        Some(parsed_tag),
    )
    .unwrap();
    assert!(patch["patch"].as_str().unwrap().contains("+tag"));
    assert!(MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"selectedTag":tag,"selectedBranch":{"name":"main","remote":false}}),
        MobileGitBranchScope::All
    )
    .is_err());
    repo.reference("refs/tags/hidden", base, true, "moved")
        .unwrap();
    assert!(
        workspace_git_history_page(&root, 100, MobileGitBranchScope::All, &[], &selected).is_err()
    );
    assert!(super::workspace_git_compare_with_tag(
        &root,
        None,
        &hidden.to_string(),
        false,
        Some(parsed_tag)
    )
    .is_err());
    assert!(MobileGitBranchScope::from_payload(&json!({"branchScope":"refs/heads/main"})).is_err());
}

#[test]
fn mobile_git_history_pages_preserve_prefix_and_detect_ref_changes() {
    use super::{workspace_git_history_page, MobileGitBranchScope, MobileGitHistoryPage};
    let directory = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(directory.path()).unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    let sig = git2::Signature::now("Mobile Test", "mobile@test.invalid").unwrap();
    let tree_id = repo.treebuilder(None).unwrap().write().unwrap();
    let tree = repo.find_tree(tree_id).unwrap();
    let mut tip = repo
        .commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
        .unwrap();
    for n in 1..105 {
        let parent = repo.find_commit(tip).unwrap();
        tip = repo
            .commit(
                Some("HEAD"),
                &sig,
                &sig,
                &format!("commit {n}"),
                &tree,
                &[&parent],
            )
            .unwrap();
    }
    repo.reference("refs/remotes/origin/topic", tip, true, "test")
        .unwrap();
    let scope = MobileGitBranchScope::All;
    let selection = json!({"name":"origin/topic","remote":true});
    let initial = MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"selectedBranch":selection}),
        scope,
    )
    .unwrap();
    let first = workspace_git_history_page(&root, 60, scope, &[], &initial).unwrap();
    assert_eq!(first["paged"], true);
    assert_eq!(first["selectedBranch"], selection);
    assert_eq!(first["refs"].as_array().unwrap().len(), 1);
    assert_eq!(first["commits"].as_array().unwrap().len(), 60);
    assert_eq!(first["nextCursor"]["offset"], 60);
    let next = MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"selectedBranch":selection,"cursor":first["nextCursor"]}),
        scope,
    )
    .unwrap();
    let last = workspace_git_history_page(&root, 100, scope, &[], &next).unwrap();
    assert_eq!(last["commits"].as_array().unwrap().len(), 45);
    assert_eq!(last["truncated"], false);
    assert!(last["nextCursor"].is_null());
    assert_eq!(first["commits"][59]["parents"][0], last["commits"][0]["id"]);
    // Both partial and terminal histories can be revalidated without
    // sending any commit objects back to the phone.
    assert_eq!(first["snapshot"]["count"], 60);
    assert_eq!(last["snapshot"]["count"], 105);
    for page in [&first, &last] {
        let verify = MobileGitHistoryPage::from_payload(
            &json!({"paged":true,"selectedBranch":selection,"knownSnapshot":page["snapshot"]}),
            scope,
        )
        .unwrap();
        let confirmed = workspace_git_history_page(&root, 60, scope, &[], &verify).unwrap();
        assert_eq!(confirmed["unchanged"], true);
        assert_eq!(confirmed["snapshot"], page["snapshot"]);
        assert_eq!(confirmed["nextCursor"], page["nextCursor"]);
        assert_eq!(confirmed["truncated"], page["truncated"]);
        assert!(confirmed["commits"].as_array().unwrap().is_empty());
    }
    let verify = MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"selectedBranch":selection,"knownSnapshot":last["snapshot"]}),
        scope,
    )
    .unwrap();
    let mut bad_proof = last["snapshot"].clone();
    bad_proof["fingerprint"] = json!("0".repeat(64));
    let wrong_proof = MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"selectedBranch":selection,"knownSnapshot":bad_proof}),
        scope,
    )
    .unwrap();
    let fallback = workspace_git_history_page(&root, 60, scope, &[], &wrong_proof).unwrap();
    assert!(fallback["unchanged"].is_null());
    assert_eq!(fallback["commits"], first["commits"]);
    assert!(MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"cursor":first["nextCursor"],"knownSnapshot":last["snapshot"]}),
        scope
    )
    .is_err());
    bad_proof["count"] = json!(1001);
    assert!(MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"knownSnapshot":bad_proof}),
        scope
    )
    .is_err());
    let before_bytes =
        serde_json::to_vec(&first).unwrap().len() + serde_json::to_vec(&last).unwrap().len();
    let confirmed = workspace_git_history_page(&root, 60, scope, &[], &verify).unwrap();
    let after_bytes = serde_json::to_vec(&confirmed).unwrap().len();
    eprintln!("History 105 commits: full pages {before_bytes} bytes; conditional confirmation {after_bytes} bytes");
    assert!(after_bytes * 10 < before_bytes);
    // Negotiate delta separately, preserving compatibility with the old
    // unchanged-only snapshot path above.
    let delta_first = MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"historyDeltaV1":true,"selectedBranch":selection}),
        scope,
    )
    .unwrap();
    let first_delta = workspace_git_history_page(&root, 60, scope, &[], &delta_first).unwrap();
    let delta_next = MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"historyDeltaV1":true,"selectedBranch":selection,"cursor":first_delta["nextCursor"]}), scope
    ).unwrap();
    let last_delta = workspace_git_history_page(&root, 100, scope, &[], &delta_next).unwrap();
    assert_eq!(last_delta["snapshot"], last["snapshot"]);
    let delta_refresh = |proof: &serde_json::Value| {
        MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"historyDeltaV1":true,"selectedBranch":selection,"knownSnapshot":proof}), scope
    ).unwrap()
    };
    let changed = repo
        .commit(
            None,
            &sig,
            &sig,
            "new tip",
            &tree,
            &[&repo.find_commit(tip).unwrap()],
        )
        .unwrap();
    repo.reference("refs/remotes/origin/topic", changed, true, "test")
        .unwrap();
    let refreshed = workspace_git_history_page(&root, 60, scope, &[], &verify).unwrap();
    assert!(refreshed["unchanged"].is_null());
    assert_eq!(refreshed["commits"].as_array().unwrap().len(), 60);
    assert_eq!(refreshed["commits"][0]["id"], changed.to_string());
    assert_ne!(
        refreshed["snapshot"]["rootsFingerprint"],
        last["snapshot"]["rootsFingerprint"]
    );
    let updated = workspace_git_history_page(
        &root,
        60,
        scope,
        &[],
        &delta_refresh(&last_delta["snapshot"]),
    )
    .unwrap();
    assert_eq!(updated["snapshot"]["count"], 106);
    assert_eq!(updated["truncated"], false);
    assert!(updated["nextCursor"].is_null());
    assert!(updated["commits"].as_array().unwrap().is_empty());
    let edits = updated["historyDelta"]["rows"].as_array().unwrap();
    assert_eq!(edits.len(), 2);
    assert_eq!(edits[0]["id"], changed.to_string());
    assert_eq!(edits[1], json!([0, 105]));
    assert_eq!(updated["historyDelta"]["base"], last_delta["snapshot"]);
    let partial = workspace_git_history_page(
        &root,
        60,
        scope,
        &[],
        &delta_refresh(&first_delta["snapshot"]),
    )
    .unwrap();
    assert_eq!(partial["snapshot"]["count"], 61);
    assert_eq!(partial["nextCursor"]["offset"], 61);
    assert_eq!(partial["historyDelta"]["rows"][1], json!([0, 60]));
    let partial_next = MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"historyDeltaV1":true,"selectedBranch":selection,"cursor":partial["nextCursor"]}), scope
    ).unwrap();
    let tail = workspace_git_history_page(&root, 100, scope, &[], &partial_next).unwrap();
    assert_eq!(tail["commits"], last["commits"]);
    assert_eq!(tail["snapshot"], updated["snapshot"]);
    let updated_bytes = serde_json::to_vec(&updated).unwrap().len();
    eprintln!("History new tip: 105 cached + 1 new commit; delta {updated_bytes} JSON bytes vs prior full reload {before_bytes} bytes");
    assert!(updated_bytes * 10 < before_bytes);
    let mut wrong_instance = delta_refresh(&last_delta["snapshot"]);
    wrong_instance.workspace_identity = Some("other instance".into());
    let fallback = workspace_git_history_page(&root, 60, scope, &[], &wrong_instance).unwrap();
    assert!(fallback["historyDelta"].is_null());
    assert_eq!(fallback["commits"], refreshed["commits"]);
    // Rewind removes the newly added tip without exposing it in the result.
    repo.reference("refs/remotes/origin/topic", tip, true, "rewind")
        .unwrap();
    let rewound =
        workspace_git_history_page(&root, 60, scope, &[], &delta_refresh(&updated["snapshot"]))
            .unwrap();
    assert_eq!(rewound["snapshot"], last_delta["snapshot"]);
    assert_eq!(rewound["historyDelta"]["rows"], json!([[1, 105]]));
    // A disjoint rewrite falls back to a fresh first page, not stale data.
    let disjoint = repo
        .commit(None, &sig, &sig, "new root", &tree, &[])
        .unwrap();
    repo.reference("refs/remotes/origin/topic", disjoint, true, "rewrite")
        .unwrap();
    let rewritten =
        workspace_git_history_page(&root, 60, scope, &[], &delta_refresh(&rewound["snapshot"]))
            .unwrap();
    assert!(rewritten["historyDelta"].is_null());
    assert_eq!(rewritten["commits"].as_array().unwrap().len(), 1);
    assert_eq!(rewritten["commits"][0]["id"], disjoint.to_string());
    assert!(workspace_git_history_page(&root, 100, scope, &[], &next).is_err());
    let wrong = MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"selectedBranch":{"name":"origin/topic","remote":false}}),
        scope,
    )
    .unwrap();
    assert!(workspace_git_history_page(&root, 60, scope, &[], &wrong).is_err());
    assert!(MobileGitHistoryPage::from_payload(
        &json!({"paged":true,"cursor":{"offset":1000,"fingerprint":"a".repeat(64)}}),
        scope
    )
    .is_err());
    assert!(
        MobileGitHistoryPage::from_payload(&json!({"selectedBranch":selection}), scope).is_err()
    );
}

#[test]
fn mobile_git_history_lists_only_selected_worktree_head_and_parents() {
    let directory = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(directory.path()).unwrap();
    let tracked = Path::new("history.txt");
    let author = git2::Signature::now("Test User", "test@example.com").unwrap();
    std::fs::write(directory.path().join(tracked), "first\n").unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(tracked).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let first = repo
        .commit(Some("HEAD"), &author, &author, "first commit", &tree, &[])
        .unwrap();
    drop(tree);
    std::fs::write(directory.path().join(tracked), "second\n").unwrap();
    index.add_path(tracked).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.find_commit(first).unwrap();
    let second = repo
        .commit(
            Some("HEAD"),
            &author,
            &author,
            "second commit",
            &tree,
            &[&parent],
        )
        .unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    let recent = workspace_git_history(&root, 1).unwrap();
    let list = recent["commits"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["id"], second.to_string());
    assert_eq!(list[0]["summary"], "second commit");
    assert_eq!(list[0]["parents"][0], first.to_string());
    let complete = workspace_git_history(&root, 2).unwrap();
    assert_eq!(complete["commits"].as_array().unwrap().len(), 2);
    assert_eq!(complete["commits"][1]["id"], first.to_string());
}
