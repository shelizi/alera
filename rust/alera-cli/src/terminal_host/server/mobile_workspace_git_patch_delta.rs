//! Bounded, exact line-copy encoding of already-authorized printable patches.
//! Old content is never a source of authority: a fresh patch is generated
//! first; every reused line has a matching SHA-256 fingerprint in that fresh patch.
//! Keep only line fingerprints on the Host, never the previous patch text.
//! The phone verifies the entire reconstructed printable patch digest.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

const MAX_PATCH_BYTES: usize = 512 * 1024;
const MAX_LINES: usize = 16_384;
const MAX_EDITS: usize = 256;
const MAX_ENTRIES: usize = 16;
const MAX_CACHE_BYTES: usize = 2 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(300);

type LineHash = [u8; 32];

struct Entry {
    scope: String,
    token: String,
    lines: Arc<[LineHash]>,
    at: Instant,
}

#[derive(Default)]
struct Cache {
    entries: VecDeque<Entry>,
    bytes: usize,
}

impl Cache {
    fn expire(&mut self, now: Instant) {
        self.entries
            .retain(|entry| now.saturating_duration_since(entry.at) < TTL);
        self.bytes = self
            .entries
            .iter()
            .map(|entry| entry.lines.len() * std::mem::size_of::<LineHash>())
            .sum();
    }

    fn get(&mut self, scope: &str, token: &str, now: Instant) -> Option<Arc<[LineHash]>> {
        self.expire(now);
        let position = self
            .entries
            .iter()
            .position(|entry| entry.scope == scope && entry.token == token)?;
        let entry = self.entries.remove(position)?;
        let result = entry.lines.clone();
        self.entries.push_back(entry);
        Some(result)
    }

    fn put(&mut self, scope: &str, token: &str, lines: Arc<[LineHash]>, now: Instant) {
        self.expire(now);
        if let Some(position) = self
            .entries
            .iter()
            .position(|entry| entry.scope == scope && entry.token == token)
        {
            if let Some(entry) = self.entries.remove(position) {
                self.bytes -= entry.lines.len() * std::mem::size_of::<LineHash>();
            }
        }
        self.bytes += lines.len() * std::mem::size_of::<LineHash>();
        self.entries.push_back(Entry {
            scope: scope.into(),
            token: token.into(),
            lines,
            at: now,
        });
        while self.entries.len() > MAX_ENTRIES || self.bytes > MAX_CACHE_BYTES {
            if let Some(entry) = self.entries.pop_front() {
                self.bytes -= entry.lines.len() * std::mem::size_of::<LineHash>();
            } else {
                break;
            }
        }
    }
}

static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();

fn eligible(patch: &str) -> bool {
    patch.len() <= MAX_PATCH_BYTES
        && patch.split_inclusive('\n').take(MAX_LINES + 1).count() <= MAX_LINES
}

fn line_hash(line: &str) -> LineHash {
    Sha256::digest(line.as_bytes()).into()
}

fn fingerprints(patch: &str) -> Option<Arc<[LineHash]>> {
    if !eligible(patch) {
        return None;
    }
    Some(
        patch
            .split_inclusive('\n')
            .map(line_hash)
            .collect::<Vec<_>>()
            .into(),
    )
}

pub(super) fn previous(scope: &str, token: &str) -> Option<Arc<[LineHash]>> {
    CACHE
        .get_or_init(Default::default)
        .lock()
        .ok()?
        .get(scope, token, Instant::now())
}

pub(super) fn remember(scope: &str, token: &str, patch: &str) {
    let Some(lines) = fingerprints(patch) else {
        return;
    };
    if let Ok(mut cache) = CACHE.get_or_init(Default::default).lock() {
        cache.put(scope, token, lines, Instant::now());
    }
}

enum Edit {
    Copy { start: usize, count: usize },
    Text(String),
}

/// Each edit either copies a range of exact old lines (including terminators)
/// or inserts fresh literal text. Prefer extending the last copy to preserve
/// runs even when many identical lines occur. No quadratic sequence diff.
pub(super) fn encode(old_lines: &[LineHash], fresh: &str) -> Option<Vec<Value>> {
    if old_lines.len() > MAX_LINES || !eligible(fresh) {
        return None;
    }
    let mut positions = HashMap::with_capacity(old_lines.len());
    for (index, hash) in old_lines.iter().enumerate() {
        positions.entry(*hash).or_insert(index);
    }
    let mut edits: Vec<Edit> = Vec::new();
    let mut copied = 0usize;
    for line in fresh.split_inclusive('\n') {
        let hash = line_hash(line);
        if let Some(Edit::Copy { start, count }) = edits.last_mut() {
            if old_lines.get(*start + *count).copied() == Some(hash) {
                *count += 1;
                copied += line.len();
                continue;
            }
        }
        if let Some(&start) = positions.get(&hash) {
            edits.push(Edit::Copy { start, count: 1 });
            copied += line.len();
        } else if let Some(Edit::Text(text)) = edits.last_mut() {
            text.push_str(line);
        } else {
            edits.push(Edit::Text(line.to_owned()));
        }
        if edits.len() > MAX_EDITS {
            return None;
        }
    }
    if copied == 0 {
        return None;
    }
    Some(
        edits
            .into_iter()
            .map(|edit| match edit {
                Edit::Copy { start, count } => json!([start, count]),
                Edit::Text(text) => json!(text),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(old: &str, fresh: &str) -> Option<Vec<Value>> {
        encode(&fingerprints(old)?, fresh)
    }

    fn reconstruct(old: &str, edits: &[Value]) -> String {
        let lines: Vec<_> = old.split_inclusive('\n').collect();
        let mut out = String::new();
        for edit in edits {
            if let Some(text) = edit.as_str() {
                out.push_str(text);
            } else {
                let start = edit[0].as_u64().unwrap() as usize;
                let count = edit[1].as_u64().unwrap() as usize;
                for line in &lines[start..start + count] {
                    out.push_str(line);
                }
            }
        }
        out
    }

    #[test]
    fn git_patch_delta_preserves_unicode_crlf_duplicates_and_no_final_newline() {
        let old = "header\r\n重複\r\n重複\r\n😀\nremove\nlast";
        let fresh = "header2\r\n重複\r\n重複\r\n😀\nnew\r\nlast";
        let edits = plan(old, fresh).unwrap();
        assert_eq!(reconstruct(old, &edits), fresh);
        assert_eq!(reconstruct(old, &plan(old, "last").unwrap()), "last");
        assert!(plan(old, "").is_none());
        assert!(plan(old, "totally different").is_none());
        assert!(plan(&"x\n".repeat(MAX_LINES + 1), "x\n").is_none());
        let old = "a\n".repeat(MAX_EDITS + 1);
        let fresh = "a\nb\n".repeat(MAX_EDITS);
        assert!(plan(&old, &fresh).is_none());
    }

    #[test]
    fn git_patch_delta_cache_is_bounded_scoped_and_expires() {
        let mut cache = Cache::default();
        let now = Instant::now();
        let secret = fingerprints("secret\n").unwrap();
        cache.put("scope", "token", secret.clone(), now);
        assert!(cache.get("other", "token", now).is_none());
        assert_eq!(
            cache.get("scope", "token", now).unwrap().as_ref(),
            secret.as_ref()
        );
        assert!(cache.get("scope", "token", now + TTL).is_none());
        let large = fingerprints(&"x\n".repeat(MAX_LINES)).unwrap();
        for i in 0..20 {
            cache.put("scope", &i.to_string(), large.clone(), now);
        }
        assert_eq!(cache.entries.len(), 4);
        assert_eq!(cache.bytes, MAX_CACHE_BYTES);
        assert!(cache.get("scope", "0", now).is_none());
        assert!(cache.get("scope", "19", now).is_some());
        for i in 0..30 {
            cache.put("small", &i.to_string(), fingerprints("x").unwrap(), now);
        }
        assert!(cache.entries.len() <= MAX_ENTRIES);
        assert!(cache.bytes <= MAX_CACHE_BYTES);
    }
}
