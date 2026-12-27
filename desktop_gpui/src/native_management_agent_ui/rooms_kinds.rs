//! What an entry of the group chat is to the reader, which its look tells. The
//! Classic app has the same rule in `management_colors.dart`.
use super::*;
use alera_gpui_desktop::{
    management_bot_work::AssignmentState,
    management_rooms::{RoomAuthor, RoomMessage},
    visual_tokens::AGENT_WORKING,
};

const ANSWER: u32 = 0xA78BFA;
const REPORT: u32 = 0x2DD4BF;
const PROGRESS: u32 = 0x94A3B8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EntryKind {
    /// Written by the user.
    Mine,
    /// A Bot speaks to the user.
    Answer,
    /// What someone says while they still work. Not a result.
    Progress,
    /// What an Agent brought back at the end of a turn.
    Report,
    /// An Agent waits for the user.
    Waiting,
    /// The work of an Agent went wrong.
    Problem,
    /// Something in passing: a start, or a Bot that writes to an Agent.
    Passing,
}

impl EntryKind {
    pub fn of(message: &RoomMessage) -> Self {
        use AssignmentState as State;
        match (message.author, message.event) {
            (RoomAuthor::User, _) => Self::Mine,
            // Work stands still until the user or the next day changes it.
            _ if message.wakes.is_some() => Self::Waiting,
            // A question already has a card of its own.
            _ if message.question.is_some() => Self::Passing,
            (RoomAuthor::Bot, _) if message.target.is_none() => Self::Answer,
            (RoomAuthor::Worker, Some(State::Reported)) => Self::Report,
            (RoomAuthor::Worker, Some(State::NeedsInput)) => Self::Waiting,
            (RoomAuthor::Worker, Some(State::Failed | State::Lost | State::Uncertain)) => {
                Self::Problem
            }
            (RoomAuthor::Worker, None) => Self::Progress,
            _ => Self::Passing,
        }
    }

    pub fn tint(self) -> Option<u32> {
        Some(match self {
            Self::Mine => AGENT_WORKING,
            Self::Answer => ANSWER,
            Self::Report => REPORT,
            Self::Progress => PROGRESS,
            Self::Waiting => AGENT_WAITING,
            Self::Problem => AGENT_BLOCKED,
            Self::Passing => return None,
        })
    }

    /// The ground and the edge. Results of an Agent also have a thick edge at
    /// the left, so the kinds differ without their colors.
    pub fn decorate<T: Styled>(self, card: T, marked: bool) -> T {
        let Some(tint) = self.tint() else {
            return card;
        };
        let tint = gpui::Hsla::from(rgb(tint));
        let (ground, edge) = if marked { (0.24, 0.9) } else { (0.12, 0.32) };
        let card = card
            .bg(tint.opacity(ground))
            .border_1()
            .border_color(tint.opacity(edge));
        if matches!(self, Self::Mine | Self::Answer | Self::Progress) {
            card.rounded(px(14.))
        } else {
            card.rounded(px(6.)).border_l(px(4.))
        }
    }
}

#[cfg(test)]
#[test]
fn management_room_entries_are_told_apart_by_what_they_are() {
    let kind = |more: Value| {
        let mut message = json!({"sequence":1,"id":"m","text":"x"});
        for (key, value) in more.as_object().unwrap() {
            message[key] = value.clone();
        }
        EntryKind::of(&RoomMessage::read(&message).unwrap())
    };
    let to = json!({"kind":"assignment","id":"a","name":"Codex"});
    let asked = json!({"open":true,"items":[]});
    assert_eq!(kind(json!({"author":"user","target":to})), EntryKind::Mine);
    assert_eq!(kind(json!({"author":"bot"})), EntryKind::Answer);
    for passing in [
        json!({"author":"bot","target":to}),
        json!({"author":"bot","question":asked}),
        json!({"author":"worker","event":"running"}),
        json!({"author":"worker","event":"accepted"}),
    ] {
        assert_eq!(kind(passing.clone()), EntryKind::Passing, "{passing}");
    }
    for (event, expected) in [
        ("reported", EntryKind::Report),
        ("needsInput", EntryKind::Waiting),
        ("failed", EntryKind::Problem),
        ("lost", EntryKind::Problem),
        ("uncertain", EntryKind::Problem),
    ] {
        let found = kind(json!({"author":"worker","event":event}));
        assert_eq!(found, expected, "{event}");
        assert!(found.tint().is_some());
    }
    assert_eq!(EntryKind::Passing.tint(), None);
    assert_eq!(kind(json!({"author":"worker"})), EntryKind::Progress);
    let wakes = json!({"author":"bot","event":"wakes","wakes":{"used":180,"limit":200}});
    assert_eq!(kind(wakes), EntryKind::Waiting);
}
