//! What a message of Alera to a Bot is about, as fields of its event. The
//! chats name the message with them instead of reading its words. The words
//! the Bot gets do not change.
use super::bot_wake_message::{line, Update};
use alera_core::runtime::{BotReminder, BotReminderKind, BotWakeCause};
use chrono::Utc;
use serde_json::{json, Value};

pub(crate) fn wake(items: Vec<Value>) -> Value {
    json!({"items":items,"at":Utc::now().to_rfc3339()})
}

pub(super) fn wake_kind(cause: BotWakeCause) -> &'static str {
    match cause {
        BotWakeCause::Reported => "report",
        BotWakeCause::Answered => "reply",
        BotWakeCause::Progress => "progress",
        BotWakeCause::NeedsInput
        | BotWakeCause::QuotaMenuOpen
        | BotWakeCause::HandedOverResumed => "needsYou",
        BotWakeCause::CheckRequested => "check",
        BotWakeCause::Unaccepted => "unaccepted",
        BotWakeCause::LongRunning => "longRunning",
        BotWakeCause::Stalled => "stalled",
        BotWakeCause::Shared => "shared",
        BotWakeCause::Failed => "failed",
        BotWakeCause::Lost | BotWakeCause::Interrupted => "stopped",
        BotWakeCause::Uncertain => "uncertain",
        BotWakeCause::Undelivered => "undelivered",
        BotWakeCause::QuotaPaused => "quotaPaused",
        BotWakeCause::UserTyped => "typed",
        BotWakeCause::TerminalAnswered => "terminalAnswer",
        BotWakeCause::UnconfirmedInput => "unconfirmedInput",
    }
}

pub(super) fn worker_item(update: &Update) -> Value {
    json!({"kind":wake_kind(update.cause),"agent":line(&update.assignment.profile_name),
        "title":line(&update.assignment.title)})
}

pub(super) fn reminder_kind(kind: BotReminderKind) -> &'static str {
    match kind {
        BotReminderKind::Schedule => "timer",
        BotReminderKind::Todo => "todo",
        BotReminderKind::IdleDispatch => "idle",
        BotReminderKind::RemoteWork => "remoteWork",
        BotReminderKind::PeerWork => "peerWork",
        BotReminderKind::MergeBatch => "merge",
        BotReminderKind::DiskSpace => "diskSpace",
    }
}

pub(super) fn reminder_item(reminder: &BotReminder) -> Value {
    let kind = reminder_kind(reminder.kind);
    let mut item = json!({"kind":kind,"title":line(&reminder.title)});
    if reminder.kind == BotReminderKind::Todo {
        let others = reminder.body.lines().find_map(|text| {
            let count = text.strip_prefix("Other open todos: ")?;
            count.strip_suffix('.')?.parse::<usize>().ok()
        });
        let listed = reminder.body.lines().filter(|text| numbered(text)).count();
        let open = listed + others.unwrap_or(0);
        if open > 0 {
            item["count"] = json!(open);
        }
    }
    item
}

/// A line such as `2. [In progress] Title`.
fn numbered(text: &str) -> bool {
    let rest = text.trim_start_matches(|c: char| c.is_ascii_digit());
    rest.len() < text.len() && rest.starts_with(". [")
}

/// Reads back what `bot_quota_thresholds` wrote into the body of an alert.
pub(super) fn quota_items(body: &str) -> Vec<Value> {
    let mut items = Vec::new();
    let mut agent = None;
    for text in body.lines() {
        if let Some(name) = text.strip_prefix("- Agent: ") {
            agent = Some(name);
        } else if let Some(left) = text.strip_prefix("  Remaining: ") {
            if let Some(agent) = agent.take() {
                items.push(json!({"kind":"quota","agent":agent,
                    "remaining":left.split(' ').next()}));
            }
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quota_alert_names_the_agent_and_what_is_left() {
        let body = "- Agent: codex\n  Period: Weekly\n  Remaining: 25% (crossed 25% threshold)";
        assert_eq!(
            quota_items(body),
            [json!({"kind":"quota","agent":"codex","remaining":"25%"})]
        );
        assert!(numbered("12. [Ready to start] A"));
        assert!(!numbered("   Details:") && !numbered(". [x]"));
    }
}
