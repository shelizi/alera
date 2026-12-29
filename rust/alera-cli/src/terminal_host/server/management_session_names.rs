//! The main chat of a Bot has no name and no pin of its own: they are those of
//! the Bot, whichever of the two an app changes. Every list says which Bot a chat
//! belongs to.
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use serde_json::{json, Value};

impl ServerActor {
    /// Adds the Bot to an answer that holds conversations.
    pub(super) async fn name_bot_chats(&self, answer: &mut Value) -> HostResult<()> {
        let rows: Vec<&mut Value> = if answer["items"].is_array() {
            let items = answer["items"].as_array_mut();
            items.into_iter().flatten().collect()
        } else {
            vec![answer]
        };
        let mut rows = rows.into_iter().filter(|row| row["record"].is_object());
        let Some(first) = rows.next() else {
            return Ok(());
        };
        let all = self.bots().await?;
        let state = self.runtime_store.room_state().await;
        let lead = state.ok().and_then(|state| state.lead_bot_id);
        for row in std::iter::once(first).chain(rows) {
            let id = row["record"]["id"].as_str().unwrap_or_default();
            let Some(bot) = all.owner(id) else {
                // Only Bots get messages while they work.
                if let Some(live) = row["live"].as_object_mut() {
                    live.remove("takesMore");
                    live.remove("takesProject");
                }
                continue;
            };
            let home = bot.home() == Some(id);
            row["bot"] = json!({"id":bot.id,"name":bot.name,"home":home,
                "lead":lead.as_ref() == Some(&bot.id)});
            if home {
                row["record"]["title"] = json!(bot.name);
                row["record"]["pinned"] = json!(bot.pinned);
            }
        }
        if let Some(items) = answer["items"].as_array_mut() {
            items.sort_by_key(|row| row["record"]["pinned"] != true);
        }
        Ok(())
    }

    /// Whether this changes a Bot. A chat may have a longer name than it.
    pub(super) async fn check_bot_chat(
        &self,
        id: &str,
        title: &str,
        pinned: bool,
    ) -> HostResult<bool> {
        let all = self.bots().await?;
        let title = title.trim();
        let bot = all.owner(id).filter(|bot| bot.home() == Some(id));
        let changes = bot.is_some_and(|bot| (bot.name.as_str(), bot.pinned) != (title, pinned));
        if changes && title.encode_utf16().count() > alera_core::runtime::MAX_BOT_NAME {
            return Err(HostError::format("The name of a Bot is too long."));
        }
        Ok(changes)
    }

    pub(super) async fn change_bot_of(
        &mut self,
        chat: &str,
        title: &str,
        pinned: bool,
    ) -> HostResult<()> {
        let (chat, title) = (chat.to_owned(), title.trim().to_owned());
        let saved = self
            .edit_bots(None, |all| {
                let bot = all.bots.iter_mut().find(|bot| bot.home() == Some(&chat));
                if let Some(bot) = bot {
                    bot.name = title;
                    bot.pinned = pinned;
                }
                Ok(())
            })
            .await?;
        if let Some(bot) = saved.owner(&chat) {
            self.instruct_chats(bot).await;
        }
        self.follow_lead_change();
        Ok(())
    }
}

#[cfg(test)]
#[path = "management_session_names_tests.rs"]
mod tests;
