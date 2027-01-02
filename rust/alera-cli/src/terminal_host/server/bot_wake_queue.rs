//! Tells a Bot when its workers report. Notices about one chat are collected
//! for a moment and sent as one message once that chat is free.
use super::bot_chat_delivery::{waits_for_user, ChatDelivery, DeliveryProgress};
use super::bot_wake_tick::TickRequest;
use super::management_bot_requests::can_continue;
use super::step_times::StepTimes;
use super::wake_summary;
use super::ServerActor;
use crate::terminal_host::protocol::event;
use alera_core::runtime::{
    BotReminderKind, BotScheduleResult, BotWakeCause, ManagementBot, ManagementBots,
    BOT_PAUSED_BY_USER, USER_ASSIGNMENTS,
};
use anyhow::Result;
use chrono::{DateTime, Duration, Local, Utc};
use serde_json::json;
use std::collections::HashMap;

#[path = "bot_wake_batch.rs"]
pub(super) mod batch;

use batch::PendingWakes;
/// Lets an app send the messages its user had queued first.
const SETTLE_FOR: Duration = Duration::seconds(2);
const SAY_BLOCKED_AFTER: Duration = Duration::minutes(30);
const RETRY_AFTER: Duration = Duration::minutes(5);
const WATCH_EVERY: Duration = Duration::seconds(1);
const LIMIT_REASON: &str = "This Bot reached its limit of automatic turns for today.";

struct Opening {
    delivery: ChatDelivery,
    free_since: Option<DateTime<Utc>>,
}

#[derive(Default)]
pub(super) struct BotWakeQueue {
    /// On once this Host has recovered the workers of the last one.
    pub(super) enabled: bool,
    /// Workers and notices that can be sent keep the Host alive.
    pub(super) keeps_host: bool,
    /// By the chat that gets the message.
    opening: HashMap<String, Opening>,
    /// Chats that could not be opened.
    retry: HashMap<String, DateTime<Utc>>,
    sendable: bool,
    /// Chats that were busy when a reminder was due, and when to look again.
    pub(super) reminders_wait: HashMap<String, DateTime<Utc>>,
    pub(super) quota_refresh_attempted_at: Option<DateTime<Utc>>,
    /// The use of finished work is being read.
    pub(super) measures_work: bool,
    pub(super) hooks_looked_at: Option<DateTime<Utc>>,
    pub(super) links: super::continued_conversation::ConversationLinks,
    timer: Option<tokio::task::JoinHandle<()>>,
    pub(super) tick: TickRequest,
}

impl BotWakeQueue {
    /// Whether a message about workers or reminders is about to reach the chat.
    pub(super) fn is_telling(&self, chat: &str) -> bool {
        self.opening.contains_key(chat)
    }
}

impl Drop for BotWakeQueue {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.abort();
        }
    }
}

/// Why a paused Bot does nothing.
pub(super) fn paused(reason: Option<&str>) -> &'static str {
    if reason == Some(BOT_PAUSED_BY_USER) {
        "The user paused this Bot."
    } else {
        "This Bot is paused after several workers failed in a row."
    }
}

/// When to look again, if anything is still waiting.
fn sooner(next: &mut Option<DateTime<Utc>>, at: DateTime<Utc>) {
    *next = Some(next.map_or(at, |known| known.min(at)));
}

pub(super) fn today(now: DateTime<Utc>) -> DateTime<Utc> {
    now.with_timezone(&Local)
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|midnight| midnight.and_local_timezone(Local).earliest())
        .map_or(now - Duration::days(1), |midnight| {
            midnight.with_timezone(&Utc)
        })
}

impl ServerActor {
    /// Call after the state of a worker changed.
    pub(super) fn notice_bot_work(&self, bot: &str) {
        if bot != USER_ASSIGNMENTS {
            self.broadcast_authenticated_local(event("botWorkChanged", json!({"botId":bot})));
        }
        // Its room shows the same news. Without an ID, every room is read again.
        self.notice_rooms(json!({}));
        self.look_at_rooms();
        if self.bot_wakes.enabled {
            self.ask_for_bot_wake_tick();
        }
    }

    pub(super) async fn handle_bot_wake_tick(&mut self, now: DateTime<Utc>) {
        self.bot_wakes.tick.began();
        if self.disposed || !self.bot_wakes.enabled {
            return;
        }
        let mut times = StepTimes::new("botWakeTick");
        let warm = times.time("keepWarm", self.keep_warm(now)).await;
        let silent = times
            .time("stalled", self.notice_stalled_workers(now))
            .await;
        let held = times.time("held", self.report_held_workers(now)).await;
        let open = times
            .time("unaccepted", self.remind_of_unaccepted_work(now))
            .await;
        let missed = times
            .time("missedFollowups", self.report_missed_followups(now))
            .await;
        let thresholds = times
            .time("quotaThresholds", self.process_quota_thresholds(now))
            .await;
        let quota = times
            .time("quotaPauses", self.process_quota_pauses(now))
            .await;
        let usage = times.time("workUsage", self.measure_work_usage(now)).await;
        let running_usage = times
            .time("runningWorkUsage", self.sample_running_work_usage(now))
            .await;
        let left_todos = times
            .time("todos", self.queue_ready_todo_reminders(now))
            .await;
        let idle = times
            .time("idleDispatch", self.remind_idle_dispatch(now))
            .await;
        let hooks = times.time("hooks", self.restore_missing_hooks(now)).await;
        let next = match times.time("send", self.send_bot_wakes(now)).await {
            Ok(next) => next,
            Err(error) => {
                tracing::warn!("Bots could not be told about their workers: {error}");
                Some(now + Duration::minutes(1))
            }
        };
        let next = next
            .into_iter()
            .chain(silent)
            .chain(held)
            .chain(open)
            .chain(missed)
            .chain(quota)
            .chain(thresholds)
            .chain(usage)
            .chain(running_usage)
            .chain(hooks)
            .chain(warm)
            .chain(idle)
            .chain(left_todos)
            .min();
        let working = times
            .time("underWay", self.runtime_store.has_bot_work_under_way())
            .await;
        self.bot_wakes.keeps_host = self.bot_wakes.sendable || working.unwrap_or(false);
        self.log_store_reads();
        self.schedule_shutdown_if_idle();
        if let Some(timer) = self.bot_wakes.timer.take() {
            timer.abort();
        }
        if let Some(at) = next {
            let wait = (at - now).to_std().unwrap_or_default();
            let inbox = self.inbox.clone();
            let tick = self.bot_wakes.tick.clone();
            self.bot_wakes.timer = Some(tokio::spawn(async move {
                tokio::time::sleep(wait).await;
                tick.ask(&inbox);
            }));
        }
    }

    async fn send_bot_wakes(&mut self, now: DateTime<Utc>) -> Result<Option<DateTime<Utc>>> {
        let all = self
            .bots()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let lead = self.runtime_store.room_state().await?.lead_bot_id;
        let limit = self.runtime_store.bot_wakes_a_day().await?;
        let mut next = None;
        let mut wanted = Vec::new();
        let mut by_target = std::collections::BTreeMap::<(String, String), PendingWakes>::new();
        self.bot_wakes.sendable = false;
        for ((bot_id, source), pending) in self.pending_bot_wakes().await? {
            let Some(bot) = all.bot(&bot_id) else {
                continue;
            };
            if self.rooms.rotation.held.as_ref() == Some(&bot.id) {
                continue;
            }
            let Some(target) = self.wake_target(&all, bot, &source).await? else {
                self.block_wake_batch(&pending, "This Bot has no chat that can continue.")
                    .await?;
                sooner(&mut next, now + RETRY_AFTER);
                continue;
            };
            by_target
                .entry((bot_id, target))
                .or_default()
                .extend(pending);
        }
        // A Bot may have a Home Chat and a group conversation. When a
        // delivery is ready in one, its informational notices can go with it.
        // The lead is one Bot: what waits for any of its chats goes in one
        // message, to a free one if there is one.
        if let Some(lead) = &lead {
            let (mut wakes, mut reminders) = (Vec::new(), Vec::new());
            for ((bot, _), pending) in &by_target {
                if bot == lead {
                    wakes.extend(pending.wakes.iter().cloned());
                    reminders.extend(pending.reminders.iter().cloned());
                }
            }
            let view = self.lead_view(lead, &wakes, &reminders).await?;
            for ((bot, _), pending) in &mut by_target {
                if bot == lead {
                    pending.view = view.clone();
                }
            }
            let chosen = by_target
                .iter()
                .filter(|((bot, _), _)| bot == lead)
                .min_by_key(|((_, target), pending)| {
                    let free = !self.bot_schedules.uses(target)
                        && !self.bot_wakes.retry.get(target).is_some_and(|at| *at > now)
                        && self
                            .management_agent
                            .named_status(target)
                            .is_some_and(|live| live["phase"] == "ready" && !waits_for_user(&live));
                    (
                        !free,
                        pending.now_due().is_none_or(|at| at > now),
                        pending.due(),
                    )
                })
                .map(|(key, _)| key.clone());
            if let Some(chosen) = chosen {
                if let Some(mut all) = by_target.remove(&chosen) {
                    let others: Vec<_> = by_target
                        .keys()
                        .filter(|(bot, _)| bot == lead)
                        .cloned()
                        .collect();
                    for key in others {
                        if let Some(pending) = by_target.remove(&key) {
                            all.extend(pending);
                        }
                    }
                    by_target.insert(chosen, all);
                }
            }
        }
        for ((bot_id, target), pending) in by_target {
            let Some(bot) = all.bot(&bot_id) else {
                continue;
            };
            let Some(due) = pending.due() else {
                continue;
            };
            let state = self.runtime_store.bot_dispatch_state(&bot.id).await?;
            if state.paused_reason.is_some() {
                // Resuming the Bot looks again.
                self.block_wake_batch(&pending, paused(state.paused_reason.as_deref()))
                    .await?;
                continue;
            }
            if due > now {
                self.bot_wakes.sendable |= pending.is_pressing();
                sooner(&mut next, due);
                continue;
            }
            let used = self
                .runtime_store
                .bot_wake_and_reminder_batches_since(&bot.id, today(now))
                .await?;
            // User checks, hurried reports, timers and quota-only deliveries
            // retain their exemption from the automatic wake limit.
            let asked = pending
                .wakes
                .iter()
                .any(|wake| wake.cause == BotWakeCause::CheckRequested || wake.hurried)
                || pending.reminders.iter().any(|reminder| {
                    // The lead was promised the end of a merge.
                    matches!(
                        reminder.kind,
                        BotReminderKind::Schedule | BotReminderKind::MergeBatch
                    )
                });
            let mut pending = pending;
            if used >= limit && !asked {
                let quota = std::mem::take(&mut pending.quota);
                self.block_wake_batch(&pending, LIMIT_REASON).await?;
                if !pending.wakes.is_empty() || !pending.reminders.is_empty() {
                    self.tell_wake_limit(bot, now).await;
                    self.bot_wakes.sendable = true;
                    sooner(&mut next, now + Duration::minutes(15));
                }
                pending = PendingWakes {
                    quota,
                    view: pending.view,
                    ..Default::default()
                };
                let Some(due) = pending.due() else {
                    continue;
                };
                if due > now {
                    self.bot_wakes.sendable |= pending.is_pressing();
                    sooner(&mut next, due);
                    continue;
                }
            }
            if self.bot_schedules.uses(&target) || wanted.contains(&target) {
                sooner(&mut next, now + WATCH_EVERY);
                continue;
            }
            if let Some(at) = self.bot_wakes.retry.get(&target).copied() {
                if at > now {
                    sooner(&mut next, at);
                    continue;
                }
                self.bot_wakes.retry.remove(&target);
            }
            wanted.push(target.clone());
            let chat = target.clone();
            if let Some(at) = self.wake_chat(&all, bot, target, pending, now).await? {
                self.bot_wakes.sendable |= !self.bot_wakes.retry.contains_key(&chat);
                sooner(&mut next, at);
            } else {
                self.broadcast_authenticated_local(event(
                    "botWorkChanged",
                    json!({"botId":bot_id}),
                ));
                // Clear stale mergeUntil values on room report cards as well.
                self.notice_room(None);
            }
        }
        self.bot_wakes
            .opening
            .retain(|chat, _| wanted.contains(chat));
        Ok(next)
    }

    /// The chat that gave the work out, or else the Bot's Home Chat.
    pub(super) async fn wake_target(
        &self,
        all: &ManagementBots,
        bot: &ManagementBot,
        source: &str,
    ) -> Result<Option<String>> {
        if bot.archived || all.bot(&bot.id).is_none() {
            return Ok(None);
        }
        for chat in std::iter::once(source).chain(bot.home_session_id.as_deref()) {
            if !bot.own_session_ids.iter().any(|id| id == chat) {
                continue;
            }
            if let Some(record) = self.runtime_store.management_session(chat).await? {
                let live = !record.archived && self.management_agent.named_is_active(chat);
                if live || can_continue(&record) {
                    return Ok(Some(chat.to_owned()));
                }
            }
        }
        Ok(None)
    }

    /// One step towards telling the Bot. Returns when to go on.
    async fn wake_chat(
        &mut self,
        all: &ManagementBots,
        bot: &ManagementBot,
        chat: String,
        mut pending: PendingWakes,
        now: DateTime<Utc>,
    ) -> Result<Option<DateTime<Utc>>> {
        let watch = Some(now + WATCH_EVERY);
        let updates = self
            .current_wake_updates(&mut pending, all, bot, now)
            .await?;
        let Some(due) = pending.due() else {
            return Ok(None);
        };
        if due > now {
            return Ok(Some(due));
        }
        let overdue = pending.overdue(now);
        let mut opening = match self.bot_wakes.opening.remove(&chat) {
            Some(opening) => opening,
            None => {
                if !self.management_agent.named_is_active(&chat) {
                    if let Err(error) = self.instruct(bot, &chat).await {
                        self.block_wake_batch(&pending, &error.to_string()).await?;
                        self.bot_wakes.retry.insert(chat, now + RETRY_AFTER);
                        return Ok(Some(now + RETRY_AFTER));
                    }
                }
                Opening {
                    delivery: ChatDelivery::opening(bot.id.clone(), chat.clone()),
                    free_since: None,
                }
            }
        };
        let progress = self
            .continue_chat_delivery(&mut opening.delivery, now)
            .await;
        match progress {
            DeliveryProgress::Ready { generation } => {
                let live = self.management_agent.named_status(&chat);
                if live.as_ref().is_some_and(waits_for_user) {
                    opening.free_since = None;
                } else if overdue || now - *opening.free_since.get_or_insert(now) >= SETTLE_FOR {
                    let (mut text, about, used_wakes) = self
                        .compose_wake(&pending, &updates, &bot.id, now, false)
                        .await?;
                    let agent_changes = match self.prepare_lead_agent_changes(&bot.id, &chat).await
                    {
                        Ok(prepared) => prepared,
                        Err(error) => {
                            tracing::warn!("Agent changes were not added to the Bot wake: {error}");
                            None
                        }
                    };
                    if let Some(prepared) = &agent_changes {
                        super::agent_changes_note::append(&mut text, prepared);
                    }
                    let claim = self
                        .claim_wake_batch(&pending, used_wakes, &bot.id, &about, false, now)
                        .await?;
                    let sent = self.management_agent.prompt_wake(
                        &generation,
                        text,
                        wake_summary::wake(about),
                    );
                    let delivered = sent.is_ok();
                    self.finish_wake_batch(claim, delivered).await?;
                    if delivered {
                        if let Some(prepared) = agent_changes {
                            if let Err(error) = self.commit_lead_agent_changes(prepared).await {
                                tracing::warn!(
                                "Agent changes were sent but their snapshot was not saved: {error}"
                            );
                            }
                        }
                        self.notice_management_session(&chat).await;
                        for reminder in &pending.reminders {
                            if reminder.kind == BotReminderKind::Schedule {
                                self.finish_bot_run(
                                    &reminder.ref_id,
                                    Some(now),
                                    BotScheduleResult::Done,
                                    None,
                                )
                                .await;
                            }
                        }
                        self.tell_wake_limit(bot, now).await;
                    }
                    if let Err(error) = sent {
                        opening.delivery.problem = Some(error.to_string());
                    } else if used_wakes == updates.len() {
                        // Its cards say that it checks the work now.
                        self.notice_room(None);
                        // The chat may be the one of a room.
                        self.look_at_rooms();
                        return Ok(None);
                    }
                    opening.free_since = None;
                }
            }
            DeliveryProgress::NotSent(error) => {
                self.block_wake_batch(&pending, &error).await?;
                self.bot_wakes.retry.insert(chat, now + RETRY_AFTER);
                return Ok(Some(now + RETRY_AFTER));
            }
            _ => opening.free_since = None,
        }
        if now - due > SAY_BLOCKED_AFTER {
            let problem = opening.delivery.problem.clone();
            self.block_wake_batch(
                &pending,
                problem.as_deref().unwrap_or("The chat stayed busy."),
            )
            .await?;
        }
        self.bot_wakes.opening.insert(chat, opening);
        Ok(watch)
    }
}

#[cfg(test)]
#[path = "bot_wake_delay_tests.rs"]
mod bot_wake_delay_tests;
