//! Bounded, short-lived OID prefixes for mobile history. Each request still
//! opens its registered repository, resolves current branch tips, validates
//! the cursor digest, and reads the requested commit objects from Git.
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use git2::{Oid, Repository, Revwalk};

use crate::terminal_host::host_error::{HostError, HostResult};

const MAX_ENTRIES: usize = 24;
const MAX_IDS: usize = 1001;
// Short linear prefixes benefit from bounded traversal. Deep prefixes
// can be slower, so cap both the work and the possible fallback overhead.
const MAX_LINEAR_REFRESH_IDS: usize = 256;
const TTL: Duration = Duration::from_secs(30);

type Key = [u8; 32];

#[derive(Clone)]
struct Prefix {
    ids: Arc<[Oid]>,
    complete: bool,
    created: Instant,
}

#[derive(Default)]
struct Cache {
    entries: VecDeque<(Key, Prefix)>,
}

impl Cache {
    fn get(&mut self, key: Key, required: usize, now: Instant) -> Option<Prefix> {
        self.entries.retain(|(_, entry)| now.saturating_duration_since(entry.created) < TTL);
        let position = self.entries.iter().position(|(candidate, entry)| {
            *candidate == key && (entry.complete || entry.ids.len() >= required)
        })?;
        let entry = self.entries.remove(position)?;
        let result = entry.1.clone();
        self.entries.push_back(entry);
        Some(result)
    }

    fn insert(&mut self, key: Key, prefix: Prefix) {
        self.entries.retain(|(_, entry)| prefix.created.saturating_duration_since(entry.created) < TTL);
        if let Some(position) = self.entries.iter().position(|(candidate, _)| *candidate == key) {
            let old = self.entries.remove(position).expect("known cache position").1;
            if old.complete || old.ids.len() > prefix.ids.len() {
                self.entries.push_back((key, old));
                return;
            }
        }
        self.entries.push_back((key, prefix));
        while self.entries.len() > MAX_ENTRIES {
            self.entries.pop_front();
        }
    }

    /// Prefer freshly verified IDs over contradictory cached IDs. A longer
    /// compatible entry can keep its original TTL, but must not renew it.
    fn insert_verified(&mut self, key: Key, prefix: Prefix) {
        self.entries.retain(|(_, entry)| prefix.created.saturating_duration_since(entry.created) < TTL);
        if let Some(position) = self.entries.iter().position(|(candidate, _)| *candidate == key) {
            let old = self.entries.remove(position).expect("known cache position").1;
            if !prefix.complete && old.ids.len() > prefix.ids.len()
                && old.ids.starts_with(prefix.ids.as_ref()) {
                self.entries.push_back((key, old));
                return;
            }
        }
        self.insert(key, prefix);
    }
}

static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();

fn cache() -> &'static Mutex<Cache> {
    CACHE.get_or_init(|| Mutex::new(Cache::default()))
}

/// A shallow boundary or graft can change ancestry without changing a tip
/// OID. Avoid caching these repositories. Linked worktrees use a shared
/// gitdir; inspect the common directory's graft marker too.
pub(super) fn eligible(repo: &Repository) -> bool {
    if repo.is_shallow() || repo.path().join("info/grafts").exists() {
        return false;
    }
    let common = repo.path().join("commondir");
    if common.exists() {
        let Ok(metadata) = std::fs::metadata(&common) else { return false };
        if metadata.len() > 4096 {
            return false;
        }
        let Ok(value) = std::fs::read_to_string(common) else { return false };
        let dir = Path::new(value.trim());
        if dir.as_os_str().is_empty() || repo.path().join(dir).join("info/grafts").exists() {
            return false;
        }
    }
    // Replacement refs may also modify ancestry without moving branch tips.
    repo.references_glob("refs/replace/*")
        .map(|mut refs| refs.next().is_none())
        .unwrap_or(false)
}

fn collect(
    walk: impl Iterator<Item = Result<Oid, git2::Error>>,
    required: usize,
    target: usize,
) -> HostResult<Prefix> {
    let mut ids = Vec::with_capacity(target);
    let mut complete = true;
    for entry in walk.take(target) {
        match entry {
            Ok(id) => ids.push(id),
            // Speculative lookahead must not make the requested page fail.
            Err(_) if ids.len() >= required => {
                complete = false;
                break;
            }
            Err(error) => return Err(HostError::state(format!("Git history failed: {error}"))),
        }
    }
    complete &= ids.len() < target;
    Ok(Prefix { ids: Arc::from(ids), complete, created: Instant::now() })
}

/// Construct the actual Git traversal only if a validated prefix is not
/// available. Tip order and sorting must match the legacy eager walk.
pub(super) fn build_walk(
    repo: &Repository,
    head: Option<Oid>,
    branches: impl Iterator<Item = Oid>,
    tag: Option<Oid>,
) -> HostResult<Revwalk<'_>> {
    let error = |error| HostError::state(format!("Git history failed: {error}"));
    let mut walk = repo.revwalk().map_err(error)?;
    let mut tips = std::collections::HashSet::new();
    for id in head.into_iter().chain(branches) {
        if tips.insert(id) {
            walk.push(id).map_err(error)?;
        }
    }
    if let Some(id) = tag {
        walk.push(id).map_err(|_| HostError::state("Tag history is unavailable"))?;
    }
    walk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::TIME).map_err(error)?;
    Ok(walk)
}

/// The digest is computed from freshly resolved traversal roots, not from a
/// client-supplied cursor. No network or Git IO happens under the cache lock.
pub(super) fn history_ids<I>(
    key: Option<Key>,
    required: usize,
    extending: bool,
    make_walk: impl FnOnce() -> HostResult<I>,
) -> HostResult<Arc<[Oid]>>
where
    I: Iterator<Item = Result<Oid, git2::Error>>,
{
    if let Some(key) = key {
        if let Some(prefix) = cache().lock().ok().and_then(|mut cache| cache.get(key, required, Instant::now())) {
            return Ok(prefix.ids);
        }
    }
    // Do not expand the first cold request. On the second page amortize
    // additional walks by collecting the bounded remaining OID prefix.
    let target = if extending && key.is_some() { MAX_IDS.max(required) } else { required };
    let prefix = collect(make_walk()?, required, target)?;
    let ids = prefix.ids.clone();
    if let Some(key) = key {
        if let Ok(mut cache) = cache().lock() {
            cache.insert(key, prefix);
        }
    }
    Ok(ids)
}

/// Always traverse Git for revalidation; only seed the paging cache after
/// the fresh traversal succeeds. A client proof cannot supply cached IDs.
pub(super) fn revalidate_history_ids<I>(
    key: Key,
    required: usize,
    make_walk: impl FnOnce() -> HostResult<I>,
) -> HostResult<Arc<[Oid]>>
where
    I: Iterator<Item = Result<Oid, git2::Error>>,
{
    let prefix = collect(make_walk()?, required, required)?;
    let ids = prefix.ids.clone();
    if let Ok(mut cache) = cache().lock() {
        cache.insert_verified(key, prefix);
    }
    Ok(ids)
}

/// A single root with at most one parent per visited commit has this exact
/// topological prefix regardless of timestamps. Merges, repeated IDs or
/// unreadable objects decline the shortcut. Only eligible repos may use it.
fn linear_prefix(repo: &Repository, tip: Oid, count: usize) -> Result<Option<Vec<Oid>>, git2::Error> {
    let mut ids = Vec::with_capacity(count);
    let mut seen = std::collections::HashSet::with_capacity(count);
    let mut next = Some(tip);
    while ids.len() < count {
        let Some(id) = next else { break };
        if !seen.insert(id) { return Ok(None); }
        let commit = repo.find_commit(id)?;
        if commit.parent_count() > 1 { return Ok(None); }
        ids.push(id);
        next = commit.parent_ids().next();
    }
    Ok(Some(ids))
}

/// Freshly check the requested prefix, including its lookahead. The caller
/// must exclude shallow/grafted/replacement-ref repositories and multiple
/// roots. Both traversals use the same verified-cache insertion path.
pub(super) fn revalidate_single_root_history_ids(
    key: Key, required: usize, repo: &Repository, tip: Oid,
) -> HostResult<Arc<[Oid]>> {
    if required <= MAX_LINEAR_REFRESH_IDS {
        if let Ok(Some(ids)) = linear_prefix(repo, tip, required) {
            return revalidate_history_ids(key, required, || Ok(ids.into_iter().map(Ok)));
        }
    }
    revalidate_history_ids(key, required,
        || build_walk(repo, Some(tip), std::iter::empty(), None))
}

/// First pages can reuse a validated prefix. A cold single-root request
/// needs only the requested rows and their lookahead, not the entire DAG.
/// Extending pages keep the original amortized revwalk cache path.
pub(super) fn single_root_first_page_ids(
    key: Key, required: usize, repo: &Repository, tip: Oid,
) -> HostResult<Arc<[Oid]>> {
    if let Some(prefix) = cache().lock().ok().and_then(|mut cache| cache.get(key, required, Instant::now())) {
        return Ok(prefix.ids);
    }
    revalidate_single_root_history_ids(key, required, repo, tip)
}

#[cfg(test)]
pub(super) fn evict_test_prefix(key: Key) {
    cache().lock().unwrap().entries.retain(|(candidate, _)| *candidate != key);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn oid(n: usize) -> Oid {
        Oid::from_str(&format!("{n:040x}")).unwrap()
    }

    #[test]
    fn mobile_git_history_cache_amortizes_pages_and_preserves_prefix() {
        let key = [42; 32];
        let count = Cell::new(0);
        let walk = || (1..=1200).map(|n| {
            count.set(count.get() + 1);
            Ok(oid(n))
        });
        let first = history_ids(Some(key), 61, false, || Ok(walk())).unwrap();
        assert_eq!(first.len(), 61);
        let all = history_ids(Some(key), 161, true, || Ok(walk())).unwrap();
        assert_eq!(all.len(), 1001);
        assert_eq!(&all[..61], first.as_ref());
        for offset in (160..1000).step_by(100) {
            let prefix = history_ids(Some(key), (offset + 101).min(1001), true, || Ok(walk())).unwrap();
            assert!(Arc::ptr_eq(&prefix, &all));
        }
        assert_eq!(count.get(), 1062);
        let warm = history_ids(Some(key), 61, false, || Ok(walk())).unwrap();
        assert!(Arc::ptr_eq(&warm, &all));
        assert_eq!(count.get(), 1062);
        // Different current tips must never hit the prior prefix.
        let different = history_ids(Some([43; 32]), 61, false, || Ok((2000..2061).map(|n| Ok(oid(n))))).unwrap();
        assert_eq!(different[0], oid(2000));
        eprintln!("mobile Git history OID visits: cached=1062; previous=6111 (60 + subsequent 100-commit pages through 1000)");
    }

    #[test]
    fn mobile_git_history_cache_bounds_and_expiration() {
        let now = Instant::now();
        let mut cache = Cache::default();
        for n in 0..MAX_ENTRIES + 1 {
            cache.insert([n as u8; 32], Prefix {
                ids: Arc::from([oid(n)]),
                complete: true,
                created: now,
            });
        }
        assert_eq!(cache.entries.len(), MAX_ENTRIES);
        assert!(cache.get([0; 32], 100, now).is_none());
        assert!(cache.get([1; 32], 100, now).is_some());
        assert!(cache.get([1; 32], 100, now + TTL).is_none());
        assert!(cache.entries.is_empty());
    }

    #[test]
    fn mobile_git_history_cache_refresh_seeds_pages_but_never_trusts_old_prefix() {
        let key = [91; 32];
        let stale = history_ids(Some(key), 101, true,
            || Ok((1..=1200).map(|n| Ok(oid(n))))).unwrap();
        assert_eq!(stale.len(), MAX_IDS);
        let visits = Cell::new(0);
        let fresh = revalidate_history_ids(key, 161, || Ok((2000..2200).map(|n| {
            visits.set(visits.get() + 1);
            Ok(oid(n))
        }))).unwrap();
        assert_eq!(visits.get(), 161);
        assert_eq!(fresh[0], oid(2000));
        let page = history_ids::<std::iter::Empty<Result<Oid, git2::Error>>>(Some(key), 121, true,
            || panic!("freshly verified prefix must satisfy the next page")).unwrap();
        assert!(Arc::ptr_eq(&fresh, &page));
        // Even a warm verified prefix cannot suppress a failing fresh walk.
        assert!(revalidate_history_ids::<std::iter::Empty<Result<Oid, git2::Error>>>(key, 121,
            || Err(HostError::state("fixture setup failed"))).is_err());
    }

    #[test]
    fn mobile_git_history_cache_refresh_preserves_compatible_tail_without_renewing_ttl() {
        let now = Instant::now();
        let key = [92; 32];
        let mut cache = Cache::default();
        let old: Arc<[Oid]> = Arc::from((1..=100).map(oid).collect::<Vec<_>>());
        cache.insert(key, Prefix { ids: old.clone(), complete: false, created: now });
        let refreshed_at = now + Duration::from_secs(10);
        cache.insert_verified(key, Prefix { ids: Arc::from(&old[..60]), complete: false, created: refreshed_at });
        assert!(Arc::ptr_eq(&cache.get(key, 100, refreshed_at).unwrap().ids, &old));
        assert!(cache.get(key, 60, now + TTL).is_none());
        // A fresh complete traversal disproves an older cached tail.
        cache.insert(key, Prefix { ids: old.clone(), complete: false, created: refreshed_at });
        cache.insert_verified(key, Prefix { ids: Arc::from(&old[..60]), complete: true, created: refreshed_at });
        let complete = cache.get(key, 100, refreshed_at).unwrap();
        assert_eq!(complete.ids.len(), 60);
        assert!(complete.complete);
    }

    #[test]
    fn mobile_git_history_cache_skips_real_revwalk_setup_on_warm_pages() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let mut tips = Vec::new();
        for i in 0..256 {
            let parent = tips.last().map(|id| repo.find_commit(*id).unwrap());
            let parents = parent.iter().collect::<Vec<_>>();
            let id = repo.commit(None, &sig, &sig, &format!("commit {i}"), &tree, &parents).unwrap();
            repo.reference(&format!("refs/heads/topic/{i:03}"), id, false, "fixture").unwrap();
            tips.push(id);
        }
        let head = *tips.last().unwrap();
        repo.reference("refs/heads/main", head, true, "fixture").unwrap();
        repo.set_head("refs/heads/main").unwrap();
        let key = [86; 32];
        let make_walk = || build_walk(&repo, Some(head), tips.iter().copied(), None);
        let first = history_ids(Some(key), 41, false, make_walk).unwrap();
        let cached = history_ids(Some(key), 101, true, make_walk).unwrap();
        let direct = history_ids(None, 257, false, make_walk).unwrap();
        assert_eq!(cached.as_ref(), direct.as_ref());
        assert_eq!(first.as_ref(), &direct[..41]);
        assert_eq!(cached.len(), 256);

        // Isolate setup cost with the same warm repository and validated
        // prefix. The old path creates and pushes the walk before cache lookup.
        let builds = Cell::new(0);
        let mut eager_time = Duration::ZERO;
        let mut lazy_time = Duration::ZERO;
        const ROUNDS: usize = 12;
        for round in 0..ROUNDS {
            for lazy in [round % 2 == 0, round % 2 != 0] {
                let start = Instant::now();
                let ids = if lazy {
                    let ids = history_ids(Some(key), 201, true, || {
                        builds.set(builds.get() + 1);
                        make_walk()
                    }).unwrap();
                    lazy_time += start.elapsed();
                    ids
                } else {
                    let walk = make_walk().unwrap();
                    let ids = history_ids(Some(key), 201, true, || Ok(walk)).unwrap();
                    eager_time += start.elapsed();
                    ids
                };
                assert!(Arc::ptr_eq(&ids, &cached));
            }
        }
        assert_eq!(builds.get(), 0);
        // A proof revalidation or non-cacheable request must still run the
        // factory and surface setup failures, even with a warm prior prefix.
        let failed = history_ids::<Revwalk<'_>>(None, 201, true, || {
            builds.set(builds.get() + 1);
            Err(HostError::state("fixture setup failed"))
        });
        assert!(failed.is_err());
        assert_eq!(builds.get(), 1);
        eprintln!("Git history warm prefix setup (256 distinct tips, {ROUNDS} paired rounds): eager {:?}, lazy {:?}; warm walk builds {ROUNDS} -> 0",
            eager_time / ROUNDS as u32, lazy_time / ROUNDS as u32);
    }

    #[test]
    fn mobile_git_history_linear_prefix_experiment() {
        // Compare the production algorithm with the original traversal,
        // including sizes above the production refresh cap.
        let dir = tempfile::tempdir().unwrap();
        let repo = Repository::init(dir.path()).unwrap();
        let tree = repo.find_tree(repo.treebuilder(None).unwrap().write().unwrap()).unwrap();
        let mut ids = Vec::new();
        for i in 0..1024 {
            // Deliberately non-monotonic commit times: topology must win.
            let sig = git2::Signature::new("Test", "test@example.invalid",
                &git2::Time::new(1_700_000_000 + (i % 17) as i64, 0)).unwrap();
            let parent = ids.last().map(|id| repo.find_commit(*id).unwrap());
            let parents = parent.iter().collect::<Vec<_>>();
            ids.push(repo.commit(None, &sig, &sig, &format!("commit {i}"), &tree, &parents).unwrap());
        }
        let tip = *ids.last().unwrap();
        for count in [61, 81, 501, 1001] {
            let mut legacy = Vec::new();
            let mut narrow = Vec::new();
            for round in 0..5 {
                for linear in [round % 2 == 0, round % 2 != 0] {
                    let fresh = Repository::open(dir.path()).unwrap();
                    assert!(eligible(&fresh));
                    let start = Instant::now();
                    let result = if linear {
                        linear_prefix(&fresh, tip, count).unwrap().unwrap()
                    } else {
                        build_walk(&fresh, Some(tip), std::iter::empty(), None).unwrap()
                            .take(count).collect::<Result<Vec<_>, _>>().unwrap()
                    };
                    let elapsed = start.elapsed();
                    if linear { narrow.push(elapsed); } else { legacy.push(elapsed); }
                    assert!(result.iter().copied().eq(ids.iter().rev().copied().take(count)));
                }
            }
            legacy.sort_unstable();
            narrow.sort_unstable();
            eprintln!("linear prefix {count}/1024 commits: revwalk {:?}; bounded {:?}", legacy[2], narrow[2]);
        }
        // A merge inside the requested prefix must decline the shortcut.
        let sig = git2::Signature::now("Test", "test@example.invalid").unwrap();
        let left = repo.find_commit(tip).unwrap();
        let right = repo.find_commit(ids[900]).unwrap();
        let merge = repo.commit(None, &sig, &sig, "merge", &tree, &[&left, &right]).unwrap();
        assert!(linear_prefix(&repo, merge, 61).unwrap().is_none());
        let child = repo.commit(None, &sig, &sig, "after merge", &tree, &[&repo.find_commit(merge).unwrap()]).unwrap();
        assert!(linear_prefix(&repo, child, 2).unwrap().is_none());
        assert_eq!(linear_prefix(&repo, child, 1).unwrap().unwrap(), vec![child]);
        assert_eq!(linear_prefix(&repo, ids[0], 61).unwrap().unwrap(), vec![ids[0]]);
        // Check the actual production path against the original ordering,
        // including short histories, merge fallback and the refresh cap.
        for (i, (root, count)) in [(tip, 61), (tip, 257), (child, 1),
            (child, 61), (ids[0], 61)].into_iter().enumerate() {
            let expected = build_walk(&repo, Some(root), std::iter::empty(), None).unwrap()
                .take(count).collect::<Result<Vec<_>, _>>().unwrap();
            let actual = revalidate_single_root_history_ids([101 + i as u8; 32], count, &repo, root).unwrap();
            assert_eq!(actual.as_ref(), expected.as_slice());
            let key = [111 + i as u8; 32];
            evict_test_prefix(key);
            let first = single_root_first_page_ids(key, count, &repo, root).unwrap();
            assert_eq!(first.as_ref(), expected.as_slice());
            let warm = single_root_first_page_ids(key, count, &repo, root).unwrap();
            assert!(Arc::ptr_eq(&first, &warm));
        }
        // The first page is bounded; extending a page retains the normal
        // prefetch behavior and the exact original prefix.
        let key = [116; 32];
        evict_test_prefix(key);
        let first = single_root_first_page_ids(key, 61, &repo, tip).unwrap();
        assert_eq!(first.len(), 61);
        let extended = history_ids(Some(key), 101, true,
            || build_walk(&repo, Some(tip), std::iter::empty(), None)).unwrap();
        assert_eq!(extended.len(), MAX_IDS);
        assert_eq!(&extended[..61], first.as_ref());
        assert!(Arc::ptr_eq(&extended, &single_root_first_page_ids(key, 61, &repo, tip).unwrap()));
        let missing = oid(99999);
        assert!(linear_prefix(&repo, missing, 61).is_err());
        assert!(revalidate_single_root_history_ids([107; 32], 61, &repo, missing).is_err());
        repo.reference(&format!("refs/replace/{tip}"), ids[0], false, "fixture").unwrap();
        assert!(!eligible(&repo));
    }

    #[test]
    fn mobile_git_history_cache_speculative_error_does_not_fail_current_page() {
        let entries = || [
            Ok(oid(1)),
            Ok(oid(2)),
            Err(git2::Error::from_str("missing object")),
        ].into_iter();
        let prefix = collect(entries(), 2, 100).unwrap();
        assert_eq!(prefix.ids.len(), 2);
        assert!(!prefix.complete);
        assert!(collect(entries(), 3, 100).is_err());
    }
}
