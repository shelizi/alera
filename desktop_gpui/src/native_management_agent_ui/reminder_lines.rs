//! The lines of the messages that Alera sent to a Bot, named by what they are
//! about. Mirrors `management_reminder_lines.dart`.
use super::{transcript_line::TranscriptLine, transcript_rows, transcript_rows::duration_text, *};
use alera_gpui_desktop::management_reminder::{Reminder, ReminderItem};

fn icon_of(kind: &str) -> UiIcon {
    match kind {
        "report" => UiIcon::Success,
        "reply" => UiIcon::Reply,
        "needsYou" | "shared" | "stalled" => UiIcon::Warning,
        "check" | "unaccepted" | "todo" => UiIcon::Checks,
        "longRunning" | "autoCheck" | "timer" => UiIcon::CalendarClock,
        "failed" | "stopped" | "uncertain" | "undelivered" => UiIcon::Error,
        "quota" | "quotaPaused" => UiIcon::Gauge,
        "remoteWork" | "peerWork" => UiIcon::Server,
        "idle" => UiIcon::Bot,
        "typed" | "terminalAnswer" | "unconfirmedInput" => UiIcon::Terminal,
        _ => UiIcon::Bell,
    }
}

fn agent_name(agent: Option<&str>) -> String {
    let mut letters = agent.unwrap_or_default().chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => "Agent".to_owned(),
    }
}

fn item_title(locale: UiLocale, reminder: &Reminder, item: &ReminderItem) -> String {
    let source = match item.kind {
        "report" => "{agent} finished: {title}",
        "reply" => "{agent} replied: {title}",
        "needsYou" => "{agent} needs you: {title}",
        "check" => "Check the report of {agent}: {title}",
        "unaccepted" => "{agent} waits for acceptance: {title}",
        "longRunning" => "Scheduled check: {count} Agents running long",
        "stalled" => "{agent} has been silent: {title}",
        "shared" => "{agent} shares its worktree: {title}",
        "failed" => "{agent} could not start: {title}",
        "stopped" => "{agent} stopped early: {title}",
        "uncertain" => "{agent} is in an unknown state: {title}",
        "undelivered" => "A message did not reach {agent}: {title}",
        "quotaPaused" => "{agent} is paused by its quota: {title}",
        "quota" => "Quota reminder: {agent} has {remaining} left",
        "timer" => "Timer: {title}",
        "todo" if item.count.is_some() => "Todo reminder: {count} open",
        "todo" => "Todo reminder",
        "idle" => "Idle Agent reminder",
        "remoteWork" => "Work on another computer: {title}",
        "peerWork" => "Work from another computer: {title}",
        "typed" => "You typed to {agent}: {title}",
        "terminalAnswer" => "You answered {agent} in its Terminal: {title}",
        "unconfirmedInput" => "Input of unknown source in the Terminal of {agent}: {title}",
        "autoCheck" => "Automatic check",
        _ => "Background work ended",
    };
    let count = if item.kind == "longRunning" {
        let long = reminder
            .items
            .iter()
            .filter(|other| other.kind == "longRunning");
        long.count() as u64
    } else {
        item.count.unwrap_or_default()
    };
    management_template(
        locale,
        source,
        &[
            ("agent", &agent_name(item.agent.as_deref())),
            ("title", item.title.as_deref().unwrap_or_default()),
            ("count", &count.to_string()),
            ("remaining", item.remaining.as_deref().unwrap_or_default()),
        ],
    )
}

/// What the message is, in one line.
pub(super) fn reminder_title(locale: UiLocale, reminder: Option<&Reminder>) -> String {
    let Some(reminder) = reminder else {
        return management_tr(locale, "Alera reported about workers");
    };
    let title = item_title(locale, reminder, reminder.first());
    // The long running Agents are counted in their own title already.
    if reminder.items.len() == 1 || reminder.items.iter().all(|item| item.kind == "longRunning") {
        return title;
    }
    management_template(
        locale,
        "{title} ({count} in total)",
        &[
            ("title", &title),
            ("count", &reminder.items.len().to_string()),
        ],
    )
}

/// What stands behind a turn the Agent said nothing about. A report or a reply
/// is only known to be seen, not to be all right.
pub(super) fn quiet_note(reminder: Option<&Reminder>) -> &'static str {
    match reminder {
        Some(reminder) if !reminder.routine() => "Seen by the lead",
        _ => "Nothing to report",
    }
}

/// What reports something or needs somebody stands out; a mere reminder is
/// faint. `quiet` is the note of a turn that had nothing to tell.
pub(super) fn reminder_line(
    locale: UiLocale,
    id: String,
    reminder: Option<&Reminder>,
    open: bool,
    quiet: Option<Option<u64>>,
) -> TranscriptLine {
    let kind = reminder.map(|reminder| reminder.first().kind);
    let color = match kind {
        Some("failed" | "stopped" | "uncertain") => AGENT_BLOCKED,
        _ if reminder.is_some_and(|reminder| !reminder.routine()) => AGENT_WAITING,
        _ => MUTED,
    };
    TranscriptLine {
        id,
        icon: Some((kind.map_or(UiIcon::Bell, icon_of), color)),
        label: reminder_title(locale, reminder),
        note: quiet.map(|elapsed| {
            let mut note = management_tr(locale, quiet_note(reminder));
            if let Some(ms) = elapsed {
                note = format!("{note} · {}", duration_text(ms));
            }
            note
        }),
        strong: reminder.is_some_and(|reminder| !reminder.routine()),
        open: Some(open),
        ..Default::default()
    }
}

impl NativeManagementPanel {
    /// The line of a quiet turn, or of several of them.
    pub(super) fn routine_row(
        &self,
        id: &str,
        key: &str,
        kind: transcript_rows::RowKind,
        messages: &[ManagementMessage],
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        use transcript_rows::RowKind;
        let element = format!("management-{key}");
        let (line, open, close) = match kind {
            RowKind::Routines { count, open } => {
                let latest = messages
                    .iter()
                    .rev()
                    .find_map(|message| message.reminder.as_ref()?.at.as_deref())
                    .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                    .map(|at| at.with_timezone(&chrono::Local).format("%H:%M").to_string());
                let line = TranscriptLine {
                    id: element,
                    icon: Some((UiIcon::Checks, MUTED)),
                    label: management_template(
                        self.locale,
                        "Checked {count} times, nothing to report",
                        &[("count", &count.to_string())],
                    ),
                    note: latest.map(|time| {
                        management_template(self.locale, "Latest at {time}", &[("time", &time)])
                    }),
                    open: Some(open),
                    ..Default::default()
                };
                // Any member keeps it open, so closing takes all of them.
                let members: Vec<_> = messages
                    .iter()
                    .filter(|message| message.kind == "Notice")
                    .map(|message| format!("group:{}", transcript_rows::routine_key(message)))
                    .collect();
                (line, open, members)
            }
            RowKind::Routine { elapsed_ms, open } => {
                let reminder = messages
                    .first()
                    .and_then(|message| message.reminder.as_ref());
                let line = reminder_line(self.locale, element, reminder, open, Some(elapsed_ms));
                (line, open, vec![key.to_owned()])
            }
            _ => return div().into_any_element(),
        };
        let (chat, key) = (id.to_owned(), key.to_owned());
        let row = line.render().on_click(cx.listener(move |panel, _, _, cx| {
            if let Some(local) = panel.local.get_mut(&chat) {
                if open {
                    for member in &close {
                        local.chat.open_turns.remove(member);
                    }
                } else {
                    local.chat.open_turns.insert(key.clone());
                }
                local.history_list.pause_following_tail();
                local.history_revision = None;
            }
            cx.notify();
        }));
        div().w_full().flex().child(row).into_any_element()
    }
}
