//! Bounded presentation snapshots. The authoritative Git query always runs
//! before this encoder; a cached list never authorizes a mutation.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

const MAX_ENTRIES: usize = 16;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_AGE: Duration = Duration::from_secs(300);

struct Entry {
    scope: String,
    token: String,
    value: Value,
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
                if i != 0 { out.push(','); }
                out.push_str(&serde_json::to_string(key).expect("string JSON"));
                out.push(':');
                canonical(&map[key], out);
            }
            out.push('}');
        }
        Value::Array(rows) => {
            out.push('[');
            for (i, row) in rows.iter().enumerate() {
                if i != 0 { out.push(','); }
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
    (hex::encode(Sha256::digest(encoded.as_bytes())), encoded.len())
}

/// Each array contains either a fresh row or [old_start, length].
/// Omitted old rows are deletions. Reuse includes every field, not just OID.
fn delta(old: &[Value], new: &[Value], identity: &str) -> Option<Vec<Value>> {
    let mut index = HashMap::new();
    for (i, row) in old.iter().enumerate() {
        if index.insert(row.get(identity)?.as_str()?, i).is_some() { return None; }
    }
    let mut result = Vec::new();
    let mut run: Option<(usize, usize)> = None;
    for row in new {
        let matched = index.get(row.get(identity)?.as_str()?).copied()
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
        if let Some(i) = matched { run = Some((i, 1)); }
        else { result.push(row.clone()); }
    }
    if let Some((start, len)) = run { result.push(json!([start, len])); }
    Some(result)
}

fn encode(cache: &mut VecDeque<Entry>, scope: String, request: &Value,
          mut current: Value, identity: &str) -> Value {
    if request.get("listDeltaV1") != Some(&Value::Bool(true)) { return current; }
    let (token, bytes) = fingerprint(&current);
    if bytes > MAX_BYTES / 2 { return current; }
    let now = Instant::now();
    cache.retain(|entry| now.duration_since(entry.at) <= MAX_AGE);
    let previous = request.get("knownListSnapshot").and_then(Value::as_str)
        .filter(|token| token.len() == 64)
        .and_then(|known| cache.iter().find(|entry|
            entry.scope == scope && entry.token == known));
    let mut response = current.clone();
    response["listSnapshot"] = json!(token);
    if let Some(previous) = previous {
        let mut edits = json!({"base": previous.token});
        let mut valid = true;
        for key in ["items", "remoteItems"] {
            match (previous.value.get(key), current.get(key)) {
                (Some(a), Some(b)) => {
                    if let Some(rows) = a.as_array().zip(b.as_array())
                        .and_then(|(a,b)| delta(a,b,identity)) {
                        edits[key] = json!(rows);
                    } else { valid = false; }
                }
                (None,None) => {}
                _ => valid = false,
            }
        }
        if valid {
            let mut candidate = response.clone();
            let map = candidate.as_object_mut().expect("catalog object");
            map.remove("items");
            map.remove("remoteItems");
            map.insert("listDelta".into(), edits);
            if serde_json::to_vec(&candidate).unwrap_or_default().len() <
                serde_json::to_vec(&response).unwrap_or_default().len() {
                response = candidate;
            }
        }
    }
    // Retain multiple generations for concurrent independent readers.
    cache.retain(|entry| entry.scope != scope || entry.token != token);
    cache.push_back(Entry {scope, token, value: std::mem::take(&mut current), bytes, at: now});
    while cache.len() > MAX_ENTRIES || cache.iter().map(|entry| entry.bytes).sum::<usize>() > MAX_BYTES {
        cache.pop_front();
    }
    response
}

pub(super) fn response(scope: String, request: &Value, current: Value, identity: &str) -> Value {
    if request.get("listDeltaV1") != Some(&Value::Bool(true)) { return current; }
    let Ok(mut cache) = CACHE.get_or_init(|| Mutex::new(VecDeque::new())).lock() else {
        return current;
    };
    encode(&mut cache, scope, request, current, identity)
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

    #[test]
    fn list_delta_keeps_exact_order_metadata_and_scope() {
        let mut cache = VecDeque::new();
        let old = sample();
        let initial = encode(&mut cache, "status-w-i".into(), &json!({"listDeltaV1":true}), old.clone(), "relativePath");
        let request = json!({"listDeltaV1":true,"knownListSnapshot":initial["listSnapshot"]});
        let mut changed = old.clone();
        let rows = changed["items"].as_array_mut().unwrap();
        rows.remove(2);
        rows[4]["staged"] = json!(true);
        rows.push(json!({"relativePath":"new.rs","status":"added","staged":false,"unstaged":true,"untracked":true}));
        changed["detachedHead"] = json!(true);
        let next = encode(&mut cache, "status-w-i".into(), &request, changed.clone(), "relativePath");
        let mut restored = next.clone();
        let edits = restored.as_object_mut().unwrap().remove("listDelta").unwrap();
        let mut rebuilt = Vec::new();
        for edit in edits["items"].as_array().unwrap() {
            if let Some(run) = edit.as_array() {
                let start = run[0].as_u64().unwrap() as usize;
                let len = run[1].as_u64().unwrap() as usize;
                rebuilt.extend_from_slice(&old["items"].as_array().unwrap()[start..start+len]);
            } else { rebuilt.push(edit.clone()); }
        }
        restored["items"] = json!(rebuilt);
        assert_eq!(restored.as_object_mut().unwrap().remove("listSnapshot").unwrap(), json!(fingerprint(&changed).0));
        assert_eq!(restored, changed);
        let full = serde_json::to_vec(&changed).unwrap().len();
        let small = serde_json::to_vec(&next).unwrap().len();
        eprintln!("100 status rows (delete, change, add): {full} -> {small} JSON bytes");
        assert!(small * 5 < full);
        let wrong_scope = encode(&mut cache, "status-w-new-instance".into(), &request, changed.clone(), "relativePath");
        assert!(wrong_scope["listDelta"].is_null());
        assert_eq!(wrong_scope["items"], changed["items"]);
        assert_eq!(encode(&mut cache,"legacy".into(), &json!({}), old.clone(), "relativePath"), old);
        let repeat = encode(&mut cache, "status-w-i".into(), &json!({"listDeltaV1":true,"knownListSnapshot":next["listSnapshot"]}), changed, "relativePath");
        assert_eq!(repeat["listDelta"]["items"], json!([[0,100]]));
    }
}
