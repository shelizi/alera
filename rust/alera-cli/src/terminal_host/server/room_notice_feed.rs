//! Tells a phone that the group chat has something for its user. The phone
//! asks for what came after the last one it knows, so nothing is lost while it
//! was away and nothing is told twice.
use super::{ClientKind, ClientState, ServerActor, ServerCommand};
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::event;
use serde::Deserialize;
use serde_json::{json, Value};

const MAX_NOTICES: i64 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NoticeFollower {
    /// An app that nobody looks at hears nothing else, which saves its battery.
    only: bool,
    told: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    after: Option<i64>,
    #[serde(default)]
    only: bool,
}

impl ClientState {
    pub(super) fn hears_only_notices(&self) -> bool {
        self.follows_notices.is_some_and(|follower| follower.only)
    }
}

impl ServerActor {
    pub(super) fn look_for_notices(&self) {
        if self
            .clients
            .values()
            .any(|client| client.follows_notices.is_some())
        {
            let _ = self.inbox.send(ServerCommand::RoomNoticesLook);
        }
    }

    pub(super) async fn tell_notice_followers(&mut self) {
        let latest = match self.runtime_store.latest_room_notice().await {
            Ok(latest) => latest,
            Err(error) => {
                tracing::warn!("phones were not told about the group chat: {error}");
                return;
            }
        };
        let mut news = Vec::new();
        for (id, client) in &mut self.clients {
            if !client.authenticated || client.kind != ClientKind::Mobile {
                continue;
            }
            if let Some(follower) = &mut client.follows_notices {
                if follower.told < latest {
                    follower.told = latest;
                    news.push(*id);
                }
            }
        }
        if !news.is_empty() {
            // Only the number. What happened is asked for, and allowed again.
            self.broadcast(&news, event("roomNoticesChanged", json!({"latest":latest})));
        }
    }

    pub(super) async fn room_notices_for(
        &mut self,
        client_id: u64,
        payload: &Value,
    ) -> HostResult<Value> {
        let request: Request = serde_json::from_value(payload.clone())
            .ok()
            .filter(|request: &Request| request.after.is_none_or(|after| after >= 0))
            .ok_or_else(|| HostError::format("Invalid room notice request."))?;
        let notices = self
            .runtime_store
            .room_notices(request.after, MAX_NOTICES)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        if let Some(client) = self.clients.get_mut(&client_id) {
            client.follows_notices = Some(NoticeFollower {
                only: request.only,
                told: notices.latest,
            });
        }
        Ok(json!(notices))
    }
}

#[cfg(test)]
#[path = "room_notice_feed_tests.rs"]
mod room_notice_feed_tests;
