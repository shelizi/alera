//! Encode the legacy history roots identity without building a second JSON
//! tree for all branch references. The small object preserves serde_json's
//! current Map ordering (including preserve_order feature unification).
use super::{MobileGitBranchScope, MobileGitHistoryPage, MobileGitBranchRef};
use crate::terminal_host::host_error::{HostError, HostResult};
use git2::Oid;
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::{Value, Map, json};
use sha2::{Digest, Sha256};
use std::io::{self, BufWriter, Write};
use std::path::Path;

type RefRow<'a> = (bool, &'a str, String);

struct RootsIdentity<'a> {
    fields: &'a Map<String, Value>,
    refs: &'a [RefRow<'a>],
}

impl Serialize for RootsIdentity<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.fields.len()))?;
        for (key, value) in self.fields {
            if key == "refs" {
                map.serialize_entry(key, self.refs)?;
            } else {
                map.serialize_entry(key, value)?;
            }
        }
        map.end()
    }
}

struct DigestSink<'a>(&'a mut Sha256);

impl Write for DigestSink<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn needs_optional_favorites(scope: MobileGitBranchScope, page: &MobileGitHistoryPage) -> bool {
    page.enabled
        && matches!(scope, MobileGitBranchScope::All | MobileGitBranchScope::Local)
        && page.selected_tag.is_none()
        && page.selected_branch.as_ref().is_none_or(|branch| !branch.remote)
}

fn fields(root: &Path, scope: MobileGitBranchScope, head: Option<Oid>, page: &MobileGitHistoryPage) -> Map<String, Value> {
    // Do not change the legacy insertion order: the same code must work with
    // both sorted serde_json maps and insertion-ordered maps.
    let Value::Object(fields) = json!({
        "root":root.to_string_lossy(), "scope":scope.as_str(), "head":head.map(|oid| oid.to_string()),
        "selectedBranch":page.selected_branch.as_ref().map(|branch| json!({"name":branch.name,"remote":branch.remote})),
        "selectedTag":page.selected_tag,
        "refs":null,
    }) else { unreachable!("identity is an object") };
    fields
}

fn rows<'a>(selected: &[&'a MobileGitBranchRef]) -> Vec<RefRow<'a>> {
    selected.iter().map(|reference| (reference.remote, reference.name.as_str(), reference.oid.to_string())).collect()
}

/// Add refs and paging metadata, returning exactly the legacy root digest
/// state. Ref OID text is formatted once and moved into the response.
pub(super) fn populate(
    response: &mut Value,
    root: &Path,
    scope: MobileGitBranchScope,
    head: Option<Oid>,
    selected: &[&MobileGitBranchRef],
    favorites: &std::collections::HashSet<&str>,
    page: &MobileGitHistoryPage,
) -> HostResult<Sha256> {
    let rows = rows(selected);
    let mut fingerprint = Sha256::new();
    if page.enabled {
        let mut fields = fields(root, scope, head, page);
        {
            let mut writer = BufWriter::with_capacity(4096, DigestSink(&mut fingerprint));
            serde_json::to_writer(&mut writer, &RootsIdentity { fields: &fields, refs: &rows })
                .map_err(|error| HostError::state(error.to_string()))?;
            writer.flush().map_err(|error| HostError::state(error.to_string()))?;
        }
        response["paged"] = json!(true);
        response["selectedBranch"] = fields.remove("selectedBranch").unwrap_or(Value::Null);
        if page.selected_tag.is_some() {
            response["selectedTag"] = fields.remove("selectedTag").unwrap_or(Value::Null);
        }
        response["nextCursor"] = Value::Null;
    }
    let mut refs = Vec::with_capacity(rows.len() + usize::from(page.selected_tag.is_some()));
    for (remote, name, oid) in rows {
        let mut row = json!({"name":name,"remote":remote,"favorite":!remote && favorites.contains(name)});
        row["commitId"] = Value::String(oid);
        refs.push(row);
    }
    if let Some(tag) = &page.selected_tag {
        refs.push(json!({"name":format!("tag: {}",tag.name),"commitId":tag.commit_oid,"remote":false,"favorite":false}));
    }
    response["refs"] = Value::Array(refs);
    Ok(fingerprint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    // Actual former implementation, including its field insertion order.
    fn legacy(
        response: &mut Value, root: &Path, scope: MobileGitBranchScope, head: Option<Oid>,
        selected: &[&MobileGitBranchRef], favorites: &HashSet<&str>, page: &MobileGitHistoryPage,
    ) -> (Sha256, Option<Vec<u8>>) {
        let mut refs = selected.iter().map(|reference| json!({
            "name": reference.name, "commitId": reference.oid.to_string(),
            "remote": reference.remote, "favorite":!reference.remote && favorites.contains(reference.name.as_str()),
        })).collect::<Vec<_>>();
        if let Some(tag) = &page.selected_tag {
            refs.push(json!({"name":format!("tag: {}",tag.name),"commitId":tag.commit_oid,"remote":false,"favorite":false}));
        }
        response["refs"] = json!(refs);
        let mut fingerprint = Sha256::new();
        if !page.enabled { return (fingerprint,None); }
        let identity = json!({"root":root.to_string_lossy(), "scope":scope.as_str(), "head":head.map(|oid|oid.to_string()),
            "selectedBranch":page.selected_branch.as_ref().map(|branch| json!({"name":branch.name,"remote":branch.remote})),
            "selectedTag":page.selected_tag,
            "refs":selected.iter().map(|reference|json!([reference.remote,reference.name,reference.oid.to_string()])).collect::<Vec<_>>()});
        let bytes = serde_json::to_vec(&identity).unwrap();
        fingerprint.update(&bytes);
        response["paged"]=json!(true);
        response["selectedBranch"]=identity["selectedBranch"].clone();
        if page.selected_tag.is_some() { response["selectedTag"]=identity["selectedTag"].clone(); }
        response["nextCursor"]=Value::Null;
        (fingerprint, Some(bytes))
    }

    fn base() -> Value { json!({"branch":"main","branchScope":"all","commits":[],"truncated":false}) }

    #[test]
    fn mobile_git_history_identity_matches_legacy_bytes_and_responses() {
        let root = Path::new("E:/workspace/測試/quoted \"folder\"");
        let oid = Oid::from_str(&"a".repeat(40)).unwrap();
        let refs = [
            MobileGitBranchRef { name:"main".into(), oid, remote:false },
            MobileGitBranchRef { name:"feature/中文\\escaped\"".into(), oid, remote:false },
            MobileGitBranchRef { name:"origin/topic".into(), oid, remote:true },
        ];
        let all = refs.iter().collect::<Vec<_>>();
        let remote = vec![&refs[2]];
        let local = vec![&refs[0], &refs[1]];
        let empty = Vec::new();
        let favorites = HashSet::from(["main","origin/topic"]);
        let tag = json!({"name":"release/中文","objectOid":"b".repeat(40),"commitOid":"a".repeat(40)});
        for (scope, payload, selected, head, optional) in [
            (MobileGitBranchScope::All,json!({"paged":true}), &all, Some(oid), true),
            (MobileGitBranchScope::All,json!({"paged":true,"selectedBranch":{"name":"origin/topic","remote":true}}), &remote, None,false),
            (MobileGitBranchScope::All,json!({"paged":true,"selectedTag":tag}), &empty,None,false),
            (MobileGitBranchScope::Head,json!({"paged":true}), &empty,Some(oid),false),
            (MobileGitBranchScope::Remote,json!({"paged":true}), &remote,None,false),
            (MobileGitBranchScope::Local,json!({"paged":true}), &local,None,true),
            (MobileGitBranchScope::Favorites,json!({"paged":true}), &local,None,false),
            (MobileGitBranchScope::All,json!({}), &all,Some(oid),false),
        ] {
            let page = MobileGitHistoryPage::from_payload(&payload,scope).unwrap();
            assert_eq!(needs_optional_favorites(scope,&page), optional);
            let mut before=base();
            let (old, bytes)=legacy(&mut before,root,scope,head,selected,&favorites,&page);
            let mut after=base();
            let new=populate(&mut after,root,scope,head,selected,&favorites,&page).unwrap();
            assert_eq!(before,after);
            assert_eq!(old.finalize(),new.finalize());
            if let Some(bytes)=bytes {
                assert_eq!(bytes,serde_json::to_vec(&RootsIdentity {fields:&fields(root,scope,head,&page), refs:&rows(selected)}).unwrap());
            }
        }
    }

    #[test]
    fn mobile_git_history_identity_benchmarks_wide_catalog() {
        let refs = (0..512).map(|i| MobileGitBranchRef {
            name:format!("feature/branch-{i:04}/長名稱"),
            oid:Oid::from_str(&format!("{i:040x}")).unwrap(),
            remote:i>=256,
        }).collect::<Vec<_>>();
        let selected = refs.iter().collect::<Vec<_>>();
        let root = Path::new("E:/workspace/repository");
        let scope = MobileGitBranchScope::All;
        let page = MobileGitHistoryPage::from_payload(&json!({"paged":true}),scope).unwrap();
        let head = Some(refs[0].oid);
        let favorites = HashSet::from(["feature/branch-0000/長名稱"]);
        let mut old_time = std::time::Duration::ZERO;
        let mut new_time = std::time::Duration::ZERO;
        for round in 0..30 {
            let mut old=base();
            let mut new=base();
            let mut old_digest=None;
            let mut new_digest=None;
            for optimized in [round%2==0,round%2!=0] {
                let start=std::time::Instant::now();
                if optimized {
                    new_digest=Some(populate(&mut new,root,scope,head,&selected,&favorites,&page).unwrap().finalize());
                    new_time+=start.elapsed();
                } else {
                    old_digest=Some(legacy(&mut old,root,scope,head,&selected,&favorites,&page).0.finalize());
                    old_time+=start.elapsed();
                }
            }
            assert_eq!(old,new);
            assert_eq!(old_digest,new_digest);
        }
        eprintln!("Git history identity + ref response (512 refs, 30 paired rounds): legacy {:?}, narrow {:?}",old_time/30,new_time/30);
    }

    // Keep the full native history path in the benchmark: real loose Git
    // objects, branch validation, traversal, commit projection and JSON
    // encoding. This is a diagnostic, not a machine-dependent time gate.
    #[test]
    fn mobile_git_history_real_repository_load_profile() {
        use super::super::{
            mobile_git_branch_refs, mobile_git_branch_refs_with_filters,
            mobile_workspace_git_ref_scan::CommitPeels, workspace_git_history_page_in_repository,
        };
        use git2::{Repository, Signature, Time};
        use std::time::{Duration, Instant};

        const COMMITS: usize = 1024;
        const ROUNDS: usize = 5;
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let repo = Repository::init(&root).unwrap();
        let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
        let mut ids = Vec::with_capacity(COMMITS);
        for i in 0..COMMITS {
            let sig = Signature::new("Fixture", "fixture@example.invalid",
                &Time::new(1_700_000_000 + i as i64, 0)).unwrap();
            let parent = ids.last().map(|id| repo.find_commit(*id).unwrap());
            let parents = parent.iter().collect::<Vec<_>>();
            let message = format!("commit {i:04}\n\n{}", "Implementation note for history profile. ".repeat(12));
            ids.push(repo.commit(None, &sig, &sig, &message, &tree, &parents).unwrap());
        }
        repo.reference("refs/heads/main", ids[COMMITS - 1], false, "fixture").unwrap();
        repo.set_head("refs/heads/main").unwrap();
        for i in 0..255 {
            let tip = ids[COMMITS - 1 - (i % 128) * 3];
            repo.reference(&format!("refs/heads/bench-{i:03}"), tip, false, "fixture").unwrap();
        }
        for i in 0..256 {
            let tip = ids[COMMITS - 1 - (i % 128) * 3];
            repo.reference(&format!("refs/remotes/origin/bench-{i:03}"), tip, false, "fixture").unwrap();
        }
        repo.reference_symbolic("refs/remotes/origin/HEAD", "refs/remotes/origin/bench-000", false, "fixture").unwrap();
        repo.reference("refs/tags/bench", ids[COMMITS - 1], false, "fixture").unwrap();
        drop(tree);
        drop(repo);

        // Open on each read just as the mobile Host does, so the figures
        // do not depend on a persistent libgit2 Repository handle.
        let run = |scope, payload: &Value, limit| {
            let repo = Repository::open(&root).unwrap();
            let page = MobileGitHistoryPage::from_payload(payload, scope).unwrap();
            workspace_git_history_page_in_repository(&repo, &root, limit, scope, &[], &page).unwrap()
        };
        let all = MobileGitBranchScope::All;
        let head = MobileGitBranchScope::Head;
        let first = json!({"paged":true});
        let selected = json!({"paged":true,"selectedBranch":{"name":"bench-000","remote":false}});
        let saved = json!({"paged":true,"savedBranchRef":"refs/heads/bench-000"});
        let cold_start = Instant::now();
        let all_page = run(all, &first, 60);
        let cold_all = cold_start.elapsed();
        assert_eq!(all_page["refs"].as_array().unwrap().len(), 512);
        assert_eq!(all_page["commits"].as_array().unwrap().len(), 60);
        let selected_page = run(all, &selected, 60);
        assert_eq!(run(all, &saved, 60), selected_page);
        assert_eq!(selected_page["commits"], all_page["commits"]);
        assert_eq!(run(head, &first, 60)["commits"], all_page["commits"]);

        let refresh = json!({"paged":true,"selectedBranch":selected["selectedBranch"],
            "knownSnapshot":selected_page["snapshot"]});
        let unchanged = run(all, &refresh, 60);
        assert_eq!(unchanged["unchanged"], true);
        assert_eq!(unchanged["commits"], json!([]));
        assert_eq!(unchanged["snapshot"], selected_page["snapshot"]);

        let mut cursor = selected_page["nextCursor"].clone();
        while cursor["offset"].as_u64().unwrap() < 760 {
            let page = run(all, &json!({"paged":true,
                "selectedBranch":selected["selectedBranch"],"cursor":cursor}), 100);
            cursor = page["nextCursor"].clone();
        }
        assert_eq!(cursor["offset"], 760);
        let deep = json!({"paged":true,"selectedBranch":selected["selectedBranch"],"cursor":cursor});
        let deep_page = run(all, &deep, 100);
        assert_eq!(deep_page["commits"].as_array().unwrap().len(), 100);
        assert_eq!(deep_page["commits"][0]["id"], ids[COMMITS - 1 - 760].to_string());
        let catalog = run(all, &first, 1);
        assert_eq!(catalog["refs"].as_array().unwrap().len(), 512);

        fn median(samples: &mut Vec<Duration>) -> Duration {
            samples.sort_unstable();
            samples[samples.len() / 2]
        }

        let cases = [
            ("HEAD 60", head, &first, 60, run(head, &first, 60)),
            ("All 60", all, &first, 60, all_page),
            ("Catalog 1", all, &first, 1, catalog),
            ("Selected 60", all, &selected, 60, selected_page.clone()),
            ("Saved 60", all, &saved, 60, selected_page),
            ("Unchanged 60", all, &refresh, 60, unchanged),
            ("Deep 760 + 100", all, &deep, 100, deep_page),
        ];
        let mut native = vec![Vec::new(); cases.len()];
        let mut encode = vec![Vec::new(); cases.len()];
        let mut scan = Vec::new();
        let mut legacy_scan = Vec::new();
        let mut open = Vec::new();
        for round in 0..ROUNDS {
            let start = Instant::now();
            let repo = Repository::open(&root).unwrap();
            open.push(start.elapsed());
            drop(repo);
            let mut inventories = Vec::new();
            for legacy in [round % 2 == 0, round % 2 != 0] {
                // Each variant gets a fresh repository and peel memo, just
                // as a real Host request. Alternate order for cache bias.
                let repo = Repository::open(&root).unwrap();
                let start = Instant::now();
                let refs = if legacy {
                    mobile_git_branch_refs_with_filters(&repo, &mut CommitPeels::default(),
                        &[Some(git2::BranchType::Local), Some(git2::BranchType::Remote)]).unwrap()
                } else {
                    mobile_git_branch_refs(&repo).unwrap()
                };
                let elapsed = start.elapsed();
                if legacy { legacy_scan.push(elapsed); } else { scan.push(elapsed); }
                assert_eq!(refs.len(), 512);
                inventories.push(refs.into_iter().map(|r| (r.remote, r.name, r.oid)).collect::<Vec<_>>());
            }
            assert_eq!(inventories[0], inventories[1]);
            // Rotate the ordering to reduce systematic warm-cache bias.
            for step in 0..cases.len() {
                let i = (round + step) % cases.len();
                let (_, scope, request, limit, expected) = &cases[i];
                let start = Instant::now();
                let response = run(*scope, request, *limit);
                native[i].push(start.elapsed());
                assert_eq!(&response, expected);
                let start = Instant::now();
                let bytes = serde_json::to_vec(&response).unwrap();
                encode[i].push(start.elapsed());
                assert!(!bytes.is_empty());
            }
        }
        eprintln!("Git history real repo profile: {COMMITS} loose commits, 512 refs, 128 distinct tips, {ROUNDS} rotated warm rounds");
        eprintln!("first All 60 {:?}; repository open median {:?}; branch scan median {:?}",
            cold_all, median(&mut open), median(&mut scan));
        eprintln!("512-ref inventory paired median: two iterators {:?}; single iterator {:?}",
            median(&mut legacy_scan), median(&mut scan));
        for (i, (name, _, _, _, response)) in cases.iter().enumerate() {
            eprintln!("{name}: native median {:?}, encode median {:?}, {} bytes",
                median(&mut native[i]), median(&mut encode[i]),
                serde_json::to_vec(response).unwrap().len());
        }
        // Measure cold OID-cache first pages separately from the warm
        // profile. Reopen the repository for every request and evict only
        // this fixture's exact roots fingerprint, never other test keys.
        for i in [0, 3, 4] {
            let (name, scope, request, limit, expected) = &cases[i];
            let key: [u8; 32] = hex::decode(expected["snapshot"]["rootsFingerprint"].as_str().unwrap())
                .unwrap().try_into().unwrap();
            let mut cold = Vec::new();
            let mut warm = Vec::new();
            for _ in 0..ROUNDS {
                super::super::mobile_workspace_git_history_cache::evict_test_prefix(key);
                let start = Instant::now();
                let response = run(*scope, request, *limit);
                cold.push(start.elapsed());
                assert_eq!(&response, expected);
                let start = Instant::now();
                let response = run(*scope, request, *limit);
                warm.push(start.elapsed());
                assert_eq!(&response, expected);
            }
            eprintln!("{name}: cold OID-cache first page {:?}; immediate warm page {:?}",
                median(&mut cold), median(&mut warm));
        }
    }

    #[test]
    fn mobile_git_history_shows_hundreds_of_branches_and_never_a_partial_list() {
        use super::super::{workspace_git_history_page_in_repository, MAX_MOBILE_GIT_BRANCH_REFS as LIMIT};
        use git2::{Repository, Signature};

        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let repo = Repository::init(&root).unwrap();
        let sig = Signature::now("Fixture", "fixture@example.invalid").unwrap();
        let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
        let tip = repo.commit(Some("refs/heads/main"), &sig, &sig, "first", &tree, &[]).unwrap();
        repo.set_head("refs/heads/main").unwrap();
        // One file instead of thousands of loose references.
        let pack = |branches: usize| {
            let mut text = "# pack-refs with: peeled fully-peeled sorted \n".to_owned();
            for i in 0..branches {
                text.push_str(&format!("{tip} refs/heads/task-{i:05}\n"));
            }
            // Tags are not branches and do not count.
            text.push_str(&format!("{tip} refs/tags/release\n"));
            std::fs::write(repo.path().join("packed-refs"), text).unwrap();
        };
        let read = |scope, limit| {
            let page = MobileGitHistoryPage::from_payload(&json!({"paged":true}), scope).unwrap();
            let repo = Repository::open(&root).unwrap();
            workspace_git_history_page_in_repository(&repo, &root, limit, scope, &[], &page)
        };
        pack(700);
        for scope in [MobileGitBranchScope::All, MobileGitBranchScope::Local] {
            let page = read(scope, 60).unwrap();
            assert_eq!(page["refs"].as_array().unwrap().len(), 701);
            assert_eq!(page["commits"].as_array().unwrap().len(), 1);
        }
        assert!(read(MobileGitBranchScope::Remote, 60).is_ok());
        assert!(read(MobileGitBranchScope::Favorites, 60).is_ok());
        pack(LIMIT - 1);
        let full = read(MobileGitBranchScope::All, 60).unwrap();
        assert_eq!(full["refs"].as_array().unwrap().len(), LIMIT);
        pack(LIMIT);
        assert!(read(MobileGitBranchScope::All, 60).is_err());
        assert!(read(MobileGitBranchScope::Head, 60).is_ok());
    }
}
