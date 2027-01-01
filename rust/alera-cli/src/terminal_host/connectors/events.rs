//! What of a work is worth telling, read from what is stored about it, and the
//! only words that are ever sent.

use alera_core::runtime::{BotAssignmentState, ExternalMessage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Wake,
    Claimed,
    Question,
    Reported,
    Accepted,
}

impl Kind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Wake => "wake",
            Self::Claimed => "claimed",
            Self::Question => "question",
            Self::Reported => "reported",
            Self::Accepted => "accepted",
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        [
            Self::Wake,
            Self::Claimed,
            Self::Question,
            Self::Reported,
            Self::Accepted,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Event {
    pub(crate) kind: Kind,
    pub(crate) attempt: i64,
    /// False once what it would say has passed.
    pub(crate) wanted: bool,
}

/// The same attempt stands for the same happening every time this is read, so
/// storing it once is what keeps a message from being sent twice.
pub(crate) fn events(
    state: BotAssignmentState,
    claimed: bool,
    messages: &[ExternalMessage],
) -> Vec<Event> {
    use BotAssignmentState as State;
    let count = |kind: &str| {
        messages
            .iter()
            .filter(|message| message.author == "agent" && message.kind == kind)
            .count() as i64
    };
    let from_here = messages.iter().filter(|message| message.author != "agent");
    let wake_attempt = 1 + from_here.clone().count() as i64;
    let open = matches!(
        state,
        State::Preparing | State::Running | State::NeedsInput | State::Reported
    );
    let waiting = if wake_attempt == 1 {
        state == State::Preparing
    } else {
        from_here.clone().any(|message| !message.read)
    };
    let mut events = vec![Event {
        kind: Kind::Wake,
        attempt: wake_attempt,
        wanted: open && waiting,
    }];
    let mut happened = |kind: Kind, attempt: i64| {
        if attempt > 0 {
            events.push(Event {
                kind,
                attempt,
                wanted: true,
            });
        }
    };
    happened(Kind::Claimed, i64::from(claimed));
    happened(Kind::Question, count("question"));
    happened(Kind::Reported, count("report"));
    happened(Kind::Accepted, i64::from(state == State::Accepted));
    events
}

/// The words that wake the Agent. Without a member they are the ones the user
/// copies and sends by hand.
pub(crate) fn wake_words(
    number: i64,
    claimed: bool,
    use_subagents: bool,
    member: Option<&str>,
) -> String {
    let words = match (claimed, use_subagents) {
        (true, _) => format!("【接續】工作 #{number}"),
        (false, true) => format!("【開新 agent】去領工作 #{number}"),
        (false, false) => format!("去領工作 #{number}"),
    };
    match member {
        Some(member) => format!("<@{member}> {words}"),
        None => words,
    }
}

pub(crate) fn notice_words(kind: Kind, number: i64, failed: bool) -> Option<String> {
    Some(match kind {
        Kind::Wake => return None,
        Kind::Claimed => format!("工作 #{number} 已領取"),
        Kind::Question => format!("工作 #{number} 需要回答，請到 Alera 查看"),
        Kind::Reported if failed => format!("工作 #{number} 回報失敗，請到 Alera 查看"),
        Kind::Reported => format!("工作 #{number} 已回報，組長檢查中"),
        Kind::Accepted => format!("工作 #{number} 已驗收"),
    })
}
