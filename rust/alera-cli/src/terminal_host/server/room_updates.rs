//! Only what changed since an app read the group chat last. An app that asks
//! again names the version it has, and gets the whole answer when that is not
//! known any more, as after a new Host started. So nothing depends on whether
//! it heard of every change.
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Of all apps together. Whoever is further behind reads everything once.
const MAX_KNOWN: usize = 64;
/// The answer itself and the state of the chat in it.
const MAX_DEPTH: usize = 2;

fn hash(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn id_of(item: &Value) -> Option<&str> {
    item["id"].as_str().or_else(|| item["projectId"].as_str())
}

/// An answer without its content.
#[derive(Hash, PartialEq, Eq)]
enum Shape {
    Keys(BTreeMap<String, Shape>),
    /// Things with an ID, in their order.
    Items(Vec<(String, u64)>),
    Value(u64),
}

impl Shape {
    fn of(value: &Value, depth: usize) -> Self {
        match value {
            Value::Object(fields) if depth > 0 => {
                let fields = fields.iter();
                Self::Keys(
                    fields
                        .map(|(key, value)| (key.clone(), Self::of(value, depth - 1)))
                        .collect(),
                )
            }
            Value::Array(items) => {
                let named = items.iter().map(|item| {
                    let id = id_of(item)?.to_owned();
                    Some((id, hash(&item.to_string())))
                });
                let named = named.collect::<Option<Vec<_>>>();
                let once = |items: &Vec<(String, u64)>| {
                    let ids = items.iter().map(|(id, _)| id);
                    ids.collect::<std::collections::HashSet<_>>().len() == items.len()
                };
                match named.filter(once) {
                    Some(items) => Self::Items(items),
                    None => Self::Value(hash(&value.to_string())),
                }
            }
            _ => Self::Value(hash(&value.to_string())),
        }
    }
}

/// What turns something of the shape `old` into `value`, or None when it is
/// the same: `value` in its place, `items` to put in and their `order` when
/// that changed, or changes of `keys` and those that are `gone`.
fn change(old: &Shape, new: &Shape, value: &Value) -> Option<Value> {
    if old == new {
        return None;
    }
    match (old, new, value) {
        (Shape::Items(old), Shape::Items(new), Value::Array(items)) => {
            let known: HashMap<_, _> = old.iter().map(|(id, hash)| (id, hash)).collect();
            let changed = new.iter().zip(items);
            let changed = changed.filter(|((id, hash), _)| known.get(id) != Some(&hash));
            let changed: Vec<_> = changed.map(|(_, item)| item).collect();
            let mut result = json!({"items":changed});
            let ids = |all: &[(String, u64)]| all.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>();
            if ids(old) != ids(new) {
                result["order"] = json!(ids(new));
            }
            Some(result)
        }
        (Shape::Keys(old), Shape::Keys(new), Value::Object(fields)) => {
            let mut keys = Map::new();
            for (key, shape) in new {
                let changed = match old.get(key) {
                    Some(old) => change(old, shape, &fields[key]),
                    None => Some(json!({"value":fields[key]})),
                };
                keys.extend(changed.map(|changed| (key.clone(), changed)));
            }
            let mut result = json!({"keys":keys});
            let gone: Vec<_> = old.keys().filter(|key| !new.contains_key(*key)).collect();
            if !gone.is_empty() {
                result["gone"] = json!(gone);
            }
            Some(result)
        }
        _ => Some(json!({"value":value})),
    }
}

/// Splits the version an app has from the rest of its request. It is empty
/// for an app that has none yet and wants to know it.
pub(super) fn take_have(method: &str, payload: &Value) -> (Value, Option<String>) {
    let mut payload = payload.clone();
    if !matches!(method, "rooms" | "roomMessages") {
        return (payload, None);
    }
    let have = payload.get("have").and_then(Value::as_str).map(str::to_owned);
    if let (Some(_), Some(fields)) = (&have, payload.as_object_mut()) {
        fields.remove("have");
    }
    (payload, have)
}

#[derive(Default)]
pub(super) struct RoomUpdates {
    known: VecDeque<(String, Shape)>,
}

impl RoomUpdates {
    /// `answer` for an app that said what it has. An older one gets all of it.
    pub(super) fn since(&mut self, have: Option<String>, mut answer: Value) -> Value {
        let Some(have) = have else {
            return answer;
        };
        let shape = Shape::of(&answer, MAX_DEPTH);
        let version = format!("{:016x}", hash(&shape));
        let base = self.known.iter().find(|(known, _)| *known == have);
        let result = match base {
            Some((_, old)) => {
                let mut result = json!({"version":version,"base":have});
                if let Some(change) = change(old, &shape, &answer) {
                    result["change"] = change;
                }
                result
            }
            None => {
                answer["version"] = json!(version);
                answer
            }
        };
        // The newest use counts, so whoever goes on asking stays known.
        self.known.retain(|(known, _)| *known != version);
        self.known.push_back((version, shape));
        if self.known.len() > MAX_KNOWN {
            self.known.pop_front();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(ids: std::ops::Range<i64>, words: &str) -> Value {
        let messages: Vec<_> = ids
            .map(|n| json!({"id":format!("m{n}"),"sequence":n,"text":format!("{words} {n}")}))
            .collect();
        json!({"messages":messages,"hasMore":true,"chats":[{"projectId":"","botId":"a"},
            {"projectId":"","botId":"b"}],"room":{"lead":{"id":"x"},"live":[]}})
    }

    #[test]
    fn an_app_gets_only_what_changed() {
        let mut updates = RoomUpdates::default();
        // An app that knows nothing of versions gets what it always got.
        assert_eq!(updates.since(None, page(1..3, "a")), page(1..3, "a"));

        let first = updates.since(Some(String::new()), page(1..4, "a"));
        assert_eq!(first["messages"].as_array().unwrap().len(), 3);
        let have = first["version"].as_str().unwrap().to_owned();

        let same = updates.since(Some(have.clone()), page(1..4, "a"));
        assert_eq!(same, json!({"version":have,"base":have}));

        let mut next = page(2..5, "a");
        next["messages"][0]["delivery"] = json!("answered");
        next["room"]["live"] = json!([{"botId":"a","text":"Hello"}]);
        next.as_object_mut().unwrap().remove("hasMore");
        let changed = updates.since(Some(have.clone()), next.clone());
        let keys = &changed["change"]["keys"];
        assert_eq!(keys["messages"]["order"], json!(["m2", "m3", "m4"]));
        let items = keys["messages"]["items"].as_array().unwrap();
        assert_eq!(items, &[next["messages"][0].clone(), next["messages"][2].clone()]);
        assert_eq!(keys["room"], json!({"keys":{"live":{"value":[{"botId":"a","text":"Hello"}]}}}));
        assert_eq!(changed["change"]["gone"], json!(["hasMore"]));
        assert!(keys.get("chats").is_none());

        // A Host that started since then knows nothing of it.
        let whole = RoomUpdates::default().since(Some(have), page(1..4, "a"));
        assert!(whole.get("base").is_none() && whole["messages"].is_array());
    }

    #[test]
    fn whoever_goes_on_asking_stays_known() {
        let mut updates = RoomUpdates::default();
        let ask = |updates: &mut RoomUpdates, have: &str, words: &str| {
            let answer = updates.since(Some(have.into()), page(1..3, words));
            (answer["version"].as_str().unwrap().to_owned(), answer.get("base").is_some())
        };
        let (mine, _) = ask(&mut updates, "", "mine");
        for n in 0..MAX_KNOWN * 2 {
            ask(&mut updates, "", &format!("other {n}"));
            assert!(ask(&mut updates, &mine, "mine").1);
        }
        assert_eq!(updates.known.len(), MAX_KNOWN);
    }
}
