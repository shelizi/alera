//! A worker whose turn ended while its own work still runs in the background.
//! The room shows progress while the Agent continues independently. The lead
//! receives it with other quiet updates. If the Agent does not resume in time,
//! its last words become the report.
use super::bot_worker_tracking::WorkerStatus;
use super::ServerActor;
use alera_core::runtime::{BackgroundTask, BotAssignment, BotAssignmentEvent, Unanswered};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};

/// To look again at one that shows a question.
const LOOK_AGAIN_AFTER: Duration = Duration::minutes(1);

impl ServerActor {
    /// What still runs, and until when it holds the report back. That is as
    /// long as a worker may be silent.
    pub(super) async fn note_background_work(
        &self,
        item: &BotAssignment,
        running: &[(String, String)],
        now: DateTime<Utc>,
    ) -> Result<(Vec<BackgroundTask>, Option<DateTime<Utc>>)> {
        if running.is_empty() && item.background.is_empty() {
            return Ok((Vec::new(), None));
        }
        let store = &self.runtime_store;
        let hold_for = Duration::minutes(store.keep_warm_settings().await?.silent_minutes);
        store
            .note_background_work(&item.id, running, hold_for, now)
            .await
    }

    /// Whether this end of a turn is only a step.
    pub(super) async fn hold_worker(
        &self,
        item: &BotAssignment,
        status: &WorkerStatus<'_>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let (_, until) = self
            .note_background_work(item, &status.background, now)
            .await?;
        let Some(until) = until else {
            return Ok(false);
        };
        let report = status.report.as_deref();
        let held = self
            .runtime_store
            .hold_bot_report(&item.id, report, &status.waiting, until, now)
            .await?;
        if held {
            self.attach_assignment_report_pictures(&item.id).await;
            self.notice_bot_work(&item.bot_id);
            self.notice_room(Some(&item.project_id));
        }
        Ok(held)
    }

    /// Returns when to look again. Without held reports nothing is timed.
    pub(super) async fn report_held_workers(&self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        match self.find_held_workers(now).await {
            Ok(next) => next,
            Err(error) => {
                tracing::warn!("held reports were not looked for: {error}");
                Some(now + LOOK_AGAIN_AFTER)
            }
        }
    }

    async fn find_held_workers(&self, now: DateTime<Utc>) -> Result<Option<DateTime<Utc>>> {
        let store = &self.runtime_store;
        let mut next: Option<DateTime<Utc>> = None;
        for item in store.held_bot_reports().await? {
            let Some(until) = item.background_until else {
                continue;
            };
            let due = if until > now {
                until
            } else if item.waiting_since.is_some() {
                // A question of its subagent is told first.
                now + LOOK_AGAIN_AFTER
            } else {
                let event = BotAssignmentEvent::Reported {
                    report: item.report.clone(),
                };
                // What the turn answered was noted at its end. The rest came
                // later, or was left open then.
                let (told, new) = store
                    .advance_leaving_unanswered(&item.id, event, Unanswered::All, now)
                    .await?;
                if new {
                    self.show_work_changes(&told).await;
                    self.notice_bot_work(&item.bot_id);
                }
                continue;
            };
            next = Some(next.map_or(due, |known| known.min(due)));
        }
        Ok(next)
    }
}

#[cfg(test)]
#[path = "bot_worker_background_tests.rs"]
mod bot_worker_background_tests;
