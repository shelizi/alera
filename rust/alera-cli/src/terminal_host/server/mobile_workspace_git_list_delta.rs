//! Bounded presentation snapshots. The authoritative Git query always runs
//! before this encoder; a cached list never authorizes a mutation.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

const MAX_ENTRIES: usize = 16;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_AGE: Duration = Duration::from_secs(300);

struct Entry {
    scope: String,
    token: String,
    value: Arc<Value>,
    bytes: usize,
    at: Instant,
}

static CACHE: OnceLock<Mutex<VecDeque<Entry>>> = OnceLock::new();

fn canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            out.push('{');
            let mut keys: Vec<_> = map.keys().collect();
            keys.sort_unstable();
            for (i, key) in keys.into_iter().enumerate() {
                if i != 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).expect("string JSON"));
                out.push(':');
                canonical(&map[key], out);
            }
            out.push('}');
        }
        Value::Array(rows) => {
            out.push('[');
            for (i, row) in rows.iter().enumerate() {
                if i != 0 {
                    out.push(',');
                }
                canonical(row, out);
            }
            out.push(']');
        }
        _ => out.push_str(&value.to_string()),
    }
}

fn fingerprint(value: &Value) -> (String, usize) {
    let mut encoded = String::new();
    canonical(value, &mut encoded);
    (
        hex::encode(Sha256::digest(encoded.as_bytes())),
        encoded.len(),
    )
}

/// Each array contains either a fresh row or [old_start, length].
/// Omitted old rows are deletions. Reuse includes every field, not just OID.
fn delta(old: &[Value], new: &[Value], identity: &str) -> Option<Vec<Value>> {
    let mut index = HashMap::new();
    for (i, row) in old.iter().enumerate() {
        if index.insert(row.get(identity)?.as_str()?, i).is_some() {
            return None;
        }
    }
    let mut result = Vec::new();
    let mut run: Option<(usize, usize)> = None;
    for row in new {
        let matched = index
            .get(row.get(identity)?.as_str()?)
            .copied()
            .filter(|i| &old[*i] == row);
        match (run, matched) {
            (Some((start, len)), Some(i)) if i == start + len => {
                run = Some((start, len + 1));
                continue;
            }
            _ => {}
        }
        if let Some((start, len)) = run.take() {
            result.push(json!([start, len]));
        }
        if let Some(i) = matched {
            run = Some((i, 1));
        } else {
            result.push(row.clone());
        }
    }
    if let Some((start, len)) = run {
        result.push(json!([start, len]));
    }
    Some(result)
}

// Only bounded cache bookkeeping and Arc cloning happen under the lock.
// Retired snapshots are returned so large JSON trees are dropped afterwards.
fn exchange(
    cache: &mut VecDeque<Entry>,
    known: Option<&str>,
    current: Entry,
) -> (Option<Arc<Value>>, Vec<Entry>) {
    let now = current.at;
    let previous = known
        .and_then(|known| {
            cache.iter().find(|entry| {
                entry.scope == current.scope
                    && entry.token == known
                    && now.saturating_duration_since(entry.at) <= MAX_AGE
            })
        })
        .map(|entry| Arc::clone(&entry.value));
    let mut retired = Vec::new();
    let mut i = 0;
    while i < cache.len() {
        let entry = &cache[i];
        if now.saturating_duration_since(entry.at) > MAX_AGE
            || (entry.scope == current.scope && entry.token == current.token)
        {
            retired.push(cache.remove(i).expect("valid cache index"));
        } else {
            i += 1;
        }
    }
    cache.push_back(current);
    let mut total = cache.iter().map(|entry| entry.bytes).sum::<usize>();
    while cache.len() > MAX_ENTRIES || total > MAX_BYTES {
        let entry = cache.pop_front().expect("nonempty over-budget cache");
        total -= entry.bytes;
        retired.push(entry);
    }
    (previous, retired)
}

#[derive(Default)]
struct ByteCount(usize);

impl std::io::Write for ByteCount {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 += bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn serialized_len(value: &Value) -> Option<usize> {
    let mut count = ByteCount::default();
    serde_json::to_writer(&mut count, value).ok()?;
    Some(count.0)
}

fn full_response_len(bytes: usize, token: &str, empty: bool) -> usize {
    // Canonical object key ordering changes no byte lengths. The SHA-256
    // token contains only ASCII hex; the caller excludes an existing key.
    bytes + b"\"listSnapshot\":\"\"".len() + token.len() + usize::from(!empty)
}

fn render(
    current: &Value,
    token: &str,
    bytes: usize,
    previous: Option<(&str, &Value)>,
    identity: &str,
) -> Value {
    if let Some((known, previous)) = previous {
        let mut edits = json!({"base": known});
        let mut valid = true;
        for key in ["items", "remoteItems"] {
            match (previous.get(key), current.get(key)) {
                (Some(a), Some(b)) => {
                    if let Some(rows) = a
                        .as_array()
                        .zip(b.as_array())
                        .and_then(|(a, b)| delta(a, b, identity))
                    {
                        edits[key] = json!(rows);
                    } else {
                        valid = false;
                    }
                }
                (None, None) => {}
                _ => valid = false,
            }
        }
        if valid {
            let fields = current.as_object().expect("catalog object");
            // Do not clone full arrays merely to remove them again. On a
            // successful delta, only metadata and changed rows are copied.
            let mut map = fields
                .iter()
                .filter(|(key, _)| key.as_str() != "items" && key.as_str() != "remoteItems")
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect::<serde_json::Map<String, Value>>();
            map.insert("listSnapshot".into(), json!(token));
            map.insert("listDelta".into(), edits);
            let candidate = Value::Object(map);
            if serialized_len(&candidate)
                .is_some_and(|len| len < full_response_len(bytes, token, fields.is_empty()))
            {
                return candidate;
            }
        }
    }
    let mut response = current.clone();
    response["listSnapshot"] = json!(token);
    response
}

fn encode(
    cache: &Mutex<VecDeque<Entry>>,
    scope: String,
    request: &Value,
    current: Value,
    identity: &str,
) -> Value {
    if request.get("listDeltaV1") != Some(&Value::Bool(true)) {
        return current;
    }
    if !current.is_object() || current.get("listSnapshot").is_some() {
        return current;
    }
    let (token, bytes) = fingerprint(&current);
    if bytes > MAX_BYTES / 2 {
        return current;
    }
    let known = request
        .get("knownListSnapshot")
        .and_then(Value::as_str)
        .filter(|token| token.len() == 64);
    let current = Arc::new(current);
    let (previous, retired) = {
        let Ok(mut cache) = cache.lock() else {
            return Arc::try_unwrap(current).expect("snapshot not shared yet");
        };
        exchange(
            &mut cache,
            known,
            Entry {
                scope,
                token: token.clone(),
                value: Arc::clone(&current),
                bytes,
                at: Instant::now(),
            },
        )
    };
    drop(retired);
    render(
        &current,
        &token,
        bytes,
        known.zip(previous.as_deref()),
        identity,
    )
}

pub(super) fn response(scope: String, request: &Value, current: Value, identity: &str) -> Value {
    if request.get("listDeltaV1") != Some(&Value::Bool(true)) {
        return current;
    }
    encode(
        CACHE.get_or_init(|| Mutex::new(VecDeque::new())),
        scope,
        request,
        current,
        identity,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Value {
        json!({"workspaceId":"w","projectId":"p","instanceId":"i",
            "items":(0..100).map(|i| json!({"relativePath":format!("src/檔案{i}.rs"),
                "status":"modified","staged":false,"unstaged":true,"untracked":false})).collect::<Vec<_>>(),
            "truncated":false,"detachedHead":false,"checkoutSupported":true})
    }

    fn entry(scope: &str, value: Value, at: Instant) -> Entry {
        let (token, bytes) = fingerprint(&value);
        Entry {
            scope: scope.into(),
            token,
            bytes,
            value: Arc::new(value),
            at,
        }
    }

    #[test]
    fn list_delta_counts_exact_wire_bytes_without_full_serialization() {
        for value in [
            json!({}),
            sample(),
            json!({"\"key\n":"檔案\\\t\"", "nested":{"b":[true,null,123,-1.5],"a":"é😀"}}),
        ] {
            let (token, bytes) = fingerprint(&value);
            assert_eq!(bytes, serde_json::to_vec(&value).unwrap().len());
            let mut full = value.clone();
            full["listSnapshot"] = json!(token);
            let expected = serde_json::to_vec(&full).unwrap().len();
            assert_eq!(serialized_len(&full), Some(expected));
            assert_eq!(
                full_response_len(bytes, &token, value.as_object().unwrap().is_empty()),
                expected
            );
        }
    }

    #[test]
    fn list_delta_retained_base_survives_eviction_and_scope_expiration() {
        let cache = Mutex::new(VecDeque::new());
        let now = Instant::now();
        let old = sample();
        let base_token = fingerprint(&old).0;
        let mut changed = old.clone();
        changed["items"][0]["staged"] = json!(true);
        let (token, bytes) = fingerprint(&changed);
        {
            let mut cache = cache.lock().unwrap();
            exchange(&mut cache, None, entry("scope", old.clone(), now));
        }
        let (base, retired) = {
            let mut cache = cache.lock().unwrap();
            exchange(
                &mut cache,
                Some(&base_token),
                entry("scope", changed.clone(), now),
            )
        };
        drop(retired);
        let base = base.unwrap();
        // A different thread can obtain the mutex and evict the old catalog
        // while this response still owns the immutable base it will render.
        std::thread::scope(|threads| {
            threads
                .spawn(|| {
                    for i in 0..MAX_ENTRIES + 1 {
                        let retired = {
                            let mut cache = cache.lock().unwrap();
                            exchange(
                                &mut cache,
                                Some(&base_token),
                                entry(&format!("other-{i}"), old.clone(), now),
                            )
                            .1
                        };
                        drop(retired);
                    }
                })
                .join()
                .unwrap();
        });
        assert!(!cache
            .lock()
            .unwrap()
            .iter()
            .any(|entry| entry.scope == "scope"));
        assert_eq!(base.as_ref(), &old);
        let response = render(
            &changed,
            &token,
            bytes,
            Some((&base_token, base.as_ref())),
            "relativePath",
        );
        assert_eq!(response["listDelta"]["base"], base_token);
        assert_eq!(
            response["listDelta"]["items"],
            json!([changed["items"][0], [1, 99]])
        );
        let mut cache = VecDeque::new();
        exchange(&mut cache, None, entry("scope", old.clone(), now));
        let (wrong_scope, _) = exchange(
            &mut cache,
            Some(&base_token),
            entry("different", changed.clone(), now),
        );
        assert!(wrong_scope.is_none());
        let (expired, retired) = exchange(
            &mut cache,
            Some(&base_token),
            entry("scope", changed, now + MAX_AGE + Duration::from_secs(1)),
        );
        assert!(expired.is_none());
        assert_eq!(retired.len(), 2);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn list_delta_concurrent_branch_readers_keep_their_own_generations() {
        let cache = Mutex::new(VecDeque::new());
        let rows = |prefix: &str| {
            (0..200).map(|i| json!({"name":format!("{prefix}/{i}"),"oid":"1234567890123456789012345678901234567890","merged":false})).collect::<Vec<_>>()
        };
        let old = json!({"items":rows("local"),"remoteItems":rows("origin"),"head":"old"});
        let initial = encode(
            &cache,
            "branches".into(),
            &json!({"listDeltaV1":true}),
            old.clone(),
            "name",
        );
        let known = initial["listSnapshot"].clone();
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|threads| {
            let handles = (0..2)
                .map(|i| {
                    let (cache, old, known, barrier) = (&cache, &old, &known, &barrier);
                    threads.spawn(move || {
                        let mut current = old.clone();
                        current["items"][i]["merged"] = json!(true);
                        current["remoteItems"][199 - i]["merged"] = json!(true);
                        current["head"] = json!(i);
                        barrier.wait();
                        let response = encode(
                            cache,
                            "branches".into(),
                            &json!({"listDeltaV1":true,"knownListSnapshot":known}),
                            current.clone(),
                            "name",
                        );
                        assert_eq!(&response["listDelta"]["base"], known);
                        assert_eq!(response["head"], json!(i));
                        assert_eq!(response["listSnapshot"], json!(fingerprint(&current).0));
                        for key in ["items", "remoteItems"] {
                            let mut restored = Vec::new();
                            for edit in response["listDelta"][key].as_array().unwrap() {
                                if let Some(run) = edit.as_array() {
                                    let start = run[0].as_u64().unwrap() as usize;
                                    let len = run[1].as_u64().unwrap() as usize;
                                    restored.extend_from_slice(
                                        &old[key].as_array().unwrap()[start..start + len],
                                    );
                                } else {
                                    restored.push(edit.clone());
                                }
                            }
                            assert_eq!(json!(restored), current[key]);
                        }
                    })
                })
                .collect::<Vec<_>>();
            for handle in handles {
                handle.join().unwrap();
            }
        });
        assert_eq!(cache.lock().unwrap().len(), 3);
    }

    #[test]
    fn list_delta_cache_keeps_byte_budget_and_rejects_oversize_snapshots() {
        let mut cache = VecDeque::new();
        let now = Instant::now();
        for i in 0..3 {
            let mut next = entry(&format!("scope-{i}"), json!({"items":[]}), now);
            next.bytes = MAX_BYTES / 2;
            exchange(&mut cache, None, next);
        }
        assert_eq!(cache.len(), 2);
        assert_eq!(
            cache.iter().map(|entry| entry.bytes).sum::<usize>(),
            MAX_BYTES
        );
        let cache = Mutex::new(cache);
        let oversize = json!({"items":[],"large":"x".repeat(MAX_BYTES / 2)});
        assert_eq!(
            encode(
                &cache,
                "oversize".into(),
                &json!({"listDeltaV1":true}),
                oversize.clone(),
                "name"
            ),
            oversize
        );
        assert_eq!(cache.lock().unwrap().len(), 2);
    }

    #[test]
    fn list_delta_keeps_exact_order_metadata_and_scope() {
        let cache = Mutex::new(VecDeque::new());
        let old = sample();
        let initial = encode(
            &cache,
            "status-w-i".into(),
            &json!({"listDeltaV1":true}),
            old.clone(),
            "relativePath",
        );
        let request = json!({"listDeltaV1":true,"knownListSnapshot":initial["listSnapshot"]});
        let mut changed = old.clone();
        let rows = changed["items"].as_array_mut().unwrap();
        rows.remove(2);
        rows[4]["staged"] = json!(true);
        rows.push(json!({"relativePath":"new.rs","status":"added","staged":false,"unstaged":true,"untracked":true}));
        changed["detachedHead"] = json!(true);
        let next = encode(
            &cache,
            "status-w-i".into(),
            &request,
            changed.clone(),
            "relativePath",
        );
        let mut restored = next.clone();
        let edits = restored
            .as_object_mut()
            .unwrap()
            .remove("listDelta")
            .unwrap();
        let mut rebuilt = Vec::new();
        for edit in edits["items"].as_array().unwrap() {
            if let Some(run) = edit.as_array() {
                let start = run[0].as_u64().unwrap() as usize;
                let len = run[1].as_u64().unwrap() as usize;
                rebuilt.extend_from_slice(&old["items"].as_array().unwrap()[start..start + len]);
            } else {
                rebuilt.push(edit.clone());
            }
        }
        restored["items"] = json!(rebuilt);
        assert_eq!(
            restored
                .as_object_mut()
                .unwrap()
                .remove("listSnapshot")
                .unwrap(),
            json!(fingerprint(&changed).0)
        );
        assert_eq!(restored, changed);
        let full = serde_json::to_vec(&changed).unwrap().len();
        let small = serde_json::to_vec(&next).unwrap().len();
        eprintln!("100 status rows (delete, change, add): {full} -> {small} JSON bytes");
        assert!(small * 5 < full);
        let wrong_scope = encode(
            &cache,
            "status-w-new-instance".into(),
            &request,
            changed.clone(),
            "relativePath",
        );
        assert!(wrong_scope["listDelta"].is_null());
        assert_eq!(wrong_scope["items"], changed["items"]);
        assert_eq!(
            encode(
                &cache,
                "legacy".into(),
                &json!({}),
                old.clone(),
                "relativePath"
            ),
            old
        );
        let repeat = encode(
            &cache,
            "status-w-i".into(),
            &json!({"listDeltaV1":true,"knownListSnapshot":next["listSnapshot"]}),
            changed,
            "relativePath",
        );
        assert_eq!(repeat["listDelta"]["items"], json!([[0, 100]]));
    }
}
