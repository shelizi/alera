//! Server-side handlers for a Bot's timer and schedule MCP tools.
use super::management_bot_requests::local_zone;
use super::ServerActor;
use crate::management_lead_tools_mcp::{ScheduleSpec, ScheduleTiming};
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::{validate_schedule, AutomationSchedule, ManagementBotSchedule};
use chrono::{Duration, Utc};
use serde_json::{json, Value};

fn compact_schedule(item: &ManagementBotSchedule) -> Value {
    let kind = match item.schedule {
        AutomationSchedule::OneTime { .. } => "oneTime",
        AutomationSchedule::Recurring { .. } => "recurring",
    };
    let mut value = json!({
        "id": item.id,
        "name": item.name,
        "enabled": item.enabled,
        "kind": kind,
        "deliverToGroupChat": item.deliver_to_group_chat,
    });
    if let Some(next) = item.next_run_at {
        value["nextRunAt"] = json!(next);
    }
    if let Some(seconds) = item.countdown_seconds {
        value["countdownSeconds"] = json!(seconds);
    }
    if let Some(result) = item.last_result {
        value["lastResult"] = json!(result);
    }
    value
}

fn schedule_from_timing(
    timing: ScheduleTiming,
    timezone: String,
) -> (AutomationSchedule, Option<u64>) {
    match timing {
        ScheduleTiming::DelaySeconds(seconds) => (
            AutomationSchedule::OneTime {
                at: Utc::now() + Duration::seconds(seconds as i64),
                timezone,
            },
            Some(seconds),
        ),
        ScheduleTiming::At(at) => (AutomationSchedule::OneTime { at, timezone }, None),
        ScheduleTiming::Cron(cron) => (
            AutomationSchedule::Recurring {
                cron,
                timezone,
                start_at: None,
                end_at: None,
                max_scheduled_runs: None,
            },
            None,
        ),
    }
}

impl ServerActor {
    pub(super) async fn mcp_list_schedules(&self, generation: &str) -> HostResult<Value> {
        let bot_id = self.calling_bot(generation).await?;
        let all = self.bots().await?;
        let items: Vec<Value> = all
            .schedules
            .iter()
            .filter(|item| item.bot_id == bot_id)
            .map(compact_schedule)
            .collect();
        Ok(json!({ "kind": "schedules", "items": items }))
    }

    pub(super) async fn mcp_set_schedule(
        &mut self,
        generation: &str,
        spec: ScheduleSpec,
    ) -> HostResult<Value> {
        let bot_id = self.calling_bot(generation).await?;
        let all = self.bots().await?;
        let existing = match &spec.id {
            Some(id) => Some(
                all.schedules
                    .iter()
                    .find(|item| item.id == *id && item.bot_id == bot_id)
                    .cloned()
                    .ok_or_else(|| HostError::state("This Bot has no such schedule."))?,
            ),
            None => None,
        };
        let mut item = match existing {
            Some(mut known) => {
                if let Some(name) = spec.name {
                    known.name = name;
                }
                if let Some(prompt) = spec.prompt {
                    known.prompt = prompt;
                }
                if let Some(timing) = spec.timing {
                    let zone = spec.timezone.unwrap_or_else(|| match &known.schedule {
                        AutomationSchedule::OneTime { timezone, .. }
                        | AutomationSchedule::Recurring { timezone, .. } => timezone.clone(),
                    });
                    let (schedule, countdown) = schedule_from_timing(timing, zone);
                    known.schedule = schedule;
                    known.countdown_seconds = countdown;
                } else if let Some(zone) = spec.timezone {
                    match &mut known.schedule {
                        AutomationSchedule::OneTime { timezone, .. }
                        | AutomationSchedule::Recurring { timezone, .. } => *timezone = zone,
                    }
                }
                if let Some(deliver) = spec.deliver_to_group_chat {
                    known.deliver_to_group_chat = deliver;
                }
                if let Some(enabled) = spec.enabled {
                    known.enabled = enabled;
                }
                known
            }
            None => {
                let (Some(name), Some(prompt), Some(timing)) =
                    (spec.name, spec.prompt, spec.timing)
                else {
                    return Err(HostError::format(
                        "Creating a schedule requires name, prompt, and timing.",
                    ));
                };
                let (schedule, countdown) =
                    schedule_from_timing(timing, spec.timezone.unwrap_or_default());
                ManagementBotSchedule {
                    id: uuid::Uuid::new_v4().to_string(),
                    bot_id: bot_id.clone(),
                    name,
                    prompt,
                    schedule,
                    enabled: spec.enabled.unwrap_or(true),
                    session_id: None,
                    next_run_at: None,
                    last_run_at: None,
                    last_result: None,
                    last_error: None,
                    deliver_to_group_chat: spec.deliver_to_group_chat.unwrap_or(true),
                    countdown_seconds: countdown,
                }
            }
        };
        local_zone(&mut item.schedule);
        validate_schedule(&item.schedule).map_err(HostError::format)?;
        if item.enabled {
            item = tokio::task::spawn_blocking(move || item.plan(Utc::now()).map(|()| item))
                .await
                .map_err(|_| HostError::state("Schedule could not be planned."))?
                .map_err(|error| HostError::format(error.to_string()))?;
            if !item.enabled {
                return Err(HostError::format("Choose a time in the future."));
            }
        }
        let result_id = item.id.clone();
        let cancel_queued = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancel_flag = cancel_queued.clone();
        let saved = self
            .edit_bots(None, move |all| {
                match all.schedules.iter_mut().find(|known| known.id == item.id) {
                    Some(known) if known.bot_id == item.bot_id => {
                        let changed = (known.enabled && !item.enabled)
                            || known.schedule != item.schedule
                            || known.deliver_to_group_chat != item.deliver_to_group_chat;
                        if changed {
                            cancel_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        *known = item;
                    }
                    Some(_) => anyhow::bail!("The schedule belongs to another Bot"),
                    None => all.schedules.push(item),
                }
                Ok(())
            })
            .await?;
        if cancel_queued.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = self
                .runtime_store
                .consume_schedule_reminders(&result_id)
                .await;
        }
        self.wake_bot_schedules();
        let saved_item = saved
            .schedules
            .iter()
            .find(|item| item.id == result_id)
            .ok_or_else(|| HostError::state("Saved schedule missing."))?;
        Ok(json!({ "kind": "schedule", "item": compact_schedule(saved_item) }))
    }

    pub(super) async fn mcp_delete_schedule(
        &mut self,
        generation: &str,
        schedule_id: &str,
    ) -> HostResult<Value> {
        let bot_id = self.calling_bot(generation).await?;
        let mut deleted = false;
        self.edit_bots(None, |all| {
            let before = all.schedules.len();
            all.schedules
                .retain(|item| !(item.id == schedule_id && item.bot_id == bot_id));
            deleted = all.schedules.len() < before;
            Ok(())
        })
        .await?;
        if deleted {
            self.bot_schedules.forget(schedule_id);
            let _ = self
                .runtime_store
                .consume_schedule_reminders(schedule_id)
                .await;
            self.wake_bot_schedules();
        }
        Ok(json!({ "kind": "scheduleDeleted", "id": schedule_id, "deleted": deleted }))
    }
}
