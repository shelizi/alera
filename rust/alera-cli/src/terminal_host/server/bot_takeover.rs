//! Takes over the Bots that went on while the Host was replaced.
use super::{ServerActor, ServerCommand};
use crate::bot_worker::{self, WorkerRecord};
use crate::management_agent::keeping::{survivor, Heard};
use crate::management_bot_instructions::conversation_folder;
use alera_core::runtime::{BotWake, RoomChat, RoomDelivery, RoomDeliveryEvent};
use anyhow::Result;
use std::collections::{HashMap, HashSet};

impl ServerActor {
    /// What each of them got from the last Host, by its conversation.
    pub(super) async fn take_over_bots(&mut self) -> HashMap<String, Heard> {
        let mut heard = HashMap::new();
        let runtime = self.runtime_dir.clone();
        let found = tokio::task::spawn_blocking(move || bot_worker::surviving(&runtime)).await;
        for worker in found.unwrap_or_default() {
            let session = worker.session_id.clone();
            match self.take_over_bot(&worker).await {
                Ok(Some(got)) => {
                    tracing::info!(session, "a Bot went on while the Host was replaced");
                    heard.insert(session, got);
                }
                Ok(None) => tracing::warn!(session, "a Bot could not go on and was closed"),
                Err(error) => {
                    tracing::warn!(session, "a Bot could not be reached and is ended: {error}");
                    // Left alone it would share its conversation with the next.
                    let runtime = self.runtime_dir.clone();
                    let ended = tokio::task::spawn_blocking(move || {
                        bot_worker::end_worker(&runtime, &session)
                    });
                    let _ = ended.await;
                }
            }
        }
        // Whatever stays open here is settled as unknown afterwards.
        if let Err(error) = self.settle_heard_room_messages(&heard).await {
            tracing::warn!("messages of the group chat were not compared: {error}");
        }
        if let Err(error) = self.settle_heard_wakes(&heard).await {
            tracing::warn!("notices to Bots were not compared: {error}");
        }
        heard
    }

    /// Messages the last Host was just sending, or thought it had sent.
    pub(super) async fn settle_heard_room_messages(
        &self,
        heard: &HashMap<String, Heard>,
    ) -> Result<()> {
        use RoomDelivery::{Answering, Sending};
        let store = &self.runtime_store;
        let chats = store.room_chats().await?;
        for message in store.open_room_messages().await? {
            let from = match message.delivery {
                Some(from @ (Sending | Answering)) => from,
                _ => continue,
            };
            let Some(chat) = message.chat_id.as_ref() else {
                continue;
            };
            let Some(got) = heard.get(chat) else {
                continue;
            };
            // It ends as stopped, and is neither sent again nor waited for.
            if got.stopped.contains(&message.id) {
                let change = RoomDeliveryEvent::HeardStopped.change().seen(from);
                self.settle_room_message(&message, change.problem(None))
                    .await?;
                continue;
            }
            let arrived = !got.unsent.contains(&message.id)
                && (got.messages.contains(&message.id)
                    || match chats.iter().find(|known| known.chat_id == *chat) {
                        Some(chat) => self.saved_messages(chat).await?.contains(&message.id),
                        // Another chat took its place, and nothing reads this one.
                        None => continue,
                    });
            let change = match arrived {
                true if from == Answering => continue,
                true => RoomDeliveryEvent::BotTook.change(),
                false => RoomDeliveryEvent::HeardUnsent.change().seen(from),
            };
            let change = change.problem(None);
            store.change_room_delivery(&message.id, change).await?;
        }
        Ok(())
    }

    /// The messages in the part of its history that was not posted yet.
    async fn saved_messages(&self, chat: &RoomChat) -> Result<HashSet<String>> {
        let mut found = HashSet::new();
        let mut after = chat.posted_sequence;
        loop {
            let page = self
                .runtime_store
                .management_history_page(&chat.chat_id, after, 128)
                .await?;
            let items = page["items"].as_array().into_iter().flatten();
            for event in items.map(|item| &item["event"]) {
                let Some(message) = event["message"].as_str() else {
                    continue;
                };
                // Said by a Host before this one, and sent again since or not.
                if event["unsent"] == true {
                    found.remove(message);
                } else {
                    found.insert(message.to_owned());
                }
            }
            after = page["nextSequence"].as_i64().unwrap_or(after);
            if page["hasMore"] != true {
                return Ok(found);
            }
        }
    }

    pub(super) async fn settle_heard_wakes(&self, heard: &HashMap<String, Heard>) -> Result<()> {
        let mut batches: HashMap<String, BotWake> = HashMap::new();
        for wake in self.runtime_store.sending_bot_wakes().await? {
            if let Some(batch) = wake.batch_id.clone() {
                batches.entry(batch).or_insert(wake);
            }
        }
        if batches.is_empty() {
            return Ok(());
        }
        let bots = self.runtime_store.management_bots().await?;
        for (batch, wake) in batches {
            let own = bots.bot(&wake.bot_id).map(|bot| &bot.own_session_ids);
            let own: Vec<_> = own.into_iter().flatten().collect();
            // A chat is only told when it is free, so a later turn is this one.
            let sent = wake.sent_at.map_or(0, |at| at.timestamp_millis()) as u64;
            let arrived = own.iter().any(|chat| {
                let turn = heard.get(*chat).and_then(|got| got.turn.as_ref());
                turn.is_some_and(|turn| {
                    turn.read["origin"] == "wake"
                        && turn.read["background"] != true
                        && turn.began >= sent
                })
            });
            // An archived chat hands its notices to another one.
            let compared = own.contains(&&wake.chat_id) && heard.contains_key(&wake.chat_id);
            if arrived || compared {
                self.runtime_store.finish_bot_wakes(&batch, arrived).await?;
            }
        }
        Ok(())
    }

    /// Says in the group chat when a Bot did not get the tools of this Host.
    pub(super) async fn tell_about_tools(&mut self, chat: &str) {
        let Some(note) = self.management_agent.take_tools_note(chat) else {
            return;
        };
        if let Err(error) = self.post_tools_note(chat, note).await {
            tracing::warn!("a notice about the tools of a Bot was not posted: {error}");
        }
    }

    pub(super) async fn post_tools_note(&mut self, chat: &str, note: &str) -> Result<()> {
        let bots = self.runtime_store.management_bots().await?;
        let mut bots = bots.bots.iter();
        let bot = bots.find(|bot| bot.own_session_ids.iter().any(|own| own == chat));
        // A conversation without a Bot has no place in the group chat.
        if let Some(bot) = bot {
            self.runtime_store
                .post_room_bot_note(&bot.id, &bot.name, note, chrono::Utc::now())
                .await?;
            self.notice_room(None);
        }
        Ok(())
    }

    async fn take_over_bot(&mut self, worker: &WorkerRecord) -> Result<Option<Heard>> {
        let id = &worker.session_id;
        let Some(attached) = bot_worker::attach(&self.runtime_dir, id).await? else {
            return Ok(None);
        };
        let Some(record) = self.runtime_store.management_session(id).await? else {
            bot_worker::close(attached.link).await;
            return Ok(None);
        };
        let Some(survivor) = survivor(&record, &self.runtime_store, attached).await else {
            return Ok(None);
        };
        let heard = survivor.heard();
        let inbox = self.inbox.clone();
        let folder = conversation_folder(&self.runtime_dir, id);
        let store = self.runtime_store.clone();
        self.wire_management_session_listener();
        self.tell_tool_caller(id).await;
        self.management_agent
            .take_over(&record, store, folder, survivor, move || {
                let _ = inbox.send(ServerCommand::ManagementAgentFinished);
            });
        Ok(Some(heard))
    }
}

#[cfg(test)]
#[path = "bot_takeover_tests.rs"]
mod bot_takeover_tests;
