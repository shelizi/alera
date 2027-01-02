//! UI-independent GPUI management session state. The Host remains the owner
//! of sessions, native ACP processes, permissions and mutations.
use crate::management_reminder::Reminder;
use crate::management_runtime_bridge::ManagementRelay;
use alera_core::room_prompt_words::room_prompt_words;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    io,
    sync::{Arc, OnceLock},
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
/// A file or picture that came with a message, or waits in the composer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ManagementAttachment {
    pub name: String,
    pub path: Option<String>,
    /// An upload the Host keeps with the conversation.
    pub id: Option<String>,
    pub image: bool,
}
impl ManagementAttachment {
    pub(crate) fn from_value(value: &Value) -> Option<Self> {
        let text = |key: &str| {
            let text = value[key].as_str().filter(|text| !text.is_empty())?;
            (text.len() <= 4096).then(|| text.to_owned())
        };
        let (path, id) = (text("path"), text("id"));
        Some(Self {
            name: text("name")
                .or_else(|| path.clone())
                .or_else(|| id.clone())?,
            path,
            id,
            image: value["image"] == true,
        })
    }
    /// How the Host is asked to send it.
    pub fn request(&self) -> Option<Value> {
        match (&self.id, &self.path) {
            (Some(id), _) => Some(json!({"id":id})),
            (None, Some(path)) => Some(json!({"path":path})),
            _ => None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ManagementFileChange {
    pub path: String,
    pub added: u64,
    pub removed: u64,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ManagementMessage {
    pub key: String,
    pub kind: &'static str,
    pub text: String,
    pub tool: Option<ManagementToolCall>,
    /// How long the turn ran, on the message that ends it. Older Hosts do not
    /// report it.
    pub elapsed_ms: Option<u64>,
    pub attachments: Vec<ManagementAttachment>,
    /// The action a status line is about.
    pub action_id: Option<String>,
    /// What a person wrote about: the id and the name.
    pub project: Option<(String, String)>,
    /// What a message of Alera is about, on a `Notice`. None when unknown.
    pub reminder: Option<Reminder>,
    /// When it was sent, or when a reply began, in milliseconds since 1970.
    /// Older Hosts do not say it.
    pub at: Option<i64>,
    /// Set for a message of the group chat, whose words are all that `text`
    /// holds.
    pub room: Option<Box<RoomOrigin>>,
}

/// Where a message of a Bot chat came from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomOrigin {
    /// None for the user.
    pub lead: Option<String>,
    /// Everything the Agent got, with what Alera wrote around the words.
    pub sent: String,
}

/// The words of a message of the group chat, and what was sent with them.
fn room_words(value: &Value, files: bool) -> Option<(String, Box<RoomOrigin>)> {
    if value["origin"] != "room" {
        return None;
    }
    let sent = value["text"].as_str()?;
    let found = room_prompt_words(sent)?;
    // Files without words say so to the Agent; here the files are shown.
    let words = match found.words {
        "(Only files, without words.)" if files => "",
        words => words,
    };
    let origin = RoomOrigin {
        lead: found.lead.map(str::to_owned),
        sent: sent.to_owned(),
    };
    Some((words.to_owned(), Box::new(origin)))
}

impl ManagementMessage {
    /// Written by a person, or by Alera to tell a Bot about its workers.
    pub fn starts_turn(&self) -> bool {
        matches!(self.kind, "You" | "Notice")
    }
    /// Generation and cursor of the event it began with.
    pub fn place(&self) -> Option<(&str, u64)> {
        let (generation, cursor) = self.key.split_once(':')?;
        Some((generation, cursor.parse().ok().filter(|at| *at > 0)?))
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ManagementToolCall {
    pub key: String,
    pub id: Option<String>,
    pub statuses: Vec<String>,
    pub updates: usize,
    pub tool_kind: Option<String>,
    pub result_summary: Option<[u64; 4]>,
    pub raw_output_reported: bool,
    pub files: Vec<ManagementFileChange>,
}
impl ManagementToolCall {
    pub fn status(&self) -> Option<&str> {
        self.statuses.last().map(String::as_str)
    }
}

/// Lightweight virtual-list identity. No widget, provider payload or source
/// body is retained here. A group can be matched by any retained member.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagementHistoryRow {
    pub key: String,
    pub members: Vec<String>,
    pub range: std::ops::Range<usize>,
    pub layout: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ManagementHistoryChange {
    pub old_range: std::ops::Range<usize>,
    pub new_count: usize,
    pub remeasure: Vec<usize>,
    /// New logical top row; bool says the exact row identity was retained.
    pub anchor: Option<(usize, bool)>,
}

pub fn reconcile_management_history(
    old: &[ManagementHistoryRow],
    next: &[ManagementHistoryRow],
    top: usize,
) -> ManagementHistoryChange {
    let prefix = old
        .iter()
        .zip(next)
        .take_while(|(a, b)| a.key == b.key)
        .count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(next[prefix..].iter().rev())
        .take_while(|(a, b)| a.key == b.key)
        .count();
    let old_end = old.len() - suffix;
    let new_end = next.len() - suffix;
    let mut remeasure = Vec::new();
    for i in 0..prefix {
        if old[i].layout != next[i].layout {
            remeasure.push(i);
        }
    }
    for i in 0..suffix {
        if old[old_end + i].layout != next[new_end + i].layout {
            remeasure.push(new_end + i);
        }
    }
    let anchor = old
        .get(top)
        .and_then(|row| {
            next.iter()
                .position(|candidate| candidate.key == row.key)
                .map(|index| (index, true))
                .or_else(|| {
                    next.iter()
                        .position(|candidate| {
                            candidate
                                .members
                                .iter()
                                .any(|key| row.members.contains(key))
                        })
                        .map(|index| (index, false))
                })
        })
        .or_else(|| (!next.is_empty()).then(|| (top.min(next.len() - 1), false)));
    ManagementHistoryChange {
        old_range: prefix..old_end,
        new_count: new_end - prefix,
        remeasure,
        anchor,
    }
}
#[derive(Clone, Default)]
pub struct ManagementCache {
    // Poll and rollback checkpoints share immutable event maps. Detach
    // only the maps that change, rather than cloning indexes every poll.
    saved: Arc<BTreeMap<u64, Event>>,
    keys: Arc<HashMap<(String, u64), u64>>,
    live: Arc<BTreeMap<u64, Event>>,
    // Separate lazy cells on mutation, even if neither branch has projected
    // yet. Cloned snapshots must never initialize each other's new content.
    projection: Arc<OnceLock<Arc<Vec<ManagementMessage>>>>,
    generation: Option<String>,
    live_cursor: u64,
    after: u64,
    pub loaded: bool,
    pub has_older: bool,
    pub gap: bool,
    pub pruned: bool,
    pub local_limit: bool,
    bytes: usize,
    /// Changes when the Host took messages back.
    epoch: u64,
}
impl ManagementCache {
    fn invalidate_projection(&mut self) {
        if self.projection.get().is_some() || Arc::strong_count(&self.projection) > 1 {
            self.projection = Arc::default();
        }
    }
    /// Immutable, bounded projection. Poll workers initialize this before
    /// returning; UI readers only clone the Arc when the source is unchanged.
    pub fn message_snapshot(&self) -> Arc<Vec<ManagementMessage>> {
        self.projection
            .get_or_init(|| Arc::new(self.project_messages()))
            .clone()
    }
    fn reuse_projection(&mut self, previous: &Self) {
        if Arc::ptr_eq(&self.projection, &previous.projection) {
            return;
        }
        let Some(previous) = previous.projection.get() else {
            return;
        };
        let current = self.message_snapshot();
        // Durable events can replace identical live events. Compare exact
        // projected content on the worker, not just cursor/count equality.
        if Arc::ptr_eq(&current, previous) || current.as_ref() == previous.as_ref() {
            self.projection = Arc::new(OnceLock::from(previous.clone()));
        }
    }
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
            self.invalidate_projection();
            self.bytes -= self.live.values().map(|e| e.bytes).sum::<usize>();
            self.live = Arc::default();
        }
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
        self.invalidate_projection();
        Arc::make_mut(&mut self.keys).insert(event.key(), seq);
        self.bytes += event.bytes;
        if self.generation.as_deref() == Some(&event.generation) {
            if self.live.contains_key(&event.cursor) {
                let old = Arc::make_mut(&mut self.live)
                    .remove(&event.cursor)
                    .expect("retained live event");
                self.bytes -= old.bytes;
            }
            self.live_cursor = self.live_cursor.max(event.cursor);
        }
        Arc::make_mut(&mut self.saved).insert(seq, event);
    }
    fn trim(&mut self) {
        while self.saved.len() + self.live.len() > MAX_EVENTS || self.bytes > MAX_BYTES {
            self.invalidate_projection();
            if !self.saved.is_empty() {
                let (_, e) = Arc::make_mut(&mut self.saved)
                    .pop_first()
                    .expect("saved event");
                Arc::make_mut(&mut self.keys).remove(&e.key());
                self.bytes -= e.bytes;
                self.has_older = true;
            } else if !self.live.is_empty() {
                let (_, e) = Arc::make_mut(&mut self.live)
                    .pop_first()
                    .expect("live event");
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
    /// Prepare an earlier page on the RPC worker. The returned snapshot is
    /// fully validated and projected; the original cache remains unchanged.
    pub fn prepare_older_page(
        mut self,
        session: &str,
        page: &Value,
        before: u64,
    ) -> io::Result<Self> {
        self.append_tail(session, page, Some(before))?;
        let _ = self.message_snapshot();
        Ok(self)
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
        if !events.is_empty() {
            self.invalidate_projection();
        }
        for e in events {
            self.bytes += e.bytes;
            if let Some(old) = Arc::make_mut(&mut self.live).insert(e.cursor, e) {
                self.bytes -= old.bytes;
            }
        }
        self.live_cursor = next;
        self.trim();
        Ok(())
    }
    pub fn messages(&self) -> Vec<ManagementMessage> {
        self.message_snapshot().as_ref().clone()
    }
    fn project_messages(&self) -> Vec<ManagementMessage> {
        let mut out: Vec<ManagementMessage> = Vec::new();
        let mut prior_generation = None::<&str>;
        let mut tool_generation = None::<&str>;
        let mut tools = HashMap::<String, usize>::new();
        let mut actions = HashMap::<String, usize>::new();
        for event in self.saved.values().chain(self.live.values()) {
            let value = &*event.value;
            // A message read during a turn leaves the tools of that turn running.
            let begins = value["kind"] == "userPrompt" && value["joined"] != true;
            if begins || tool_generation != Some(event.generation.as_str()) {
                tools.clear();
                tool_generation = Some(&event.generation);
            }
            let mut attachments = Vec::new();
            let mut room = None;
            let (kind, text, merge) = match value["kind"].as_str().unwrap_or_default() {
                "userPrompt" => {
                    attachments = value["attachments"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .take(32)
                        .filter_map(ManagementAttachment::from_value)
                        .collect();
                    let text = match room_words(value, !attachments.is_empty()) {
                        Some((words, origin)) => {
                            room = Some(origin);
                            words
                        }
                        None => value["text"].as_str().unwrap_or_default().to_owned(),
                    };
                    (
                        if value["origin"] == "wake" {
                            "Notice"
                        } else {
                            "You"
                        },
                        text,
                        false,
                    )
                }
                "update" => {
                    let update = &value["update"];
                    match update["sessionUpdate"].as_str() {
                        Some(chunk @ ("agent_message_chunk" | "agent_thought_chunk"))
                            if update["content"]["type"] == "text" => (
                            if chunk == "agent_message_chunk" {
                                "Agent"
                            } else {
                                "Thought"
                            },
                            update["content"]["text"]
                                .as_str()
                                .unwrap_or_default()
                                .to_owned(),
                            true,
                        ),
                        Some("tool_call" | "tool_call_update") => {
                            let id = update["toolCallId"]
                                .as_str()
                                .filter(|id| !id.is_empty() && id.len() <= 512)
                                .map(str::to_owned);
                            let index = id.as_ref().and_then(|id| tools.get(id)).copied();
                            let index = if let Some(index) = index {
                                index
                            } else {
                                let index = out.len();
                                if let Some(id) = &id {
                                    tools.insert(id.clone(), index);
                                }
                                out.push(ManagementMessage {
                                    key: format!("{}:{}", event.generation, event.cursor),
                                    at: value["at"].as_i64(),
                                    kind: "Tool",
                                    text: "Tool call".into(),
                                    tool: Some(ManagementToolCall {
                                        key: format!("{}:{}", event.generation, event.cursor),
                                        id,
                                        ..Default::default()
                                    }),
                                    ..Default::default()
                                });
                                index
                            };
                            let message = &mut out[index];
                            if let Some(title) =
                                update["title"].as_str().filter(|s| !s.trim().is_empty())
                            {
                                message.text = title.to_owned();
                            }
                            let tool = message.tool.as_mut().expect("tool row");
                            tool.updates += 1;
                            let metadata =
                                alera_core::management_tool_summary::project_tool_update(update);
                            if let Some(kind) = metadata["toolKind"].as_str() {
                                tool.tool_kind = Some(kind.to_owned());
                            }
                            if let Some(summary) = metadata["resultSummary"].as_object() {
                                tool.result_summary = Some(
                                    ["text", "diff", "terminal", "other"]
                                        .map(|key| summary[key].as_u64().unwrap_or(0)),
                                );
                            }
                            if let Some(files) = metadata["files"].as_array() {
                                tool.files = files
                                    .iter()
                                    .take(20)
                                    .filter_map(|file| {
                                        Some(ManagementFileChange {
                                            path: file["path"].as_str()?.to_owned(),
                                            added: file["added"].as_u64().unwrap_or(0),
                                            removed: file["removed"].as_u64().unwrap_or(0),
                                        })
                                    })
                                    .collect();
                            }
                            tool.raw_output_reported |= metadata["rawOutputReported"] == true;
                            if let Some(status) = update["status"]
                                .as_str()
                                .filter(|s| !s.is_empty() && s.len() <= 80)
                            {
                                if tool.status() != Some(status) {
                                    tool.statuses.push(status.to_owned());
                                    if tool.statuses.len() > 12 {
                                        tool.statuses.remove(0);
                                    }
                                }
                            }
                            prior_generation = None;
                            continue;
                        }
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
            if text.is_empty() && attachments.is_empty() && room.is_none() {
                continue;
            }
            if value["kind"] == "managementActionResult" {
                if let Some(action) = value["actionId"].as_str() {
                    // What became of it later belongs to the line it already has.
                    if let Some(line) = actions.get(action) {
                        out[*line].text = text;
                        continue;
                    }
                    actions.insert(action.to_owned(), out.len());
                }
            }
            if merge
                && prior_generation == Some(&event.generation)
                && out
                    .last()
                    .is_some_and(|m| m.kind == kind && m.text.len() + text.len() <= 65536)
            {
                out.last_mut().unwrap().text.push_str(&text);
            } else {
                out.push(ManagementMessage {
                    key: format!("{}:{}", event.generation, event.cursor),
                    at: value["at"].as_i64(),
                    kind,
                    text,
                    tool: None,
                    reminder: (kind == "Notice")
                        .then(|| value["text"].as_str())
                        .flatten()
                        .and_then(|text| Reminder::read(&value["wake"], text)),
                    elapsed_ms: value["elapsedMs"]
                        .as_u64()
                        .filter(|_| value["kind"] == "promptFinished"),
                    attachments,
                    action_id: value["actionId"]
                        .as_str()
                        .filter(|_| value["kind"] == "managementActionResult")
                        .map(str::to_owned),
                    project: value["project"]["id"]
                        .as_str()
                        .zip(value["project"]["name"].as_str())
                        .map(|(id, name)| (id.to_owned(), name.to_owned())),
                    room,
                });
            }
            prior_generation = Some(&event.generation);
        }
        out
    }
}
fn project(value: &Value) -> Option<Value> {
    let mut kept = projected(value)?;
    if value["at"].is_i64() {
        kept["at"] = value["at"].clone();
    }
    Some(kept)
}
fn projected(value: &Value) -> Option<Value> {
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
                chunk @ ("agent_message_chunk" | "agent_thought_chunk")
                    if update["content"]["type"] == "text" => Some(
                    json!({"kind":"update","update":{"sessionUpdate":chunk,"content":{"type":"text","text":update["content"]["text"].as_str()?}}}),
                ),
                "tool_call" | "tool_call_update" => Some(json!({"kind":"update","update":
                    alera_core::management_tool_summary::project_tool_update(update)
                })),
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
    pub history_failed: bool,
    pub list_failed: bool,
}

/// Update only the matching, older durable record from verified status.
/// Do not copy live review payloads into the lightweight session list.
pub fn merge_verified_session_record(sessions: &mut [Value], view: &Value) -> bool {
    let record = &view["record"];
    let Ok(session) = id(&record["id"]) else {
        return false;
    };
    let Some(revision) = record["revision"].as_u64() else {
        return false;
    };
    for row in sessions {
        if row["record"]["id"].as_str() == Some(session)
            && row["record"]["revision"]
                .as_u64()
                .is_some_and(|old| revision > old)
        {
            row["record"] = record.clone();
            return true;
        }
    }
    false
}
/// Batch bounded read-only requests using one persistent relay. The UI
/// applies the result only to the same selection epoch and Host endpoint.
pub fn poll(
    relay: &ManagementRelay,
    selected: Option<String>,
    include_archived: bool,
    refresh_list: bool,
    cache: ManagementCache,
    refresh_history: bool,
) -> io::Result<ManagementPoll> {
    poll_with(
        |method, payload| relay.request(method, payload),
        selected,
        include_archived,
        refresh_list,
        cache,
        refresh_history,
    )
}

pub fn poll_exact(
    relay: &ManagementRelay,
    selected: Option<String>,
    include_archived: bool,
    refresh_list: bool,
    cache: ManagementCache,
    refresh_history: bool,
) -> io::Result<ManagementPoll> {
    poll_selection(
        |method, payload| relay.request(method, payload),
        selected,
        include_archived,
        refresh_list,
        cache,
        refresh_history,
        false,
    )
}

fn poll_with(
    request: impl FnMut(&str, Value) -> io::Result<Value>,
    selected: Option<String>,
    include_archived: bool,
    refresh_list: bool,
    cache: ManagementCache,
    refresh_history: bool,
) -> io::Result<ManagementPoll> {
    poll_selection(request, selected, include_archived, refresh_list, cache, refresh_history, true)
}

fn poll_selection(
    mut request: impl FnMut(&str, Value) -> io::Result<Value>,
    selected: Option<String>,
    include_archived: bool,
    refresh_list: bool,
    mut cache: ManagementCache,
    refresh_history: bool,
    allow_fallback: bool,
) -> io::Result<ManagementPoll> {
    let mut list_failed = false;
    let sessions = if refresh_list {
        let list = (|| -> io::Result<Vec<Value>> {
            let value = request("sessions", json!({"includeArchived":include_archived}))?;
            let items = rows(&value["items"])?;
            let mut keys = HashSet::new();
            for row in items {
                if !keys.insert(id(&row["record"]["id"])?) {
                    return Err(invalid());
                }
            }
            Ok(items.to_vec())
        })();
        match list {
            Ok(items) => Some(items),
            Err(_) if selected.is_some() => {
                list_failed = true;
                None
            }
            Err(error) => return Err(error),
        }
    } else {
        None
    };
    let mut session_id = selected;
    if let Some(list) = &sessions {
        if session_id.as_ref().is_none_or(|s| {
            !list
                .iter()
                .any(|row| {
                    row["record"]["id"].as_str() == Some(s)
                        && (allow_fallback || row["record"]["archived"] == false)
                })
        }) {
            session_id = if allow_fallback {
                list.first().and_then(|row| row["record"]["id"].as_str()).map(str::to_owned)
            } else {
                None
            };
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
            history_failed: false,
            list_failed,
        });
    };
    let view = request("sessionStatus", json!({"managementSessionId":session}))?;
    if !allow_fallback && view["record"]["archived"] != false {
        return Err(invalid());
    }
    let scope = ManagementScope::from_view(session, &view)?;
    if scope.is_none()
        && matches!(
            view["live"]["phase"].as_str(),
            Some("ready" | "starting" | "queued" | "running" | "cancelling")
        )
    {
        return Err(invalid());
    }
    let generation = scope.as_ref().map(|s| s.generation.clone());
    // A message was taken back, so what is known of the chat is out of date.
    let history_epoch = view["record"]["historyEpoch"].as_u64().unwrap_or(0);
    if cache.epoch != history_epoch {
        cache = ManagementCache {
            epoch: history_epoch,
            ..Default::default()
        };
    }
    // Keep the last verified cache if any part of history synchronization
    // fails. A transient event/generation race must not disable a valid status.
    let previous_cache = cache.clone();
    let mut more = false;
    let history_result = (|| -> io::Result<()> {
        if !cache.loaded {
            let page = request(
                "sessionHistory",
                json!({"managementSessionId":session,"limit":64}),
            )?;
            cache.append_tail(session, &page, None)?;
        } else if refresh_history || cache.generation != generation {
            for _ in 0..4 {
                let after = cache.after();
                let page = request(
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
                    let page = request(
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
        Ok(())
    })();
    let history_failed = history_result.is_err();
    if history_failed {
        cache = previous_cache;
        more = true;
    } else {
        cache.reuse_projection(&previous_cache);
    }
    // Accepted poll projections, including newly selected sessions and
    // recovered history, are ready before handing the cache to the UI.
    let _ = cache.message_snapshot();
    Ok(ManagementPoll {
        sessions,
        session_id,
        view: Some(view),
        cache: Some(cache),
        more,
        history_failed,
        list_failed,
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
    fn poll_exact_with(
        request: impl FnMut(&str, Value) -> io::Result<Value>,
        session: &str,
        cache: ManagementCache,
    ) -> ManagementCache {
        poll_selection(request, Some(session.into()), false, false, cache, true, false)
            .unwrap()
            .cache
            .unwrap()
    }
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
    fn management_older_page_worker_returns_warmed_isolated_snapshot() {
        let s = uuid();
        let g = uuid();
        let mut cache = ManagementCache::default();
        cache
            .append_tail(
                &s,
                &json!({"managementSessionId":s,
            "items":[stored(2,&g,2,message(" world"))],
            "nextBeforeSequence":2,"latestSequence":2,"hasOlder":true}),
                None,
            )
            .unwrap();
        let original = cache.message_snapshot();
        let older = json!({"managementSessionId":s,
            "items":[stored(1,&g,1,message("hello"))],
            "nextBeforeSequence":1,"latestSequence":1,"hasOlder":false});
        // Use a separate worker thread, just like the UI RPC continuation.
        let worker_cache = cache.clone();
        let worker_session = s.clone();
        let prepared = std::thread::spawn(move || {
            worker_cache
                .prepare_older_page(&worker_session, &older, 2)
                .unwrap()
        })
        .join()
        .unwrap();
        assert!(prepared.projection.get().is_some());
        assert_eq!(prepared.before(), Some(1));
        assert_eq!(prepared.after(), 2);
        assert!(!prepared.has_older);
        assert_eq!(prepared.message_snapshot().len(), 1);
        assert_eq!(prepared.message_snapshot()[0].text, "hello world");
        assert_eq!(prepared.message_snapshot()[0].key, format!("{g}:1"));
        assert_eq!(original[0].text, " world");
        assert_eq!(cache.before(), Some(2));
        assert!(Arc::ptr_eq(&original, &cache.message_snapshot()));
        let end = json!({"managementSessionId":s,"items":[],
            "nextBeforeSequence":null,"latestSequence":null,"hasOlder":false});
        let unchanged = cache.clone().prepare_older_page(&s, &end, 2).unwrap();
        assert!(!unchanged.has_older);
        assert!(Arc::ptr_eq(&original, &unchanged.message_snapshot()));
        assert!(cache.clone().prepare_older_page(&uuid(), &end, 2).is_err());
        assert!(cache.clone().prepare_older_page(&s, &end, 3).is_err());
        assert!(Arc::ptr_eq(&original, &cache.message_snapshot()));
        assert!(cache.has_older);
    }
    #[test]
    fn bot_selection_does_not_request_a_different_sessions_status() {
        let saved = uuid();
        let other = uuid();
        for (id, archived) in [(&other, false), (&saved, true)] {
            let result = poll_selection(
                |method, payload| {
                    assert_eq!(method, "sessions");
                    assert_eq!(payload["includeArchived"], true);
                    Ok(json!({"items":[{"record":{"id":id,"archived":archived}}]}))
                },
                Some(saved.clone()),
                true,
                true,
                ManagementCache::default(),
                true,
                false,
            ).unwrap();
            assert!(result.session_id.is_none());
            assert!(result.view.is_none());
            assert_eq!(result.sessions.unwrap().len(), 1);
        }
    }

    #[test]
    fn management_unchanged_poll_reuses_large_event_maps_and_message_snapshot() {
        let s = uuid();
        let g = uuid();
        let mut cache = ManagementCache::default();
        let items = (1..=4000)
            .map(|i| {
                stored(
                    i,
                    &g,
                    i,
                    json!({"kind":"userPrompt","text":format!("Message {i}")}),
                )
            })
            .collect::<Vec<_>>();
        cache
            .append_tail(
                &s,
                &json!({"managementSessionId":s,"items":items,
            "nextBeforeSequence":1,"latestSequence":4000,"hasOlder":true}),
                None,
            )
            .unwrap();
        cache.select_generation(Some(g.clone()));
        let original = cache.clone();
        let snapshot = cache.message_snapshot();
        assert_eq!(snapshot.len(), 4000);
        let status = json!({"record":{"id":s},"live":{"phase":"ready",
            "generation":g,"managementSessionId":s,"latestCursor":4000}});
        let empty = json!({"managementSessionId":s,"items":[],"nextSequence":4000,"hasMore":false});
        let started = std::time::Instant::now();
        for i in 0..200 {
            let mut calls = 0;
            let poll = poll_with(
                |method, _| {
                    calls += 1;
                    match method {
                        "sessionStatus" => Ok(status.clone()),
                        "sessionHistory" => Ok(empty.clone()),
                        _ => panic!("unexpected idle RPC: {method}"),
                    }
                },
                Some(s.clone()),
                false,
                false,
                cache,
                i % 2 == 0,
            )
            .unwrap();
            assert_eq!(calls, if i % 2 == 0 { 2 } else { 1 });
            assert!(!poll.history_failed && !poll.more);
            cache = poll.cache.unwrap();
            assert!(Arc::ptr_eq(&cache.saved, &original.saved));
            assert!(Arc::ptr_eq(&cache.keys, &original.keys));
            assert!(Arc::ptr_eq(&cache.live, &original.live));
            assert!(Arc::ptr_eq(&snapshot, &cache.message_snapshot()));
        }
        println!(
            "200 simulated idle polls, 4000 rows, unchanged map/projection identities: {:.3} ms",
            started.elapsed().as_secs_f64() * 1000.
        );
        // Replay-only progress must not allocate a new projection.
        let page = json!({"generation":g,"firstCursor":1,"nextCursor":4001,"latestCursor":4001,
        "historyGap":false,"items":[{"cursor":4001,"event":{
            "kind":"update","replay":true,"update":message("duplicate")["update"]
        }}]});
        cache.append_live(&page, 4000).unwrap();
        assert_eq!(cache.live_cursor(), 4001);
        assert!(Arc::ptr_eq(&snapshot, &cache.message_snapshot()));
    }
    #[test]
    fn management_projection_copy_on_write_isolates_uninitialized_branches_and_trim() {
        let s = uuid();
        let g = uuid();
        let mut original = ManagementCache::default();
        original
            .append_tail(
                &s,
                &json!({"managementSessionId":s,"items":[
            stored(10,&g,1,message("first"))],"nextBeforeSequence":10,
            "latestSequence":10,"hasOlder":true}),
                None,
            )
            .unwrap();
        assert!(original.projection.get().is_none());
        let mut branch = original.clone();
        branch
            .append_tail(
                &s,
                &json!({"managementSessionId":s,"items":[
            stored(5,&uuid(),1,message("older"))],"nextBeforeSequence":5,
            "latestSequence":5,"hasOlder":false}),
                Some(10),
            )
            .unwrap();
        assert_eq!(branch.message_snapshot().len(), 2);
        assert_eq!(original.message_snapshot()[0].text, "first");
        assert_eq!(original.message_snapshot().len(), 1);
        assert!(!Arc::ptr_eq(&original.saved, &branch.saved));
        assert!(Arc::ptr_eq(&original.live, &branch.live));
        let stable = original.message_snapshot();
        let mut invalid = original.clone();
        assert!(invalid
            .append_forward(
                &s,
                &json!({"managementSessionId":s,
            "items":[stored(11,&g,1,message("wrong duplicate"))],"nextSequence":11}),
                10
            )
            .is_err());
        assert!(Arc::ptr_eq(&stable, &invalid.message_snapshot()));
        assert!(Arc::ptr_eq(&original.saved, &invalid.saved));
        // Force eviction of retained old events with a valid forward page.
        let items = (11..=(10 + MAX_EVENTS as u64))
            .map(|seq| {
                stored(
                    seq,
                    &g,
                    seq - 9,
                    json!({"kind":"userPrompt","text":format!("Row {seq}")}),
                )
            })
            .collect::<Vec<_>>();
        original
            .append_forward(
                &s,
                &json!({"managementSessionId":s,"items":items,
            "nextSequence":10+MAX_EVENTS as u64}),
                10,
            )
            .unwrap();
        assert_eq!(original.message_snapshot().len(), MAX_EVENTS);
        assert_eq!(original.before(), Some(11));
        assert!(original.local_limit && original.has_older);
        assert_eq!(stable[0].text, "first");
        assert_eq!(branch.message_snapshot()[0].text, "older");
    }
    #[test]
    fn management_poll_reuses_equivalent_promotion_and_preserves_rollback_snapshot() {
        let s = uuid();
        let g = uuid();
        let mut cache = ManagementCache::default();
        cache
            .append_tail(
                &s,
                &json!({"managementSessionId":s,"items":[stored(1,&g,1,message("hello"))],
            "nextBeforeSequence":1,"latestSequence":1,"hasOlder":false}),
                None,
            )
            .unwrap();
        cache.select_generation(Some(g.clone()));
        let status = |generation: &str, cursor| {
            json!({"record":{"id":s},"live":{
            "phase":"ready","generation":generation,"managementSessionId":s,"latestCursor":cursor}})
        };
        let first = cache.message_snapshot();
        let streamed = poll_with(
            |method, _| match method {
                "sessionStatus" => Ok(status(&g, 2)),
                "events" => Ok(
                    json!({"generation":g,"firstCursor":1,"nextCursor":2,"latestCursor":2,
                "historyGap":false,"items":[{"cursor":2,"event":message(" world")}]}),
                ),
                _ => Err(invalid()),
            },
            Some(s.clone()),
            false,
            false,
            cache,
            false,
        )
        .unwrap();
        let cache = streamed.cache.unwrap();
        assert!(cache.projection.get().is_some());
        let live = cache.message_snapshot();
        assert!(!Arc::ptr_eq(&first, &live));
        assert_eq!(first[0].text, "hello");
        assert_eq!(live[0].text, "hello world");
        assert_eq!(first[0].key, live[0].key);
        let promoted = poll_with(
            |method, _| match method {
                "sessionStatus" => Ok(status(&g, 2)),
                "sessionHistory" => Ok(json!({"managementSessionId":s,
                "items":[stored(2,&g,2,message(" world"))],"nextSequence":2})),
                _ => Err(invalid()),
            },
            Some(s.clone()),
            false,
            false,
            cache,
            true,
        )
        .unwrap();
        let cache = promoted.cache.unwrap();
        assert!(cache.live.is_empty());
        assert!(Arc::ptr_eq(&live, &cache.message_snapshot()));
        let saved = cache.saved.clone();
        let failed = poll_with(
            |method, _| match method {
                "sessionStatus" => Ok(status(&g, 4)),
                "sessionHistory" => Ok(json!({"managementSessionId":s,
                "items":[stored(3,&g,3,message(" discarded"))],"nextSequence":3})),
                _ => Err(io::Error::other("injected event failure")),
            },
            Some(s.clone()),
            false,
            false,
            cache,
            true,
        )
        .unwrap();
        assert!(failed.history_failed && failed.more);
        let cache = failed.cache.unwrap();
        assert_eq!(cache.after(), 2);
        assert!(Arc::ptr_eq(&saved, &cache.saved));
        assert!(Arc::ptr_eq(&live, &cache.message_snapshot()));
        let other = uuid();
        let replaced = poll_with(
            |method, _| match method {
                "sessions" => Ok(json!({"items":[{"record":{"id":other}}]})),
                "sessionStatus" => Ok(json!({"record":{"id":other}})),
                "sessionHistory" => Ok(json!({"managementSessionId":other,"items":[],
                "nextBeforeSequence":null,"latestSequence":null,"hasOlder":false})),
                _ => Err(invalid()),
            },
            Some(s),
            false,
            true,
            cache,
            true,
        )
        .unwrap();
        assert_eq!(replaced.session_id.as_deref(), Some(other.as_str()));
        let cache = replaced.cache.unwrap();
        assert!(cache.message_snapshot().is_empty());
        assert!(!Arc::ptr_eq(&live, &cache.message_snapshot()));
    }
    #[test]
    fn management_history_virtual_rows_retain_anchor_and_measure_only_changes() {
        let row = |key: &str, layout| ManagementHistoryRow {
            key: key.into(),
            members: vec![key.into()],
            range: 0..1,
            layout,
        };
        let old = vec![
            row("header", 0),
            row("a", 1),
            row("b", 2),
            row("c", 3),
            row("footer", 4),
        ];
        let next = vec![
            row("header", 0),
            row("older", 0),
            row("a", 1),
            row("b", 9),
            row("c", 3),
            row("footer", 4),
        ];
        let change = reconcile_management_history(&old, &next, 2);
        assert_eq!(change.old_range, 1..1);
        assert_eq!(change.new_count, 1);
        assert_eq!(change.anchor, Some((3, true)));
        assert_eq!(change.remeasure, vec![3]);
        let mut appended = next.clone();
        appended.insert(5, row("new", 5));
        let change = reconcile_management_history(&next, &appended, 3);
        assert_eq!(change.old_range, 5..5);
        assert_eq!(change.new_count, 1);
        assert_eq!(change.anchor, Some((3, true)));
        assert!(change.remeasure.is_empty());
        let mut grouped = row("earlier-tool", 8);
        grouped.members = vec!["earlier-tool".into(), "b".into()];
        let changed = reconcile_management_history(&old, &[row("a", 1), grouped, row("c", 3)], 2);
        assert_eq!(changed.anchor, Some((1, false)));
        let shrunk = reconcile_management_history(&old, &[row("new", 1)], 3);
        assert_eq!(shrunk.anchor, Some((0, false)));
        assert_eq!(reconcile_management_history(&old, &[], 2).anchor, None);
    }
    #[test]
    fn management_history_large_prepend_preserves_retained_rows() {
        let make = |i: usize| ManagementHistoryRow {
            key: format!("message:{i}"),
            members: vec![format!("event:{i}")],
            range: i..i + 1,
            layout: i as u64,
        };
        let old = (64..4000).map(make).collect::<Vec<_>>();
        let next = (0..4001).map(make).collect::<Vec<_>>();
        // Both ends changed, but identity still finds the exact reading row.
        let result = reconcile_management_history(&old, &next, 1500);
        assert_eq!(result.anchor, Some((1564, true)));
        let prepended = (0..4000).map(make).collect::<Vec<_>>();
        let result = reconcile_management_history(&old, &prepended, 1500);
        assert_eq!(result.old_range, 0..0);
        assert_eq!(result.new_count, 64);
        assert_eq!(result.anchor, Some((1564, true)));
        assert!(result.remeasure.is_empty());
    }
    #[test]
    fn management_verified_status_updates_only_newer_selected_record() {
        let s = uuid();
        let other = uuid();
        let mut rows = vec![
            json!({"record":{"id":s,"title":"New session","revision":0},"live":{"phase":"ready"}}),
            json!({"record":{"id":other,"title":"Other session","revision":3}}),
        ];
        let unchanged = rows[1].clone();
        let named = json!({"record":{"id":s,"title":"Agent generated title","revision":1},"live":{"permissions":["not a list field"]}});
        assert!(merge_verified_session_record(&mut rows, &named));
        assert_eq!(rows[0]["record"], named["record"]);
        assert_eq!(rows[0]["live"], json!({"phase":"ready"}));
        assert_eq!(rows[1], unchanged);
        let stale = json!({"record":{"id":s,"title":"Stale title","revision":0}});
        assert!(!merge_verified_session_record(&mut rows, &stale));
        assert!(!merge_verified_session_record(
            &mut rows,
            &json!({"record":{"id":uuid(),"title":"Unknown","revision":99}})
        ));
        assert_eq!(rows[0]["record"], named["record"]);
    }
    #[test]
    fn management_tool_cards_merge_updates_and_isolate_reused_call_ids() {
        let s = uuid();
        let g = uuid();
        let other = uuid();
        let tool = |kind: &str, title: Option<&str>, status: &str| {
            let mut event = json!({"kind":"update","update":{"sessionUpdate":kind,"toolCallId":"call-1","title":title,"kind":"read","status":status,"rawInput":{"secret":"never display"},"rawOutput":"private"}});
            if status == "completed" {
                event["update"]["content"] = json!([{"type":"content","content":{"type":"text","text":"private result"}},{"type":"diff","path":"private path"}]);
            }
            event
        };
        let start = project(&tool("tool_call", Some("Read files"), "pending")).unwrap();
        assert!(!start.to_string().contains("rawInput"));
        assert!(start["update"].get("rawOutput").is_none());
        assert_eq!(start["update"]["rawOutputReported"], true);
        assert!(!start.to_string().contains("private"));
        let mut cache = ManagementCache::default();
        cache
            .append_tail(
                &s,
                &json!({"managementSessionId":s,"items":[
            stored(1,&g,1,json!({"kind":"userPrompt","text":"First turn"})),
            stored(2,&g,2,start)
        ],"nextBeforeSequence":1,"latestSequence":2,"hasOlder":false}),
                None,
            )
            .unwrap();
        cache.select_generation(Some(g.clone()));
        let progress = tool("tool_call_update", None, "in_progress");
        let completed = tool("tool_call_update", None, "completed");
        cache.append_live(&json!({"generation":g,"firstCursor":1,"nextCursor":4,"latestCursor":4,"historyGap":false,"items":[
            {"cursor":3,"event":progress},{"cursor":4,"event":completed}
        ]}),2).unwrap();
        let rows = cache.messages();
        let first = rows[1].tool.as_ref().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(first.status(), Some("completed"));
        assert_eq!(first.statuses, ["pending", "in_progress", "completed"]);
        assert_eq!(first.updates, 3);
        assert_eq!(first.tool_kind.as_deref(), Some("read"));
        assert_eq!(first.result_summary, Some([1, 1, 0, 0]));
        assert!(first.raw_output_reported);
        let key = first.key.clone();
        cache
            .append_forward(
                &s,
                &json!({"managementSessionId":s,"items":[
            stored(3,&g,3,project(&progress).unwrap()),
            stored(4,&g,4,project(&completed).unwrap()),
            stored(5,&g,5,json!({"kind":"userPrompt","text":"Second turn"})),
            stored(6,&g,6,project(&tool("tool_call",Some("Second call"),"failed")).unwrap()),
            stored(7,&other,1,project(&tool("tool_call",Some("Third call"),"pending")).unwrap())
        ],"nextSequence":7,"hasMore":false}),
                2,
            )
            .unwrap();
        let rows = cache.messages();
        let cards = rows
            .iter()
            .filter_map(|m| m.tool.as_ref())
            .collect::<Vec<_>>();
        assert_eq!(cards.len(), 3);
        assert_eq!(cards[0].key, key);
        assert_eq!(cards[0].updates, 3);
        assert_eq!(cards[0].result_summary, Some([1, 1, 0, 0]));
        assert_eq!(cards[1].result_summary, None);
        assert_eq!(cards[1].status(), Some("failed"));
        assert_eq!(cards[2].status(), Some("pending"));
        assert_ne!(cards[0].key, cards[1].key);
        assert_ne!(cards[1].key, cards[2].key);
    }
    #[test]
    fn management_poll_recovers_partial_failures_without_losing_cached_messages() {
        let s = uuid();
        let g = uuid();
        let next = uuid();
        let mut cache = ManagementCache::default();
        cache.append_tail(&s, &json!({"managementSessionId":s,"items":[stored(1,&g,1,message("Saved"))],"nextBeforeSequence":1,"latestSequence":1,"hasOlder":false}), None).unwrap();
        cache.select_generation(Some(g.clone()));
        cache.append_live(&json!({"generation":g,"firstCursor":1,"nextCursor":2,"latestCursor":2,"historyGap":false,"items":[{"cursor":2,"event":message(" live")}]}), 1).unwrap();
        let status = json!({"record":{"id":s},"live":{"phase":"ready","generation":next,"managementSessionId":s,"latestCursor":1}});
        let failed = poll_with(|method, _| match method {
            "sessionStatus" => Ok(status.clone()),
            "sessionHistory" => Ok(json!({"managementSessionId":s,"items":[stored(2,&g,2,message(" live"))],"nextSequence":2,"hasMore":false})),
            _ => Err(io::Error::other("injected failure")),
        }, Some(s.clone()), false, true, cache, true).unwrap();
        assert!(failed.history_failed && failed.list_failed && failed.more);
        assert_eq!(failed.view.as_ref().unwrap(), &status);
        let cache = failed.cache.unwrap();
        assert_eq!(cache.generation(), Some(g.as_str()));
        assert_eq!(cache.messages().last().unwrap().text, "Saved live");
        let recovered = poll_with(|method, _| match method {
            "sessions" => Ok(json!({"items":[status.clone()]})),
            "sessionStatus" => Ok(status.clone()),
            "sessionHistory" => Ok(json!({"managementSessionId":s,"items":[stored(2,&g,2,message(" live"))],"nextSequence":2,"hasMore":false})),
            "events" => Ok(json!({"generation":next,"firstCursor":1,"nextCursor":1,"latestCursor":1,"historyGap":false,"items":[{"cursor":1,"event":message("Recovered")}]})),
            _ => Err(invalid()),
        }, Some(s.clone()), false, true, cache, true).unwrap();
        assert!(!recovered.history_failed && !recovered.list_failed && !recovered.more);
        let cache = recovered.cache.unwrap();
        assert_eq!(cache.generation(), Some(next.as_str()));
        assert_eq!(cache.messages()[0].text, "Saved live");
        assert_eq!(cache.messages()[1].text, "Recovered");
        let wrong = json!({"record":{"id":s},"live":{"phase":"ready","generation":next,"managementSessionId":uuid()}});
        assert!(poll_with(
            |_, _| Ok(wrong.clone()),
            Some(s),
            false,
            false,
            cache,
            false
        )
        .is_err());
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
    #[test]
    fn management_history_epoch_drops_messages_that_were_taken_back() {
        let s = uuid();
        let old = uuid();
        let run = |cache: ManagementCache, epoch: u64, events: Vec<Value>, fail: bool| {
            let items = events
                .into_iter()
                .enumerate()
                .map(|(i, event)| stored(i as u64 + 1, &old, i as u64 + 1, event))
                .collect::<Vec<_>>();
            poll_exact_with(
                |method, payload| match method {
                    "sessionStatus" => Ok(json!({"record":{"id":s,"archived":false,"historyEpoch":epoch},"live":{"phase":"stopped"}})),
                    _ if fail => Err(invalid()),
                    "sessionHistory" if payload["afterSequence"].is_null() => {
                        let n = items.len() as u64;
                        Ok(json!({"managementSessionId":s,"items":items,"nextBeforeSequence":if n > 0 { json!(1) } else { Value::Null },
                            "latestSequence":if n > 0 { json!(n) } else { Value::Null },"hasOlder":false}))
                    }
                    _ => Ok(json!({"managementSessionId":s,"items":[],"nextSequence":payload["afterSequence"]})),
                },
                &s,
                cache,
            )
        };
        let prompt = |text: &str| json!({"kind":"userPrompt","text":text});
        let first = run(ManagementCache::default(), 0, vec![prompt("one"), prompt("two")], false);
        assert_eq!(first.messages().len(), 2);
        let same = run(first.clone(), 0, vec![prompt("one")], false);
        assert_eq!(same.messages().len(), 2);
        let failed = run(first.clone(), 1, vec![prompt("one")], true);
        assert!(failed.messages().is_empty() && !failed.loaded);
        let rewound = run(first, 1, vec![prompt("one")], false);
        assert_eq!(rewound.messages().len(), 1);
    }
    #[test]
    fn management_message_keeps_the_time_it_began() {
        let mut cache = ManagementCache::default();
        let mut timed = message("one ");
        timed["at"] = json!(1000);
        let mut later = message("two");
        later["at"] = json!(2000);
        let old = json!({"kind":"userPrompt","text":"From before"});
        for (cursor, event) in [(1, old), (2, project(&timed).unwrap()), (3, later)] {
            let event = Event::new("g".into(), cursor, event).unwrap();
            Arc::make_mut(&mut cache.live).insert(cursor, event);
        }
        let times: Vec<_> = cache.project_messages().iter().map(|m| m.at).collect();
        assert_eq!(times, [None, Some(1000)]);
    }
    #[test]
    fn management_action_keeps_its_line_when_its_state_changes() {
        let mut cache = ManagementCache::default();
        let result = |cursor: u64, status: &str| {
            let event = json!({"kind":"managementActionResult","actionId":"a","status":status});
            Event::new("g".into(), cursor, event).unwrap()
        };
        let said = json!({"kind":"userPrompt","text":"And now?"});
        for event in [
            result(1, "approved"),
            Event::new("g".into(), 2, said).unwrap(),
            result(3, "delivered"),
        ] {
            Arc::make_mut(&mut cache.live).insert(event.cursor, event);
        }
        let messages = cache.project_messages();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].text, "Management action: delivered");
        assert_eq!(messages[0].key, "g:1");
    }

    #[test]
    fn management_projection_reads_thoughts_files_and_attachments() {
        let s = uuid();
        let g = uuid();
        let chunk = |kind: &str, text: &str| json!({"kind":"update","update":{"sessionUpdate":kind,"content":{"type":"text","text":text}}});
        let events = [
            json!({"kind":"userPrompt","text":"","project":{"id":"p","name":"Alera"},"attachments":[
                {"name":"a.png","path":"C:/a.png","image":true},{"id":"up","name":"b.txt"},{"image":true}]}),
            chunk("agent_thought_chunk", "Let me "),
            chunk("agent_thought_chunk", "see."),
            json!({"kind":"update","update":{"sessionUpdate":"tool_call","toolCallId":"t","title":"Edit","status":"completed",
                "files":[{"path":"a.rs","added":3,"removed":1}]}}),
            chunk("agent_thought_chunk", "Good."),
            chunk("agent_message_chunk", "Done."),
        ];
        let mut cache = ManagementCache::default();
        cache.select_generation(Some(g.clone()));
        let items = events.iter().enumerate().map(|(i, event)| json!({"cursor":i + 1,"event":event})).collect::<Vec<_>>();
        cache.append_live(&json!({"generation":g,"firstCursor":1,"nextCursor":6,"latestCursor":6,"historyGap":false,"items":items}), 0).unwrap();
        let live = cache.messages();
        let shape = live.iter().map(|m| (m.kind, m.text.as_str())).collect::<Vec<_>>();
        assert_eq!(shape, [("You", ""), ("Thought", "Let me see."), ("Tool", "Edit"), ("Thought", "Good."), ("Agent", "Done.")]);
        let requests = live[0].attachments.iter().map(|file| file.request().unwrap()).collect::<Vec<_>>();
        assert_eq!(requests, [json!({"path":"C:/a.png"}), json!({"id":"up"})]);
        assert_eq!(live[2].tool.as_ref().unwrap().files, [ManagementFileChange { path: "a.rs".into(), added: 3, removed: 1 }]);
        assert_eq!(live[1].place(), Some((g.as_str(), 2)));
        assert_eq!(live[0].project, Some(("p".into(), "Alera".into())));
        assert_eq!(live[1].project, None);
        let mut saved = ManagementCache::default();
        let items = events.iter().enumerate().map(|(i, event)| stored(i as u64 + 1, &g, i as u64 + 1, event.clone())).collect::<Vec<_>>();
        saved.append_tail(&s, &json!({"managementSessionId":s,"items":items,"nextBeforeSequence":1,"latestSequence":6}), None).unwrap();
        assert_eq!(saved.messages(), live);
    }
}

#[test]
fn management_bot_chat_shows_only_the_words_of_the_group_chat() {
    let sent = "[Alera] The user wrote to you in the group chat, which covers all projects. Writing @ and a name reaches nobody.\n\nMessage from the user:\nFix the build";
    let (words, origin) = room_words(&json!({"origin":"room","text":sent}), false).unwrap();
    assert_eq!((&*words, origin.sent.as_str()), ("Fix the build", sent));
    // What was typed in the chat itself is never taken apart.
    assert!(room_words(&json!({"text":sent}), false).is_none());
}
