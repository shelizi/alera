//! The user asks for a report to be checked. The Bot that is responsible for
//! the work gets a notice, and work without one goes to the lead. Nothing is
//! accepted by that.
use super::{
    bot_assignment_models::{BotAssignment, BotAssignmentState},
    bot_assignment_store::find,
    bot_wake_store::{from_column, BotWakeCause},
    store::format_timestamp,
    unaccepted_work_store::TURN_MASK,
    RuntimeStore,
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use std::collections::HashMap;

/// A notice about the current report that its Bot has not got yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckOnItsWay {
    /// Whether the user asked for it.
    pub asked: bool,
    /// Why it cannot leave now.
    pub blocked: Option<String>,
}

impl RuntimeStore {
    /// `bot` and `chat` hear of it, and are responsible for the work from now
    /// on. False when the user asked before and that notice still waits.
    pub async fn ask_for_check(
        &self,
        id: &str,
        bot: &str,
        chat: &str,
        now: DateTime<Utc>,
    ) -> Result<(BotAssignment, bool)> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let item = find(&mut tx, id).await?.context("Assignment not found")?;
        if item.state != BotAssignmentState::Reported {
            bail!("Only reported work can be checked.");
        }
        sqlx::query("UPDATE botAssignments SET botId=?,chatId=? WHERE id=?")
            .bind(bot)
            .bind(chat)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        // This notice says all of what the others would.
        sqlx::query("UPDATE botWakes SET state='consumed' WHERE assignmentId=? AND state='queued' AND cause IN ('reported','unaccepted')")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        // There is one for each report, which can be asked for again.
        let changed = sqlx::query("INSERT INTO botWakes(id,assignmentId,cause,turnSequence,botId,chatId,state,createdAt) VALUES(?,?,'checkRequested',?,?,?,'queued',?) ON CONFLICT(assignmentId,cause,turnSequence) DO UPDATE SET botId=excluded.botId,chatId=excluded.chatId,state='queued',batchId=NULL,blockedReason=NULL,sentAt=NULL,createdAt=excluded.createdAt WHERE state NOT IN ('queued','sending') OR state='queued' AND botId<>excluded.botId")
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(id)
            .bind(item.turn_sequence)
            .bind(bot)
            .bind(chat)
            .bind(format_timestamp(now))
            .execute(&mut *tx)
            .await?
            .rows_affected();
        let item = find(&mut tx, id).await?.context("Assignment not found")?;
        tx.commit().await?;
        Ok((item, changed == 1))
    }

    /// By assignment, what is on its way about its current report. What the
    /// user asked for counts before the rest.
    pub async fn checks_on_their_way(
        &self,
        ids: &[&str],
    ) -> Result<HashMap<String, CheckOnItsWay>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String, Option<String>)> = sqlx::query_as("SELECT w.assignmentId,w.cause,w.blockedReason FROM botWakes w JOIN botAssignments a ON a.id=w.assignmentId AND a.turnSequence=(w.turnSequence & ?1) WHERE a.state='reported' AND w.state IN ('queued','sending') AND w.cause IN ('reported','unaccepted','checkRequested') AND a.id IN (SELECT value FROM json_each(?2)) ORDER BY w.cause='checkRequested'")
            .bind(TURN_MASK)
            .bind(serde_json::to_string(ids)?)
            .fetch_all(self.pool())
            .await?;
        rows.into_iter()
            .map(|(id, cause, blocked)| {
                let asked = from_column::<BotWakeCause>(cause)? == BotWakeCause::CheckRequested;
                Ok((id, CheckOnItsWay { asked, blocked }))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::bot_assignment_store_tests::{id, reach, store};
    use super::*;
    use BotAssignmentState as State;

    async fn deliver(store: &RuntimeStore, now: DateTime<Utc>) {
        let wakes = store.queued_bot_wakes().await.unwrap();
        let ids: Vec<_> = wakes.into_iter().map(|wake| wake.id).collect();
        store.claim_bot_wakes(&ids, "batch", now).await.unwrap();
        store.finish_bot_wakes("batch", true).await.unwrap();
    }

    #[tokio::test]
    async fn a_report_is_asked_for_once_and_again_after_it_was_told() {
        let (_dir, store) = store().await;
        let item = reach(&store, 1, 1, &[State::Running, State::Reported]).await;
        let now = Utc::now();
        let way = |asked| {
            Some(CheckOnItsWay {
                asked,
                blocked: None,
            })
        };
        let known = || async {
            let mut known = store.checks_on_their_way(&[&item.id]).await.unwrap();
            known.remove(&item.id)
        };
        assert_eq!(known().await, way(false));
        let ask = || store.ask_for_check(&item.id, &item.bot_id, &item.chat_id, now);
        assert!(ask().await.unwrap().1);
        assert_eq!(known().await, way(true));
        assert!(!ask().await.unwrap().1);
        let waiting = store.queued_bot_wakes().await.unwrap();
        assert_eq!(waiting.len(), 1, "the report is not told twice");
        assert!(waiting[0].is_current(&item));

        deliver(&store, now).await;
        assert_eq!(known().await, None);
        assert!(ask().await.unwrap().1);
        assert_eq!(store.queued_bot_wakes().await.unwrap().len(), 1);
        // A reason to keep it open answers that.
        store
            .note_open_reason(&item.id, "Waits for a push", now)
            .await
            .unwrap();
        assert_eq!(known().await, None);
    }

    #[tokio::test]
    async fn only_a_report_can_be_checked_and_whoever_checks_keeps_the_work() {
        let (_dir, store) = store().await;
        let running = reach(&store, 1, 1, &[State::Running]).await;
        let now = Utc::now();
        assert!(store
            .ask_for_check(&running.id, &id(1), "chat", now)
            .await
            .is_err());
        let item = reach(&store, 1, 2, &[State::Running, State::Reported]).await;
        let (taken, new) = store
            .ask_for_check(&item.id, &id(2), "other", now)
            .await
            .unwrap();
        assert!(new);
        assert_eq!(
            (taken.bot_id.as_str(), taken.chat_id.as_str()),
            (id(2).as_str(), "other")
        );
        assert_eq!(taken.state, State::Reported);
        // Another lead takes over what the one before never heard of.
        let (_, new) = store
            .ask_for_check(&item.id, &id(3), "third", now)
            .await
            .unwrap();
        assert!(new);
        let waiting = store.queued_bot_wakes().await.unwrap();
        assert_eq!(
            waiting.iter().map(|wake| &*wake.bot_id).collect::<Vec<_>>(),
            [id(3)]
        );
    }
}
