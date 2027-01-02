//! Collects queued notices, validates them against live work, and claims the
//! exact contents of a prompt before sending it.
use super::super::bot_reminder_message::{compose_reminders, merge_reminders};
use super::super::bot_unaccepted_work::also_unaccepted;
use super::super::bot_wake_message::{compose, Update, CLOSING};
use super::super::wake_summary::{quota_items, reminder_item, worker_item};
use super::super::ServerActor;
use crate::management_room_mcp::message_link;
use crate::terminal_host::protocol::event;
use alera_core::management_acp::MAX_PROMPT_BYTES;
use alera_core::runtime::{
    BotAssignmentState, BotReminder, BotReminderKind, BotWake, BotWakeCause, LeadTodoStatus,
    LeadWake, ManagementBot, ManagementBots, PeerOwner, QuotaThresholdAlert,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[path = "bot_wake_tiers.rs"]
mod tiers;

pub(in crate::terminal_host::server) use tiers::{can_wait, LeadView, PendingWakes, Tier};

/// An answer this short that asks nothing only says a message was read.
const ACK_CHARS: usize = 200;

fn asks(text: &str) -> bool {
    text.contains(['?', '\u{ff1f}'])
}

/// A later notice about the same work makes this one old news.
fn passing(wake: &BotWake, view: &LeadView) -> bool {
    matches!(
        wake.cause,
        BotWakeCause::Progress
            | BotWakeCause::LongRunning
            | BotWakeCause::Stalled
            | BotWakeCause::Unaccepted
    ) || wake.cause == BotWakeCause::Answered && view.acks.contains(&wake.id)
}

/// Whether it says how the work stands, and not something that happened.
fn tells_state(wake: &BotWake) -> bool {
    !matches!(
        wake.cause,
        BotWakeCause::Shared
            | BotWakeCause::Undelivered
            | BotWakeCause::UserTyped
            | BotWakeCause::TerminalAnswered
            | BotWakeCause::UnconfirmedInput
            | BotWakeCause::HandedOverResumed
    )
}

fn superseded(at: usize, wakes: &[BotWake], view: &LeadView) -> bool {
    let wake = &wakes[at];
    view.is_lead
        && passing(wake, view)
        && wakes.iter().enumerate().any(|(other, newer)| {
            other != at
                && newer.assignment_id == wake.assignment_id
                && tells_state(newer)
                && (!passing(newer, view) || (newer.created_at, other) > (wake.created_at, at))
        })
}

/// The reset a threshold alert was about has passed.
fn reset_passed(key: &str, now: DateTime<Utc>) -> bool {
    key.rsplit_once(":reset:")
        .and_then(|(_, minute)| minute.parse::<i64>().ok())
        .is_some_and(|minute| (minute + 1) * 60_000 <= now.timestamp_millis())
}

pub(in crate::terminal_host::server) struct WakeClaim {
    batch_id: String,
    quota_ids: Vec<String>,
    has_wakes: bool,
    has_reminders: bool,
    logged: bool,
    bot_id: String,
}

impl ServerActor {
    pub(in crate::terminal_host::server) async fn pending_bot_wakes(
        &self,
    ) -> Result<BTreeMap<(String, String), PendingWakes>> {
        let store = &self.runtime_store;
        let mut chats = BTreeMap::<_, PendingWakes>::new();
        for wake in store.queued_bot_wakes().await? {
            chats
                .entry((wake.bot_id.clone(), wake.chat_id.clone()))
                .or_default()
                .wakes
                .push(wake);
        }
        for reminder in store.queued_bot_reminders().await? {
            chats
                .entry((reminder.bot_id.clone(), reminder.chat_id.clone()))
                .or_default()
                .reminders
                .push(reminder);
        }
        for alert in store.queued_quota_threshold_alerts().await? {
            chats
                .entry((alert.bot_id.clone(), alert.chat_id.clone()))
                .or_default()
                .quota
                .push(alert);
        }
        Ok(chats)
    }

    /// What the tiers of the lead's notices depend on, as things stand now.
    pub(in crate::terminal_host::server) async fn lead_view(
        &self,
        bot: &str,
        wakes: &[BotWake],
        reminders: &[BotReminder],
    ) -> Result<LeadView> {
        let store = &self.runtime_store;
        let mut view = LeadView {
            is_lead: true,
            delay: store.lead_report_delay().await?,
            ..Default::default()
        };
        view.others_running = store.open_bot_assignments().await?.iter().any(|item| {
            item.bot_id == bot
                && matches!(
                    item.state,
                    BotAssignmentState::Preparing | BotAssignmentState::Running
                )
        });
        view.todo_waits = store
            .lead_todos(bot)
            .await?
            .into_iter()
            .filter(|todo| todo.status != LeadTodoStatus::Completed)
            .filter_map(|todo| todo.wait_for_assignment_id)
            .collect();
        let mut reports = 0;
        for wake in wakes {
            if wake.cause == BotWakeCause::Reported {
                let work = store.bot_assignment(&wake.assignment_id).await?;
                reports += i64::from(work.is_some_and(|work| wake.is_current(&work)));
            } else if wake.cause == BotWakeCause::Answered {
                if self.only_acknowledges(wake).await? {
                    view.acks.insert(wake.id.clone());
                }
            }
        }
        let mut remote = Vec::new();
        for reminder in reminders {
            if reminder.kind != BotReminderKind::RemoteWork {
                continue;
            }
            if let Some(work) = store.remote_room_work(&reminder.ref_id).await? {
                reports += i64::from(work.state == "reported");
                remote.push((reminder.ref_id.clone(), work.state));
            }
        }
        view.reports_full = reports >= view.delay.report_count;
        for (command, state) in remote {
            let tier = match state.as_str() {
                "needsInput" | "failed" | "lost" | "uncertain" => Tier::Now,
                "reported" => view.report_tier(&command),
                _ => Tier::Merge,
            };
            view.remote.insert(command, tier);
        }
        Ok(view)
    }

    /// When it cannot be told, the answer counts as one the lead wants.
    async fn only_acknowledges(&self, wake: &BotWake) -> Result<bool> {
        let store = &self.runtime_store;
        let Some(answer) = &wake.message_id else {
            return Ok(false);
        };
        let Some(answer) = store.room_message(answer).await? else {
            return Ok(false);
        };
        if answer.text.chars().count() > ACK_CHARS || asks(&answer.text) {
            return Ok(false);
        }
        let Some(asked) = &answer.reply_to else {
            return Ok(false);
        };
        let asked = store.room_message(asked).await?;
        Ok(asked.is_some_and(|asked| !asks(&asked.text)))
    }

    pub(super) async fn block_wake_batch(
        &self,
        pending: &PendingWakes,
        reason: &str,
    ) -> Result<()> {
        let store = &self.runtime_store;
        let mut bots = BTreeSet::new();
        let mut sources = BTreeSet::new();
        for wake in &pending.wakes {
            if wake.blocked_reason.as_deref() != Some(reason) && sources.insert(&wake.chat_id) {
                store.block_bot_wakes(&wake.chat_id, reason).await?;
                bots.insert(&wake.bot_id);
            }
        }
        sources.clear();
        for reminder in &pending.reminders {
            if reminder.blocked_reason.as_deref() != Some(reason)
                && sources.insert(&reminder.chat_id)
            {
                store.block_bot_reminders(&reminder.chat_id, reason).await?;
                bots.insert(&reminder.bot_id);
            }
        }
        let alerts: Vec<_> = pending
            .quota
            .iter()
            .filter(|alert| alert.blocked_reason.as_deref() != Some(reason))
            .map(|alert| {
                bots.insert(&alert.bot_id);
                alert.id.clone()
            })
            .collect();
        if !alerts.is_empty() {
            store.block_quota_threshold_alerts(&alerts, reason).await?;
        }
        for bot in bots {
            self.broadcast_authenticated_local(event("botWorkChanged", json!({"botId":bot})));
        }
        Ok(())
    }

    pub(super) async fn current_wake_updates(
        &self,
        pending: &mut PendingWakes,
        all: &ManagementBots,
        bot: &ManagementBot,
        now: DateTime<Utc>,
    ) -> Result<Vec<Update>> {
        let store = &self.runtime_store;
        let mut updates = Vec::new();
        let mut current = Vec::new();
        let view = pending.view.clone();
        // Urgent notices get the available space before informational updates.
        pending.wakes.sort_by_key(|wake| {
            let tier = view.is_lead.then(|| view.wake_tier(wake));
            (tier, wake.created_at)
        });
        for wake in std::mem::take(&mut pending.wakes) {
            let work = store.bot_assignment(&wake.assignment_id).await?;
            let Some(assignment) = work.filter(|work| wake.is_current(work)) else {
                store.consume_bot_wake(&wake.id).await?;
                continue;
            };
            if view.acks.contains(&wake.id) && assignment.state != BotAssignmentState::Running {
                store.consume_bot_wake(&wake.id).await?;
                continue;
            }
            let Some(detail) = self.wake_detail(&wake, &assignment, now).await? else {
                continue;
            };
            let project = store.find_project(&assignment.project_id).await?;
            let full_report = if matches!(
                wake.cause,
                BotWakeCause::Reported | BotWakeCause::CheckRequested
            ) || (assignment.is_external()
                && wake.cause == BotWakeCause::Failed)
            {
                store.assignment_full_report(&wake.assignment_id).await?
            } else {
                None
            };
            let risk_paths = match wake.cause {
                BotWakeCause::Reported | BotWakeCause::CheckRequested | BotWakeCause::Failed => {
                    self.external_risk_paths(&assignment).await
                }
                _ => Vec::new(),
            };
            updates.push(Update {
                risk_paths,
                assignment,
                cause: wake.cause,
                detail,
                continues: store
                    .continued_assignments(&[&wake.assignment_id])
                    .await?
                    .remove(&wake.assignment_id),
                from_user: store.user_messages_since_told(&wake.assignment_id).await?,
                link: store
                    .room_messages_of_work(&[&wake.assignment_id])
                    .await?
                    .remove(&wake.assignment_id)
                    .map(|id| message_link(&id)),
                project: project.map_or_else(|| "Removed project".into(), |project| project.name),
                full_report,
            });
            current.push(wake);
        }
        // One work is told with its newest state.
        let old: Vec<bool> = (0..current.len())
            .map(|at| superseded(at, &current, &view))
            .collect();
        for (wake, old) in current.iter().zip(&old) {
            if *old {
                store.consume_bot_wake(&wake.id).await?;
            }
        }
        let mut kept = old.iter().map(|old| !old);
        current.retain(|_| kept.next().unwrap_or(true));
        let mut kept = old.iter().map(|old| !old);
        updates.retain(|_| kept.next().unwrap_or(true));
        pending.wakes = current;
        // Two notices about the same work must not both quote the user.
        let mut quoted = BTreeSet::new();
        for update in &mut updates {
            if !update.from_user.is_empty() && !quoted.insert(update.assignment.id.clone()) {
                update.from_user.clear();
            }
        }

        for reminder in std::mem::take(&mut pending.reminders) {
            let keep = match reminder.kind {
                BotReminderKind::Schedule => all
                    .schedules
                    .iter()
                    .any(|item| item.id == reminder.ref_id && item.bot_id == bot.id),
                BotReminderKind::Todo => {
                    self.is_todo_reminder_current(&reminder.ref_id, &bot.id, &reminder.dedupe_key)
                        .await?
                }
                BotReminderKind::IdleDispatch => self
                    .idle_dispatch_pending(&reminder.bot_id)
                    .await
                    .unwrap_or(false),
                BotReminderKind::RemoteWork => store
                    .remote_room_work(&reminder.ref_id)
                    .await?
                    .is_some_and(|work| {
                        work.owner == Some(PeerOwner::RemoteLead) && work.state != "accepted"
                    }),
                BotReminderKind::PeerWork => store
                    .peer_control(&reminder.ref_id)
                    .await?
                    .is_some_and(|control| control.owner == PeerOwner::HostLead),
                // What happened stays true.
                BotReminderKind::MergeBatch => true,
                BotReminderKind::DiskSpace => true,
            };
            if keep {
                pending.reminders.push(reminder);
            } else {
                store.consume_bot_reminder(&reminder.id).await?;
            }
        }
        pending.reminders.sort_by_key(|reminder| {
            let tier = view.is_lead.then(|| view.reminder_tier(reminder));
            (tier, reminder.created_at)
        });
        self.retire_old_quota_alerts(&mut pending.quota, now)
            .await?;
        Ok(updates)
    }

    fn quota_alert_is_stale(at: usize, alerts: &[QuotaThresholdAlert], now: DateTime<Utc>) -> bool {
        let alert = &alerts[at];
        if alert.is_recovery() || alert.is_use_up() {
            return false;
        }
        let period_of = alert
            .dedupe_key
            .rsplit_once(':')
            .map_or_else(String::new, |(period, _)| period.to_owned());
        if reset_passed(&period_of, now) {
            return true;
        }
        // Early run-out warnings are independent of percentage threshold crossings.
        if alert.is_run_out() {
            return false;
        }
        alerts[at + 1..].iter().any(|newer| {
            !newer.is_recovery()
                && !newer.is_use_up()
                && !newer.is_run_out()
                && newer
                    .dedupe_key
                    .rsplit_once(':')
                    .is_some_and(|(period, _)| period == period_of)
        })
    }

    /// An alert that a newer one of its period replaced, or whose reset has
    /// passed, is not sent.
    async fn retire_old_quota_alerts(
        &self,
        alerts: &mut Vec<QuotaThresholdAlert>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        alerts.sort_by_key(|alert| alert.created_at);
        let old: Vec<bool> = (0..alerts.len())
            .map(|at| Self::quota_alert_is_stale(at, alerts, now))
            .collect();
        let ids: Vec<String> = alerts
            .iter()
            .zip(&old)
            .filter_map(|(alert, old)| old.then(|| alert.id.clone()))
            .collect();
        if ids.is_empty() {
            return Ok(());
        }
        let store = &self.runtime_store;
        store.claim_quota_threshold_alerts(&ids, now).await?;
        store.finish_quota_threshold_alerts(&ids, true).await?;
        let mut kept = old.iter().map(|old| !old);
        alerts.retain(|_| kept.next().unwrap_or(true));
        Ok(())
    }

    pub(super) async fn compose_wake(
        &self,
        pending: &PendingWakes,
        updates: &[Update],
        bot_id: &str,
        now: DateTime<Utc>,
        for_user_turn: bool,
    ) -> Result<(String, Vec<Value>, usize)> {
        let mut about: Vec<_> = pending.reminders.iter().map(reminder_item).collect();
        let (mut text, used) = if updates.is_empty() {
            if pending.reminders.is_empty() || for_user_turn {
                (String::new(), 0)
            } else {
                (compose_reminders(&pending.reminders), 0)
            }
        } else {
            let also = if for_user_turn {
                String::new()
            } else {
                let store = &self.runtime_store;
                let mut open = store.unaccepted_bot_work(Some(bot_id)).await?;
                open.retain(|item| !updates.iter().any(|told| told.assignment.id == item.id));
                let ids: Vec<&str> = open.iter().map(|item| item.id.as_str()).collect();
                let messages = store.room_messages_of_work(&ids).await?;
                also_unaccepted(&open, &messages, now)
            };
            let (text, used) = compose(updates, &also);
            about = updates[..used]
                .iter()
                .map(worker_item)
                .chain(about)
                .collect();
            (text, used)
        };
        if !updates.is_empty() || for_user_turn {
            text = merge_reminders(text, &pending.reminders);
        }
        if for_user_turn && !updates.is_empty() {
            text.truncate(text.len() - CLOSING.len());
        }
        if !pending.quota.is_empty() {
            let quota_only = text.is_empty() && !for_user_turn;
            text.push_str(if quota_only {
                "[Alera] Quota alert. This message was sent by Alera, not by the user.\n"
            } else {
                "\n\nQuota changes for your next dispatch plans:"
            });
            for alert in &pending.quota {
                text.push('\n');
                text.push_str(&alert.body);
                about.extend(quota_items(&alert.body));
            }
            if quota_only {
                text.push_str("\nAdjust upcoming dispatch plans accordingly. If no action is needed right now, answer only with: ALERA_OK");
            }
        }
        Ok((text, about, used))
    }

    pub(super) async fn claim_wake_batch(
        &self,
        pending: &PendingWakes,
        used_wakes: usize,
        bot_id: &str,
        about: &[Value],
        user_turn: bool,
        now: DateTime<Utc>,
    ) -> Result<WakeClaim> {
        let store = &self.runtime_store;
        let batch_id = uuid::Uuid::new_v4().to_string();
        let wake_ids: Vec<_> = pending.wakes[..used_wakes]
            .iter()
            .map(|wake| wake.id.clone())
            .collect();
        let reminder_ids: Vec<_> = pending
            .reminders
            .iter()
            .map(|reminder| reminder.id.clone())
            .collect();
        let quota_ids: Vec<_> = pending.quota.iter().map(|alert| alert.id.clone()).collect();
        if !wake_ids.is_empty() {
            store.claim_bot_wakes(&wake_ids, &batch_id, now).await?;
        }
        if let Err(error) = store
            .claim_bot_reminders(&reminder_ids, &batch_id, now)
            .await
        {
            store.finish_bot_wakes(&batch_id, false).await?;
            return Err(error);
        }
        if !quota_ids.is_empty() {
            if let Err(error) = store.claim_quota_threshold_alerts(&quota_ids, now).await {
                store.finish_bot_wakes(&batch_id, false).await?;
                store.finish_bot_reminders(&batch_id, false).await?;
                return Err(error);
            }
        }
        let mut logged = false;
        if pending.view.is_lead {
            let mut causes = BTreeMap::new();
            for kind in about.iter().filter_map(|item| item["kind"].as_str()) {
                *causes.entry(kind.to_owned()).or_insert(0) += 1;
            }
            let wake = LeadWake {
                sent_at: now,
                reason: if user_turn {
                    "userTurn".to_owned()
                } else {
                    pending.reason(now).to_owned()
                },
                notices: (wake_ids.len() + reminder_ids.len() + quota_ids.len()) as i64,
                causes,
            };
            // The record is for reading only, and must not hold a notice back.
            match store.record_lead_wake(&batch_id, bot_id, &wake).await {
                Ok(()) => logged = true,
                Err(error) => tracing::warn!("the wake of the lead was not recorded: {error}"),
            }
        }
        Ok(WakeClaim {
            logged,
            batch_id,
            quota_ids,
            has_wakes: !wake_ids.is_empty(),
            has_reminders: !reminder_ids.is_empty(),
            bot_id: bot_id.to_owned(),
        })
    }

    pub(in crate::terminal_host::server) async fn finish_wake_batch(
        &self,
        claim: WakeClaim,
        delivered: bool,
    ) -> Result<()> {
        let store = &self.runtime_store;
        if claim.logged && !delivered {
            if let Err(error) = store.drop_lead_wake(&claim.batch_id).await {
                tracing::warn!("a refused wake stayed recorded: {error}");
            }
        }
        // Attempt each write even if a different notice type could not be saved.
        let wakes = if claim.has_wakes {
            store.finish_bot_wakes(&claim.batch_id, delivered).await
        } else {
            Ok(())
        };
        let reminders = if claim.has_reminders {
            store.finish_bot_reminders(&claim.batch_id, delivered).await
        } else {
            Ok(())
        };
        let quota = if claim.quota_ids.is_empty() {
            Ok(())
        } else {
            store
                .finish_quota_threshold_alerts(&claim.quota_ids, delivered)
                .await
        };
        self.broadcast_authenticated_local(event("botWorkChanged", json!({"botId":claim.bot_id})));
        if claim.has_wakes {
            // Cards no longer say that their report waits.
            self.notice_room(None);
        }
        wakes.and(reminders).and(quota)
    }

    /// A turn of the user carries all that waits for the lead.
    /// The caller finishes the claim after the prompt is accepted or refused.
    pub(in crate::terminal_host::server) async fn append_pending_wakes(
        &self,
        text: &mut String,
        chat: &str,
        reader: Option<&str>,
        now: DateTime<Utc>,
    ) -> Option<WakeClaim> {
        let (appendix, claim) = self
            .pending_wake_appendix(text.len(), chat, reader, now)
            .await?;
        text.push_str(&appendix);
        Some(claim)
    }

    pub(in crate::terminal_host::server) async fn pending_wake_appendix(
        &self,
        text_len: usize,
        chat: &str,
        reader: Option<&str>,
        now: DateTime<Utc>,
    ) -> Option<(String, WakeClaim)> {
        match self
            .prepare_pending_wake_appendix(text_len, chat, reader, now)
            .await
        {
            Ok(result) => result,
            Err(error) => {
                tracing::warn!("Waiting notices were not added to the lead's message: {error}");
                None
            }
        }
    }

    async fn prepare_pending_wake_appendix(
        &self,
        text_len: usize,
        chat: &str,
        reader: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<Option<(String, WakeClaim)>> {
        if !self.bot_wakes.enabled {
            return Ok(None);
        }
        let Some(lead_id) = self.runtime_store.room_state().await?.lead_bot_id else {
            return Ok(None);
        };
        if reader.is_some_and(|reader| reader != lead_id) {
            return Ok(None);
        }
        let all = self
            .bots()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let Some(bot) = all
            .bot(&lead_id)
            .filter(|bot| !bot.archived && bot.own_session_ids.iter().any(|id| id == chat))
        else {
            return Ok(None);
        };
        let mut batch = PendingWakes::default();
        for ((bot_id, _), mut pending) in self.pending_bot_wakes().await? {
            if bot_id != lead_id {
                continue;
            }
            // A timer goes on its own, so that its run is noted.
            pending
                .reminders
                .retain(|reminder| reminder.kind != BotReminderKind::Schedule);
            batch.extend(pending);
        }
        batch.view = self
            .lead_view(&lead_id, &batch.wakes, &batch.reminders)
            .await?;
        let updates = self
            .current_wake_updates(&mut batch, &all, bot, now)
            .await?;
        if batch.first_created().is_none() {
            return Ok(None);
        }
        let (notes, about, used) = self
            .compose_wake(&batch, &updates, &lead_id, now, true)
            .await?;
        let appendix = format!(
            "\n\n[Alera] Pending notices for context while you handle this request:\n{notes}"
        );
        if text_len + appendix.len() > MAX_PROMPT_BYTES {
            return Ok(None);
        }
        let claim = self
            .claim_wake_batch(&batch, used, &lead_id, &about, true, now)
            .await?;
        Ok(Some((appendix, claim)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::runtime::BotWakeState;
    use chrono::Duration;

    fn wake(cause: BotWakeCause, now: DateTime<Utc>) -> BotWake {
        BotWake {
            id: format!("{cause:?}"),
            assignment_id: "a".into(),
            bot_id: String::new(),
            chat_id: String::new(),
            cause,
            turn_sequence: 1,
            state: BotWakeState::Queued,
            batch_id: None,
            blocked_reason: None,
            message_id: None,
            created_at: now,
            sent_at: None,
            hurried: false,
        }
    }

    #[test]
    fn a_newer_state_of_one_work_replaces_progress_and_not_events() {
        let now = Utc::now();
        let view = LeadView {
            is_lead: true,
            ..Default::default()
        };
        let wakes = [
            wake(BotWakeCause::Progress, now),
            wake(BotWakeCause::Reported, now + Duration::seconds(1)),
            wake(BotWakeCause::UserTyped, now),
        ];
        assert!(superseded(0, &wakes, &view));
        assert!(!superseded(1, &wakes, &view));
        assert!(!superseded(2, &wakes, &view));
    }

    #[test]
    fn a_passed_reset_is_old_news() {
        let now = Utc::now();
        let minute = now.timestamp_millis() / 60_000;
        assert!(reset_passed(
            &format!("codex:a:w:reset:{}", minute - 2),
            now
        ));
        assert!(!reset_passed(
            &format!("codex:a:w:reset:{}", minute + 2),
            now
        ));
        assert!(!reset_passed("codex:a:w:none", now));
    }

    #[test]
    fn run_out_alert_is_not_retired_by_threshold_crossing_and_expires_after_reset() {
        let now = Utc::now();
        let minute = now.timestamp_millis() / 60_000;
        let alert = |key: String, offset_secs: i64| QuotaThresholdAlert {
            id: key.clone(),
            bot_id: String::new(),
            chat_id: String::new(),
            dedupe_key: key,
            body: String::new(),
            state: BotWakeState::Queued,
            blocked_reason: None,
            created_at: now + Duration::seconds(offset_secs),
            sent_at: None,
        };
        let future = format!("codex:a:w:reset:{}", minute + 10);
        let alerts = [
            alert(format!("{future}:75"), 0),
            alert(format!("{future}:runOut"), 1),
            alert(format!("{future}:50"), 2),
        ];
        assert!(ServerActor::quota_alert_is_stale(0, &alerts, now));
        assert!(!ServerActor::quota_alert_is_stale(1, &alerts, now));
        assert!(!ServerActor::quota_alert_is_stale(2, &alerts, now));

        let expired = [alert(format!("codex:a:w:reset:{}:runOut", minute - 5), 0)];
        assert!(ServerActor::quota_alert_is_stale(0, &expired, now));
    }
}
