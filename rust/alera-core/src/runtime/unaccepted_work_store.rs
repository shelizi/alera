//! Reports nobody has decided on. A Bot is reminded of each again and again,
//! unless it wrote down why the work cannot be accepted yet. Both belong to one
//! report, so the next one starts anew.
use super::{
    bot_assignment_models::{BotAssignment, BotAssignmentState},
    bot_assignment_store::{assignment, find},
    bot_wake_store::{enqueue, to_column, BotWakeCause},
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, Utc};
use std::collections::HashMap;

pub const MAX_OPEN_REASON_CHARS: usize = 500;
pub const REMIND_AFTER_MINUTES: i64 = 10;
pub const LONG_RUNNING_AFTER_MINUTES: i64 = 30;
const REMIND_MINUTES: std::ops::RangeInclusive<i64> = 5..=240;
const REMIND_KEY: &str = "bots.remindAfterMinutes";

/// A notice is unique by its turn, and a report can be brought up several
/// times. The number of the reminder stands above the turn of the report.
const TURN_BITS: u32 = 32;
pub(super) const TURN_MASK: i64 = (1 << TURN_BITS) - 1;

pub(super) const OPEN_REASON_TABLE: &str = "CREATE TABLE IF NOT EXISTS botOpenReasons (
    assignmentId TEXT PRIMARY KEY REFERENCES botAssignments(id) ON DELETE CASCADE,
    turnSequence INTEGER NOT NULL,
    reason TEXT NOT NULL,
    notedAt TEXT NOT NULL
);";

impl RuntimeStore {
    /// Reported work of a Bot, or of all of them, that it has neither accepted
    /// nor explained. Oldest first, without what the user gave out.
    pub async fn unaccepted_bot_work(&self, bot: Option<&str>) -> Result<Vec<BotAssignment>> {
        sqlx::query("SELECT * FROM botAssignments WHERE state='reported' AND botId<>'user' AND (?1 IS NULL OR botId=?1) AND NOT EXISTS(SELECT 1 FROM botOpenReasons WHERE assignmentId=botAssignments.id AND botOpenReasons.turnSequence=botAssignments.turnSequence) ORDER BY reportedAt,rowid")
            .bind(bot)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(assignment)
            .collect()
    }

    /// Why a Bot does not accept the current report yet.
    pub async fn note_open_reason(&self, id: &str, reason: &str, now: DateTime<Utc>) -> Result<()> {
        let reason = reason.trim();
        if reason.is_empty() || reason.chars().count() > MAX_OPEN_REASON_CHARS {
            bail!("Expected 1-{MAX_OPEN_REASON_CHARS} characters of reason");
        }
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let item = find(&mut tx, id).await?.context("Assignment not found")?;
        if item.state != BotAssignmentState::Reported {
            bail!("Only reported work waits to be accepted.");
        }
        sqlx::query("INSERT INTO botOpenReasons(assignmentId,turnSequence,reason,notedAt) VALUES(?,?,?,?) ON CONFLICT(assignmentId) DO UPDATE SET turnSequence=excluded.turnSequence,reason=excluded.reason,notedAt=excluded.notedAt")
            .bind(id)
            .bind(item.turn_sequence)
            .bind(reason)
            .bind(format_timestamp(now))
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE botWakes SET state='consumed' WHERE assignmentId=? AND state='queued' AND cause IN ('reported','unaccepted','checkRequested')")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// By assignment, only for reports that still wait.
    pub async fn open_reasons(&self, bot: &str) -> Result<HashMap<String, String>> {
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT a.id,r.reason FROM botAssignments a JOIN botOpenReasons r ON r.assignmentId=a.id AND r.turnSequence=a.turnSequence WHERE a.botId=? AND a.state='reported'")
            .bind(bot)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().collect())
    }

    /// Minutes until a Bot is reminded of a report, and then again.
    pub async fn remind_after_minutes(&self) -> Result<i64> {
        let saved = self.get_metadata(REMIND_KEY).await?;
        let saved = saved.and_then(|minutes| minutes.parse().ok());
        Ok(saved.filter(|minutes| REMIND_MINUTES.contains(minutes)).unwrap_or(REMIND_AFTER_MINUTES))
    }

    pub async fn set_remind_after_minutes(&self, minutes: i64) -> Result<()> {
        ensure!(REMIND_MINUTES.contains(&minutes), "Choose from 5 to 240 minutes.");
        sqlx::query("INSERT INTO runtimeMetadata(key,value,updatedAt) VALUES(?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updatedAt=excluded.updatedAt")
            .bind(REMIND_KEY)
            .bind(minutes.to_string())
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Reports nobody has decided on, each with the time from which its Bot
    /// was left alone with it: the report itself, or the last time Alera or the
    /// user brought it up. None
    /// while a notice about it is still on its way.
    pub async fn waiting_reports(&self) -> Result<Vec<(BotAssignment, Option<DateTime<Utc>>)>> {
        let mut waiting = Vec::new();
        for item in self.unaccepted_bot_work(None).await? {
            let (queued, last): (i64, Option<String>) = sqlx::query_as("SELECT COALESCE(SUM(state IN ('queued','sending')),0),MAX(CASE WHEN cause<>'reported' THEN COALESCE(sentAt,createdAt) END) FROM botWakes WHERE assignmentId=? AND cause IN ('reported','unaccepted','checkRequested') AND (turnSequence & ?)=?")
                .bind(&item.id)
                .bind(TURN_MASK)
                .bind(item.turn_sequence)
                .fetch_one(self.pool())
                .await?;
            let last = last.as_deref().map(parse_timestamp);
            let since = item.reported_at.unwrap_or(item.updated_at).max(last.unwrap_or_default());
            waiting.push((item, (queued == 0).then_some(since)));
        }
        Ok(waiting)
    }

    async fn queue_numbered_reminder(
        &self,
        item: &BotAssignment,
        cause: BotWakeCause,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let cause_col = to_column(cause)?;
        let before: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM botWakes WHERE assignmentId=? AND cause=? AND (turnSequence & ?)=?",
        )
        .bind(&item.id)
        .bind(cause_col)
        .bind(TURN_MASK)
        .bind(item.turn_sequence)
        .fetch_one(&mut *tx)
        .await?;
        let numbered = BotAssignment {
            turn_sequence: (before << TURN_BITS) | item.turn_sequence,
            ..item.clone()
        };
        enqueue(&mut tx, &numbered, cause, now).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn queue_reminder(&self, item: &BotAssignment, now: DateTime<Utc>) -> Result<()> {
        self.queue_numbered_reminder(item, BotWakeCause::Unaccepted, now)
            .await
    }

    /// Running assignments with the start of the current reminder window
    /// (turn start or last long-running reminder, whichever is later). None
    /// while a long-running reminder is already queued or sending.
    pub async fn long_running_reminders(
        &self,
        running: &[(BotAssignment, DateTime<Utc>)],
    ) -> Result<Vec<(BotAssignment, Option<DateTime<Utc>>)>> {
        let mut out = Vec::with_capacity(running.len());
        for (item, turn_start) in running {
            let (queued, last): (i64, Option<String>) = sqlx::query_as(
                "SELECT COALESCE(SUM(state IN ('queued','sending')),0),MAX(COALESCE(sentAt,createdAt)) FROM botWakes WHERE assignmentId=? AND cause='longRunning' AND (turnSequence & ?)=?",
            )
            .bind(&item.id)
            .bind(TURN_MASK)
            .bind(item.turn_sequence)
            .fetch_one(self.pool())
            .await?;
            let last = last.as_deref().map(parse_timestamp);
            let since = (*turn_start).max(last.unwrap_or(*turn_start));
            out.push((item.clone(), (queued == 0).then_some(since)));
        }
        Ok(out)
    }

    pub async fn queue_long_running_reminder(
        &self,
        item: &BotAssignment,
        now: DateTime<Utc>,
    ) -> Result<()> {
        self.queue_numbered_reminder(item, BotWakeCause::LongRunning, now)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::super::bot_assignment_store_tests::{id, reach, start, store};
    use super::*;
    use BotAssignmentState as State;

    use chrono::Duration;

    const IDLE: Duration = Duration::minutes(10);

    async fn since(store: &RuntimeStore) -> Vec<Option<DateTime<Utc>>> {
        let waiting = store.waiting_reports().await.unwrap();
        waiting.into_iter().map(|(_, since)| since).collect()
    }

    async fn told(store: &RuntimeStore, now: DateTime<Utc>) {
        let wakes = store.queued_bot_wakes().await.unwrap();
        let ids: Vec<_> = wakes.into_iter().map(|wake| wake.id).collect();
        let batch = uuid::Uuid::new_v4().to_string();
        store.claim_bot_wakes(&ids, &batch, now).await.unwrap();
        store.finish_bot_wakes(&batch, true).await.unwrap();
    }

    async fn reminded(store: &RuntimeStore) -> Vec<String> {
        let wakes = store.queued_bot_wakes().await.unwrap();
        let reminders = wakes.into_iter().filter(|wake| wake.cause == BotWakeCause::Unaccepted);
        reminders.map(|wake| wake.assignment_id).collect()
    }

    #[tokio::test]
    async fn a_report_is_brought_up_again_from_its_last_reminder() {
        let (_dir, store) = store().await;
        let one = reach(&store, 1, 1, &[State::Running, State::Reported]).await;
        let two = reach(&store, 1, 2, &[State::Running, State::Reported]).await;
        reach(&store, 1, 3, &[State::Running, State::Reported, State::Accepted]).await;
        let at = one.reported_at.unwrap().max(two.reported_at.unwrap());
        // Their first notice still waits.
        assert_eq!(since(&store).await, [None, None]);
        // It does not start the time anew, and neither does other news.
        told(&store, at + IDLE).await;
        assert_eq!(since(&store).await, [one.reported_at, two.reported_at]);

        for round in 1..4 {
            let now = at + IDLE * round;
            store.queue_reminder(&one, now).await.unwrap();
            assert_eq!(reminded(&store).await, [one.id.clone()]);
            assert_eq!(since(&store).await, [None, two.reported_at]);
            let wakes = store.queued_bot_wakes().await.unwrap();
            assert!(wakes[0].is_current(&one));
            let later = BotAssignment { turn_sequence: one.turn_sequence + 1, ..one.clone() };
            assert!(!wakes[0].is_current(&later));
            told(&store, now).await;
            assert_eq!(since(&store).await, [Some(now), two.reported_at]);
        }
        // Each one counts for the day.
        assert_eq!(store.bot_wake_batches_since(&id(1), at).await.unwrap(), 4);

        // The third one is on its way like the first, and the user who asks
        // for the check does what a reminder does.
        store.queue_reminder(&one, at + IDLE * 4).await.unwrap();
        let ways = store.checks_on_their_way(&[&one.id]).await.unwrap();
        assert!(!ways[&one.id].asked);
        store.ask_for_check(&one.id, &id(1), &one.chat_id, at + IDLE * 4).await.unwrap();
        assert!(reminded(&store).await.is_empty());
        assert_eq!(since(&store).await, [None, two.reported_at]);
        told(&store, at + IDLE * 4).await;
        assert_eq!(since(&store).await, [Some(at + IDLE * 4), two.reported_at]);
        assert_eq!(store.unaccepted_bot_work(Some(&id(1))).await.unwrap().len(), 2);
        assert!(store.unaccepted_bot_work(Some(&id(2))).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_time_can_be_chosen() {
        let (_dir, store) = store().await;
        assert_eq!(store.remind_after_minutes().await.unwrap(), 10);
        store.set_remind_after_minutes(45).await.unwrap();
        for wrong in [4, 241] {
            assert!(store.set_remind_after_minutes(wrong).await.is_err());
        }
        assert_eq!(store.remind_after_minutes().await.unwrap(), 45);
    }

    #[tokio::test]
    async fn a_reason_ends_the_reminders_until_the_next_report() {
        use super::super::bot_assignment_models::BotAssignmentEvent as Event;
        let (_dir, store) = store().await;
        let item = reach(&store, 1, 1, &[State::Running]).await;
        assert!(store.note_open_reason(&item.id, "Waits", start()).await.is_err());
        let report = |now| {
            let event = Event::Reported { report: Some("Done".into()) };
            store.advance_bot_assignment(&item.id, event, now)
        };
        report(start()).await.unwrap();
        assert!(store.note_open_reason(&item.id, "  ", start()).await.is_err());
        let reason = "The user has to push first";
        store.note_open_reason(&item.id, reason, start()).await.unwrap();
        assert!(store.queued_bot_wakes().await.unwrap().is_empty());
        assert_eq!(store.open_reasons(&id(1)).await.unwrap()[&item.id], reason);
        let later = start() + Duration::days(1);
        assert!(since(&store).await.is_empty());

        store.advance_bot_assignment(&item.id, Event::Resumed, later).await.unwrap();
        report(later).await.unwrap();
        assert!(store.open_reasons(&id(1)).await.unwrap().is_empty());
        told(&store, later).await;
        assert_eq!(since(&store).await, [Some(later)]);
    }

    #[tokio::test]
    async fn long_running_reminders_repeat_per_turn_and_stop_when_not_running() {
        use super::super::bot_assignment_models::BotAssignmentEvent as Event;
        let (_dir, store) = store().await;
        let item = reach(&store, 1, 1, &[State::Running]).await;
        let t0 = item.updated_at;
        let step = Duration::minutes(LONG_RUNNING_AFTER_MINUTES);

        let running = [(item.clone(), t0)];
        assert_eq!(
            store.long_running_reminders(&running).await.unwrap(),
            [(item.clone(), Some(t0))]
        );
        store.queue_long_running_reminder(&item, t0 + step).await.unwrap();
        let wakes = store.queued_bot_wakes().await.unwrap();
        assert_eq!(wakes.len(), 1);
        assert_eq!(wakes[0].cause, BotWakeCause::LongRunning);
        assert!(wakes[0].is_current(&item));
        assert_eq!(
            store.long_running_reminders(&running).await.unwrap()[0].1,
            None
        );

        told(&store, t0 + step).await;
        assert_eq!(
            store.long_running_reminders(&running).await.unwrap()[0].1,
            Some(t0 + step)
        );
        store
            .queue_long_running_reminder(&item, t0 + step * 2)
            .await
            .unwrap();
        let wakes = store.queued_bot_wakes().await.unwrap();
        assert_eq!(wakes.len(), 1);
        assert!(wakes[0].is_current(&item));

        let waiting = BotAssignment {
            waiting_since: Some(t0 + step * 2),
            ..item.clone()
        };
        assert!(!wakes[0].is_current(&waiting));
        let reported = store
            .advance_bot_assignment(
                &item.id,
                Event::Reported {
                    report: Some("Done".into()),
                },
                t0 + step * 2,
            )
            .await
            .unwrap()
            .0;
        assert!(!wakes[0].is_current(&reported));
    }
}
