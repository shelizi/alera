//! The daily limit of turns that Bots take by themselves. The user hears in
//! the group chat when a Bot gets close to it and when it is used up.
use super::bot_wake_queue::batch::{PendingWakes, Tier};
use super::bot_wake_queue::today;
use super::room_requests::parse;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use crate::terminal_host::protocol::event;
use alera_core::runtime::{BotWakeCause, BotWakeNotice, LeadReportDelayChange, ManagementBot};
use anyhow::Result;
use chrono::{DateTime, Duration, Local, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HandNow {
    assignment_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Limit {
    limit: i64,
}

impl ServerActor {
    pub(super) async fn set_bot_wakes_a_day(&self, payload: &Value) -> HostResult<Value> {
        let request: Limit = parse(payload)?;
        self.runtime_store
            .set_bot_wakes_a_day(request.limit)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        self.notice_room(None);
        for bot in self.bots().await?.bots {
            self.broadcast_authenticated_local(event("botWorkChanged", json!({"botId":bot.id})));
        }
        // A higher limit frees the reports that wait.
        self.ask_for_bot_wake_tick();
        Ok(json!({"saved":true}))
    }

    pub(super) async fn set_lead_report_delay(&self, payload: &Value) -> HostResult<Value> {
        let change: LeadReportDelayChange = parse(payload)?;
        self.runtime_store
            .set_lead_report_delay(change)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        self.broadcast_authenticated(event("runtimeSettingsChanged", json!({})));
        self.lead_wake_settings_changed_async().await;
        Ok(json!({"saved":true}))
    }

    /// Reports that wait follow the new settings at once.
    pub(super) async fn lead_wake_settings_changed_async(&self) {
        if let Ok(Some(lead)) = self.runtime_store.room_state().await.map(|s| s.lead_bot_id) {
            self.broadcast_authenticated_local(event("botWorkChanged", json!({"botId":lead})));
        }
        self.lead_wake_settings_changed();
    }

    /// Reports that wait follow the new settings at once.
    pub(super) fn lead_wake_settings_changed(&self) {
        self.notice_room(None);
        self.ask_for_bot_wake_tick();
    }

    /// The user does not want to wait for the merge of a report.
    pub(super) async fn hand_lead_report_now(&self, payload: &Value) -> HostResult<Value> {
        let request: HandNow = parse(payload)?;
        let waited = self
            .runtime_store
            .hurry_bot_report(&request.assignment_id, Utc::now())
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        if !waited {
            return Err(HostError::state("This report does not wait any more."));
        }
        let work = self
            .runtime_store
            .bot_assignment(&request.assignment_id)
            .await;
        if let Ok(Some(work)) = work {
            // Its card in the chat of the Bot shows the wait as well.
            self.notice_bot_work(&work.bot_id);
        }
        self.notice_room(None);
        self.ask_for_bot_wake_tick();
        Ok(json!({"saved":true}))
    }

    /// By work whose report waits to be merged: when the lead gets it at the
    /// latest, as long as its chat is free then.
    pub(super) async fn waiting_reports_of_lead(&self) -> Result<HashMap<String, DateTime<Utc>>> {
        let Some(lead) = self.runtime_store.room_state().await?.lead_bot_id else {
            return Ok(HashMap::new());
        };
        let mut all = PendingWakes::default();
        for ((bot, _), pending) in self.pending_bot_wakes().await? {
            if bot == lead {
                all.extend(pending);
            }
        }
        let mut live_wakes = Vec::with_capacity(all.wakes.len());
        for wake in all.wakes {
            if wake.cause == BotWakeCause::Reported {
                let work = self
                    .runtime_store
                    .bot_assignment(&wake.assignment_id)
                    .await?;
                if !work.is_some_and(|item| wake.is_current(&item)) {
                    continue;
                }
            }
            live_wakes.push(wake);
        }
        all.wakes = live_wakes;
        if !all
            .wakes
            .iter()
            .any(|wake| wake.cause == BotWakeCause::Reported && !wake.hurried)
        {
            return Ok(HashMap::new());
        }
        all.view = self.lead_view(&lead, &all.wakes, &all.reminders).await?;
        let Some(due) = all.due() else {
            return Ok(HashMap::new());
        };
        Ok(all
            .wakes
            .iter()
            .filter(|wake| wake.cause == BotWakeCause::Reported)
            .filter(|wake| all.view.wake_tier(wake) == Tier::Merge)
            .map(|wake| (wake.assignment_id.clone(), due))
            .collect())
    }

    /// How often the lead was woken today, and for what.
    pub(super) async fn lead_wake_summary(&self, bot: &str, days: i64) -> Result<Value> {
        let since = today(Utc::now()) - Duration::days(days - 1);
        let wakes = self.runtime_store.lead_wakes_since(bot, since).await?;
        let mut by_day = BTreeMap::<String, (u64, u64, BTreeMap<String, u64>)>::new();
        for wake in wakes {
            let day = wake.sent_at.with_timezone(&Local).date_naive().to_string();
            let entry = by_day.entry(day).or_default();
            // A message of the user would have woken the lead anyway.
            if wake.reason == "userTurn" {
                entry.1 += 1;
            } else {
                entry.0 += 1;
                *entry.2.entry(wake.reason).or_default() += 1;
            }
        }
        Ok(by_day
            .into_iter()
            .rev()
            .map(|(day, (count, rode, reasons))| {
                json!({"day":day,"count":count,"withUserMessages":rode,"reasons":reasons})
            })
            .collect())
    }

    /// A failure must not hold the reports back.
    pub(super) async fn tell_wake_limit(&self, bot: &ManagementBot, now: DateTime<Utc>) {
        if let Err(error) = self.post_wake_limit(bot, now).await {
            tracing::warn!("the limit of automatic turns was not announced: {error}");
        }
    }

    async fn post_wake_limit(&self, bot: &ManagementBot, now: DateTime<Utc>) -> Result<()> {
        let store = &self.runtime_store;
        let day = today(now);
        let limit = store.bot_wakes_a_day().await?;
        let used = store
            .bot_wake_and_reminder_batches_since(&bot.id, day)
            .await?;
        let name = &bot.name;
        let wait =
            "wait until tomorrow or until you raise the limit in the settings of the group chat.";
        let (kind, title, text) = if used >= limit {
            (
                "wakesUsedUp",
                format!("All {limit} automatic turns for today are used."),
                format!("{name} has used all {limit} automatic turns for today. New reports of its Agents {wait}"),
            )
        } else if used * 10 >= limit * 9 {
            (
                "wakesLow",
                format!("{used} of {limit} automatic turns for today are used."),
                format!("{name} has used {used} of {limit} automatic turns for today. When they are used up, reports of its Agents {wait}"),
            )
        } else {
            return Ok(());
        };
        let notice = BotWakeNotice {
            event: kind.into(),
            used,
            limit,
        };
        let posted = store
            .post_bot_wake_notice((&bot.id, name), &notice, &text, day, now)
            .await?;
        if let Some(id) = posted {
            self.notice_room(None);
            self.announce_wake_limit(kind, id, &title, name);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "bot_wake_limit_tests.rs"]
mod bot_wake_limit_tests;
