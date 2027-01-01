//! Tells every app which Agent and model the lead has. An Agent confirms a
//! change later than it was asked for, and it can change them by itself.
use super::ServerActor;
use crate::management_agent::known_options;
use crate::terminal_host::host_error::HostResult;
use serde_json::{json, Value};
use std::time::Duration;

/// How soon a change is looked at again until the Agent confirmed it.
pub(super) const CONFIRM: Duration = Duration::from_millis(250);

impl ServerActor {
    async fn lead_look(&self) -> HostResult<Value> {
        let state = self.runtime_store.room_state().await;
        let state = state.map_err(super::room_requests::stored)?;
        let Some(bot) = state.lead_bot_id else {
            return Ok(Value::Null);
        };
        let Some((chat, _, provider)) = self.lead_chat(&bot).await? else {
            return Ok(json!([bot]));
        };
        let options = self.lead_choices(&chat, provider, true).await;
        let model = known_options::chosen_name(&options, known_options::is_model);
        let effort =
            known_options::chosen_name(&options, |option| option.category == "thought_level");
        let live = self.management_agent.named_status(&chat);
        let said = live.map(|live| json!([live["suggestion"], live["usage"]]));
        let approval = self.management_agent.approval(&chat);
        let approval = approval.map(|approval| approval["id"].clone());
        Ok(json!([bot, chat, provider, model, effort, said, approval]))
    }

    /// Announces what differs from the last look.
    pub(super) async fn show_lead_changes(&mut self) -> bool {
        let Ok(look) = self.lead_look().await else {
            return false;
        };
        if self.rooms.lead.shown.as_ref() != Some(&look) {
            self.rooms.lead.shown = Some(look);
            if let Err(error) = Box::pin(self.follow_lead_agent()).await {
                tracing::warn!("the Agent of the lead was not compared: {error}");
            }
            self.notice_room(None);
            return true;
        }
        false
    }

    /// Another way to change a chat, which may be the one of the lead.
    pub(super) fn follow_lead_change(&mut self) {
        if self.rooms.enabled {
            self.look_at_lead_in(CONFIRM);
        }
    }
}
