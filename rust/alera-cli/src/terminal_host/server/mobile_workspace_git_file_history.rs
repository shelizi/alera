//! Exact, read-only single-path history over HEAD and local/remote branch tips.
//! Keep real Git parents for diff selection rather than presenting rewritten
//! graph ancestry as an actual commit parent.
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use alera_core::{runtime::RuntimeStore, workspace_files::is_protected_workspace_path};
use git2::{Commit, ObjectType, Oid, Repository, Tree};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::{
    known_mobile_git_read_roots, mobile_git_branch_refs, open_mobile_git_repository,
    open_mobile_git_read_root, require_string_key, spawn_blocking_workspace,
    workspace_for_mobile_file_request, MobileGitHistoryCursor, MAX_MOBILE_GIT_GRAPH_PARENTS,
    MAX_MOBILE_GIT_HISTORY_COMMITS, MAX_MOBILE_GIT_HISTORY_TOTAL,
};
use crate::terminal_host::host_error::{HostError, HostResult};

const MAX_SCANNED_COMMITS: usize = 20_000;
const MAX_CACHED_ENTRIES: usize = 4096;
type FileEntry = Option<(Oid, i32)>;

pub(super) async fn read(runtime_store: &RuntimeStore, payload: &Value) -> HostResult<Value> {
    let workspace = workspace_for_mobile_file_request(runtime_store, payload).await?;
    let path = require_string_key(payload, "relativePath")?;
    validate_path(&path)?;
    let limit = match payload.get("limit") {
        None => 60,
        Some(value) => value
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| (1..=MAX_MOBILE_GIT_HISTORY_COMMITS).contains(n))
            .ok_or_else(|| HostError::format("File history limit must be between 1 and 100."))?,
    };
    let cursor: Option<MobileGitHistoryCursor> = payload
        .get("cursor")
        .map(|value| serde_json::from_value(value.clone()))
        .transpose()
        .map_err(|_| HostError::format("Invalid file history cursor."))?;
    validate_cursor(cursor.as_ref())?;
    let roots = known_mobile_git_read_roots(runtime_store, &workspace.path).await?;
    spawn_blocking_workspace("Workspace file Git history", move || {
        let root = open_mobile_git_read_root(&workspace.path, roots)?;
        page(
            root.canonical_path(),
            &workspace.id,
            &workspace.instance_id,
            &path,
            limit,
            cursor.as_ref(),
            MAX_SCANNED_COMMITS,
        )
    })
    .await
}

pub(super) fn validate_path(path: &str) -> HostResult<()> {
    if path.is_empty()
        || path.len() > 4096
        || path.contains(['\\', ':'])
        || path.chars().any(char::is_control)
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || is_protected_workspace_path(Path::new(path))
    {
        return Err(HostError::format(
            "File history requires an exact workspace-relative path.",
        ));
    }
    Ok(())
}

fn validate_cursor(cursor: Option<&MobileGitHistoryCursor>) -> HostResult<()> {
    if cursor.is_some_and(|cursor| {
        cursor.offset == 0
            || cursor.offset >= MAX_MOBILE_GIT_HISTORY_TOTAL
            || cursor.fingerprint.len() != 64
            || !cursor
                .fingerprint
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }) {
        return Err(HostError::format("Invalid file history cursor."));
    }
    Ok(())
}

fn git_error(error: git2::Error) -> HostError {
    HostError::state(format!("File history failed: {error}"))
}

/// Tree objects, not working files, are read. A path that becomes a
/// directory or disappears is treated as absent as a file. Blob identity
/// and mode detect content changes, adds/deletes and executable-bit changes.
pub(super) fn file_entry<'repo>(
    repo: &'repo Repository,
    mut tree: Tree<'repo>,
    path: &str,
) -> HostResult<Option<(Oid, i32)>> {
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        let Some(entry) = tree.get_name(part) else {
            return Ok(None);
        };
        let kind = entry.kind();
        let id = entry.id();
        let mode = entry.filemode();
        if parts.peek().is_none() {
            return Ok((kind != Some(ObjectType::Tree)).then_some((id, mode)));
        }
        if kind != Some(ObjectType::Tree) {
            return Ok(None);
        }
        drop(entry);
        tree = repo.find_tree(id).map_err(git_error)?;
    }
    Ok(None)
}

// One immutable repository/path per request. Never cache errors or share
// entries across requests, repository identities, or different paths.
struct FileHistoryEntries<'a> {
    repo: &'a Repository,
    path: &'a str,
    commits: HashMap<Oid, FileEntry>,
    trees: HashMap<Oid, FileEntry>,
    #[cfg(test)]
    tree_reads: usize,
    #[cfg(test)]
    parent_reads: usize,
}

fn remember_entry(cache: &mut HashMap<Oid, FileEntry>, id: Oid, entry: FileEntry) {
    if cache.len() >= MAX_CACHED_ENTRIES {
        cache.clear();
    }
    cache.insert(id, entry);
}

impl<'a> FileHistoryEntries<'a> {
    fn new(repo: &'a Repository, path: &'a str) -> Self {
        Self {
            repo,
            path,
            commits: HashMap::new(),
            trees: HashMap::new(),
            #[cfg(test)]
            tree_reads: 0,
            #[cfg(test)]
            parent_reads: 0,
        }
    }

    fn for_commit(&mut self, commit: &Commit<'_>) -> HostResult<FileEntry> {
        if let Some(entry) = self.commits.get(&commit.id()) {
            return Ok(*entry);
        }
        let tree_id = commit.tree_id();
        let entry = if let Some(entry) = self.trees.get(&tree_id) {
            *entry
        } else {
            #[cfg(test)]
            {
                self.tree_reads += 1;
            }
            let entry = file_entry(self.repo, commit.tree().map_err(git_error)?, self.path)?;
            remember_entry(&mut self.trees, tree_id, entry);
            entry
        };
        remember_entry(&mut self.commits, commit.id(), entry);
        Ok(entry)
    }

    fn for_parent(&mut self, id: Oid) -> HostResult<FileEntry> {
        if let Some(entry) = self.commits.get(&id) {
            return Ok(*entry);
        }
        #[cfg(test)]
        {
            self.parent_reads += 1;
        }
        let repo = self.repo;
        let parent = repo.find_commit(id).map_err(git_error)?;
        self.for_commit(&parent)
    }

    fn changed_parents(&mut self, commit: &Commit<'_>) -> HostResult<Vec<Option<String>>> {
        if commit.parent_count() > MAX_MOBILE_GIT_GRAPH_PARENTS {
            return Err(HostError::state(
                "File history merge exceeds the mobile 64-parent limit.",
            ));
        }
        let current = self.for_commit(commit)?;
        if commit.parent_count() == 0 {
            return Ok(if current.is_some() {
                vec![None]
            } else {
                vec![]
            });
        }
        let mut changes = Vec::new();
        for id in commit.parent_ids() {
            if self.for_parent(id)? != current {
                changes.push(Some(id.to_string()));
            }
        }
        Ok(changes)
    }
}

pub(super) fn changed_parents(
    repo: &Repository,
    commit: &Commit<'_>,
    path: &str,
) -> HostResult<Vec<Option<String>>> {
    FileHistoryEntries::new(repo, path).changed_parents(commit)
}

fn page(
    root: &Path,
    workspace_id: &str,
    instance_id: &str,
    path: &str,
    limit: usize,
    cursor: Option<&MobileGitHistoryCursor>,
    scan_cap: usize,
) -> HostResult<Value> {
    validate_path(path)?;
    validate_cursor(cursor)?;
    let repo = open_mobile_git_repository(root)?;
    let head = repo
        .head()
        .and_then(|r| r.peel_to_commit())
        .map_err(git_error)?
        .id();
    let refs = mobile_git_branch_refs(&repo)?;
    let mut digest = Sha256::new();
    digest.update(serde_json::to_vec(&json!({
        "version":1, "workspaceId":workspace_id, "instanceId":instance_id,
        "root":root.to_string_lossy(), "relativePath":path, "head":head.to_string(),
        "refs":refs.iter().map(|r| json!([r.remote,r.name,r.oid.to_string()])).collect::<Vec<_>>()
    })).map_err(|_| HostError::state("Cannot bind file history cursor."))?);
    let offset = cursor.map_or(0, |c| c.offset);
    let limit = limit.min(MAX_MOBILE_GIT_HISTORY_TOTAL - offset);
    let mut walk = repo.revwalk().map_err(git_error)?;
    let mut tips = HashSet::from([head]);
    walk.push(head).map_err(git_error)?;
    for reference in &refs {
        if tips.insert(reference.oid) {
            walk.push(reference.oid).map_err(git_error)?;
        }
    }
    walk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::TIME)
        .map_err(git_error)?;
    let mut matched = 0;
    let mut rows = Vec::new();
    let mut more = false;
    let mut scan_limited = false;
    let mut entries = FileHistoryEntries::new(&repo, path);
    for (index, id) in walk.enumerate() {
        if index >= scan_cap {
            scan_limited = true;
            break;
        }
        let id = id.map_err(git_error)?;
        let commit = repo.find_commit(id).map_err(git_error)?;
        let changes = entries.changed_parents(&commit)?;
        if changes.is_empty() {
            continue;
        }
        if matched == offset {
            if let Some(cursor) = cursor {
                if hex::encode(digest.clone().finalize()) != cursor.fingerprint {
                    return Err(HostError::state(
                        "File history changed. Refresh before loading more.",
                    ));
                }
            }
        }
        if matched >= offset + limit {
            more = true;
            break;
        }
        digest.update(id.as_bytes());
        matched += 1;
        if matched <= offset {
            continue;
        }
        rows.push(json!({
            "id":id.to_string(),
            "summary":commit.summary().ok().flatten().unwrap_or("").chars().take(240).collect::<String>(),
            "message":commit.message().unwrap_or("").chars().take(8192).collect::<String>(),
            "author":commit.author().name().unwrap_or("").chars().take(180).collect::<String>(),
            "timestamp":commit.time().seconds(),
            "parents":commit.parent_ids().map(|p| p.to_string()).collect::<Vec<_>>(),
            "changesAgainst":changes,
        }));
    }
    if cursor.is_some() && rows.is_empty() {
        return Err(HostError::state(
            "File history changed. Refresh before loading more.",
        ));
    }
    let next = (more && matched < MAX_MOBILE_GIT_HISTORY_TOTAL)
        .then(|| json!({"offset":matched, "fingerprint":hex::encode(digest.finalize())}));
    let reason = if scan_limited {
        Some("scan")
    } else if more && next.is_none() {
        Some("matches")
    } else {
        None
    };
    Ok(json!({"workspaceId":workspace_id,"instanceId":instance_id,
        "relativePath":path,"scope":"allBranches","commits":rows,
        "nextCursor":next,"limitReason":reason}))
}

#[cfg(test)]
mod tests {
    use super::super::workspace_git_revision_patch_scoped;
    use super::*;

    #[test]
    fn file_history_cache_reuses_immutable_trees_and_preserves_modes_and_absence() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let blob = repo.blob(b"same contents").unwrap();
        let mut builder = repo.treebuilder(None).unwrap();
        builder.insert("target.txt", blob, 0o100644).unwrap();
        let regular = builder.write().unwrap();
        builder.insert("target.txt", blob, 0o100755).unwrap();
        let executable = builder.write().unwrap();
        builder.remove("target.txt").unwrap();
        let absent = builder.write().unwrap();
        let mut ids = Vec::new();
        let mut trees = vec![regular; 128];
        trees.extend([executable, absent, regular]);
        for (i, tree) in trees.iter().enumerate() {
            let tree = repo.find_tree(*tree).unwrap();
            let parent = ids.last().map(|id| repo.find_commit(*id).unwrap());
            let parents = parent.iter().collect::<Vec<_>>();
            ids.push(
                repo.commit(None, &sig, &sig, &format!("commit {i}"), &tree, &parents)
                    .unwrap(),
            );
        }
        let mut cache = FileHistoryEntries::new(&repo, "target.txt");
        let mut matched = Vec::new();
        let mut baseline_reads = 0;
        for (i, id) in ids.iter().enumerate().rev() {
            let commit = repo.find_commit(*id).unwrap();
            let current = file_entry(&repo, commit.tree().unwrap(), "target.txt").unwrap();
            baseline_reads += 1;
            let expected = if i == 0 {
                if current.is_some() {
                    vec![None]
                } else {
                    vec![]
                }
            } else {
                let parent = repo.find_commit(ids[i - 1]).unwrap();
                baseline_reads += 1;
                if current != file_entry(&repo, parent.tree().unwrap(), "target.txt").unwrap() {
                    vec![Some(ids[i - 1].to_string())]
                } else {
                    vec![]
                }
            };
            let changes = cache.changed_parents(&commit).unwrap();
            assert_eq!(changes, expected);
            if !changes.is_empty() {
                matched.push(i);
            }
        }
        assert_eq!(matched, vec![130, 129, 128, 0]);
        assert_eq!(baseline_reads, 261);
        assert_eq!(cache.tree_reads, 3);
        assert_eq!(cache.parent_reads, 130);
        let mut other = FileHistoryEntries::new(&repo, "missing.txt");
        assert!(other
            .changed_parents(&repo.find_commit(ids[0]).unwrap())
            .unwrap()
            .is_empty());
        eprintln!(
            "File history tree/path resolutions: {baseline_reads} -> {}",
            cache.tree_reads
        );
    }

    #[test]
    fn file_history_cache_has_a_fixed_entry_bound() {
        let mut cache = HashMap::new();
        for i in 0..=MAX_CACHED_ENTRIES {
            let id = Oid::from_str(&format!("{i:040x}")).unwrap();
            remember_entry(&mut cache, id, None);
            assert!(cache.len() <= MAX_CACHED_ENTRIES);
        }
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn exact_history_pages_merge_parents_deletion_remote_and_stale_cursor() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let repo = Repository::init(&root).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        fn make(
            repo: &Repository,
            sig: &git2::Signature<'_>,
            name: &str,
            text: Option<&str>,
            other: &str,
            parents: &[Oid],
        ) -> Oid {
            let mut tree = repo.treebuilder(None).unwrap();
            if let Some(text) = text {
                tree.insert("target.txt", repo.blob(text.as_bytes()).unwrap(), 0o100644)
                    .unwrap();
            }
            tree.insert(
                "target-extra.txt",
                repo.blob(other.as_bytes()).unwrap(),
                0o100644,
            )
            .unwrap();
            let tree = repo.find_tree(tree.write().unwrap()).unwrap();
            let parents = parents
                .iter()
                .map(|id| repo.find_commit(*id).unwrap())
                .collect::<Vec<_>>();
            let parents = parents.iter().collect::<Vec<_>>();
            repo.commit(None, sig, sig, name, &tree, &parents).unwrap()
        }
        let base = make(&repo, &sig, "base", Some("base\n"), "one", &[]);
        let unrelated = make(&repo, &sig, "unrelated", Some("base\n"), "two", &[base]);
        let local = make(&repo, &sig, "local", Some("local\n"), "two", &[unrelated]);
        let remote = make(&repo, &sig, "remote", Some("remote\n"), "one", &[base]);
        let merged = make(
            &repo,
            &sig,
            "merge",
            Some("local\n"),
            "two",
            &[local, remote],
        );
        let deleted = make(&repo, &sig, "delete", None, "two", &[merged]);
        let unreachable = make(&repo, &sig, "unreachable", Some("hidden"), "one", &[]);
        repo.reference("refs/heads/main", deleted, true, "test")
            .unwrap();
        repo.set_head("refs/heads/main").unwrap();
        repo.reference("refs/remotes/origin/topic", remote, true, "test")
            .unwrap();
        let first = page(&root, "ws", "instance", "target.txt", 2, None, 100).unwrap();
        let rows = first["commits"].as_array().unwrap();
        assert_eq!(rows[0]["id"], deleted.to_string());
        assert_eq!(rows[1]["id"], merged.to_string());
        assert_eq!(rows[1]["changesAgainst"], json!([remote.to_string()]));
        let cursor: MobileGitHistoryCursor =
            serde_json::from_value(first["nextCursor"].clone()).unwrap();
        let second = page(
            &root,
            "ws",
            "instance",
            "target.txt",
            100,
            Some(&cursor),
            100,
        )
        .unwrap();
        let ids: HashSet<_> = second["commits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            ids,
            HashSet::from([base.to_string(), local.to_string(), remote.to_string()])
        );
        assert!(!ids.contains(&unrelated.to_string()));
        assert!(!ids.contains(&unreachable.to_string()));
        assert!(second["nextCursor"].is_null());
        assert_eq!(
            second["commits"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == base.to_string())
                .unwrap()["changesAgainst"],
            json!([null])
        );
        let patch = workspace_git_revision_patch_scoped(
            &root,
            Some(&remote.to_string()),
            &merged.to_string(),
            "target.txt",
            false,
            true,
        )
        .unwrap();
        assert!(patch["patch"].as_str().unwrap().contains("-remote"));
        assert!(patch["patch"].as_str().unwrap().contains("+local"));
        assert!(page(
            &root,
            "ws",
            "instance",
            "target-extra.txt",
            100,
            Some(&cursor),
            100
        )
        .is_err());
        assert!(page(
            &root,
            "ws",
            "new-instance",
            "target.txt",
            100,
            Some(&cursor),
            100
        )
        .is_err());
        repo.reference("refs/remotes/origin/topic", base, true, "changed")
            .unwrap();
        assert!(page(
            &root,
            "ws",
            "instance",
            "target.txt",
            100,
            Some(&cursor),
            100
        )
        .is_err());
        let empty = page(&root, "ws", "instance", "untracked.txt", 100, None, 100).unwrap();
        assert_eq!(empty["commits"], json!([]));
        let bounded = page(&root, "ws", "instance", "target.txt", 100, None, 1).unwrap();
        assert_eq!(bounded["limitReason"], "scan");
        assert!(bounded["nextCursor"].is_null());
        for bad in [
            "../target.txt",
            "/target.txt",
            "foo//bar",
            ".git/config",
            "src/../file",
            "C:/file",
            "a\\b",
        ] {
            assert!(
                page(&root, "ws", "instance", bad, 100, None, 100).is_err(),
                "{bad}"
            );
        }
    }
}
