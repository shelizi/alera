//! What the app has of the group chat, so that the Host only sends what
//! changed, and what a Bot said until its message is there.
use crate::management_rooms::{RoomLive, RoomPage};
use serde_json::{json, Map, Value};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

const MAX_COPIES: usize = 8;
/// A message is stored about a second after its last word. Longer only for
/// words that never become one, as when an answer is stopped.
const HOLD: Duration = Duration::from_secs(8);

fn id_of(item: &Value) -> Option<&str> {
    item["id"].as_str().or_else(|| item["projectId"].as_str())
}

/// Makes the new answer out of the old one. None when they do not belong
/// together. `room_updates.rs` of the Host writes these changes.
pub fn with_change(old: &Value, change: &Value) -> Option<Value> {
    if let Some(value) = change.get("value") {
        return Some(value.clone());
    }
    if let Some(items) = change["items"].as_array() {
        let old = old.as_array()?;
        let known = old.iter().chain(items);
        let known: HashMap<&str, &Value> =
            known.map(|item| Some((id_of(item)?, item))).collect::<Option<_>>()?;
        let same = old.iter().map(id_of).collect::<Option<Vec<_>>>()?;
        let order = match change["order"].as_array() {
            Some(order) => order.iter().map(Value::as_str).collect::<Option<Vec<_>>>()?,
            None => same,
        };
        let all = order.into_iter().map(|id| known.get(id).map(|item| (*item).clone()));
        return all.collect::<Option<Vec<_>>>().map(Value::from);
    }
    let mut fields: Map<String, Value> = old.as_object()?.clone();
    for (key, change) in change["keys"].as_object()? {
        let value = with_change(fields.get(key).unwrap_or(&Value::Null), change)?;
        fields.insert(key.clone(), value);
    }
    for key in change["gone"].as_array().into_iter().flatten() {
        fields.remove(key.as_str()?);
    }
    Some(Value::Object(fields))
}

/// The last answers, by what was asked for.
#[derive(Default)]
pub struct RoomCopies {
    on: bool,
    of: Vec<(String, String, Arc<Value>)>,
}

impl RoomCopies {
    /// Whether the Host can tell what changed. An older one refuses to.
    pub fn allow(&mut self, on: bool) {
        if self.on != on {
            *self = Self { on, of: Vec::new() };
        }
    }

    /// Nothing is known any more, as after a refused request.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    pub fn version(&self, key: &str) -> Option<&str> {
        let mut of = self.of.iter();
        of.find(|(known, ..)| known == key).map(|(_, version, _)| version.as_str())
    }

    pub fn ask(&self, key: &str, mut payload: Value) -> Value {
        if self.on {
            payload["have"] = json!(self.version(key).unwrap_or_default());
        }
        payload
    }

    /// The whole answer, or None when it has to be asked for again.
    pub fn take(&mut self, key: &str, answer: Value) -> Option<Arc<Value>> {
        let at = self.of.iter().position(|(known, ..)| known == key);
        let known = at.map(|at| self.of.remove(at));
        let Some(version) = answer["version"].as_str().map(str::to_owned) else {
            return Some(Arc::new(answer));
        };
        let whole = match answer["base"].as_str() {
            None => Arc::new(answer),
            Some(base) => {
                let (_, had, old) = known.filter(|(_, had, _)| had == base)?;
                match answer.get("change") {
                    None if had == version => old,
                    None => return None,
                    Some(change) => Arc::new(with_change(&old, change)?),
                }
            }
        };
        self.of.push((key.to_owned(), version, whole.clone()));
        if self.of.len() > MAX_COPIES {
            self.of.remove(0);
        }
        Some(whole)
    }
}

/// Keeps the words of a Bot on screen until its message takes their place.
/// The Host drops them a moment before the message can be read.
#[derive(Default)]
pub struct RoomSaying {
    told: Vec<RoomLive>,
    held: Vec<(RoomLive, Instant)>,
}

fn is_said(page: &RoomPage, live: &RoomLive) -> bool {
    let mut last = page.messages.iter().rev().take(20);
    last.any(|message| {
        message.author_id.as_deref() == Some(live.bot.as_str())
            && message.text.trim().ends_with(live.text.trim())
    })
}

impl RoomSaying {
    /// One entry for each Bot: what it said before, then what it says now.
    pub fn shown(&mut self, told: &[RoomLive], page: &RoomPage, now: Instant) -> Vec<RoomLive> {
        for old in std::mem::replace(&mut self.told, told.to_vec()) {
            let mut same = told.iter().filter(|new| new.bot == old.bot);
            if !old.text.is_empty() && !same.any(|new| new.text.starts_with(&old.text)) {
                self.held.push((old, now));
            }
        }
        self.held
            .retain(|(live, since)| now.duration_since(*since) < HOLD && !is_said(page, live));
        let mut shown: Vec<RoomLive> = Vec::new();
        let now_said = told.iter().filter(|live| live.text.is_empty() || !is_said(page, live));
        for live in self.held.iter().map(|(live, _)| live).chain(now_said) {
            match shown.iter_mut().find(|known| known.bot == live.bot) {
                Some(known) => {
                    if !live.text.is_empty() {
                        known.text = format!("{}\n\n{}", known.text, live.text);
                    }
                    known.tool.clone_from(&live.tool);
                }
                None => shown.push(live.clone()),
            }
        }
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn management_room_answers_are_made_whole_again() {
        let mut copies = RoomCopies::default();
        assert_eq!(copies.ask("a", json!({})), json!({}));
        copies.allow(true);
        assert_eq!(copies.ask("a", json!({})), json!({"have":""}));
        let whole = json!({"version":"1","messages":[{"id":"x","n":1},{"id":"y","n":1}],
            "room":{"lead":"l","live":[]},"more":true});
        copies.take("a", whole).unwrap();
        assert_eq!(copies.ask("a", json!({})), json!({"have":"1"}));
        assert_eq!(copies.ask("b", json!({})), json!({"have":""}));
        let answer = json!({"version":"2","base":"1","change":{"gone":["more"],"keys":{
            "messages":{"items":[{"id":"y","n":2},{"id":"z","n":1}],"order":["y","z"]},
            "room":{"keys":{"live":{"value":[1]}}}}}});
        let next = copies.take("a", answer).unwrap();
        assert_eq!(next["messages"], json!([{"id":"y","n":2},{"id":"z","n":1}]));
        assert_eq!(next["room"], json!({"lead":"l","live":[1]}));
        assert!(next.get("more").is_none());
        let same = copies.take("a", json!({"version":"2","base":"2"})).unwrap();
        assert!(Arc::ptr_eq(&next, &same));
        // Something that was never here cannot be changed.
        assert!(copies.take("a", json!({"version":"4","base":"3","change":{"keys":{}}})).is_none());
        assert_eq!(copies.ask("a", json!({})), json!({"have":""}));
        // An older Host sends all of it, without a version.
        let old = json!({"messages":[]});
        assert_eq!(*copies.take("a", old.clone()).unwrap(), old);
        assert_eq!(copies.version("a"), None);
    }

    #[test]
    fn management_words_stay_until_their_message_is_there() {
        let live = |text: &str, tool: &str| RoomLive {
            bot: "b".into(),
            name: "Scout".into(),
            text: text.into(),
            tool: tool.into(),
        };
        let page = |texts: &[&str]| {
            let messages = texts.iter().enumerate().map(|(n, text)| {
                json!({"sequence":n + 1,"id":format!("m{n}"),"author":"bot","authorId":"b","text":text})
            });
            let messages = messages.collect::<Vec<_>>();
            RoomPage::read(&json!({"assignments":[],"messages":messages})).unwrap()
        };
        let at = Instant::now();
        let mut saying = RoomSaying::default();
        let none = page(&[]);
        assert_eq!(saying.shown(&[live("I lo", "")], &none, at), [live("I lo", "")]);
        assert_eq!(saying.shown(&[live("I look", "")], &none, at), [live("I look", "")]);
        // A tool begins, and the Host has not stored the words yet.
        let tool = [live("", "Read")];
        assert_eq!(saying.shown(&tool, &none, at), [live("I look", "Read")]);
        assert_eq!(saying.shown(&[live("So", "")], &none, at), [live("I look\n\nSo", "")]);
        let first = page(&["I look"]);
        assert_eq!(saying.shown(&[live("So it is", "")], &first, at), [live("So it is", "")]);
        // The turn ends.
        assert_eq!(saying.shown(&[], &first, at), [live("So it is", "")]);
        assert!(saying.shown(&[], &page(&["I look", "So it is"]), at).is_empty());
        // Or its message was read before the Bot stopped speaking.
        let both = page(&["Done."]);
        assert!(saying.shown(&[live("Done.", "")], &both, at).is_empty());
        // A stopped answer leaves nothing behind for long.
        saying.shown(&[live("Never sto", "")], &none, at);
        assert_eq!(saying.shown(&[], &none, at).len(), 1);
        assert!(saying.shown(&[], &none, at + HOLD).is_empty());
    }
}
