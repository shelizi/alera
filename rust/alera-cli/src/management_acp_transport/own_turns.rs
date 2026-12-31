//! Turns that the program of a vendor begins by itself, for example because a
//! subagent in the background came back.
use super::{quota_exhausted, AcpError, AcpEvent, AcpSession};
use crate::management_native::{OWN_TURN, WITHDRAW};
use alera_core::management_acp::{is_management_config_update, Incoming};
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWrite};

/// Whether such a turn runs after these updates.
pub(super) fn began(updates: &[(String, Value)]) -> bool {
    let own = updates.iter().rev().map(|(_, update)| update);
    let mut own = own.filter(|update| update["sessionUpdate"] == OWN_TURN);
    own.find_map(|update| match update["state"].as_str()? {
        "began" => Some(true),
        "ended" => Some(false),
        _ => None,
    }) == Some(true)
}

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
                // It was meant for the message, which the program knows.
                self.cancelling = false;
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
            Some("began" | "ended") | None => None,
            Some(_) => Some(AcpEvent::AboutOwnTurns(update.clone())),
        })
    }

    /// What came together with the answer to another request. From the first
    /// word about such a turn on, it is handled like any other message.
    pub(super) fn set_aside(
        &mut self,
        session_id: String,
        updates: Vec<(String, Value)>,
    ) -> Vec<Value> {
        let updates = updates.into_iter().map(|(_, update)| update);
        let (mut now, mut since) = (Vec::new(), false);
        for update in updates {
            since |= self.native && update["sessionUpdate"] == OWN_TURN;
            if since && !is_management_config_update(&update) {
                let session_id = session_id.clone();
                self.missed
                    .push_back(Incoming::SessionUpdate { session_id, update });
            } else {
                now.push(update);
            }
        }
        now
    }
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> AcpSession<R, W> {
    /// Takes back the message at this place of those that wait. The program
    /// still answers it, once it would have been its turn.
    pub(crate) async fn withdraw(&mut self, at: usize) -> Result<(), AcpError> {
        let Some(id) = self.waiting.get(at).filter(|_| self.native && !self.failed) else {
            return Ok(());
        };
        let request = json!({"jsonrpc":"2.0","method":WITHDRAW,
            "params":{"sessionId":self.session_id,"requestId":id}});
        self.failed = true;
        self.wire.send(&request).await?;
        self.failed = false;
        Ok(())
    }
}
