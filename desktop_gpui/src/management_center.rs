//! UI-independent GPUI management session state. The Host remains the owner
//! of sessions, native ACP processes, permissions and mutations.
use crate::management_runtime_bridge::ManagementRelay;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    io,
    sync::Arc,
};

const MAX_EVENTS: usize = 4096;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_CACHES: usize = 4;
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid management history or session identity",
    )
}
fn rows(value: &Value) -> io::Result<&[Value]> {
    value.as_array().map(Vec::as_slice).ok_or_else(invalid)
}
fn id(value: &Value) -> io::Result<&str> {
    value
        .as_str()
        .filter(|s| uuid::Uuid::parse_str(s).is_ok_and(|u| u.to_string() == *s))
        .ok_or_else(invalid)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagementScope {
    pub session_id: String,
    pub generation: String,
}
/// Bounded per-Host foreground notification state. The initial snapshot
/// establishes a baseline, rather than replaying historical outcomes.
#[derive(Default)]
pub struct ManagementAttention {
    initialized: bool,
    fresh: bool,
    pending: Vec<(String, u64)>,
    seen: VecDeque<(String, String)>,
    unread: VecDeque<(String, String)>,
}
impl ManagementAttention {
    pub fn counts(&self) -> (u64, usize) {
        if self.fresh {
            (self.pending.iter().map(|(_, n)| n).sum(), self.unread.len())
        } else {
            (0, 0)
        }
    }
    pub fn target(&self) -> Option<String> {
        if !self.fresh {
            return None;
        }
        self.pending
            .first()
            .map(|(id, _)| id.clone())
            .or_else(|| self.unread.back().map(|(_, s)| s.clone()))
    }
    pub fn acknowledge(&mut self, session: &str) {
        self.unread.retain(|(_, s)| s != session);
    }
    pub fn invalidate(&mut self) {
        *self = Self::default();
    }
    pub fn update(&mut self, value: &Value) -> io::Result<()> {
        let pending = rows(&value["pendingSessions"])?;
        let results = rows(&value["results"])?;
        if value["version"] != 1 || pending.len() > 256 || results.len() > 32 {
            return Err(invalid());
        }
        let mut unique = HashSet::new();
        let mut next_pending = Vec::new();
        for row in pending {
            let session = id(&row["managementSessionId"])?;
            let n = row["count"]
                .as_u64()
                .filter(|n| (1..=128).contains(n))
                .ok_or_else(invalid)?;
            if !unique.insert(session) {
                return Err(invalid());
            }
            next_pending.push((session.to_owned(), n));
        }
        if value["pendingCount"].as_u64() != Some(next_pending.iter().map(|(_, n)| n).sum()) {
            return Err(invalid());
        }
        let mut updates = Vec::new();
        let mut unique = HashSet::new();
        for row in results.iter().rev() {
            let session = id(&row["managementSessionId"])?;
            let action = id(&row["actionId"])?;
            let status = row["status"]
                .as_str()
                .filter(|s| matches!(*s, "applied" | "failed" | "uncertain" | "delivered"))
                .ok_or_else(invalid)?;
            let task = row["taskStatus"].as_str().unwrap_or("");
            if (!row["taskStatus"].is_null() && !matches!(task, "turnEnded" | "interrupted"))
                || row["taskSuccessVerified"] != false
                || !unique.insert(action)
            {
                return Err(invalid());
            }
            updates.push((
                action.to_owned(),
                session.to_owned(),
                format!("{session}:{status}:{task}"),
            ));
        }
        for (action, session, key) in updates {
            let old = self
                .seen
                .iter()
                .find(|(a, _)| a == &action)
                .map(|(_, v)| v == &key)
                .unwrap_or(false);
            self.seen.retain(|(a, _)| a != &action);
            if self.initialized && !old {
                self.unread.retain(|(a, _)| a != &action);
                self.unread.push_back((action.clone(), session));
            }
            self.seen.push_back((action, key));
        }
        while self.seen.len() > 256 {
            self.seen.pop_front();
        }
        while self.unread.len() > 128 {
            self.unread.pop_front();
        }
        self.pending = next_pending;
        self.initialized = true;
        self.fresh = true;
        Ok(())
    }
}

impl ManagementScope {
    pub fn from_view(session: &str, view: &Value) -> io::Result<Option<Self>> {
        if id(&view["record"]["id"])? != session {
            return Err(invalid());
        }
        if view["live"]["generation"].is_null() {
            return Ok(None);
        }
        let generation = id(&view["live"]["generation"])?;
        if view["live"]["managementSessionId"].as_str() != Some(session) {
            return Err(invalid());
        }
        Ok(Some(Self {
            session_id: session.into(),
            generation: generation.into(),
        }))
    }
    pub fn payload(&self, extra: Value) -> Value {
        let mut value = extra.as_object().cloned().unwrap_or_default();
        value.insert("managementSessionId".into(), json!(self.session_id));
        value.insert("generation".into(), json!(self.generation));
        Value::Object(value)
    }
}
#[derive(Clone)]
struct Event {
    generation: String,
    cursor: u64,
    value: Arc<Value>,
    bytes: usize,
}
impl Event {
    fn new(generation: String, cursor: u64, value: Value) -> io::Result<Self> {
        let bytes = serde_json::to_vec(&value).map_err(io::Error::other)?.len();
        if cursor == 0 || bytes > 128 * 1024 {
            return Err(invalid());
        }
        Ok(Self {
            generation,
            cursor,
            value: Arc::new(value),
            bytes,
        })
    }
    fn key(&self) -> (String, u64) {
        (self.generation.clone(), self.cursor)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagementMessage {
    pub kind: &'static str,
    pub text: String,
}
#[derive(Clone, Default)]
pub struct ManagementCache {
    saved: BTreeMap<u64, Event>,
    keys: HashMap<(String, u64), u64>,
    live: BTreeMap<u64, Event>,
    generation: Option<String>,
    live_cursor: u64,
    after: u64,
    pub loaded: bool,
    pub has_older: bool,
    pub gap: bool,
    pub pruned: bool,
    pub local_limit: bool,
    bytes: usize,
}
impl ManagementCache {
    pub fn before(&self) -> Option<u64> {
        self.saved.first_key_value().map(|(k, _)| *k)
    }
    pub fn after(&self) -> u64 {
        self.after
    }
    pub fn live_cursor(&self) -> u64 {
        self.live_cursor
    }
    pub fn generation(&self) -> Option<&str> {
        self.generation.as_deref()
    }
    pub fn select_generation(&mut self, generation: Option<String>) {
        if self.generation == generation {
            return;
        }
        if !self.live.is_empty() {
            self.gap = true;
        }
        self.bytes -= self.live.values().map(|e| e.bytes).sum::<usize>();
        self.live.clear();
        self.live_cursor = generation.as_deref().map_or(0, |g| {
            self.saved
                .values()
                .filter(|e| e.generation == g)
                .map(|e| e.cursor)
                .max()
                .unwrap_or(0)
        });
        self.generation = generation;
    }
    fn parse_stored(&self, session: &str, page: &Value) -> io::Result<Vec<(u64, Event)>> {
        if page["managementSessionId"].as_str() != Some(session) {
            return Err(invalid());
        }
        let mut prev = 0;
        let mut keys = HashSet::new();
        let mut out = Vec::new();
        for row in rows(&page["items"])? {
            let seq = row["sequence"]
                .as_u64()
                .filter(|v| *v > prev)
                .ok_or_else(invalid)?;
            let generation = id(&row["generation"])?.to_owned();
            let event = Event::new(
                generation,
                row["cursor"].as_u64().ok_or_else(invalid)?,
                row["event"]
                    .as_object()
                    .map(|_| row["event"].clone())
                    .ok_or_else(invalid)?,
            )?;
            let key = event.key();
            if !keys.insert(key.clone())
                || self.keys.get(&key).is_some_and(|s| *s != seq)
                || self
                    .saved
                    .get(&seq)
                    .is_some_and(|e| e.key() != key || e.value != event.value)
            {
                return Err(invalid());
            }
            out.push((seq, event));
            prev = seq;
        }
        Ok(out)
    }
    fn insert_saved(&mut self, seq: u64, event: Event) {
        if self.saved.contains_key(&seq) {
            return;
        }
        self.keys.insert(event.key(), seq);
        self.bytes += event.bytes;
        if self.generation.as_deref() == Some(&event.generation) {
            if let Some(old) = self.live.remove(&event.cursor) {
                self.bytes -= old.bytes;
            }
            self.live_cursor = self.live_cursor.max(event.cursor);
        }
        self.saved.insert(seq, event);
    }
    fn trim(&mut self) {
        while self.saved.len() + self.live.len() > MAX_EVENTS || self.bytes > MAX_BYTES {
            if let Some((_, e)) = self.saved.pop_first() {
                self.keys.remove(&e.key());
                self.bytes -= e.bytes;
                self.has_older = true;
            } else if let Some((_, e)) = self.live.pop_first() {
                self.bytes -= e.bytes;
                self.gap = true;
            } else {
                break;
            }
            self.local_limit = true;
        }
    }
    pub fn append_tail(
        &mut self,
        session: &str,
        page: &Value,
        before: Option<u64>,
    ) -> io::Result<()> {
        let events = self.parse_stored(session, page)?;
        if before.is_none() && self.loaded
            || before.is_some() && before != self.before()
            || before.is_some_and(|b| events.iter().any(|(seq, _)| *seq >= b))
        {
            return Err(invalid());
        }
        let first = events.first().map(|(seq, _)| *seq);
        let last = events.last().map(|(seq, _)| *seq);
        if page["nextBeforeSequence"].as_u64() != first
            || page["latestSequence"].as_u64() != last
            || (page["hasOlder"] == true && events.is_empty())
        {
            return Err(invalid());
        }
        if before.is_some()
            && (self.saved.len() + self.live.len() + events.len() > MAX_EVENTS
                || self.bytes + events.iter().map(|(_, e)| e.bytes).sum::<usize>() > MAX_BYTES)
        {
            self.local_limit = true;
            return Ok(());
        }
        for (seq, event) in events {
            self.insert_saved(seq, event);
        }
        if before.is_none() {
            self.loaded = true;
            self.after = last.unwrap_or(0);
        }
        self.has_older = page["hasOlder"] == true;
        self.pruned |= page["historyPruned"] == true;
        self.trim();
        Ok(())
    }
    pub fn append_forward(&mut self, session: &str, page: &Value, after: u64) -> io::Result<()> {
        if !self.loaded || after != self.after {
            return Err(invalid());
        }
        let events = self.parse_stored(session, page)?;
        let next = events.last().map_or(after, |(s, _)| *s);
        if events.iter().any(|(s, _)| *s <= after)
            || page["nextSequence"].as_u64() != Some(next)
            || (page["hasMore"] == true && events.is_empty())
        {
            return Err(invalid());
        }
        for (seq, e) in events {
            self.insert_saved(seq, e);
        }
        self.after = next;
        self.pruned |= page["historyPruned"] == true;
        self.trim();
        Ok(())
    }
    pub fn append_live(&mut self, page: &Value, after: u64) -> io::Result<()> {
        let generation = self.generation.as_ref().ok_or_else(invalid)?;
        if page["generation"].as_str() != Some(generation) || after != self.live_cursor {
            return Err(invalid());
        }
        let first = page["firstCursor"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or_else(invalid)?;
        let next = page["nextCursor"].as_u64().ok_or_else(invalid)?;
        let latest = page["latestCursor"].as_u64().ok_or_else(invalid)?;
        let gap = after.saturating_add(1) < first;
        if next < after || next > latest || page["historyGap"].as_bool() != Some(gap) {
            return Err(invalid());
        }
        let mut prev = if gap { first - 1 } else { after };
        let mut events = Vec::new();
        for row in rows(&page["items"])? {
            let cursor = row["cursor"]
                .as_u64()
                .filter(|n| *n == prev + 1)
                .ok_or_else(invalid)?;
            if let Some(event) = project(&row["event"]) {
                let e = Event::new(generation.clone(), cursor, event)?;
                if !self.keys.contains_key(&e.key()) {
                    events.push(e);
                }
            }
            prev = cursor;
        }
        if prev != next {
            return Err(invalid());
        }
        self.gap |= gap;
        for e in events {
            self.bytes += e.bytes;
            if let Some(old) = self.live.insert(e.cursor, e) {
                self.bytes -= old.bytes;
            }
        }
        self.live_cursor = next;
        self.trim();
        Ok(())
    }
    pub fn messages(&self) -> Vec<ManagementMessage> {
        let mut out: Vec<ManagementMessage> = Vec::new();
        let mut prior_generation = None::<&str>;
        for event in self.saved.values().chain(self.live.values()) {
            let value = &*event.value;
            let (kind, text, merge) = match value["kind"].as_str().unwrap_or_default() {
                "userPrompt" => (
                    "You",
                    value["text"].as_str().unwrap_or_default().to_owned(),
                    false,
                ),
                "update" => {
                    let update = &value["update"];
                    match update["sessionUpdate"].as_str() {
                        Some("agent_message_chunk") if update["content"]["type"] == "text" => (
                            "Agent",
                            update["content"]["text"]
                                .as_str()
                                .unwrap_or_default()
                                .to_owned(),
                            true,
                        ),
                        Some("tool_call") => (
                            "Tool",
                            update["title"].as_str().unwrap_or("Tool call").to_owned(),
                            false,
                        ),
                        Some("tool_call_update") if update["status"].is_string() => (
                            "Tool",
                            format!("Tool: {}", update["status"].as_str().unwrap_or_default()),
                            false,
                        ),
                        _ => continue,
                    }
                }
                "promptFinished" => (
                    "Status",
                    format!("Turn: {}", value["stopReason"].as_str().unwrap_or_default()),
                    false,
                ),
                "promptRejected" => ("Status", "Prompt rejected".into(), false),
                "turnInterrupted" => (
                    "Status",
                    "Turn interrupted; outcome unknown. Verify before retrying.".into(),
                    false,
                ),
                "managementActionResult" => (
                    "Status",
                    format!(
                        "Management action: {}",
                        value["status"].as_str().unwrap_or_default()
                    ),
                    false,
                ),
                "historyGap" | "omitted" => (
                    "Status",
                    "Part of the conversation is unavailable.".into(),
                    false,
                ),
                _ => continue,
            };
            if text.is_empty() {
                continue;
            }
            if merge
                && prior_generation == Some(&event.generation)
                && out
                    .last()
                    .is_some_and(|m| m.kind == kind && m.text.len() + text.len() <= 65536)
            {
                out.last_mut().unwrap().text.push_str(&text);
            } else {
                out.push(ManagementMessage { kind, text });
            }
            prior_generation = Some(&event.generation);
        }
        out
    }
}
fn project(value: &Value) -> Option<Value> {
    match value["kind"].as_str()? {
        "userPrompt"
        | "promptFinished"
        | "promptRejected"
        | "turnInterrupted"
        | "omitted"
        | "historyGap"
        | "managementActionResult"
        | "permissionCancelled" => Some(value.clone()),
        "update" if value["replay"] != true => {
            let update = &value["update"];
            match update["sessionUpdate"].as_str()? {
                "agent_message_chunk" if update["content"]["type"] == "text" => Some(
                    json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":update["content"]["text"].as_str()?}}}),
                ),
                "tool_call" | "tool_call_update" => Some(json!({"kind":"update","update":{
                    "sessionUpdate":update["sessionUpdate"],"toolCallId":update["toolCallId"],"title":update["title"],"status":update["status"]}})),
                _ => None,
            }
        }
        _ => None,
    }
}

pub struct ManagementPoll {
    pub sessions: Option<Vec<Value>>,
    pub session_id: Option<String>,
    pub view: Option<Value>,
    pub cache: Option<ManagementCache>,
    pub more: bool,
}
/// Batch bounded read-only requests using one persistent relay. The UI
/// applies the result only to the same selection epoch and Host endpoint.
pub fn poll(
    relay: &ManagementRelay,
    selected: Option<String>,
    include_archived: bool,
    refresh_list: bool,
    mut cache: ManagementCache,
    refresh_history: bool,
) -> io::Result<ManagementPoll> {
    let sessions = if refresh_list {
        let value = relay.request("sessions", json!({"includeArchived":include_archived}))?;
        let items = rows(&value["items"])?;
        let mut keys = HashSet::new();
        for row in items {
            if !keys.insert(id(&row["record"]["id"])?) {
                return Err(invalid());
            }
        }
        Some(items.to_vec())
    } else {
        None
    };
    let mut session_id = selected;
    if let Some(list) = &sessions {
        if session_id.as_ref().is_none_or(|s| {
            !list
                .iter()
                .any(|row| row["record"]["id"].as_str() == Some(s))
        }) {
            session_id = list
                .first()
                .and_then(|row| row["record"]["id"].as_str())
                .map(str::to_owned);
            cache = ManagementCache::default();
        }
    }
    let Some(session) = session_id.as_ref() else {
        return Ok(ManagementPoll {
            sessions,
            session_id,
            view: None,
            cache: None,
            more: false,
        });
    };
    let view = relay.request("sessionStatus", json!({"managementSessionId":session}))?;
    let scope = ManagementScope::from_view(session, &view)?;
    let generation = scope.as_ref().map(|s| s.generation.clone());
    let mut more = false;
    if !cache.loaded {
        let page = relay.request(
            "sessionHistory",
            json!({"managementSessionId":session,"limit":64}),
        )?;
        cache.append_tail(session, &page, None)?;
    } else if refresh_history || cache.generation != generation {
        for _ in 0..4 {
            let after = cache.after();
            let page = relay.request(
                "sessionHistory",
                json!({"managementSessionId":session,"afterSequence":after,"limit":64}),
            )?;
            cache.append_forward(session, &page, after)?;
            more = page["hasMore"] == true;
            if !more {
                break;
            }
        }
    }
    if !more {
        cache.select_generation(generation);
        if let Some(scope) = scope {
            let latest = view["live"]["latestCursor"].as_u64().ok_or_else(invalid)?;
            for _ in 0..4 {
                let after = cache.live_cursor();
                if after >= latest {
                    break;
                }
                let page = relay.request(
                    "events",
                    scope.payload(json!({"afterCursor":after,"limit":64})),
                )?;
                cache.append_live(&page, after)?;
                if page["hasMore"] != true {
                    break;
                }
            }
            more = cache.live_cursor() < latest;
        }
    }
    Ok(ManagementPoll {
        sessions,
        session_id,
        view: Some(view),
        cache: Some(cache),
        more,
    })
}

#[derive(Default)]
pub struct ManagementCaches {
    entries: HashMap<String, ManagementCache>,
    recent: VecDeque<String>,
}
impl ManagementCaches {
    pub fn get(&self, id: &str) -> Option<&ManagementCache> {
        self.entries.get(id)
    }
    pub fn put(&mut self, id: String, cache: ManagementCache) {
        self.recent.retain(|key| key != &id);
        self.recent.push_back(id.clone());
        self.entries.insert(id, cache);
        while self.recent.len() > MAX_CACHES {
            if let Some(old) = self.recent.pop_front() {
                self.entries.remove(&old);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn uuid() -> String {
        uuid::Uuid::new_v4().to_string()
    }
    #[test]
    fn management_attention_baseline_and_exact_unread_target() {
        let s = uuid();
        let other = uuid();
        let action = uuid();
        let mut snapshot = json!({"version":1,"pendingCount":0,"pendingSessions":[],"results":[{"managementSessionId":s,"actionId":action,"status":"delivered","taskStatus":null,"taskSuccessVerified":false}]});
        let mut state = ManagementAttention::default();
        state.update(&snapshot).unwrap();
        assert_eq!(state.counts(), (0, 0));
        snapshot["results"][0]["taskStatus"] = json!("turnEnded");
        state.update(&snapshot).unwrap();
        state.update(&snapshot).unwrap();
        assert_eq!(state.counts(), (0, 1));
        assert_eq!(state.target(), Some(s.clone()));
        snapshot["pendingCount"] = json!(2);
        snapshot["pendingSessions"] = json!([{"managementSessionId":other,"count":2}]);
        state.update(&snapshot).unwrap();
        assert_eq!(state.target(), Some(other));
        state.acknowledge(&s);
        assert_eq!(state.counts(), (2, 0));
        snapshot["pendingCount"] = json!(3);
        assert!(state.update(&snapshot).is_err());
        assert_eq!(state.counts(), (2, 0));
        state.invalidate();
        assert_eq!(state.counts(), (0, 0));
    }
    fn message(text: &str) -> Value {
        json!({"kind":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}})
    }
    fn stored(seq: u64, gen: &str, cursor: u64, event: Value) -> Value {
        json!({"sequence":seq,"generation":gen,"cursor":cursor,"event":event})
    }
    #[test]
    fn management_cache_reconciles_latest_older_live_and_durable() {
        let s = uuid();
        let g = uuid();
        let old = uuid();
        let mut cache = ManagementCache::default();
        cache.append_tail(&s,&json!({"managementSessionId":s,"items":[stored(10,&g,2,message("hello"))],"nextBeforeSequence":10,"latestSequence":10,"hasOlder":true}),None).unwrap();
        cache.append_tail(&s,&json!({"managementSessionId":s,"items":[stored(3,&old,1,message("previous"))],"nextBeforeSequence":3,"latestSequence":3,"hasOlder":false}),Some(10)).unwrap();
        assert_eq!(cache.after(), 10);
        cache.select_generation(Some(g.clone()));
        assert_eq!(cache.live_cursor(), 2);
        cache.append_live(&json!({"generation":g,"firstCursor":1,"nextCursor":4,"latestCursor":4,"historyGap":false,
            "items":[{"cursor":3,"event":message(" world")},{"cursor":4,"event":{"kind":"update","replay":true,"update":message("replay")["update"]}}]}),2).unwrap();
        assert_eq!(cache.messages().last().unwrap().text, "hello world");
        cache.append_forward(&s,&json!({"managementSessionId":s,"items":[stored(17,&g,3,message(" world"))],"nextSequence":17}),10).unwrap();
        assert_eq!(cache.messages().last().unwrap().text, "hello world");
        assert_eq!(cache.live_cursor(), 4);
        assert!(!cache.gap);
        cache.select_generation(Some(uuid()));
        assert_eq!(cache.live_cursor(), 0);
        assert_eq!(cache.messages()[0].text, "previous");
    }
    #[test]
    fn management_scope_and_malformed_pages_are_rejected_atomically() {
        let s = uuid();
        let g = uuid();
        let other = uuid();
        let view = json!({"record":{"id":s},"live":{"generation":g,"managementSessionId":s}});
        let scope = ManagementScope::from_view(&s, &view).unwrap().unwrap();
        assert!(ManagementScope::from_view(&other, &view).is_err());
        assert_eq!(
            scope.payload(json!({"managementSessionId":other,"generation":"bad"}))
                ["managementSessionId"],
            s
        );
        let mut cache = ManagementCache::default();
        cache.select_generation(Some(g.clone()));
        assert!(cache.append_live(&json!({"generation":g,"firstCursor":1,"nextCursor":2,"latestCursor":2,"historyGap":false,
            "items":[{"cursor":1,"event":message("valid")},{"cursor":9,"event":message("invalid")}]}),0).is_err());
        assert_eq!(cache.live_cursor(), 0);
        assert!(cache.messages().is_empty());
        assert!(cache
            .append_tail(&s, &json!({"managementSessionId":other,"items":[]}), None)
            .is_err());
    }
    #[test]
    fn management_cache_lru_preserves_only_four_recent_sessions() {
        let mut caches = ManagementCaches::default();
        for index in 0..5 {
            caches.put(index.to_string(), ManagementCache::default());
        }
        assert!(caches.get("0").is_none());
        assert!(caches.get("4").is_some());
    }
}
