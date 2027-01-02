//! Formats scheduled group-chat timers and ordered todo reminders sent through
//! the shared `BotWakeQueue`. Kept separate from `bot_wake_message.rs` so
//! worker-wake formatting stays untouched.
use super::bot_wake_message::CLOSING;
use alera_core::runtime::{BotReminder, BotReminderKind};

const HEAD: &str =
    "[Alera] Reminder. This message was sent by Alera, not by the user, and is not shown in the group chat.\n";
const TAIL: &str = "\nHandle what is due now, and when there is nothing new to tell the user, answer only with: ALERA_OK";

fn one_line(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

fn reminder_sections(reminders: &[BotReminder]) -> String {
    let mut text = String::new();
    for reminder in reminders {
        let label = match reminder.kind {
            BotReminderKind::Schedule => "Timer",
            BotReminderKind::Todo => "Todo",
            BotReminderKind::IdleDispatch => "Idle agents",
            BotReminderKind::RemoteWork => "Work on another computer",
            BotReminderKind::PeerWork => "Work from another computer",
            BotReminderKind::MergeBatch => "Merge",
            BotReminderKind::DiskSpace => "Disk space",
        };
        text.push_str(&format!("\n{label}: {}\n", one_line(&reminder.title)));
        let body = reminder.body.trim();
        if !body.is_empty() {
            text.push_str(body);
            text.push('\n');
        }
    }
    text
}

pub(super) fn compose_reminders(reminders: &[BotReminder]) -> String {
    let mut text = HEAD.to_owned();
    text.push_str(&reminder_sections(reminders));
    text.push_str(TAIL);
    text
}

/// Appends reminder sections to a worker-wake message before its closing rules
/// when both are delivered in the same batch.
pub(super) fn merge_reminders(wake_message: String, reminders: &[BotReminder]) -> String {
    if reminders.is_empty() {
        return wake_message;
    }
    let sections = format!(
        "\nAlso due now (not shown in the group chat):\n{}",
        reminder_sections(reminders)
    );
    if let Some(at) = wake_message.rfind(CLOSING) {
        let mut merged = String::with_capacity(wake_message.len() + sections.len());
        merged.push_str(&wake_message[..at]);
        merged.push_str(&sections);
        merged.push_str(&wake_message[at..]);
        merged
    } else {
        format!("{wake_message}{sections}")
    }
}

#[cfg(test)]
mod tests {
    use super::super::bot_wake_message::compose;
    use super::*;
    use alera_core::runtime::BotWakeState;
    use chrono::Utc;

    fn sample(kind: BotReminderKind, title: &str, body: &str) -> BotReminder {
        BotReminder {
            id: "r1".into(),
            kind,
            ref_id: "ref".into(),
            dedupe_key: "k".into(),
            bot_id: "b".into(),
            chat_id: "c".into(),
            title: title.into(),
            body: body.into(),
            state: BotWakeState::Queued,
            batch_id: None,
            blocked_reason: None,
            created_at: Utc::now(),
            sent_at: None,
        }
    }

    #[test]
    fn reminder_messages_strip_control_chars_and_mention_alera_ok() {
        let items = [
            sample(
                BotReminderKind::Schedule,
                "Check\nStatus",
                "Inspect deploy.",
            ),
            sample(
                BotReminderKind::Todo,
                "Open lead todos",
                "Todo order is only a reference; choose any item.",
            ),
            sample(
                BotReminderKind::IdleDispatch,
                "Open todos",
                "Worker (codex) in Fixture / Main",
            ),
        ];
        let text = compose_reminders(&items);
        assert!(text.contains("Timer: CheckStatus\nInspect deploy."));
        assert!(text
            .contains("Todo: Open lead todos\nTodo order is only a reference; choose any item."));
        assert!(text.contains("Idle agents: Open todos\nWorker (codex) in Fixture / Main"));
        assert!(text.contains("not shown in the group chat"));
        assert!(text.contains("ALERA_OK"));
    }

    #[test]
    fn merging_with_wake_keeps_closing_instructions_at_the_end() {
        let (wake, _) = compose(&[], "");
        let items = [sample(BotReminderKind::Schedule, "Ping", "Check logs")];
        let merged = merge_reminders(wake, &items);
        assert!(merged.contains("Timer: Ping"));
        assert!(merged.ends_with(CLOSING));
        assert_eq!(merged.matches(CLOSING).count(), 1);
    }
}
