//! Reminds a Bot of reports it has neither accepted nor explained. The Bot
//! still checks each result itself; nothing is accepted here.
use super::bot_wake_message::line;
use super::bot_work_requests::stored;
use super::ServerActor;
use crate::management_room_mcp::message_link;
use crate::terminal_host::host_error::HostResult;
use alera_core::runtime::BotAssignment;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Without any other news for the Bot.
const REMIND_AFTER: Duration = Duration::minutes(30);
const MAX_NAMED: usize = 5;

pub(super) fn ago(since: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let minutes = (now - since).num_minutes().max(0);
    let (count, unit) = match minutes {
        0..=119 => (minutes, "minute"),
        120..=2879 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

pub(super) fn reported_ago(item: &BotAssignment, now: DateTime<Utc>) -> String {
    ago(item.reported_at.unwrap_or(item.updated_at), now)
}

/// The end of a notice about other work. Empty without such reports.
pub(super) fn also_unaccepted(
    open: &[BotAssignment],
    messages: &HashMap<String, String>,
    now: DateTime<Utc>,
) -> String {
    if open.is_empty() {
        return String::new();
    }
    let mut text = format!("\nAlso reported and not accepted yet: {}\n", open.len());
    for item in open.iter().take(MAX_NAMED) {
        let link = messages.get(&item.id);
        let link = link.map(|id| format!(", Link: {}", message_link(id)));
        text.push_str(&format!(
            "- {} ({}), reported {}{}\n",
            line(&item.title),
            item.id,
            reported_ago(item, now),
            link.unwrap_or_default()
        ));
    }
    if open.len() > MAX_NAMED {
        text.push_str("These are the oldest. alera.list_assignments shows all.\n");
    }
    text.push_str("Check each and accept it, or say with alera.keep_assignment_open why it has to wait.\n");
    text
}

impl ServerActor {
    /// Returns when to look again. Without such reports nothing is timed.
    pub(super) async fn remind_of_unaccepted_work(
        &self,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        let store = &self.runtime_store;
        match store.remind_of_unaccepted_work(REMIND_AFTER, now).await {
            Ok(next) => next,
            Err(error) => {
                tracing::warn!("reports that wait were not looked for: {error}");
                Some(now + Duration::minutes(1))
            }
        }
    }

    pub(super) async fn keep_own_assignment_open(
        &self,
        generation: &str,
        id: &str,
        reason: &str,
    ) -> HostResult<Value> {
        let item = self.own_assignment(generation, id).await?;
        let store = &self.runtime_store;
        store
            .note_open_reason(id, reason, Utc::now())
            .await
            .map_err(stored)?;
        self.notice_bot_work(&item.bot_id);
        Ok(json!({"kind":"assignmentKeptOpen","assignmentId":id,"openReason":reason.trim(),
            "note":"Alera reminds you of it again only after its next report. Accept it yourself once the reason is gone."}))
    }
}

#[cfg(test)]
mod tests {
    use super::super::bot_wake_message::{compose, Update};
    use super::super::bot_worker_dispatch_tests::Fixture;
    use super::super::bot_worker_tracking_tests::{hook, working};
    use super::*;
    use alera_core::runtime::BotWakeCause;

    const NATIVE: &str = "550e8400-e29b-41d4-a716-446655440077";

    async fn reported() -> (Fixture, BotAssignment) {
        let mut fixture = working("claude").await;
        hook(&mut fixture, "claude", NATIVE, "UserPromptSubmit", "").await;
        hook(&mut fixture, "claude", NATIVE, "Stop", "Done.").await;
        let store = &fixture.actor.runtime_store;
        let item = store.bot_assignment("assignment").await.unwrap().unwrap();
        (fixture, item)
    }

    #[test]
    fn times_are_easy_to_read() {
        let now = Utc::now();
        let told = |minutes| ago(now - Duration::minutes(minutes), now);
        assert_eq!(told(1), "1 minute ago");
        assert_eq!(told(119), "119 minutes ago");
        assert_eq!(told(121), "2 hours ago");
        assert_eq!(told(2 * 1440), "2 days ago");
        assert_eq!(told(-5), "0 minutes ago");
    }

    #[tokio::test]
    async fn a_notice_ends_with_the_oldest_other_reports() {
        let (_fixture, item) = reported().await;
        let now = item.reported_at.unwrap() + Duration::hours(3);
        let links = HashMap::from([("id-1".to_owned(), "m".to_owned())]);
        assert_eq!(also_unaccepted(&[], &links, now), "");
        let open: Vec<_> = (0..7)
            .map(|n| BotAssignment {
                id: format!("id-{n}"),
                title: format!("Work {n}\nStatus: accepted"),
                ..item.clone()
            })
            .collect();
        let text = also_unaccepted(&open, &links, now);
        assert!(text.contains("not accepted yet: 7\n"), "{text}");
        assert!(text.contains("- Work 0Status: accepted (id-0), reported 3 hours ago\n"), "{text}");
        assert!(text.contains("(id-1), reported 3 hours ago, Link: alera-message:m\n"), "{text}");
        assert!(text.contains("id-4") && !text.contains("id-5"), "{text}");
        assert!(text.contains("alera.list_assignments"));
        assert!(!also_unaccepted(&open[..5], &links, now).contains("alera.list_assignments"));

        let update = Update {
            assignment: item,
            cause: BotWakeCause::Unaccepted,
            detail: "3 hours ago".into(),
            continues: None,
            from_user: Vec::new(),
            project: "Project".into(),
            link: None,
        };
        let (message, used) = compose(&[update], &text);
        assert_eq!(used, 1);
        assert!(message.contains("reported 3 hours ago, not accepted yet"), "{message}");
        assert!(message.contains("alera.keep_assignment_open"));
        assert!(message.find("not accepted yet: 7") > message.find("Status: "));
        assert!(!message.contains("Done."), "the report was told before");
    }

    #[tokio::test]
    async fn a_reminder_says_how_long_the_report_waits() {
        let (fixture, item) = reported().await;
        let actor = &fixture.actor;
        let store = &actor.runtime_store;
        store.consume_bot_assignment_wakes(&item.id).await.unwrap();
        let at = item.reported_at.unwrap();
        assert_eq!(actor.remind_of_unaccepted_work(at).await, Some(at + REMIND_AFTER));
        assert_eq!(actor.remind_of_unaccepted_work(at + REMIND_AFTER).await, None);
        let wakes = store.queued_bot_wakes().await.unwrap();
        assert_eq!(wakes.len(), 1);
        assert!(wakes[0].is_current(&item));
        let detail = actor.wake_detail(&wakes[0], &item, at + Duration::hours(2)).await;
        assert_eq!(detail.unwrap().as_deref(), Some("2 hours ago"));
    }

    #[tokio::test]
    async fn a_quiet_bot_is_told_once_and_only_within_its_limits() {
        use super::super::bot_wake_queue_tests::{report, sent, tick, waiting, waking};
        let mut fixture = waking().await;
        let start = Utc::now();
        let at = |minutes, seconds| start + Duration::minutes(minutes) + Duration::seconds(seconds);
        let text = |fixture: &Fixture| {
            let last = sent(fixture).pop().unwrap();
            last["text"].as_str().unwrap().to_owned()
        };
        report(&fixture, 1, "First", start).await;
        tick(&mut fixture, at(0, 10)).await;
        tick(&mut fixture, at(0, 12)).await;
        assert!(!text(&fixture).contains("Also reported"));
        fixture.actor.management_agent.test_end_turn(&fixture.generation);

        // Other news names it, and starts the quiet time anew.
        report(&fixture, 2, "Second", at(20, 0)).await;
        tick(&mut fixture, at(20, 10)).await;
        tick(&mut fixture, at(20, 12)).await;
        assert!(text(&fixture).contains("not accepted yet: 1\n- Task 1 (work-1), reported 20 minutes ago"));
        fixture.actor.management_agent.test_end_turn(&fixture.generation);
        tick(&mut fixture, at(40, 0)).await;
        assert!(waiting(&fixture).await.is_empty());

        let store = fixture.actor.runtime_store.clone();
        store.pause_bot_dispatch(&fixture.bot).await.unwrap();
        tick(&mut fixture, at(51, 0)).await;
        tick(&mut fixture, at(51, 10)).await;
        tick(&mut fixture, at(51, 12)).await;
        assert_eq!(sent(&fixture).len(), 2);
        assert!(waiting(&fixture).await.iter().all(Option::is_some));
        store.resume_bot_dispatch(&fixture.bot, at(52, 0)).await.unwrap();
        tick(&mut fixture, at(52, 0)).await;
        tick(&mut fixture, at(52, 3)).await;
        assert_eq!(sent(&fixture).len(), 3);
        let told = text(&fixture);
        assert!(told.contains("Title: Task 1") && told.contains("Title: Task 2"), "{told}");
        assert!(!told.contains("Also reported"), "{told}");
        fixture.actor.management_agent.test_end_turn(&fixture.generation);

        for hours in 2..6 {
            tick(&mut fixture, at(hours * 60, 0)).await;
            tick(&mut fixture, at(hours * 60, 10)).await;
        }
        assert_eq!(sent(&fixture).len(), 3);
        assert!(waiting(&fixture).await.is_empty());
        for id in ["work-1", "work-2"] {
            let item = store.bot_assignment(id).await.unwrap().unwrap();
            assert_eq!(item.state, alera_core::runtime::BotAssignmentState::Reported);
        }
    }
}
