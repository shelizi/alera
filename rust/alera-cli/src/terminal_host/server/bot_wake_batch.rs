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
    BotReminder, BotReminderKind, BotWake, BotWakeCause, ManagementBot, ManagementBots, PeerOwner,
    QuotaThresholdAlert,
};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Urgent notices retain the short collection window for workers ending together.
const COLLECT_FOR: Duration = Duration::seconds(10);
const QUIET_FOR: Duration = Duration::minutes(30);
const WORKER_UPDATE_FOR: Duration = Duration::seconds(25);
/// What the user did at a Terminal is often followed by the report about it,
/// and one message for both costs one turn.
const TYPED_FOR: Duration = Duration::minutes(2);

pub(in crate::terminal_host::server) fn quiet_wake(wake: &BotWake, is_lead: bool) -> bool {
    is_lead
        && matches!(
            wake.cause,
            BotWakeCause::Stalled
                | BotWakeCause::LongRunning
                | BotWakeCause::Unaccepted
                | BotWakeCause::Answered
                | BotWakeCause::Progress
        )
}

fn quiet_reminder(reminder: &BotReminder, is_lead: bool) -> bool {
    is_lead && reminder.kind == BotReminderKind::Todo
}

fn quiet_quota(alert: &QuotaThresholdAlert) -> bool {
    if alert.is_recovery() {
        return alert.is_unconfirmed_recovery();
    }
    alert.is_use_up()
        || matches!(
            alert.dedupe_key.rsplit(':').next(),
            Some("75" | "50" | "25" | "10")
        )
}

#[derive(Default)]
pub(super) struct PendingWakes {
    pub(super) wakes: Vec<BotWake>,
    pub(super) reminders: Vec<BotReminder>,
    pub(super) quota: Vec<QuotaThresholdAlert>,
}

impl PendingWakes {
    pub(super) fn extend(&mut self, other: Self) {
        self.wakes.extend(other.wakes);
        self.reminders.extend(other.reminders);
        self.quota.extend(other.quota);
    }

    fn timings(&self, is_lead: bool) -> impl Iterator<Item = (DateTime<Utc>, Duration, bool)> + '_ {
        let delay = |quiet| if quiet { QUIET_FOR } else { COLLECT_FOR };
        self.wakes
            .iter()
            .map(move |wake| {
                let quiet = quiet_wake(wake, is_lead);
                let wait = match wake.cause {
                    BotWakeCause::UserTyped
                    | BotWakeCause::TerminalAnswered
                    | BotWakeCause::UnconfirmedInput => TYPED_FOR,
                    BotWakeCause::Answered | BotWakeCause::Progress if quiet => WORKER_UPDATE_FOR,
                    _ => delay(quiet),
                };
                (wake.created_at, wait, quiet)
            })
            .chain(self.reminders.iter().map(move |reminder| {
                (
                    reminder.created_at,
                    delay(quiet_reminder(reminder, is_lead)),
                    quiet_reminder(reminder, is_lead),
                )
            }))
            .chain(self.quota.iter().map(|alert| {
                let wait = if quiet_quota(alert) {
                    QUIET_FOR
                } else {
                    Duration::zero()
                };
                (alert.created_at, wait, quiet_quota(alert))
            }))
    }

    pub(super) fn first_created(&self) -> Option<DateTime<Utc>> {
        self.timings(false).map(|(created, _, _)| created).min()
    }

    pub(super) fn due(&self, is_lead: bool) -> Option<DateTime<Utc>> {
        self.timings(is_lead)
            .map(|(created, wait, _)| created + wait)
            .min()
    }

    pub(super) fn quiet_due(&self, is_lead: bool) -> Option<DateTime<Utc>> {
        self.timings(is_lead)
            .filter_map(|(created, wait, quiet)| quiet.then_some(created + wait))
            .min()
    }

    pub(super) fn urgent_due(&self, is_lead: bool) -> Option<DateTime<Utc>> {
        self.timings(is_lead)
            .filter_map(|(created, wait, quiet)| (!quiet).then_some(created + wait))
            .min()
    }

    pub(super) fn take_quiet(&mut self) -> Self {
        Self {
            wakes: self
                .wakes
                .extract_if(.., |wake| quiet_wake(wake, true))
                .collect(),
            reminders: self
                .reminders
                .extract_if(.., |reminder| quiet_reminder(reminder, true))
                .collect(),
            quota: self
                .quota
                .extract_if(.., |alert| quiet_quota(alert))
                .collect(),
        }
    }
}

pub(in crate::terminal_host::server) struct WakeClaim {
    batch_id: String,
    quota_ids: Vec<String>,
    has_wakes: bool,
    has_reminders: bool,
    bot_id: String,
}

impl ServerActor {
    pub(super) async fn pending_bot_wakes(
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
        is_lead: bool,
        now: DateTime<Utc>,
    ) -> Result<Vec<Update>> {
        let store = &self.runtime_store;
        let mut updates = Vec::new();
        let mut current = Vec::new();
        // Urgent notices get the available space before informational updates.
        pending
            .wakes
            .sort_by_key(|wake| (quiet_wake(wake, is_lead), wake.created_at));
        for wake in std::mem::take(&mut pending.wakes) {
            let work = store.bot_assignment(&wake.assignment_id).await?;
            let Some(assignment) = work.filter(|work| wake.is_current(work)) else {
                store.consume_bot_wake(&wake.id).await?;
                continue;
            };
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
        pending
            .reminders
            .sort_by_key(|reminder| (quiet_reminder(reminder, is_lead), reminder.created_at));
        pending
            .quota
            .sort_by_key(|alert| (quiet_quota(alert), alert.created_at));
        Ok(updates)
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
        Ok(WakeClaim {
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
        wakes.and(reminders).and(quota)
    }

    /// A user turn can carry already queued quiet notices to the lead.
    /// The caller finishes the claim after the prompt is accepted or refused.
    pub(in crate::terminal_host::server) async fn append_quiet_wakes(
        &self,
        text: &mut String,
        chat: &str,
        reader: Option<&str>,
        now: DateTime<Utc>,
    ) -> Option<WakeClaim> {
        let (appendix, claim) = self
            .quiet_wake_appendix(text.len(), chat, reader, now)
            .await?;
        text.push_str(&appendix);
        Some(claim)
    }

    pub(in crate::terminal_host::server) async fn quiet_wake_appendix(
        &self,
        text_len: usize,
        chat: &str,
        reader: Option<&str>,
        now: DateTime<Utc>,
    ) -> Option<(String, WakeClaim)> {
        match self
            .prepare_quiet_wake_appendix(text_len, chat, reader, now)
            .await
        {
            Ok(result) => result,
            Err(error) => {
                tracing::warn!("Quiet notices were not added to the lead's message: {error}");
                None
            }
        }
    }

    async fn prepare_quiet_wake_appendix(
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
            batch.extend(pending.take_quiet());
        }
        let updates = self
            .current_wake_updates(&mut batch, &all, bot, true, now)
            .await?;
        if batch.first_created().is_none() {
            return Ok(None);
        }
        let (notes, _, used) = self
            .compose_wake(&batch, &updates, &lead_id, now, true)
            .await?;
        let appendix = format!(
            "\n\n[Alera] Pending notices for context while you handle this request:\n{notes}"
        );
        if text_len + appendix.len() > MAX_PROMPT_BYTES {
            return Ok(None);
        }
        let claim = self.claim_wake_batch(&batch, used, &lead_id, now).await?;
        Ok(Some((appendix, claim)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::runtime::BotWakeState;

    fn wake(cause: BotWakeCause, now: DateTime<Utc>) -> BotWake {
        BotWake {
            id: String::new(),
            assignment_id: String::new(),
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
        }
    }

    #[test]
    fn quiet_worker_updates_share_a_batch_and_urgent_reports_keep_their_due_time() {
        let now = Utc::now();
        let mut pending = PendingWakes {
            wakes: vec![
                wake(BotWakeCause::Answered, now),
                wake(BotWakeCause::Progress, now + Duration::seconds(2)),
            ],
            ..Default::default()
        };
        assert_eq!(pending.due(true), Some(now + WORKER_UPDATE_FOR));
        assert_eq!(pending.urgent_due(true), None);
        pending
            .wakes
            .push(wake(BotWakeCause::Reported, now + Duration::seconds(2)));
        assert_eq!(
            pending.due(true),
            Some(now + Duration::seconds(2) + COLLECT_FOR)
        );
        let quiet = pending.take_quiet();
        assert_eq!(quiet.wakes.len(), 2);
        assert_eq!(pending.wakes[0].cause, BotWakeCause::Reported);
    }
}
