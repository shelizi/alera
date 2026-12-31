//! Turns that the program of a vendor begins by itself, for example because a
//! subagent in the background came back.
use super::{quota_exhausted, AcpEvent, AcpSession};
use crate::management_native::OWN_TURN;
use serde_json::Value;

impl<R, W> AcpSession<R, W> {
    /// Whether the program works, on a message or on a turn of its own.
    pub(super) fn works(&self) -> bool {
        self.prompt_id.is_some() || self.own
    }

    /// None when the update says something else.
    pub(super) fn own_turn(&mut self, update: &Value) -> Option<Option<AcpEvent>> {
        // An adapter has no such turns, so it cannot claim one either.
        if !self.native || update["sessionUpdate"] != OWN_TURN {
            return None;
        }
        Some(match update["state"].as_str() {
            Some("began") if !self.own => {
                self.own = true;
                if let Some(unread) = self.prompt_id.take() {
                    self.waiting.push_front(unread);
                }
                Some(AcpEvent::OwnTurn)
            }
            Some("ended") if self.own => {
                self.own = false;
                self.cancelling = false;
                self.pending_permissions.clear();
                self.prompt_id = self.waiting.pop_front();
                Some(match update["stopReason"].as_str() {
                    Some(reason) => AcpEvent::PromptFinished {
                        stop_reason: reason.to_owned(),
                    },
                    None => AcpEvent::PromptRejected {
                        code: update["error"]["code"].as_i64().unwrap_or(-32603),
                        quota_exhausted: quota_exhausted(&update["error"]),
                    },
                })
            }
            Some("ended") if self.prompt_id.is_some() => Some(AcpEvent::WasOwnTurn),
            _ => None,
        })
    }
}
