//! Tells which kind of conversation uses the tools of Alera, for the list an
//! Agent gets, for the check of each use, and for a program that runs with the
//! tools of what its conversation was before.
use super::management_action_requests::action_error;
use super::room_requests::stored;
use super::ServerActor;
use crate::management_tool_access::{self, Caller};
use crate::terminal_host::host_error::{HostError, HostResult};
use serde_json::Value;

impl ServerActor {
    /// `None` is a program without a saved conversation.
    pub(super) async fn kind_of_chat(&self, chat: Option<&str>) -> HostResult<Caller> {
        if let Some(chat) = chat {
            if self.is_editor_assistant(chat).await? {
                return Ok(Caller::Editor);
            }
        }
        let Some(bot) = self.bot_of_chat(chat).await? else {
            return Ok(Caller::Plain);
        };
        let state = self.runtime_store.room_state().await.map_err(stored)?;
        let rooms = self.runtime_store.room_chats().await.map_err(stored)?;
        let leads = state.lead_bot_id.as_ref() == Some(&bot);
        let in_room = rooms.iter().any(|room| Some(&*room.chat_id) == chat);
        Ok(Caller::new(true, leads, in_room))
    }

    pub(super) async fn tool_caller(&self, generation: &str) -> HostResult<Caller> {
        let chat = self.management_agent.chat_of_program(generation);
        self.kind_of_chat(chat.map_err(action_error)?.as_deref())
            .await
    }

    /// Before a conversation starts or is taken over, and after it became
    /// something else.
    pub(super) async fn tell_tool_caller(&self, chat: &str) {
        match self.kind_of_chat(Some(chat)).await {
            Ok(caller) => self.management_agent.set_tool_caller(chat, caller),
            Err(error) => tracing::warn!("the tools of a chat were not compared: {error}"),
        }
    }

    pub(super) async fn tell_tool_callers(&self) {
        for chat in self.management_agent.running_chats() {
            self.tell_tool_caller(&chat).await;
        }
    }

    /// Before any tool is used, whatever list the Agent was given.
    pub(super) async fn check_tool_use(
        &self,
        generation: &str,
        tool: &str,
        arguments: &Value,
    ) -> HostResult<()> {
        self.check_handing_on(generation, tool, arguments).await?;
        if management_tool_access::is_for_everyone(tool) {
            return Ok(());
        }
        let caller = self.tool_caller(generation).await?;
        management_tool_access::check(caller, tool).map_err(HostError::state)
    }

    /// Some tools are answered before the common way of all requests. A proof
    /// that is not valid is refused there.
    pub(super) async fn check_early_tool_use(&self, payload: &Value) -> HostResult<()> {
        let of = |key: &str| payload[key].as_str().unwrap_or_default();
        let (generation, tool) = (of("generation"), of("tool"));
        if management_tool_access::is_for_everyone(tool)
            || !self
                .management_agent
                .authorize_mcp(generation, of("capability"), false)
        {
            return Ok(());
        }
        self.check_tool_use(generation, tool, &payload["arguments"])
            .await
    }
}

#[cfg(test)]
#[path = "management_tool_callers_tests.rs"]
mod tests;
