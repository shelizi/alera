//! How far a message came and what can still be done with it. The Host says it
//! with codes. [`RoomOutbound::of`] is how an older Host is read, and what this
//! app knows of a message the Host does not have yet.
use super::{RoomMessage, TakenBack};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomOutbound {
    /// `held`, `arrivalUnknown`, `askingPeer`, or how far it was delivered.
    pub state: Option<String>,
    pub can_take_back: bool,
    pub can_retry: bool,
}

impl RoomOutbound {
    pub(super) fn read(value: &Value) -> Option<Self> {
        Some(Self {
            state: value["state"].as_str().map(str::to_owned),
            can_take_back: value["canTakeBack"].as_bool()?,
            can_retry: value["canRetry"].as_bool()?,
        })
    }

    pub(super) fn of(message: &RoomMessage) -> Self {
        let delivery = message.delivery.as_deref();
        let remote = message.project_id.starts_with("peer:");
        let further = remote
            && message
                .target
                .as_ref()
                .is_some_and(|target| !target.bot && target.id != message.id);
        let state = if message.held {
            Some("held")
        } else if remote && delivery == Some("uncertain") {
            Some(if further {
                "arrivalUnknown"
            } else {
                "askingPeer"
            })
        } else {
            delivery
        };
        let recalled = |each: Option<TakenBack>| each.is_some();
        let asked = recalled(message.taken_back)
            || message.targets.iter().any(|each| recalled(each.taken_back));
        let arrived = [
            "answering",
            "delivered",
            "answered",
            "interrupted",
            "uncertain",
        ];
        Self {
            state: state.map(str::to_owned),
            can_take_back: message.mine() && !remote && !asked && message.is_any(&arrived),
            can_retry: (message.is_any(&["failed"]) || further && message.is_any(&["uncertain"]))
                && (message.from.is_none() || message.target.is_some()),
        }
    }
}

#[cfg(test)]
#[path = "management_room_outbound_tests.rs"]
mod tests;
