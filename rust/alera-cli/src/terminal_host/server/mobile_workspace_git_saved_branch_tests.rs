use super::*;

#[test]
fn mobile_git_history_saved_branch_preserves_selection_and_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
    let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
    let mut ids = Vec::new();
    for i in 0..4 {
        let parent = ids.last().map(|id| repo.find_commit(*id).unwrap());
        let parents = parent.iter().collect::<Vec<_>>();
        ids.push(repo.commit(None, &sig, &sig, &format!("commit {i}"), &tree, &parents).unwrap());
    }
    repo.reference("refs/heads/main", ids[3], true, "fixture").unwrap();
    repo.set_head("refs/heads/main").unwrap();
    repo.reference("refs/heads/origin/topic", ids[2], false, "fixture").unwrap();
    repo.reference("refs/remotes/origin/topic", ids[3], false, "fixture").unwrap();
    repo.reference("refs/heads/feature/topic", ids[1], false, "fixture").unwrap();
    repo.reference("refs/heads/refs/heads/feature/topic", ids[0], false, "fixture").unwrap();
    repo.reference_symbolic("refs/remotes/origin/HEAD", "refs/remotes/origin/topic", false, "fixture").unwrap();
    repo.reference("refs/tags/v1", ids[3], false, "fixture").unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let scope = MobileGitBranchScope::All;
    let favorites = vec!["feature/topic".to_owned(), "origin/topic".to_owned()];
    let run = |payload: Value| {
        let page = MobileGitHistoryPage::from_payload(&payload, scope)?;
        workspace_git_history_page_in_repository(&repo, &root, 1, scope, &favorites, &page)
    };
    for (saved, name, remote, tip) in [
        ("feature/topic", "feature/topic", false, ids[1]),
        ("refs/heads/origin/topic", "origin/topic", false, ids[2]),
        ("refs/remotes/origin/topic", "origin/topic", true, ids[3]),
    ] {
        let first = run(json!({"paged":true, "savedBranchRef":saved, "historyDeltaV1":true})).unwrap();
        let selection = json!({"name":name,"remote":remote});
        let legacy = run(json!({"paged":true,"selectedBranch":selection,"historyDeltaV1":true})).unwrap();
        assert_eq!(first, legacy, "{saved}");
        assert_eq!(first["selectedBranch"], selection);
        assert_eq!(first["commits"][0]["id"], tip.to_string());
        assert_eq!(first["refs"].as_array().unwrap().len(), 1);
        let second = run(json!({"paged":true, "selectedBranch":selection,
            "cursor":first["nextCursor"], "historyDeltaV1":true})).unwrap();
        assert_ne!(second["commits"][0]["id"], first["commits"][0]["id"]);
        assert_eq!(second["selectedBranch"], selection);
        if remote {
            repo.reference("refs/remotes/origin/topic", ids[2], true, "changed").unwrap();
            assert!(run(json!({"paged":true, "selectedBranch":selection, "cursor":first["nextCursor"]})).is_err());
        }
    }
    // Both shorthand and qualified spelling can be ambiguous. Never fall
    // back to revparse, a tag, a symbolic remote HEAD, or an arbitrary OID.
    for saved in ["origin/topic", "refs/heads/feature/topic", "origin/HEAD", "refs/remotes/origin/HEAD",
        "refs/tags/v1", "v1", "missing", &ids[0].to_string(), "main~1"] {
        assert!(run(json!({"paged":true,"savedBranchRef":saved})).is_err(), "{saved}");
    }
}

#[test]
fn mobile_git_history_saved_branch_is_exclusive_first_page() {
    let scope = MobileGitBranchScope::All;
    let base = json!({"paged":true,"savedBranchRef":"feature/topic"});
    assert!(MobileGitHistoryPage::from_payload(&base, scope).is_ok());
    for scope in [MobileGitBranchScope::Head, MobileGitBranchScope::Local,
        MobileGitBranchScope::Remote, MobileGitBranchScope::Favorites] {
        assert!(MobileGitHistoryPage::from_payload(&base, scope).is_err());
    }
    for (key, value) in [
        ("paged", json!(false)),
        ("savedBranchRef", json!("")),
        ("savedBranchRef", json!("HEAD")),
        ("savedBranchRef", json!("a\nb")),
        ("savedBranchRef", json!("x".repeat(1038))),
        ("savedBranchRef", json!(12)),
        ("selectedBranch", json!({"name":"main","remote":false})),
        ("selectedTag", json!({"name":"v1","objectOid":"a".repeat(40),"commitOid":"b".repeat(40)})),
        ("cursor", json!({"offset":1,"fingerprint":"a".repeat(64)})),
        ("knownSnapshot", json!({"count":0,"rootsFingerprint":"a".repeat(64),"fingerprint":"b".repeat(64)})),
    ] {
        let mut invalid = base.clone();
        invalid[key] = value;
        assert!(MobileGitHistoryPage::from_payload(&invalid, scope).is_err(), "{key}");
    }
    let mut refresh = base;
    refresh["knownSnapshot"] = json!({"count":1,"rootsFingerprint":"a".repeat(64),"fingerprint":"b".repeat(64)});
    assert!(MobileGitHistoryPage::from_payload(&refresh, scope).is_ok());
}

#[test]
fn mobile_git_history_saved_branch_refresh_preserves_depth_and_reduces_payload() {
    use std::time::{Duration, Instant};
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
    let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
    let mut ids = Vec::new();
    for i in 0..81 {
        let parent = ids.last().map(|id| repo.find_commit(*id).unwrap());
        let parents = parent.iter().collect::<Vec<_>>();
        let message = format!("commit {i}\n\n{}", "Detailed implementation notes. ".repeat(12));
        ids.push(repo.commit(None, &sig, &sig, &message, &tree, &parents).unwrap());
    }
    repo.reference("refs/heads/main", ids[79], true, "fixture").unwrap();
    repo.set_head("refs/heads/main").unwrap();
    repo.reference("refs/heads/origin/topic", ids[79], false, "fixture").unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let scope = MobileGitBranchScope::All;
    let run = |payload: Value, limit: usize| {
        let mut page = MobileGitHistoryPage::from_payload(&payload, scope)?;
        page.workspace_identity = Some("saved-branch-refresh-fixture".into());
        workspace_git_history_page_in_repository(&repo, &root, limit, scope, &[], &page)
    };
    let first_request = json!({"paged":true,"savedBranchRef":"origin/topic","historyDeltaV1":true});
    let first = run(first_request.clone(), 60).unwrap();
    assert_eq!(first["commits"].as_array().unwrap().len(), 60);
    let second = run(json!({"paged":true,"selectedBranch":first["selectedBranch"],
        "cursor":first["nextCursor"],"historyDeltaV1":true}), 60).unwrap();
    assert_eq!(second["commits"].as_array().unwrap().len(), 20);
    assert_eq!(second["snapshot"]["count"], 80);
    let mut refresh = first_request.clone();
    refresh["knownSnapshot"] = second["snapshot"].clone();
    let unchanged = run(refresh.clone(), 60).unwrap();
    assert_eq!(unchanged["unchanged"], true);
    assert_eq!(unchanged["snapshot"], second["snapshot"]);
    assert_eq!(unchanged["commits"], json!([]));
    assert_eq!(unchanged["selectedBranch"], first["selectedBranch"]);
    assert_eq!(unchanged["nextCursor"], second["nextCursor"]);
    let full_bytes = serde_json::to_vec(&first).unwrap().len();
    let unchanged_bytes = serde_json::to_vec(&unchanged).unwrap().len();
    assert!(unchanged_bytes < full_bytes / 4);
    // Compare repository traversal plus response generation and JSON
    // serialization, alternating the two paths; no network or device time.
    let mut full_time = Duration::ZERO;
    let mut confirm_time = Duration::ZERO;
    for round in 0..8 {
        for conditional in [round % 2 == 0, round % 2 != 0] {
            let payload = if conditional { refresh.clone() } else { first_request.clone() };
            let start = Instant::now();
            let response = run(payload, 60).unwrap();
            let bytes = serde_json::to_vec(&response).unwrap().len();
            let elapsed = start.elapsed();
            if conditional {
                assert_eq!(bytes, unchanged_bytes);
                confirm_time += elapsed;
            } else {
                assert_eq!(bytes, full_bytes);
                full_time += elapsed;
            }
        }
    }
    repo.reference("refs/heads/origin/topic", ids[80], true, "advance").unwrap();
    let delta = run(refresh.clone(), 60).unwrap();
    assert_eq!(delta["snapshot"]["count"], 81);
    assert_eq!(delta["historyDelta"]["base"], second["snapshot"]);
    assert_eq!(delta["historyDelta"]["rows"][0]["id"], ids[80].to_string());
    assert_eq!(delta["historyDelta"]["rows"][1], json!([0,80]));
    let delta_bytes = serde_json::to_vec(&delta).unwrap().len();
    assert!(delta_bytes < full_bytes / 4);
    // The same shorthand is re-resolved before any proof lookup; a collision
    // must fail, and a new unique remote selection must receive a full page.
    repo.reference("refs/remotes/origin/topic", ids[80], false, "collision").unwrap();
    assert!(run(refresh.clone(), 60).is_err());
    repo.find_reference("refs/heads/origin/topic").unwrap().delete().unwrap();
    let switched = run(refresh.clone(), 60).unwrap();
    assert_eq!(switched["selectedBranch"], json!({"name":"origin/topic","remote":true}));
    assert_eq!(switched["commits"].as_array().unwrap().len(), 60);
    assert!(switched.get("historyDelta").is_none());
    assert!(switched.get("unchanged").is_none());
    repo.find_reference("refs/remotes/origin/topic").unwrap().delete().unwrap();
    assert!(run(refresh, 60).is_err());
    eprintln!("saved branch refresh (80 loaded commits, 8 paired rounds): full first 60 rows {full_bytes} bytes / {:?}; unchanged 80 rows {unchanged_bytes} bytes / {:?}; one new commit delta preserving 81 rows {delta_bytes} bytes",
        full_time / 8, confirm_time / 8);
}

#[test]
fn mobile_git_history_saved_branch_delta_seeds_next_page() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let repo = Repository::init(&root).unwrap();
    let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
    let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
    let mut ids = Vec::new();
    for i in 0..200 {
        let parent = ids.last().map(|id| repo.find_commit(*id).unwrap());
        let parents = parent.iter().collect::<Vec<_>>();
        ids.push(repo.commit(None, &sig, &sig, &format!("commit {i}"), &tree, &parents).unwrap());
    }
    repo.reference("refs/heads/main", ids[198], true, "fixture").unwrap();
    repo.set_head("refs/heads/main").unwrap();
    repo.reference("refs/heads/topic", ids[198], false, "fixture").unwrap();
    let scope = MobileGitBranchScope::All;
    let run = |payload: Value, limit: usize| {
        let mut page = MobileGitHistoryPage::from_payload(&payload, scope)?;
        page.workspace_identity = Some("delta-next-page-fixture".into());
        // Reopen for each request, as the actual Host does.
        let fresh_repo = Repository::open(&root).unwrap();
        workspace_git_history_page_in_repository(&fresh_repo, &root, limit, scope, &[], &page)
    };
    let request = json!({"paged":true,"savedBranchRef":"topic","historyDeltaV1":true});
    let first = run(request.clone(), 60).unwrap();
    let second = run(json!({"paged":true,"selectedBranch":first["selectedBranch"],
        "cursor":first["nextCursor"],"historyDeltaV1":true}), 20).unwrap();
    assert_eq!(second["snapshot"]["count"], 80);
    let mut refresh = request;
    refresh["knownSnapshot"] = second["snapshot"].clone();
    repo.reference("refs/heads/topic", ids[199], true, "advance").unwrap();
    let delta = run(refresh, 60).unwrap();
    assert_eq!(delta["snapshot"]["count"], 81);
    assert_eq!(delta["historyDelta"]["rows"][0]["id"], ids[199].to_string());
    assert_eq!(delta["historyDelta"]["rows"][1], json!([0,80]));
    assert_eq!(delta["nextCursor"]["offset"], 81);
    let key: [u8; 32] = hex::decode(delta["snapshot"]["rootsFingerprint"].as_str().unwrap())
        .unwrap().try_into().unwrap();
    // The delta traversal reads 80 + 60 + 1 OIDs. The next 40-row page
    // needs only 81 + 40 + 1, so it must not construct another revwalk.
    let prefix = mobile_workspace_git_history_cache::history_ids::<std::iter::Empty<Result<Oid, git2::Error>>>(
        Some(key), 122, true, || panic!("delta must seed the next page")).unwrap();
    assert_eq!(prefix.len(), 141);
    assert!(prefix.iter().copied().eq(ids.iter().rev().copied().take(141)));
    let next_request = json!({"paged":true,"selectedBranch":delta["selectedBranch"],
        "cursor":delta["nextCursor"],"historyDeltaV1":true});
    let next = run(next_request.clone(), 40).unwrap();
    let rows = next["commits"].as_array().unwrap();
    assert_eq!(rows.len(), 40);
    for (row, expected) in rows.iter().zip(ids.iter().rev().skip(81).take(40)) {
        assert_eq!(row["id"], expected.to_string());
    }
    assert_eq!(next["snapshot"]["count"], 121);
    assert_eq!(next["nextCursor"]["offset"], 121);
    // A new tip invalidates the cursor regardless of the warm cache.
    repo.reference("refs/heads/topic", ids[90], true, "rewind").unwrap();
    assert!(run(next_request, 40).is_err());
    eprintln!("changed-root refresh: 141 verified OIDs reused for next 40 rows (122 required); no additional walk needed");
}
