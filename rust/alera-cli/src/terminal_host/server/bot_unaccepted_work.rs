//! Reminds a Bot of reports it has neither accepted nor explained. The Bot
//! still checks each result itself; nothing is accepted here.
use super::bot_chat_delivery::waits_for_user;
use super::bot_wake_message::line;
use super::bot_work_requests::stored;
use super::room_requests::parse;
use super::{ServerActor, ServerCommand};
use crate::management_room_mcp::message_link;
use crate::terminal_host::host_error::HostResult;
use alera_core::runtime::{BotAssignment, LONG_RUNNING_AFTER_MINUTES};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

/// A Bot at work is not interrupted. It is looked at again after this time.
const BUSY_FOR: Duration = Duration::minutes(10);
const MAX_NAMED: usize = 5;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reminder {
    minutes: i64,
}

pub(super) fn elapsed_text(since: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let minutes = (now - since).num_minutes().max(0);
    let (count, unit) = match minutes {
        0..=119 => (minutes, "minute"),
        120..=2879 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

pub(super) fn ago(since: DateTime<Utc>, now: DateTime<Utc>) -> String {
    format!("{} ago", elapsed_text(since, now))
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
    text.push_str(
        "Check each and accept it, or say with alera.keep_assignment_open why it has to wait.\n",
    );
    text
}

#[derive(Clone, Copy)]
enum ReminderKind {
    Unaccepted,
    LongRunning,
}

struct PendingReminder {
    kind: ReminderKind,
    item: BotAssignment,
    since: Option<DateTime<Utc>>,
    after: Duration,
}

impl ServerActor {
    /// Returns when to look again. Without such reports nothing is timed.
    pub(super) async fn remind_of_unaccepted_work(
        &mut self,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        match self.queue_due_reminders(now).await {
            Ok(next) => next,
            Err(error) => {
                tracing::warn!("reports that wait were not looked for: {error}");
                Some(now + Duration::minutes(1))
            }
        }
    }

    async fn queue_due_reminders(&mut self, now: DateTime<Utc>) -> Result<Option<DateTime<Utc>>> {
        let store = self.runtime_store.clone();
        let after = Duration::minutes(store.remind_after_minutes().await?);
        let long_after = Duration::minutes(LONG_RUNNING_AFTER_MINUTES);
        let mut pending: Vec<PendingReminder> = store
            .waiting_reports()
            .await?
            .into_iter()
            .map(|(item, since)| PendingReminder {
                kind: ReminderKind::Unaccepted,
                item,
                since,
                after,
            })
            .collect();
        let running: Vec<(BotAssignment, DateTime<Utc>)> = store
            .open_bot_assignments()
            .await?
            .into_iter()
            .filter_map(|item| {
                let start = self.running_since(&item)?;
                Some((item, start))
            })
            .collect();
        if !running.is_empty() {
            pending.extend(
                store
                    .long_running_reminders(&running)
                    .await?
                    .into_iter()
                    .map(|(item, since)| PendingReminder {
                        kind: ReminderKind::LongRunning,
                        item,
                        since,
                        after: long_after,
                    }),
            );
        }
        if pending.is_empty() {
            self.bot_wakes.reminders_wait.clear();
            return Ok(None);
        }
        let mut next: Option<DateTime<Utc>> = None;
        let mut look = |at: DateTime<Utc>| next = Some(next.map_or(at, |known| known.min(at)));
        type ChatReminderBatch = (
            String,
            String,
            Vec<(ReminderKind, BotAssignment, DateTime<Utc>, Duration)>,
        );
        let mut chats: Vec<ChatReminderBatch> = Vec::new();
        for entry in pending {
            let Some(since) = entry.since else {
                // Its notice is still on its way.
                look(now + entry.after);
                continue;
            };
            let same = |(bot, chat, _): &&mut (String, String, _)| {
                *bot == entry.item.bot_id && *chat == entry.item.chat_id
            };
            match chats.iter_mut().find(same) {
                Some((_, _, items)) => items.push((entry.kind, entry.item, since, entry.after)),
                None => {
                    chats.push((
                        entry.item.bot_id.clone(),
                        entry.item.chat_id.clone(),
                        vec![(entry.kind, entry.item, since, entry.after)],
                    ));
                }
            }
        }
        let mut held = HashMap::new();
        for (bot, chat, items) in chats {
            if !items
                .iter()
                .any(|(_, _, since, after)| *since + *after <= now)
            {
                items
                    .iter()
                    .for_each(|(_, _, since, after)| look(*since + *after));
                continue;
            }
            let mut until = self.bot_wakes.reminders_wait.remove(&chat);
            if until.is_none_or(|until| until <= now) {
                let busy = self.bot_is_busy(&bot, &chat).await?;
                until = busy.then(|| now + BUSY_FOR);
            }
            if let Some(until) = until {
                look(until);
                held.insert(chat, until);
                continue;
            }
            for (kind, item, since, after) in items {
                // What is due soon comes along, so several reminders do not
                // cost the Bot one turn each.
                if since + after / 2 <= now {
                    match kind {
                        ReminderKind::Unaccepted => store.queue_reminder(&item, now).await?,
                        ReminderKind::LongRunning => {
                            store.queue_long_running_reminder(&item, now).await?
                        }
                    }
                    look(now + after);
                } else {
                    look(since + after);
                }
            }
        }
        self.bot_wakes.reminders_wait = held;
        Ok(next)
    }

    /// Whether the chat that would get the reminder does something, or waits
    /// for the user. One that is closed is free.
    pub(super) async fn bot_is_busy(&self, bot: &str, chat: &str) -> Result<bool> {
        let all = self
            .bots()
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        let Some(bot) = all.bot(bot) else {
            return Ok(false);
        };
        let Some(target) = self.wake_target(&all, bot, chat).await? else {
            return Ok(false);
        };
        Ok(self
            .management_agent
            .named_status(&target)
            .is_some_and(|live| {
                let phase = live["phase"].as_str().unwrap_or_default();
                !matches!(phase, "" | "ready" | "stopped" | "failed") || waits_for_user(&live)
            }))
    }

    pub(super) async fn set_report_reminder(&self, payload: &Value) -> HostResult<Value> {
        let request: Reminder = parse(payload)?;
        self.runtime_store
            .set_remind_after_minutes(request.minutes)
            .await
            .map_err(stored)?;
        self.notice_room(None);
        let _ = self.inbox.send(ServerCommand::BotWakeTick);
        Ok(json!({"saved":true}))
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
        Ok(
            json!({"kind":"assignmentKeptOpen","assignmentId":id,"openReason":reason.trim(),
            "note":"Alera reminds you of it again only after its next report. Accept it yourself once the reason is gone."}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::bot_wake_message::{compose, Update};
    use super::super::bot_wake_queue_tests::{report, sent, tick, waiting, waking};
    use super::super::bot_worker_dispatch_tests::Fixture;
    use super::super::bot_worker_tracking_tests::{hook, working};
    use super::super::room_delivery_tests::call;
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
        assert!(
            text.contains("- Work 0Status: accepted (id-0), reported 3 hours ago\n"),
            "{text}"
        );
        assert!(
            text.contains("(id-1), reported 3 hours ago, Link: alera-message:m\n"),
            "{text}"
        );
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
            full_report: None,
        };
        let (message, used) = compose(&[update], &text);
        assert_eq!(used, 1);
        assert!(
            message.contains("reported 3 hours ago, not accepted yet"),
            "{message}"
        );
        assert!(message.contains("alera.keep_assignment_open"));
        assert!(message.find("not accepted yet: 7") > message.find("Status: "));
        assert!(!message.contains("Done."), "the report was told before");
    }

    #[tokio::test]
    async fn a_reminder_says_how_long_the_report_waits() {
        let (mut fixture, item) = reported().await;
        let store = fixture.actor.runtime_store.clone();
        store.consume_bot_assignment_wakes(&item.id).await.unwrap();
        let at = item.reported_at.unwrap();
        let after = Duration::minutes(10);
        let actor = &mut fixture.actor;
        assert_eq!(actor.remind_of_unaccepted_work(at).await, Some(at + after));
        assert!(store.queued_bot_wakes().await.unwrap().is_empty());
        actor.remind_of_unaccepted_work(at + after).await;
        // Looking twice queues it once.
        actor.remind_of_unaccepted_work(at + after).await;
        let wakes = store.queued_bot_wakes().await.unwrap();
        assert_eq!(wakes.len(), 1);
        assert!(wakes[0].is_current(&item));
        let detail = actor
            .wake_detail(&wakes[0], &item, at + Duration::hours(2))
            .await;
        assert_eq!(detail.unwrap().as_deref(), Some("2 hours ago"));
    }

    fn told(fixture: &Fixture) -> String {
        let last = sent(fixture).pop().unwrap();
        last["text"].as_str().unwrap().to_owned()
    }

    /// Queues, collects and sends.
    async fn ticks(fixture: &mut Fixture, at: DateTime<Utc>) {
        for seconds in [0, 11, 14] {
            tick(fixture, at + Duration::seconds(seconds)).await;
        }
    }

    #[tokio::test]
    async fn a_free_bot_is_reminded_until_it_decides() {
        let mut fixture = waking().await;
        let start = Utc::now();
        let at = |minutes| start + Duration::minutes(minutes);
        let free = |fixture: &Fixture| {
            fixture
                .actor
                .management_agent
                .test_end_turn(&fixture.generation)
        };
        report(&fixture, 1, "First", start).await;
        ticks(&mut fixture, start).await;
        free(&fixture);
        // Other news names it, and does not start the time anew.
        report(&fixture, 2, "Second", at(4)).await;
        ticks(&mut fixture, at(4)).await;
        assert!(told(&fixture)
            .contains("not accepted yet: 1\n- Task 1 (work-1), reported 4 minutes ago"));
        free(&fixture);
        ticks(&mut fixture, at(9)).await;
        assert_eq!(sent(&fixture).len(), 2);

        // The second is due soon and comes along.
        ticks(&mut fixture, at(10)).await;
        assert_eq!(sent(&fixture).len(), 3);
        let text = told(&fixture);
        assert!(
            text.contains("Title: Task 1") && text.contains("Title: Task 2"),
            "{text}"
        );
        assert!(!text.contains("Also reported"), "{text}");
        free(&fixture);
        ticks(&mut fixture, at(15)).await;
        assert_eq!(sent(&fixture).len(), 3);

        // One is explained. The other is brought up again.
        let store = fixture.actor.runtime_store.clone();
        store
            .note_open_reason("work-2", "Waits for a release", at(16))
            .await
            .unwrap();
        ticks(&mut fixture, at(21)).await;
        assert_eq!(sent(&fixture).len(), 4);
        let text = told(&fixture);
        assert!(
            text.contains("Title: Task 1") && !text.contains("Title: Task 2"),
            "{text}"
        );
        free(&fixture);
        store
            .note_open_reason("work-1", "Waits as well", at(22))
            .await
            .unwrap();
        ticks(&mut fixture, at(300)).await;
        assert_eq!(sent(&fixture).len(), 4);
        assert!(waiting(&fixture).await.is_empty());
    }

    #[tokio::test]
    async fn a_busy_bot_is_looked_at_again_ten_minutes_later() {
        let mut fixture = waking().await;
        let start = Utc::now();
        let at = |minutes| start + Duration::minutes(minutes);
        report(&fixture, 1, "First", start).await;
        ticks(&mut fixture, start).await;
        // Its turn goes on.
        for minutes in [10, 19] {
            ticks(&mut fixture, at(minutes)).await;
            assert!(waiting(&fixture).await.is_empty(), "{minutes}");
        }
        ticks(&mut fixture, at(20)).await;
        fixture
            .actor
            .management_agent
            .test_end_turn(&fixture.generation);
        // Free again, and still not before the time is over.
        ticks(&mut fixture, at(29)).await;
        assert_eq!(sent(&fixture).len(), 1);
        ticks(&mut fixture, at(30)).await;
        assert_eq!(sent(&fixture).len(), 2);
        assert!(told(&fixture).contains("reported 30 minutes ago, not accepted yet"));
    }

    #[tokio::test]
    async fn a_paused_bot_gets_one_reminder_afterwards() {
        let mut fixture = waking().await;
        let start = Utc::now();
        let at = |minutes| start + Duration::minutes(minutes);
        report(&fixture, 1, "First", start).await;
        ticks(&mut fixture, start).await;
        fixture
            .actor
            .management_agent
            .test_end_turn(&fixture.generation);
        let store = fixture.actor.runtime_store.clone();
        store.pause_bot_dispatch(&fixture.bot).await.unwrap();
        for minutes in [10, 20, 40] {
            ticks(&mut fixture, at(minutes)).await;
        }
        assert_eq!(sent(&fixture).len(), 1);
        assert_eq!(waiting(&fixture).await.len(), 1);
        store
            .resume_bot_dispatch(&fixture.bot, at(41))
            .await
            .unwrap();
        ticks(&mut fixture, at(41)).await;
        assert_eq!(sent(&fixture).len(), 2);
    }

    #[tokio::test]
    async fn the_time_is_a_setting_of_the_group_chat() {
        let mut fixture = waking().await;
        let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
        assert_eq!(rooms["room"]["remindMinutes"], 10);
        assert!(call(&mut fixture, "setRoomReminder", json!({"minutes":2}))
            .await
            .is_err());
        call(&mut fixture, "setRoomReminder", json!({"minutes":25}))
            .await
            .unwrap();
        let rooms = call(&mut fixture, "rooms", json!({})).await.unwrap();
        assert_eq!(rooms["room"]["remindMinutes"], 25);
        let start = Utc::now();
        report(&fixture, 1, "First", start).await;
        ticks(&mut fixture, start).await;
        fixture
            .actor
            .management_agent
            .test_end_turn(&fixture.generation);
        ticks(&mut fixture, start + Duration::minutes(24)).await;
        assert_eq!(sent(&fixture).len(), 1);
        ticks(&mut fixture, start + Duration::minutes(25)).await;
        assert_eq!(sent(&fixture).len(), 2);
    }

    async fn running_worker(
        fixture: &mut Fixture,
        id: &str,
        title: &str,
        agent: &str,
        started_at: DateTime<Utc>,
    ) {
        use crate::terminal_host::session::Session;
        use alera_core::runtime::{BotAssignmentEvent, NewBotAssignment};
        let session = Session::driver_test_stub(id, 80, 24);
        let instance = session.instance_id();
        let tab_id = session.tab_id.clone();
        fixture.actor.sessions.insert(id.into(), session);
        let store = &fixture.actor.runtime_store;
        store
            .create_bot_assignment(
                NewBotAssignment {
                    id: id.into(),
                    bot_id: fixture.bot.clone(),
                    chat_id: fixture.chat.clone(),
                    title: Some(title.into()),
                    task: "Run long check".into(),
                    project_id: "project".into(),
                    workspace_id: format!("ws-{id}"),
                    workspace_instance_id: "instance".into(),
                    workspace_name: "Main".into(),
                    profile_id: "worker".into(),
                    profile_name: agent.into(),
                    agent_type: "devin".into(),
                },
                started_at,
            )
            .await
            .unwrap();
        store
            .advance_bot_assignment(
                id,
                BotAssignmentEvent::Started {
                    tab_id,
                    session_id: id.into(),
                    session_instance: instance,
                },
                started_at,
            )
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn long_running_worker_reminds_at_30m_and_repeats_without_chat_or_terminal_output() {
        let mut fixture = waking().await;
        let start = super::super::host_status::host_started_at();
        let at = |minutes| start + Duration::minutes(minutes);
        let free = |fixture: &Fixture| {
            fixture
                .actor
                .management_agent
                .test_end_turn(&fixture.generation)
        };
        running_worker(&mut fixture, "devin-1", "Migrate storage", "Devin", start).await;
        let store = fixture.actor.runtime_store.clone();
        let before_rooms: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM roomMessages")
            .fetch_one(store.pool())
            .await
            .unwrap();

        ticks(&mut fixture, at(29)).await;
        assert!(sent(&fixture).is_empty());

        ticks(&mut fixture, at(30)).await;
        assert_eq!(sent(&fixture).len(), 1);
        let text = told(&fixture);
        assert!(text.contains("Assignment: devin-1"), "{text}");
        assert!(text.contains("Agent: Devin"), "{text}");
        assert!(text.contains("Title: Migrate storage"), "{text}");
        assert!(
            text.contains("working continuously for 30 minutes"),
            "{text}"
        );
        assert!(text.contains("ALERA_OK"), "{text}");
        assert!(!text.contains("<worker-report>"), "{text}");
        let after_rooms: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM roomMessages")
            .fetch_one(store.pool())
            .await
            .unwrap();
        assert_eq!(
            before_rooms, after_rooms,
            "reminder must not post to room chat"
        );

        free(&fixture);
        ticks(&mut fixture, at(59)).await;
        assert_eq!(sent(&fixture).len(), 1);
        // Reminder 1 was delivered at at(30) + 14s, so the next 30m mark is at(61).
        ticks(&mut fixture, at(61)).await;
        assert_eq!(sent(&fixture).len(), 2);
        assert!(told(&fixture).contains("working continuously for 61 minutes"));
    }

    #[tokio::test]
    async fn long_running_reminder_stops_on_end_wait_or_close() {
        use alera_core::runtime::BotAssignmentEvent;
        for kind in ["reported", "needsInput", "stopped", "closed"] {
            let mut fixture = waking().await;
            let start = super::super::host_status::host_started_at();
            let at = |minutes| start + Duration::minutes(minutes);
            running_worker(&mut fixture, "w-1", "Work", "Devin", start).await;
            let store = fixture.actor.runtime_store.clone();
            match kind {
                "reported" => {
                    store
                        .advance_bot_assignment(
                            "w-1",
                            BotAssignmentEvent::Reported {
                                report: Some("Done".into()),
                            },
                            at(20),
                        )
                        .await
                        .unwrap();
                    store.consume_bot_assignment_wakes("w-1").await.unwrap();
                }
                "needsInput" => {
                    store
                        .advance_bot_assignment("w-1", BotAssignmentEvent::NeedsInput, at(20))
                        .await
                        .unwrap();
                    store.consume_bot_assignment_wakes("w-1").await.unwrap();
                }
                "stopped" => {
                    store
                        .advance_bot_assignment("w-1", BotAssignmentEvent::Stopped, at(20))
                        .await
                        .unwrap();
                }
                _ => {
                    fixture.actor.sessions.remove("w-1");
                }
            }
            ticks(&mut fixture, at(40)).await;
            let long_sent = sent(&fixture).iter().any(|event| {
                event["text"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("working continuously")
            });
            assert!(!long_sent, "{kind}");
            if kind != "reported" {
                assert!(sent(&fixture).is_empty(), "{kind}");
            }
        }
    }

    #[tokio::test]
    async fn long_running_reminder_defers_when_lead_is_busy_and_combines_multiple() {
        let mut fixture = waking().await;
        let start = super::super::host_status::host_started_at();
        let at = |minutes| start + Duration::minutes(minutes);
        let free = |fixture: &Fixture| {
            fixture
                .actor
                .management_agent
                .test_end_turn(&fixture.generation)
        };
        running_worker(&mut fixture, "w-1", "First task", "Devin", start).await;
        running_worker(&mut fixture, "w-2", "Second task", "Claude", at(2)).await;

        // Lead is busy when both reach the reminder threshold.
        let generation = fixture.generation.clone();
        fixture
            .actor
            .management_agent
            .prompt(&generation, "Working".into())
            .unwrap();
        ticks(&mut fixture, at(30)).await;
        assert_eq!(sent(&fixture).len(), 1);

        free(&fixture);
        ticks(&mut fixture, at(39)).await;
        assert_eq!(sent(&fixture).len(), 1);

        ticks(&mut fixture, at(40)).await;
        assert_eq!(sent(&fixture).len(), 2);
        let text = told(&fixture);
        assert!(
            text.contains("Assignment: w-1") && text.contains("Assignment: w-2"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn long_running_reminder_does_not_burst_after_host_restart() {
        let mut fixture = waking().await;
        let restarted = super::super::host_status::host_started_at();
        let before_restart = restarted - Duration::minutes(90);
        running_worker(&mut fixture, "w-old", "Old task", "Devin", before_restart).await;

        ticks(&mut fixture, restarted + Duration::minutes(1)).await;
        assert!(sent(&fixture).is_empty());
        ticks(&mut fixture, restarted + Duration::minutes(29)).await;
        assert!(sent(&fixture).is_empty());
        ticks(&mut fixture, restarted + Duration::minutes(30)).await;
        assert_eq!(sent(&fixture).len(), 1);
        assert!(told(&fixture).contains("Assignment: w-old"));
    }
}
