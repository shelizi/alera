//! What the apps show about the lead's new conversation, and what they choose.
use super::lead_fresh_chat::Mode;
use super::room_requests::stored;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use anyhow::Result;
use chrono::{Duration, Utc};
use serde_json::{json, Value};

const SAME_PRESS_MINUTES: i64 = 2;

impl ServerActor {
    /// What the apps show in the lead's settings and on the reminder card.
    pub(super) async fn fresh_chat_view(&self) -> Result<Value> {
        let Some((bot, chat, state)) = self.looked_at_fresh().await? else {
            return Ok(Value::Null);
        };
        let waits = self.fresh_blockers(&bot, &chat, &state, false).await?;
        let blocked = self.fresh_blockers(&bot, &chat, &state, true).await?;
        let mode = state.mode;
        let mut waits = waits;
        waits.extend(state.held_back(Utc::now()));
        let rules = self.runtime_store.lead_rules(&bot, false).await?;
        Ok(json!({"mode":mode,"compactions":state.compactions,
            "growthPercent":state.growth_percent,"fillPercent":state.fill_percent,
            "count":state.total,"due":state.due().filter(|_| mode != Mode::Off),
            "approved":state.approved,"waitsFor":waits,"blockedNow":blocked,
            "failure":state.failure,"stopped":state.stopped(),"rules":rules}))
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
                .ok_or_else(|| HostError::format("The number is out of range."))
        };
        match id {
            "freshChat.mode" => {
                state.mode = serde_json::from_value(json!(value))
                    .map_err(|_| HostError::format("Unknown mode."))?;
                state.approved &= state.mode != Mode::Off;
                state.recovered();
            }
            "freshChat.compactions" => state.compactions = number(1, 1000)?,
            "freshChat.growthPercent" => state.growth_percent = number(110, 1000)?,
            "freshChat.fillPercent" => state.fill_percent = number(50, 99)?,
            "freshChat.approve" => {
                state.approved = value == "yes";
                state.recovered();
            }
            "freshChat.retireRule" => {
                let done = self.runtime_store.retire_lead_rule(&bot, value).await;
                if !done.map_err(stored)? {
                    return Err(HostError::state("There is no active rule with this id."));
                }
                self.rules_changed(&bot).await;
                return Ok(());
            }
            "freshChat.renew" => {
                // A second press finds the first one done.
                let record = self.runtime_store.management_session(&chat).await;
                let new = record
                    .map_err(stored)?
                    .is_none_or(|record| record.native_session_id.is_none());
                let just_now = state
                    .renewed_at
                    .is_some_and(|at| Utc::now() - at < Duration::minutes(SAME_PRESS_MINUTES));
                if new || just_now {
                    return Ok(());
                }
                let blocked = self
                    .fresh_blockers(&bot, &chat, &state, true)
                    .await
                    .map_err(stored)?;
                if !blocked.is_empty() {
                    return Err(HostError::state(
                        "A new conversation has to wait: the lead works, waits for an approval, or has reports or messages that did not reach it yet.",
                    ));
                }
                let done = self.renew_lead_chat(&bot, &chat, false).await;
                if done.is_err() {
                    // It may have been released already.
                    self.look_at_lead_in(std::time::Duration::ZERO);
                }
                return done;
            }
            _ => return Err(HostError::format("Unknown option of the lead.")),
        }
        self.keep_fresh(&state).await.map_err(stored)?;
        self.notice_room(None);
        self.look_at_lead_in(std::time::Duration::ZERO);
        Ok(())
    }
}
