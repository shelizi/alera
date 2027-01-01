//! Tells a Bot when its workers report. Notices about one chat are collected
//! for a moment and sent as one message once that chat is free.
use super::bot_chat_delivery::{waits_for_user, ChatDelivery, DeliveryProgress};
use super::bot_reminder_message::{compose_reminders, merge_reminders};
use super::bot_unaccepted_work::also_unaccepted;
use super::bot_wake_message::{compose, Update};
use super::bot_wake_tick::TickRequest;
use super::management_bot_requests::can_continue;
use super::step_times::StepTimes;
use super::wake_summary::{self, reminder_item, worker_item};
use super::ServerActor;
use crate::management_room_mcp::message_link;
use crate::terminal_host::protocol::event;
use alera_core::runtime::{
    BotReminder, BotReminderKind, BotScheduleResult, BotWake, BotWakeCause, ManagementBot,
    ManagementBots, PeerOwner, BOT_PAUSED_BY_USER, USER_ASSIGNMENTS,
};
use anyhow::Result;
use chrono::{DateTime, Duration, Local, Utc};
use serde_json::json;
use std::collections::HashMap;

/// Workers often finish together, and each message costs a turn.
const COLLECT_FOR: Duration = Duration::seconds(10);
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
    /// Quota threshold alert deliveries in progress, by target chat.
    pub(super) threshold_opening: HashMap<String, (ChatDelivery, Option<DateTime<Utc>>)>,
    pub(super) quota_refresh_attempted_at: Option<DateTime<Utc>>,
    /// The use of finished work is being read.
    pub(super) measures_work: bool,
    pub(super) hooks_looked_at: Option<DateTime<Utc>>,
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
        let quota = times
            .time("quotaPauses", self.process_quota_pauses(now))
            .await;
        let thresholds = times
            .time("quotaThresholds", self.process_quota_thresholds(now))
            .await;
        let usage = times.time("workUsage", self.measure_work_usage(now)).await;
        times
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
            .chain(quota)
            .chain(thresholds)
            .chain(usage)
            .chain(hooks)
            .chain(warm)
            .chain(idle)
            .min();
        let working = times
            .time("underWay", self.runtime_store.has_bot_work_under_way())
            .await;
        self.bot_wakes.keeps_host = self.bot_wakes.sendable || working.unwrap_or(false);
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
        struct PendingChat {
            chat_id: String,
            bot_id: String,
            wakes: Vec<BotWake>,
            reminders: Vec<BotReminder>,
        }
        let mut chats: Vec<PendingChat> = Vec::new();
        for wake in self.runtime_store.queued_bot_wakes().await? {
            match chats.iter_mut().find(|entry| entry.chat_id == wake.chat_id) {
                Some(entry) => entry.wakes.push(wake),
                None => chats.push(PendingChat {
                    chat_id: wake.chat_id.clone(),
                    bot_id: wake.bot_id.clone(),
                    wakes: vec![wake],
                    reminders: Vec::new(),
                }),
            }
        }
        for reminder in self.runtime_store.queued_bot_reminders().await? {
            match chats
                .iter_mut()
                .find(|entry| entry.chat_id == reminder.chat_id)
            {
                Some(entry) => entry.reminders.push(reminder),
                None => chats.push(PendingChat {
                    chat_id: reminder.chat_id.clone(),
                    bot_id: reminder.bot_id.clone(),
                    wakes: Vec::new(),
                    reminders: vec![reminder],
                }),
            }
        }
        let all = self
            .bots()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let limit = self.runtime_store.bot_wakes_a_day().await?;
        let mut next = None;
        let mut wanted = Vec::new();
        self.bot_wakes.sendable = false;
        for entry in chats {
            let source = entry.chat_id;
            let bot_id = entry.bot_id;
            let wakes = entry.wakes;
            let reminders = entry.reminders;
            let earliest = wakes
                .iter()
                .map(|wake| wake.created_at)
                .chain(reminders.iter().map(|reminder| reminder.created_at))
                .min()
                .unwrap_or(now);
            let due = earliest + COLLECT_FOR;
            if due > now {
                self.bot_wakes.sendable = true;
                sooner(&mut next, due);
                continue;
            }
            let Some(bot) = all.bot(&bot_id).cloned() else {
                continue;
            };
            if self.rooms.rotation.held.as_ref() == Some(&bot.id) {
                continue;
            }
            let state = self.runtime_store.bot_dispatch_state(&bot.id).await?;
            if state.paused_reason.is_some() {
                // Resuming the Bot looks again.
                self.block_chat(
                    &source,
                    &bot.id,
                    &wakes,
                    &reminders,
                    paused(state.paused_reason.as_deref()),
                )
                .await?;
                continue;
            }
            let used = self
                .runtime_store
                .bot_wake_and_reminder_batches_since(&bot.id, today(now))
                .await?;
            // User-requested checks and explicit timers are never blocked by the automatic wake limit.
            let asked = wakes.iter().any(|wake| wake.cause == BotWakeCause::CheckRequested)
                || reminders.iter().any(|reminder| {
                    // The lead was promised the end of a merge.
                    matches!(
                        reminder.kind,
                        BotReminderKind::Schedule | BotReminderKind::MergeBatch
                    )
                });
            if used >= limit && !asked {
                self.block_chat(&source, &bot.id, &wakes, &reminders, LIMIT_REASON)
                    .await?;
                self.tell_wake_limit(&bot, now).await;
                // They go out tomorrow, also when no app is open.
                self.bot_wakes.sendable = true;
                sooner(&mut next, now + Duration::minutes(15));
                continue;
            }
            let Some(target) = self.wake_target(&all, &bot, &source).await? else {
                self.block_chat(
                    &source,
                    &bot.id,
                    &wakes,
                    &reminders,
                    "This Bot has no chat that can continue.",
                )
                .await?;
                sooner(&mut next, now + RETRY_AFTER);
                continue;
            };
            // One message at a time: a scheduled run, or notices that moved
            // here from an archived chat, may already be on their way.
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
            let bot_id = bot.id.clone();
            let chat = target.clone();
            if let Some(at) = self
                .wake_chat(&all, &bot, target, wakes, reminders, now)
                .await?
            {
                self.bot_wakes.sendable |= !self.bot_wakes.retry.contains_key(&chat);
                sooner(&mut next, at);
            } else {
                self.broadcast_authenticated_local(event(
                    "botWorkChanged",
                    json!({"botId":bot_id}),
                ));
            }
        }
        self.bot_wakes
            .opening
            .retain(|chat, _| wanted.contains(chat));
        Ok(next)
    }

    async fn block_chat(
        &self,
        chat_id: &str,
        bot_id: &str,
        wakes: &[BotWake],
        reminders: &[BotReminder],
        reason: &str,
    ) -> Result<()> {
        let mut changed = false;
        if wakes
            .iter()
            .any(|wake| wake.blocked_reason.as_deref() != Some(reason))
        {
            self.runtime_store.block_bot_wakes(chat_id, reason).await?;
            changed = true;
        }
        if reminders
            .iter()
            .any(|reminder| reminder.blocked_reason.as_deref() != Some(reason))
        {
            self.runtime_store
                .block_bot_reminders(chat_id, reason)
                .await?;
            changed = true;
        }
        if changed {
            self.broadcast_authenticated_local(event("botWorkChanged", json!({"botId":bot_id})));
        }
        Ok(())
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
        wakes: Vec<BotWake>,
        reminders: Vec<BotReminder>,
        now: DateTime<Utc>,
    ) -> Result<Option<DateTime<Utc>>> {
        let watch = Some(now + WATCH_EVERY);
        let mut updates = Vec::new();
        let mut current = Vec::new();
        for wake in &wakes {
            let work = self
                .runtime_store
                .bot_assignment(&wake.assignment_id)
                .await?;
            let Some(assignment) = work.filter(|work| wake.is_current(work)) else {
                self.runtime_store.consume_bot_wake(&wake.id).await?;
                continue;
            };
            let Some(detail) = self.wake_detail(wake, &assignment, now).await? else {
                continue;
            };
            let project = self
                .runtime_store
                .find_project(&assignment.project_id)
                .await?;
            let full_report = if matches!(
                wake.cause,
                BotWakeCause::Reported | BotWakeCause::CheckRequested
            ) {
                self.runtime_store
                    .assignment_full_report(&wake.assignment_id)
                    .await?
            } else {
                None
            };
            updates.push(Update {
                assignment,
                cause: wake.cause,
                detail,
                continues: self
                    .runtime_store
                    .continued_assignments(&[&wake.assignment_id])
                    .await?
                    .remove(&wake.assignment_id),
                from_user: self
                    .runtime_store
                    .user_messages_since_told(&wake.assignment_id)
                    .await?,
                link: self
                    .runtime_store
                    .room_messages_of_work(&[&wake.assignment_id])
                    .await?
                    .remove(&wake.assignment_id)
                    .map(|id| message_link(&id)),
                project: project.map_or_else(|| "Removed project".into(), |project| project.name),
                full_report,
            });
            current.push(wake.id.clone());
        }
        let mut current_reminders = Vec::new();
        for reminder in reminders {
            let keep = match reminder.kind {
                BotReminderKind::Schedule => all
                    .schedules
                    .iter()
                    .any(|item| item.id == reminder.ref_id && item.bot_id == bot.id),
                BotReminderKind::Todo => self
                    .is_todo_reminder_current(&reminder.ref_id, &bot.id, &reminder.dedupe_key)
                    .await
                    .unwrap_or(false),
                BotReminderKind::IdleDispatch => self
                    .idle_dispatch_pending(&reminder.bot_id)
                    .await
                    .unwrap_or(false),
                BotReminderKind::RemoteWork => self
                    .runtime_store
                    .remote_room_work(&reminder.ref_id)
                    .await?
                    .is_some_and(|work| {
                        work.owner == Some(PeerOwner::RemoteLead) && work.state != "accepted"
                    }),
                BotReminderKind::PeerWork => self
                    .runtime_store
                    .peer_control(&reminder.ref_id)
                    .await?
                    .is_some_and(|control| control.owner == PeerOwner::HostLead),
                // What happened stays true.
                BotReminderKind::MergeBatch => true,
            };
            if keep {
                current_reminders.push(reminder);
            } else {
                self.runtime_store
                    .consume_bot_reminder(&reminder.id)
                    .await?;
            }
        }
        if updates.is_empty() && current_reminders.is_empty() {
            return Ok(None);
        }
        let source_chat = wakes
            .first()
            .map(|wake| wake.chat_id.clone())
            .or_else(|| {
                current_reminders
                    .first()
                    .map(|reminder| reminder.chat_id.clone())
            })
            .unwrap_or_else(|| chat.clone());
        let first_created = wakes
            .iter()
            .map(|wake| wake.created_at)
            .chain(current_reminders.iter().map(|reminder| reminder.created_at))
            .min()
            .unwrap_or(now);
        let mut opening = match self.bot_wakes.opening.remove(&chat) {
            Some(opening) => opening,
            None => {
                if !self.management_agent.named_is_active(&chat) {
                    if let Err(error) = self.instruct(bot, &chat).await {
                        self.block_chat(
                            &source_chat,
                            &bot.id,
                            &wakes,
                            &current_reminders,
                            &error.to_string(),
                        )
                        .await?;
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
                } else if now - *opening.free_since.get_or_insert(now) >= SETTLE_FOR {
                    let mut about: Vec<_> = current_reminders.iter().map(reminder_item).collect();
                    let (text, used_wakes) = if updates.is_empty() {
                        (compose_reminders(&current_reminders), 0)
                    } else {
                        let mut open = self
                            .runtime_store
                            .unaccepted_bot_work(Some(&bot.id))
                            .await?;
                        open.retain(|item| {
                            !updates.iter().any(|told| told.assignment.id == item.id)
                        });
                        let ids: Vec<&str> = open.iter().map(|item| &*item.id).collect();
                        let messages = self.runtime_store.room_messages_of_work(&ids).await?;
                        let also = also_unaccepted(&open, &messages, now);
                        let (wake_text, used) = compose(&updates, &also);
                        about = updates[..used]
                            .iter()
                            .map(worker_item)
                            .chain(about)
                            .collect();
                        (merge_reminders(wake_text, &current_reminders), used)
                    };
                    let reminder_ids: Vec<String> = current_reminders
                        .iter()
                        .map(|item| item.id.clone())
                        .collect();
                    let batch = uuid::Uuid::new_v4().to_string();
                    self.runtime_store
                        .claim_bot_wakes(&current[..used_wakes], &batch, now)
                        .await?;
                    if let Err(error) = self
                        .runtime_store
                        .claim_bot_reminders(&reminder_ids, &batch, now)
                        .await
                    {
                        self.runtime_store.finish_bot_wakes(&batch, false).await?;
                        return Err(error);
                    }
                    let agent_changes = match self.prepare_lead_agent_changes(&bot.id, &chat).await
                    {
                        Ok(prepared) => prepared,
                        Err(error) => {
                            tracing::warn!("Agent changes were not added to the Bot wake: {error}");
                            None
                        }
                    };
                    let mut text = text;
                    let quota_ids = self
                        .add_quota_alerts(
                            &mut text,
                            &bot.id,
                            &[&chat, &source_chat],
                            now,
                            &mut about,
                        )
                        .await;
                    if let Some(prepared) = &agent_changes {
                        super::agent_changes_note::append(&mut text, prepared);
                    }
                    let sent = self.management_agent.prompt_wake(
                        &generation,
                        text,
                        wake_summary::wake(about),
                    );
                    let delivered = sent.is_ok();
                    if !quota_ids.is_empty() {
                        if let Err(error) = self
                            .runtime_store
                            .finish_quota_threshold_alerts(&quota_ids, delivered)
                            .await
                        {
                            tracing::warn!("told quota alerts were not saved: {error}");
                        }
                    }
                    self.runtime_store
                        .finish_bot_wakes(&batch, delivered)
                        .await?;
                    self.runtime_store
                        .finish_bot_reminders(&batch, delivered)
                        .await?;
                    if delivered {
                        if let Some(prepared) = agent_changes {
                            if let Err(error) = self.commit_lead_agent_changes(prepared).await {
                                tracing::warn!(
                                "Agent changes were sent but their snapshot was not saved: {error}"
                            );
                            }
                        }
                        self.notice_management_session(&chat).await;
                        for reminder in &current_reminders {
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
                self.block_chat(&source_chat, &bot.id, &wakes, &current_reminders, &error)
                    .await?;
                self.bot_wakes.retry.insert(chat, now + RETRY_AFTER);
                return Ok(Some(now + RETRY_AFTER));
            }
            _ => opening.free_since = None,
        }
        if now - first_created > SAY_BLOCKED_AFTER {
            let problem = opening.delivery.problem.clone();
            self.block_chat(
                &source_chat,
                &bot.id,
                &wakes,
                &current_reminders,
                problem.as_deref().unwrap_or("The chat stayed busy."),
            )
            .await?;
        }
        self.bot_wakes.opening.insert(chat, opening);
        Ok(watch)
    }
}
