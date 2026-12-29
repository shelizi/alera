//! Reports nobody has decided on. A Bot is reminded of each once, unless it
//! wrote down why the work cannot be accepted yet. Both belong to one report,
//! so the next one starts anew.
use super::{
    bot_assignment_models::{BotAssignment, BotAssignmentState},
    bot_assignment_store::{assignment, find},
    bot_wake_store::{enqueue, BotWakeCause},
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Duration, Utc};
use std::collections::HashMap;

pub const MAX_OPEN_REASON_CHARS: usize = 500;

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

    /// Queues one reminder for each report that waited for `idle` while its
    /// Bot heard nothing else. Returns when to look again.
    pub async fn remind_of_unaccepted_work(
        &self,
        idle: Duration,
        now: DateTime<Utc>,
    ) -> Result<Option<DateTime<Utc>>> {
        let mut next: Option<DateTime<Utc>> = None;
        let mut heard: HashMap<String, (i64, Option<String>)> = HashMap::new();
        for item in self.unaccepted_bot_work(None).await? {
            let known: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM botWakes WHERE assignmentId=? AND cause='unaccepted' AND turnSequence=?)")
                .bind(&item.id)
                .bind(item.turn_sequence)
                .fetch_one(self.pool())
                .await?;
            if known != 0 {
                continue;
            }
            if !heard.contains_key(&item.bot_id) {
                let row = sqlx::query_as("SELECT COALESCE(SUM(state IN ('queued','sending')),0),MAX(sentAt) FROM botWakes WHERE botId=?")
                    .bind(&item.bot_id)
                    .fetch_one(self.pool())
                    .await?;
                heard.insert(item.bot_id.clone(), row);
            }
            let (open, last) = &heard[&item.bot_id];
            let last = last.as_deref().map(parse_timestamp);
            let since = item.reported_at.unwrap_or(item.updated_at).max(last.unwrap_or_default());
            // What waits already names this work at its end.
            let due = if *open > 0 { now + idle } else { since + idle };
            if due > now {
                next = Some(next.map_or(due, |known| known.min(due)));
                continue;
            }
            let mut connection = self.pool().acquire().await?;
            enqueue(&mut connection, &item, BotWakeCause::Unaccepted, now).await?;
        }
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::super::bot_assignment_store_tests::{id, reach, start, store};
    use super::*;
    use BotAssignmentState as State;

    const IDLE: Duration = Duration::minutes(30);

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
    async fn each_report_is_brought_up_once_when_nothing_else_is_news() {
        let (_dir, store) = store().await;
        let one = reach(&store, 1, 1, &[State::Running, State::Reported]).await;
        let two = reach(&store, 1, 2, &[State::Running, State::Reported]).await;
        reach(&store, 1, 3, &[State::Running, State::Reported, State::Accepted]).await;
        let at = one.reported_at.unwrap().max(two.reported_at.unwrap());
        // Their first notice still waits.
        store.remind_of_unaccepted_work(IDLE, at + IDLE).await.unwrap();
        assert!(reminded(&store).await.is_empty());
        told(&store, at + IDLE).await;
        let due = store.remind_of_unaccepted_work(IDLE, at + IDLE).await.unwrap();
        assert_eq!(due, Some(at + IDLE + IDLE));
        assert!(reminded(&store).await.is_empty());

        assert_eq!(store.remind_of_unaccepted_work(IDLE, due.unwrap()).await.unwrap(), None);
        assert_eq!(reminded(&store).await, [one.id.clone(), two.id.clone()]);
        told(&store, due.unwrap()).await;
        let later = due.unwrap() + Duration::days(3);
        assert_eq!(store.remind_of_unaccepted_work(IDLE, later).await.unwrap(), None);
        assert!(reminded(&store).await.is_empty());
        assert_eq!(store.unaccepted_bot_work(Some(&id(1))).await.unwrap().len(), 2);
        assert!(store.unaccepted_bot_work(Some(&id(2))).await.unwrap().is_empty());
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
        assert_eq!(store.remind_of_unaccepted_work(IDLE, later).await.unwrap(), None);
        assert!(reminded(&store).await.is_empty());

        store.advance_bot_assignment(&item.id, Event::Resumed, later).await.unwrap();
        report(later).await.unwrap();
        assert!(store.open_reasons(&id(1)).await.unwrap().is_empty());
        told(&store, later).await;
        store.remind_of_unaccepted_work(IDLE, later + IDLE).await.unwrap();
        assert_eq!(reminded(&store).await, [item.id.clone()]);
    }
}
