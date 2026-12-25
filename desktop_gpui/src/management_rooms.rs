//! The group chat, as the Host reports it. A project only filters it.
use crate::management_bot_work::{Assignment, AssignmentState};
use serde_json::{json, Value};
use std::{collections::HashMap, ops::Range};

/// What the chat holds about one project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    pub project_id: String,
    pub name: String,
    pub unread: u64,
    pub read_sequence: i64,
    pub last_sequence: i64,
}

/// The chat as a whole, with everyone who can be written to in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomState {
    /// The Bot that gets the messages which name nobody.
    pub lead: Option<String>,
    pub unread: u64,
    pub read_sequence: i64,
    pub workers: Vec<Assignment>,
    /// Workers that take another instruction.
    pub reachable: Vec<String>,
    pub start: RoomStart,
}

impl RoomState {
    /// None from an older Host, which has a group for each project instead.
    pub fn read(value: &Value) -> Option<Self> {
        let room = value["room"].as_object().map(|_| &value["room"])?;
        let work = room["workers"].as_array()?;
        Some(Self {
            lead: known(room, "leadBotId"),
            unread: room["unread"].as_u64().unwrap_or(0),
            read_sequence: room["readSequence"].as_i64().unwrap_or(0),
            workers: work.iter().filter_map(Assignment::read).collect(),
            reachable: reachable(work),
            start: RoomStart::read(&room["start"]),
        })
    }
}

fn reachable(work: &[Value]) -> Vec<String> {
    work.iter()
        .filter(|item| item["canBeTold"] == true)
        .filter_map(|item| known(item, "id"))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoomAuthor {
    User,
    Bot,
    Worker,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomTarget {
    /// Otherwise the ID is the one of an assignment.
    pub bot: bool,
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomMessage {
    pub sequence: i64,
    pub id: String,
    /// What it is about, or empty when it is no project.
    pub project_id: String,
    pub author: RoomAuthor,
    pub author_id: Option<String>,
    pub author_name: String,
    pub text: String,
    pub reply_to: Option<String>,
    /// What happened to a worker. It may be in another state by now.
    pub event: Option<AssignmentState>,
    pub assignment_id: Option<String>,
    pub target: Option<RoomTarget>,
    pub delivery: Option<String>,
    pub problem: Option<String>,
    pub created_at: Option<String>,
    /// Who wrote the message it answers, and how that begins.
    pub quote: Option<(String, String)>,
}

fn known(value: &Value, key: &str) -> Option<String> {
    let text = value[key].as_str().filter(|text| !text.is_empty());
    text.map(str::to_owned)
}

impl RoomMessage {
    fn read(value: &Value) -> Option<Self> {
        let target = &value["target"];
        Some(Self {
            sequence: value["sequence"].as_i64()?,
            id: known(value, "id")?,
            project_id: known(value, "projectId").unwrap_or_default(),
            author: match value["author"].as_str()? {
                "user" => RoomAuthor::User,
                "bot" => RoomAuthor::Bot,
                "worker" => RoomAuthor::Worker,
                _ => return None,
            },
            author_id: known(value, "authorId"),
            author_name: known(value, "authorName").unwrap_or_default(),
            text: known(value, "text").unwrap_or_default(),
            reply_to: known(value, "replyTo"),
            event: value["event"]
                .is_string()
                .then(|| AssignmentState::read(&value["event"])),
            assignment_id: known(value, "assignmentId"),
            target: known(target, "id").map(|id| RoomTarget {
                bot: target["kind"] == "bot",
                id,
                name: known(target, "name").unwrap_or_default(),
            }),
            delivery: known(value, "delivery"),
            problem: known(value, "problem"),
            created_at: known(value, "createdAt"),
            quote: known(&value["quote"], "text").map(|text| {
                (
                    known(&value["quote"], "authorName").unwrap_or_default(),
                    text,
                )
            }),
        })
    }

    pub fn delivery_label(&self) -> Option<&'static str> {
        Some(match self.delivery.as_deref()? {
            "answered" => return None,
            "queued" => "Queued",
            "sending" => "Sending…",
            "answering" => "Working",
            "delivered" => "Delivered",
            "failed" => "Not Sent",
            "interrupted" => "Not Finished",
            "cancelled" => "Cancelled",
            _ => "State Unknown",
        })
    }

    pub fn event_label(&self) -> Option<&'static str> {
        self.event.map(|state| match state {
            AssignmentState::Running => "Started Working",
            state => state.label(),
        })
    }

    /// Who an answer to this message goes to.
    pub fn answer_target(&self) -> Option<RoomTarget> {
        Some(RoomTarget {
            bot: self.author == RoomAuthor::Bot,
            id: self.author_id.clone()?,
            name: self.author_name.clone(),
        })
    }
}

pub fn read_rooms(value: &Value) -> Option<Vec<Room>> {
    let rooms = value["rooms"].as_array()?;
    let mut rooms = rooms
        .iter()
        .filter_map(|room| {
            Some(Room {
                project_id: known(room, "projectId")?,
                name: known(room, "name").unwrap_or_default(),
                unread: room["unread"].as_u64().unwrap_or(0),
                read_sequence: room["readSequence"].as_i64().unwrap_or(0),
                last_sequence: room["lastMessage"]["sequence"].as_i64().unwrap_or(0),
            })
        })
        .collect::<Vec<_>>();
    // Busiest first. Rooms without messages keep the order of the projects.
    rooms.sort_by_key(|room| std::cmp::Reverse(room.last_sequence));
    Some(rooms)
}

/// Agents that can start, and where. An older Host offers none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomStart {
    /// ID and name of the Agent profiles.
    pub agents: Vec<(String, String)>,
    pub worktrees: Vec<StartWorktree>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartWorktree {
    pub id: String,
    pub name: String,
    pub project_id: String,
    /// Another worker is there.
    pub busy: bool,
}

impl RoomStart {
    fn read(value: &Value) -> Self {
        let items = |key: &str| value[key].as_array().into_iter().flatten();
        Self {
            agents: items("agents")
                .filter_map(|item| Some((known(item, "id")?, known(item, "name")?)))
                .collect(),
            worktrees: items("workspaces")
                .filter_map(|item| {
                    Some(StartWorktree {
                        id: known(item, "id")?,
                        name: known(item, "name")?,
                        project_id: known(item, "projectId").unwrap_or_default(),
                        busy: item["busy"] == true,
                    })
                })
                .collect(),
        }
    }

    pub fn free(&self, id: &str) -> Option<&StartWorktree> {
        let mut free = self.worktrees.iter().filter(|item| !item.busy);
        free.find(|item| item.id == id)
    }

    /// More than one free worktree is a decision, unless the chat is already
    /// filtered. An empty project is all of them.
    pub fn only_choice(&self, project: &str, filter: Option<&str>) -> Option<String> {
        if let Some(chosen) = filter.and_then(|id| self.free(id)) {
            return Some(chosen.id.clone());
        }
        let mut free = self
            .worktrees
            .iter()
            .filter(|item| !item.busy && (project.is_empty() || item.project_id == project));
        let first = free.next()?;
        free.next().is_none().then(|| first.id.clone())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomPage {
    /// Oldest first.
    pub messages: Vec<RoomMessage>,
    pub has_more: bool,
    pub workers: HashMap<String, Assignment>,
    /// Workers that take another instruction.
    pub reachable: Vec<String>,
    /// The chat in which a Bot answers, by project and Bot. Only an older
    /// Host has more than one of a Bot.
    pub chats: HashMap<(String, String), String>,
}

impl RoomPage {
    pub fn read(value: &Value) -> Option<Self> {
        let work = value["assignments"].as_array()?;
        let chats = value["chats"].as_array();
        Some(Self {
            messages: value["messages"]
                .as_array()?
                .iter()
                .filter_map(RoomMessage::read)
                .collect(),
            has_more: value["hasMore"] == true,
            workers: work
                .iter()
                .filter_map(Assignment::read)
                .map(|item| (item.id.clone(), item))
                .collect(),
            reachable: reachable(work),
            chats: chats
                .into_iter()
                .flatten()
                .filter_map(|chat| {
                    let project = known(chat, "projectId").unwrap_or_default();
                    let place = (project, known(chat, "botId")?);
                    Some((place, known(chat, "chatId")?))
                })
                .collect(),
        })
    }

    /// Takes the newest page and keeps the older messages already loaded.
    pub fn renew(&mut self, newest: Self) {
        let first = newest.messages.first().map(|message| message.sequence);
        self.messages
            .retain(|message| first.is_some_and(|first| message.sequence < first));
        if self.messages.is_empty() {
            self.has_more = newest.has_more;
        }
        self.messages.extend(newest.messages);
        self.workers.extend(newest.workers);
        self.reachable = newest.reachable;
        self.chats = newest.chats;
    }

    pub fn add_older(&mut self, older: Self) {
        self.has_more = older.has_more;
        self.messages.splice(0..0, older.messages);
        for (id, worker) in older.workers {
            self.workers.entry(id).or_insert(worker);
        }
    }

    pub fn chat_of(&self, project: &str, bot: &str) -> Option<&String> {
        let place = (project.to_owned(), bot.to_owned());
        self.chats.get(&place).or_else(|| {
            let mut chats = self.chats.iter();
            chats.find(|((_, id), _)| id == bot).map(|(_, chat)| chat)
        })
    }

    pub fn message(&self, id: &str) -> Option<&RoomMessage> {
        self.messages.iter().find(|message| message.id == id)
    }

    /// Only the last entry of a worker offers what can be done with it now.
    pub fn is_newest_of_worker(&self, message: &RoomMessage) -> bool {
        message.assignment_id.is_some()
            && self
                .messages
                .iter()
                .rev()
                .find(|other| other.assignment_id == message.assignment_id)
                .is_some_and(|newest| newest.id == message.id)
    }

    /// Worktrees of the workers in the project.
    pub fn worktrees(&self, project: &str) -> Vec<(String, String)> {
        let mut found = self
            .workers
            .values()
            .filter(|item| item.project_id == project)
            .map(|item| (item.workspace_name.clone(), item.workspace_id.clone()))
            .collect::<Vec<_>>();
        found.sort();
        found.dedup();
        found.into_iter().map(|(name, id)| (id, name)).collect()
    }
}

/// The part of a list that differs: what goes and how many come in its place.
pub fn changed_rows(before: &[u64], after: &[u64]) -> (Range<usize>, usize) {
    let same = |(a, b): &(&u64, &u64)| a == b;
    let start = before.iter().zip(after).take_while(same).count();
    let (before, after) = (&before[start..], &after[start..]);
    let end = before
        .iter()
        .rev()
        .zip(after.iter().rev())
        .take_while(same)
        .count();
    (start..start + before.len() - end, after.len() - end)
}

/// A message whose request failed keeps its ID, so sending it again cannot
/// store it twice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomDraft {
    pub id: String,
    pub project_id: String,
    pub workspace_id: Option<String>,
    pub text: String,
    pub reply_to: Option<String>,
    pub target: Option<RoomTarget>,
    /// The target is an Agent profile that starts in this worktree.
    pub start_in: Option<String>,
}

impl RoomDraft {
    pub fn repeats(mut self, unsent: Option<&Self>) -> Self {
        if let Some(unsent) = unsent {
            let id = std::mem::replace(&mut self.id, unsent.id.clone());
            if self != *unsent {
                self.id = id;
            }
        }
        self
    }

    pub fn method(&self) -> &'static str {
        match self.start_in {
            Some(_) => "startRoomWorker",
            None => "postRoomMessage",
        }
    }

    pub fn request(&self) -> Value {
        if let (Some(worktree), Some(agent)) = (&self.start_in, &self.target) {
            return json!({"messageId":self.id,"projectId":self.project_id,"text":self.text,
                "workspaceId":worktree,"profileId":agent.id});
        }
        let mut request = json!({"messageId":self.id,"projectId":self.project_id,"text":self.text});
        if let Some(workspace) = &self.workspace_id {
            request["workspaceId"] = json!(workspace);
        }
        if let Some(reply) = &self.reply_to {
            request["replyTo"] = json!(reply);
        }
        if let Some(target) = &self.target {
            let kind = if target.bot { "bot" } else { "assignment" };
            request["target"] = json!({"kind":kind,"id":target.id});
        }
        request
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(sequences: std::ops::RangeInclusive<i64>, more: bool) -> RoomPage {
        let messages = sequences
            .map(|n| {
                json!({"sequence":n,"id":format!("m{n}"),"projectId":"p","author":"worker",
                    "authorName":"Codex","text":"x","event":"reported","assignmentId":"a"})
            })
            .collect::<Vec<_>>();
        RoomPage::read(&json!({"messages":messages,"hasMore":more,
            "assignments":[{"id":"a","state":"reported","projectId":"p","workspaceId":"w","workspaceName":"main",
                "canBeTold":true}],
            "chats":[{"projectId":"p","botId":"b","chatId":"c"}]}))
        .unwrap()
    }

    #[test]
    fn management_rooms_keep_older_messages_when_the_newest_are_read_again() {
        let mut shown = page(11..=20, true);
        shown.add_older(page(1..=10, false));
        shown.renew(page(13..=22, true));
        let sequences: Vec<_> = shown.messages.iter().map(|m| m.sequence).collect();
        assert_eq!(sequences, (1..=22).collect::<Vec<_>>());
        assert!(!shown.has_more);
        let newest = |n| shown.is_newest_of_worker(shown.message(n).unwrap());
        assert!(newest("m22") && !newest("m21"));
        assert_eq!(shown.worktrees("p"), [("w".into(), "main".into())]);
        assert!(shown.worktrees("q").is_empty());
        assert_eq!(shown.chat_of("", "b").map(String::as_str), Some("c"));
        assert_eq!(shown.reachable, ["a"]);
    }

    #[test]
    fn management_rooms_lay_out_only_what_changed() {
        assert_eq!(changed_rows(&[1, 2, 3], &[1, 2, 3]), (3..3, 0));
        assert_eq!(changed_rows(&[1, 2], &[1, 2, 3]), (2..2, 1));
        assert_eq!(changed_rows(&[3, 4], &[1, 2, 3, 4]), (0..0, 2));
        assert_eq!(changed_rows(&[1, 2, 3], &[1, 9, 3]), (1..2, 1));
        assert_eq!(changed_rows(&[1, 1], &[1]), (1..2, 0));
        assert_eq!(changed_rows(&[], &[1]), (0..0, 1));
    }

    #[test]
    fn management_rooms_repeat_only_the_same_message() {
        let draft = |id: &str, text: &str| RoomDraft {
            id: id.into(),
            project_id: "p".into(),
            workspace_id: None,
            text: text.into(),
            reply_to: None,
            target: Some(RoomTarget {
                bot: false,
                id: "a".into(),
                name: "Codex".into(),
            }),
            start_in: None,
        };
        let unsent = draft("1", "Go");
        assert_eq!(draft("2", "Go").repeats(Some(&unsent)).id, "1");
        assert_eq!(draft("2", "Stop").repeats(Some(&unsent)).id, "2");
        assert_eq!(
            unsent.request(),
            json!({"messageId":"1","projectId":"p","text":"Go",
                "target":{"kind":"assignment","id":"a"}})
        );
        let start = RoomDraft {
            start_in: Some("w".into()),
            ..draft("2", "Go")
        };
        assert_eq!(start.clone().repeats(Some(&unsent)).id, "2");
        assert_eq!(start.method(), "startRoomWorker");
        assert_eq!(
            start.request(),
            json!({"messageId":"2","projectId":"p","text":"Go","workspaceId":"w","profileId":"a"})
        );
    }

    #[test]
    fn management_rooms_choose_a_worktree_only_when_one_is_free() {
        let start = |busy: bool| {
            RoomStart::read(&json!({"agents":[{"id":"c","name":"Codex"}],
                "workspaces":[{"id":"a","name":"main","projectId":"p","busy":busy},
                    {"id":"b","name":"fix","projectId":"q","busy":false}]}))
        };
        assert_eq!(start(true).only_choice("", None).as_deref(), Some("b"));
        assert_eq!(start(true).only_choice("", Some("a")).as_deref(), Some("b"));
        assert_eq!(start(false).only_choice("", None), None);
        assert_eq!(start(false).only_choice("q", None).as_deref(), Some("b"));
        assert_eq!(
            start(false).only_choice("", Some("a")).as_deref(),
            Some("a")
        );
        assert_eq!(RoomStart::read(&Value::Null), RoomStart::default());
    }
}
