//! Commands of an Agent in the group chat. The program of the Agent runs one
//! only when it comes first in a turn, so it is passed on without a word before
//! it and never joins a running turn.
use super::room_requests::{parse, stored};
use super::ServerActor;
use crate::terminal_host::host_error::HostResult;
use alera_core::runtime::RoomMessage;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

/// An Agent names its commands shortly after it is ready, if it has any.
const NAMES_THEM_WITHIN: Duration = Duration::from_secs(5);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OfBot {
    bot_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Meaning {
    Words,
    Command,
    /// The Agent did not name its commands yet.
    Unknown,
}

fn meaning(text: &str, commands: Option<&[Value]>) -> Meaning {
    let Some(rest) = text.strip_prefix('/') else {
        return Meaning::Words;
    };
    let name = rest.split_whitespace().next().unwrap_or_default();
    if name.is_empty() || !rest.starts_with(name) {
        return Meaning::Words;
    }
    match commands {
        None => Meaning::Unknown,
        Some(all) if all.iter().any(|item| item["name"] == name) => Meaning::Command,
        Some(_) => Meaning::Words,
    }
}

impl ServerActor {
    pub(super) async fn room_commands(&self, payload: &Value) -> HostResult<Value> {
        let request: OfBot = parse(payload)?;
        let chat = self.chat_of_room_bot(&request.bot_id).await?;
        let commands = chat.and_then(|chat| self.management_agent.commands(&chat));
        Ok(json!({"commands":commands.unwrap_or_default()}))
    }

    /// Ends what the Agent of the Bot does for the group chat, never a turn the
    /// user began in that chat itself. Messages that wait stay.
    pub(super) async fn stop_room_answer(&self, payload: &Value) -> HostResult<Value> {
        let request: OfBot = parse(payload)?;
        let chat = self.chat_of_room_bot(&request.bot_id).await?;
        let stopped = chat.is_some_and(|chat| self.management_agent.stop_answer(&chat));
        if stopped {
            self.look_at_rooms();
        }
        Ok(json!({"stopped":stopped}))
    }

    /// Where the Bot answers the group chat, if it ever did.
    pub(super) async fn chat_of_room_bot(&self, bot: &str) -> HostResult<Option<String>> {
        let chats = self.runtime_store.room_chats().await.map_err(stored)?;
        Ok(chats
            .into_iter()
            .find(|chat| chat.project_id.is_none() && chat.bot_id == bot)
            .map(|chat| chat.chat_id))
    }

    /// Asked when the Agent is there, because only then its commands are known.
    pub(super) fn meaning_of(&mut self, message: &RoomMessage, chat: &str) -> Meaning {
        let commands = self.management_agent.commands(chat);
        let found = meaning(&message.text, commands.as_deref());
        if found != Meaning::Unknown {
            self.rooms.unnamed.remove(chat);
            return found;
        }
        let now = tokio::time::Instant::now();
        let since = *self.rooms.unnamed.entry(chat.to_owned()).or_insert(now);
        if now.duration_since(since) < NAMES_THEM_WITHIN {
            Meaning::Unknown
        } else {
            Meaning::Words
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exact_name_at_the_start_is_a_command() {
        let known = [json!({"name":"compact"}), json!({"name":"$release"})];
        let of = |text| meaning(text, Some(&known));
        for text in ["/compact", "/compact keep the plan", "/$release\nnow"] {
            assert_eq!(of(text), Meaning::Command, "{text}");
        }
        for text in [
            "/compacted",
            "/Compact",
            "/ compact",
            "/",
            "compact",
            "//compact",
            "/etc/hosts",
        ] {
            assert_eq!(of(text), Meaning::Words, "{text}");
        }
        assert_eq!(meaning("/compact", None), Meaning::Unknown);
        assert_eq!(meaning("Hello", None), Meaning::Words);
    }
}

#[cfg(test)]
#[path = "room_commands_tests.rs"]
mod room_commands_tests;
