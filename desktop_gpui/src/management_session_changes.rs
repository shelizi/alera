//! What the Host said about changed conversations, and when an idle chat is
//! asked about again. Panels look here by themselves, so a notice never
//! updates one view from inside another.
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// Finds what a lost notice left out.
pub const BACKUP_INTERVAL: Duration = Duration::from_secs(15);
/// How long a notice about another chat may wait, so a burst is one request.
pub const LIST_DELAY: Duration = Duration::from_millis(1800);
const MAX_SESSIONS: usize = 1024;

#[derive(Default)]
struct Journal {
    /// The relay process in use. What an older one still says is ignored.
    link: u64,
    heard: bool,
    bot_room_heard: bool,
    count: u64,
    bots: u64,
    rooms: u64,
    /// Up to here any conversation may have changed.
    everything: u64,
    sessions: HashMap<String, u64>,
}

impl Journal {
    fn note_everything(&mut self) {
        self.count += 1;
        self.everything = self.count;
        self.bots = self.count;
        self.rooms = self.count;
        self.sessions.clear();
    }

    fn note_bots_and_rooms(&mut self) {
        self.count += 1;
        self.bots = self.count;
        self.rooms = self.count;
    }

    fn note_rooms(&mut self) {
        self.count += 1;
        self.rooms = self.count;
    }

    fn note_session(&mut self, id: &str) {
        if self.sessions.len() >= MAX_SESSIONS && !self.sessions.contains_key(id) {
            self.note_everything();
            return;
        }
        self.count += 1;
        self.sessions.insert(id.to_owned(), self.count);
        self.bots = self.count;
    }
}

/// Shared by all panels of one relay. Each remembers how far it has read.
#[derive(Clone, Default)]
pub struct SessionChanges(Arc<Mutex<Journal>>);

/// What is new for one panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChangeNews {
    /// Changes of the Host arrive at the moment.
    pub heard: bool,
    /// The chat on screen, or any of them.
    pub chat: bool,
    /// Something in the list.
    pub list: bool,
}

impl SessionChanges {
    fn journal(&self) -> MutexGuard<'_, Journal> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn open_link(&self) -> u64 {
        let mut journal = self.journal();
        journal.link += 1;
        journal.heard = false;
        journal.bot_room_heard = false;
        journal.link
    }

    pub(crate) fn close_link(&self, link: u64) {
        let mut journal = self.journal();
        if journal.link == link {
            journal.heard = false;
            journal.bot_room_heard = false;
        }
    }

    /// Takes one event frame of the relay.
    pub(crate) fn note(&self, link: u64, frame: &Value) {
        let mut journal = self.journal();
        if journal.link != link {
            return;
        }
        match frame["event"].as_str() {
            Some("connectionState") => {
                // The Bot and room notices have their own flag; older bridges
                // still announce general conversation changes.
                journal.heard = frame["state"] == "connected" && frame["announcesChanges"] == true;
                journal.bot_room_heard = frame["state"] == "connected"
                    && frame["announcesBotAndRoomChanges"] == true;
                if journal.heard {
                    journal.note_everything();
                } else if journal.bot_room_heard {
                    journal.note_bots_and_rooms();
                }
            }
            Some("managementSessionChanged") => {
                match frame["payload"]["managementSessionId"].as_str() {
                    Some(id) if (1..=128).contains(&id.len()) => journal.note_session(id),
                    _ => journal.note_everything(),
                }
            }
            Some("managementBotsChanged") => journal.note_bots_and_rooms(),
            Some("roomsChanged") => journal.note_rooms(),
            _ => {}
        }
    }

    /// Take this before asking the Host. What it tells meanwhile stays new.
    pub fn count(&self) -> u64 {
        self.journal().count
    }

    /// The latest change to the Bot list or one of its conversations.
    pub fn bots(&self) -> u64 {
        self.journal().bots
    }

    /// The latest change to the group chat.
    pub fn rooms(&self) -> u64 {
        self.journal().rooms
    }

    /// Whether this relay has promised that Host changes arrive as events.
    pub fn hearing(&self) -> bool {
        self.journal().heard
    }

    /// Whether this bridge forwards Bot and group chat change notices.
    pub fn bot_room_hearing(&self) -> bool {
        self.journal().bot_room_heard
    }

    pub fn news(&self, selected: Option<&str>, chat_seen: u64, list_seen: u64) -> ChangeNews {
        let journal = self.journal();
        let own = selected
            .and_then(|id| journal.sessions.get(id))
            .is_some_and(|at| *at > chat_seen);
        ChangeNews {
            heard: journal.heard,
            chat: own || journal.everything > chat_seen,
            list: journal.count > list_seen,
        }
    }
}

/// When a panel asks about its chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatLook {
    /// At the pace without notices.
    Usual,
    Now,
    Wait,
}

/// `quiet` says that nothing is expected before the Host says so. The times
/// are since the list and the chat were read.
pub fn chat_look(quiet: bool, news: ChangeNews, list: Duration, chat: Duration) -> ChatLook {
    if !quiet || !news.heard {
        ChatLook::Usual
    } else if news.chat || news.list && list >= LIST_DELAY || chat >= BACKUP_INTERVAL {
        ChatLook::Now
    } else {
        ChatLook::Wait
    }
}

/// Keeps a stream of change notices from turning into back-to-back reads.
pub fn notice_refresh_due(changed: bool, since_last: Option<Duration>) -> bool {
    changed && since_last.is_none_or(|elapsed| elapsed >= LIST_DELAY)
}

/// Whether the Host promised to tell everything that can change here. The
/// chats of Classic, the phone and the browser use the same rule.
pub fn chat_is_quiet(selected: Option<&str>, sessions: &[Value], view: &Value) -> bool {
    let Some(id) = selected else {
        // Only the list is shown, for example beside the group chat.
        return sessions.iter().any(|row| row["changesAnnounced"] == true);
    };
    let live = &view["live"];
    view["changesAnnounced"] == true
        && view["record"]["id"].as_str() == Some(id)
        && !matches!(
            live["phase"].as_str(),
            Some("starting" | "queued" | "running" | "cancelling")
        )
        && !decisions_open(live)
}

/// A proposal ends by itself after a while, which nobody tells.
fn decisions_open(live: &Value) -> bool {
    live["pendingApprovals"].as_u64().unwrap_or(0) > 0
        || live["actions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|action| {
                matches!(
                    action["status"].as_str(),
                    Some("pendingApproval" | "applying" | "queued")
                )
            })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn connected() -> Value {
        json!({"event":"connectionState","state":"connected","announcesChanges":true,
            "announcesBotAndRoomChanges":true})
    }
    fn changed(id: &str) -> Value {
        json!({"event":"managementSessionChanged","payload":{"managementSessionId":id}})
    }
    fn listening() -> (SessionChanges, u64) {
        let changes = SessionChanges::default();
        let link = changes.open_link();
        changes.note(link, &connected());
        (changes, link)
    }

    #[test]
    fn a_notice_is_new_until_the_panel_asked_after_it() {
        let (changes, link) = listening();
        let seen = changes.count();
        let nothing = ChangeNews {
            heard: true,
            ..Default::default()
        };
        assert_eq!(changes.news(Some("a"), seen, seen), nothing);
        changes.note(link, &changed("a"));
        let news = changes.news(Some("a"), seen, seen);
        assert!(news.chat && news.list);
        // Another panel with another chat, also when nothing is chosen.
        for other in [Some("b"), None] {
            let news = changes.news(other, seen, seen);
            assert!(!news.chat && news.list);
        }
        // It changed again while the panel was asking.
        let asked = changes.count();
        changes.note(link, &changed("a"));
        assert!(changes.news(Some("a"), asked, asked).chat);
        let read = changes.count();
        assert_eq!(changes.news(Some("a"), read, read), nothing);
    }

    #[test]
    fn everything_may_have_changed_while_the_connection_was_gone() {
        let (changes, link) = listening();
        let seen = changes.count();
        changes.note(
            link,
            &json!({"event":"connectionState","state":"disconnected"}),
        );
        assert!(!changes.news(Some("a"), seen, seen).heard);
        assert!(!changes.bot_room_hearing());
        changes.note(link, &connected());
        let news = changes.news(Some("a"), seen, seen);
        assert!(news.heard && news.chat && news.list);
        assert!(changes.bot_room_hearing());
    }

    #[test]
    fn a_relay_that_ended_cannot_silence_the_next_one() {
        let (changes, old) = listening();
        let link = changes.open_link();
        assert!(!changes.news(None, 0, 0).heard);
        changes.note(link, &connected());
        let seen = changes.count();
        changes.close_link(old);
        changes.note(old, &changed("a"));
        assert!(changes.news(None, seen, seen).heard);
        assert_eq!(changes.count(), seen);
        changes.close_link(link);
        assert!(!changes.news(None, seen, seen).heard);
        assert!(!changes.bot_room_hearing());
    }

    #[test]
    fn an_older_relay_is_not_waited_for() {
        let changes = SessionChanges::default();
        let link = changes.open_link();
        changes.note(
            link,
            &json!({"event":"connectionState","state":"connected"}),
        );
        let news = changes.news(None, 0, 0);
        assert!(!news.heard);
        assert!(!changes.bot_room_hearing());
        assert_eq!((changes.bots(), changes.rooms()), (0, 0));
        assert_eq!(
            chat_look(true, news, Duration::ZERO, Duration::ZERO),
            ChatLook::Usual
        );
    }

    #[test]
    fn an_older_bridge_keeps_session_notices_without_claiming_bot_room_notices() {
        let changes = SessionChanges::default();
        let link = changes.open_link();
        changes.note(
            link,
            &json!({"event":"connectionState","state":"connected","announcesChanges":true}),
        );
        assert!(changes.hearing());
        assert!(!changes.bot_room_hearing());
        let rooms = changes.rooms();
        changes.note(link, &changed("conversation"));
        assert!(changes.bots() > 0);
        assert_eq!(changes.rooms(), rooms);
    }

    #[test]
    fn bot_and_room_notices_advance_their_refresh_marks() {
        let changes = SessionChanges::default();
        let link = changes.open_link();
        changes.note(link, &connected());
        assert!(changes.bot_room_hearing());
        let (bots, rooms) = (changes.bots(), changes.rooms());
        changes.note(link, &json!({"event":"managementBotsChanged","payload":{"revision":2}}));
        assert!(changes.bots() > bots && changes.rooms() > rooms);
        let (bots, rooms) = (changes.bots(), changes.rooms());
        changes.note(link, &json!({"event":"roomsChanged","payload":{"projectId":"p"}}));
        assert_eq!(changes.bots(), bots);
        assert!(changes.rooms() > rooms);
    }

    #[test]
    fn notice_refresh_waits_out_a_short_burst_and_keeps_pending_changes() {
        assert!(notice_refresh_due(true, None));
        assert!(!notice_refresh_due(false, None));
        assert!(!notice_refresh_due(true, Some(LIST_DELAY - Duration::from_millis(1))));
        assert!(notice_refresh_due(true, Some(LIST_DELAY)));
    }

    #[test]
    fn a_notice_during_a_read_stays_due_after_the_minimum_gap() {
        let (changes, link) = listening();
        let asked = (changes.bots(), changes.rooms());
        changes.note(link, &json!({"event":"managementBotsChanged"}));
        let pending = (changes.bots() != asked.0, changes.rooms() != asked.1);
        assert_eq!(pending, (true, true));
        assert!(!notice_refresh_due(pending.0, Some(LIST_DELAY - Duration::from_millis(1))));
        assert!(notice_refresh_due(pending.0, Some(LIST_DELAY)));
        assert!(!notice_refresh_due(pending.1, Some(LIST_DELAY - Duration::from_millis(1))));
        assert!(notice_refresh_due(pending.1, Some(LIST_DELAY)));
    }

    #[test]
    fn many_conversations_do_not_grow_the_journal_without_end() {
        let (changes, link) = listening();
        let seen = changes.count();
        for number in 0..=MAX_SESSIONS {
            changes.note(link, &changed(&number.to_string()));
        }
        assert!(changes.journal().sessions.len() <= MAX_SESSIONS);
        assert!(changes.news(Some("0"), seen, seen).chat);
    }

    #[test]
    fn an_idle_chat_waits_for_a_notice_or_the_backup() {
        let heard = ChangeNews {
            heard: true,
            ..Default::default()
        };
        let (short, long) = (Duration::from_millis(100), Duration::from_secs(5));
        let look = |news, list, chat| chat_look(true, news, list, chat);
        assert_eq!(look(heard, long, long), ChatLook::Wait);
        assert_eq!(look(heard, long, BACKUP_INTERVAL), ChatLook::Now);
        let own = ChangeNews {
            chat: true,
            list: true,
            ..heard
        };
        assert_eq!(look(own, short, short), ChatLook::Now);
        assert_eq!(chat_look(false, own, short, short), ChatLook::Usual);
        let other = ChangeNews {
            list: true,
            ..heard
        };
        assert_eq!(look(other, short, short), ChatLook::Wait);
        assert_eq!(look(other, LIST_DELAY, long), ChatLook::Now);
    }

    #[test]
    fn only_a_promise_of_the_host_makes_a_chat_quiet() {
        let view = json!({"record":{"id":"a"},"changesAnnounced":true,
            "live":{"phase":"ready","actions":[{"status":"applied"}]}});
        assert!(chat_is_quiet(Some("a"), &[], &view));
        assert!(!chat_is_quiet(Some("b"), &[], &view));
        for (path, value) in [
            ("/changesAnnounced", Value::Null),
            ("/live/phase", json!("running")),
            ("/live/phase", json!("starting")),
            ("/live/actions/0/status", json!("pendingApproval")),
            ("/live/actions/0/status", json!("applying")),
            ("/live/actions/0/status", json!("queued")),
        ] {
            let mut other = view.clone();
            *other.pointer_mut(path).unwrap() = value;
            assert!(!chat_is_quiet(Some("a"), &[], &other), "{path}");
        }
        assert!(!chat_is_quiet(None, &[], &Value::Null));
        assert!(!chat_is_quiet(None, &[json!({"record":{}})], &Value::Null));
        assert!(chat_is_quiet(
            None,
            &[json!({"changesAnnounced":true})],
            &Value::Null
        ));
    }
}
