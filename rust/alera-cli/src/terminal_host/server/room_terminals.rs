//! A Terminal the user asked a Bot to open. The Host does not decide where it
//! shows: the app the request was written in opens it, on a phone as well, and
//! every other one offers a button.
use alera_core::runtime::RoomTerminal;
use chrono::Utc;
use serde_json::{json, Value};

use super::management_action_requests::action_error;
use super::room_requests::stored;
use super::terminal_startup_commands::terminal_session_id;
use super::workspace_tab_requests::WorkspaceTabStoreHandler;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::session::Session;

impl ServerActor {
    pub(super) async fn show_terminal(
        &mut self,
        generation: &str,
        workspace_id: &str,
        tab_id: &str,
    ) -> HostResult<Value> {
        let chat = self
            .management_agent
            .mcp_session_owner(generation)
            .map_err(action_error)?;
        let rooms = self.runtime_store.room_chats().await.map_err(stored)?;
        let room = rooms
            .iter()
            .find(|room| Some(&room.chat_id) == chat.as_ref())
            .ok_or_else(|| {
                HostError::state(
                    "Only a chat of the group chat can show a Terminal. Use alera.select_tab for a desktop window instead.",
                )
            })?;
        self.management_workspace_target(workspace_id).await?;
        let workspace = self.runtime_store.find_workspace(workspace_id).await;
        let workspace = workspace
            .map_err(stored)?
            .ok_or_else(|| HostError::state("Registered workspace not found."))?;
        let tab = WorkspaceTabStoreHandler::new(&self.runtime_store)
            .find(tab_id)
            .await?
            .filter(|tab| tab.kind == "terminal" && tab.workspace_id == workspace_id)
            .ok_or_else(|| {
                HostError::state(
                    "This Terminal does not exist. Use the exact values from alera.list_tabs or alera.list_agents.",
                )
            })?;
        // Whoever opens it finds it running. An app can also start it itself.
        if let Err(error) = self.open_agent_in_background(&tab).await {
            tracing::warn!("a shown terminal was not started: {error}");
        }
        let bots = self.bots().await?;
        let bot = bots
            .bot(&room.bot_id)
            .ok_or_else(|| HostError::state("Bot not found"))?;
        let terminal = RoomTerminal {
            project_id: workspace.project_id,
            workspace_id: workspace.id,
            workspace_instance_id: workspace.instance_id,
            workspace_name: workspace.name,
            tab_id: tab.id.clone(),
            title: tab.title.clone(),
        };
        let id = self
            .runtime_store
            .show_terminal_in_room(room, &bot.name, &terminal, Utc::now())
            .await
            .map_err(stored)?;
        self.notice_room(None);
        let live = self.sessions.get(&terminal_session_id(&tab));
        Ok(
            json!({"kind":"terminalShown","messageId":id,"running":live.is_some_and(Session::running),
            "note":"The app in which the user asked opens it by itself if the user still looks at the group chat there and writes nothing else. Everywhere else the message has a button for it. Alera does not report back whether it was opened, so do not claim more than that."}),
        )
    }
}

#[cfg(test)]
#[path = "room_terminals_tests.rs"]
mod room_terminals_tests;
