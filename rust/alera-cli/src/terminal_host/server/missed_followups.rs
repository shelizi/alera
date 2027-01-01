//! A message to accepted work must not stay unanswered when its Agent has
//! finished. Whatever kept the turn from being followed, the lead is told.
use super::ServerActor;
use crate::terminal_host::orchestration::agent_presence::AgentPresenceState;
use alera_core::runtime::{ContinuedTurn, MissedFollowup};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};

/// The usual path records a turn as it ends, so this is only reached without it.
const GRACE: Duration = Duration::minutes(2);

impl ServerActor {
    /// Returns when to look again.
    pub(super) async fn report_missed_followups(
        &mut self,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        match self.tell_missed_followups(now).await {
            Ok(next) => next,
            Err(error) => {
                tracing::warn!("unanswered messages to accepted work were not checked: {error}");
                Some(now + GRACE)
            }
        }
    }

    async fn tell_missed_followups(&self, now: DateTime<Utc>) -> Result<Option<DateTime<Utc>>> {
        let mut next: Option<DateTime<Utc>> = None;
        for missed in self.runtime_store.missed_followups(now).await? {
            let seen = self.agent_presence.get(&missed.session_id);
            let busy = seen.is_some_and(|seen| seen.state != AgentPresenceState::Done);
            let due = missed.finished_at + GRACE;
            if busy || due > now {
                let at = due.max(now + GRACE);
                next = Some(next.map_or(at, |next| next.min(at)));
                continue;
            }
            self.tell_missed_followup(&missed, now).await?;
        }
        Ok(next)
    }

    async fn tell_missed_followup(
        &self,
        missed: &MissedFollowup,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let mut report = String::from(
            "Alera saw this Agent finish after your message, but recorded no turn for it. Read its Terminal for the whole answer.",
        );
        if missed.interrupted {
            report.push_str(" The turn was interrupted.");
        }
        if !missed.preview.trim().is_empty() {
            report.push_str("\n\n");
            report.push_str(missed.preview.trim());
        }
        let turn = ContinuedTurn::Missed(&report, &missed.read_before);
        let next = self
            .runtime_store
            .continue_accepted_assignment(&missed.assignment_id, Some(&missed.asked), turn, now)
            .await?;
        if let Some(next) = next {
            tracing::warn!(
                "a turn of accepted work in tab {} was not recorded",
                missed.tab_id
            );
            self.notice_bot_work(&next.bot_id);
            self.notice_room(Some(&next.project_id));
        }
        Ok(())
    }
}
