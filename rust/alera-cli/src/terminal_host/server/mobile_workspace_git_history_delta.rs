//! Changed-root history synchronization. Cache only exact served OID prefixes,
//! not commit bodies or authorization. Every delta uses a new Git traversal.
use super::{MobileGitHistorySnapshot, MAX_MOBILE_GIT_HISTORY_TOTAL};
use git2::Oid;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

const CAP: usize = 24;
const TTL: Duration = Duration::from_secs(300);
struct Entry {
    scope: String,
    proof: MobileGitHistorySnapshot,
    ids: Arc<[Oid]>,
    created: Instant,
}
static CACHE: OnceLock<Mutex<VecDeque<Entry>>> = OnceLock::new();

fn cache() -> &'static Mutex<VecDeque<Entry>> {
    CACHE.get_or_init(|| Mutex::new(VecDeque::new()))
}

pub(super) fn get(scope: &str, proof: &MobileGitHistorySnapshot) -> Option<Arc<[Oid]>> {
    let mut entries = cache().lock().ok()?;
    let now = Instant::now();
    entries.retain(|entry| now.saturating_duration_since(entry.created) < TTL);
    let position = entries
        .iter()
        .position(|entry| entry.scope == scope && &entry.proof == proof)?;
    let entry = entries.remove(position)?;
    let ids = entry.ids.clone();
    entries.push_back(entry);
    Some(ids)
}

pub(super) fn remember(scope: &str, proof: &MobileGitHistorySnapshot, ids: &[Oid]) {
    if ids.len() != proof.count || ids.is_empty() || ids.len() > MAX_MOBILE_GIT_HISTORY_TOTAL {
        return;
    }
    if let Ok(mut entries) = cache().lock() {
        let now = Instant::now();
        entries.retain(|entry| {
            now.saturating_duration_since(entry.created) < TTL
                && !(entry.scope == scope && &entry.proof == proof)
        });
        entries.push_back(Entry {
            scope: scope.into(),
            proof: proof.clone(),
            ids: Arc::from(ids),
            created: now,
        });
        while entries.len() > CAP {
            entries.pop_front();
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Edit {
    Reuse(usize, usize),
    New(Oid),
}

/// Preserve the previous loaded depth, extending just far enough to retain
/// old commits displaced by new ones. Never keep unreachable/old-only rows.
/// Large rewrites and missing overlap return an ordinary first page.
pub(super) fn plan(old: &[Oid], fresh: &[Oid], limit: usize) -> Option<(usize, Vec<Edit>)> {
    let old_index = old
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, i))
        .collect::<HashMap<_, _>>();
    if old_index.len() != old.len() {
        return None;
    }
    let fresh = &fresh[..fresh.len().min(MAX_MOBILE_GIT_HISTORY_TOTAL)];
    let last_overlap = fresh.iter().rposition(|oid| old_index.contains_key(oid))?;
    let count = old.len().max(limit).max(last_overlap + 1).min(fresh.len());
    let mut edits = Vec::new();
    let mut new_count = 0;
    for &oid in &fresh[..count] {
        if let Some(&i) = old_index.get(&oid) {
            if let Some(Edit::Reuse(start, len)) = edits.last_mut() {
                if *start + *len == i {
                    *len += 1;
                    continue;
                }
            }
            edits.push(Edit::Reuse(i, 1));
        } else {
            new_count += 1;
            if new_count > limit {
                return None;
            }
            edits.push(Edit::New(oid));
        }
    }
    Some((count, edits))
}

/// Public, reproducible receipt over the entire reconstructed sequence.
pub(super) fn order_fingerprint(
    proof: &MobileGitHistorySnapshot,
    truncated: bool,
    ids: &[Oid],
) -> String {
    let mut digest = Sha256::new();
    digest.update(
        format!(
            "mobile-git-history-delta-v1\n{}\n{}\n{}\n",
            proof.roots_fingerprint,
            proof.fingerprint,
            u8::from(truncated)
        )
        .as_bytes(),
    );
    for id in ids {
        digest.update(id.to_string().as_bytes());
    }
    hex::encode(digest.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn oid(n: usize) -> Oid {
        Oid::from_str(&format!("{n:040x}")).unwrap()
    }
    #[test]
    fn changed_history_delta_preserves_depth_and_exact_order() {
        let old = (1..=105).map(oid).collect::<Vec<_>>();
        let mut fresh = vec![oid(200)];
        fresh.extend(old.iter().copied());
        fresh.extend([oid(300), oid(301)]);
        assert_eq!(
            plan(&old, &fresh, 60),
            Some((106, vec![Edit::New(oid(200)), Edit::Reuse(0, 105)]))
        );
        let changed = [oid(3), oid(1), oid(200), oid(5)];
        assert_eq!(
            plan(&old, &changed, 2),
            Some((
                4,
                vec![
                    Edit::Reuse(2, 1),
                    Edit::Reuse(0, 1),
                    Edit::New(oid(200)),
                    Edit::Reuse(4, 1)
                ]
            ))
        );
        assert!(plan(&old, &[oid(900)], 60).is_none());
        assert!(plan(&old, &[oid(900), oid(901), oid(1)], 1).is_none());
        let proof = MobileGitHistorySnapshot {
            count: old.len(),
            roots_fingerprint: "1".repeat(64),
            fingerprint: "2".repeat(64),
        };
        remember("fixture", &proof, &old);
        assert_eq!(get("fixture", &proof).unwrap().as_ref(), old.as_slice());
        assert!(get("different", &proof).is_none());
        let mut bad = proof.clone();
        bad.fingerprint = "3".repeat(64);
        assert!(get("fixture", &bad).is_none());
    }
}
