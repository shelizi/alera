//! What the apps show about the lead's new conversation, and what they choose.
use super::lead_fresh_chat::{Fresh, Mode};
use super::room_requests::stored;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use anyhow::Result;
use serde_json::{json, Value};

impl ServerActor {
    /// What the apps show in the lead's settings and on the reminder card.
    pub(super) async fn fresh_chat_view(&self) -> Result<Value> {
        let Some((bot, chat, state)) = self.looked_at_fresh().await? else {
            return Ok(Value::Null);
        };
        let waits = self.fresh_blockers(&bot, &chat, &state, false).await?;
        let blocked = self.fresh_blockers(&bot, &chat, &state, true).await?;
        let mode = state.mode;
        Ok(json!({"mode":mode,"compactions":state.compactions,
            "growthPercent":state.growth_percent,"fillPercent":state.fill_percent,
            "count":state.total,"due":state.due().filter(|_| mode != Mode::Off),
            "approved":state.approved,"waitsFor":waits,"blockedNow":blocked}))
    }

    /// The choices and buttons of the apps. They come as options of the lead, so
    /// every app and phone that can set up the lead can send them.
    pub(super) async fn set_fresh_chat(&mut self, id: &str, value: &str) -> HostResult<()> {
        let Some((bot, chat, mut state)) = self.looked_at_fresh().await.map_err(stored)? else {
            return Err(HostError::state("There is no lead."));
        };
        let number = |low: u32, high: u32| {
            value
                .parse::<u32>()
                .ok()
                .filter(|n| (low..=high).contains(n))
                .ok_or_else(|| HostError::format(format!("Enter a number from {low} to {high}.")))
        };
        match id {
            "freshChat.mode" => {
                state.mode = serde_json::from_value(json!(value))
                    .map_err(|_| HostError::format("Unknown mode."))?;
                state.approved &= state.mode != Mode::Off;
            }
            "freshChat.compactions" => state.compactions = number(1, 1000)?,
            "freshChat.growthPercent" => state.growth_percent = number(110, 1000)?,
            "freshChat.fillPercent" => state.fill_percent = number(50, 99)?,
            "freshChat.approve" => state.approved = value == "yes",
            "freshChat.renew" => {
                let blocked = self
                    .fresh_blockers(&bot, &chat, &state, true)
                    .await
                    .map_err(stored)?;
                if !blocked.is_empty() {
                    return Err(HostError::state(
                        "A new conversation has to wait: the lead works, waits for an approval, or has reports or messages that did not reach it yet.",
                    ));
                }
                return self.renew_lead_chat(&bot, &chat, false).await;
            }
            _ => return Err(HostError::format("Unknown option of the lead.")),
        }
        self.keep_fresh(&state).await.map_err(stored)?;
        self.notice_room(None);
        self.look_at_lead_in(std::time::Duration::ZERO);
        Ok(())
    }
}
